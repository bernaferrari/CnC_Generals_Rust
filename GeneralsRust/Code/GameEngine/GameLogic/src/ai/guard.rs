use crate::action_manager::{CanEnterType, TheActionManager};
use crate::ai::states::{AIAttackObjectState, AIEnterState, AIPickUpCrateState};
use crate::ai::{GuardMode, object_registry::get_legacy_object, the_ai, vision_factors};
use crate::attack::{AbleToAttackType, CanAttackResult};
use crate::common::coord::*;
use crate::common::vector_ext::Vector3Ext;
use crate::common::*;
use crate::game_logic::ai_internal_move_to_state::AIInternalMoveToState;
use crate::helpers::{TheGameLogic, ThePartitionManager, game_logic_random_value};
use crate::modules::AIUpdateInterfaceExt;
use crate::object::Object;
use crate::path::PATHFIND_CELL_SIZE_F;
use crate::polygon_trigger::PolygonTrigger;
use crate::state_machine::*;
use crate::terrain::get_terrain_logic;
use std::sync::{Arc, RwLock, Weak};

mod aggressor_state;
mod idle_return_states;
mod inner_outer_states;
mod machine;
mod targeting;

pub use aggressor_state::AIGuardAttackAggressorState;
pub use idle_return_states::{AIGuardIdleState, AIGuardPickUpCrateState, AIGuardReturnState};
pub use inner_outer_states::{AIGuardInnerState, AIGuardOuterState};
pub use machine::AIGuardMachine;

/// Guard state enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardStateType {
    /// Attack anything within this area till death
    Inner = 5000,
    /// Wait till something shows up to attack
    Idle = 5001,
    /// Attack anything within this area that has been aggressive, until the timer expires
    Outer = 5002,
    /// Restore to a position within the inner circle
    Return = 5003,
    /// Pick up a crate from an enemy we killed
    GetCrate = 5004,
    /// Attack something that attacked me (that I can attack)
    AttackAggressor = 5005,
}

/// Exit conditions for attack states
#[derive(Debug, Clone)]
pub struct ExitConditions {
    /// Bitmask of conditions to consider
    conditions_to_consider: u32,
    /// Center position for radius checks
    center: Coord3D,
    /// Radius squared for distance checks
    radius_sqr: f32,
    /// Frame at which we give up attacking
    attack_give_up_frame: u32,
}

/// Exit condition flags
pub mod exit_conditions {
    pub const ATTACK_EXIT_IF_OUTSIDE_RADIUS: u32 = 0x01;
    pub const ATTACK_EXIT_IF_EXPIRED_DURATION: u32 = 0x02;
    pub const ATTACK_EXIT_IF_NO_UNIT_FOUND: u32 = 0x04;
}

// State implementations
//
// C++ guard states reached the machine through the machine pointer
// (`getMachine()`); the machine is owned by `AIGuardMachine` here, so states
// retain the machine's exact weak owner in legacy `State` bookkeeping and
// receive the loaned machine through
// `update_with_owner` / `on_enter_with_owner` — the loaned-machine equivalent
// of C++'s `getMachine()`.

/// Shared helper for guard state implementations
#[derive(Debug)]
pub struct GuardState {
    base: State,
}

impl GuardState {
    fn new(machine: &StateMachine, name: &str) -> Self {
        // `State::new` captures the machine's weak owner but no machine handle:
        // the machine owns its states, never the other way round.
        Self {
            base: State::new(machine, name),
        }
    }

    fn state(&self) -> &State {
        &self.base
    }

    fn state_mut(&mut self) -> &mut State {
        &mut self.base
    }

    fn owner_arc(&self) -> Option<Arc<RwLock<Object>>> {
        self.base.get_machine_owner()
    }

    fn downcast_machine(owner: &mut dyn std::any::Any) -> Option<&mut AIGuardMachine> {
        owner.downcast_mut::<AIGuardMachine>()
    }
}

#[cfg(test)]
mod tests {
    use super::aggressor_state::last_damage_overrides_nemesis;
    use super::targeting::guardee_moved_beyond_return_threshold;
    use super::*;
    use std::sync::Weak as StdWeak;

    #[test]
    fn constructor_defines_states_without_entering() {
        // C++ AIGuard.cpp:141-168 defines the state graph in the constructor;
        // AIStates.cpp:6690 initializes only after target/mode are configured.
        let machine = AIGuardMachine::new(StdWeak::new());
        assert_eq!(machine.state_machine.get_current_state_id(), None);
        assert_eq!(
            machine
                .state_machine
                .get_state_name_by_id(GuardStateType::Inner as u32),
            Some("AIGuardInner")
        );
    }

    #[test]
    fn machine_and_states_keep_the_exact_weak_owner() {
        use crate::object::Object;
        use std::sync::{Arc, RwLock};

        let owner_a = Arc::new(RwLock::new(Object::new_test(77, 100.0)));
        let owner_b = Arc::new(RwLock::new(Object::new_test(77, 200.0)));
        let machine_a = AIGuardMachine::new(Arc::downgrade(&owner_a));
        let machine_b = AIGuardMachine::new(Arc::downgrade(&owner_b));
        assert!(Arc::ptr_eq(
            &machine_a.friend_owner_arc().unwrap(),
            &owner_a
        ));
        assert!(Arc::ptr_eq(
            &machine_b.friend_owner_arc().unwrap(),
            &owner_b
        ));

        let state_a = AIGuardInnerState::new(&machine_a.state_machine);
        let state_b = AIGuardInnerState::new(&machine_b.state_machine);
        assert!(Arc::ptr_eq(&state_a.get_machine_owner().unwrap(), &owner_a));
        assert!(Arc::ptr_eq(&state_b.get_machine_owner().unwrap(), &owner_b));

        drop(owner_a);
        assert!(machine_a.friend_owner_arc().is_none());
        assert!(state_a.get_machine_owner().is_err());
    }

    #[test]
    fn explicit_state_initialization_enters_exactly_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        #[derive(Debug)]
        struct EntryProbe {
            id: StateId,
            entries: Arc<AtomicUsize>,
        }

        impl StateImplementation for EntryProbe {
            fn on_enter(&mut self) -> StateReturnType {
                self.entries.fetch_add(1, Ordering::SeqCst);
                StateReturnType::Continue
            }

            fn update(&mut self) -> StateReturnType {
                StateReturnType::Continue
            }

            fn get_name(&self) -> &str {
                "GuardInitEntryProbe"
            }

            fn get_id(&self) -> StateId {
                self.id
            }

            fn set_id(&mut self, id: StateId) {
                self.id = id;
            }
        }

        let entries = Arc::new(AtomicUsize::new(0));
        let mut state_machine = StateMachine::empty();
        state_machine.define_state(
            70_001,
            Box::new(EntryProbe {
                id: INVALID_STATE_ID,
                entries: entries.clone(),
            }),
            None,
            None,
            None,
        );
        assert_eq!(entries.load(Ordering::SeqCst), 0);
        assert_eq!(
            state_machine.init_default_state(),
            StateReturnType::Continue
        );
        assert_eq!(entries.load(Ordering::SeqCst), 1);
        assert!(state_machine.init_default_state().is_failure());
        assert_eq!(entries.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn guard_machine_settles_in_idle_and_stays_there() {
        // IDLE is the one guard state whose enter does not need the owner
        // object, so it lands (and stays) even with no resolvable owner.
        let mut machine = AIGuardMachine::new(StdWeak::new());
        machine.set_state(GuardStateType::Idle);
        assert_eq!(
            machine.state_machine.get_current_state_id(),
            Some(GuardStateType::Idle as u32)
        );
    }

    #[test]
    fn guard_states_copy_their_machine_owner_and_flags() {
        let machine = StateMachine::new_with_owner_id(77, "test_guard_states");
        let inner = AIGuardInnerState::new(&machine);
        let idle = AIGuardIdleState::new(&machine);
        let aggressor = AIGuardAttackAggressorState::new(&machine);

        // The owner id was copied once at define time — the states' only link
        // back to the machine that owns them.
        assert_eq!(inner.get_machine_owner_id().ok(), Some(77));
        assert_eq!(idle.get_machine_owner_id().ok(), Some(77));
        assert_eq!(aggressor.get_machine_owner_id().ok(), Some(77));

        assert!(idle.is_guard_idle());
        assert!(!idle.is_attack());
        assert!(!idle.is_busy()); // idle is the one guard state that is not busy
        assert!(inner.is_attack() == false); // not attacking until it enters
        assert_eq!(idle.get_name(), "AIGuardIdleState");
    }

    #[test]
    fn guard_machine_fields_are_isolated_per_machine() {
        let owner_a = Arc::new(RwLock::new(Object::new_test(77, 100.0)));
        let owner_b = Arc::new(RwLock::new(Object::new_test(78, 100.0)));

        let mut machine_a = AIGuardMachine::new(Arc::downgrade(&owner_a));
        let mut machine_b = AIGuardMachine::new(Arc::downgrade(&owner_b));

        machine_a.set_nemesis_id(101);
        machine_b.set_nemesis_id(202);
        machine_a.set_target_to_guard(Some(&owner_a));

        assert_eq!(machine_a.get_nemesis_id(), 101);
        assert_eq!(machine_b.get_nemesis_id(), 202);
        assert_ne!(machine_a.target_to_guard, crate::common::INVALID_ID);
        assert_eq!(machine_b.target_to_guard, crate::common::INVALID_ID);
    }

    #[test]
    fn guard_pending_state_applies_after_the_step_returns() {
        let mut machine = AIGuardMachine::new(StdWeak::new());
        machine.set_state(GuardStateType::Idle);

        // A state requests its transition mid-step through the loaned machine;
        // the request is queued here the same way and applied by `update` only
        // after the step's own transitions ran. IDLE re-entry is owner-free,
        // so the applied request lands deterministically.
        machine.pending_state = Some(GuardStateType::Idle as u32);
        machine.update();

        assert!(machine.pending_state.is_none(), "request must be consumed");
        assert_eq!(
            machine.state_machine.get_current_state_id(),
            Some(GuardStateType::Idle as u32)
        );
    }

    #[test]
    fn idle_follows_guardee_per_axis_two_cells_not_euclidean_four() {
        // C++ AIGuard.cpp:722-730 — `delta*delta > 4*PATHFIND_CELL_SIZE_F^2` per axis.
        // Pre-fix leftover used Euclidean length > 4 cells, so a 2.5-cell X-only
        // walk (25 world units) would not trip a return-to-post.
        let post = Coord3D::new(0.0, 0.0, 0.0);
        let x_only = Coord3D::new(PATHFIND_CELL_SIZE_F * 2.5, 0.0, 0.0);
        assert!(
            guardee_moved_beyond_return_threshold(&post, &x_only),
            "2.5 cells on X alone must return-to-post"
        );
        let diagonal_under =
            Coord3D::new(PATHFIND_CELL_SIZE_F * 1.5, PATHFIND_CELL_SIZE_F * 1.5, 0.0);
        assert!(
            !guardee_moved_beyond_return_threshold(&post, &diagonal_under),
            "1.5 cells on both axes stays idle (each axis < 2 cells)"
        );
        let exactly_two = Coord3D::new(PATHFIND_CELL_SIZE_F * 2.0, 0.0, 0.0);
        assert!(
            !guardee_moved_beyond_return_threshold(&post, &exactly_two),
            "exactly 2 cells is not greater than the C++ 4*cell*cell threshold"
        );
    }

    #[test]
    fn attack_aggressor_last_damage_overwrites_existing_nemesis() {
        // C++ AIGuard.cpp:791-796 — lastDamageInfo sourceID overwrites nemesis
        // even when a machine goal / prior inner nemesis is already set.
        let prior = 11;
        let attacker = 22;
        assert_eq!(last_damage_overrides_nemesis(attacker, prior), attacker);
        assert_eq!(
            last_damage_overrides_nemesis(crate::common::INVALID_ID, prior),
            prior
        );
        assert_eq!(
            last_damage_overrides_nemesis(attacker, crate::common::INVALID_ID),
            attacker
        );
    }

    #[test]
    fn return_and_crate_construct_internal_move_helpers() {
        // C++ AIGuard.h:193 AIGuardReturnState : public AIInternalMoveToState
        // C++ AIGuard.cpp:744 AIGuardPickUpCrateState : public AIPickUpCrateState
        let machine = StateMachine::new_with_owner_id(77, "test_guard_return");
        let ret = AIGuardReturnState::new(&machine);
        let _ = ret.move_helper.get_adjusts_destination();
        let crate_state = AIGuardPickUpCrateState::new(&machine);
        assert!(crate_state.crate_state.is_none());
    }

    #[test]
    fn inner_outer_aggressor_wrap_ai_attack_object_state() {
        // C++ AIGuard.cpp:397/520/815 construct AIAttackState, not a bare AttackStateMachine.
        let machine = StateMachine::new_with_owner_id(77, "test_guard_attack");
        let inner = AIGuardInnerState::new(&machine);
        let outer = AIGuardOuterState::new(&machine);
        let agg = AIGuardAttackAggressorState::new(&machine);
        let _: &Option<AIAttackObjectState> = &inner.attack_state;
        let _: &Option<AIAttackObjectState> = &outer.attack_state;
        let _: &Option<AIAttackObjectState> = &agg.attack_state;
        assert!(inner.attack_state.is_none());
        assert!(outer.attack_state.is_none());
        assert!(agg.attack_state.is_none());
    }
}

#[cfg(test)]
#[path = "guard_held_ai_tests.rs"]
mod guard_held_ai_tests;
