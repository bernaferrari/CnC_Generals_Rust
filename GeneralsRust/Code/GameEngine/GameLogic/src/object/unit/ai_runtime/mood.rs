//! Mood matrix evaluation, AI command allowance, and auto-acquire target selection.

use super::super::ai_core::UnitAiState;
use super::super::registry::{dual_world_registry_unavailable, get_unit_arc};
use super::super::types::{MovementState, UnitOrder};
use crate::ai::states::AIStateMachine;
use crate::ai::{
    AiCommandParams, AiCommandType, MoodMatrixAction, mood_matrix_adjustment,
    mood_matrix_parameters, search_qualifiers, the_ai, vision_factors,
};
use crate::attack::{AbleToAttackType, CanAttackResult};
use crate::common::{
    CommandSourceType, INVALID_ID, KindOf, ObjectID, ObjectStatusTypes, Relationship,
};
use crate::damage::DamageType;
use crate::helpers::TheGameLogic;
use crate::locomotor::SURFACE_AIR;
use crate::modules::AIAttitudeType;
use crate::modules::ai_world::AiWorld;
use crate::object::Object;
use crate::object::update::ai_update_interface::{
    AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS, AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING,
    AUTO_ACQUIRE_IDLE_STEALTHED,
};
use crate::player::PlayerType;
use std::sync::{Arc, RwLock, Weak};

fn is_mob_member(owner: &Arc<RwLock<Object>>) -> bool {
    owner.read().ok().is_some_and(|owner| {
        owner.is_kind_of(KindOf::Infantry) && owner.is_kind_of(KindOf::IgnoredInGui)
    })
}

fn can_respond_for_mood(mood: u32, command: &AiCommandParams) -> bool {
    !((mood & mood_matrix_parameters::CONTROLLER_AI) != 0
        && (mood & mood_matrix_parameters::MOOD_SLEEP) != 0
        && command.cmd != AiCommandType::MoveToPositionEvenIfSleeping)
}

fn mood_search_qualifiers(
    source: &Object,
    auto_acquire_mask: u32,
    called_by_ai: bool,
    human: bool,
    attack_uses_line_of_sight: bool,
    attack_ignore_insignificant_buildings: bool,
) -> u32 {
    let mut qualifiers = search_qualifiers::CAN_ATTACK;
    if attack_uses_line_of_sight && source.is_kind_of(KindOf::AttackNeedsLineOfSight) {
        qualifiers |= search_qualifiers::CAN_SEE;
    }
    if attack_ignore_insignificant_buildings {
        qualifiers |= search_qualifiers::IGNORE_INSIGNIFICANT_BUILDINGS;
    }
    if auto_acquire_mask & AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS != 0 {
        qualifiers |= search_qualifiers::ATTACK_BUILDINGS;
    }
    if called_by_ai && human {
        qualifiers |= search_qualifiers::WITHIN_ATTACK_RANGE | search_qualifiers::UNFOGGED;
    }
    qualifiers
}

impl UnitAiState {
    pub(in crate::object::unit) fn get_next_mood_check_time(&self) -> u32 {
        self.data.get_next_mood_check_time()
    }

    pub(in crate::object::unit) fn reset_mood_check_at(
        &mut self,
        frame: u32,
        force_idle_frames: u32,
    ) {
        // AIUpdate.cpp:4443-4448: these are AI-owned fields. The driving
        // operation supplies its clock/rules; no Unit identity lookup belongs here.
        self.data.next_mood_check_time = frame.wrapping_add(force_idle_frames);
        self.data.randomly_offset_mood_check = true;
    }

    pub(in crate::object::unit) fn reset_next_mood_check_time(&mut self) {
        // Owner-free callers are a distinct adapter. Native ticks reset through
        // reset_mood_check_at with their driving operation's inputs.
        if self.owner.is_some() {
            return;
        }
        let Some(unit) = get_unit_arc(self.unit_id) else {
            return;
        };
        // This legacy adapter still needs a registered Unit. Do not discover
        // an ambient frame for ordinary factory runtimes: their driving
        // frame/rules execution boundary is tracked separately in hq-6tx39.
        let now = TheGameLogic::get_frame();
        let ai = the_ai();
        let Ok(ai_rules) = ai.read() else {
            return;
        };
        let force_idle_frames = ai_rules.get_ai_data().force_idle_frames_count;
        drop(ai_rules);
        let Ok(mut guard) = unit.write() else {
            return;
        };
        // Preserve the independent legacy scan kernel until its ownership
        // migration. This is a last-scan stamp, not the AI's next-mood timer.
        guard.last_target_scan_frame = now;
        self.reset_mood_check_at(now, force_idle_frames);
    }

    /// CPP AIUpdate::isAllowedToRespondToAiCommands (AIUpdate.cpp:2572-2590):
    /// effectively-dead actors and computer-controlled sleeping actors ignore
    /// every command except MOVE_TO_POSITION_EVEN_IF_SLEEPING.
    pub(crate) fn is_allowed_to_respond_to_ai_commands(&self, command: &AiCommandParams) -> bool {
        if let Some(owner) = self.native_owner()
            && owner
                .read()
                .map(|o| o.is_effectively_dead())
                .unwrap_or(true)
        {
            return false;
        }
        can_respond_for_mood(self.get_mood_matrix_value(true), command)
    }

    /// Owned-world form of `is_allowed_to_respond_to_ai_commands`: the
    /// controller comes from the supplied world (AIUpdate.cpp:2580-2584).
    pub(crate) fn is_allowed_to_respond_to_ai_commands_with_world(
        &self,
        command: &AiCommandParams,
        world: &dyn AiWorld,
    ) -> bool {
        can_respond_for_mood(self.get_mood_matrix_value_with_world(true, world), command)
    }

    pub(in crate::object::unit) fn get_mood_matrix_value(&self, parent_exists: bool) -> u32 {
        if !parent_exists {
            return 0;
        }
        let Some(owner_arc) = self.owner.as_ref().and_then(Weak::upgrade) else {
            return 0;
        };
        let Ok(owner_guard) = owner_arc.read() else {
            return 0;
        };
        let controller_is_human = owner_guard.with_controlling_player(|player_guard| {
            player_guard.get_player_type() == PlayerType::Human
        });
        self.mood_matrix_for_controller(controller_is_human)
    }

    pub(super) fn get_mood_matrix_value_with_world(
        &self,
        parent_exists: bool,
        world: &dyn AiWorld,
    ) -> u32 {
        if !parent_exists {
            return 0;
        }
        let Some(owner) = self.native_owner() else {
            return 0;
        };
        let Ok(owner) = owner.read() else {
            return 0;
        };
        self.mood_matrix_for_controller(world.controller_is_human(&owner))
    }

    fn mood_matrix_for_controller(&self, controller_is_human: Option<bool>) -> u32 {
        let Some(controller_is_human) = controller_is_human else {
            return 0;
        };

        let mut value = 0u32;
        if controller_is_human {
            value |= mood_matrix_parameters::CONTROLLER_PLAYER;
        } else {
            value |= mood_matrix_parameters::CONTROLLER_AI;
            value |= match self.data.attitude {
                AIAttitudeType::Passive => mood_matrix_parameters::MOOD_PASSIVE,
                AIAttitudeType::Defensive => mood_matrix_parameters::MOOD_ALERT,
                AIAttitudeType::Aggressive => mood_matrix_parameters::MOOD_AGGRESSIVE,
                AIAttitudeType::Sleep => mood_matrix_parameters::MOOD_SLEEP,
                AIAttitudeType::Normal => mood_matrix_parameters::MOOD_NORMAL,
            };
        }

        let is_air = self
            .data
            .locomotor_set
            .get_active()
            .is_some_and(|loco| (loco.get_legal_surfaces() & SURFACE_AIR) != 0);
        if is_air {
            value |= mood_matrix_parameters::UNITTYPE_AIR;
        } else if self.data.turret_primary_machine.is_some() {
            value |= mood_matrix_parameters::UNITTYPE_TURRETED;
        } else {
            value |= mood_matrix_parameters::UNITTYPE_NON_TURRETED;
        }

        value
    }

    pub(in crate::object::unit) fn get_mood_matrix_action_adjustment(
        &mut self,
        parent_exists: bool,
        action: MoodMatrixAction,
    ) -> u32 {
        let Some(owner_arc) = self.owner.as_ref().and_then(Weak::upgrade) else {
            return mood_matrix_adjustment::ACTION_OK;
        };
        // C++ mob-member special case. Release this read before calculating
        // controller/mood through the same bound Object.
        if is_mob_member(&owner_arc) {
            return mood_matrix_adjustment::ACTION_OK;
        }
        let mood_matrix = self.get_mood_matrix_value(parent_exists);
        Self::mood_matrix_action_adjustment(action, mood_matrix)
    }

    pub(in crate::object::unit) fn get_mood_matrix_action_adjustment_with_world(
        &self,
        parent_exists: bool,
        action: MoodMatrixAction,
        world: &dyn AiWorld,
    ) -> u32 {
        let Some(owner) = self.native_owner() else {
            return mood_matrix_adjustment::ACTION_OK;
        };
        if is_mob_member(&owner) {
            return mood_matrix_adjustment::ACTION_OK;
        }
        let mood_matrix = self.get_mood_matrix_value_with_world(parent_exists, world);
        Self::mood_matrix_action_adjustment(action, mood_matrix)
    }

    fn mood_matrix_action_adjustment(action: MoodMatrixAction, mood_matrix: u32) -> u32 {
        if (mood_matrix & mood_matrix_parameters::CONTROLLER_PLAYER) != 0 {
            return mood_matrix_adjustment::ACTION_OK;
        }

        match action {
            MoodMatrixAction::Idle => match mood_matrix & mood_matrix_parameters::MOOD_BITMASK {
                mood_matrix_parameters::MOOD_SLEEP => {
                    mood_matrix_adjustment::ACTION_OK
                        | mood_matrix_adjustment::AFFECT_RANGE_IGNORE_ALL
                }
                mood_matrix_parameters::MOOD_PASSIVE => {
                    mood_matrix_adjustment::ACTION_OK
                        | mood_matrix_adjustment::AFFECT_RANGE_WAIT_FOR_ATTACK
                }
                mood_matrix_parameters::MOOD_ALERT => {
                    mood_matrix_adjustment::ACTION_OK | mood_matrix_adjustment::AFFECT_RANGE_ALERT
                }
                mood_matrix_parameters::MOOD_AGGRESSIVE => {
                    mood_matrix_adjustment::ACTION_OK
                        | mood_matrix_adjustment::AFFECT_RANGE_AGGRESSIVE
                }
                _ => mood_matrix_adjustment::ACTION_OK,
            },
            MoodMatrixAction::Move => match mood_matrix & mood_matrix_parameters::MOOD_BITMASK {
                mood_matrix_parameters::MOOD_SLEEP => {
                    mood_matrix_adjustment::ACTION_TO_IDLE
                        | mood_matrix_adjustment::AFFECT_RANGE_IGNORE_ALL
                }
                mood_matrix_parameters::MOOD_PASSIVE => {
                    mood_matrix_adjustment::ACTION_OK
                        | mood_matrix_adjustment::AFFECT_RANGE_WAIT_FOR_ATTACK
                }
                mood_matrix_parameters::MOOD_ALERT => {
                    mood_matrix_adjustment::ACTION_TO_ATTACK_MOVE
                        | mood_matrix_adjustment::AFFECT_RANGE_ALERT
                }
                mood_matrix_parameters::MOOD_AGGRESSIVE => {
                    mood_matrix_adjustment::ACTION_TO_ATTACK_MOVE
                        | mood_matrix_adjustment::AFFECT_RANGE_AGGRESSIVE
                }
                _ => mood_matrix_adjustment::ACTION_OK,
            },
            MoodMatrixAction::Attack => match mood_matrix & mood_matrix_parameters::MOOD_BITMASK {
                mood_matrix_parameters::MOOD_SLEEP => {
                    mood_matrix_adjustment::ACTION_TO_IDLE
                        | mood_matrix_adjustment::AFFECT_RANGE_IGNORE_ALL
                }
                _ => mood_matrix_adjustment::ACTION_OK,
            },
            MoodMatrixAction::AttackMove => {
                match mood_matrix & mood_matrix_parameters::MOOD_BITMASK {
                    mood_matrix_parameters::MOOD_SLEEP => {
                        mood_matrix_adjustment::ACTION_TO_IDLE
                            | mood_matrix_adjustment::AFFECT_RANGE_IGNORE_ALL
                    }
                    mood_matrix_parameters::MOOD_ALERT => {
                        mood_matrix_adjustment::ACTION_OK
                            | mood_matrix_adjustment::AFFECT_RANGE_ALERT
                    }
                    mood_matrix_parameters::MOOD_AGGRESSIVE => {
                        mood_matrix_adjustment::ACTION_OK
                            | mood_matrix_adjustment::AFFECT_RANGE_AGGRESSIVE
                    }
                    _ => mood_matrix_adjustment::ACTION_OK,
                }
            }
        }
    }

    fn begin_mood_check_advance(&mut self, now: u32) -> Option<i32> {
        let rate = self.data.mood_attack_check_rate_frames as i32;
        self.data.next_mood_check_time = now.wrapping_add(rate as u32);
        self.data.randomly_offset_mood_check.then_some(rate >> 1)
    }

    fn finish_mood_check_advance(&mut self, offset: i32) {
        self.data.next_mood_check_time = self.data.next_mood_check_time.wrapping_add(offset as u32);
        self.data.randomly_offset_mood_check = false;
    }

    fn attitude_allows_common_target(&self) -> bool {
        matches!(
            self.data.attitude,
            AIAttitudeType::Normal | AIAttitudeType::Defensive | AIAttitudeType::Aggressive
        )
    }

    /// An in-state caller supplies the current State's real virtual classifier.
    /// External callers obtain it from the machine. No classification is cached.
    pub(in crate::object::unit) fn get_next_mood_target_for_state(
        &mut self,
        called_by_ai: bool,
        called_during_idle: bool,
        is_attacking: Option<bool>,
        parent_is_attacking: &mut dyn FnMut() -> bool,
    ) -> ObjectID {
        if self.owner.is_none() {
            return self.get_legacy_mood_target(called_by_ai, called_during_idle);
        }
        let Some(owner) = self.owner.as_ref().and_then(Weak::upgrade) else {
            return INVALID_ID;
        };
        let Ok(source) = owner.read() else {
            return INVALID_ID;
        };
        if source.is_effectively_dead() || source.test_status(ObjectStatusTypes::IsUsingAbility) {
            return INVALID_ID;
        }
        let mask = self.data.auto_acquire_enemies_when_idle;
        if called_during_idle && mask & AUTO_ACQUIRE_IDLE == 0 {
            return INVALID_ID;
        }
        if mask & AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING != 0
            && is_attacking.unwrap_or_else(parent_is_attacking)
        {
            return INVALID_ID;
        }
        if called_during_idle
            && source.test_status(ObjectStatusTypes::Stealthed)
            && !self.can_auto_acquire_while_stealthed_for_source(&source)
        {
            let passenger_may_fire = source
                .get_contained_by()
                .and_then(|id| {
                    crate::object::registry::OBJECT_REGISTRY.with_object(id, |container| {
                        container.get_contain().is_some_and(|contain| {
                            contain
                                .lock()
                                .ok()
                                .is_some_and(|contain| contain.is_passenger_allowed_to_fire(None))
                        })
                    })
                })
                .unwrap_or(false);
            if !passenger_may_fire {
                return INVALID_ID;
            }
        }
        let now = TheGameLogic::get_frame();
        if called_by_ai {
            let common_target = source
                .get_team()
                .and_then(|team| {
                    let team = team.read().ok()?;
                    team.attack_common_target()
                        .then(|| team.get_team_target_object())
                })
                .unwrap_or(INVALID_ID);
            if common_target != INVALID_ID && common_target != source.get_id() {
                let can_attack = crate::object::registry::OBJECT_REGISTRY
                    .with_object(common_target, |target| {
                        matches!(
                            source.get_able_to_attack_specific_object_for_objects(
                                AbleToAttackType::NewTarget,
                                target,
                                CommandSourceType::FromAi,
                            ),
                            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                        )
                    })
                    .unwrap_or(false);
                if can_attack && self.attitude_allows_common_target() {
                    return common_target;
                }
            }
            if now < self.data.next_mood_check_time {
                return INVALID_ID;
            }
            if let Some(half_rate) = self.begin_mood_check_advance(now) {
                let offset = game_engine::common::random_value::get_game_logic_random_value(
                    -half_rate, half_rate,
                );
                self.finish_mood_check_advance(offset);
            }
        }
        let ai_store = the_ai();
        let Ok(ai) = ai_store.read() else {
            return INVALID_ID;
        };
        let mut range = ai.get_adjusted_vision_range_for_source(
            &source,
            vision_factors::OWNER_TYPE | vision_factors::MOOD,
            Some(self.data.attitude),
        );
        if range <= 0.0 {
            return INVALID_ID;
        }
        if let Some(container_id) = source.get_contained_by()
            && let Some(radius) = crate::object::registry::OBJECT_REGISTRY
                .with_object(container_id, |container| {
                    container.get_geometry_info().get_bounding_circle_radius()
                })
        {
            range += radius;
        }
        let controller_is_human =
            source.with_controlling_player(|player| player.get_player_type() == PlayerType::Human);
        let human = controller_is_human == Some(true);
        if controller_is_human == Some(false) && self.data.attitude == AIAttitudeType::Passive {
            if source.get_body_module().is_none() {
                return INVALID_ID;
            }
            let Some(damage) = source.get_last_damage_info() else {
                return INVALID_ID;
            };
            if damage.input.damage_type != DamageType::Healing {
                return crate::object::registry::OBJECT_REGISTRY
                    .get_object(damage.input.source_id)
                    .map(|_| damage.input.source_id)
                    .unwrap_or(INVALID_ID);
            }
        }
        let rules = ai.get_ai_data();
        let qualifiers = mood_search_qualifiers(
            &source,
            mask,
            called_by_ai,
            human,
            rules.attack_uses_line_of_sight,
            rules.attack_ignore_insignificant_buildings,
        );
        let priorities = ai.attack_priority_info_for_source(&source);
        ai.find_closest_enemy_for_source(&source, range, qualifiers, priorities.as_ref(), None)
            .ok()
            .flatten()
            .unwrap_or(INVALID_ID)
    }

    pub(super) fn get_next_mood_target_with_world(
        &mut self,
        called_by_ai: bool,
        called_during_idle: bool,
        is_attacking: bool,
        world: &mut dyn AiWorld,
    ) -> Result<Option<Arc<RwLock<Object>>>, String> {
        let owner = self.native_owner().ok_or("mood source owner absent")?;
        let source = owner.read().map_err(|_| "mood source poisoned")?;
        let actual = world.object(source.get_id()).ok_or("mood source absent")?;
        if !Arc::ptr_eq(&owner, &actual) {
            return Err("foreign mood source owner".into());
        }
        if source.is_effectively_dead() || source.test_status(ObjectStatusTypes::IsUsingAbility) {
            return Ok(None);
        }
        let mask = self.data.auto_acquire_enemies_when_idle;
        if called_during_idle && mask & AUTO_ACQUIRE_IDLE == 0 {
            return Ok(None);
        }
        if mask & AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING != 0 && is_attacking {
            return Ok(None);
        }
        if called_during_idle
            && source.test_status(ObjectStatusTypes::Stealthed)
            && !self.can_auto_acquire_while_stealthed_for_source(&source)
        {
            let passenger_may_fire = if let Some(id) = source.get_contained_by() {
                let container = world.object(id).ok_or("mood container absent")?;
                let container = container.read().map_err(|_| "mood container poisoned")?;
                if let Some(contain) = container.get_contain() {
                    contain
                        .try_lock()
                        .map_err(|_| "mood contain borrowed")?
                        .is_passenger_allowed_to_fire(None)
                } else {
                    false
                }
            } else {
                false
            };
            if !passenger_may_fire {
                return Ok(None);
            }
        }
        let now = world.frame();
        if called_by_ai {
            let common_target = if let Some(team) = source.admitted_team()? {
                let team = team.try_read().map_err(|_| "mood team borrowed")?;
                if team.attack_common_target() {
                    team.get_team_target_object()
                } else {
                    INVALID_ID
                }
            } else {
                INVALID_ID
            };
            if common_target != INVALID_ID && common_target != source.get_id() {
                let can_attack = if let Some(target) = world.object(common_target) {
                    let target = target.read().map_err(|_| "common mood target poisoned")?;
                    matches!(
                        world.can_attack(
                            &source,
                            &target,
                            CommandSourceType::FromAi,
                            AbleToAttackType::NewTarget
                        )?,
                        CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                    )
                } else {
                    false
                };
                if can_attack && self.attitude_allows_common_target() {
                    return Ok(world.object(common_target));
                }
            }
            if now < self.data.next_mood_check_time {
                return Ok(None);
            }
            if let Some(half_rate) = self.begin_mood_check_advance(now) {
                let offset = world.mood_random_offset(-half_rate, half_rate)?;
                self.finish_mood_check_advance(offset);
            }
        }
        let mut range = world.mood_vision_range(&source, self.data.attitude)?;
        if range <= 0.0 {
            return Ok(None);
        }
        if let Some(container_id) = source.get_contained_by() {
            let container = world
                .object(container_id)
                .ok_or("mood range container absent")?;
            range += container
                .read()
                .map_err(|_| "mood range container poisoned")?
                .get_geometry_info()
                .get_bounding_circle_radius();
        }
        let controller_is_human = world.controller_is_human(&source);
        let human = controller_is_human == Some(true);
        if controller_is_human == Some(false) && self.data.attitude == AIAttitudeType::Passive {
            if source.get_body_module().is_none() {
                return Ok(None);
            }
            let Some(damage) = source.get_last_damage_info() else {
                return Ok(None);
            };
            if damage.input.damage_type != DamageType::Healing {
                return Ok(world.object(damage.input.source_id));
            }
        }
        let (attack_uses_line_of_sight, attack_ignore_insignificant_buildings) =
            world.mood_search_rules()?;
        let qualifiers = mood_search_qualifiers(
            &source,
            mask,
            called_by_ai,
            human,
            attack_uses_line_of_sight,
            attack_ignore_insignificant_buildings,
        );
        Ok(world
            .closest_mood_enemy(&source, range, qualifiers)?
            .and_then(|id| world.object(id)))
    }

    pub(in crate::object::unit) fn get_legacy_mood_target(
        &mut self,
        use_existing_target: bool,
        _ignore_attacked: bool,
    ) -> ObjectID {
        // Wave 258: empty dual-world → invalid id.
        if dual_world_registry_unavailable() {
            return INVALID_ID;
        }

        let Some(unit) = get_unit_arc(self.unit_id) else {
            return INVALID_ID;
        };
        let Ok(guard) = unit.read() else {
            return INVALID_ID;
        };
        if !guard.can_auto_acquire_now() {
            return INVALID_ID;
        }

        let max_range = guard.engagement_range;
        if use_existing_target
            && let Some(existing_id) = self.get_current_victim()
            && let Some(existing_arc) =
                crate::object::registry::OBJECT_REGISTRY.get_object(existing_id)
            && let Ok(existing_guard) = existing_arc.read()
        {
            let relationship = guard
                .base_arc()
                .read()
                .ok()
                .map(|base| base.relationship_to(&existing_guard))
                .unwrap_or(Relationship::Neutral);
            if relationship == Relationship::Enemies {
                let target_pos = *existing_guard.get_position();
                let self_pos = guard.get_position();
                let dx = target_pos.x - self_pos.x;
                let dy = target_pos.y - self_pos.y;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist <= max_range && guard.can_detect_target(&existing_guard, dist) {
                    return existing_id;
                }
            }
        }

        let ai_store = the_ai();
        let Ok(ai) = ai_store.read() else {
            return INVALID_ID;
        };
        let ai_data = ai.get_ai_data();

        let mut qualifiers = search_qualifiers::CAN_ATTACK;
        if ai_data.attack_uses_line_of_sight {
            qualifiers |= search_qualifiers::CAN_SEE;
        }
        if ai_data.attack_ignore_insignificant_buildings {
            qualifiers |= search_qualifiers::IGNORE_INSIGNIFICANT_BUILDINGS;
        }
        if guard.auto_acquire_attack_buildings {
            qualifiers |= search_qualifiers::ATTACK_BUILDINGS;
        }

        ai.find_closest_enemy(guard.get_id(), max_range, qualifiers, None, None)
            .ok()
            .flatten()
            .unwrap_or(INVALID_ID)
    }

    pub(in crate::object::unit) fn can_auto_acquire_while_stealthed_for_source(
        &self,
        source: &Object,
    ) -> bool {
        // AIUpdate.cpp:4459 checks the real stealth module before the mask.
        source.get_stealth().is_some_and(|handle| {
            handle
                .lock()
                .ok()
                .is_some_and(|stealth| stealth.is_granted_by_special_power())
        }) || self.data.auto_acquire_enemies_when_idle & AUTO_ACQUIRE_IDLE_STEALTHED != 0
    }

    pub(super) fn get_next_mood_target_with_attack_state(
        &mut self,
        called_by_ai: bool,
        called_during_idle: bool,
        is_attacking: bool,
    ) -> Option<Arc<RwLock<Object>>> {
        let mut no_parent_query = || false;
        let id = self.get_next_mood_target_for_state(
            called_by_ai,
            called_during_idle,
            Some(is_attacking),
            &mut no_parent_query,
        );
        if id == INVALID_ID {
            None
        } else {
            TheGameLogic::find_object_by_id(id)
        }
    }
}

pub(in crate::object::unit) fn is_attacking_for_runtime(
    machine: Option<&AIStateMachine>,
    owner_exists: bool,
    unit_id: ObjectID,
) -> bool {
    if let Some(machine) = machine {
        let attacking = machine.is_in_attack_state();
        if owner_exists || attacking {
            return attacking;
        }
    }
    if owner_exists {
        return false;
    }
    let Some(unit) = get_unit_arc(unit_id) else {
        return false;
    };
    let Ok(guard) = unit.read() else {
        return false;
    };
    guard
        .base_arc()
        .read()
        .ok()
        .map(|obj| obj.test_status(ObjectStatusTypes::OBJECT_STATUS_IS_ATTACKING))
        .unwrap_or(false)
        || matches!(
            guard.current_order,
            Some(UnitOrder::Attack { .. }) | Some(UnitOrder::AttackMove { .. })
        )
        || guard.movement_state == MovementState::Attacking
}
