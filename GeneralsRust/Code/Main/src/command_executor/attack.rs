//! Attack, guard, stop, attitude, and weapon-set/lock commands.
#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use crate::command_system::{
    CommandResult, CommandType, DropTarget, GameCommand, GuardTarget, PowerTarget,
    SpecialPowerType, WeaponSlot, WeaponTarget,
};
use crate::game_logic::game_logic::AudioEventRequest;
use crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER;
use crate::game_logic::{
    AIState, AbleToAttackType, CanAttackResult, GameLogic, KindOf, ObjectId, ObjectType,
    PendingSpecialAbility, Resources, Team, radar_notifications::RadarKind,
};
use crate::localization;
use crate::ui::audio::translate_audio_event;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::game_common::Relationship;
use glam::Vec3 as LogicCoord3D;
use glam::Vec3;
use log::{debug, warn};
use std::collections::{HashMap, HashSet};

/// A rider may fire through a carrier without accepting a direct player
/// order. Only the latter can replace the rider's own planned route.
pub(super) fn direct_attack_member(actor: &crate::game_logic::Object) -> bool {
    actor.is_alive()
        && !actor.status.disabled_held
        && !actor.orders.forbid_player_commands
        && !actor.refuses_ai_orders()
}

impl<'a> CommandExecutor<'a> {
    /// C++ AIGroup::setWeaponSetFlag.
    pub(crate) fn execute_set_weapon_set_flag(
        &mut self,
        units: &[ObjectId],
        flag: u8,
        enabled: bool,
    ) -> CommandResult {
        let mut any = false;
        for &unit_id in units {
            // Weapon-set flag via GameLogic authority API.
            if self
                .game_logic
                .unit_command_set_weapon_set_flag(unit_id, flag, enabled)
            {
                any = true;
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    /// C++ AIAttackFollowWaypointPathState residual —
    /// follow path while able to auto-engage (attack-move along waypoints).
    pub(crate) fn execute_attack_follow_waypoint_path(
        &mut self,
        units: &[ObjectId],
        waypoints: &[Vec3],
        exact: bool,
        as_team: bool,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // Promote attack-path via GameLogic unit_command_promote_attack_path.
        let path_res = self.execute_follow_waypoint_path(units, waypoints, exact, as_team)?;
        if !matches!(path_res, CommandResult::Success) {
            return Ok(path_res);
        }
        // Promote movers that can attack into AttackMoving + is_attack_path.
        for &unit_id in units {
            let _ = self.game_logic.unit_command_promote_attack_path(unit_id);
        }
        Ok(CommandResult::Success)
    }

    /// C++ AIGroup::groupAttackTeam — persistent `aiAttackTeam` (`AIGroup.cpp:2179-2193`).
    /// Victim pick is C++ `AIAttackSquadState::chooseVictim` (`AIStates.cpp:5904-5988`)
    /// on live host objects (CMD_FROM_PLAYER → Hard).
    pub(crate) fn execute_attack_team(
        &mut self,
        units: &[ObjectId],
        team_code: u8,
        max_shots: i32,
    ) -> CommandResult {
        use crate::game_logic::Team;
        let enemy_team = match team_code {
            0 => Team::GLA,
            1 => Team::USA,
            2 => Team::China,
            _ => return CommandResult::InvalidTarget,
        };
        // The command wire value only carries the faction. C++ AIGroup.cpp
        // stores the `Team*` in AIAttackSquadState; the persistent priority
        // tag is the faction name. Named live squads still steer re-acquire
        // via choose_attack_team_victim below.
        let enemy_team_name = self.game_logic.attack_team_identity_for_faction(enemy_team);
        let roster = AttackRoster::read(self.game_logic, &enemy_team_name);
        let tag = attack_team_persist_tag(enemy_team.get_name());
        let force_normal = self.target_policy.map_or_else(
            || self.game_logic.receiving_choose_victim_uses_normal(),
            |interpreter| interpreter.frame().choose_victim_always_uses_normal,
        );
        let mut any = false;
        for &unit_id in units {
            if self.game_logic.unit_refuses_ai_orders(unit_id) {
                continue;
            }
            let (alive, skip_struct, my_team) = match self.game_logic.host_object(unit_id) {
                Some(unit) => (
                    unit.is_alive(),
                    unit.is_kind_of(crate::game_logic::KindOf::Structure) && !unit.can_attack(),
                    unit.team,
                ),
                None => continue,
            };
            if !alive || skip_struct || my_team == enemy_team {
                continue;
            }
            let victim = self.game_logic.pick_squad_member(unit_id, &roster, true, force_normal);
            if let Some(unit) = self.game_logic.host_object_mut(unit_id) {
                unit.set_max_shots_to_fire(max_shots);
                unit.set_auto_acquire_when_idle(true);
                unit.orders.attack_priority_set = Some(tag.clone());
            }
            any = true;
            if let Some(tid) = victim {
                let _ = self.game_logic.unit_command_attack_soft(unit_id, tid);
                if let Some(unit) = self.game_logic.host_object_mut(unit_id) {
                    unit.set_max_shots_to_fire(max_shots);
                    unit.set_auto_acquire_when_idle(true);
                    unit.orders.attack_priority_set = Some(tag.clone());
                }
                let tpos = self.game_logic.host_object(tid).map(|o| o.get_position());
                if let Some(pos) = tpos {
                    let _ = self.path_to_goal_with_state(unit_id, pos, AIState::Attacking);
                }
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    // === Combat Commands ===

    pub(crate) fn execute_attack(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // Attack last-writes via GameLogic unit_command_attack.
        self.execute_group_attack_object(units, target_id, false)
    }

    pub(super) fn execute_attack_object(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_attack(units, target_id)
    }

    pub(super) fn execute_force_attack(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // Force-attack last-writes via GameLogic unit_command_force_attack.
        self.execute_group_attack_object(units, target_id, true)
    }

    /// C++ AIGroup::groupAttackObjectPrivate (AIGroup.cpp:2100-2173).
    fn execute_group_attack_object(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
        forced: bool,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let Some(target) = self.game_logic.host_object(target_id) else {
            return Ok(CommandResult::InvalidTarget);
        };
        // A queued attack can outlive its victim. Reject it before forwarding
        // to passengers and locked spawn children, which can force-fire.
        if !target.is_alive() || target.status.destroyed {
            return Ok(CommandResult::TargetDestroyed);
        }

        let any_attacker = self.order_group_attack_object(units, target_id, forced, -1, false)?;

        if any_attacker {
            // VoiceAttack/VoiceAttackAir is input-translation feedback
            // (`CommandXlat.cpp:1004-1010`); admission emits it.
            Ok(CommandResult::Success)
        } else {
            Ok(CommandResult::CannotAttackTarget)
        }
    }

    /// The shared member pass of `groupAttackObjectPrivate`
    /// (AIGroup.cpp:2100-2174): passengers, then locked spawn roster, then
    /// the member itself, ordered near-to-far. `max_shots` carries the
    /// finite DoWeapon limit through every branch (-1 is the unlimited
    /// ordinary order). `specialty` (DoWeapon only) runs the worker
    /// mine-attack supply drop at each accepted order site so skipped HELD
    /// members keep their cargo.
    pub(super) fn order_group_attack_object(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
        forced: bool,
        max_shots: i32,
        specialty: bool,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(target) = self.game_logic.host_object(target_id) else {
            return Ok(false);
        };
        let target_pos = target.get_position();
        let ordinary_attack = !forced && !specialty;

        // Skip DISABLED_HELD riders; sort remaining near-to-far to the victim.
        let mut ordered: Vec<(ObjectId, f32)> = Vec::new();
        for &unit_id in units {
            let Some(unit) = self.game_logic.host_object(unit_id) else {
                continue;
            };
            if ordinary_attack && !direct_attack_member(unit)
                || !ordinary_attack && unit.status.disabled_held
            {
                continue;
            }
            // The target may have changed hands since the click. Check each
            // team's live relationship before passengers or locked spawns
            // receive the order. Locked spawns would otherwise force-fire.
            if ordinary_attack
                && (target.owner_player_id == Some(self.current_player_id)
                    || self.game_logic.object_relationship(unit, target) == Relationship::Allies)
            {
                continue;
            }
            let p = unit.get_position();
            let d = (p.x - target_pos.x).hypot(p.z - target_pos.z);
            ordered.push((unit_id, d));
        }
        ordered.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));

        let mut any_attacker = false;

        for (unit_id, _) in ordered {
            let contain_owner = self.game_logic.redirected_containment_owner(unit_id);
            let (may_fire, helix_rider) = self.game_logic.host_object(contain_owner).map(|owner| {
                let nested = ((owner.is_overlord_style_container() || owner.transit.passengers.is_helix_transport)
                    && owner.transit.contained_by.is_some())
                    || owner.transit.contained_by.and_then(|id| self.game_logic.host_object(id))
                        .is_some_and(|outer| outer.is_overlord_style_container() && outer.transit.contained_by.is_some());
                let ordinary = !nested && if owner.is_garrison_contain() {
                    !owner.is_subdued_disabled()
                } else {
                    owner.transit.passengers.passengers_allowed_to_fire
                };
                let rider = if owner.transit.passengers.is_helix_transport && owner.transit.contained_by.is_none() {
                    owner.transit.passengers.overlord_portable_occupant
                } else {
                    None
                };
                (ordinary, rider)
            }).unwrap_or((false, None));
            if may_fire || helix_rider.is_some() {
                for passenger in self.game_logic.contained_units_for_interface(unit_id) {
                    if !may_fire && helix_rider != Some(passenger) {
                        continue;
                    }
                    let attack_type = if forced {
                        AbleToAttackType::NewTargetForced
                    } else {
                        AbleToAttackType::NewTarget
                    };
                    if !self.game_logic.host_object(passenger)
                        .is_some_and(|object| object.has_ai_update_interface())
                        || !matches!(
                            self.game_logic.get_able_to_attack_specific_object(
                                passenger, target_id, attack_type, forced,
                            ),
                            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                        )
                    {
                        continue;
                    }
                    let ok = if forced {
                        self.game_logic.unit_command_force_attack_with_effects(
                            passenger, target_id, &mut self.ui,
                        )?
                    } else {
                        self.game_logic.unit_command_attack_with_shots_and_effects(
                            passenger, target_id, max_shots, &mut self.ui,
                        )?
                    };
                    if ok {
                        any_attacker = true;
                        if specialty {
                            self.game_logic.drop_worker_supply_after_mine_attack(
                                passenger,
                                &mut self.ui,
                            );
                        }
                    }
                }
            }
            // SpawnBehavior::orderSlavesToAttackTarget always uses force
            // attack, even when the group's own order is not forced.
            any_attacker |= self
                .game_logic
                .order_spawn_children_to_attack_target(
                    unit_id,
                    target_id,
                    max_shots,
                    HUNT_CMD_FROM_PLAYER,
                    &mut self.ui,
                )? != 0;
            if unit_id == target_id {
                continue;
            }
            // A transport may issue valid passenger orders even if the
            // transport itself has no weapon for this target.
            let ok = if forced {
                self.game_logic.unit_command_force_attack_with_effects(
                    unit_id,
                    target_id,
                    &mut self.ui,
                )?
            } else {
                self.game_logic.unit_command_attack_with_shots_and_effects(
                    unit_id,
                    target_id,
                    max_shots,
                    &mut self.ui,
                )?
            };
            if ok {
                any_attacker = true;
                self.game_logic.order_to_ram(unit_id, target_id);
                if specialty {
                    self.game_logic
                        .drop_worker_supply_after_mine_attack(unit_id, &mut self.ui);
                }
                continue;
            }
            // The weapon authority rejected this member. A fallback target
            // would overwrite its work or bypass weapon and visibility checks.
            if ordinary_attack || self.game_logic.needs_runway_departure(unit_id) {
                continue;
            }
            let has_ai = self
                .game_logic
                .host_object(unit_id)
                .is_some_and(|u| u.is_mobile() || u.can_attack());
            if !has_ai {
                continue;
            }
            if self
                .game_logic
                .set_owned_fallback_attack_target_with_effects(
                    unit_id,
                    target_id,
                    forced,
                    max_shots,
                    &mut self.ui,
                )
            {
                any_attacker = true;
                if specialty {
                    self.game_logic
                        .drop_worker_supply_after_mine_attack(unit_id, &mut self.ui);
                }
            }
        }
        Ok(any_attacker)
    }

    /// C++ AIGroup::groupGuardArea residual — polygon trigger when named, else circle.
    #[cfg(test)]
    pub(crate) fn execute_guard_area(
        &mut self,
        units: &[ObjectId],
        center: Vec3,
        radius: f32,
        mode: crate::game_logic::GuardMode,
        polygon_name: Option<&str>,
    ) -> CommandResult {
        let (center, radius) = if let Some(name) = polygon_name.filter(|n| !n.is_empty()) {
            if let Some((c, r, _)) = self.game_logic.host_named_guard_area_polygon(name) {
                (c, if r > 0.0 { r } else { radius })
            } else {
                (center, radius)
            }
        } else {
            (center, radius)
        };
        // Guard area radius last-write via unit_command_set_guard_radius.
        let res = self.execute_guard(
            units,
            &crate::command_system::GuardTarget::Position(center),
            mode,
        );
        if matches!(res, CommandResult::Success) {
            let r = radius.max(80.0);
            for &id in units {
                let _ = self.game_logic.unit_command_set_guard_radius(id, r);
                if let Some(name) = polygon_name.filter(|n| !n.is_empty()) {
                    if let Some(u) = self.game_logic.host_object_mut(id) {
                        u.set_guard_area_trigger(Some(name.to_string()));
                    }
                }
            }
        }
        res
    }

    /// C++ AIGroup::groupAttackPosition.
    /// `location` None → each unit attacks its own position.
    /// Orders fire-capable passengers when container allows passenger fire.
    pub(crate) fn execute_attack_ground(
        &mut self,
        units: &[ObjectId],
        location: Option<Vec3>,
        max_shots: i32,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let any = self.order_group_attack_position(units, location, max_shots, false)?;

        Ok(if any {
            // VoiceBombard/VoiceAttack is input-translation feedback
            // (`CommandXlat.cpp:1370-1374`); admission emits it.
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }

    /// The shared member pass of `groupAttackPosition`
    /// (AIGroup.cpp:2199-2256): passengers, then the locked spawn roster in
    /// m_spawnIDs order, then the member itself, in selection order.
    /// `max_shots` carries the finite DoWeapon limit (-1 unlimited).
    /// `specialty` (DoWeapon only) runs the worker mine-attack supply drop
    /// at each accepted order site.
    pub(super) fn order_group_attack_position(
        &mut self,
        units: &[ObjectId],
        location: Option<Vec3>,
        max_shots: i32,
        specialty: bool,
    ) -> generals_sim::GameLogicResult<bool> {
        let mut any = false;
        for &unit_id in units {
            let attack_pos = match location {
                Some(loc) => {
                    if !loc.x.is_finite() || !loc.z.is_finite() {
                        continue;
                    }
                    loc
                }
                None => match self.game_logic.host_object(unit_id) {
                    Some(u) => u.get_position(),
                    _ => continue,
                },
            };

            // C++ uses the owner's position for every passenger when location
            // is absent, and invokes passengers before slaves and the owner.
            let contain_owner = self.game_logic.redirected_containment_owner(unit_id);
            let (may_fire, helix_rider) = self.game_logic.host_object(contain_owner)
                .map(|owner| {
                    let nested = ((owner.is_overlord_style_container() || owner.transit.passengers.is_helix_transport)
                        && owner.transit.contained_by.is_some())
                        || owner.transit.contained_by.and_then(|id| self.game_logic.host_object(id))
                            .is_some_and(|outer| outer.is_overlord_style_container() && outer.transit.contained_by.is_some());
                    let ordinary = !nested && if owner.is_garrison_contain() {
                        !owner.is_subdued_disabled()
                    } else {
                        owner.transit.passengers.passengers_allowed_to_fire
                    };
                    let rider = if owner.transit.passengers.is_helix_transport && owner.transit.contained_by.is_none() {
                        owner.transit.passengers.overlord_portable_occupant
                    } else {
                        None
                    };
                    (ordinary, rider)
                }).unwrap_or((false, None));
            if may_fire || helix_rider.is_some() {
                for passenger in self.game_logic.contained_units_for_interface(unit_id) {
                    if !may_fire && helix_rider != Some(passenger) {
                        continue;
                    }
                    if self
                        .game_logic
                        .host_object(passenger)
                        .is_some_and(|o| o.has_ai_update_interface())
                        && matches!(
                            self.game_logic.get_able_to_use_weapon_against_target(
                                passenger,
                                None,
                                Some(attack_pos),
                                AbleToAttackType::NewTarget
                            ),
                            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                        )
                        && self
                            .game_logic
                            .unit_command_attack_position(passenger, attack_pos, max_shots)?
                    {
                        any = true;
                        if specialty {
                            self.game_logic.drop_worker_supply_after_mine_attack(
                                passenger,
                                &mut self.ui,
                            );
                        }
                    }
                }
            }

            // C++ sends the parent's attack position to each locked spawn in
            // m_spawnIDs order, before ordering the parent itself.
            let owner_birth = self.game_logic.host_object(unit_id).map(|owner| owner.display.visual_object_generation);
            let epoch = self.game_logic.host_visual_world_epoch();
            let children = self
                .game_logic
                .host_object(unit_id)
                .filter(|owner| GameLogic::spawn_behavior_orders_slaves(owner))
                .map(|owner| owner.life.spawn_behavior.child_births())
                .unwrap_or_default();
            for (child_id, birth) in children {
                if !owner_birth.is_some_and(|birth| self.game_logic.spawn_identity_matches(unit_id, birth, epoch)) { break; }
                let admitted = self
                    .game_logic
                    .host_object(unit_id)
                    .zip(self.game_logic.host_object(child_id))
                    .is_some_and(|(owner, child)| {
                        owner.spawn_behavior_child_birth_matches(child_id, &birth, child)
                            && owner.life.spawn_behavior.contains_child(child_id, &birth)
                            && child.has_ai_update_interface()
                    });
                if admitted
                    && self
                        .game_logic
                        .unit_command_attack_position(child_id, attack_pos, max_shots)?
                {
                    any = true;
                }
            }

            let has_ai = self
                .game_logic
                .host_object(unit_id)
                .is_some_and(|unit| unit.has_ai_update_interface());
            let ordered = has_ai
                && self
                    .game_logic
                    .unit_command_attack_position(unit_id, attack_pos, max_shots)?;
            if ordered {
                any = true;
                if specialty {
                    self.game_logic
                        .drop_worker_supply_after_mine_attack(unit_id, &mut self.ui);
                }
            }
            // Face/path residual: movable units approach the ground point if far.
            let target_is_object = ordered
                && self
                    .game_logic
                    .host_object(unit_id)
                    .is_some_and(|unit| unit.targeting.target.is_some());
            let ground_goal = self
                .game_logic
                .host_object(unit_id)
                .and_then(|unit| unit.targeting.target_location)
                .unwrap_or(attack_pos);
            let need_approach = if !has_ai || target_is_object {
                None
            } else {
                self.game_logic.host_object(unit_id).and_then(|unit| {
                    if !unit.can_move() {
                        return None;
                    }
                    let pos = unit.get_position();
                    let dist = (pos.x - ground_goal.x).hypot(pos.z - ground_goal.z);
                    let range = unit.armament.weapon.as_ref().map(|w| w.range).unwrap_or(50.0);
                    if dist > range.max(20.0) {
                        Some(ground_goal)
                    } else {
                        None
                    }
                })
            };
            if let Some(dest) = need_approach {
                let _ = self.path_to_goal_with_state(unit_id, dest, AIState::AttackingGround);
            }
        }
        Ok(any)
    }

    /// S issues the C++ groupIdle member pass for each selection entry
    /// (AIGroup.cpp:2026-2087): member aiIdle — or its contained riders when
    /// the member has no AI interface — then the exact SpawnBehavior child
    /// roster, regardless of SlavesHaveFreeWill.
    pub(crate) fn execute_stop(
        &mut self,
        units: &[ObjectId],
    ) -> generals_sim::GameLogicResult<CommandResult> {
        for &id in units.iter() {
            // C++ AIGroup.cpp:2057-2060: each eligible stealth member consumes
            // one shared logic-stream draw inside the mood-delay authority.
            self.game_logic.idle_group_member_with_effects(
                id,
                crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER,
                true,
                &mut self.ui,
            )?;
        }
        Ok(CommandResult::Success)
    }

    pub(crate) fn execute_guard(
        &mut self,
        units: &[ObjectId],
        target: &GuardTarget,
        mode: crate::game_logic::GuardMode,
    ) -> CommandResult {
        // Guard last-writes via GameLogic unit_command_guard_full.
        // C++ AIGroup::groupGuardPosition/Object — leftover AI interface only.
        // Structures/turrets/stunned still scan; no canMove/Immobile/Structure gate.
        const GUARD_MIN_RADIUS: f32 = 80.0;
        let mut any = false;
        for &unit_id in units {
            let (can, vision, weapon_r, movable) = match self.game_logic.host_object(unit_id) {
                Some(unit) if self.game_logic.host_unit_can_guard(unit_id) => {
                    let wr = unit
                        .armament.weapon
                        .as_ref()
                        .map(|w| w.range)
                        .or_else(|| unit.armament.secondary_weapon.as_deref().map(|w| w.range))
                        .unwrap_or(0.0);
                    (true, unit.sensors.vision.vision_range, wr, unit.can_move())
                }
                _ => (false, 0.0, 0.0, false),
            };
            if !can {
                continue;
            }
            if self
                .game_logic
                .host_object(unit_id)
                .is_some_and(|u| u.orders.forbid_player_commands)
            {
                continue;
            }

            let target_pos = match target {
                GuardTarget::Position(pos) => Some(*pos),
                GuardTarget::Object(target_id) => self
                    .game_logic
                    .host_object(*target_id)
                    .filter(|o| o.is_alive())
                    .map(|o| o.get_position()),
            };

            let guard_radius = vision.max(weapon_r).max(GUARD_MIN_RADIUS);
            let (position, obj_target) = match target {
                GuardTarget::Position(pos) => (Some(*pos), None),
                GuardTarget::Object(target_id) => (None, Some(*target_id)),
            };
            if !self.game_logic.unit_command_guard_full(
                unit_id,
                position,
                obj_target,
                guard_radius,
                mode,
            ) {
                continue;
            }

            if movable {
                match target {
                    GuardTarget::Position(pos) => {
                        let _ = self.path_to_goal_with_state(unit_id, *pos, AIState::GuardingArea);
                    }
                    GuardTarget::Object(_) => {
                        if let Some(pos) = target_pos {
                            let _ =
                                self.path_to_goal_with_state(unit_id, pos, AIState::GuardingObject);
                        }
                    }
                }
            }
            any = true;
        }
        if any {
            // VoiceGuard is input-translation feedback
            // (`CommandXlat.cpp:630-635`); admission emits it.
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    pub(super) fn execute_set_attitude(
        &mut self,
        units: &[ObjectId],
        attitude: crate::game_logic::host_strategy_center::HostAiAttitude,
    ) -> CommandResult {
        let mut any = false;
        for &unit_id in units {
            // AI attitude via GameLogic authority API.
            if self
                .game_logic
                .unit_command_set_ai_attitude(unit_id, attitude)
            {
                any = true;
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    /// C++ AIGroup::setWeaponLockForGroup.
    pub(crate) fn execute_set_weapon_lock(
        &mut self,
        units: &[ObjectId],
        slot: u8,
        lock_type_code: u8,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // Weapon lock via GameLogic unit_command_set_weapon_lock.
        use crate::game_logic::WeaponLockType;
        let lock_type = match lock_type_code {
            1 => WeaponLockType::LockedTemporarily,
            2 => WeaponLockType::LockedPermanently,
            _ => WeaponLockType::NotLocked,
        };
        let mut any = false;
        for &unit_id in units {
            if self.game_logic.unit_command_set_weapon_lock_with_effects(
                unit_id,
                slot,
                lock_type,
                &mut self.ui,
            )? {
                any = true;
            }
        }
        Ok(if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }

    /// C++ AIGroup::releaseWeaponLockForGroup.
    pub(crate) fn execute_release_weapon_lock(
        &mut self,
        units: &[ObjectId],
        lock_type_code: u8,
    ) -> CommandResult {
        // Release weapon lock via GameLogic authority API.
        use crate::game_logic::WeaponLockType;
        let lock_type = match lock_type_code {
            1 => WeaponLockType::LockedTemporarily,
            _ => WeaponLockType::LockedPermanently,
        };
        let mut any = false;
        for &unit_id in units {
            if self
                .game_logic
                .unit_command_release_weapon_lock(unit_id, lock_type)
            {
                any = true;
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    /// C++ `AIGroup::groupAttackArea` + `AIAttackAreaState` — stay in the area
    /// machine and rescan with polygon / AttackPriorityInfo.
    pub(crate) fn execute_attack_area(
        &mut self,
        units: &[ObjectId],
        center: Vec3,
        radius: f32,
        polygon_name: Option<&str>,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let Some((center, radius, polygon)) =
            resolve_attack_area(self.game_logic, center, radius, polygon_name)
        else {
            return Ok(CommandResult::InvalidLocation);
        };
        let tag = attack_area_persist_tag(center, radius, polygon_name);
        let mut any = false;
        for &unit_id in units {
            if self.game_logic.unit_refuses_ai_orders(unit_id) {
                continue;
            }
            let (alive, can_move) = {
                let Some(unit) = self.game_logic.host_object(unit_id) else {
                    continue;
                };
                (unit.is_alive(), unit.can_move())
            };
            // C++ groupAttackArea: every member with AI (AIGroup.cpp:2545-2551).
            if !alive {
                continue;
            }
            if let Some(u) = self.game_logic.host_object_mut(unit_id) {
                u.set_auto_acquire_when_idle(true);
                u.orders.attack_priority_set = Some(tag.clone());
            }
            any = true;
            if let Some(enemy_id) =
                self.game_logic.find_attack_area_victim(
                    unit_id, center, radius, polygon.as_ref(), true, None,
                )
            {
                self.execute_attack_object(&[unit_id], enemy_id)?;
                if let Some(u) = self.game_logic.host_object_mut(unit_id) {
                    u.orders.attack_priority_set = Some(tag.clone());
                    u.set_auto_acquire_when_idle(true);
                }
            } else if can_move {
                self.game_logic.unit_command_attack_move_to_with_effects(
                    unit_id, center, &mut self.ui,
                )?;
                if let Some(u) = self.game_logic.host_object_mut(unit_id) {
                    u.orders.attack_priority_set = Some(tag.clone());
                }
            }
        }
        if any {
            Ok(CommandResult::Success)
        } else {
            Ok(CommandResult::InvalidCommand)
        }
    }
}

const ATTACK_TEAM_PERSIST_PREFIX: &str = "AIGroup.AttackTeam.";
const ATTACK_AREA_PERSIST_PREFIX: &str = "AIGroup.AttackArea.";

impl crate::game_logic::Object {
    /// Area and team orders reserve these tags in the shared priority field.
    /// Ordinary authored target priorities survive even an explicit Stop.
    pub(crate) fn clear_persistent_attack_order(&mut self) {
        if self.orders.attack_priority_set.as_deref().is_some_and(|tag| {
            tag.starts_with(ATTACK_AREA_PERSIST_PREFIX) || tag.starts_with(ATTACK_TEAM_PERSIST_PREFIX)
        }) {
            self.orders.attack_priority_set = None;
        }
    }
}

fn attack_area_persist_tag(center: Vec3, radius: f32, polygon_name: Option<&str>) -> String {
    if let Some(name) = polygon_name.filter(|n| !n.is_empty()) {
        format!("{ATTACK_AREA_PERSIST_PREFIX}poly:{name}")
    } else {
        format!(
            "{ATTACK_AREA_PERSIST_PREFIX}circle:{},{},{}",
            center.x, center.z, radius
        )
    }
}

type AttackArea = (Vec3, f32, Option<game_engine::polygon_trigger::PolygonTrigger>);

fn parse_attack_area_persist(owner: &GameLogic, tag: &str) -> Option<AttackArea> {
    let tag = tag.strip_prefix(ATTACK_AREA_PERSIST_PREFIX)?;
    if let Some(name) = tag.strip_prefix("poly:") {
        return resolve_attack_area(owner, Vec3::ZERO, 1.0, Some(name));
    }
    let mut parts = tag.strip_prefix("circle:")?.split(',');
    let x: f32 = parts.next()?.parse().ok()?;
    let z: f32 = parts.next()?.parse().ok()?;
    let r: f32 = parts.next()?.parse().ok()?;
    resolve_attack_area(owner, Vec3::new(x, 0.0, z), r, None)
}

fn resolve_attack_area(
    owner: &GameLogic,
    center: Vec3,
    radius: f32,
    polygon_name: Option<&str>,
) -> Option<AttackArea> {
    if let Some(name) = polygon_name.filter(|n| !n.is_empty()) {
        // Re-resolve the driving map's polygon on every scan. The tag stores
        // its name, never a fallback center at the map origin.
        let (center, radius, trigger) = owner.host_named_guard_area_polygon(name)?;
        return Some((center, radius, Some(trigger)));
    }
    (center.is_finite() && radius.is_finite()).then_some((center, radius.max(1.), None))
}

fn attack_team_persist_tag(team_name: &str) -> String {
    format!("{ATTACK_TEAM_PERSIST_PREFIX}{}", team_name.trim())
}

fn parse_attack_team_persist(tag: Option<&str>) -> Option<&str> {
    let tag = tag?;
    let name = tag.strip_prefix(ATTACK_TEAM_PERSIST_PREFIX)?;
    (!name.trim().is_empty()).then_some(name)
}

impl crate::game_logic::GameLogic {
    /// AIGroup.cpp stores the concrete `Team*`; our wire tag may carry either
    /// the faction alias (`GLA`) or the C++ default instance name
    /// (`teamGLA`, Player.cpp). Resolve to whichever form live members
    /// answer to, preferring the literal needle so named squads never widen.
    pub(crate) fn canonical_attack_team_census_name(&self, name: &str) -> String {
        if name.starts_with("owned:") {
            return name.to_owned();
        }
        if !self.host_script_team_census_member_ids(name).is_empty() {
            return name.to_string();
        }
        Self::resolve_host_team_name(name)
            .map(|faction| format!("team{}", faction.get_name()))
            .unwrap_or_else(|| name.to_string())
    }
}

/// Read once per target squad during one group order or rescan. A fresh
/// census next pass reflects deaths, transfers and script changes without
/// keeping a second roster in the world.
struct AttackRoster(Vec<(ObjectId, Vec3, bool)>);

impl AttackRoster {
    fn read(world: &GameLogic, name: &str) -> Self {
        let mut live: Vec<_> = world.attack_team_member_ids(name).into_iter()
            .filter_map(|raw| world.host_object(ObjectId(raw)))
            .filter(|o| o.is_alive())
            .map(|o| (o.id, o.get_position(), o.status.off_map))
            .collect();
        live.sort_unstable_by_key(|row| row.0);
        live.dedup_by_key(|row| row.0);
        Self(live)
    }

    fn contains(&self, id: ObjectId) -> bool {
        self.0.binary_search_by_key(&id, |row| row.0).is_ok()
    }
}

impl crate::game_logic::GameLogic {
    /// Resolve a faction-only command operand to one concrete C++ Team
    /// instance. Stable ObjectID order mirrors the hard-difficulty squad pick.
    fn attack_team_identity_for_faction(&self, faction: crate::game_logic::Team) -> String {
        self.host_objects()
            .registered()
            .filter(|(_, candidate)| candidate.team == faction && candidate.is_alive())
            .min_by_key(|(id, _)| **id)
            .map(|(_, candidate)| {
                let name = candidate.identity.team_instance_name.trim();
                if name.is_empty() {
                    self.default_host_team_instance_name(candidate.owner_player_id, candidate.team)
                } else {
                    name.to_string()
                }
            })
            .unwrap_or_else(|| format!("team{}", faction.get_name()))
    }

    /// Session-authored orders retain the resolved Team identity, including
    /// an empty roster. They must never fall back to a faction-wide census.
    fn attack_team_member_ids(&self, name: &str) -> Vec<u32> {
        if let Some(raw) = name.strip_prefix("owned:") {
            let Ok(id) = raw.parse::<u32>() else {
                return Vec::new();
            };
            return self
                .team_factory
                .lock()
                .ok()
                .and_then(|factory| factory.instances().find_by_id(id))
                .and_then(|team| team.read().ok().map(|team| team.get_members().to_vec()))
                .unwrap_or_default();
        }
        self.host_script_team_census_member_ids(name)
    }

    /// C++ `AIAttackSquadState::chooseVictim` (`AIStates.cpp:5904-5988`) on live
    /// host objects. Does not consult leftover `OBJECT_REGISTRY`.
    pub(crate) fn choose_attack_team_victim(
        &self,
        unit_id: ObjectId,
        enemy_team_name: &str,
        from_player: bool,
    ) -> Option<ObjectId> {
        self.choose_attack_team_victim_with_policy(
            unit_id,
            enemy_team_name,
            from_player,
            self.receiving_choose_victim_uses_normal(),
        )
    }

    /// The synchronous ScriptEngine driver passes its live flag while its
    /// interpreter is loaned out of GameLogic. No policy is stored or replayed.
    pub(crate) fn choose_attack_team_victim_with_policy(
        &self,
        unit_id: ObjectId,
        enemy_team_name: &str,
        from_player: bool,
        force_normal: bool,
    ) -> Option<ObjectId> {
        let roster = AttackRoster::read(self, enemy_team_name);
        self.pick_squad_member(unit_id, &roster, from_player, force_normal)
    }

    fn pick_squad_member(
        &self,
        unit_id: ObjectId,
        roster: &AttackRoster,
        from_player: bool,
        force_normal: bool,
    ) -> Option<ObjectId> {
        use crate::ai::AIDifficulty;
        use crate::game_logic::host_strategy_center::HostAiAttitude;

        let me = self.host_object(unit_id)?;
        let owner_off_map = me.status.off_map;
        let origin = me.get_position();
        let owner_pid = me.owner_player_id;
        let attitude = me.ai_attitude();
        let last_dmg = me.condition.damage.last_damage_source;

        let is_ai_controller = owner_pid
            .map(|pid| !self.is_local_player(pid))
            .unwrap_or(false);
        if is_ai_controller {
            match attitude {
                HostAiAttitude::Sleep => return None,
                HostAiAttitude::Passive => return last_dmg,
                _ => {}
            }
        }

        let mut difficulty = owner_pid
            .and_then(|pid| self.host_ai_difficulty(pid))
            .unwrap_or_else(|| self.get_difficulty());
        if from_player {
            difficulty = AIDifficulty::Hard;
        }
        if force_normal {
            difficulty = AIDifficulty::Medium;
        }

        let live = &roster.0;
        match difficulty {
            AIDifficulty::Easy => {
                if live.is_empty() {
                    return None;
                }
                let hi = live.len().saturating_sub(1) as i32;
                let idx = self.timing.logic_random.next_int(0, hi) as usize;
                live.get(idx).map(|(id, _, _)| *id)
            }
            AIDifficulty::Medium => {
                let mut best: Option<(ObjectId, f32)> = None;
                for (id, pos, off) in live {
                    if *off != owner_off_map {
                        continue;
                    }
                    let dx = origin.x - pos.x;
                    let dz = origin.z - pos.z;
                    let d2 = dx * dx + dz * dz;
                    if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                        best = Some((*id, d2));
                    }
                }
                best.map(|(id, _)| id)
            }
            AIDifficulty::Hard => live.first().map(|(id, _, _)| *id),
        }
    }

    fn attack_team_cmd_from_player(&self, unit_id: ObjectId) -> bool {
        self.host_object(unit_id)
            .and_then(|o| o.owner_player_id)
            .map(|pid| self.is_local_player(pid))
            .unwrap_or(true)
    }

    /// C++ `aiAttackTeam` / AttackSquad re-acquire (`AIGroup.cpp:2179-2193`).
    pub fn tick_attack_team_persist(&mut self, object_ids: &[ObjectId]) {
        let mut jobs: Vec<(ObjectId, ObjectId, i32, String)> = Vec::new();
        let mut rosters = HashMap::new();
        let force_normal = self.receiving_choose_victim_uses_normal();
        for &id in object_ids {
            let Some(o) = self.host_object(id) else {
                continue;
            };
            if !o.is_alive() {
                continue;
            }
            let Some(raw_team_name) = parse_attack_team_persist(o.orders.attack_priority_set.as_deref())
            else {
                continue;
            };
            if !matches!(o.ai_state(), AIState::Attacking | AIState::Idle) {
                continue;
            }
            if !rosters.contains_key(raw_team_name) {
                let name = self.canonical_attack_team_census_name(raw_team_name);
                rosters.insert(raw_team_name.to_owned(), AttackRoster::read(self, &name));
            }
            let roster = &rosters[raw_team_name];
            if o.targeting.target.is_some_and(|id| roster.contains(id)) {
                continue;
            }
            let shots = o.armament.firing.max_shots_to_fire;
            let from_player = self.attack_team_cmd_from_player(id);
            if let Some(tid) = self.pick_squad_member(id, roster, from_player, force_normal) {
                let tag = o.orders.attack_priority_set.clone().unwrap_or_default();
                jobs.push((id, tid, shots, tag));
            } else if raw_team_name.starts_with("owned:") {
                // CPP AttackSquad completes after the inner attack has idled
                // and no member can be selected. It does not broaden to a
                // faction or retain an obsolete victim after the team empties.
                let _ = self.host_object_mut(id);
                if let Some(unit) = self.objects.get_mut(&id) {
                    unit.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    unit.set_ai_state(
                        AIState::Idle,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                    unit.orders.attack_priority_set = None;
                }
            }
        }
        for (id, tid, shots, tag) in jobs {
            let ok = self.unit_command_attack_soft(id, tid);
            if let Some(unit) = self.host_object_mut(id) {
                unit.set_max_shots_to_fire(shots);
                unit.set_auto_acquire_when_idle(true);
                unit.orders.attack_priority_set = Some(tag);
            }
        }
    }

    /// Validate both retained and prospective targets against the same
    /// area, diplomacy and weapon rules before ranking by priority/distance.
    pub(crate) fn find_attack_area_victim(
        &self,
        unit_id: ObjectId,
        center: Vec3,
        radius: f32,
        polygon: Option<&game_engine::polygon_trigger::PolygonTrigger>,
        from_player: bool,
        current: Option<ObjectId>,
    ) -> Option<ObjectId> {
        let me = self.host_object(unit_id)?;
        if !me.can_attack() || me.refuses_ai_orders() {
            return None;
        }
        let priority = self.attack_priority_info_for(unit_id);
        let rank = |cand: &crate::game_logic::Object| {
            if cand.id == unit_id || !cand.is_attackable() {
                return None;
            }
            let pos = cand.get_position();
            let distance = (pos - center).with_y(0.).length_squared();
            let inside = match polygon {
                Some(trigger) => trigger.point_in_trigger(&glam::Vec2::new(pos.x, pos.z)),
                None => distance <= radius * radius,
            };
            if !inside {
                return None;
            }
            // Named script areas intentionally allow a neutral opposing
            // faction. Player orders follow controllers, including mirrors.
            if from_player {
                if self.host_guard_relationship(me, cand) != Relationship::Enemies {
                    return None;
                }
            } else if !cand.is_targetable_by_enemy_of(me.team) {
                return None;
            }
            let score = priority.map_or(1, |info| self.attack_priority_for_target(info, cand));
            if score == 0 {
                return None;
            }
            Some((score, distance))
        };
        let eligible = |id| matches!(
            self.get_able_to_attack_specific_object(
                unit_id, id, AbleToAttackType::NewTarget, from_player,
            ),
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        );
        if let Some(id) = current
            && self.host_object(id).and_then(rank).is_some()
            && eligible(id)
        {
            return Some(id);
        }

        let mut best: Option<(ObjectId, i32, f32)> = None;
        for (&id, cand) in self.host_objects().registered() {
            let Some((score, distance)) = rank(cand) else { continue };
            // Only perform a full weapon query when the candidate could win.
            if best.is_none_or(|(old_id, old_score, old_distance)| {
                score > old_score || (score == old_score && (distance, id) < (old_distance, old_id))
            }) && eligible(id) {
                best = Some((id, score, distance));
            }
        }
        best.map(|(id, _, _)| id)
    }

    /// C++ `AIAttackAreaState::update` — rescan the polygon / circle each second.
    pub fn tick_attack_area_persist(&mut self, object_ids: &[ObjectId]) {
        let mut jobs = Vec::new();
        for &id in object_ids {
            let Some(o) = self.host_object(id) else { continue };
            if !o.is_alive() || !matches!(
                o.ai_state(),
                AIState::Attacking | AIState::AttackMoving | AIState::Idle
            ) {
                continue;
            }
            let Some(tag) = o.orders.attack_priority_set.as_deref() else { continue };
            let Some((center, radius, polygon)) = parse_attack_area_persist(self, tag) else {
                continue;
            };
            let from_player = o.orders.last_command_source == HUNT_CMD_FROM_PLAYER;
            let victim = self.find_attack_area_victim(
                id, center, radius, polygon.as_ref(), from_player, o.targeting.target,
            );
            if victim != o.targeting.target {
                jobs.push((id, victim, from_player, tag.to_owned()));
            }
        }
        for (id, victim, from_player, tag) in jobs {
            // Soft acquisition uses AI weapon checks. A player rescan must use
            // the same admission as the original click.
            let acquired = match victim {
                Some(tid) if from_player => self.unit_command_attack(id, tid).unwrap_or(false),
                Some(tid) => self.unit_command_attack_soft(id, tid),
                None => false,
            };
            if let Some(unit) = self.objects.get_mut(&id) {
                if !acquired {
                    unit.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                }
                unit.set_auto_acquire_when_idle(true);
                unit.orders.attack_priority_set = Some(tag);
            }
        }
    }
}
