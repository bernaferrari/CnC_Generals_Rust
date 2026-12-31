//! Lockstep and recorder checksum of the authoritative Main simulation, never
//! Core runtime.
//!
//! Uses C++ `XferCRC` (`WordCrc`) and follows `GameLogic::getCRC(CRC_RECALC)`
//! (`GameLogic.cpp:3988-4098`) section order without hashing `self.frame`:
//! 1. `MARKER:Objects` — objects in `m_objList` (`ordered_ids`) order, starting
//!    with C++ `Object::crc` fields (`m_privateStatus`, 3x4 `Matrix3D`, `m_id`,
//!    upgrades, experience, health, weapon bonus condition, damage scalar, and
//!    weapons) followed by authoritative Main combat/movement/production state.
//! 2. `GetGameLogicRandomSeedCRC()` — exact C++ byte-CRC over the six ADC seed
//!    words written as one `u32`.
//! 3. `MARKER:ThePartitionManager` — `ShroudManager` cells (`PartitionCell::crc`)
//!    and `PartitionManager` registrations/reveals.
//! 4. `MARKER:ThePlayerList` — player count, `BattlePlanBonuses`, skill/science
//!    points, and authoritative Main economy/power/tech fields.
//! 5. `MARKER:TheAI` — `PathfindingSystem`, `TAiData` override layers, and
//!    `AIGroup` memberships.

use super::super::*;
use game_engine::common::crc::{Crc, WordCrc};
use game_engine::common::system::critical_section::lock_or_recover;
use generals_sim::weapon::{Weapon, WeaponInstanceState};

impl GameLogic {
    /// GameLogic.cpp:3625–3652 samples the world before command dispatch.
    /// A second dispatch in the same frame must keep the first sample.
    pub(in crate::game_logic) fn recorder_crc(&self) -> u32 {
        if self
            .timing
            .replay_pending
            .logic_crc_due_owned(self.timing.frame)
        {
            self.logic_crc()
        } else {
            0
        }
    }

    /// Read only this match. No callbacks, draws, or ambient simulation lookup.
    pub(crate) fn logic_crc(&self) -> u32 {
        self.logic_crc_in_order(self.objects.ordered_ids())
    }

    /// The checksum taken apart: one line per object, in roster order.
    #[cfg(all(feature = "network", feature = "game_client"))]
    pub(crate) fn mismatch_report(&self) -> String {
        use std::fmt::Write as _;
        let mut out = format!("frame {} world {:08x}\n", self.timing.frame, self.logic_crc());
        for id in self.objects.ordered_ids() {
            let object = &self.objects[id];
            let mut crc = WordCrc::new();
            write_object_crc(&mut crc, object);
            let at = object.get_position();
            let _ = writeln!(
                out,
                "{} {} {:08x} at {:08x} {:08x} {:08x} health {:08x}",
                id.0,
                object.identity.template_name,
                crc.digest(),
                at.x.to_bits(),
                at.y.to_bits(),
                at.z.to_bits(),
                object.active_body_ledger.health.current.to_bits(),
            );
        }
        out
    }

    // Save/load prepends each admitted object (GameLogic.cpp:3867).
    // Compare the same fields in ID order only in differential tests.
    #[cfg(test)]
    pub(crate) fn continuation_crc(&self) -> u32 {
        let mut ids = self.objects.ordered_ids().to_vec();
        ids.sort_unstable_by_key(|id| id.0);
        self.logic_crc_in_order(&ids)
    }

    fn logic_crc_in_order(&self, ids: &[ObjectId]) -> u32 {
        let mut crc = WordCrc::new();

        crc.write_ascii("MARKER:Objects");
        for &id in ids {
            let object = &self.objects[&id];
            write_object_crc(&mut crc, object);
        }

        let mut seed_crc = Crc::new();
        for word in self.timing.logic_random.seed_words() {
            seed_crc.compute_single(&word);
        }
        crc.write_u32(seed_crc.get());

        crc.write_ascii("MARKER:ThePartitionManager");
        // A poisoned lock must never silently remove the cell stream.
        lock_or_recover(self.services.world_services.shroud()).write_crc(&mut crc);
        self.partition_manager.write_crc(&mut crc);

        crc.write_ascii("MARKER:ThePlayerList");
        crc.write_i32(self.roster.players.len() as i32);
        // The roster's numeric slot order is the checksum order.
        for player in self.roster.players.values() {
            write_player_crc(&mut crc, player, &self.special_ops.tactical_powers.battle_plans);
        }

        crc.write_ascii("MARKER:TheAI");
        self.pathfinding_system.write_crc(&mut crc);
        self.definitions.map_definitions.ai_definitions.fold_crc(&mut crc);
        for group_id in self.roster.ai_groups.group_ids_sorted() {
            crc.write_ascii("MARKER:AIGroup");
            let members = self.ai_group_members(group_id);
            for member in &members {
                crc.write_u32(member.0);
            }
            crc.write_u32(members.len() as u32);
            crc.write_u32(0); // C++ INVALID_ID (unused legacy leader)
            crc.write_f32(0.0);
            crc.write_bool(false);
            crc.write_u32(group_id);
        }

        // Rust-only rules never alter a Classic checksum. Peers that disagree
        // about Enhanced motion desynchronize on the first frame.
        if self.rules.motion_rules.enhanced() {
            crc.write_ascii("MARKER:EnhancedMotion");
            self.write_crew_crc(&mut crc);
            self.economy.income.oil_derricks.write_crc(&mut crc);
            if !self.battle.environment.landscape.is_empty() {
                crc.write_u32(u32::from_le_bytes(*b"LAND"));
                self.battle.environment.landscape.fingerprint(|word| crc.write_u32(word));
            }
            if !self.battle.environment.atmosphere.is_empty() {
                crc.write_ascii("MARKER:Atmosphere");
                crc.write_u32(self.battle.environment.atmosphere.fronts().len() as u32);
                for f in self.battle.environment.atmosphere.fronts() {
                    for x in f
                        .origin
                        .to_array()
                        .into_iter()
                        .chain([f.core, f.strength, f.radius])
                    {
                        crc.write_u32(x.to_bits());
                    }
                    crc.write_u32(f.owner);
                    crc.write_u32(f.age as u32);
                    crc.write_bool(f.nuclear);
                }
                crc.write_u32(self.battle.environment.atmosphere.losses().len() as u32);
                for l in self.battle.environment.atmosphere.losses() {
                    crc.write_u32(l.x as u32);
                    crc.write_u32(l.z as u32);
                    crc.write_u32(l.level as u32);
                    crc.write_u32(l.missing.to_bits());
                    crc.write_bool(l.water);
                }
                crc.write_u32(self.battle.environment.atmosphere.parcels().len() as u32);
                for p in self.battle.environment.atmosphere.parcels() {
                    for v in p
                        .center
                        .to_array()
                        .into_iter()
                        .chain(p.velocity.to_array())
                        .chain([p.radius, p.heat, p.vapor, p.smoke])
                    {
                        crc.write_u32(v.to_bits());
                    }
                    crc.write_u32(p.ceiling.map_or(u32::MAX, f32::to_bits));
                }
            }
            if let Some(surface) = &self.battle.environment.ground_surface {
                crc.write_u32(surface.checksum);
                let rain = self.sky().rain;
                if rain > 0. || !surface.moisture.is_dry() {
                    crc.write_ascii("MARKER:SurfaceMoisture");
                    crc.write_u32(rain.to_bits());
                    for wetness in surface.moisture.values() {
                        crc.write_u32(wetness.to_bits());
                    }
                }
            }
        }

        crc.digest()
    }
}

fn write_object_crc(crc: &mut WordCrc, object: &Object) {
    // --- C++ Object::crc core fields (Object.cpp:3880-3992) ---
    let private_status = u8::from(object.status.effectively_dead)
        | (u8::from(object.is_undetected_defector()) << 1)
        | (u8::from(object.is_private_captured()) << 2)
        | (u8::from(object.status.off_map) << 3);
    crc.write_u8(private_status);
    crc.write_matrix3d_from_cols(object.get_transform_matrix().to_cols_array());
    crc.write_u32(object.id.0);

    write_sorted_string_set(crc, &object.armament.upgrades.completed_object_upgrades);
    write_sorted_string_set(crc, &object.armament.upgrades.applied_upgrades);

    crc.write_f32(object.veterancy.experience.current);
    crc.write_i32(object.veterancy.experience.level as i32);

    crc.write_f32(object.active_body_ledger.health.current);
    crc.write_f32(object.active_body_ledger.health.maximum);
    crc.write_u32(object.weapon_bonus_condition_flags().bits() as u32);
    crc.write_f32(object.armament.upgrades.body_damage_scalar);

    let weapon_slots: [(u32, Option<&Weapon>, &WeaponInstanceState, bool); 3] = [
        (
            0,
            object.armament.weapon.as_ref(),
            &object.armament.firing.weapon_instances[0],
            object.armament.firing.leech_range_active_primary,
        ),
        (
            1,
            object.armament.secondary_weapon.as_deref(),
            &object.armament.firing.weapon_instances[1],
            object.armament.firing.leech_range_active_secondary,
        ),
        (
            2,
            object.armament.tertiary_weapon.as_deref(),
            &object.armament.firing.weapon_instances[2],
            object.armament.firing.leech_range_active_tertiary,
        ),
    ];
    for (slot, weapon, instance, leech_active) in weapon_slots {
        crc.write_bool(weapon.is_some());
        if let Some(weapon) = weapon {
            write_weapon_slot_crc(
                crc,
                slot,
                weapon,
                instance,
                leech_active,
                object.armament.firing.max_shots_to_fire,
            );
        }
    }

    // --- Authoritative Main simulation state ---
    write_option_u32(crc, object.owner_player_id);
    crc.write_u8(object.team as u8);

    crc.write_u64(object.core.object_status_bits);
    let core_flags = u8::from(object.core.selectable)
        | (u8::from(object.core.script_unsellable) << 1)
        | (u8::from(object.core.single_use_command_used) << 2)
        | (u8::from(object.core.script_unstealthed) << 3)
        | (u8::from(object.core.script_targetable) << 4);
    crc.write_u8(core_flags);

    let status_flags = pack_status_flags(&object.status);
    crc.write_u32(status_flags);
    crc.write_u32(object.status.disabled.until.hacked);
    crc.write_u32(object.status.disabled.until.emp);
    crc.write_u32(object.status.disabled.until.paralyzed);

    crc.write_f32(object.work.construction.percent);

    write_option_object_id(crc, object.targeting.target);
    write_option_vec3(crc, object.targeting.target_location);
    crc.write_bool(object.targeting.force_attack);
    crc.write_u8(object.armament.firing.active_weapon_slot);
    crc.write_u8(object.armament.firing.weapon_lock_type as u8);
    crc.write_u8(object.armament.firing.weapon_lock_slot);
    crc.write_u32(object.armament.upgrades.weapon_condition_flags);

    // Rigid contacts can change momentum before the next pose is published.
    write_vec3(crc, object.physical_velocity());
    if object.motion.physics.pending_velocity_change != glam::Vec3::ZERO {
        crc.write_ascii("Physics:Impulse");
        write_vec3(crc, object.motion.physics.pending_velocity_change);
    }
    write_option_vec3(crc, object.movement.target_position);
    write_option_vec3(crc, object.motion.navigation.requested_destination);
    write_option_vec3(crc, object.motion.navigation.path_goal_position);
    write_option_vec3(crc, object.motion.navigation.pending_move);
    crc.write_bool(object.movement.path.blocked_by_ally);
    let path_nodes = object.movement.path.nodes();
    crc.write_u32(path_nodes.len() as u32);
    for node in path_nodes {
        write_vec3(crc, node.position);
        crc.write_u8(node.layer.unwrap_or(u8::MAX));
    }
    write_option_u32(crc, object.movement.path_cursor.previous().map(|i| i as u32));
    write_option_u32(crc, object.movement.path_cursor.current().map(|i| i as u32));

    write_option_object_id(crc, object.transit.contained_by);
    crc.write_u32(object.transit.occupants.len() as u32);
    for occupant in &object.transit.occupants {
        crc.write_u32(occupant.0);
    }

    crc.write_bool(object.work.building_data.is_some());
    if let Some(building) = &object.work.building_data {
        crc.write_bool(building.production_paused);
        write_option_vec3(crc, building.rally_point);
        crc.write_u32(building.garrisoned_units.len() as u32);
        for unit in &building.garrisoned_units {
            crc.write_u32(unit.0);
        }
        crc.write_u32(building.production_queue.len() as u32);
        for item in &building.production_queue {
            crc.write_ascii(&item.template_name);
            crc.write_u32(item.construction_frames);
            crc.write_u32(item.quantity_total);
            crc.write_u32(item.quantity_produced);
            crc.write_bool(item.is_upgrade());
        }
    }
}

fn write_weapon_slot_crc(
    crc: &mut WordCrc,
    slot: u32,
    weapon: &Weapon,
    instance: &WeaponInstanceState,
    leech_active: bool,
    max_shots_to_fire: i32,
) {
    crc.write_u32(slot);
    write_option_u32(crc, weapon.ammo);
    crc.write_u32(weapon.next_fire_frame);
    crc.write_u32(weapon.reload_started_frame);
    crc.write_u32(weapon.last_fire_frame);
    crc.write_bool(weapon.reloading_clip);
    crc.write_bool(weapon.frame_clock_active);
    crc.write_u8(weapon.frame_clock_status as u8);
    crc.write_i32(max_shots_to_fire);
    crc.write_u8(instance.current_barrel);
    crc.write_u32(instance.shots_left_on_barrel);
    if let Some(scatter) = instance.scatter_targets() {
        let remaining = scatter.remaining();
        crc.write_u16(remaining.len() as u16);
        for &target in remaining {
            crc.write_i32(target);
        }
    } else {
        crc.write_u16(0);
    }
    crc.write_bool(leech_active);
}

fn write_player_crc(
    crc: &mut WordCrc,
    player: &Player,
    battle_plans: &crate::game_logic::host_strategy_center::HostBattlePlanRegistry,
) {
    // --- C++ Player::crc (Player.cpp:3939) ---
    let bonuses = battle_plans.current_battle_plan_bonuses_for_player(player.id);
    crc.write_bool(bonuses.is_some());
    if let Some(bonuses) = bonuses {
        bonuses.write_retail_crc_payload(crc);
    }
    crc.write_i32(player.skill_points);
    crc.write_i32(player.science_purchase_points);

    // --- Authoritative Main economy / power / tech state ---
    crc.write_u32(player.id);
    crc.write_u32(player.resources.supplies);
    crc.write_i32(player.power_available);
    crc.write_i32(player.power_produced);
    crc.write_i32(player.power_consumed);
    crc.write_u32(player.power_sabotaged_till_frame);
    let flags = u8::from(player.is_human)
        | (u8::from(player.is_alive) << 1)
        | (u8::from(player.is_observer) << 2)
        | (u8::from(player.can_build_units) << 3)
        | (u8::from(player.can_build_base) << 4)
        | (u8::from(player.units_should_hunt) << 5)
        | (u8::from(player.radar_disabled) << 6);
    crc.write_u8(flags);
    crc.write_u32(player.rank_level);
    crc.write_i32(player.alliance_team);
    crc.write_i32(player.radar_count);
    write_sorted_string_set(crc, &player.unlocked_sciences);
    write_sorted_string_set(crc, &player.completed_upgrades);
    write_sorted_string_set(crc, &player.queued_upgrades);
}

fn pack_status_flags(status: &ObjectStatus) -> u32 {
    let bits = [
        status.destroyed,
        status.death.started,
        status.death.keep_as_rubble,
        status.under_construction,
        status.sold,
        status.reconstructing,
        status.deployed,
        status.moving,
        status.attacking,
        status.weapon.firing,
        status.weapon.aiming,
        status.using_ability,
        status.airborne_target,
        status.stealthed,
        status.detected,
        status.disabled.underpowered,
        status.disabled.default,
        status.disabled.unmanned,
        status.disabled.hacked,
        status.disabled.emp,
        status.disabled.paralyzed,
        status.disabled.subdued,
        status.disabled.freefall,
        status.weapon.jammed,
        status.is_carbomb,
        status.hijacked,
        status.disguised,
        status.faerie_fire,
        status.booby_trapped,
        status.repulsor,
        status.no_collisions,
        status.masked,
    ];
    let mut packed = 0u32;
    for (idx, flag) in bits.into_iter().enumerate() {
        if flag {
            packed |= 1u32 << idx;
        }
    }
    packed
}

fn write_sorted_string_set(crc: &mut WordCrc, set: &std::collections::HashSet<String>) {
    crc.write_u32(set.len() as u32);
    if set.is_empty() {
        return;
    }
    if set.len() == 1 {
        if let Some(entry) = set.iter().next() {
            crc.write_u32(entry.len() as u32);
            crc.write_ascii(entry);
        }
        return;
    }
    let mut entries: Vec<&str> = set.iter().map(String::as_str).collect();
    entries.sort_unstable();
    for entry in entries {
        crc.write_u32(entry.len() as u32);
        crc.write_ascii(entry);
    }
}

fn write_vec3(crc: &mut WordCrc, v: glam::Vec3) {
    crc.write_f32(v.x);
    crc.write_f32(v.y);
    crc.write_f32(v.z);
}

fn write_option_vec3(crc: &mut WordCrc, v: Option<glam::Vec3>) {
    crc.write_bool(v.is_some());
    if let Some(v) = v {
        write_vec3(crc, v);
    }
}

fn write_option_u32(crc: &mut WordCrc, v: Option<u32>) {
    crc.write_bool(v.is_some());
    if let Some(v) = v {
        crc.write_u32(v);
    }
}

fn write_option_object_id(crc: &mut WordCrc, v: Option<ObjectId>) {
    write_option_u32(crc, v.map(|id| id.0));
}
