use crate::ai::object_registry::get_legacy_object;
use crate::attack::{AbleToAttackType, CanAttackResult};
use game_engine::common::audio::AudioEventRts;
use crate::common::coord::*;
use crate::common::types::ModelConditionFlags;
use crate::common::*;
use crate::game_logic::game_logic::TheGameLogic;
use crate::helpers::{TheAudio, ThePartitionManager};
use crate::object::registry::{OBJECT_REGISTRY, SharedObjectHandle};
use crate::object::*;
use crate::state_machine::*;
use crate::team::TeamID;
use crate::terrain::{BridgeAttackInfo, get_terrain_logic};
use crate::weapon::{Weapon, WeaponChoiceCriteria, WeaponSlotType};
use std::any::Any;

use std::sync::Arc;

mod aiming;
mod config;
mod states;
mod targeting;

pub use states::{
    TurretAIAimTurretState, TurretAIHoldTurretState, TurretAIIdleScanState, TurretAIIdleState,
    TurretAIRecenterTurretState,
};

/// C++ TurretAI.cpp ENABLE_SWEEP_FRAME_COUNT after notifyFired.
const ENABLE_SWEEP_FRAME_COUNT: u32 = 3;
/// C++ TurretAIAimTurretState REL_THRESH (~2 degrees).
const TURRET_AIM_REL_THRESH: f32 = 0.035;

/// Wave 276: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

/// Default turn rate for turrets
pub const DEFAULT_TURN_RATE: f32 = 0.01;
/// Default pitch rate for turrets
pub const DEFAULT_PITCH_RATE: f32 = 0.01;

/// Wait indefinitely constant
const WAIT_INDEFINITELY: u32 = 0xffffffff;

/// Turret AI state types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurretStateType {
    Idle,
    IdleScan,
    Aim,      // Aim turret at GoalObject
    Fire,     // Fire turret at GoalObject
    Recenter, // Rotate turret back to default position
    Hold,     // Hold turret position for a bit before recenter
}

impl From<TurretStateType> for u32 {
    fn from(state: TurretStateType) -> Self {
        state as u32
    }
}

/// Turret AI behavior controller
///
/// C++ `TurretAI` owns `TurretStateMachine* m_turretStateMachine`
/// (TurretAI.h:332; allocated in the `TurretAI` ctor, TurretAI.cpp:294-295) and
/// the machine's states reach it back through `TurretStateMachine::getTurretAI()`
/// (TurretAI.h:75). Ownership here inverts that arrow: the machine is a plain
/// owned field, states carry no handles, and the turret itself is loaned to
/// each machine step via `StateImplementation::update_with_owner` /
/// `on_enter_with_owner` — exactly the `this` context C++ passes through the
/// `StateMachine::update` flow. Nothing in this module is shared: no Arc, no
/// Mutex, no Weak. The only handle the turret keeps is `owner_id`, resolved
/// through the id-keyed object registry on every use.
pub struct TurretAI {
    /// Owner object
    owner_id: ObjectID,
    /// Current target
    current_target: Option<ObjectID>,
    /// Target kind (none/object/position)
    target_kind: TurretTargetKind,
    /// Whether current target was set by idle mood targeting
    target_was_set_by_idle_mood: bool,
    /// Force-attacking flag
    is_force_attacking: bool,
    /// Victim's initial team (for validation)
    victim_initial_team: Option<TeamID>,
    /// Target position (if aiming at position)
    target_position: Option<Coord3D>,
    /// The turret's own state machine (C++ `m_turretStateMachine`). Owned, not
    /// shared: no Arc, no Mutex, no Weak.
    state_machine: StateMachine,
    /// Turret's natural/default angle
    natural_angle: f32,
    /// Turret's natural/default pitch
    natural_pitch: f32,
    /// Turret's current angle
    current_angle: f32,
    /// Turret's current pitch
    current_pitch: f32,
    /// Turn rate (radians per frame)
    turn_rate: f32,
    /// Pitch rate (radians per frame)
    pitch_rate: f32,
    /// Weapon slot being controlled
    weapon_slot: WeaponSlotType,
    /// Turret weapon slot mask (matches C++ m_turretWeaponSlots)
    turret_weapon_slots_mask: u32,
    /// Whether turret can scan for targets
    can_scan: bool,
    /// Scan angle range (from natural angle)
    scan_range: f32,
    /// Idle scan angle minimum
    min_idle_scan_angle: f32,
    /// Idle scan angle maximum
    max_idle_scan_angle: f32,
    /// Turret fire angle sweep per weapon slot
    turret_fire_angle_sweep: [f32; 3],
    /// Turret sweep speed modifier per weapon slot
    turret_sweep_speed_modifier: [f32; 3],
    /// Minimum physical pitch angle
    min_pitch: f32,
    /// Default ground unit pitch
    ground_unit_pitch: f32,
    /// Whether turret is currently enabled
    enabled: bool,
    /// Whether turret starts disabled
    initially_disabled: bool,
    /// Whether turret can fire while turning
    fires_while_turning: bool,
    /// Inter-turret delay (legacy field)
    inter_turret_delay: u32,
    /// Sweep direction flag
    positive_sweep: bool,
    /// Sweep enabled until this frame
    enable_sweep_until: u32,
    /// Whether turret allows pitch aiming
    allows_pitch: bool,
    /// Fixed fire pitch (if > 0, use instead of aiming at target)
    fire_pitch: f32,
    /// Time to hold position before recentering
    hold_time: u32,
    /// Recenter time (C++ TurretAIData::m_recenterTime)
    recenter_time: u32,
    /// Idle scan interval range (frames)
    min_idle_scan_interval: u32,
    max_idle_scan_interval: u32,
    /// C++ m_continuousFireExpirationFrame — controls when continuous fire stops
    continuous_fire_expiration_frame: u32,
    /// C++ m_playRotSound — rotation sound trigger
    play_rot_sound: bool,
    /// C++ m_playPitchSound — pitch sound trigger
    play_pitch_sound: bool,
    /// C++ m_didFire — fire event tracking
    did_fire: bool,
    /// Snapshot of UnitAIUpdate::turrets_linked taken before the machine runs.
    turrets_linked_cached: bool,
    /// `MM_Action_Attack` includes `MAA_Action_Ok`. Stamped before the machine runs.
    attack_ok_cached: bool,
    /// `AIUpdate::getGoalObject` id, stamped before the machine runs.
    goal_object_id_cached: crate::common::ObjectID,
    /// `AIUpdate::getLastCommandSource`, stamped before the machine runs.
    last_command_source_cached: crate::common::CommandSourceType,
    next_mood_check_cached: u32,
    reset_mood_check_pending: bool,
    clear_turret_sync: Option<TurretType>,
    idle_mood_check_pending: bool,
    /// Victim transfer during fire. Synced after the machine lock drops.
    goal_sync_pending: bool,
    /// C++ m_sleepUntil — frame at which turret wakes up
    sleep_until: u32,
    /// C++ m_turretRotOrPitchSound (TurretMoveLoop).
    turret_rot_or_pitch_sound: AudioEventRts,
}

impl TurretAI {
    /// Current machine state id.
    pub fn get_current_state_id(&self) -> Option<u32> {
        self.state_machine.get_current_state_id()
    }

    /// Define the machine's states and enter the default one. Runs from
    /// [`TurretStateMachine::new`] after `TurretAI::apply_config`, matching the
    /// C++ order (UnitAI builds the turret, applies data, then constructs
    /// `TurretStateMachine`, TurretAI.cpp:40-71).
    fn build_state_machine(&mut self) {
        if !self.state_machine.is_empty() {
            return;
        }
        let mut machine = StateMachine::new_with_owner_id(self.owner_id, "TurretStateMachine");
        self.define_turret_states(&mut machine);
        // C++ TurretStateMachine ctor ends with the default state entered; the
        // IDLE onEnter reads the just-applied turret data.
        let idle_id = TurretStateType::Idle.into();
        let _ = machine.set_current_state_with_owner(idle_id, self);
        self.state_machine = machine;
    }

    /// Resolve the owner object handle. C++ `TurretAI::getOwner()`. The handle
    /// is transient: resolved by id on every use, never stored.
    fn owner_object(&self) -> Option<SharedObjectHandle> {
        if self.owner_id == crate::common::INVALID_ID {
            return None;
        }
        crate::helpers::TheGameLogic::find_object_by_id(self.owner_id)
            .or_else(|| OBJECT_REGISTRY.get_object(self.owner_id))
    }

    /// C++ `TurretAI::updateTurretAI` (TurretAI.cpp:664-736): sleep gate, sound
    /// flag reset, run the owned behavior machine, then the fire/sweep/sound
    /// bookkeeping. States receive `self` via `update_with_owner`, so the whole
    /// step runs under one `&mut self` — the old drop-lock-then-relock dance is
    /// gone because nothing locks the turret from inside the step anymore.
    pub fn update_turret_ai(&mut self) -> StateReturnType {
        let now = TheGameLogic::get_frame();
        if self.sleep_until != 0 && now < self.sleep_until {
            return StateReturnType::Sleep(self.sleep_until - now);
        }

        // either we don't care about continuous fire stuff, or we care, but time has elapsed
        if !self.fires_while_turning || self.continuous_fire_expiration_frame <= now {
            self.play_rot_sound = false;
            self.play_pitch_sound = false;
        }

        let recentering =
            self.state_machine.get_current_state_id() == Some(TurretStateType::Recenter.into());
        if !self.enabled && !recentering {
            self.sleep_until = now.saturating_add(WAIT_INDEFINITELY);
            return StateReturnType::Sleep(WAIT_INDEFINITELY);
        }

        self.did_fire = false;

        // Run the behavior state machine BEFORE doing sound check. The machine
        // is owned, so it is taken out for the step and returned afterwards.
        let mut machine = std::mem::replace(&mut self.state_machine, StateMachine::empty());
        let state_return = if machine.is_empty() {
            StateReturnType::Continue
        } else {
            machine.update_with_owner(self)
        };
        self.state_machine = machine;

        if self.goal_sync_pending {
            self.goal_sync_pending = false;
            self.sync_goal_object();
        }
        if self.did_fire {
            // C++ ENABLE_SWEEP_FRAME_COUNT: enable sweeping for a few frames.
            let now = TheGameLogic::get_frame();
            self.enable_sweep_until = now.saturating_add(ENABLE_SWEEP_FRAME_COUNT);
            self.continuous_fire_expiration_frame = now.saturating_add(ENABLE_SWEEP_FRAME_COUNT);
        }
        if self.play_rot_sound || self.play_pitch_sound {
            self.start_rot_or_pitch_sound();
        } else {
            self.stop_rot_or_pitch_sound();
        }

        // C++: STATE_CONTINUE/SUCCESS/FAILURE all require next frame (sleep 0);
        // a Sleep keeps its frame count. Disabled-and-not-recentering sleeps
        // forever, which the early return above already recorded.
        let now = TheGameLogic::get_frame();
        let sleep_frames = match state_return {
            StateReturnType::Sleep(frames) => frames,
            _ => 0,
        };
        self.sleep_until = now.saturating_add(sleep_frames);
        state_return
    }
}

/// Marker payload for the FIRE → AIM out-of-range transition. C++
/// `outOfWeaponRangeObject` (AIStates.cpp) reads only the machine owner and the
/// machine goal object — both are mirrored onto the state (`State::owner_id`
/// copied at build, goal id bound per step), so the check needs no turret or
/// machine handle and runs while the turret is already `&mut`-borrowed.
struct TurretFireRangeCheck;

/// Dispatch a transition payload to the concrete state. Same shape as the
/// legacy adapter's thunk, kept local because turret states register directly.
fn turret_condition_invoke(
    state: &dyn StateImplementation,
    user_data: &StateTransitionUserData,
) -> bool {
    let Some(payload) = user_data.data.as_ref() else {
        return false;
    };
    state
        .evaluate_transition_payload(payload.as_ref())
        .unwrap_or(false)
}

/// UnitAIUpdate's per-slot turret bundle (`turret_primary_machine` /
/// `turret_secondary_machine`; C++ `UnitAI` keeps one `TurretAI*` per slot).
/// The turret owns its machine outright (C++ `TurretAI` owns
/// `m_turretStateMachine`, TurretAI.h:332), so this wrapper owns the whole
/// bundle by value and hands out borrows — no Arc, no Mutex, no Weak anywhere
/// in the chain. Construction builds the six states and enters IDLE exactly
/// where the C++ `TurretStateMachine` ctor + `initDefaultState()` ran
/// (TurretAI.cpp:65-80, 294-295).
pub struct TurretStateMachine {
    /// The turret and, inside it, the machine. `None` only while a tick has
    /// loaned the turret out through [`Self::take_turret`].
    turret: Option<TurretAI>,
}

impl TurretStateMachine {
    /// Takes the already-data-applied turret (C++ passes the `TurretAI*`), then
    /// runs the state definition + default-state entry that the C++
    /// `TurretStateMachine` ctor performed.
    pub fn new(turret: TurretAI) -> Self {
        let mut turret = turret;
        turret.build_state_machine();
        Self {
            turret: Some(turret),
        }
    }

    /// The turret (C++ `TurretStateMachine::getTurretAI`, TurretAI.h:53 — the
    /// arrow is inverted here: the bundle owns the turret, and the machine
    /// lives inside the turret).
    pub fn turret(&self) -> &TurretAI {
        self.turret
            .as_ref()
            .expect("turret loaned via take_turret without restore")
    }

    /// Mutable borrow for call sites that drive the turret directly.
    pub fn turret_mut(&mut self) -> &mut TurretAI {
        self.turret
            .as_mut()
            .expect("turret loaned via take_turret without restore")
    }

    /// Loan the turret out for a step that also borrows `UnitAIUpdate` (the
    /// machine lives inside the turret, so it travels with the loan). Pair
    /// with [`Self::restore_turret`] before the next tick.
    pub fn take_turret(&mut self) -> Option<TurretAI> {
        self.turret.take()
    }

    /// Return a [`Self::take_turret`] loan.
    pub fn restore_turret(&mut self, turret: TurretAI) {
        self.turret = Some(turret);
    }
}

impl TurretAI {
    /// C++ `TurretStateMachine` ctor (TurretAI.cpp:41-71): define the six
    /// states, their success/failure links, and the FIRE out-of-range
    /// condition. Order matters — the first state defined is the default.
    /// States register directly (no legacy adapter) so their hooks can receive
    /// the loaned owner via `update_with_owner` / `on_enter_with_owner`.
    fn define_turret_states(&self, machine: &mut StateMachine) {
        let idle_id = TurretStateType::Idle.into();
        let idle_scan_id = TurretStateType::IdleScan.into();
        let aim_id = TurretStateType::Aim.into();
        let fire_id = TurretStateType::Fire.into();
        let recenter_id = TurretStateType::Recenter.into();
        let hold_id = TurretStateType::Hold.into();

        machine.define_state(
            idle_id,
            Box::new(TurretAIIdleState::new(machine, "TurretAIIdleState")),
            Some(idle_id),
            Some(idle_scan_id),
            None,
        );

        machine.define_state(
            idle_scan_id,
            Box::new(TurretAIIdleScanState::new(machine, "TurretAIIdleScanState")),
            Some(hold_id),
            Some(hold_id),
            None,
        );

        machine.define_state(
            aim_id,
            Box::new(TurretAIAimTurretState::new(
                machine,
                "TurretAIAimTurretState",
            )),
            Some(fire_id),
            Some(hold_id),
            None,
        );

        let fire_conditions = vec![StateConditionInfo::new(
            turret_condition_invoke,
            aim_id,
            StateTransitionUserData {
                data: Some(Arc::new(TurretFireRangeCheck)),
            },
            "out_of_weapon_range_object",
        )];

        machine.define_state(
            fire_id,
            Box::new(TurretAIFireWeaponState::new(
                machine,
                "TurretAIFireWeaponState",
            )),
            Some(aim_id),
            Some(aim_id),
            Some(&fire_conditions),
        );

        machine.define_state(
            recenter_id,
            Box::new(TurretAIRecenterTurretState::new(
                machine,
                "TurretAIRecenterTurretState",
            )),
            Some(idle_id),
            Some(idle_id),
            None,
        );

        machine.define_state(
            hold_id,
            Box::new(TurretAIHoldTurretState::new(
                machine,
                "TurretAIHoldTurretState",
            )),
            Some(recenter_id),
            Some(recenter_id),
            None,
        );
    }
}

// Turret state implementations
//
// C++ `TurretState` reached the turret through the machine pointer
// (TurretAI.h:70-76 `getTurretAI()`). The machine is owned by `TurretAI` here,
// so states embed only the legacy `State` bookkeeping (id/name, the machine's
// owner id copied once at define time, plus the goal mirrors the machine binds
// each step) and receive `&mut TurretAI` through `update_with_owner` /
// `on_enter_with_owner` — the loaned-turret equivalent of C++'s `getTurretAI()`.

/// Base data for turret states.
#[derive(Debug)]
pub struct TurretState {
    base: State,
}

impl TurretState {
    fn new(machine: &StateMachine, name: &str) -> Self {
        // `State::new` copies the machine's owner id and attaches NO machine
        // handle: the machine owns its states, never the other way round.
        Self {
            base: State::new(machine, name),
        }
    }

    fn downcast_owner(owner: &mut dyn Any) -> Option<&mut TurretAI> {
        owner.downcast_mut::<TurretAI>()
    }

    fn get_name(&self) -> &str {
        self.base.get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.set_id(id);
    }

    /// Goal the machine bound for this step (C++ `getMachineGoalObject` id).
    fn bind_goal_object_id(&mut self, id: ObjectID) {
        self.base.goal_object_id = id;
    }
}

// Kept in `turret.rs` because `object/object_combat.rs` inspects this file
// directly via `include_str!("../ai/turret.rs")` for mutable-owner
// `.observe_status` usage before the test module marker.
/// Fire weapon state - fire at target
#[derive(Debug)]
pub struct TurretAIFireWeaponState {
    base: TurretState,
}

impl TurretAIFireWeaponState {
    pub fn new(machine: &StateMachine, name: &str) -> Self {
        Self {
            base: TurretState::new(machine, name),
        }
    }

    /// C++ `outOfWeaponRangeObject` (AIStates.cpp): reads only the machine
    /// owner and the machine goal object. The owner id is mirrored at build
    /// (`State::owner_id`) and the goal id is bound every step
    /// (`bind_goal_object_id`), so this runs without any turret handle while
    /// the step already holds the turret.
    fn out_of_weapon_range_object(&self) -> bool {
        let owner_id = self.base.base.owner_id;
        let target_id = self.base.base.goal_object_id;
        if owner_id == crate::common::INVALID_ID || target_id == crate::common::INVALID_ID {
            return false;
        }
        let Some(owner) = crate::helpers::TheGameLogic::find_object_by_id(owner_id)
            .or_else(|| OBJECT_REGISTRY.get_object(owner_id))
        else {
            return false;
        };
        let Ok(owner_guard) = owner.read() else {
            return false;
        };
        let source_pos = *owner_guard.get_position();
        let source_radius = owner_guard.get_geometry_info().get_bounding_circle_radius();
        let source_geom = *owner_guard.get_geometry_info();
        let mut flags = crate::weapon::helpers::map_common_bonus_flags(
            owner_guard.get_weapon_bonus_condition(),
        );
        let container = crate::weapon::weapon_bonus::container_passenger_bonus_flags(
            owner_guard.get_contained_by(),
        );
        flags.union(crate::weapon::helpers::map_common_bonus_flags(container));
        let Some((weapon, _slot)) = owner_guard.get_current_weapon() else {
            return false;
        };
        if weapon.has_leech_range() {
            return false;
        }
        let bonus = weapon.bonus_from_flags(flags);
        !weapon.is_within_attack_range_from_source(
            &source_pos,
            source_radius,
            &source_geom,
            &bonus,
            Some(target_id),
            None,
        )
    }

    fn classic_on_enter(&mut self, turret: &mut TurretAI) -> Result<StateReturnType, String> {
        let victim = turret.get_current_target_id();
        if !turret.attack_ok_cached() {
            return Ok(StateReturnType::Failure);
        }
        if let Some(owner) = turret.owner_object() {
            if let Ok(mut owner_guard) = owner.try_write() {
                if let Some(victim_id) = victim {
                    if let Some(team_arc) = owner_guard.get_team() {
                        if let Ok(mut team) = team_arc.write() {
                            crate::ai::states::seed_team_target_if_attack_common(
                                &mut team, victim_id,
                            );
                        }
                    }
                }
                owner_guard.set_firing_condition_for_current_weapon();
                owner_guard.pre_fire_current_weapon(victim);
            }
        }
        Ok(StateReturnType::Continue)
    }

    fn classic_on_update(&mut self, turret: &mut TurretAI) -> Result<StateReturnType, String> {
        let pos_only = turret.target_kind == TurretTargetKind::Position;
        if !pos_only && dual_world_registry_unavailable() {
            return Ok(StateReturnType::Failure);
        }

        // Get current target
        let target_opt = turret.get_current_target();

        if let Some(target) = target_opt {
            // Check if target is still valid
            let target_dead = target
                .try_read()
                .map(|guard| guard.is_effectively_dead())
                .unwrap_or(false);

            if target_dead {
                // AIAttackFireWeaponState returns FAILURE. The fire link goes back to Aim.
                return Ok(StateReturnType::Failure);
            }

            // Target is alive, try to fire.
            let Some(owner_arc) = turret.owner_object() else {
                // No owner object, transition to Hold
                return Ok(StateReturnType::Failure);
            };
            // Check if we can fire at target
            let can_fire =
                turret.can_fire_at_target(target.read().ok().map(|g| g.get_id()).unwrap_or(0));
            if !can_fire {
                // Can't fire (out of range, not aimed, etc.), transition to Aim
                return Ok(StateReturnType::Failure);
            }

            // Fire weapon - matches C++ AIAttackFireWeaponState::update() from AIStates.cpp:5169
            if let Ok(mut owner_guard) = owner_arc.try_write() {
                // Temporarily take weapon_set to avoid aliasing issues
                let mut weapon_set = std::mem::take(&mut owner_guard.weapon_set);

                let Some(current_slot) = weapon_set.get_current_weapon().map(|(_, slot)| slot)
                else {
                    weapon_set.apply_pending_shared_fire();
                    owner_guard.weapon_set = weapon_set;
                    return Ok(StateReturnType::Failure);
                };
                let slot_blocked = !turret.turrets_linked_cached()
                    && !turret.is_weapon_slot_on_turret(current_slot);
                if slot_blocked {
                    weapon_set.apply_pending_shared_fire();
                    owner_guard.weapon_set = weapon_set;
                    return Ok(StateReturnType::Failure);
                }
                if let Some(weapon) = weapon_set.get_weapon_in_slot_mut(current_slot) {
                    // Check weapon status - matches C++ line 5189-5197
                    let weapon_status = weapon.observe_status();

                    if weapon_status == crate::weapon::WeaponStatus::PreAttack {
                        // Still in pre-attack delay, continue waiting
                        // Restore weapon_set before returning
                        weapon_set.apply_pending_shared_fire();
                        owner_guard.weapon_set = weapon_set;
                        return Ok(StateReturnType::Continue);
                    } else if weapon_status == crate::weapon::WeaponStatus::ReadyToFire {
                        owner_guard.set_firing_condition_for_current_weapon();
                        weapon_set.apply_pending_shared_fire();
                        owner_guard.weapon_set = weapon_set;
                        let target_id = target.try_read().ok().map(|guard| guard.get_id());
                        let owner_id = owner_guard.get_id();
                        if let Some(target_id) = target_id {
                            let _ = owner_guard.fire_current_weapon_at_target_id(target_id);
                        }
                        owner_guard.clear_status(crate::common::ObjectStatusMaskType::from_status(
                            crate::object::ObjectStatusTypes::IgnoringStealth,
                        ));
                        turret.set_did_fire(true);
                        drop(owner_guard);
                        if let Some(target_id) = target_id {
                            if let Some(current) = crate::object::unit::unit_attack_target(owner_id)
                            {
                                if current != target_id {
                                    turret.note_transferred_victim(current);
                                }
                            }
                        }
                        return Ok(StateReturnType::Success);
                    } else {
                        // Weapon not ready (reloading, out of ammo, etc.)
                        // Restore weapon_set and transition to Aim
                        weapon_set.apply_pending_shared_fire();
                        owner_guard.weapon_set = weapon_set;
                        return Ok(StateReturnType::Failure);
                    }
                } else {
                    // No weapon in slot, restore weapon_set and transition to Hold
                    weapon_set.apply_pending_shared_fire();
                    owner_guard.weapon_set = weapon_set;
                    return Ok(StateReturnType::Failure);
                }
            }
            return Ok(StateReturnType::Continue);
        } else if let Some(pos) = turret
            .target_position
            .filter(|_| turret.target_kind == TurretTargetKind::Position)
        {
            let Some(owner_arc) = turret.owner_object() else {
                return Ok(StateReturnType::Failure);
            };
            if let Ok(mut owner_guard) = owner_arc.try_write() {
                let mut weapon_set = std::mem::take(&mut owner_guard.weapon_set);
                let Some(current_slot) = weapon_set.get_current_weapon().map(|(_, slot)| slot)
                else {
                    weapon_set.apply_pending_shared_fire();
                    owner_guard.weapon_set = weapon_set;
                    return Ok(StateReturnType::Failure);
                };
                let slot_blocked = !turret.turrets_linked_cached()
                    && !turret.is_weapon_slot_on_turret(current_slot);
                if slot_blocked {
                    weapon_set.apply_pending_shared_fire();
                    owner_guard.weapon_set = weapon_set;
                    return Ok(StateReturnType::Failure);
                }
                if let Some(weapon) = weapon_set.get_weapon_in_slot_mut(current_slot) {
                    let status = weapon.observe_status();
                    if status == crate::weapon::WeaponStatus::PreAttack {
                        weapon_set.apply_pending_shared_fire();
                        owner_guard.weapon_set = weapon_set;
                        return Ok(StateReturnType::Continue);
                    }
                    if status != crate::weapon::WeaponStatus::ReadyToFire {
                        weapon_set.apply_pending_shared_fire();
                        owner_guard.weapon_set = weapon_set;
                        return Ok(StateReturnType::Failure);
                    }
                    owner_guard.set_firing_condition_for_current_weapon();
                    let linked = turret.turrets_linked_cached();
                    if linked {
                        weapon_set.apply_pending_shared_fire();
                        owner_guard.weapon_set = weapon_set;
                        owner_guard.fire_linked_turrets_at_position(&pos);
                    } else {
                        weapon_set.apply_pending_shared_fire();
                        owner_guard.weapon_set = weapon_set;
                        let _ = owner_guard.fire_current_weapon_at_position(&pos);
                    }
                    owner_guard.clear_status(crate::common::ObjectStatusMaskType::from_status(
                        crate::object::ObjectStatusTypes::IgnoringStealth,
                    ));
                    turret.set_did_fire(true);
                    return Ok(StateReturnType::Success);
                } else {
                    weapon_set.apply_pending_shared_fire();
                    owner_guard.weapon_set = weapon_set;
                    return Ok(StateReturnType::Failure);
                }
            }
            return Ok(StateReturnType::Continue);
        }

        // No target, transition to Hold
        Ok(StateReturnType::Failure)
    }
}

impl StateImplementation for TurretAIFireWeaponState {
    /// Turret states are only stepped through their owner's machine, which
    /// always loans the turret via `update_with_owner`; there is no owner-free
    /// step to run here.
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    fn on_enter_with_owner(&mut self, owner: &mut dyn Any) -> StateReturnType {
        match TurretState::downcast_owner(owner) {
            Some(turret) => self
                .classic_on_enter(turret)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_owner(&mut self, owner: &mut dyn Any) -> StateReturnType {
        match TurretState::downcast_owner(owner) {
            Some(turret) => self
                .classic_on_update(turret)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_exit(&mut self, status: StateExitType) {
        // on_exit has no owner loan available; the exit only touches the owner
        // object, resolved through the machine's owner id.
        let owner_id = self.base.base.owner_id;
        if owner_id != crate::common::INVALID_ID {
            if let Some(owner) = crate::helpers::TheGameLogic::find_object_by_id(owner_id)
                .or_else(|| OBJECT_REGISTRY.get_object(owner_id))
            {
                if let Ok(mut owner_guard) = owner.write() {
                    owner_guard.clear_status(crate::common::ObjectStatusMaskType::from_status(
                        crate::object::ObjectStatusTypes::IsFiringWeapon,
                    ));
                    owner_guard.clear_status(crate::common::ObjectStatusMaskType::from_status(
                        crate::object::ObjectStatusTypes::IgnoringStealth,
                    ));
                    if owner_guard.weapon_set.get_current_weapon_mut().is_some_and(|weapon| {
                        weapon.observe_status() == crate::weapon::WeaponStatus::PreAttack
                    }) {
                        owner_guard.cancel_pre_attack_for_current_weapon();
                    }
                }
            }
        }
        let _ = status;
    }

    /// Transition predicates run while the step already holds `&mut TurretAI`,
    /// so they resolve purely from the state's mirrored owner/goal ids.
    fn evaluate_transition_payload(&self, payload: &(dyn Any + Send + Sync)) -> Option<bool> {
        payload
            .downcast_ref::<TurretFireRangeCheck>()
            .map(|_| self.out_of_weapon_range_object())
    }

    fn get_name(&self) -> &str {
        self.base.get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.set_id(id);
    }

    fn bind_goal_object_id(&mut self, id: ObjectID) {
        self.base.bind_goal_object_id(id);
    }

    fn get_machine_goal_object(&self) -> Result<Option<SharedObjectHandle>, String> {
        let id = self.base.base.goal_object_id;
        if id == crate::common::INVALID_ID {
            return Ok(None);
        }
        Ok(crate::helpers::TheGameLogic::find_object_by_id(id)
            .or_else(|| OBJECT_REGISTRY.get_object(id)))
    }

    fn is_attack(&self) -> bool {
        true
    }

    fn is_busy(&self) -> bool {
        true
    }
}

/// Helper function to calculate frame sleep time
pub fn frame_to_sleep_time(
    frame1: u32,
    frame2: Option<u32>,
    frame3: Option<u32>,
    frame4: Option<u32>,
) -> StateReturnType {
    let mut min_frame = frame1;

    if let Some(f2) = frame2 {
        min_frame = min_frame.min(f2);
    }
    if let Some(f3) = frame3 {
        min_frame = min_frame.min(f3);
    }
    if let Some(f4) = frame4 {
        min_frame = min_frame.min(f4);
    }

    let current_frame = TheGameLogic::get_frame();

    if min_frame > current_frame {
        StateReturnType::Sleep(min_frame - current_frame)
    } else {
        StateReturnType::Continue
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurretTargetKind {
    None,
    Object,
    Position,
}

#[cfg(test)]
mod tests;
