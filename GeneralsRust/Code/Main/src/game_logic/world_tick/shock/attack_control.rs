//! Weapon range, approach and follow-up decisions for the firing unit.
use super::*;

impl GameLogic {
    /// Host-owned terrain clipping for the C++ backup branch. Main's ground
    /// plane is XZ; the sim arithmetic deliberately leaves this host effect out.
    pub(crate) fn clip_weapon_backup_to_terrain_extent(&self, mut dest: glam::Vec3) -> glam::Vec3 {
        let (lo_x, lo_z, hi_x, hi_z) = self.ocl_map_extents();
        let cell = crate::game_logic::weapon_bootstrap::PATHFIND_CELL_SIZE;
        let lo_x = lo_x + cell;
        let hi_x = hi_x - cell;
        let lo_z = lo_z + cell;
        let hi_z = hi_z - cell;
        if hi_x > lo_x {
            dest.x = dest.x.clamp(lo_x, hi_x);
        }
        if hi_z > lo_z {
            dest.z = dest.z.clamp(lo_z, hi_z);
        }
        dest
    }

    /// C++ `Weapon::computeApproachTarget` minimum-range backup admission and
    /// destination selection. Even when max <= min, C++ still uses the
    /// midpoint; there is no degenerate backup fallback in Weapon.cpp.
    pub(crate) fn try_min_range_backup_between(
        &mut self,
        attacker_id: ObjectId,
        target_pos: glam::Vec3,
        min_range: f32,
        max_range: f32,
        target_id: Option<ObjectId>,
    ) -> bool {
        let Some(attacker) = self.objects.lookup(&attacker_id) else {
            return false;
        };
        if !attacker.can_move() || !attacker.is_alive() {
            return false;
        }
        let src = attacker.get_position();
        let orientation = attacker.get_orientation();
        let above = attacker.is_above_terrain();
        let src_r = (*attacker.geometry_info()).bounding_circle_radius();
        let tgt_r = target_id
            .and_then(|id| self.objects.lookup(&id))
            .map(|o| (*o.geometry_info()).bounding_circle_radius())
            .unwrap_or(0.0);
        // C++ getVectorTo FROM_BOUNDINGSPHERE_2D.
        let dist = generals_sim::weapon::boundary_distance_2d(
            (src.x, src.z),
            src_r,
            (target_pos.x, target_pos.z),
            tgt_r,
        );
        if !generals_sim::weapon::minimum_range_backup_required(dist, min_range) {
            return false;
        }
        let target = if target_id.is_some() {
            generals_sim::weapon::WeaponApproachTarget::Object {
                position: crate::game_logic::weapon_bootstrap::main_weapon_approach_point(
                    target_pos,
                ),
                bounding_radius: tgt_r,
            }
        } else {
            generals_sim::weapon::WeaponApproachTarget::Position(
                crate::game_logic::weapon_bootstrap::main_weapon_approach_point(target_pos),
            )
        };
        let dest = crate::game_logic::weapon_bootstrap::world_pos_from_weapon_approach(
            generals_sim::weapon::minimum_range_backup_position(
                crate::game_logic::weapon_bootstrap::main_weapon_approach_point(src),
                src_r,
                orientation,
                above,
                target,
                max_range,
                min_range,
                0.0,
            ),
        );
        let dest = self.clip_weapon_backup_to_terrain_extent(dest);
        // Direct backup (fail-closed vs full reverse-pathfind matrix).
        if let Some(a) = self.objects.get_mut(&attacker_id) {
            a.movement.clear_path();

            a.movement.target_position = Some(dest);
            let entered_attack = !matches!(
                a.ai_state(),
                AIState::Patrolling | AIState::AttackMoving | AIState::Attacking
            );
            if entered_attack {
                a.set_ai_state(
                    AIState::Attacking,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            a.set_status_attacking(true);
            {}
            a.set_status_moving(true);
            self.movement_events
                .record(self.frame, attacker_id, Some([dest.x, dest.y, dest.z]));
            return true;
        }
        false
    }

    pub(crate) fn approach_pos_for_attack(
        &self,
        attacker_id: ObjectId,
        target_pos: glam::Vec3,
        weapon_range: f32,
        weapon_name: Option<&str>,
        target_id: Option<ObjectId>,
    ) -> glam::Vec3 {
        let Some(attacker) = self.objects.lookup(&attacker_id) else {
            return target_pos;
        };
        let (min_range, contact) = attacker
            .selected_weapon_slot()
            .and_then(|slot| attacker.weapon_slot(slot))
            .map(|w| {
                (
                    generals_sim::weapon::minimum_attack_range(w.min_range),
                    // C++ Weapon.cpp:531 isContactWeapon: authored range only.
                    generals_sim::weapon::is_contact_weapon(w.range),
                )
            })
            .unwrap_or_else(|| {
                (
                    0.0,
                    crate::game_logic::weapon_bootstrap::is_contact_effective_range(weapon_range),
                )
            });
        let src = attacker.get_position();
        let src_r = (*attacker.geometry_info()).bounding_circle_radius();
        let tgt_r = target_id
            .and_then(|id| self.objects.lookup(&id))
            .map(|o| (*o.geometry_info()).bounding_circle_radius())
            .unwrap_or(0.0);
        let approach_target_pos =
            crate::game_logic::weapon_bootstrap::main_weapon_approach_point(target_pos);
        let target = if target_id.is_some() {
            generals_sim::weapon::WeaponApproachTarget::Object {
                position: approach_target_pos,
                bounding_radius: tgt_r,
            }
        } else {
            generals_sim::weapon::WeaponApproachTarget::Position(approach_target_pos)
        };
        let evaluation = generals_sim::weapon::evaluate_weapon_approach(
            generals_sim::weapon::WeaponApproachFacts {
                source_position: crate::game_logic::weapon_bootstrap::main_weapon_approach_point(
                    src,
                ),
                source_bounding_radius: src_r,
                source_orientation: attacker.get_orientation(),
                source_above_terrain: attacker.is_above_terrain(),
                target,
                attack_range: weapon_range,
                minimum_attack_range: min_range,
                contact_weapon: contact,
                angle_offset: 0.0,
            },
        );
        let dest = crate::game_logic::weapon_bootstrap::world_pos_from_weapon_approach(
            evaluation.position,
        );
        match evaluation.branch {
            generals_sim::weapon::WeaponApproachBranch::MinimumRangeBackup => {
                self.clip_weapon_backup_to_terrain_extent(dest)
            }
            generals_sim::weapon::WeaponApproachBranch::NormalStandoff => self
                .adjust_aircraft_attack_approach(
                    attacker_id,
                    dest,
                    target_pos,
                    weapon_range,
                    min_range,
                ),
            generals_sim::weapon::WeaponApproachBranch::CloseEnough
            | generals_sim::weapon::WeaponApproachBranch::ContactTarget => dest,
        }
    }

    /// C++ `isAircraftThatAdjustsDestination` + leftover `adjustTargetDestination`
    /// after range*0.9 so HOVER/WINGS do not stack on one hover cell.
    pub(crate) fn adjust_aircraft_attack_approach(
        &self,
        attacker_id: ObjectId,
        dest: glam::Vec3,
        target_pos: glam::Vec3,
        weapon_range: f32,
        min_range: f32,
    ) -> glam::Vec3 {
        let Some(obj) = self.objects.lookup(&attacker_id) else {
            return dest;
        };
        if !PathfindingGrid::is_aircraft_that_adjusts_destination(obj) {
            return dest;
        }
        let src_r = (*obj.geometry_info()).bounding_circle_radius();
        let unit_radius = obj.selection_radius.max(src_r);
        let tgt_r = self
            .objects
            .registered_values()
            .filter(|o| o.id != attacker_id && o.is_alive())
            .find(|o| {
                let p = o.get_position();
                let dx = p.x - target_pos.x;
                let dz = p.z - target_pos.z;
                dx * dx + dz * dz < 1.0
            })
            .map(|o| (*o.geometry_info()).bounding_circle_radius())
            .unwrap_or(0.0);
        let min_range = self
            .objects
            .lookup(&attacker_id)
            .and_then(|a| {
                a.selected_weapon_slot()
                    .and_then(|s| a.weapon_slot(s))
                    .map(|w| w.min_range)
            })
            .unwrap_or(min_range);
        let airborne = obj.status.airborne_target
            || obj.is_kind_of(KindOf::Aircraft)
            || obj.object_type == crate::game_logic::ObjectType::Aircraft;
        let surfaces = if airborne {
            generals_sim::pathfinding::SURFACE_AIR
        } else {
            generals_sim::pathfinding::SURFACE_GROUND
        };
        let ground_owner = self.world_services.terrain();
        let ground_loan = read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            self.map_loaded,
            self.terrain.as_ref(),
            &self.pathfinding_system.grid,
        );
        self.pathfinding_system.adjust_target_destination(
            attacker_id.0,
            self.objects.read(),
            dest,
            target_pos,
            unit_radius,
            surfaces,
            obj.crusher_level > 0,
            src_r,
            tgt_r,
            weapon_range,
            min_range,
            &ground_source,
        )
    }

    pub(crate) fn find_continue_attack_target(
        &self,
        attacker_id: ObjectId,
        dead_victim_id: ObjectId,
        original_victim_pos: glam::Vec3,
        continue_range: f32,
    ) -> Option<(ObjectId, Vec3)> {
        if continue_range <= 0.0 {
            return None;
        }
        let from_player = self
            .objects
            .lookup(&attacker_id)
            .map(|attacker| {
                attacker.last_command_source
                    == crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER
            })
            .unwrap_or(false);
        let attacker_off_map = self
            .objects
            .lookup(&attacker_id)
            .map(|attacker| attacker.status.off_map)
            .unwrap_or(false);
        let victim_owner = self
            .objects
            .lookup(&dead_victim_id)
            .and_then(|victim| victim.owner_player_id);
        // C++ searches the partition around the original victim position,
        // retaining the first strictly closest candidate in its traversal.
        let next_id = ObjectId(self.partition_manager.closest_in_radius(
            original_victim_pos.x,
            original_victim_pos.z,
            continue_range,
            |raw| {
                let id = ObjectId(raw);
                let obj = self.objects.lookup(&id)?;
                if id == attacker_id || id == dead_victim_id || !obj.is_alive() {
                    return None;
                }
                if obj.owner_player_id != victim_owner
                    || obj.status.off_map != attacker_off_map
                    || !matches!(
                        self.get_able_to_attack_specific_object(
                            attacker_id,
                            id,
                            AbleToAttackType::NewTarget,
                            from_player,
                        ),
                        CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                    )
                {
                    return None;
                }
                let position = obj.get_position();
                let dx = original_victim_pos.x - position.x;
                let dz = original_victim_pos.z - position.z;
                Some(dx * dx + dz * dz)
            },
        )?);
        Some((next_id, self.objects.lookup(&next_id)?.get_position()))
    }

    pub(crate) fn try_continue_attack_after_kill(
        &mut self,
        attacker_id: ObjectId,
        dead_victim_id: ObjectId,
        original_victim_pos: glam::Vec3,
        continue_range: f32,
        _victim_team: Team,
    ) -> bool {
        let Some((next_id, next_pos)) = self.find_continue_attack_target(
            attacker_id,
            dead_victim_id,
            original_victim_pos,
            continue_range,
        ) else {
            return false;
        };
        let armed = if let Some(attacker) = self.objects.get_mut(&attacker_id) {
            attacker.target = Some(next_id);
            attacker.set_ai_state(
                AIState::Attacking,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            attacker.set_status_attacking(true);
            true
        } else {
            false
        };
        if armed {
            let _ = self.assign_unit_attack_path(attacker_id, Some(next_id), next_pos);
        }
        armed
    }

    #[cfg(test)]
    pub fn try_continue_attack_after_kill_for_test(
        &mut self,
        attacker_id: ObjectId,
        dead_victim_id: ObjectId,
        original_victim_pos: glam::Vec3,
        continue_range: f32,
        victim_team: Team,
    ) -> bool {
        self.try_continue_attack_after_kill(
            attacker_id,
            dead_victim_id,
            original_victim_pos,
            continue_range,
            victim_team,
        )
    }

    /// Effective radii from this session's immutable catalog. Missing entries
    /// in an admitted catalog are not supplied by another world's store.
    pub(crate) fn receiving_weapon_radii(
        &self,
        name: &str,
    ) -> crate::game_logic::weapon_bootstrap::ReceivingWeaponRadii {
        use crate::game_logic::weapon_bootstrap::ReceivingWeaponRadii;
        match self.weapon_definitions.as_ref() {
            Some(definitions) => definitions
                .get(&name.trim().to_ascii_lowercase())
                .map_or_else(ReceivingWeaponRadii::default, |weapon| {
                    ReceivingWeaponRadii::from_template(weapon)
                }),
            None => ReceivingWeaponRadii {
                primary_damage: crate::game_logic::weapon_bootstrap::seed_primary_damage_radius_for(
                    name,
                ),
                scatter: crate::game_logic::weapon_bootstrap::seed_scatter_radius_for(name),
                scatter_target_scalar: 0.0,
            },
        }
    }

    /// Append this weapon's extra set after the receiving world's SOLO bonuses
    /// and existing condition handling, including container conditions.
    pub(in crate::game_logic) fn receiving_weapon_bonus_fields(
        &self,
        source: &Object,
        definition: Option<&generals_sim::weapon::WeaponDefinition>,
    ) -> (f32, f32, f32, f32, f32) {
        let container = source.contained_by.and_then(|id| self.host_object(id));
        source.weapon_bonus_fields_with_owned_extra(
            container,
            &self.solo_weapon_bonus_set,
            definition.and_then(|weapon| weapon.extra_bonus.as_ref()),
        )
    }

    /// Choose against an already borrowed receiving pair, including passive fire.
    pub(in crate::game_logic) fn select_receiving_combat_weapon_slot(
        &self,
        source: &Object,
        target: &Object,
        current_time: f32,
    ) -> Option<u8> {
        source.select_combat_weapon_slot_for_source(
            target,
            current_time,
            Some(&self.solo_weapon_bonus_set),
            source.last_command_source,
            |rule| self.receiving_weapon_bonus_fields(source, Some(rule)),
        )
    }

    pub(in crate::game_logic) fn receiving_weapon_bonus_fields_for_slot(
        &self,
        source: &Object,
        slot: u8,
    ) -> (f32, f32, f32, f32, f32) {
        let native = source.selected_native_weapon_rule(slot);
        let name = source
            .selected_weapon_name(slot)
            .or_else(|| source.authored_weapon_name_for_slot(slot));
        let definition = native.as_deref().or_else(|| {
            self.weapon_definitions.as_ref().and_then(|definitions| {
                name.and_then(|name| definitions.get(&name.trim().to_ascii_lowercase()))
                    .map(AsRef::as_ref)
            })
        });
        self.receiving_weapon_bonus_fields(source, definition)
    }

    pub(in crate::game_logic) fn receiving_weapon_rates_of_fire(
        &self,
        source: &Object,
    ) -> [f32; 3] {
        std::array::from_fn(|slot| {
            self.receiving_weapon_bonus_fields_for_slot(source, slot as u8)
                .2
        })
    }

    /// C++ InGameUI::setRadiusCursor reads the requested WeaponSet slot from
    /// the selected object. The session owns both its definition and bonuses.
    pub fn weapon_cursor_radii(
        &self,
        id: ObjectId,
        slot: generals_sim::weapon::WeaponSlotType,
    ) -> Option<crate::game_logic::weapon_bootstrap::WeaponCursorRadii> {
        use crate::game_logic::weapon_bootstrap::{ReceivingWeaponRadii, WeaponCursorRadii};
        let object = self.host_object(id)?;
        let slot = slot as u8;
        let weapon = object.weapon_slot(slot)?;
        let name = object
            .selected_weapon_name(slot)
            .or_else(|| object.authored_weapon_name_for_slot(slot));
        let native = object.selected_native_weapon_rule(slot);
        let radii = native
            .as_deref()
            .map(ReceivingWeaponRadii::from_template)
            .or_else(|| name.map(|name| self.receiving_weapon_radii(name)))
            .unwrap_or(ReceivingWeaponRadii {
                primary_damage: weapon.splash_radius,
                ..Default::default()
            });
        let continue_attack = native.as_ref().map_or_else(
            || name.map_or(0.0, |name| self.receiving_continue_attack_range(name)),
            |rule| rule.continue_attack_range.max(0.0),
        );
        let multiplier = self.receiving_weapon_bonus_fields_for_slot(object, slot).4;
        Some(WeaponCursorRadii {
            damage: radii.primary_damage * multiplier,
            scatter: radii.scatter + radii.scatter_target_scalar,
            continue_attack,
        })
    }

    /// Resolve the effective definition in this session. An admitted zero is
    /// authoritative; seed data is only for sessions without a catalog.
    pub(crate) fn receiving_continue_attack_range(&self, name: &str) -> f32 {
        match self.weapon_definitions.as_ref() {
            Some(definitions) => definitions
                .get(&name.trim().to_ascii_lowercase())
                .map_or(0.0, |weapon| weapon.continue_attack_range.max(0.0)),
            None => crate::game_logic::weapon_bootstrap::seed_continue_attack_range_for(name),
        }
    }

    /// After a combat kill: grant XP, ContinueAttackRange retarget, else stop.
    pub(crate) fn continue_or_stop_after_kill(
        &mut self,
        attacker_id: ObjectId,
        dead_victim_id: ObjectId,
        original_victim_pos: glam::Vec3,
        victim_team: Team,
        weapon_name: Option<&str>,
    ) {
        // The owned damage executor scores before onDie/FX. Retain once-only
        // credit for residual callers that have not migrated to that executor.
        self.award_score_the_kill_experience(attacker_id, dead_victim_id);
        let cont = weapon_name.map_or(0.0, |name| self.receiving_continue_attack_range(name));
        if self.try_continue_attack_after_kill(
            attacker_id,
            dead_victim_id,
            original_victim_pos,
            cont,
            victim_team,
        ) {
            return;
        }
        self.stop_attack_decision_aware(attacker_id);
    }
}
