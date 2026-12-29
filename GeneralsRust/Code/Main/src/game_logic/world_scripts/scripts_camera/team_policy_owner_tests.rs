use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use generals_sim::scripting::context::ScriptContext;
use generals_sim::scripting::program::{
    Parameter, ParameterType, ScriptAction, ScriptActionType, THIS_TEAM,
};

const SOURCE: &str = "PolicySource";
const DESTINATION: &str = "PolicyDestination";
const UNIT: &str = "PolicyInfantry";
const SET: &str = "PolicyAttackSet";

fn fixture() -> (GameLogic, [u32; 2], [ObjectId; 2], ObjectId) {
    let mut world = GameLogic::new();
    world.add_player(
        Player::new(1, Team::USA, "PolicyOwner", false).with_script_identity("PolicyOwner"),
    );
    world.add_ai_opponent(1, Team::USA, crate::ai::AIDifficulty::Medium);
    let mut unit = ThingTemplate::new(UNIT);
    unit.add_kind_of(KindOf::Infantry).set_health(100.0);
    unit.set_authored_ai_update_interface(Some(true));
    world.definitions.templates.insert(unit.name.clone(), unit);
    let mut non_ai = ThingTemplate::new("PolicyBuilding");
    non_ai.add_kind_of(KindOf::Structure).set_health(100.0);
    non_ai.set_authored_ai_update_interface(Some(false));
    world.definitions.templates.insert(non_ai.name.clone(), non_ai);

    let teams = {
        let mut factory = world.team_factory.lock().unwrap();
        for (name, priority) in [(SOURCE, 7), (DESTINATION, 20), ("UnusedPolicy", 1)] {
            factory
                .init_team_owned(name.into(), "PolicyOwner".into(), false, None, Some(1))
                .unwrap();
            let mut proto = (*factory.find_team_prototype(name).unwrap()).clone();
            proto.set_production_priority(priority);
            proto.set_production_priority_success_increase(3);
            proto.set_production_priority_failure_decrease(2);
            proto.set_ai_recruitable(true);
            proto.set_units_info(
                0,
                generals_sim::team::CreateUnitsInfo {
                    min_units: 1,
                    max_units: 1,
                    unit_thing_name: UNIT.into(),
                },
            );
            factory.replace_team_prototype(proto);
        }
        [0, 1].map(|_| {
            let team = factory.create_inactive_team(SOURCE).unwrap();
            let mut team = team.write().unwrap();
            team.set_active();
            team.get_id()
        })
    };
    let objects = teams.map(|team| {
        let id = world
            .create_object_for_player(UNIT, 1, Vec3::new(5.0, 0.0, 5.0))
            .unwrap();
        assert!(world.set_host_object_team(id, team).unwrap());
        id
    });
    let non_ai = world
        .create_object_for_player("PolicyBuilding", 1, Vec3::ZERO)
        .unwrap();
    assert!(world.set_host_object_team(non_ai, teams[0]).unwrap());
    world
        .with_owned_script_engine(|engine, _| {
            assert!(engine.interpreter().set_priority_default(SET, 17));
        })
        .unwrap();
    (world, teams, objects, non_ai)
}

fn run(
    world: &mut GameLogic,
    calling: Option<u32>,
    condition: Option<u32>,
    opcode: ScriptActionType,
    team: &str,
    parameter: Option<Parameter>,
) {
    let mut action = ScriptAction::new(opcode);
    action
        .add_parameter(Parameter::with_string(ParameterType::Team, team.into()))
        .unwrap();
    if let Some(parameter) = parameter {
        action.add_parameter(parameter).unwrap();
    }
    world
        .with_owned_script_engine(|engine, world| {
            engine.interpreter().set_condition_team(condition);
            engine
                .friend_execute_action_with_driver_checked(
                    &action,
                    calling,
                    ScriptContext::at_frame(0),
                    &mut HostScriptExecutionDriver::with_interpreter(world, engine),
                )
                .unwrap();
            engine.interpreter().set_condition_team(None);
        })
        .unwrap();
}

fn recruitability(world: &GameLogic, team: u32) -> (bool, bool) {
    let team = world
        .team_factory
        .lock()
        .unwrap()
        .instances()
        .find_by_id(team)
        .unwrap();
    let team = team.read().unwrap();
    (team.is_recruitability_set(), team.is_recruitable())
}

fn prototype_priority(world: &GameLogic, name: &str) -> i32 {
    world
        .team_factory
        .lock()
        .unwrap()
        .find_team_prototype(name)
        .unwrap()
        .get_production_priority()
}

#[test]
fn team_spin_delays_the_named_sequence_without_interrupting_its_ai() {
    use generals_sim::scripting::program::Script;
    use generals_sim::scripting::sequential_scripts::SequentialScript;

    fn prepare(world: &mut GameLogic, source: u32, moving: ObjectId) -> u32 {
        let destination = {
            let mut factory = world.team_factory.lock().unwrap();
            let team = factory.create_inactive_team(DESTINATION).unwrap();
            let mut team = team.write().unwrap();
            team.set_active();
            team.get_id()
        };
        assert!(world.set_host_object_team(moving, destination).unwrap());
        world
            .host_object_mut(moving)
            .unwrap()
            .restore_ai_state(AIState::Moving);
        let flag = |name| {
            let mut action = ScriptAction::new(ScriptActionType::SetFlag);
            action
                .add_parameter(Parameter::with_string(ParameterType::Flag, name))
                .unwrap();
            action
                .add_parameter(Parameter::with_int(ParameterType::Boolean, 1))
                .unwrap();
            Box::new(action)
        };
        let mut spin = ScriptAction::new(ScriptActionType::TeamSpinForFramecount);
        spin.add_parameter(Parameter::with_string(
            ParameterType::Team,
            DESTINATION.into(),
        ))
        .unwrap();
        spin.add_parameter(Parameter::with_int(ParameterType::Int, 3))
            .unwrap();
        let mut caller = Script::new();
        caller.append_action(Box::new(spin));
        caller.append_action(flag("CallerContinued".into()));
        let mut target = Script::new();
        target.append_action(flag("TargetContinued".into()));
        world
            .with_owned_script_engine(|engine, _| {
                for (id, script) in [(source, caller), (destination, target)] {
                    let mut sequence = SequentialScript::new();
                    sequence.team_to_exec_on = Some(id);
                    sequence.script_to_execute_sequentially = Some(Box::new(script));
                    engine.interpreter().sequential().append(sequence);
                }
            })
            .unwrap();
        destination
    }

    let (mut owner, teams, units, _) = fixture();
    let (mut peer, peer_teams, peer_units, _) = fixture();
    assert_eq!((teams, units), (peer_teams, peer_units));
    let destination = prepare(&mut owner, teams[0], units[1]);
    assert_eq!(
        prepare(&mut peer, peer_teams[0], peer_units[1]),
        destination
    );
    owner
        .with_owned_script_engine(|engine, world| {
            let mut driver = HostScriptExecutionDriver::with_interpreter(world, engine);
            driver.with_script_program(|runtime, _, program| {
                for (frame, wait) in [(1, 2), (2, 1), (3, 0)] {
                    runtime.advance_sequences(frame, program)
                        .unwrap();
                    assert!(engine.get_flag("CallerContinued").unwrap().value);
                    assert!(engine.get_flag("TargetContinued").is_none());
                    let heads = engine.snapshot_sequential_scripts();
                    assert_eq!(heads.len(), 1);
                    assert_eq!(heads[0].team_id, destination);
                    assert_eq!(heads[0].frames_to_wait, wait);
                }
                runtime.advance_sequences(4, program)
                    .unwrap();
                assert!(engine.get_flag("TargetContinued").unwrap().value);
                Ok(())
            }).unwrap();
        })
        .unwrap();
    assert_eq!(
        owner.host_object(units[1]).unwrap().ai_state(),
        AIState::Moving
    );
    peer.with_owned_script_engine(|engine, _| {
        assert!(engine.get_flag("CallerContinued").is_none());
        assert!(engine.get_flag("TargetContinued").is_none());
        let heads = engine.snapshot_sequential_scripts();
        assert_eq!(heads.len(), 2);
        assert!(heads.iter().all(|head| head.frames_to_wait == -1));
    })
    .unwrap();
}

#[test]
fn authored_recruitability_is_consumed_by_the_exact_team_instance() {
    let (mut owner, teams, units, _) = fixture();
    let (peer, peer_teams, peer_units, _) = fixture();
    assert_eq!((teams, units), (peer_teams, peer_units));
    // TEAM applies to the matching caller before the same-named condition.
    run(
        &mut owner,
        Some(teams[1]),
        Some(teams[0]),
        ScriptActionType::TeamAvailableForRecruitment,
        SOURCE,
        Some(Parameter::with_int(ParameterType::Boolean, 0)),
    );
    assert_eq!(recruitability(&owner, teams[1]), (true, false));
    assert!(!recruitability(&owner, teams[0]).0);
    assert!(!recruitability(&peer, peer_teams[1]).0);

    assert!(owner.recruit_owned_specific_ai_team_with_ui(1, DESTINATION, 500.0, None, &mut None));
    assert_eq!(
        owner.host_object(units[0]).unwrap().identity.team_instance_name,
        DESTINATION
    );
    assert_eq!(
        owner.host_object(units[1]).unwrap().identity.team_instance_id,
        Some(teams[1])
    );
    assert_eq!(
        peer.host_object(peer_units[0]).unwrap().identity.team_instance_id,
        Some(peer_teams[0])
    );
}

#[test]
fn authored_team_priorities_survive_sync_and_save_without_rewriting_siblings() {
    let (mut owner, teams, units, non_ai) = fixture();
    let (mut peer, peer_teams, peer_units, _) = fixture();
    assert_eq!((teams, units), (peer_teams, peer_units));
    run(
        &mut owner,
        None,
        Some(teams[0]),
        ScriptActionType::TeamIncreasePriority,
        THIS_TEAM,
        None,
    );
    assert_eq!(prototype_priority(&owner, SOURCE), 10);
    run(
        &mut owner,
        Some(teams[0]),
        None,
        ScriptActionType::TeamDecreasePriority,
        THIS_TEAM,
        None,
    );
    assert_eq!(prototype_priority(&owner, SOURCE), 8);
    run(
        &mut owner,
        None,
        None,
        ScriptActionType::TeamIncreasePriority,
        "UnusedPolicy",
        None,
    );
    assert_eq!(prototype_priority(&owner, "UnusedPolicy"), 1);
    assert!(
        owner
            .team_factory
            .lock()
            .unwrap()
            .instances()
            .snapshot_for_prototype("UnusedPolicy")
            .is_empty()
    );

    let attack = |world: &mut GameLogic, team, set: &str| {
        run(
            world,
            Some(team),
            None,
            ScriptActionType::TeamApplyAttackPrioritySet,
            THIS_TEAM,
            Some(Parameter::with_string(
                ParameterType::AttackPrioritySet,
                set.into(),
            )),
        );
    };
    attack(&mut owner, teams[0], SET);
    assert_eq!(
        owner
            .host_object(units[0])
            .unwrap()
            .orders.attack_priority_set
            .as_deref(),
        Some(SET)
    );
    assert!(
        owner
            .host_object(units[1])
            .unwrap()
            .orders.attack_priority_set
            .is_none()
    );
    assert!(
        owner
            .host_object(non_ai)
            .unwrap()
            .orders.attack_priority_set
            .is_none()
    );
    owner.sync_attack_priority_from_script_engine();
    assert_eq!(
        owner
            .attack_priority_info_for(units[0])
            .unwrap()
            .default_priority,
        17
    );
    assert!(owner.attack_priority_info_for(units[1]).is_none());
    assert!(
        owner
            .host_object(non_ai)
            .unwrap()
            .orders.attack_priority_set
            .is_none()
    );
    assert_eq!(prototype_priority(&peer, SOURCE), 7);
    assert!(peer.attack_priority_info_for(peer_units[0]).is_none());

    attack(&mut owner, teams[0], "MissingPrioritySet");
    assert!(
        owner
            .host_object(units[0])
            .unwrap()
            .orders.attack_priority_set
            .is_none()
    );
    let fresh = owner.create_object_for_player(UNIT, 1, Vec3::Y).unwrap();
    assert!(owner.set_host_object_team(fresh, teams[1]).unwrap());
    owner.sync_attack_priority_from_script_engine();
    assert!(owner.attack_priority_info_for(units[0]).is_none());
    assert!(owner.attack_priority_info_for(units[1]).is_none());
    assert_eq!(
        owner.attack_priority_info_for(fresh).unwrap().get_name(),
        SET
    );
    run(
        &mut owner,
        Some(teams[0]),
        None,
        ScriptActionType::TeamAvailableForRecruitment,
        THIS_TEAM,
        Some(Parameter::with_int(ParameterType::Boolean, 0)),
    );

    let builder = crate::save_load::SnapshotBuilder::new();
    let save = builder.create_world_snapshot(&owner).unwrap();
    let encoded = generals_save::codec::encode(&save).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&encoded).unwrap();
    builder.restore_from_snapshot(&decoded, &mut peer).unwrap();
    assert_eq!(prototype_priority(&peer, SOURCE), 8);
    assert_eq!(recruitability(&peer, teams[0]), (true, false));
    assert!(!recruitability(&peer, teams[1]).0);
    peer.with_owned_script_engine(|engine, _| {
        let priorities = engine.interpreter().attack_priorities();
        assert_eq!(priorities.assigned_set(units[0].0), Some(""));
        assert_eq!(priorities.assigned_set(units[1].0), Some(""));
    })
    .unwrap();
    assert!(peer.attack_priority_info_for(units[0]).is_none());
    assert!(peer.attack_priority_info_for(units[1]).is_none());
    assert!(
        peer.host_object(non_ai)
            .unwrap()
            .orders.attack_priority_set
            .is_none()
    );
    assert_eq!(
        peer.attack_priority_info_for(fresh).unwrap().get_name(),
        SET
    );
}

#[test]
fn failed_team_queries_are_unavailable_and_the_peer_still_resolves_its_team() {
    use generals_sim::scripting::{driver::ScriptExecutionDriver, world::ScriptOwnerQuery};
    let (mut owner, [id, _], _, _) = fixture();
    let (mut peer, [peer_id, _], _, _) = fixture();
    assert_eq!(id, peer_id);
    {
        let factory = owner.team_factory.lock().unwrap();
        let team = factory.instances().find_by_id(id).unwrap();
        let mut team = team.write().unwrap();
        team.begin_creation_actions();
        team.finish_creation_actions(Err("failed test team".into()));
    }
    let driver = HostScriptExecutionDriver::new(&mut owner);
    assert!(matches!(
        driver.team_state(THIS_TEAM, Some(id), None),
        ScriptOwnerQuery::Unavailable
    ));
    assert!(matches!(
        driver.script_team_id(THIS_TEAM, Some(id), None),
        Err(generals_sim::GameLogicError::TeamCreationFailed(_))
    ));
    let peer = HostScriptExecutionDriver::new(&mut peer);
    assert!(matches!(
        peer.team_state(THIS_TEAM, Some(id), None),
        ScriptOwnerQuery::Present(_)
    ));
    assert!(matches!(
        peer.team_state(THIS_TEAM, None, None),
        ScriptOwnerQuery::Missing
    ));
}

#[test]
fn script_walk_without_an_interpreter_fails_before_the_callback() {
    let mut world = GameLogic::new();
    let mut driver = HostScriptExecutionDriver::new(&mut world);
    let result = driver.with_script_program(|_, _, _| Ok(()));
    assert!(matches!(result, Err(generals_sim::GameLogicError::Configuration(_))));
}
