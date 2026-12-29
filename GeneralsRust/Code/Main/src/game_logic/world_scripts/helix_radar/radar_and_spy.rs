impl GameLogic {
    // -----------------------------------------------------------------------
    // RadarScan / RadarVanScan FOW temporary-reveal
    // Fail-closed: not full OCL RadarVanPing / DynamicShroudClearingRangeUpdate.
    // -----------------------------------------------------------------------

    /// Host RadarScan registry.
    pub fn radar_scans(&self) -> &crate::game_logic::host_radar_scan::HostRadarScanRegistry {
        &self.special_ops.recon.radar_scans
    }

    /// Activate RadarScan: temporary FOW reveal at `location`.
    ///
    /// Matches retail SpecialPowerRadarVanScan / RadarVanPing radius (150) and
    /// lifetime residual (10000 ms → 300 frames). Uses ShroudManager
    /// do_shroud_reveal + queue_undo_shroud_reveal so fog returns after duration.
    ///
    /// Fail-closed: not OCL object spawn / shrink curve / stealth detector.
    pub fn activate_radar_scan(
        &mut self,
        player_id: u32,
        team: Team,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        self.activate_radar_scan_with_effects(
            player_id,
            team,
            location,
            caster_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn activate_radar_scan_with_effects(
        &mut self,
        player_id: u32,
        team: Team,
        location: Vec3,
        caster_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_radar_scan::{
            HostRadarScan, RADAR_SCAN_ACTIVATE_AUDIO, RADAR_SCAN_DURATION_FRAMES, RADAR_SCAN_RADIUS,
        };
        use glam::Vec3 as Coord3D;

        // C++ Object::look: Allies via Player relationship, not faction Team.
        let player_mask = looker_mask_for_controller(&self.roster.players, player_id);

        // ShroudManager grid axes are (x, y). Host residual gameplay uses glam
        // (x, z) as the ground plane (y = height). Feed horizontal plane into
        // shroud so temporary reveals land on FOW / PresentationFowGrid cells.
        let center = Coord3D::new(location.x, location.z, location.y);
        let radius = RADAR_SCAN_RADIUS;
        let duration = RADAR_SCAN_DURATION_FRAMES;
        let frame = self.timing.frame;

        let fow_reveal_ok = {
            let mut shroud_mgr = match self.services.world_services.shroud().lock() {
                Ok(mgr) => mgr,
                Err(_) => return false,
            };

            // C++ RadarVanPing: instant full VisionRange, then shrink after delay.
            // Do not queue_undo at the full radius — apply_radii
            // undoes/re-reveals as ShrinkDelay/ShrinkTime contract the disk.
            shroud_mgr.do_shroud_reveal(&center, radius, player_mask);

            generals_sim::shroud::radar_scan::scan_center_visible(
                &shroud_mgr, player_id, player_mask, &center,
            )
        };

        let scan_id = self.special_ops.recon.radar_scans.alloc_id();
        self.special_ops.recon.radar_scans.record_activation(HostRadarScan {
            id: scan_id,
            player_id,
            player_mask,
            location,
            radius,
            activate_frame: frame,
            expires_frame: frame.saturating_add(duration),
            caster_id,
            fow_reveal_ok,
            dynamic_shroud_applied: true,
            stealth_detector_applied: true,
            last_applied_radius: radius,
        });

        self.queue_audio_event(
            AudioEventRequest::new(RADAR_SCAN_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(150),
        );

        // C++ OCL SUPERWEAPON_RadarVanScan → RadarVanPing residual.
        let _ = self.spawn_radar_van_ping_with_effects(team, location, caster_id, effects);

        // Also enable radar UI if scripts had disabled it — scan is a radar power.
        if !self.mission.cinematics.radar_enabled && !self.mission.cinematics.radar_forced {
            self.mission.cinematics.radar_enabled = true;
        }

        fow_reveal_ok || self.special_ops.recon.radar_scans.activations() > 0
    }

    /// Advance RadarScan: shrink FOW + expire + undo.
    #[cfg(test)]
    pub(in super::super) fn update_radar_scans(&mut self) {
        self.update_radar_scans_with_effects(&mut Default::default());
    }

    pub(in super::super) fn update_radar_scans_with_effects(
        &mut self,
        _effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let mut shroud = crate::lock_or_recover(self.services.world_services.shroud());
        if !self.special_ops.recon.radar_scans.active_scans().is_empty() {
            self.special_ops.recon.radar_scans.apply_radii(
                &mut shroud,
                self.timing.frame,
                generals_sim::shroud::radar_scan::radar_scan_dynamic_shroud_radius_at_elapsed,
            );
            self.special_ops.recon.radar_scans.expire(&mut shroud, self.timing.frame);
        }
        shroud.process_pending_undo_shroud_reveals(self.timing.frame);
    }

    // -----------------------------------------------------------------------
    // SpySatellite FOW temporary-reveal
    // Fail-closed: not full OCL SpySatellitePing / DynamicShroudClearingRangeUpdate.
    // -----------------------------------------------------------------------

    /// Host SpySatellite registry.
    pub fn spy_satellites(
        &self,
    ) -> &crate::game_logic::host_spy_satellite::HostSpySatelliteRegistry {
        &self.special_ops.recon.spy_satellites
    }

    #[cfg(test)]
    pub fn activate_spy_satellite(
        &mut self,
        player_id: u32,
        team: Team,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        self.activate_spy_satellite_with_effects(
            player_id,
            team,
            location,
            caster_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn activate_spy_satellite_with_effects(
        &mut self,
        player_id: u32,
        team: Team,
        location: Vec3,
        caster_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_spy_satellite::{
            HostSpySatellite, SPY_SATELLITE_ACTIVATE_AUDIO, SPY_SATELLITE_DURATION_FRAMES,
        };

        // C++ Object::look: Allies via Player relationship, not faction Team.
        let player_mask = looker_mask_for_controller(&self.roster.players, player_id);

        // ShroudManager grid axes are (x, y). Host residual gameplay uses glam
        // (x, z) as the ground plane (y = height). Feed horizontal plane into
        // shroud so temporary reveals land on FOW / PresentationFowGrid cells.
        let duration = SPY_SATELLITE_DURATION_FRAMES;
        let frame = self.timing.frame;

        // C++ DynamicShroudClearingRangeUpdate starts m_currentClearingRange = 0.
        // Grow/shrink is applied each tick in update_spy_satellites.
        let scan_id = self.special_ops.recon.spy_satellites.alloc_id();
        self.special_ops.recon.spy_satellites.record_activation(HostSpySatellite {
            id: scan_id,
            player_id,
            player_mask,
            location,
            radius: 0.0,
            activate_frame: frame,
            expires_frame: frame.saturating_add(duration),
            caster_id,
            fow_reveal_ok: false,
            dynamic_shroud_applied: true,
            stealth_detector_applied: true,
            last_applied_radius: 0.0,
        });
        self.queue_audio_event(
            AudioEventRequest::new(SPY_SATELLITE_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(150),
        );

        // C++ OCL SUPERWEAPON_SpySatellite → SpySatellitePing residual.
        let ping = self.spawn_spy_satellite_ping_with_effects(team, location, caster_id, effects);
        #[cfg(feature = "game_client")]
        if let Some(ping) = ping {
            self.admit_spy_grid(ping);
        }
        #[cfg(not(feature = "game_client"))]
        let _ = ping;

        self.special_ops.recon.spy_satellites.activations() > 0
    }

    /// Host SpyDrone: spawn a selectable stealthed AmericaVehicleSpyDrone scout.
    /// C++ OCLSpecialPower CREATE_ABOVE_LOCATION + CreateObject SUPERWEAPON_SpyDrone.
    /// Vision follows the unit (update_main_crate_vision); not a timed FOW ping.
    pub fn activate_spy_drone(
        &mut self,
        player_id: u32,
        team: Team,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        self.activate_spy_drone_with_effects(
            player_id,
            team,
            location,
            caster_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn activate_spy_drone_with_effects(
        &mut self,
        player_id: u32,
        team: Team,
        location: Vec3,
        caster_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_ocl_special_power::{
            OCL_CREATE_ABOVE_LOCATION_HEIGHT, OclCreateLocType, compute_creation_coord,
            default_map_extents,
        };
        use crate::game_logic::host_spy_drone::{
            HostSpyDrone, SPY_DRONE_ACTIVATE_AUDIO, SPY_DRONE_GROW_TIME_FRAMES,
            SPY_DRONE_LOCOMOTOR, SPY_DRONE_LOCOMOTOR_SPEED, SPY_DRONE_MAX_HEALTH, SPY_DRONE_MODEL,
            SPY_DRONE_PREFERRED_HEIGHT, SPY_DRONE_SPECIAL_POWER, SPY_DRONE_TEMPLATE,
            SPY_DRONE_VISION_RANGE, spy_drone_scan_radius_after_updates,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        {
            let tpl = self
                .definitions.templates
                .entry(SPY_DRONE_TEMPLATE.into())
                .or_insert_with(|| {
                    let mut t = ThingTemplate::new(SPY_DRONE_TEMPLATE);
                    t.set_health(SPY_DRONE_MAX_HEALTH);
                    t.vision.sight_range = SPY_DRONE_VISION_RANGE;
                    t.vision.shroud_clearing_range = 0.0;
                    t.model_name = Some(SPY_DRONE_MODEL.to_string());
                    t
                });
            tpl.add_kind_of(KindOf::Vehicle);
            tpl.add_kind_of(KindOf::Drone);
            tpl.add_kind_of(KindOf::Selectable);
            if tpl.vision.sight_range <= 0.0 {
                tpl.vision.sight_range = SPY_DRONE_VISION_RANGE;
            }
            if tpl.locomotion.locomotor_name.is_none() {
                tpl.set_locomotor_name(SPY_DRONE_LOCOMOTOR);
            }
        }

        let owner_player_id = match caster_id.and_then(|caster| self.objects.get(&caster)) {
            Some(caster) if caster.owner_player_id.is_some() => {
                let Some(owner_player_id) = self.player_owner_for_host_object(caster) else {
                    return false;
                };
                Some(owner_player_id)
            }
            Some(caster) => self
                .roster.players
                .get(&player_id)
                .filter(|player| player.is_alive && player.team == caster.team)
                .map(|player| player.id),
            None => self
                .roster.players
                .get(&player_id)
                .filter(|player| player.is_alive && player.team == team)
                .map(|player| player.id),
        };

        let source_pos = caster_id
            .and_then(|id| self.objects.get(&id).map(|o| o.get_position()))
            .unwrap_or(location);
        let spawn_pos = if let Some(cid) = caster_id {
            self.plan_ocl_special_power(SPY_DRONE_SPECIAL_POWER, cid, location)
                .map(|plan| plan.creation_coord)
                .unwrap_or_else(|| {
                    let mut c = location;
                    c.y += OCL_CREATE_ABOVE_LOCATION_HEIGHT;
                    c
                })
        } else {
            let (minx, minz, maxx, maxz) = default_map_extents();
            compute_creation_coord(
                OclCreateLocType::AboveLocation,
                source_pos,
                location,
                minx,
                minz,
                maxx,
                maxz,
            )
        };

        let spawned_id = self.create_object_for_owner_or_team_with_effects(
            SPY_DRONE_TEMPLATE,
            team,
            owner_player_id,
            spawn_pos,
            None,
            effects,
        );
        let spawn_ok = spawned_id.is_some();
        let frame = self.timing.frame;
        let start_radius = spy_drone_scan_radius_after_updates(0);
        let spy_locomotor = spawned_id
            .and_then(|id| self.host_object(id))
            .filter(|object| object.movement.max_speed <= 10.01)
            .and_then(|_| self.resolve_receiving_locomotor(SPY_DRONE_LOCOMOTOR));
        if let Some(id) = spawned_id {
            let random = self.timing.logic_random.clone();
            if let Some((obj, health_events, partition)) = self.host_object_health_partition_mut(id)
            {
                obj.active_body_ledger.health.maximum = SPY_DRONE_MAX_HEALTH;
                Self::write_object_health_authority_aware(obj, SPY_DRONE_MAX_HEALTH, health_events);
                obj.template_mut().add_kind_of(KindOf::Selectable);
                obj.template_mut().add_kind_of(KindOf::Vehicle);
                obj.template_mut().add_kind_of(KindOf::Drone);
                obj.set_status_unselectable(false);
                obj.set_status_stealthed(true);
                obj.sensors.concealment.innate_stealth = true;

                obj.sensors.detector.enabled = true;
                obj.sensors.detector.range = SPY_DRONE_VISION_RANGE;

                obj.apply_stealth_detector_ctor_stagger(frame, &random);
                obj.sensors.vision.vision_range = SPY_DRONE_VISION_RANGE;
                obj.set_shroud_clearing_range_with_partition_owner(start_radius, partition);
                if obj.movement.max_speed <= 10.01 {
                    if let Some(binding) = spy_locomotor {
                        crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(
                            obj, &binding,
                        );
                    } else {
                        obj.movement.max_speed = SPY_DRONE_LOCOMOTOR_SPEED;
                        obj.movement.acceleration = 100.0;
                        obj.movement.turn_rate = 180.0_f32.to_radians();
                    }
                }
                if obj.motion.locomotor.loco_preferred_height <= 0.0 {
                    obj.motion.locomotor.loco_preferred_height = SPY_DRONE_PREFERRED_HEIGHT;
                }
                if let Some(cid) = caster_id {
                    obj.work.producer_id = Some(cid);
                    obj.bind_special_power_completion_creator(cid.0);
                }
            }
        }

        let mut player_mask = 0u32;
        for (&pid, player) in &self.roster.players {
            if player.team == team {
                player_mask |= 1u32 << pid.min(31);
            }
        }
        if player_mask == 0 {
            player_mask = 1u32 << player_id.min(31);
        }

        let act_id = self.special_ops.recon.spy_drones.alloc_id();
        self.special_ops.recon.spy_drones.record_activation(HostSpyDrone {
            id: act_id,
            player_id,
            player_mask,
            location: spawn_pos,
            radius: start_radius,
            activate_frame: frame,
            expires_frame: frame.saturating_add(SPY_DRONE_GROW_TIME_FRAMES.saturating_add(8)),
            caster_id,
            spawned_id,
            fow_reveal_ok: spawn_ok,
            spawn_ok,
            dynamic_shroud_applied: true,
            stealth_detector_applied: true,
            grow_index: 1,
            growing: true,
        });

        self.queue_audio_event(
            AudioEventRequest::new(SPY_DRONE_ACTIVATE_AUDIO)
                .with_position(spawn_pos)
                .with_priority(150),
        );

        spawn_ok
    }

    /// Host SpyDrone registry.
    pub fn spy_drones(&self) -> &crate::game_logic::host_spy_drone::HostSpyDroneRegistry {
        &self.special_ops.recon.spy_drones
    }

    #[cfg(test)]
    /// Advance SpySatellite: DynamicShroud grow/shrink + expire + undo.
    pub(in super::super) fn update_spy_satellites(&mut self) {
        self.update_spy_satellites_with_effects(&mut Default::default());
    }

    pub(in super::super) fn update_spy_satellites_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        #[cfg(feature = "game_client")]
        self.update_spy_grid_decals(effects);
        if self.special_ops.recon.spy_satellites.active_scans().is_empty() {
            self.special_ops.recon.spy_drones.prune_expired(self.timing.frame);
            return;
        }
        let mut shroud = crate::lock_or_recover(self.services.world_services.shroud());
        self.special_ops.recon.spy_satellites.apply_radii(
            &mut shroud,
            self.timing.frame,
            crate::game_logic::host_spy_satellite::spy_satellite_dynamic_shroud_radius_at_elapsed,
        );
        self.special_ops.recon.spy_satellites.confirm_reveals(&shroud);
        self.special_ops.recon.spy_satellites.expire(&mut shroud, self.timing.frame);
        self.special_ops.recon.spy_drones.prune_expired(self.timing.frame);
        shroud.process_pending_undo_shroud_reveals(self.timing.frame);
    }
}
