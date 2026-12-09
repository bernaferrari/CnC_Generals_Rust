#![allow(deprecated, unused_imports, dead_code)]

use super::*;

use crate::action_manager::{CanEnterType, TheActionManager};
use crate::ai::dock::AIDockMachine;
use crate::ai::group::AIGroup;
use crate::ai::guard::{AIGuardMachine, GuardStateType};
use crate::ai::guard_retaliate::AIGuardRetaliateMachine;
use crate::ai::object_registry::get_legacy_object;
use crate::ai::pathfind::Path;
use crate::ai::squad::Squad;
use crate::ai::tn_guard::{AITNGuardMachine, TNGuardStateType};
use crate::ai::{
    AiCommandInterface, AiCommandParams, GuardMode, MoodMatrixAction, PartitionFilter,
    mood_matrix_adjustment, mood_matrix_parameters, resolve_attack_priority_info_for_object,
    search_qualifiers, the_ai,
};
use crate::attack::{AbleToAttackType, CanAttackResult};
use crate::command_button::CommandButton;
use crate::common::coord::*;
use crate::common::*;
use crate::damage::DamageInfo;
use crate::helpers::{TheAudio, TheGameLogic, ThePartitionManager, get_game_logic_random_value};
use crate::locomotor::LocomotorAppearance;
use crate::modules::{
    AIUpdateInterface, AIUpdateInterfaceExt, BodyModuleInterfaceExt, ContainModuleInterfaceExt,
    ContainWant, ExitDoorType, FAST_AS_POSSIBLE, PhysicsBehaviorExt,
};
use crate::object::production::AIFreeToExitType;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::*;
use crate::path::PATHFIND_CELL_SIZE_F;
use crate::physics::GRAVITY;
use crate::player::PlayerType;
use crate::polygon_trigger::PolygonTrigger;
use crate::scripting::engine::get_script_engine;
use crate::state_machine::cpp_state::{CppState, cpp_transition, register_cpp_state};
use crate::state_machine::*;
use crate::team::{Team, TeamID, TheTeamFactory};
use crate::terrain::get_terrain_logic;
use crate::waypoint::{Waypoint, WaypointId};
use crate::weapon::{
    NO_MAX_SHOTS_LIMIT, Weapon, WeaponChoiceCriteria, WeaponLockType, WeaponSlotType, WeaponStatus,
};
use game_engine::common::system::GeometryType;

use crate::common::INVALID_ID;

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Mutex as StdMutex, OnceLock, RwLock, Weak};

fn test_guard() -> std::sync::MutexGuard<'static, ()> {
    static TEST_LOCK: OnceLock<StdMutex<()>> = OnceLock::new();
    TEST_LOCK
        .get_or_init(|| StdMutex::new(()))
        .lock()
        .unwrap_or_else(|err| err.into_inner())
}

fn unique_missing_waypoint_name() -> String {
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("__codex_missing_waypoint_{id}__")
}

fn unique_polygon_trigger_id() -> i32 {
    static NEXT_ID: AtomicI32 = AtomicI32::new(1_000_000);
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

#[test]
fn add_to_goal_path_deduplicates_terminal_point() {
    let _guard = test_guard();
    let mut machine = AIStateMachine::new(Weak::<RwLock<Object>>::new(), "ai-path");
    let p0 = Coord3D::new(1.0, 2.0, 3.0);
    let p1 = Coord3D::new(4.0, 5.0, 6.0);

    machine.add_to_goal_path(&p0);
    machine.add_to_goal_path(&p0);
    machine.add_to_goal_path(&p1);

    assert_eq!(machine.get_goal_path_size(), 2);
    assert_eq!(machine.get_goal_path_position(0), Some(&p0));
    assert_eq!(machine.get_goal_path_position(1), Some(&p1));
}

#[test]
fn set_state_returns_base_state_machine_result() {
    let _guard = test_guard();
    let mut expected_machine =
        AIStateMachine::new(Weak::<RwLock<Object>>::new(), "ai-state-expected");
    let mut actual_machine = AIStateMachine::new(Weak::<RwLock<Object>>::new(), "ai-state-actual");

    let expected = expected_machine
        .base
        .set_current_state(MACHINE_DONE_STATE_ID);
    let actual = actual_machine.set_state(MACHINE_DONE_STATE_ID);

    assert_eq!(actual, expected);
}

#[test]
fn clear_uses_base_clear_semantics() {
    let _guard = test_guard();
    let mut machine = AIStateMachine::new(Weak::<RwLock<Object>>::new(), "ai-clear");
    assert_eq!(machine.base.init_default_state(), StateReturnType::Continue);
    assert!(machine.get_current_state_id().is_some());

    machine.clear();

    assert_eq!(machine.get_current_state_id(), None);
    assert_eq!(machine.get_goal_path_size(), 0);
}

#[test]
fn set_goal_squad_copies_instead_of_aliasing() {
    let _guard = test_guard();
    let mut machine = AIStateMachine::new(Weak::<RwLock<Object>>::new(), "ai-squad");
    let source = Arc::new(Squad::new());

    machine.set_goal_squad(Some(source.clone()));

    let stored = machine
        .get_goal_squad()
        .expect("goal squad should be set")
        .clone();
    assert!(!Arc::ptr_eq(&stored, &source));
}


#[test]
fn ai_do_command_polygon_updates_machine_goal_polygon() {
    let _guard = test_guard();
    let trigger_id = unique_polygon_trigger_id();
    let trigger_name = format!("__codex_test_trigger_{trigger_id}__");
    let trigger = PolygonTrigger::new(
        trigger_id,
        AsciiString::from(trigger_name.as_str()),
        vec![
            ICoord3D::new(0, 0, 0),
            ICoord3D::new(20, 0, 0),
            ICoord3D::new(20, 20, 0),
        ],
    );
    {
        let terrain_owner_handle = get_terrain_logic();
        let mut terrain = terrain_owner_handle
            .write()
            .expect("terrain logic write lock poisoned");
        terrain.add_trigger_area(trigger);
    }

    let mut machine = AIStateMachine::new(Weak::<RwLock<Object>>::new(), "ai-polygon");
    let mut params = AiCommandParams::new(AiCommandType::GuardArea, CommandSourceType::FromScript);
    params.polygon = Some(trigger_id);

    machine
        .ai_do_command(&params)
        .expect("ai_do_command should succeed");

    assert_eq!(
        machine
            .data
            .goal_polygon
            .as_ref()
            .map(|polygon| polygon.get_id()),
        Some(trigger_id)
    );
    assert_eq!(
        machine
            .base
            .get_goal_polygon()
            .as_ref()
            .map(|polygon| polygon.get_id()),
        Some(trigger_id)
    );
}

















#[test]
fn temporary_state_frame_end_clamps_and_wraps_like_cpp() {
    let _guard = test_guard();
    // C++ AIStates.cpp:944-946 clamps this positive Int-representable count
    // to 1800, then adds it to the unsigned frame. Each case has its own
    // clock scope and state machine, so neither leaks frame state.
    for (now, expected_deadline) in [(1_000, 2_800), (u32::MAX - 10, 1_789)] {
        let _frame = crate::system::game_logic::enter_update_frame(now);
        let mut machine = AIStateMachine::new(Weak::<RwLock<Object>>::new(), "ai-temp");
        let ret = machine.set_temporary_state(AIStateType::Idle as u32, 1_801);

        assert_eq!(ret, StateReturnType::Continue);
        assert_eq!(machine.data.temporary_state_frame_end, expected_deadline);
        assert_eq!(
            machine.data.temporary_state_id,
            Some(AIStateType::Idle as u32)
        );
    }
}

#[test]
fn idle_restake_plan_runs_for_ultra_accurate_and_loco_less() {
    // C++ AIIdleState::doInitIdleState (AIStates.cpp:1323-1347):
    // first updateGoal always runs; ultraAccurate only gates the snap.
    let pos = Coord3D::new(10.0, 20.0, 0.0);
    let ultra = idle_pathfinder_restake_plan(true, true, pos, true);
    assert!(ultra.first_restake, "ultra-accurate units still restake");
    assert!(!ultra.snap, "ultraAccurate gates only the snap");

    let loco_less = idle_pathfinder_restake_plan(true, true, pos, false);
    assert!(
        loco_less.first_restake,
        "loco-less ultraAccurate==false still restakes"
    );
    assert!(loco_less.snap);

    let zero = idle_pathfinder_restake_plan(true, true, Coord3D::new(0.0, 0.0, 0.0), false);
    assert!(!zero.first_restake);
    assert!(!zero.snap);

    let not_idle = idle_pathfinder_restake_plan(false, true, pos, false);
    assert!(!not_idle.first_restake);
}

#[test]
fn fire_weapon_seeds_attack_common_target_only_when_empty() {
    // C++ AIAttackFireWeaponState::onEnter (AIStates.cpp:5153-5156).
    assert!(should_seed_attack_common_target(true, true, INVALID_ID));
    assert!(!should_seed_attack_common_target(true, true, 99));
    assert!(!should_seed_attack_common_target(true, false, INVALID_ID));
    assert!(!should_seed_attack_common_target(false, true, INVALID_ID));
}

#[test]
fn team_change_abort_clears_matching_team_target() {
    // C++ AIAttackState::update (AIStates.cpp:5620-5623 / 5605-5607).
    assert!(team_target_matches_victim(55, 55));
    assert!(!team_target_matches_victim(INVALID_ID, 55));
    assert!(!team_target_matches_victim(55, 99));
    let mut team = Team::new(AsciiString::from("AbortTeam"), 7);
    assert_eq!(team.get_team_target_object(), INVALID_ID);
    clear_team_target_object_if_victim(&mut team, 55);
    assert_eq!(team.get_team_target_object(), INVALID_ID);
}

#[test]
fn nested_attack_machine_picks_up_parent_goal_change() {
    // C++ AIAttackState::update (AIStates.cpp:5629-5633).
    let mut machine = AttackStateMachine::new(Weak::new(), "nested-goal", false, true, false);
    machine.set_goal_object(Some(11));
    assert_eq!(machine.get_goal_object_id(), 11);
    forward_parent_goal_to_nested_machine(&mut machine, 22);
    assert_eq!(machine.get_goal_object_id(), 22);
    forward_parent_goal_to_nested_machine(&mut machine, 22);
    assert_eq!(machine.get_goal_object_id(), 22);
    forward_parent_goal_to_nested_machine(&mut machine, INVALID_ID);
    assert_eq!(machine.get_goal_object_id(), 22);
}

#[test]
fn attack_on_exit_clears_leech_range_mode() {
    // C++ AIAttackState::onExit (AIStates.cpp:5690).
    let _guard = test_guard();
    let id = 9_101_001;
    let object = Arc::new(RwLock::new(Object::new_test(id, 100.0)));
    OBJECT_REGISTRY.register_object(id, &object);
    {
        let mut owner = object.write().expect("owner write");
        let mut tmpl = crate::weapon::WeaponTemplate::new("LeechTest".to_string());
        tmpl.leech_range_weapon = true;
        let mut set = crate::weapon::WeaponTemplateSet::new();
        set.weapon_templates[0] = Some(Arc::new(tmpl));
        owner.weapon_set.add_weapon_template_set(set);
        let flags = crate::weapon::WeaponSetFlags::new();
        owner.refresh_weapon_set().expect("update weapon set");
        owner
            .weapon_set
            .get_weapon_in_slot_mut(WeaponSlotType::Primary)
            .expect("primary weapon")
            .set_leech_range_active(true);
        assert!(
            owner
                .weapon_set
                .get_weapon_in_slot(WeaponSlotType::Primary)
                .expect("primary")
                .has_leech_range()
        );
    }

    let machine = StateMachine::new(Some(Arc::downgrade(&object)), "leech-exit");
    let mut state = AIAttackObjectState::new(&machine, false, false);
    state
        .cpp_on_exit(StateExitType::Normal)
        .expect("cpp_on_exit");
    {
        let owner = object.read().expect("owner read");
        let weapon = owner
            .weapon_set
            .get_weapon_in_slot(WeaponSlotType::Primary)
            .expect("primary after exit");
        assert!(
            !weapon.has_leech_range(),
            "onExit must clear leech-range mode"
        );
    }
    OBJECT_REGISTRY.unregister_object(id);
}


#[test]
fn move_to_disables_destination_adjustment_when_goal_is_ignored_obstacle() {
    #[derive(Debug)]
    struct IgnoreObstacleAi {
        ignored: ObjectID,
    }
    impl AIUpdateInterface for IgnoreObstacleAi {
        fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
        fn is_moving(&self) -> bool {
            false
        }
        fn is_idle(&self) -> bool {
            true
        }
        fn set_movement_target(&mut self, _target: &Coord3D) -> Result<(), String> {
            Ok(())
        }
        fn get_ignored_obstacle_id(&self) -> ObjectID {
            self.ignored
        }
    }

    let _guard = test_guard();
    let owner_id = 9_102_010;
    let target_id = 9_102_011;
    let other_id = 9_102_012;
    let owner = Arc::new(RwLock::new(Object::new_test(owner_id, 100.0)));
    let target = Arc::new(RwLock::new(Object::new_test(target_id, 100.0)));
    let other = Arc::new(RwLock::new(Object::new_test(other_id, 100.0)));
    OBJECT_REGISTRY.register_object(owner_id, &owner);
    OBJECT_REGISTRY.register_object(target_id, &target);
    OBJECT_REGISTRY.register_object(other_id, &other);

    let machine = StateMachine::new(Some(Arc::downgrade(&owner)), "move-to-ignore");

    // Case 1: goal object == ignored_obstacle_id -> adjust_destinations becomes false.
    let mut state_ignored = AIMoveToState::new(&machine);
    state_ignored.bind_goal_object_id(target_id);
    let mut ai_match = IgnoreObstacleAi { ignored: target_id };
    let _ = state_ignored.cpp_on_enter_with_ai(&mut ai_match);
    assert!(
        !state_ignored.adjust_destinations,
        "AIMoveToState must disable destination adjustment when goal == ignoredObstacleID"
    );

    // Case 2: goal object != ignored_obstacle_id -> adjust_destinations stays true.
    let mut state_other = AIMoveToState::new(&machine);
    state_other.bind_goal_object_id(other_id);
    let mut ai_mismatch = IgnoreObstacleAi { ignored: target_id };
    let _ = state_other.cpp_on_enter_with_ai(&mut ai_mismatch);
    assert!(
        state_other.adjust_destinations,
        "AIMoveToState must keep destination adjustment enabled when goal != ignoredObstacleID"
    );

    OBJECT_REGISTRY.unregister_object(owner_id);
    OBJECT_REGISTRY.unregister_object(target_id);
    OBJECT_REGISTRY.unregister_object(other_id);
}

#[test]
fn guard_and_tunnel_network_guard_fail_on_out_of_ammo_like_cpp() {
    #[derive(Debug)]
    struct JetFlagAi {
        is_jet: bool,
    }
    impl AIUpdateInterface for JetFlagAi {
        fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
        fn is_moving(&self) -> bool {
            false
        }
        fn is_idle(&self) -> bool {
            true
        }
        fn set_movement_target(&mut self, _target: &Coord3D) -> Result<(), String> {
            Ok(())
        }
        fn has_jet_ai_update(&self) -> bool {
            self.is_jet
        }
    }

    let _guard = test_guard();
    let owner_id = 9_102_020;
    let owner = Arc::new(RwLock::new(Object::new_test(owner_id, 100.0)));
    OBJECT_REGISTRY.register_object(owner_id, &owner);
    {
        let mut o = owner.write().expect("owner write");
        let mut tmpl = crate::weapon::WeaponTemplate::new("EmptyJetMissile".to_string());
        tmpl.clip_size = 2;
        tmpl.auto_reload_when_idle_frames = 0;
        tmpl.clip_reload_time = 0;
        let mut set = crate::weapon::WeaponTemplateSet::new();
        set.weapon_templates[0] = Some(Arc::new(tmpl));
        o.weapon_set.add_weapon_template_set(set);
        o.refresh_weapon_set().expect("refresh weapon set");
        let weapon = o
            .weapon_set
            .get_weapon_in_slot_mut(WeaponSlotType::Primary)
            .expect("primary weapon");
        weapon.ammo_in_clip = 0;
        weapon.set_status(WeaponStatus::OutOfAmmo);
        assert!(o.observe_out_of_ammo_at(TheGameLogic::get_frame()));
    }

    let machine = StateMachine::new(Some(Arc::downgrade(&owner)), "guard-ammo");

    // 1. AIGuardState fails when owner has JetAIUpdate and is out of ammo.
    let mut guard_jet = AIGuardState::new(&machine);
    guard_jet.guard_machine = Some(AIGuardMachine::new(Arc::downgrade(&owner)));
    let mut jet_ai = JetFlagAi { is_jet: true };
    assert_eq!(
        guard_jet.cpp_on_update_with_ai(&mut jet_ai).expect("jet guard update"),
        StateReturnType::Failure,
        "AIGuardState must fail when jet AI unit is out of ammo"
    );

    // 2. AITunnelNetworkGuardState fails whenever non-projectile owner is out of ammo.
    let mut tn_guard = AITunnelNetworkGuardState::new(&machine);
    tn_guard.guard_machine = Some(AITNGuardMachine::new(Arc::downgrade(&owner)));
    assert_eq!(
        tn_guard.cpp_on_update().expect("tn guard update"),
        StateReturnType::Failure,
        "AITunnelNetworkGuardState must fail when non-projectile owner is out of ammo"
    );

    OBJECT_REGISTRY.unregister_object(owner_id);
}
