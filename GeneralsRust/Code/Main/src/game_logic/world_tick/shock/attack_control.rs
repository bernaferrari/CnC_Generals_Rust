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
            .armament.selected_slot()
            .and_then(|slot| attacker.armament.slot(slot))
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
        let unit_radius = obj.display.selection_radius.max(src_r);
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
                a.armament.selected_slot()
                    .and_then(|s| a.armament.slot(s))
                    .map(|w| w.min_range)
            })
            .unwrap_or(min_range);
        let airborne = obj.status.airborne_target
            || obj.is_kind_of(KindOf::Aircraft)
            || obj.identity.object_type == crate::game_logic::ObjectType::Aircraft;
        let surfaces = if airborne {
            generals_sim::pathfinding::SURFACE_AIR
        } else {
            generals_sim::pathfinding::SURFACE_GROUND
        };
        let ground_owner = self.services.world_services.terrain();
        let ground_loan = read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            self.scenario.map_load.map_loaded,
            self.battle.terrain.as_ref(),
            &self.pathfinding_system.grid,
        );
        self.pathfinding_system.adjust_target_destination(
            attacker_id.0,
            self.objects.read(),
            dest,
            target_pos,
            unit_radius,
            surfaces,
            obj.motion.collision.crusher_level > 0,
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
        let next = self.closest_attack_target(
            attacker_id,
            original_victim_pos,
            continue_range,
            Some(dead_victim_id),
        )?;
        Some((next, self.host_object(next)?.get_position()))
    }

    /// A ground order searches for a new target. After a kill the search
    /// stays with the original victim's player and command source.
    pub(in crate::game_logic) fn closest_attack_target(
        &self,
        attacker_id: ObjectId,
        center: Vec3,
        range: f32,
        previous: Option<ObjectId>,
    ) -> Option<ObjectId> {
        if range <= 0.0 {
            return None;
        }
        let attacker = self.host_object(attacker_id)?;
        let from_player = previous.is_none()
            || attacker.orders.last_command_source
                == crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER;
        let victim_owner = previous.and_then(|id| self.host_object(id)?.owner_player_id);
        // Combat precedes partition maintenance. Include newly spawned and
        // moving objects, checking the live position even for published cells.
        let partition = &self.partition_manager;
        partition
            .closest_in_radius_including(
                center.x,
                center.z,
                range,
                partition.incoming_in_radius(center, range),
                |raw| {
                    let id = ObjectId(raw);
                    let obj = self.host_object(id)?;
                    if id == attacker_id
                        || Some(id) == previous
                        || !obj.is_alive()
                        || obj.status.off_map != attacker.status.off_map
                        || (previous.is_some() && obj.owner_player_id != victim_owner)
                    {
                        return None;
                    }
                    let delta = obj.get_position() - center;
                    let distance = delta.x * delta.x + delta.z * delta.z;
                    if distance >= range * range {
                        return None;
                    }
                    matches!(
                        self.get_able_to_attack_specific_object(
                            attacker_id,
                            id,
                            AbleToAttackType::NewTarget,
                            from_player,
                        ),
                        CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                    )
                    .then_some(distance)
                },
            )
            .map(ObjectId)
    }

    /// Effective radii from this session's immutable catalog. Missing entries
    /// in an admitted catalog are not supplied by another world's store.
    pub(crate) fn receiving_weapon_radii(
        &self,
        name: &str,
    ) -> crate::game_logic::weapon_bootstrap::ReceivingWeaponRadii {
        use crate::game_logic::weapon_bootstrap::ReceivingWeaponRadii;
        match self.rules.combat_rules.weapon_definitions.as_ref() {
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
        let container = source.transit.contained_by.and_then(|id| self.host_object(id));
        source.weapon_bonus_fields_with_owned_extra(
            container,
            &self.rules.combat_rules.solo_weapon_bonus_set,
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
            Some(&self.rules.combat_rules.solo_weapon_bonus_set),
            source.orders.last_command_source,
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
            self.rules.combat_rules.weapon_definitions.as_ref().and_then(|definitions| {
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
        let weapon = object.armament.slot(slot)?;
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
        match self.rules.combat_rules.weapon_definitions.as_ref() {
            Some(definitions) => definitions
                .get(&name.trim().to_ascii_lowercase())
                .map_or(0.0, |weapon| weapon.continue_attack_range.max(0.0)),
            None => crate::game_logic::weapon_bootstrap::seed_continue_attack_range_for(name),
        }
    }

}
