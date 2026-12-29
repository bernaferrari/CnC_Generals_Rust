//! Host tick `impl GameLogic` — mood policy, idle mood reset, and auto-acquire.
//!
//! Submodules under `mood/` own cohesive parts of this domain:
//! - `team_targeting`: script-synced `AttackPriorityInfo` sets and shared team targets.
//! - `enemy_scan`: `find_closest_enemy` and partition stealth/disguise/garrison filtering.
//! - `attack_admission`: passenger fire gates and `get_able_to_attack_specific_object`.
//! - `weapon_eligibility`: weapon slot damage estimates and `get_able_to_use_weapon_against_target`.
//! - `volley` (sibling file): single-pass prospective shot ranking across committed shooters.
#![allow(unused_imports, non_snake_case)]
use super::super::*;

#[path = "volley.rs"]
mod volley;
pub(super) use volley::Volley;
pub(super) use enemy_scan::MoodScanSnapshot;

mod attack_admission;
mod enemy_scan;
mod team_targeting;
mod weapon_eligibility;

#[cfg(test)]
mod tests;

impl GameLogic {
    #[cfg(test)]
    /// C++ `AIUpdateInterface::resetNextMoodCheckTime` (AIUpdate.cpp:4443).
    pub(crate) fn apply_pending_idle_mood_reset(&mut self, unit_id: ObjectId) {
        self.apply_pending_idle_mood_reset_with_effects(unit_id, &mut Default::default());
    }

    pub(crate) fn apply_pending_idle_mood_reset_with_effects(
        &mut self,
        unit_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let pending = self.objects.get(&unit_id).is_some_and(|obj| {
            matches!(obj.unit_ai_runtime.current_leaf_state(), AIState::Idle)
                && (obj.unit_ai_runtime.machine().idle_initialized || obj.orders.idle_mood_reset_pending)
        });
        if !pending {
            return;
        }
        // C++ AIIdleState::doInitIdleState: updateGoal(current), then
        // goalPosition from the stored cell. Only frame <= 1 calls setPosition.
        // NO_STOP_AND_SLIDE leaves the later-frame arm empty. The second
        // updateGoal sees the same cell and does not stamp again.
        let prep = self.objects.get(&unit_id).map(|obj| {
            let pos = obj.get_position();
            (
                crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj),
                pos.x != 0.0 || pos.y != 0.0 || pos.z != 0.0,
                obj.motion.locomotor.ultra_accurate,
                pos,
                obj.display.selection_radius,
                obj.motion.pathfind_layer,
            )
        });
        if let Some((true, true, ultra, pos, radius, layer)) = prep {
            self.register_path_goal_on_layer(unit_id, pos, layer);
            let Some(new_cell) = self.objects.get(&unit_id).map(|obj| obj.motion.navigation.pathfind_goal_cell) else {
                return;
            };
            let goal = if !ultra && new_cell.0 >= 0 && new_cell.1 >= 0 && self.timing.frame <= 1 {
                let grid = &self.pathfinding_system.grid;
                let (_, center) =
                    crate::game_logic::PathfindingGrid::radius_and_center(radius, grid.grid_size());
                let ground_owner = self.services.world_services.terrain();
                let ground_loan = crate::read_or_recover(ground_owner);
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    ground_loan.geometry(),
                    self.scenario.map_load.map_loaded,
                    self.battle.terrain.as_ref(),
                    grid,
                );
                Some(grid.adjust_coord_to_ground_cell(
                    crate::game_logic::pathfinding::GridPos::new(new_cell.0, new_cell.1),
                    center,
                    &ground_source,
                ))
            } else {
                None
            };
            let snapped = goal.and_then(|goal| {
                self.set_owned_object_position_with_effects(unit_id, goal, self.timing.frame, effects)
                    .then(|| {
                        self.objects
                            .get(&unit_id)
                            .map(|obj| (obj.get_position(), obj.motion.pathfind_layer))
                    })
                    .flatten()
            });
            if let Some((pos2, layer)) = snapped {
                self.register_path_goal_on_layer(unit_id, pos2, layer);
            }
        }
        // setCurrentVictim(NULL) clears m_currentVictimID (`target`), not the
        // path-request id.
        self.remove_self_as_jet_targeter_from_current_victim(unit_id);
        let Some(obj) = self.objects.get_mut(&unit_id) else {
            return;
        };
        obj.targeting.target = None;
        obj.set_locomotor_goal_none();
        obj.unit_ai_runtime.consume_idle_initialization();
        if obj.orders.idle_mood_reset_pending {
            // Old generic transition callers remain behavior-preserved until
            // their operation-local World entry is transferred. The explicit
            // owned Idle command has already committed mood at entry.
            let delay = self.definitions.map_definitions.ai_definitions.data().force_idle_frames_count;
            obj.orders.next_mood_check_time = self.timing.frame.wrapping_add(delay);
            obj.orders.randomly_offset_mood_check = true;
            obj.orders.idle_mood_reset_pending = false;
        }
    }

    pub fn get_next_mood_target(
        &mut self,
        unit_id: ObjectId,
        called_by_ai: bool,
        called_during_idle: bool,
    ) -> Option<ObjectId> {
        self.mood_target(unit_id, called_by_ai, called_during_idle, None, None)
    }

    pub(super) fn turret_mood_target(
        &mut self, id: ObjectId, scan: &mut Option<MoodScanSnapshot>,
    ) -> Option<ObjectId> {
        // Preserve common target and cooldown handling even when a scan
        // isn't due. A spawn invalidates the shared candidate roster.
        if self.objects.registered_len() >= 128
            && self.objects.get(&id).is_some_and(|o| o.orders.next_mood_check_time <= self.timing.frame)
            && scan.as_ref().is_none_or(|s| s.registry_len != self.objects.registered_len())
        {
            *scan = Some(MoodScanSnapshot::build(self));
        }
        self.mood_target(id, true, true, None, scan.as_ref())
    }

    fn mood_target(
        &mut self,
        unit_id: ObjectId,
        called_by_ai: bool,
        called_during_idle: bool,
        volley: Option<&Volley>,
        snapshot: Option<&enemy_scan::MoodScanSnapshot>,
    ) -> Option<ObjectId> {
        use game_engine::common::thing::ai_update_data::{
            AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS,
            AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING, AUTO_ACQUIRE_IDLE_STEALTHED,
        };
        let now = self.timing.frame;
        let controller_is_human = self
            .objects
            .get(&unit_id)
            .and_then(|object| object.owner_player_id)
            .and_then(|owner| self.roster.players.get(&owner))
            .map(|player| player.is_human);
        // Snapshot gates.
        let (
            alive,
            using_ability,
            attacking,
            stealthed,
            acquire_while_stealthed,
            auto_idle,
            attitude,
            last_dmg,
            last_dmg_healing,
            rate,
            next_check,
        ) = {
            let o = self.objects.get(&unit_id)?;
            if o.is_kind_of(crate::game_logic::KindOf::Projectile) {
                return None;
            }
            (
                o.is_alive() && !o.status.destroyed,
                o.status.using_ability,
                o.status.attacking || o.ai_state() == AIState::Attacking,
                o.status.stealthed,
                o.stealth_update_data()
                    .is_some_and(|data| data.granted_by_special_power),
                o.orders.auto_acquire_idle_bits,
                o.orders.ai_attitude,
                o.condition.damage.last_damage_source,
                o.active_body_ledger.last_damage_info_type == Some(crate::game_logic::combat::DamageType::Healing),
                o.orders.mood_attack_check_rate,
                o.orders.next_mood_check_time,
            )
        };
        if !alive || using_ability {
            return None;
        }
        if called_during_idle && (auto_idle & AUTO_ACQUIRE_IDLE) == 0 {
            return None;
        }
        if called_during_idle
            && stealthed
            && !acquire_while_stealthed
            && (auto_idle & AUTO_ACQUIRE_IDLE_STEALTHED) == 0
        {
            let container_may_fire = self
                .objects
                .get(&unit_id)
                .and_then(|o| o.transit.contained_by)
                .and_then(|cid| self.objects.get(&cid))
                .is_some_and(|c| {
                    c.transit.passengers.passengers_allowed_to_fire || (c.is_garrison_contain() && !c.is_subdued())
                });
            if !container_may_fire {
                return None;
            }
        }
        if attacking && (auto_idle & AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING) != 0 {
            return None;
        }

        // C++ AIUpdate.cpp:4520-4535 — team common victim before mood scan rate.
        if called_by_ai && attitude >= 0 {
            if let Some(team_victim) = self.host_team_common_target(unit_id) {
                // C++ getNextMoodTarget: caller can-attack vetoes this member
                // only. Team::getTeamTargetObject never clears on that check.
                let can = matches!(
                    self.get_able_to_attack_specific_object(
                        unit_id,
                        team_victim,
                        AbleToAttackType::NewTarget,
                        false,
                    ),
                    CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                );
                if can {
                    return Some(team_victim);
                }
            }
        }
        if called_by_ai {
            if now < next_check && next_check != 0 {
                return None;
            }
            // Schedule next check.
            if let Some(o) = self.objects.get(&unit_id) {
                let mut next = now.wrapping_add(rate);
                // C++ AIUpdate.cpp:4548-4552. One draw, then the flag clears.
                if o.orders.randomly_offset_mood_check {
                    let half = (rate as i32) >> 1;
                    let jitter = self.timing.logic_random.next_int(-half, half);
                    next = (next as i32).wrapping_add(jitter) as u32;
                }
                self.objects.schedule_mood_scan(unit_id, next);
            }
        }

        let mut range = self.adjusted_vision_range_for_mood(unit_id);
        if range <= 0.0 {
            return None;
        }
        // C++ AIUpdate.cpp:4571-4583. Non-healing always returns findObjectByID.
        // A null source is NULL. Only DAMAGE_HEALING continues into the scan.
        if attitude == -1 && controller_is_human == Some(false) && !last_dmg_healing {
            return last_dmg;
        }
        if let Some(container_id) = self.objects.get(&unit_id).and_then(|o| o.transit.contained_by) {
            if let Some(container) = self.objects.get(&container_id) {
                range += container.display.selection_radius.max(0.0);
            }
        }

        // C++ findClosestEnemy flags.
        use find_enemy_flags::*;
        let mut flags = CAN_ATTACK;
        if let Some(o) = self.objects.get(&unit_id) {
            if self.aidata_attack_uses_line_of_sight()
                && o.is_kind_of(crate::game_logic::KindOf::AttackNeedsLineOfSight)
            {
                flags |= CAN_SEE;
            }
        }
        if called_by_ai && controller_is_human == Some(true) {
            flags |= WITHIN_ATTACK_RANGE | UNFOGGED;
        }
        if (auto_idle & AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS) != 0 {
            flags |= ATTACK_BUILDINGS;
        }
        if self.aidata_attack_ignore_insignificant_buildings() {
            flags |= IGNORE_INSIGNIFICANT_BUILDINGS;
        }
        // An ordinary formation move ends in a defensive line. Fire
        // from the post, but leave pursuit to attack-move orders.
        let hold = called_during_idle && self.rules.motion_rules.enhanced()
            && self.objects.get(&unit_id).is_some_and(|o| self.logistics.field_operations.fieldcraft.room.in_rank(o));
        if hold { flags |= WITHIN_ATTACK_RANGE; }
        let found = self.scan_enemy(unit_id, range, flags, volley, snapshot);
        if found.is_some() || hold || flags & WITHIN_ATTACK_RANGE == 0 {
            return found;
        }
        // Nobody stands and watches his squad fight from ten paces back.
        let me = self.objects.get(&unit_id)?;
        let reach = me.armament.slot(me.armament.selected_slot()?)?.range * 1.4;
        if !self.called_to_fight(me) {
            return None;
        }
        self.scan_enemy(unit_id, reach.min(range.max(reach)), flags & !WITHIN_ATTACK_RANGE, volley, snapshot)
    }

    /// C++ `TheAI->getAiData()->m_attackIgnoreInsignificantBuildings`.
    fn aidata_attack_ignore_insignificant_buildings(&self) -> bool {
        self.definitions.map_definitions.ai_definitions
            .data()
            .attack_ignore_insignificant_buildings
    }

    /// C++ `TheAI->getAiData()->m_attackUsesLineOfSight` (default true).
    fn aidata_attack_uses_line_of_sight(&self) -> bool {
        self.definitions.map_definitions.ai_definitions.data().attack_uses_line_of_sight
    }

    /// Idle mood auto-acquire: if idle and mood allows, set attack target.
    #[cfg(test)]
    pub fn try_mood_auto_acquire(&mut self, unit_id: ObjectId) -> Option<ObjectId> {
        self.try_mood_auto_acquire_with_effects(unit_id, &mut Default::default())
            .expect("valid explicit standalone mood fixture")
    }

    #[cfg(test)]
    pub fn try_mood_auto_acquire_with_effects(
        &mut self,
        unit_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.acquire_for_volley(unit_id, presentation_effects, None, None)
    }

    pub(super) fn acquire_for_volley(
        &mut self,
        unit_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        volley: Option<&Volley>,
        snapshot: Option<&enemy_scan::MoodScanSnapshot>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let Some(eligible) = self.objects.get(&unit_id).map(|o| {
            let idle = matches!(o.ai_state(), AIState::Idle) && !o.status.attacking;
            let attack_moving = matches!(o.ai_state(), AIState::AttackMoving) || o.motion.navigation.is_attack_path;
            let disabled_skip = o.status.disabled_paralyzed
                || o.status.disabled_unmanned
                || o.status.disabled_emp
                || o.status.disabled_subdued
                || o.status.disabled_hacked;
            (idle || attack_moving) && o.targeting.target.is_none() && o.is_alive() && !disabled_skip
        }) else {
            return Ok(None);
        };
        if !eligible {
            return Ok(None);
        }
        // C++ AIIdleState::update: MAA_Affect_Range_IgnoreAll (Sleep) does not acquire.
        let adj = self.get_mood_matrix_action_adjustment(unit_id, MoodMatrixAction::Idle);
        if (adj & mood_action_adjust::AFFECT_RANGE_IGNORE_ALL) != 0 {
            return Ok(None);
        }
        if !self.mood_allows_attack(unit_id) {
            return Ok(None);
        }
        let Some(victim) = self.mood_target(unit_id, true, true, volley, snapshot) else {
            return Ok(None);
        };
        // Host-immediate attack enter + decision log inside attack_state_enter.
        if self.attack_state_enter_with_effects(unit_id, victim, presentation_effects)?
            == AttackMachineResult::Continue
        {
            self.take_aim(unit_id);
            Ok(Some(victim))
        } else {
            Ok(None)
        }
    }

    pub fn get_mood_matrix_action_adjustment(
        &self,
        unit_id: ObjectId,
        action: MoodMatrixAction,
    ) -> u32 {
        use mood_action_adjust::*;
        let Some(obj) = self.objects.get(&unit_id) else {
            return ACTION_OK;
        };
        // C++ getMoodMatrixValue returns an empty matrix without a controller;
        // getMoodMatrixActionAdjustment then retains its ACTION_OK default.
        let Some(player) = obj.owner_player_id.and_then(|id| self.roster.players.get(&id)) else {
            return ACTION_OK;
        };
        // C++ exempts infantry mob members, as well as human controllers.
        if player.is_human
            || (obj.is_kind_of(KindOf::Infantry) && obj.is_kind_of(KindOf::IgnoredInGui))
        {
            return ACTION_OK;
        }
        // Attitude ordinals: -2 Sleep, -1 Passive, 0 Normal, 1 Alert, 2 Aggressive.
        let mood = obj.orders.ai_attitude.clamp(-2, 2);
        match action {
            MoodMatrixAction::Idle => match mood {
                -2 => ACTION_OK | AFFECT_RANGE_IGNORE_ALL,
                -1 => ACTION_OK | AFFECT_RANGE_WAIT_FOR_ATTACK,
                0 => ACTION_OK,
                1 => ACTION_OK | AFFECT_RANGE_ALERT,
                _ => ACTION_OK | AFFECT_RANGE_AGGRESSIVE,
            },
            MoodMatrixAction::Move => match mood {
                -2 => ACTION_TO_IDLE | AFFECT_RANGE_IGNORE_ALL,
                -1 => ACTION_OK | AFFECT_RANGE_WAIT_FOR_ATTACK,
                0 => ACTION_OK,
                1 => ACTION_TO_ATTACK_MOVE | AFFECT_RANGE_ALERT,
                _ => ACTION_TO_ATTACK_MOVE | AFFECT_RANGE_AGGRESSIVE,
            },
            MoodMatrixAction::Attack => match mood {
                -2 => ACTION_TO_IDLE | AFFECT_RANGE_IGNORE_ALL,
                _ => ACTION_OK,
            },
            MoodMatrixAction::AttackMove => match mood {
                -2 => ACTION_TO_IDLE | AFFECT_RANGE_IGNORE_ALL,
                -1 | 0 => ACTION_OK,
                1 => ACTION_OK | AFFECT_RANGE_ALERT,
                _ => ACTION_OK | AFFECT_RANGE_AGGRESSIVE,
            },
        }
    }

    pub fn mood_adjusted_move_state(&self, unit_id: ObjectId, state: AIState) -> AIState {
        // Builders and haulers go where the work is. An aggressive army
        // must not send them there looking for a fight: the attack-move ends
        // beside the site as idleness and the job starts over without end.
        let has_a_job = self.objects.get(&unit_id).is_some_and(|o| {
            o.is_kind_of(KindOf::Dozer) || o.is_kind_of(KindOf::Harvester)
        });
        if state != AIState::Moving || has_a_job {
            return state;
        }
        let adj = self.get_mood_matrix_action_adjustment(unit_id, MoodMatrixAction::Move);
        if (adj & mood_action_adjust::ACTION_TO_ATTACK_MOVE) != 0 {
            AIState::AttackMoving
        } else {
            state
        }
    }

    /// True when mood allows attack action (MAA_Action_Ok bit set, not forced to idle).
    pub fn mood_allows_attack(&self, unit_id: ObjectId) -> bool {
        use mood_action_adjust::*;
        let adj = self.get_mood_matrix_action_adjustment(unit_id, MoodMatrixAction::Attack);
        (adj & ACTION_OK) != 0 && (adj & ACTION_TO_IDLE) == 0
    }
}
