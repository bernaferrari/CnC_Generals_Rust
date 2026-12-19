//! C++ support-state dispatcher and per-object update loop.
use super::super::super::*;
use super::guard_states::GUARD_CHASE_PHASE_INNER;
use super::special_abilities::{LeftoverSaTick, clear_raising_flag_model};

const INTERACT_RANGE: f32 = crate::game_logic::host_repair::HOST_REPAIR_INTERACT_RANGE;
const SPECIAL_ABILITY_RANGE_PADDING: f32 = 4.0;
// Authored capture durations are integral milliseconds, but the host
// channel stores the running remainder as `f32` seconds.  A sequence
// such as 20.0 - 19.9 - 0.1 can otherwise leave one floating-point
// ulp and defer the C++ frame-boundary trigger by another logic tick.
// This is far below one authored millisecond (and one 30 Hz logic
// frame), so it only removes representation residue—not gameplay
// time.
const CAPTURE_CHANNEL_COMPLETE_EPSILON: f32 = 0.000_1;

fn same_live_object_birth(world: &GameLogic, id: ObjectId, birth: &std::sync::Weak<()>) -> bool {
    world.objects.get(&id).is_some_and(|object| {
        birth.ptr_eq(&std::sync::Arc::downgrade(
            &object.visual_draw_identity_token,
        ))
    })
}

mod capture_state;
mod enter_dock_state;
mod repair_states;
#[path = "update/rider_scuttle.rs"]
mod rider_scuttle;
mod special_ability_state;
mod supply_cycle_states;
#[path = "update/support_order_transitions.rs"]
mod support_order_transitions;

impl GameLogic {
    #[cfg(test)]
    pub(in super::super::super) fn update_support_states(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_support_states_with_effects(object_ids, dt, &mut Default::default())
    }

    pub(in super::super::super) fn update_support_states_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let tree_move_frame = self.frame;
        // Object::set_ai_state records DockUpdate's synchronous cancellation
        // callback as an epoch. Reconcile it at this regular mutable world
        // update boundary so a retasked active docker is released even when
        // no later selector or dock claimant touches that module.
        self.sync_host_dock_queue_cancellations();
        self.apply_pending_host_dock_cancellation_effects();
        self.update_leftover_laser_guided_channels_with_effects(dt, effects);
        self.expire_leftover_disable_fx(effects);

        let has_any_leftover_channels = self.hero_abilities.has_any_leftover_channels();
        let has_any_pending_special = !self.pending_special_abilities.is_empty();
        for &object_id in object_ids {
            let Some(object) = self.objects.get(&object_id).filter(|object| object.is_alive()) else {
                continue;
            };
            let state = object.ai_state();
            // Fast path for inert Idle objects (static props, trees, buildings,
            // idle combat units) that carry no ability channel, guard overlay,
            // quick-exit deadline, or supply-truck metadata.
            if state == AIState::Idle
                && !has_any_leftover_channels
                && !has_any_pending_special
                && object.hacker_disable_channel.is_none()
                && !object.has_guard_quick_exit_overlay()
                && object.unit_ai_runtime.quick_exit_deadline().is_none()
                && object.thing().template.supply_truck_metadata.is_none()
            {
                continue;
            }
            // Completing a quick exit can enter a different state before
            // dispatch. Keep the pre-callback attack eligibility in that case.
            let needs_attack = state == AIState::Attacking
                || object.unit_ai_runtime.quick_exit_deadline().is_some();
            let needs_can_move = !matches!(
                state,
                AIState::Exiting
                    | AIState::GuardingArea
                    | AIState::GuardingObject
                    | AIState::Docked
                    | AIState::Garrisoned
                    | AIState::Attacking
            );
            let has_guard_overlay = object.has_guard_quick_exit_overlay();
            let has_quick_exit = object.unit_ai_runtime.quick_exit_deadline().is_some();
            let has_ability_channel = has_any_leftover_channels
                || has_any_pending_special
                || object.hacker_disable_channel.is_some();
            let snapshot = (
                state,
                object.team,
                object.owner_player_id,
                object.get_position(),
                object.target,
                object.active_guard_target(),
                if needs_can_move { object.can_move() } else { false },
                needs_attack && object.can_attack(),
                object.health.current,
                object.health.maximum,
                object.selection_radius,
            );

            let (
                ai_state,
                team,
                owner_player_id,
                position,
                target_id,
                guard_target,
                can_move,
                can_attack,
                health_current,
                health_maximum,
                selection_radius,
            ) = snapshot;
            let is_alive = true;
            if has_ability_channel {
                self.cancel_replaced_ability_channels_with_effects(object_id, &ai_state, effects);
            }
            // The pre-locomotor invocation owns both temporary exit movement
            // and its suspended Guard. Do not observe this frame's movement
            // a second time from the later support pass.
            if matches!(ai_state, AIState::GuardingArea | AIState::GuardingObject)
                || has_guard_overlay
            {
                self.tick_host_guard_states_with_effects(&[object_id], effects)?;
                continue;
            }
            let quick_exit_finished = if has_quick_exit {
                self.finish_quick_exit_if_due(object_id, guard_target, effects)?
            } else {
                false
            };
            let ai_state = if quick_exit_finished {
                self.objects
                    .get(&object_id)
                    .map(|o| o.ai_state().clone())
                    .unwrap_or(AIState::GuardingObject)
            } else {
                ai_state
            };
            match ai_state {
                AIState::Exiting => {
                    self.update_owned_passenger_exit_with_effects(object_id, effects)?;
                }
                AIState::GuardingArea | AIState::GuardingObject => {
                    self.tick_host_guard_states_with_effects(&[object_id], effects)?;
                }
                AIState::Repairing => {
                    self.tick_repairing_support_state(
                        object_id,
                        position,
                        target_id,
                        can_move,
                        selection_radius,
                        is_alive,
                        dt,
                        effects,
                    )?;
                }
                AIState::SeekingRepair => {
                    self.tick_seeking_repair_support_state(
                        object_id,
                        position,
                        target_id,
                        can_move,
                        health_current,
                        effects,
                    )?;
                }
                state @ (AIState::Entering | AIState::Docking) => {
                    self.tick_entering_docking_support_state(
                        object_id,
                        state,
                        team,
                        owner_player_id,
                        position,
                        target_id,
                        can_move,
                        selection_radius,
                        is_alive,
                        tree_move_frame,
                        effects,
                    )?;
                }
                AIState::Capturing => {
                    self.tick_capturing_support_state(
                        object_id,
                        team,
                        owner_player_id,
                        target_id,
                        can_move,
                        is_alive,
                        dt,
                        effects,
                    )?;
                }
                AIState::SpecialAbility => {
                    self.tick_special_ability_support_state(
                        object_id,
                        team,
                        owner_player_id,
                        position,
                        target_id,
                        can_move,
                        selection_radius,
                        is_alive,
                        dt,
                        effects,
                    )?;
                }
                AIState::Gathering => {
                    self.tick_gathering_support_state(
                        object_id,
                        team,
                        owner_player_id,
                        position,
                        target_id,
                        can_move,
                        is_alive,
                        dt,
                        tree_move_frame,
                        effects,
                    )?;
                }
                AIState::ReturningResources => {
                    self.tick_returning_resources_support_state(
                        object_id,
                        team,
                        owner_player_id,
                        position,
                        target_id,
                        can_move,
                        is_alive,
                        effects,
                    )?;
                }
                AIState::Docked | AIState::Garrisoned => {
                    self.tick_docked_support_state(
                        object_id,
                        ai_state,
                        target_id,
                        is_alive,
                        tree_move_frame,
                        effects,
                    )?;
                }
                AIState::Idle => {
                    // C++ SupplyTruckStateMachine Idle: isForcedIntoWantingState
                    // → ST_WANTING. Regrouping success → ST_WANTING
                    // (SupplyTruckAIUpdate.cpp:383-418).
                    self.tick_supply_force_wanting(
                        object_id,
                        team,
                        owner_player_id,
                        position,
                        can_move,
                        effects,
                    )?;
                }
                AIState::Attacking => {
                    // C++ parent stays AI_GUARD; live peels to Attacking for fire.
                    // hasAttackedMeAndICanReturnFire is registered on INNER.
                    let phase = self
                        .objects
                        .get(&object_id)
                        .map(|o| o.guard_chase_phase())
                        .unwrap_or(GuardChasePhase::None);
                    if phase == GUARD_CHASE_PHASE_INNER
                        && can_attack
                        && self.try_guard_last_attacker(object_id, team, effects)?
                    {
                        continue;
                    }
                    let _ = self.tick_guard_chase_exits(object_id);
                }

                _ => {}
            }
        }

        // AIUpdate runs in PHASE_INITIAL; OpenContain::update uses the later
        // PHASE_NORMAL. Entries processed by the loop above must therefore be
        // cleared before the next frame's script evaluation.
        self.update_open_contain_state();
        self.tick_scuttled_riders_with_effects(effects);

        // C++ HealContain::update + TunnelContain::update → TunnelTracker::healObjects.
        self.tick_heal_contain_and_tunnel_with_effects(effects)?;
        // C++ TunnelContain::update nemesis + AITNGuard::lookForInnerTarget.
        self.tick_tunnel_network_nemesis_with_effects(effects);
        Ok(())
    }
}
