impl GameLogic {
    /// C++ SpecialAbilityUpdate approach → StartAbilityRange 3 → startPreparation
    /// (`markSpecialPowerTriggered`) → `createSpecialObject` NapalmBomb.
    pub(super) fn update_helix_napalm_bomb_channel(
        &mut self,
        object_id: ObjectId,
        ability: crate::game_logic::PendingSpecialAbility,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_helix_napalm_bomb_channel_with_effects(
            object_id,
            ability,
            &mut Default::default(),
        )
    }

    pub(super) fn update_helix_napalm_bomb_channel_with_effects(
        &mut self,
        object_id: ObjectId,
        ability: crate::game_logic::PendingSpecialAbility,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::command_system::SpecialPowerType;
        use crate::game_logic::host_helix_napalm::helix_napalm_in_start_range;

        let Some(target) = ability.helix_napalm_target() else {
            self.pending_special_abilities.remove(&object_id);
            return Ok(());
        };
        let Some((position, selection_radius, can_move, alive)) =
            self.objects.get(&object_id).map(|o| {
                (
                    o.get_position(),
                    o.selection_radius,
                    o.can_move(),
                    o.is_alive(),
                )
            })
        else {
            self.pending_special_abilities.remove(&object_id);
            return Ok(());
        };
        if !alive {
            self.pending_special_abilities.remove(&object_id);
            return Ok(());
        }
        if !helix_napalm_in_start_range(position, selection_radius, target) {
            if can_move {
                self.path_approach_with_state(object_id, target, AIState::SpecialAbility);
            }
            return Ok(());
        }
        let power = self.objects.get(&object_id).and_then(|o| {
            [
                SpecialPowerType::HelixNapalmBomb,
                SpecialPowerType::HelixNukeBomb,
            ]
            .into_iter()
            .find(|p| {
                o.thing()
                    .template
                    .special_power_module_for_command(p)
                    .is_some()
            })
        });
        if let Some(power) = power {
            if !self.consume_special_power_charge_for(object_id, &power) {
                // C++ PersistenceRequiresRecharge: freeze until SPM ready.
                return Ok(());
            }
            self.notify_script_engine_special_power_event_with_recipient(
                object_id,
                &power,
                true,
                false,
                effects.script_events,
            );
        }
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.set_status_using_ability(true);
            obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
        }
        let dropped = self
            .activate_helix_napalm_bomb_with_effects(object_id, target, effects)?
            .is_some();
        self.pending_special_abilities.remove(&object_id);
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.set_status_using_ability(false);
        }
        if dropped {
            self.set_ai_state_decision_aware_with_effects(object_id, AIState::Idle, effects)?;
        }
        Ok(())
    }

    /// C++ `PartitionFilterLineOfSight` residual used after the 2D range gate.
    fn leftover_sa_has_los(&self, source_id: ObjectId, target_id: ObjectId) -> bool {
        let Some(source) = self.objects.get(&source_id) else {
            return false;
        };
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        let source_position = source.get_position();
        let target_position = target.get_position();
        let source_eye = glam::Vec3::new(
            source_position.x,
            source_position.y + source.selection_radius.max(5.0) * 0.5,
            source_position.z,
        );
        let target_eye = glam::Vec3::new(
            target_position.x,
            target_position.y + target.selection_radius.max(5.0) * 0.5,
            target_position.z,
        );
        self.is_clear_line_of_sight_terrain(source_eye, target_eye)
    }

    /// C++ `isWithinStartAbilityRange` for Lotus steal/disable.
    pub(super) fn leftover_lotus_within_start_range(
        &self,
        source_id: ObjectId,
        target_id: ObjectId,
        start_range: f32,
    ) -> bool {
        self.leftover_sa_within_start_range(source_id, target_id, start_range)
    }

    fn leftover_sa_unit_can_face(&self, object_id: ObjectId) -> bool {
        self.objects.get(&object_id).is_some_and(|o| o.can_move())
    }

    fn leftover_sa_facing_complete(&self, object_id: ObjectId, target_id: ObjectId) -> bool {
        let Some(source) = self.objects.get(&object_id) else {
            return true;
        };
        let Some(target) = self.objects.get(&target_id) else {
            return true;
        };
        crate::game_logic::host_hero_abilities::leftover_sa_is_facing_target(
            source.get_position(),
            source.get_orientation(),
            target.get_position(),
        )
    }

    /// C++ `startFacing`: idle, reset physics, face the target.
    ///
    /// SpecialAbilityUpdate.cpp:1880-1891 issues both orders CMD_FROM_AI, so
    /// the module stays active (update:204). The active module's AI is the
    /// SpecialAbility state, which keeps its face goal (`set_ai_state`); a
    /// generic FacingObject order would read as a replacement command.
    fn leftover_start_facing(&mut self, object_id: ObjectId, target_id: ObjectId) {
        let target_pos = self.objects.get(&target_id).map(|t| t.get_position());
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            obj.set_ai_state(
                AIState::SpecialAbility,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            if let Some(target_pos) = target_pos.filter(|_| obj.is_mobile_for_ai_command()) {
                obj.set_face_goal_pos(None);
                obj.set_face_can_turn_in_place(obj.min_speed == 0.0);
                obj.set_face_active(true);
                obj.set_face_loco_frame(0);
                let _ = obj.arm_face_locomotor_goal(target_pos);
            }
        }
    }

    /// Continue facing; returns true while the unit is still turning.
    ///
    /// Leftover-march ANGLE/`locoUpdate_moveTowardsAngle` (or POSITION_EXPLICIT
    /// when minSpeed>0). Do not one-frame yaw-snap via `rotate_towards_position`.
    fn leftover_continue_facing(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        dt: f32,
    ) -> bool {
        self.leftover_continue_facing_with_effects(
            object_id,
            target_id,
            dt,
            &mut Default::default(),
        )
    }
    fn leftover_continue_facing_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        _dt: f32,
        _effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        if !self.leftover_sa_unit_can_face(object_id) {
            return false;
        }
        if self.leftover_sa_facing_complete(object_id, target_id) {
            return false;
        }
        let Some(target_pos) = self.objects.get(&target_id).map(|t| t.get_position()) else {
            return false;
        };
        if let Some(obj) = self.objects.get_mut(&object_id) {
            if !obj.face_active() {
                obj.set_face_can_turn_in_place(obj.min_speed == 0.0);
                obj.set_face_active(true);
            }
            obj.arm_face_locomotor_goal(target_pos)
        } else {
            false
        }
    }

    pub(crate) fn leftover_kill_special_objects(&mut self, producer_id: ObjectId) {
        self.leftover_kill_special_objects_with_effects(producer_id, &mut Default::default())
    }

    pub(crate) fn leftover_kill_special_objects_with_effects(
        &mut self,
        producer_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let laser = self
            .hero_abilities
            .leftover_channel(producer_id)
            .is_some_and(|channel| {
                channel.kind == crate::game_logic::host_hero_abilities::LeftoverSaKind::LaserGuided
            });
        let stale: Vec<ObjectId> = self
            .objects
            .laser_beams()
            .filter_map(|(id, object, _)| (object.producer_id == Some(producer_id)).then_some(id))
            .collect();
        for sid in stale {
            if let Some(o) = self.objects.get_mut(&sid) {
                o.status.destroyed = true;
                o.status.effectively_dead = true;
            }
            self.objects.replace_laser_beam(sid, None);
            let _ = self.mark_object_for_destruction_with_effects(sid, None, effects);
        }
        self.weapon_lasers
            .retain(|laser| laser.from_id != producer_id);
        if let Some(mut channel) = self.hero_abilities.leftover_channel(producer_id).copied() {
            channel.special_object_id = None;
            self.hero_abilities
                .set_leftover_channel(producer_id, channel);
        }
        if laser {
            self.leftover_reset_laser_primary(producer_id);
        }
    }

    /// C++ `createSpecialObject` + `initLaser` for BinaryDataStream.
    fn leftover_spawn_binary_data_stream(
        &mut self,
        from_id: ObjectId,
        to_id: ObjectId,
        lifetime_frames: u32,
        laser_name: &str,
    ) -> Option<ObjectId> {
        self.leftover_spawn_binary_data_stream_with_effects(
            from_id,
            to_id,
            lifetime_frames,
            laser_name,
            &mut Default::default(),
        )
    }

    fn leftover_spawn_binary_data_stream_with_effects(
        &mut self,
        from_id: ObjectId,
        to_id: ObjectId,
        lifetime_frames: u32,
        laser_name: &str,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        self.leftover_kill_special_objects_with_effects(from_id, effects);
        let (from, to) = self.special_ability_laser_endpoints(from_id, to_id)?;

        let bid = self.spawn_weapon_laser_beam_object_with_effects(
            laser_name,
            from_id,
            Some(to_id),
            from,
            to,
            effects,
        )?;
        let expires = self.frame.saturating_add(lifetime_frames.max(1));
        if let Some(mut lifetime) = self.objects.laser_beam(bid) {
            lifetime.expires_at = expires;
            self.objects.replace_laser_beam(bid, Some(lifetime));
        }
        self.weapon_lasers
            .retain(|laser| laser.from_id != from_id || laser.laser_name != laser_name);
        self.weapon_lasers
            .push(crate::game_logic::host_weapon_laser::ResidualWeaponLaser {
                laser_name: laser_name.to_string(),
                laser_bone_name: String::new(),
                from_id,
                to_id: Some(to_id),
                from_x: from.x,
                from_y: from.y,
                from_z: from.z,
                to_x: to.x,
                to_y: to.y,
                to_z: to.z,
                expires_frame: expires,
                scroll_offset: 0.0,
            });
        self.hero_abilities.record_leftover_binary_stream();
        Some(bid)
    }

    /// C++ `SpecialAbilityUpdate::initLaser` start/end for a live caster/target pair.
    pub(crate) fn special_ability_laser_endpoints(
        &self,
        caster_id: ObjectId,
        target_id: ObjectId,
    ) -> Option<(glam::Vec3, glam::Vec3)> {
        self.special_ability_laser_endpoints_from_bone(caster_id, target_id, "", None)
    }

    /// C++ `getSingleLogicalBonePosition` then `getCenterPosition` (origin fallback).
    pub(crate) fn special_ability_laser_endpoints_from_bone(
        &self,
        caster_id: ObjectId,
        target_id: ObjectId,
        attach_bone: &str,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
    ) -> Option<(glam::Vec3, glam::Vec3)> {
        let caster = self.objects.get(&caster_id)?;
        let target = self.objects.get(&target_id)?;
        let geom = &(*target.geometry_info());
        let start = self.optional_pristine_world_bone_position(caster, assets, attach_bone)
            .unwrap_or_else(|| caster.get_position());
        Some(
            crate::game_logic::host_weapon_laser::special_ability_laser_endpoints(
                start,
                target.get_position(),
                geom.max_height_above_position(),
                target.selection_radius,
                geom.authored,
            ),
        )
    }

    /// C++ `continuePreparation` re-initLaser for MD / Lotus disable beams.
    pub(crate) fn reinit_special_ability_laser(
        &mut self,
        caster_id: ObjectId,
        target_id: ObjectId,
        special_object_id: Option<ObjectId>,
    ) -> bool {
        self.reinit_special_ability_laser_with_effects(
            caster_id,
            target_id,
            special_object_id,
            &mut Default::default(),
        )
    }
    pub(crate) fn reinit_special_ability_laser_with_effects(
        &mut self,
        caster_id: ObjectId,
        target_id: ObjectId,
        special_object_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let tree_move_frame = self.frame;
        let md_beam = special_object_id
            .and_then(|sid| self.objects.laser_beam(sid))
            .is_some_and(|lifetime| lifetime.kind == LaserBeamKind::MissileDefender);
        let bone_name = self
            .weapon_lasers
            .iter()
            .find(|l| l.from_id == caster_id && l.to_id == Some(target_id))
            .map(|l| l.laser_bone_name.clone())
            .unwrap_or_else(|| {
                if md_beam {
                    crate::game_logic::host_missile_defender::LASER_GUIDED_ATTACH_BONE.to_string()
                } else {
                    String::new()
                }
            });
        let Some((from, to)) =
            self.special_ability_laser_endpoints_from_bone(
                caster_id, target_id, &bone_name, effects.pristine_bones,
            )
        else {
            return false;
        };
        let frame = self.frame;
        let mut found = false;
        for laser in &mut self.weapon_lasers {
            if laser.from_id == caster_id && laser.to_id == Some(target_id) {
                laser.retarget((from.x, from.y, from.z), (to.x, to.y, to.z));
                laser.keep_alive(
                    frame,
                    crate::game_logic::host_weapon_laser::WEAPON_LASER_LIFETIME_FRAMES,
                );
                found = true;
            }
        }
        if !found {
            if special_object_id.is_none() {
                return false;
            }
            let (laser_name, life) = if md_beam {
                (
                    crate::game_logic::host_missile_defender::LASER_GUIDED_SPECIAL_OBJECT,
                    crate::game_logic::host_missile_defender::LASER_GUIDED_BEAM_LIFETIME_FRAMES,
                )
            } else {
                (
                    crate::game_logic::host_hero_abilities::LOTUS_DISABLE_SPECIAL_OBJECT,
                    crate::game_logic::host_hero_abilities::LOTUS_DISABLE_PREP_FRAMES,
                )
            };
            self.weapon_lasers.push(
                crate::game_logic::host_weapon_laser::ResidualWeaponLaser::with_bone_lifetime(
                    laser_name,
                    bone_name,
                    caster_id,
                    Some(target_id),
                    (from.x, from.y, from.z),
                    (to.x, to.y, to.z),
                    frame,
                    life,
                ),
            );
            found = true;
        }
        if let Some(sid) = special_object_id {
            if let Some(o) = self.objects.get_mut(&sid) {
                let _ = o;
                if !self.set_owned_object_position_with_effects(sid, from, tree_move_frame, effects) {
                    return found;
                }
                if let Some(mut lifetime) = self.objects.laser_beam(sid) {
                    let extra = match lifetime.kind {
                        LaserBeamKind::MissileDefender => crate::game_logic::host_missile_defender::LASER_GUIDED_BEAM_LIFETIME_FRAMES,
                        LaserBeamKind::Weapon => crate::game_logic::host_hero_abilities::LOTUS_DISABLE_PREP_FRAMES,
                    };
                    lifetime.expires_at = frame.saturating_add(extra.max(1));
                    self.objects.replace_laser_beam(sid, Some(lifetime));
                }
            }
        }
        found
    }

    pub(super) fn leftover_spawn_disable_fx(
        &mut self,
        caster_id: ObjectId,
        target_id: ObjectId,
        template_name: &str,
        effect_duration_frames: u32,
        do_fx: bool,
        particle_owner: &mut dyn crate::game_logic::combat_particles::ParticleBindingAccess,
    ) -> bool {
        let (is_structure, footprint, pos, yaw, geom) = match self.objects.get(&target_id) {
            Some(target) => {
                let geom = (*target.geometry_info());
                let area =
                    crate::game_logic::host_hero_abilities::leftover_disable_fx_footprint_area(
                        geom.authored,
                        geom.geom_type as u32,
                        geom.major_radius,
                        geom.minor_radius,
                        target.selection_radius,
                    );
                (
                    target.is_kind_of(KindOf::Structure)
                        || target.object_type == ObjectType::Building,
                    area,
                    target.get_position(),
                    target.get_orientation(),
                    geom,
                )
            }
            None => return do_fx,
        };
        let (new_do_fx, emit, interleave) =
            crate::game_logic::host_hero_abilities::leftover_disable_fx_pulse(
                do_fx,
                footprint,
                is_structure,
            );
        if emit {
            let offset =
                crate::game_logic::host_hero_abilities::leftover_disable_fx_footprint_offset(
                    &geom,
                    &self.logic_random,
                );
            // C++ SpecialAbilityUpdate.cpp:1386-1395 attachToObject(target) +
            // setPosition(footprint offset) + setSystemLifetime(duration * interleave).
            let lifetime =
                crate::game_logic::host_hero_abilities::leftover_disable_fx_system_lifetime(
                    effect_duration_frames,
                    interleave,
                );
            let is_shrouded = self.host_fx_object_is_shrouded(target_id.0);
            let pid = self
                .combat_particles
                .attach_named_to_object_local_with_visibility(
                    target_id,
                    pos,
                    yaw,
                    offset,
                    self.frame,
                    template_name,
                    crate::game_logic::combat_particles::CombatParticleKind::DisableFx,
                    Some(lifetime),
                    is_shrouded,
                    particle_owner,
                );
            let _ = caster_id;
            if let Some(pid) = pid {
                self.hero_abilities
                    .record_leftover_disable_fx_until(pid, self.frame.saturating_add(lifetime));
            }
            self.hero_abilities.record_leftover_disable_fx();
        }
        new_do_fx
    }

    /// C++ `ParticleSystem::setSystemLifetime` for DisableFX BinaryShower.
    pub(super) fn expire_leftover_disable_fx(
        &mut self,
        particle_owner: &mut dyn crate::game_logic::combat_particles::ParticleBindingAccess,
    ) {
        let now = self.frame;
        for id in self.hero_abilities.take_expired_disable_fx(now) {
            self.combat_particles.deactivate(id, particle_owner);
        }
    }

    pub(super) fn leftover_probe_booby_at_target(
        &mut self,
        planter_id: ObjectId,
        target_id: ObjectId,
        planter_team: crate::game_logic::Team,
    ) -> generals_sim::GameLogicResult<bool> {
        self.leftover_probe_booby_at_target_with_effects(
            planter_id,
            target_id,
            planter_team,
            &mut Default::default(),
        )
    }

    pub(super) fn leftover_probe_booby_at_target_with_effects(
        &mut self,
        planter_id: ObjectId,
        target_id: ObjectId,
        _planter_team: crate::game_logic::Team,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let trap_position = self.objects.get(&target_id).map(|t| t.get_position());
        // C++ Object::checkAndDetonateBoobyTrap gates on the object's status
        // bit. The registry carries planter/charge metadata, not trap authority.
        let target_is_trapped = self
            .objects
            .get(&target_id)
            .is_some_and(|target| target.status.booby_trapped);
        if !target_is_trapped {
            return Ok(false);
        }
        if let Some(trap_position) = trap_position {
            self.detonate_booby_trap_at_with_effects(
                target_id,
                trap_position,
                Some(planter_id),
                true,
                false,
                effects,
            )?;
        }
        let target_dead = self
            .objects
            .get(&target_id)
            .map(|t| !t.is_alive() || t.status.destroyed)
            .unwrap_or(true);
        let planter_dead = self
            .objects
            .get(&planter_id)
            .map(|p| !p.is_alive() || p.status.destroyed)
            .unwrap_or(true);
        Ok(target_dead || planter_dead)
    }

    /// C++ `OpenContain::addToContain`: `checkAndDetonateBoobyTrap(rider)`
    /// then cancel containment if the container or rider is now dead.
    /// Leftover `should_cancel_containment_after_booby_trap` already matches;
    /// live host must detonate on GameWorld objects, not leftover-only.
    pub(in super::super::super) fn should_cancel_containment_after_booby_trap(
        &mut self,
        container_id: ObjectId,
        rider_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.should_cancel_containment_after_booby_trap_with_effects(
            container_id,
            rider_id,
            &mut Default::default(),
        )
    }

    pub(in crate::game_logic) fn should_cancel_containment_after_booby_trap_with_effects(
        &mut self,
        container_id: ObjectId,
        rider_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(rider_team) = self.objects.get(&rider_id).map(|r| r.team) else {
            return Ok(false);
        };
        self.leftover_probe_booby_at_target_with_effects(
            rider_id,
            container_id,
            rider_team,
            effects,
        )
    }

    fn leftover_nearest_own_mine(
        &self,
        dest: glam::Vec3,
        team: crate::game_logic::Team,
        flee_range: f32,
    ) -> Option<glam::Vec3> {
        let mut best: Option<(f32, glam::Vec3)> = None;
        for obj in self.objects.registered_values() {
            if obj.team != team || !obj.is_kind_of(KindOf::Mine) {
                continue;
            }
            let p = obj.get_position();
            let d = crate::game_logic::host_hero_abilities::horizontal_distance(dest, p);
            if d > flee_range {
                continue;
            }
            if best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, p));
            }
        }
        best.map(|(_, p)| p)
    }
}
