use super::*;

impl TurretAI {
    fn relative_angle_2d_to(owner_pos: &Coord3D, owner_orient: f32, target: &Coord3D) -> f32 {
        let dx = target.x - owner_pos.x;
        let dy = target.y - owner_pos.y;
        if dx == 0.0 && dy == 0.0 {
            return 0.0;
        }
        Self::normalize_angle(dy.atan2(dx) - owner_orient)
    }

    fn nearer_bridge_attack_point(
        owner_pos: &Coord3D,
        owner_z_to_center: f32,
        bridge_id: ObjectID,
    ) -> Option<Coord3D> {
        let mut info = BridgeAttackInfo::new();
        if let Ok(terrain) = get_terrain_logic().try_read() {
            terrain.get_bridge_attack_points(bridge_id, &mut info);
        } else {
            return None;
        }
        // C++ FROM_BOUNDINGSPHERE_3D lifts the owner to the geometry center.
        let center = Coord3D::new(owner_pos.x, owner_pos.y, owner_pos.z + owner_z_to_center);
        let d1 = center.distance_sqr(&info.attack_point1);
        let d2 = center.distance_sqr(&info.attack_point2);
        Some(if d1 > d2 {
            info.attack_point2
        } else {
            info.attack_point1
        })
    }

    /// C++ FirePitch / asin(v.z/len) / GroundUnitPitch*(dist/range) after min-pitch clamp.
    pub fn compute_desired_aim_pitch(
        &self,
        origin: &Coord3D,
        target: &Coord3D,
        origin_height_above: f32,
        attack_range: f32,
    ) -> f32 {
        if self.fire_pitch > 0.0 {
            return self.fire_pitch;
        }
        let mut v = Coord3D::new(
            target.x - origin.x,
            target.y - origin.y,
            target.z - origin.z,
        );
        v.z -= origin_height_above * 0.5;
        let len = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
        let actual = if len > 0.0 { (v.z / len).asin() } else { 0.0 };
        let mut desired = actual.max(self.min_pitch);
        if self.ground_unit_pitch > 0.0 {
            // C++ nulls `enemy` before this block, so GroundUnitPitch always applies.
            let range = attack_range.max(1.0);
            desired = (actual + self.ground_unit_pitch * (len / range)).max(self.min_pitch);
        }
        desired
    }

    fn apply_turret_rotate_model_condition(&self, rotating: bool) {
        if dual_world_registry_unavailable() || self.owner_id == crate::common::INVALID_ID {
            return;
        }
        if let Some(owner) = OBJECT_REGISTRY.get_object(self.owner_id) {
            if let Ok(mut guard) = owner.write() {
                if rotating {
                    guard.set_model_condition_state(ModelConditionFlags::TURRET_ROTATE);
                } else {
                    guard.clear_model_condition_state(ModelConditionFlags::TURRET_ROTATE);
                }
            }
        }
    }

    fn react_to_turret_change(&self, old_angle: f32) {
        if self.current_angle == old_angle {
            return;
        }
        if dual_world_registry_unavailable() || self.owner_id == crate::common::INVALID_ID {
            return;
        }
        let Some(owner) = OBJECT_REGISTRY.get_object(self.owner_id) else {
            return;
        };
        let Ok(mut owner_guard) = owner.try_write() else {
            return;
        };
        if self.friend_get_which_turret() == TurretType::Primary {
            owner_guard.note_main_turret_yaw_and_redeploy(self.current_angle);
        } else {
            owner_guard.react_to_non_main_turret_turn();
        }
    }

    /// C++ `TheAudio` of the engine that owns this turret's Object, resolved
    /// through `owner_id` like every other owner access here.
    fn owner_audio(&self) -> Option<TheAudio> {
        OBJECT_REGISTRY
            .with_object(self.owner_id, TheAudio::of_object)
            .flatten()
    }

    fn ensure_turret_move_loop_sound(&mut self) {
        if !self.turret_rot_or_pitch_sound.get_event_name().is_empty() {
            return;
        }
        if dual_world_registry_unavailable() || self.owner_id == crate::common::INVALID_ID {
            return;
        }
        if let Some(event) = OBJECT_REGISTRY
            .with_object(self.owner_id, |owner| {
                owner.get_template().get_per_unit_sound("TurretMoveLoop")
            })
            .flatten()
        {
            self.turret_rot_or_pitch_sound = event;
        }
    }

    pub(super) fn start_rot_or_pitch_sound(&mut self) {
        self.ensure_turret_move_loop_sound();
        if self.turret_rot_or_pitch_sound.get_event_name().is_empty() {
            return;
        }
        if self.owner_audio().is_some_and(|audio| {
            audio.is_currently_playing(self.turret_rot_or_pitch_sound.get_playing_handle())
        }) {
            return;
        }
        self.turret_rot_or_pitch_sound.set_object_id(self.owner_id);
        if let Some(audio) = self.owner_audio() {
            let handle = audio.add_audio_event(&self.turret_rot_or_pitch_sound);
            self.turret_rot_or_pitch_sound.set_playing_handle(handle);
        }
    }

    pub(super) fn stop_rot_or_pitch_sound(&mut self) {
        if !self.owner_audio().is_some_and(|audio| {
            audio.is_currently_playing(self.turret_rot_or_pitch_sound.get_playing_handle())
        }) {
            return;
        }
        if let Some(audio) = self.owner_audio() {
            audio.remove_audio_event(self.turret_rot_or_pitch_sound.get_playing_handle());
        }
        self.turret_rot_or_pitch_sound.set_playing_handle(0);
    }

    /// C++ `TurretAI::friend_turnTowardsAngle`.
    pub fn friend_turn_towards_angle(
        &mut self,
        desired_angle: f32,
        rate_modifier: f32,
        rel_thresh: f32,
    ) -> bool {
        let desired_angle = Self::normalize_angle(desired_angle);
        let orig_angle = self.current_angle;
        let mut actual = orig_angle;
        let turn_rate = self.turn_rate * rate_modifier;
        let angle_diff = Self::normalize_angle(desired_angle - actual);
        if angle_diff.abs() < turn_rate {
            actual = desired_angle;
            self.apply_turret_rotate_model_condition(false);
        } else {
            if angle_diff > 0.0 {
                actual += turn_rate;
            } else {
                actual -= turn_rate;
            }
            self.apply_turret_rotate_model_condition(true);
            self.play_rot_sound = true;
        }
        self.current_angle = Self::normalize_angle(actual);
        if self.current_angle != orig_angle {
            self.react_to_turret_change(orig_angle);
        }
        (self.current_angle - desired_angle).abs() <= rel_thresh
    }

    /// C++ `TurretAI::friend_turnTowardsPitch`.
    pub fn friend_turn_towards_pitch(&mut self, desired_pitch: f32, rate_modifier: f32) -> bool {
        if !self.allows_pitch {
            return true;
        }
        let desired_pitch = Self::normalize_angle(desired_pitch);
        let mut actual = self.current_pitch;
        let pitch_rate = self.pitch_rate * rate_modifier;
        let pitch_diff = Self::normalize_angle(desired_pitch - actual);
        if pitch_diff.abs() < pitch_rate {
            actual = desired_pitch;
        } else {
            if pitch_diff > 0.0 {
                actual += pitch_rate;
            } else {
                actual -= pitch_rate;
            }
            self.play_pitch_sound = true;
        }
        self.current_pitch = Self::normalize_angle(actual);
        self.current_pitch == desired_pitch
    }

    /// Calculate angle to target
    pub fn calculate_angle_to_target(&self, target_id: ObjectID) -> Option<f32> {
        // Wave 276: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        if self.owner_id == crate::common::INVALID_ID {
            return None;
        }
        let owner_pos = crate::object::registry::OBJECT_REGISTRY
            .with_object(self.owner_id, |owner_ref| *owner_ref.get_position())?;
        let target_pos = crate::object::registry::OBJECT_REGISTRY
            .with_object(target_id, |target_ref| *target_ref.get_position())?;
        let dx = target_pos.x - owner_pos.x;
        let dy = target_pos.y - owner_pos.y;
        Some(dy.atan2(dx))
    }

    /// Rotate turret towards desired angle
    pub fn rotate_towards_angle(&mut self, desired_angle: f32) -> bool {
        self.friend_turn_towards_angle(desired_angle, 1.0, 0.0)
    }

    /// Pitch turret towards desired pitch
    pub fn pitch_towards_angle(&mut self, desired_pitch: f32) -> bool {
        self.friend_turn_towards_pitch(desired_pitch.max(self.min_pitch), 1.0)
    }

    /// Check if turret is aimed at target
    pub fn is_aimed_at_target(&self, target_id: ObjectID) -> bool {
        if let Some(desired_angle) = self.calculate_angle_to_target(target_id) {
            let angle_diff = Self::normalize_angle(desired_angle - self.current_angle);
            return angle_diff.abs() < self.turn_rate * 2.0; // Allow some tolerance
        }
        false
    }

    /// Check if turret can fire at target
    pub fn can_fire_at_target(&self, target_id: ObjectID) -> bool {
        if self.fires_while_turning {
            return self.is_target_in_weapon_range(target_id);
        }
        self.is_aimed_at_target(target_id) && self.is_target_in_weapon_range(target_id)
    }

    /// Check if target is in weapon range
    pub fn is_target_in_weapon_range(&self, target_id: ObjectID) -> bool {
        // Wave 276: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        if self.owner_id == crate::common::INVALID_ID {
            return false;
        }
        let Some(target_pos) = crate::object::registry::OBJECT_REGISTRY
            .with_object(target_id, |guard| *guard.get_position())
        else {
            return false;
        };
        crate::object::registry::OBJECT_REGISTRY
            .with_object(self.owner_id, |owner_ref| {
                let Some(weapon) = owner_ref.get_weapon_in_slot(self.weapon_slot) else {
                    return false;
                };
                let max_range = weapon.get_attack_range(owner_ref.get_id());
                let min_range = weapon.get_template().get_minimum_attack_range();
                let owner_pos = *owner_ref.get_position();
                let dx = target_pos.x - owner_pos.x;
                let dy = target_pos.y - owner_pos.y;
                let dist = (dx * dx + dy * dy).sqrt();
                dist >= min_range && dist <= max_range
            })
            .unwrap_or(false)
    }

    /// Check if any turret weapon is within range of target (matches C++ friend_isAnyWeaponInRangeOf)
    pub fn friend_is_any_weapon_in_range_of(&self, target_id: ObjectID) -> bool {
        // Wave 276: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        if self.owner_id == crate::common::INVALID_ID {
            return false;
        }
        crate::object::registry::OBJECT_REGISTRY
            .with_object(self.owner_id, |owner_guard| {
                for slot in [
                    WeaponSlotType::Primary,
                    WeaponSlotType::Secondary,
                    WeaponSlotType::Tertiary,
                ] {
                    if !self.is_weapon_slot_on_turret(slot) {
                        continue;
                    }
                    let Some(weapon) = owner_guard.get_weapon_in_slot(slot) else {
                        continue;
                    };
                    if weapon.is_within_attack_range(owner_guard.get_id(), Some(target_id), None) {
                        return true;
                    }
                }
                false
            })
            .unwrap_or(false)
    }

    /// Normalize angle to -PI to PI range
    fn normalize_angle(angle: f32) -> f32 {
        let mut normalized = angle;
        while normalized > std::f32::consts::PI {
            normalized -= 2.0 * std::f32::consts::PI;
        }
        while normalized < -std::f32::consts::PI {
            normalized += 2.0 * std::f32::consts::PI;
        }
        normalized
    }

    /// C++ `TurretAIAimTurretState::update`.
    pub fn update_aim_state(&mut self) -> StateReturnType {
        let (kind, target_id, mut aim_pos) = self.friend_get_turret_target(true);
        if kind == TurretTargetKind::None {
            return StateReturnType::Failure;
        }
        let prechecked_out_of_range = match (kind, target_id) {
            (TurretTargetKind::Object, Some(tid)) => !self.friend_is_any_weapon_in_range_of(tid),
            _ => false,
        };

        let Some(owner_arc) = crate::helpers::TheGameLogic::find_object_by_id(self.owner_id)
            .or_else(|| OBJECT_REGISTRY.get_object(self.owner_id))
        else {
            return StateReturnType::Failure;
        };
        let Ok(owner) = owner_arc.read() else {
            return StateReturnType::Failure;
        };
        if owner.get_ai_update_interface().is_none() {
            return StateReturnType::Failure;
        }

        let mut preventing = false;
        let mut nothing_in_range = false;
        let mut enemy_for_range: Option<ObjectID> = None;
        let owner_pos = *owner.get_position();
        let owner_orient = owner.get_orientation();
        let owner_height = owner.get_geometry_info().get_max_height_above_position();

        if kind == TurretTargetKind::Object {
            let Some(tid) = target_id else {
                if self.target_was_set_by_idle_mood {
                    self.remove_self_as_targeter();
                    self.current_target = None;
                    self.target_kind = TurretTargetKind::None;
                    self.target_was_set_by_idle_mood = false;
                    self.goal_sync_pending = true;
                }
                return StateReturnType::Failure;
            };
            let Some(target_arc) = OBJECT_REGISTRY.get_object(tid) else {
                if self.target_was_set_by_idle_mood {
                    self.remove_self_as_targeter();
                    self.current_target = None;
                    self.target_kind = TurretTargetKind::None;
                    self.target_was_set_by_idle_mood = false;
                    self.goal_sync_pending = true;
                }
                return StateReturnType::Failure;
            };
            let Ok(target) = target_arc.read() else {
                return StateReturnType::Failure;
            };
            let is_primary = self.goal_object_id_cached != crate::common::INVALID_ID
                && self.goal_object_id_cached == tid;
            let mut able = owner.is_able_to_attack();
            if able {
                let attack_type = if self.is_force_attacking {
                    AbleToAttackType::ContinuedTargetForced
                } else {
                    AbleToAttackType::ContinuedTarget
                };
                let cmd = self.last_command_source_cached;
                able = matches!(
                    owner.get_able_to_attack_specific_object(attack_type, &target, cmd),
                    CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                );
            }
            nothing_in_range = prechecked_out_of_range;
            let team_changed = self.victim_initial_team != target.get_team_id();
            if !able || (!is_primary && nothing_in_range) || team_changed {
                if self.target_was_set_by_idle_mood {
                    self.remove_self_as_targeter();
                    self.current_target = None;
                    self.target_kind = TurretTargetKind::None;
                    self.target_was_set_by_idle_mood = false;
                    self.goal_sync_pending = true;
                }
                return StateReturnType::Failure;
            }
            if target.is_kind_of(KindOf::Bridge) {
                let z_center = owner.get_geometry_info().get_z_delta_to_center_position();
                if let Some(pt) = Self::nearer_bridge_attack_point(&owner_pos, z_center, tid) {
                    aim_pos = pt;
                }
            } else {
                aim_pos = *target.get_position();
            }
            if let Some(enemy_ai) = target.get_ai_update_interface() {
                if let Ok(mut enemy_ai) = enemy_ai.lock() {
                    enemy_ai.add_targeter(self.owner_id, true);
                    preventing = enemy_ai.is_temporarily_preventing_aim_success();
                }
            }
            enemy_for_range = Some(tid);
        }

        let source_id = owner.get_id();
        let source_radius = owner.get_geometry_info().get_bounding_circle_radius();
        let source_geom = *owner.get_geometry_info();
        let mut flags =
            crate::weapon::helpers::map_common_bonus_flags(owner.get_weapon_bonus_condition());
        let container =
            crate::weapon::weapon_bonus::container_passenger_bonus_flags(owner.get_contained_by());
        flags.union(crate::weapon::helpers::map_common_bonus_flags(container));
        let Some((weapon, slot)) = owner.get_current_weapon() else {
            return StateReturnType::Failure;
        };
        let bonus = weapon.bonus_from_flags(flags);
        let attack_range = weapon.template.get_attack_range(&bonus);
        let in_range = if let Some(tid) = enemy_for_range {
            weapon.is_within_attack_range_from_source(
                &owner_pos,
                source_radius,
                &source_geom,
                &bonus,
                Some(tid),
                None,
            )
        } else {
            weapon.is_within_attack_range_from_source(
                &owner_pos,
                source_radius,
                &source_geom,
                &bonus,
                None,
                Some(&aim_pos),
            )
        };

        let rel_angle = Self::relative_angle_2d_to(&owner_pos, owner_orient, &aim_pos);
        let mut aim_angle = rel_angle;
        let mut turn_speed_modifier = 1.0;
        let sweep = self.get_turret_fire_angle_sweep_for_weapon_slot(slot);
        if sweep > 0.0 && self.friend_is_sweep_enabled() {
            if self.positive_sweep {
                aim_angle += sweep;
            } else {
                aim_angle -= sweep;
            }
            turn_speed_modifier = self.get_turret_sweep_speed_modifier_for_weapon_slot(slot);
        }
        let mut turn_aligned =
            self.friend_turn_towards_angle(aim_angle, turn_speed_modifier, TURRET_AIM_REL_THRESH);
        if sweep > 0.0 {
            if turn_aligned {
                self.positive_sweep = !self.positive_sweep;
            }
            let angle_diff = Self::normalize_angle(rel_angle - self.current_angle);
            turn_aligned = angle_diff.abs() < sweep;
        }

        let mut pitch_aligned = true;
        if self.allows_pitch {
            let desired =
                self.compute_desired_aim_pitch(&owner_pos, &aim_pos, owner_height, attack_range);
            pitch_aligned = self.friend_turn_towards_pitch(desired, 1.0);
        }

        if turn_aligned && pitch_aligned && in_range {
            if preventing || nothing_in_range {
                return StateReturnType::Continue;
            }
            return StateReturnType::Success;
        }
        StateReturnType::Continue
    }
}
