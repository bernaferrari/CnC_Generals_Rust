impl GameLogic {
    // -----------------------------------------------------------------------
    // RadarScan / RadarVanScan FOW temporary-reveal residual
    // Fail-closed: not full OCL RadarVanPing / DynamicShroudClearingRangeUpdate.
    // -----------------------------------------------------------------------

    /// Host RadarScan residual registry (activate + honesty).
    pub fn radar_scans(&self) -> &crate::game_logic::host_radar_scan::HostRadarScanRegistry {
        &self.radar_scans
    }

    /// Activate RadarScan residual: temporary FOW reveal at `location`.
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
        let player_mask = looker_mask_for_controller(&self.players, player_id);

        // ShroudManager grid axes are (x, y). Host residual gameplay uses glam
        // (x, z) as the ground plane (y = height). Feed horizontal plane into
        // shroud so temporary reveals land on FOW / PresentationFowGrid cells.
        let center = Coord3D::new(location.x, location.z, location.y);
        let radius = RADAR_SCAN_RADIUS;
        let duration = RADAR_SCAN_DURATION_FRAMES;
        let frame = self.frame;

        let fow_reveal_ok = {
            let shroud = std::sync::Arc::clone(self.world_services.shroud());
            let mut shroud_mgr = match shroud.lock() {
                Ok(mgr) => mgr,
                Err(_) => return false,
            };

            // C++ RadarVanPing: instant full VisionRange, then shrink after delay.
            // Do not queue_undo at the full radius — apply_radar_scan_dynamic_shroud
            // undoes/re-reveals as ShrinkDelay/ShrinkTime contract the disk.
            shroud_mgr.do_shroud_reveal(&center, radius, player_mask);

            let mut visible = shroud_mgr.is_position_visible(player_id.min(31), &center);
            if !visible {
                for bit in 0..32u32 {
                    if (player_mask & (1u32 << bit)) != 0
                        && shroud_mgr.is_position_visible(bit, &center)
                    {
                        visible = true;
                        break;
                    }
                }
            }
            visible
        };

        let scan_id = self.radar_scans.alloc_id();
        self.radar_scans.record_activation(HostRadarScan {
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

        // Also enable radar UI residual if scripts had disabled it — scan is
        // a radar power; observability via radar_enabled honesty path.
        if !self.radar_enabled && !self.radar_forced {
            self.radar_enabled = true;
        }

        fow_reveal_ok || self.radar_scans.activations() > 0
    }

    /// Advance RadarScan residual: shrink FOW + expire + undo.
    pub(in super::super) fn update_radar_scans(&mut self) {
        self.update_radar_scans_with_effects(&mut Default::default());
    }

    pub(in super::super) fn update_radar_scans_with_effects(
        &mut self,
        _effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if !self.radar_scans.active_scans().is_empty() {
            self.apply_radar_scan_dynamic_shroud();
            self.undo_expired_radar_scan_shroud();
            self.radar_scans.prune_expired(self.frame);
        }
        if let Ok(mut shroud_mgr) = self.world_services.shroud().lock() {
            shroud_mgr.process_pending_undo_shroud_reveals(self.frame);
        }
    }

    // -----------------------------------------------------------------------
    // SpySatellite FOW temporary-reveal residual
    // Fail-closed: not full OCL SpySatellitePing / DynamicShroudClearingRangeUpdate.
    // -----------------------------------------------------------------------

    /// Host SpySatellite residual registry (activate + honesty).
    pub fn spy_satellites(
        &self,
    ) -> &crate::game_logic::host_spy_satellite::HostSpySatelliteRegistry {
        &self.spy_satellites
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
        let player_mask = looker_mask_for_controller(&self.players, player_id);

        // ShroudManager grid axes are (x, y). Host residual gameplay uses glam
        // (x, z) as the ground plane (y = height). Feed horizontal plane into
        // shroud so temporary reveals land on FOW / PresentationFowGrid cells.
        let duration = SPY_SATELLITE_DURATION_FRAMES;
        let frame = self.frame;

        // C++ DynamicShroudClearingRangeUpdate starts m_currentClearingRange = 0.
        // Grow/shrink is applied each tick in update_spy_satellites.
        let scan_id = self.spy_satellites.alloc_id();
        self.spy_satellites.record_activation(HostSpySatellite {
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

        self.spy_satellites.activations() > 0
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
                .templates
                .entry(SPY_DRONE_TEMPLATE.into())
                .or_insert_with(|| {
                    let mut t = ThingTemplate::new(SPY_DRONE_TEMPLATE);
                    t.set_health(SPY_DRONE_MAX_HEALTH);
                    t.sight_range = SPY_DRONE_VISION_RANGE;
                    t.shroud_clearing_range = 0.0;
                    t.model_name = Some(SPY_DRONE_MODEL.to_string());
                    t
                });
            tpl.add_kind_of(KindOf::Vehicle);
            tpl.add_kind_of(KindOf::Drone);
            tpl.add_kind_of(KindOf::Selectable);
            if tpl.sight_range <= 0.0 {
                tpl.sight_range = SPY_DRONE_VISION_RANGE;
            }
            if tpl.locomotor_name.is_none() {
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
                .players
                .get(&player_id)
                .filter(|player| player.is_alive && player.team == caster.team)
                .map(|player| player.id),
            None => self
                .players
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
        let frame = self.frame;
        let start_radius = spy_drone_scan_radius_after_updates(0);
        let spy_locomotor = spawned_id
            .and_then(|id| self.host_object(id))
            .filter(|object| object.movement.max_speed <= 10.01)
            .and_then(|_| self.resolve_receiving_locomotor(SPY_DRONE_LOCOMOTOR));
        if let Some(id) = spawned_id {
            let random = self.logic_random.clone();
            if let Some((obj, health_events, partition)) = self.host_object_health_partition_mut(id)
            {
                obj.health.maximum = SPY_DRONE_MAX_HEALTH;
                Self::write_object_health_authority_aware(obj, SPY_DRONE_MAX_HEALTH, health_events);
                obj.template_mut().add_kind_of(KindOf::Selectable);
                obj.template_mut().add_kind_of(KindOf::Vehicle);
                obj.template_mut().add_kind_of(KindOf::Drone);
                obj.set_status_unselectable(false);
                obj.set_status_stealthed(true);
                obj.innate_stealth = true;

                obj.detector.enabled = true;
                obj.detector.range = SPY_DRONE_VISION_RANGE;

                obj.apply_stealth_detector_ctor_stagger(frame, &random);
                obj.vision_range = SPY_DRONE_VISION_RANGE;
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
                if obj.loco_preferred_height <= 0.0 {
                    obj.loco_preferred_height = SPY_DRONE_PREFERRED_HEIGHT;
                }
                if let Some(cid) = caster_id {
                    obj.producer_id = Some(cid);
                    obj.bind_special_power_completion_creator(cid.0);
                }
            }
        }

        let mut player_mask = 0u32;
        for (&pid, player) in &self.players {
            if player.team == team {
                player_mask |= 1u32 << pid.min(31);
            }
        }
        if player_mask == 0 {
            player_mask = 1u32 << player_id.min(31);
        }

        let act_id = self.spy_drones.alloc_id();
        self.spy_drones.record_activation(HostSpyDrone {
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

    /// Host SpyDrone residual registry (activate + grow + honesty).
    pub fn spy_drones(&self) -> &crate::game_logic::host_spy_drone::HostSpyDroneRegistry {
        &self.spy_drones
    }

    #[cfg(test)]
    /// Advance SpySatellite residual: DynamicShroud grow/shrink + expire + undo.
    pub(in super::super) fn update_spy_satellites(&mut self) {
        self.update_spy_satellites_with_effects(&mut Default::default());
    }

    pub(in super::super) fn update_spy_satellites_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        #[cfg(feature = "game_client")]
        self.update_spy_grid_decals(effects);
        let has_scans = !self.spy_satellites.active_scans().is_empty();
        if has_scans {
            self.apply_spy_satellite_dynamic_shroud();
            self.undo_expired_spy_satellite_shroud();
            self.spy_satellites.prune_expired(self.frame);
        }
        self.spy_drones.prune_expired(self.frame);
        if has_scans {
            if let Ok(mut shroud_mgr) = self.world_services.shroud().lock() {
                shroud_mgr.process_pending_undo_shroud_reveals(self.frame);
            }
        }
    }

    /// C++ DynamicShroudClearingRangeUpdate::update → setShroudClearingRange.
    fn apply_spy_satellite_dynamic_shroud(&mut self) {
        use glam::Vec3 as Coord3D;
        let frame = self.frame;
        let work: Vec<(u32, Vec3, f32, f32, u32)> = self
            .spy_satellites
            .active_scans()
            .iter()
            .map(|s| {
                let new_r = s.dynamic_shroud_radius(frame);
                (
                    s.player_id,
                    s.location,
                    s.last_applied_radius,
                    new_r,
                    s.player_mask,
                )
            })
            .collect();
        if work.is_empty() {
            return;
        }
        let shroud_manager = std::sync::Arc::clone(self.world_services.shroud());
        let Ok(mut shroud_mgr) = shroud_manager.lock() else {
            return;
        };
        for (player_id, location, old_r, new_r, player_mask) in &work {
            let center = Coord3D::new(location.x, location.z, location.y);
            if (*new_r - *old_r).abs() <= 0.01 {
                continue;
            }
            if *old_r > 0.01 {
                shroud_mgr.undo_shroud_reveal(&center, *old_r, *player_mask);
            }
            if *new_r > 0.01 {
                shroud_mgr.do_shroud_reveal(&center, *new_r, *player_mask);
            }
            let _ = player_id;
        }
        drop(shroud_mgr);
        let mut newly_visible = 0u32;
        if let Ok(shroud_mgr) = std::sync::Arc::clone(self.world_services.shroud()).lock() {
            for scan in self.spy_satellites.active_scans_mut() {
                let new_r = scan.dynamic_shroud_radius(frame);
                scan.last_applied_radius = new_r;
                scan.radius = new_r;
                if scan.fow_reveal_ok || new_r <= 0.01 {
                    continue;
                }
                let center = Coord3D::new(scan.location.x, scan.location.z, scan.location.y);
                let mut visible = shroud_mgr.is_position_visible(scan.player_id.min(31), &center);
                if !visible {
                    for bit in 0..32u32 {
                        if (scan.player_mask & (1u32 << bit)) != 0
                            && shroud_mgr.is_position_visible(bit, &center)
                        {
                            visible = true;
                            break;
                        }
                    }
                }
                if visible {
                    scan.fow_reveal_ok = true;
                    newly_visible = newly_visible.saturating_add(1);
                }
            }
        }
        for _ in 0..newly_visible {
            self.spy_satellites.record_fow_reveal();
        }
    }

    fn undo_expired_spy_satellite_shroud(&mut self) {
        use glam::Vec3 as Coord3D;
        let frame = self.frame;
        let expired: Vec<(Vec3, f32, u32)> = self
            .spy_satellites
            .active_scans()
            .iter()
            .filter(|s| s.is_expired(frame) && s.last_applied_radius > 0.01)
            .map(|s| (s.location, s.last_applied_radius, s.player_mask))
            .collect();
        if expired.is_empty() {
            return;
        }
        if let Ok(mut shroud_mgr) = std::sync::Arc::clone(self.world_services.shroud()).lock() {
            for (location, radius, player_mask) in expired {
                let center = Coord3D::new(location.x, location.z, location.y);
                shroud_mgr.undo_shroud_reveal(&center, radius, player_mask);
            }
        }
    }

    /// C++ RadarVanPing DynamicShroudClearingRangeUpdate shrink curve.
    fn apply_radar_scan_dynamic_shroud(&mut self) {
        use glam::Vec3 as Coord3D;
        let frame = self.frame;
        let work: Vec<(Vec3, f32, f32, u32, u32)> = self
            .radar_scans
            .active_scans()
            .iter()
            .map(|s| {
                let new_r = s.dynamic_shroud_radius(frame);
                (
                    s.location,
                    s.last_applied_radius,
                    new_r,
                    s.player_mask,
                    s.player_id,
                )
            })
            .collect();
        if work.is_empty() {
            return;
        }
        if let Ok(mut shroud_mgr) = std::sync::Arc::clone(self.world_services.shroud()).lock() {
            for (location, old_r, new_r, player_mask, _) in &work {
                let center = Coord3D::new(location.x, location.z, location.y);
                if (*new_r - *old_r).abs() <= 0.01 {
                    continue;
                }
                if *old_r > 0.01 {
                    shroud_mgr.undo_shroud_reveal(&center, *old_r, *player_mask);
                }
                if *new_r > 0.01 {
                    shroud_mgr.do_shroud_reveal(&center, *new_r, *player_mask);
                }
            }
        }
        for scan in self.radar_scans.active_scans_mut() {
            let new_r = scan.dynamic_shroud_radius(frame);
            scan.last_applied_radius = new_r;
            scan.radius = new_r;
        }
    }

    fn undo_expired_radar_scan_shroud(&mut self) {
        use glam::Vec3 as Coord3D;
        let frame = self.frame;
        let expired: Vec<(Vec3, f32, u32)> = self
            .radar_scans
            .active_scans()
            .iter()
            .filter(|s| s.is_expired(frame) && s.last_applied_radius > 0.01)
            .map(|s| (s.location, s.last_applied_radius, s.player_mask))
            .collect();
        if expired.is_empty() {
            return;
        }
        if let Ok(mut shroud_mgr) = std::sync::Arc::clone(self.world_services.shroud()).lock() {
            for (location, radius, player_mask) in expired {
                let center = Coord3D::new(location.x, location.z, location.y);
                shroud_mgr.undo_shroud_reveal(&center, radius, player_mask);
            }
        }
    }
}
