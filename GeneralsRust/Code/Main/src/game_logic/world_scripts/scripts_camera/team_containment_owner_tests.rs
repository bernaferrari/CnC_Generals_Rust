//! CPP ScriptConditions1994 and ScriptEngine7965: canonical team containment.
use super::named_command_test_support::{world, world_with};
use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use crate::command_system::{CommandType, GameCommand, ModifierKeys};
use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};
use crate::game_logic::ScriptInterpreter;
use generals_sim::scripting::driver::ScriptExecutionDriver;
use generals_sim::scripting::world::ScriptOwnerQuery;

/// All objects and both containment definitions enter through one receiving
/// catalog before the first live object is born.
fn receiving_world() -> GameLogic {
    let source = r#"
Object OwnedNamedInfantry
 KindOf = INFANTRY SELECTABLE CAN_ATTACK
 TransportSlotCount = 1
 Locomotor = SET_NORMAL BasicHumanLocomotor
 Locomotor = SET_PANIC RedguardLocomotor
 Body = ActiveBody Health
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = AIUpdateInterface OwnedAI
 End
End
Object OwnedTeamTransport
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody Health
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = TransportContain Cargo
  Slots = 2
  AllowInsideKindOf = INFANTRY
 End
End
Object OwnedScriptCave
 KindOf = STRUCTURE SELECTABLE
 Body = ActiveBody Health
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = CaveContain Cargo
  ContainMax = 2
  CaveIndex = 0
 End
End
"#;
    let mut world = GameLogic::new();
    world.battle.bounds.world_min = Vec3::ZERO;
    world.battle.bounds.world_max = Vec3::splat(1000.0);
    world
        .admit_locomotor_definitions(
            crate::game_logic::locomotor_bootstrap::default_host_locomotor_store(),
        )
        .expect("owned locomotor baseline");
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "OwnedTeamContain.ini".into(),
                source.into(),
            )])
            .unwrap(),
        )
        .unwrap();
    world.add_player(Player::new(1, Team::USA, "NamedOwner", true));
    world.add_player(Player::new(2, Team::China, "NamedVictim", false));
    world
}
fn spawn_named_pair(world: &mut GameLogic) -> (ObjectId, ObjectId) {
    let unit = world
        .create_object_for_player("OwnedNamedInfantry", 1, Vec3::new(50.0, 0.0, 50.0))
        .unwrap();
    let target = world
        .create_object_for_player("OwnedNamedInfantry", 2, Vec3::new(70.0, 0.0, 70.0))
        .unwrap();
    world.host_object_mut(unit).unwrap().identity.name = "NamedUnit".into();
    world.host_object_mut(target).unwrap().identity.name = "NamedTarget".into();
    let object = world.host_object_mut(unit).unwrap();
    object.set_formation(19, glam::Vec2::new(4.0, 6.0));
    object.armament.firing.max_shots_to_fire = 3;
    assert!(world.apply_unit_locomotor_set(unit, "panic"));
    assert_eq!(
        world
            .host_object(unit)
            .unwrap()
            .motion.locomotor.cur_locomotor_name
            .as_deref(),
        Some("RedguardLocomotor")
    );
    assert_eq!(
        world
            .host_object(unit)
            .unwrap()
            .motion.locomotor.cur_locomotor_set
            .as_deref(),
        Some("SET_PANIC")
    );
    (unit, target)
}
fn roster(owner: &GameLogic, member: ObjectId) -> u32 {
    owner.with_own_services(|| {
        let mut factory = owner.team_factory.lock().unwrap();
        factory
            .init_team("ContainedTeam".into(), "NamedOwner".into(), false, None)
            .unwrap();
        let team = factory.create_inactive_team("ContainedTeam").unwrap();
        let mut team = team.write().unwrap();
        team.set_active();
        team.add_member(member.0);
        team.get_id()
    })
}
#[test]
fn actual_transport_team_wait_observes_only_driving_roster_and_physical_containment() {
    let mut owner = receiving_world();
    let mut peer = receiving_world();
    let (unit, _target) = spawn_named_pair(&mut owner);
    let (peer_unit, _peer_target) = spawn_named_pair(&mut peer);
    assert_eq!(unit, peer_unit);
    let team = roster(&owner, unit);
    assert_eq!(team, roster(&peer, peer_unit));
    let transport = owner
        .create_object_for_player("OwnedTeamTransport", 1, Vec3::new(50.0, 0.0, 50.0))
        .unwrap();
    owner.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: transport,
        },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![unit],
        modifier_keys: ModifierKeys::default(),
    });
    owner.process_commands();
    owner
        .update_ai(&[unit, transport], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        owner.host_object(unit).unwrap().transit.contained_by,
        Some(transport)
    );
    let engine = crate::game_logic::detached_script_interpreter();
    for all in [true, false] {
        assert_eq!(
            HostScriptExecutionDriver::with_interpreter(&mut owner, &engine).team_contained(
                "ContainedTeam",
                None,
                None,
                all
            ),
            ScriptOwnerQuery::Present(true)
        );
        assert_eq!(
            HostScriptExecutionDriver::with_interpreter(&mut peer, &engine).team_contained(
                "ContainedTeam",
                None,
                None,
                all
            ),
            ScriptOwnerQuery::Present(false)
        );
    }
    owner.set_fixture_object_contained_by(unit, None);
    owner
        .host_object_mut(unit)
        .unwrap()
        .restore_ai_state(AIState::Exiting);
    assert_eq!(
        HostScriptExecutionDriver::with_interpreter(&mut owner, &engine).team_contained(
            "ContainedTeam",
            None,
            None,
            false
        ),
        ScriptOwnerQuery::Present(false)
    );
    assert_eq!(
        HostScriptExecutionDriver::with_interpreter(&mut owner, &engine)
            .team_contained("Missing", None, None, true),
        ScriptOwnerQuery::Missing
    );
}
#[test]
fn authored_cave_index_driver_updates_exact_owner_network_and_rejects_occupied_switch() {
    let mut owner = receiving_world();
    let mut peer = receiving_world();
    let (unit, _target) = spawn_named_pair(&mut owner);
    let _peer_pair = spawn_named_pair(&mut peer);
    let cave = owner
        .create_object_for_player("OwnedScriptCave", 1, Vec3::ZERO)
        .unwrap();
    let peer_cave = peer
        .create_object_for_player("OwnedScriptCave", 1, Vec3::ZERO)
        .unwrap();
    assert_eq!(cave, peer_cave);
    owner.host_object_mut(cave).unwrap().identity.name = "CaveB".into();
    peer.host_object_mut(peer_cave).unwrap().identity.name = "CaveB".into();
    owner.initialize_receiving_named_cache_for_fixture();
    peer.initialize_receiving_named_cache_for_fixture();
    let engine = crate::game_logic::detached_script_interpreter();
    assert_eq!(
        HostScriptExecutionDriver::with_interpreter(&mut owner, &engine)
            .set_named_cave_index("CaveB", 3, None),
        Some(())
    );
    assert_eq!(owner.economy.infrastructure.cave_system.index_of(cave), Some(3));
    assert_eq!(peer.economy.infrastructure.cave_system.index_of(cave), Some(0));
    assert!(owner.economy.infrastructure.cave_system.record_enter(3, unit, cave, Team::USA).0);
    HostScriptExecutionDriver::with_interpreter(&mut owner, &engine)
        .set_named_cave_index("CaveB", 4, None);
    assert_eq!(owner.economy.infrastructure.cave_system.index_of(cave), Some(3));
}

#[test]
fn authored_cave_index_uses_cached_name_or_calling_object() {
    use generals_sim::scripting::context::ScriptContext;
    use generals_sim::scripting::program::THIS_OBJECT;

    let prepare = || {
        let mut world = receiving_world();
        let cave = world
            .create_object_for_player("OwnedScriptCave", 1, Vec3::ZERO)
            .unwrap();
        assert!(world.set_host_object_name(cave, "CachedCave"));
        world.initialize_receiving_named_cache_for_fixture();
        assert!(world.set_host_object_name(cave, "FieldOnlyCave"));
        (world, cave)
    };
    let (mut owner, cave) = prepare();
    let (mut peer, peer_cave) = prepare();
    assert_eq!(cave, peer_cave);
    let engine = crate::game_logic::detached_script_interpreter();
    let run = |world: &mut GameLogic, name: &str, index| {
        let mut action = ScriptAction::new(ScriptActionType::SetCaveIndex);
        action
            .add_parameter(Parameter::with_string(ParameterType::Unit, name.into()))
            .unwrap();
        action
            .add_parameter(Parameter::with_int(ParameterType::Int, index))
            .unwrap();
        engine
            .friend_execute_action_with_driver_checked(
                &action,
                None,
                ScriptContext::at_frame(0),
                &mut HostScriptExecutionDriver::with_interpreter(world, &engine),
            )
            .unwrap();
    };

    run(&mut owner, "OwnedScriptCave", 1);
    run(&mut owner, "FieldOnlyCave", 1);
    assert_eq!(owner.economy.infrastructure.cave_system.index_of(cave), Some(0));
    run(&mut owner, "CachedCave", 2);
    assert_eq!(owner.economy.infrastructure.cave_system.index_of(cave), Some(2));

    let _invocation = engine.enter_object_call(cave.0);
    run(&mut owner, THIS_OBJECT, 3);
    assert_eq!(owner.economy.infrastructure.cave_system.index_of(cave), Some(3));
    assert_eq!(peer.economy.infrastructure.cave_system.index_of(peer_cave), Some(0));
    run(&mut peer, THIS_OBJECT, 4);
    assert_eq!(peer.economy.infrastructure.cave_system.index_of(peer_cave), Some(4));
    assert_eq!(owner.economy.infrastructure.cave_system.index_of(cave), Some(3));
}

#[test]
fn train_held_action_before_first_tick_is_owned_and_failed_restore_preserves_peer() {
    use crate::save_load::snapshot::{SnapshotBuilder, apply_world_lifecycle};
    use generals_sim::scripting::context::ScriptContext;
    let train_content = || {
        world_with(
            &[crate::fixture_content::FixtureObject::new("CivilianTrainEngine")
                .kind_of("VEHICLE")
                .health(100.0)
                // C++ doNamedSetTrainHeld requires a real RailroadBehavior
                // module (ScriptActions.cpp:6361-6375); a train-like name is
                // not sufficient for receiving-backed templates.
                .module("Behavior = RailroadBehavior Rail\n IsLocomotive = Yes\nEnd")],
            &[],
            "",
        )
    };
    let (mut owner, _, _) = train_content();
    let (mut peer, _, _) = train_content();
    let train = owner
        .create_object_for_player("CivilianTrainEngine", 1, Vec3::ZERO)
        .unwrap();
    let peer_train = peer
        .create_object_for_player("CivilianTrainEngine", 1, Vec3::ZERO)
        .unwrap();
    assert_eq!(train, peer_train);
    owner.host_object_mut(train).unwrap().identity.name = "OwnedTrain".into();
    peer.host_object_mut(train).unwrap().identity.name = "OwnedTrain".into();
    assert!(owner.add_receiving_named_script_object(train));
    assert!(peer.add_receiving_named_script_object(peer_train));
    let engine = crate::game_logic::detached_script_interpreter();
    let context = ScriptContext::at_frame(0);
    let mut action = ScriptAction::new(ScriptActionType::SetTrainHeld);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Unit,
            "OwnedTrain".into(),
        ))
        .unwrap();
    action
        .add_parameter(Parameter::with_int(ParameterType::Int, 1))
        .unwrap();
    owner.with_own_services_mut(|owner| {
        engine.friend_execute_action_with_driver(
            &action,
            None,
            context,
            &mut HostScriptExecutionDriver::with_interpreter(owner, &engine),
        );
    });
    assert!(owner.railroad_car(train).unwrap().held);
    assert!(peer.railroad_car(train).is_none());
    peer.set_railroad_held(train, false);
    assert!(!peer.railroad_car(train).unwrap().held);
    let tail = SnapshotBuilder::new().create_world_snapshot(&owner).expect("valid lifecycle capture");
    owner.set_railroad_held(train, false);
    apply_world_lifecycle(&tail, &mut owner).unwrap();
    assert!(owner.railroad_car(train).unwrap().held);
    assert!(!peer.railroad_car(train).unwrap().held);
    let mut broken = tail;
    broken.railroad_cars.push(broken.railroad_cars[0].clone());
    assert!(apply_world_lifecycle(&broken, &mut owner).is_err());
    assert!(owner.railroad_car(train).unwrap().held);
    assert!(!peer.railroad_car(train).unwrap().held);
    owner.reset();
    assert!(owner.railroad_car(train).is_none());
    assert!(!peer.railroad_car(train).unwrap().held);
}

#[test]
fn train_hold_resolves_this_object_from_the_running_subroutine() {
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Script, ScriptList, THIS_OBJECT,
    };

    let content = || world_with(
        &[crate::fixture_content::FixtureObject::new("CivilianTrainEngine")
            .kind_of("VEHICLE")
            .health(100.0)
            // C++ doNamedSetTrainHeld requires a real RailroadBehavior
            // module (ScriptActions.cpp:6361-6375); a train-like name is
            // not sufficient for receiving-backed templates.
            .module("Behavior = RailroadBehavior Rail\n IsLocomotive = Yes\nEnd")],
        &[],
        "",
    );
    let (mut receiving, _, _) = content();
    let (peer, _, _) = content();
    let train = receiving
        .create_object_for_player("CivilianTrainEngine", 1, Vec3::ZERO)
        .unwrap();
    let mut peer = peer;
    let peer_train = peer
        .create_object_for_player("CivilianTrainEngine", 1, Vec3::ZERO)
        .unwrap();
    assert_eq!(train, peer_train);

    let mut action = ScriptAction::new(ScriptActionType::SetTrainHeld);
    action.add_parameter(Parameter::with_string(ParameterType::Unit, THIS_OBJECT.into())).unwrap();
    action.add_parameter(Parameter::with_int(ParameterType::Int, 1)).unwrap();
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut sub = Script::new();
    sub.script_name = "HoldCallingTrain".into();
    sub.is_subroutine = true;
    sub.condition = Some(Box::new(branch));
    sub.action = Some(Box::new(action));
    let mut programs = ScriptList::new();
    programs.append_script(Box::new(sub));
    let engine = crate::game_logic::detached_script_interpreter();
    engine.install_script_list(0, Some(Box::new(programs)), |lo, _| lo, |_| None).unwrap();

    peer.with_own_services(|| {
        assert!(engine.run_object_script_with_driver(
            "HoldCallingTrain",
            train.0,
            generals_sim::scripting::context::ScriptContext::at_frame(0),
            &mut HostScriptExecutionDriver::with_interpreter(&mut receiving, &engine),
        ).unwrap());
    });
    assert!(
        receiving.railroad_car(train).is_some_and(|car| car.held),
        "THIS_OBJECT must hold the receiving subroutine's train"
    );
    assert!(peer.railroad_car(peer_train).is_none());
}

impl GameLogic {
    /// Exercise the actual borrowed action ingress from native train fixtures.
    pub(crate) fn execute_train_held_script_for_test(&mut self, name: &str, held: bool) {
        self.with_own_services_mut(|this| {
            let engine = crate::game_logic::detached_script_interpreter();
            let context = generals_sim::scripting::context::ScriptContext::at_frame(this.timing.frame);
            let mut action = ScriptAction::new(ScriptActionType::SetTrainHeld);
            action
                .add_parameter(Parameter::with_string(ParameterType::Unit, name.into()))
                .unwrap();
            action
                .add_parameter(Parameter::with_int(ParameterType::Int, i32::from(held)))
                .unwrap();
            engine.friend_execute_action_with_driver(
                &action,
                None,
                context,
                &mut HostScriptExecutionDriver::with_interpreter(this, &engine),
            );
        })
    }
}
