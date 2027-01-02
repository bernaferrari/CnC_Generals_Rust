use crate::game_logic::TeamFactoryFixture as _;
use super::*;

fn write_factory_campaign_map(path: &std::path::Path) {
    use game_engine::common::{
        dict::Dict, name_key_generator::NameKeyGenerator, system::DataChunkOutput,
        well_known_keys::*,
    };

    let mut map = DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 3);
    for value in [51, 51, 0, 2601] {
        map.write_int(value);
    }
    for _ in 0..2601 {
        map.write_byte(0);
    }
    map.close_data_chunk();
    map.open_data_chunk("SidesList", 2);
    map.write_int(3);
    for (name, human) in [("Human", true), ("Commander", false), ("Captor", true)] {
        let mut player = Dict::new();
        player.set_ascii_string(key_player_name(), name);
        player.set_unicode_string(key_player_display_name(), name);
        player.set_ascii_string(key_player_faction(), "FactionAmerica");
        player.set_bool(key_player_is_human(), human);
        map.write_dict(&player);
        map.write_int(0); // no authored BuildList before preplaced admission
    }
    map.write_int(0); // normal map admission supplies the default Teams
    map.close_data_chunk();
    map.open_data_chunk("ObjectsList", 3);
    for x in [90.0, 210.0, 330.0] {
        map.open_data_chunk("Object", 3);
        for component in [x, 120.0, 0.0, 0.0] {
            map.write_real(component);
        }
        map.write_int(0);
        map.write_ascii_string("AmericaBarracks");
        let mut object = Dict::new();
        object.set_ascii_string(
            NameKeyGenerator::name_to_key("originalOwner"),
            "teamCommander",
        );
        map.write_dict(&object);
        map.close_data_chunk();
    }
    map.close_data_chunk();
    std::fs::write(path, map.into_ckmp_bytes()).unwrap();
}

#[test]
fn mounted_campaign_factory_lookup_uses_preplaced_rows_and_clears_only_visited_captures() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "mounted_campaign_factory_lookup_uses_preplaced_rows_and_clears_only_visited_captures",
        || {
            const RANGER: &str = "AmericaInfantryRanger";
            let startup = crate::match_host::RetailWorldDefinitions::load().unwrap();
            let directory = tempfile::tempdir().unwrap();
            let map = directory.path().join("FactoryOrderCampaign.map");
            let mut world = GameLogic::new();
            world.with_own_services_mut(|world| {
                startup.admit(world).unwrap();
                write_factory_campaign_map(&map);
            });
            world
                .start_new_game_in_campaign_session(GameMode::SinglePlayer, true, false)
                .unwrap();
            // The current Main campaign bootstrap does not install the
            // base AI controller. Supply the receiving controller here;
            // the real map loader must build its factory rows.
            world
                .behavior.ai_manager
                .add_ai_player(2, Team::USA, AIDifficulty::Medium);
            assert!(world.load_map(map.to_str().unwrap()));
            assert_eq!(
                world.get_player(2).unwrap().script_identity(),
                Some("Commander")
            );
            assert!(world.get_player(2).unwrap().map_side.build_list.is_empty());
            let mut ai = world.behavior.ai_manager.ai_players.remove(&2).unwrap();
            let factories: Vec<_> = world
                .host_objects()
                .registered_values()
                .rev()
                .filter_map(|object| {
                    (object.owner_player_id == Some(2) && object.identity.template_name == "AmericaBarracks")
                        .then_some(object.id)
                })
                .collect();
            assert_eq!(factories.len(), 3);
            assert_eq!(
                ai.building_queue
                    .iter()
                    .map(|row| row.object_id.unwrap())
                    .collect::<Vec<_>>(),
                factories,
                "ordinary newMap prepends the preplaced factories in birth order"
            );
            assert!(ai.building_queue.iter().all(|row| row.max_rebuilds == 0));
            let [first, middle, last]: [ObjectId; 3] = factories.try_into().unwrap();
            let owner = world.get_player_mut(2).unwrap();
            owner.resources.supplies = 50_000;
            owner.set_can_build_units(true);
            assert_eq!(
                ai.find_factory_for_unit_ex(&world, RANGER, false),
                Some(first)
            );

            for factory in [first, middle, last] {
                assert!(world.enqueue_production(factory, RANGER.into()));
            }
            let unlisted = world
                .create_object_for_player("AmericaBarracks", 2, Vec3::new(440.0, 0.0, 120.0))
                .unwrap();
            assert_eq!(ai.find_factory_for_unit_ex(&world, RANGER, false), None);
            assert_eq!(
                ai.find_factory_for_unit_ex(&world, RANGER, true),
                Some(last)
            );
            assert!(AIPlayer::factory_is_idle(
                world.host_object(unlisted).unwrap()
            ));

            assert!(world.transfer_object_to_player(first, 3).unwrap());
            assert!(world.transfer_object_to_player(last, 3).unwrap());
            world
                .host_object_mut(middle)
                .unwrap()
                .work.building_data
                .as_mut()
                .unwrap()
                .production_queue
                .clear();
            let order = AIWorkOrder::new(RANGER.into(), 1, 100);
            ai.team_queue.push_front(AITeamQueue::new(
                "Admitted factory".into(),
                vec![order],
                true,
                0,
            ));
            ai.process_team_queue(&mut world, 0.0);
            assert_eq!(ai.team_queue[0].work_orders[0].factory_id, Some(middle));
            assert_eq!(ai.building_queue[0].object_id, None);
            assert_eq!(ai.building_queue[0].destroyed_at_time, None);
            assert_eq!(
                ai.building_queue[2].object_id,
                Some(last),
                "first idle ends the walk"
            );
            assert!(AIPlayer::factory_is_idle(
                world.host_object(unlisted).unwrap()
            ));

            let second = AIWorkOrder::new(RANGER.into(), 1, 100);
            ai.team_queue.push_front(AITeamQueue::new(
                "Idle producer required".into(),
                vec![second],
                false,
                0,
            ));
            ai.process_team_queue(&mut world, 0.1);
            assert_eq!(ai.team_queue[0].work_orders[0].factory_id, None);
            assert_eq!(ai.building_queue[2].object_id, None);
            assert_eq!(ai.building_queue[2].destroyed_at_time, None);
        },
    );
}

use crate::game_logic::{Player, ThingTemplate};
use generals_sim::scripting::program::{
    Parameter, ParameterType, Script, ScriptAction, ScriptActionType, ScriptList,
};

fn build(name: &str) -> ScriptAction {
    let mut action = ScriptAction::new(ScriptActionType::BuildTeam);
    action
        .add_parameter(Parameter::with_string(ParameterType::Team, name.into()))
        .unwrap();
    action
}
fn prototype(world: &mut GameLogic, name: &str, player: &str, condition: &str) {
    let controller = world
        .get_players()
        .iter()
        .find_map(|(&id, owner)| (owner.name == player).then_some(id));
    let mut factory = world.team_factory.lock().unwrap();
    factory.init_team_owned(name.into(), player.into(), false, None, controller);
    let mut proto = (*factory.find_team_prototype(name).unwrap()).clone();
    // These callback fixtures author the receiving prototype directly;
    // name-key dictionary parsing is a separate ownership boundary.
    proto.set_units_info(
        0,
        generals_sim::team::CreateUnitsInfo {
            min_units: 2,
            max_units: 2,
            unit_thing_name: "AmericaInfantryRanger".into(),
        },
    );
    proto.set_production_condition(condition.into());
    proto.set_execute_actions_on_create(!condition.is_empty());
    proto.set_initial_idle_frames(30_000);
    factory.replace_team_prototype(proto);
    let admitted = factory.find_team_prototype(name).unwrap();
    let units = admitted.units_info();
    assert_eq!(units.len(), 1);
    assert_eq!(units[0].unit_thing_name, "AmericaInfantryRanger");
    assert_eq!(units[0].min_units, 2);
    assert_eq!(units[0].max_units, 2);
}

fn callback_world() -> GameLogic {
    callback_world_with(&[])
}

/// `callback_world` whose Object content is authored and admitted before
/// any Object exists (GameEngine.cpp:428-458). Once a world has admitted
/// content its ThingFactory serves only declared templates, so the
/// roster's Ranger and Barracks are declared alongside `content`.
fn callback_world_with(content: &[crate::fixture_content::FixtureObject]) -> GameLogic {
    use crate::fixture_content::{FixtureObject, admit_fixture_objects};
    let mut world = GameLogic::new();
    if !content.is_empty() {
        let mut declared = vec![
            FixtureObject::new("AmericaInfantryRanger").kind_of("INFANTRY"),
            FixtureObject::new("AmericaBarracks").kind_of("STRUCTURE"),
        ];
        declared.extend(content.iter().cloned());
        admit_fixture_objects(&mut world, &declared);
    }
    for (id, name) in [(1, "CurrentOwner"), (2, "PeerOwner")] {
        let mut player = Player::new(id, Team::USA, name, false);
        player.resources.supplies = 10_000;
        world.add_player(player);
        world.add_ai_opponent(id, Team::USA, AIDifficulty::Medium);
        world.get_player_mut(id).unwrap().set_can_build_units(true);
        let ai = world.behavior.ai_manager.ai_players.get_mut(&id).unwrap();
        ai.building_queue.clear();
        ai.next_building_time = 100_000.0;
        ai.next_team_time = 100_000.0;
        ai.next_team_queue_time = 100_000.0;
    }
    world.behavior.ai_manager.ai_players.get_mut(&2).unwrap().is_active = false;
    let mut infantry = ThingTemplate::new("AmericaInfantryRanger");
    infantry.add_kind_of(KindOf::Infantry);
    world.definitions.templates.insert(infantry.name.clone(), infantry);
    let mut factory = ThingTemplate::new("AmericaBarracks");
    factory.add_kind_of(KindOf::Structure);
    world.definitions.templates.insert(factory.name.clone(), factory);
    for id in [1, 2] {
        world
            .create_object_for_player("AmericaBarracks", id, Vec3::ZERO)
            .unwrap();
    }
    let unit = world
        .create_object_for_player("AmericaInfantryRanger", 1, Vec3::ZERO)
        .unwrap();
    world.host_object_mut(unit).unwrap().orders.is_recruitable = false;
    prototype(&mut world, "Parent", "CurrentOwner", "BuildChild");
    prototype(&mut world, "Child", "CurrentOwner", "BuildPeer");
    prototype(&mut world, "PeerChild", "PeerOwner", "NestedReceipt");
    let parent_id = world
        .team_factory
        .lock()
        .unwrap()
        .create_inactive_team_with_owned_effects("Parent")
        .unwrap()
        .0
        .read()
        .unwrap()
        .get_id();
    world
        .team_factory
        .lock()
        .unwrap()
        .instances()
        .find_by_id(parent_id)
        .unwrap()
        .write()
        .unwrap()
        .add_member(unit.0);
    world.host_object_mut(unit).unwrap().identity.team_instance_name = "Parent".into();
    let mut order = AIWorkOrder::new("AmericaInfantryRanger".into(), 2, 100);
    order.num_completed = 1;
    order.observed_unit_ids.push(unit);
    let mut parent = AITeamQueue::new("Parent".into(), vec![order], false, 0);
    parent.team_id = Some(parent_id);
    parent.execute_actions = true;
    world
        .behavior.ai_manager
        .ai_players
        .get_mut(&1)
        .unwrap()
        .team_queue
        .push_back(parent);
    let mut list = ScriptList::new();
    for (name, action) in [
        ("BuildChild", build("Child")),
        ("BuildPeer", build("PeerChild")),
    ] {
        let mut script = Script::new();
        script.script_name = name.into();
        script.is_subroutine = true;
        let mut condition = generals_sim::scripting::program::OrCondition::new();
        condition.set_first_and_condition(Some(Box::new(
            generals_sim::scripting::program::Condition::new(
                generals_sim::scripting::program::ConditionType::ConditionTrue,
            ),
        )));
        script.condition = Some(Box::new(condition));
        script.action = Some(Box::new(action));
        list.append_script(Box::new(script));
    }
    let mut receipt = Script::new();
    receipt.script_name = "NestedReceipt".into();
    receipt.is_subroutine = true;
    let mut display = ScriptAction::new(ScriptActionType::DisplayText);
    display
        .add_parameter(Parameter::with_string(
            ParameterType::TextString,
            "nested:current-and-peer".into(),
        ))
        .unwrap();
    receipt.action = Some(Box::new(display));
    list.append_script(Box::new(receipt));
    let mut engine = crate::game_logic::detached_script_interpreter();
    engine
        .install_script_list(0, Some(Box::new(list)), |lo, _| lo, |_| None)
        .unwrap();
    world.install_script_interpreter(engine);
    world
}

#[test]
fn actual_ai_pass_accepts_nested_current_and_peer_team_builds_immediately() {
    let mut world = callback_world();
    AIManager::update_owned(&mut world, 0.0);
    assert!(
        world.behavior.ai_manager.ai_players[&1]
            .team_queue
            .iter()
            .any(|n| n.name == "Child")
    );
    assert!(
        world.behavior.ai_manager.ai_players[&2]
            .team_queue
            .iter()
            .any(|n| n.name == "PeerChild")
    );
    assert_eq!(world.behavior.ai_manager.ai_players[&2].next_team_queue_time, 0.0);
    assert_eq!(
        world.peek_new_script_messages(),
        vec!["nested:current-and-peer"; 4]
    );
    assert!(world.script_interpreter().is_some());
    assert_eq!(world.behavior.ai_manager.ai_players.len(), 2);
}

#[test]
fn failed_reentrant_create_callback_keeps_receipt_and_queue_retry_does_not_recreate() {
    let mut world = callback_world();
    world.admit_challenge_session(true);

    // Child's null-Team callback reenters AI team creation, then fails on
    // the challenge-only ThePlayer alias because this fixture has no local
    // player. The first action's nested queue admission must remain visible.
    let mut nested = build("PeerChild");
    let mut failing = ScriptAction::new(ScriptActionType::MoveTeamTo);
    failing
        .add_parameter(Parameter::with_string(
            ParameterType::Team,
            generals_sim::scripting::program::TEAM_THE_PLAYER.into(),
        ))
        .unwrap();
    failing
        .add_parameter(Parameter::with_string(
            ParameterType::Waypoint,
            "UnusedWaypoint".into(),
        ))
        .unwrap();
    nested.set_next_action(Some(Box::new(failing)));

    let mut create = Script::new();
    // Child's creation hook is named BuildPeer in callback_world().
    create.script_name = "BuildPeer".into();
    create.is_subroutine = true;
    create.action = Some(Box::new(nested));
    let mut count = ScriptAction::new(ScriptActionType::IncrementCounter);
    count
        .add_parameter(Parameter::with_int(ParameterType::Int, 1))
        .unwrap();
    count
        .add_parameter(Parameter::with_string(
            ParameterType::Counter,
            "PeerCreateVisits".into(),
        ))
        .unwrap();
    let mut peer_create = Script::new();
    peer_create.script_name = "NestedReceipt".into();
    peer_create.is_subroutine = true;
    peer_create.action = Some(Box::new(count));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(create));
    scripts.append_script(Box::new(peer_create));
    let mut engine = crate::game_logic::detached_script_interpreter();
    engine.frame_mut().variables.set_counter("PeerCreateVisits", 0).unwrap();
    engine
        .install_script_list(0, Some(Box::new(scripts)), |lo, _| lo, |_| None)
        .unwrap();
    world.install_script_interpreter(engine);

    assert!(!world.build_owned_specific_ai_team_with_effects(
        1,
        "Child",
        false,
        None,
        &mut Default::default(),
    ));

    let (child_id, child_identity) = {
        let factory = world.team_factory.lock().unwrap();
        let child = factory
            .instances()
            .snapshot_for_prototype("Child")
            .pop()
            .unwrap();
        let child_id = child.read().unwrap().get_id();
        (child_id, child)
    };
    let ai = &world.behavior.ai_manager.ai_players[&1];
    assert_eq!(
        ai.team_queue
            .iter()
            .find(|node| node.name == "Child")
            .unwrap()
            .team_id,
        Some(child_id)
    );
    assert_eq!(
        world
            .script_interpreter()
            .unwrap()
            .frame()
            .variables
            .counter("PeerCreateVisits")
            .unwrap()
            .value,
        2
    );
    assert!(world.team_creation_error().is_some());

    // The production queue processor is the retry boundary. It must keep
    // the completed callback receipt and must not enter the legacy binder.
    world
        .behavior.ai_manager
        .ai_players
        .get_mut(&1)
        .unwrap()
        .next_team_queue_time = 0.0;
    let data = AiDataView::from_world(&world);
    world
        .update_owned_ai_military_with_effects(1, 0.0, &data, &mut Default::default())
        .unwrap();
    assert_eq!(
        world
            .script_interpreter()
            .unwrap()
            .frame()
            .variables
            .counter("PeerCreateVisits")
            .unwrap()
            .value,
        2
    );
    let factory = world.team_factory.lock().unwrap();
    let child_now = factory.instances().find_by_id(child_id).unwrap();
    assert!(std::sync::Arc::ptr_eq(&child_identity, &child_now));
    assert_eq!(factory.instances().snapshot_for_prototype("Child").len(), 1);
    assert_eq!(
        factory
            .instances()
            .snapshot_for_prototype("PeerChild")
            .len(),
        1
    );
    assert_eq!(
        world.behavior.ai_manager.ai_players[&1]
            .team_queue
            .iter()
            .filter(|node| node.name == "Child")
            .count(),
        1
    );
}

#[test]
fn automatic_military_selection_runs_owned_condition_and_nested_build_immediately() {
    let mut world = callback_world();
    // Parent starts training before automatic team selection. C++
    // isPossibleToBuildTeam still needs an idle factory of this player.
    world
        .create_object_for_player("AmericaBarracks", 1, Vec3::new(80.0, 0.0, 0.0))
        .unwrap();
    let ai = world.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
    ai.next_team_queue_time = 0.0;
    ai.next_team_time = 0.0;
    let data = AiDataView::from_world(&world);
    world.update_owned_ai_military(1, 0.0, &data);
    assert!(
        world.behavior.ai_manager.ai_players[&1]
            .team_queue
            .iter()
            .any(|q| q.name == "Child")
    );
    assert!(
        world.behavior.ai_manager.ai_players[&2]
            .team_queue
            .iter()
            .any(|q| q.name == "PeerChild")
    );
    assert_eq!(
        world.peek_new_script_messages(),
        vec!["nested:current-and-peer"; 4]
    );
    assert!(world.behavior.ai_manager.ai_players[&1].next_team_time > 0.0);
    assert!(
        world.behavior.ai_manager.ai_players[&1].production_condition_states["Child"]
            .script
            .is_some()
    );
    assert!(world.script_interpreter().is_some());
}

#[test]
fn ordinary_team_cadence_pauses_and_selects_with_the_signed_clock() {
    let mut world = callback_world();
    world
        .create_object_for_player("AmericaBarracks", 1, Vec3::new(80.0, 0.0, 0.0))
        .unwrap();
    // Parent holds an existing work order. These two pending receipts put
    // the ordinary controller at the same count as the Skirmish guard.
    let initial = OrdinaryAiTiming {
        ready_to_build_team: false,
        ready_to_build_structure: false,
        team_timer: 2,
        structure_timer: 2,
        build_delay: 31,
        team_delay: 0,
        team_seconds: 17,
        frame_last_building_built: 0,
        bridge_timer: 0,
    };
    let ai = world.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
    ai.ordinary_timing = Some(initial);
    ai.set_team_delay_seconds(-3);
    let initial = ai.ordinary_timing.unwrap();
    for name in ["PendingOne", "PendingTwo"] {
        ai.team_queue.push_back(AITeamQueue::new(
            name.into(),
            vec![AIWorkOrder::new("MissingCampaignUnit".into(), 1, 100)],
            false,
            0,
        ));
    }
    world
        .behavior.ai_manager
        .ai_players
        .get_mut(&2)
        .unwrap()
        .ordinary_timing = Some(OrdinaryAiTiming {
        team_delay: 77,
        ..initial
    });
    let mut definitions = world.definitions.map_definitions.ai_definitions.data().clone();
    definitions.resources_poor = 0;
    definitions.resources_wealthy = 7_000;
    definitions.team_wealthy_mod = 2.0;
    world.set_ai_definition_base(definitions);
    world.timing.frame = (1 << 24) + 1;
    let data = AiDataView::from_world(&world);

    world.get_player_mut(1).unwrap().set_can_build_units(false);
    tick_ordinary_team(&mut world, &data);
    let ai = &world.behavior.ai_manager.ai_players[&1];
    assert_eq!(ai.ordinary_timing, Some(initial));
    assert_eq!(ai.team_queue.len(), 3);
    assert_eq!(ai.team_queue[0].work_orders[0].factory_id, None);

    world.get_player_mut(1).unwrap().set_can_build_units(true);
    tick_ordinary_team(&mut world, &data);
    let ai = &world.behavior.ai_manager.ai_players[&1];
    assert_eq!(
        ai.ordinary_timing,
        Some(OrdinaryAiTiming {
            team_timer: 1,
            team_delay: 150,
            ..initial
        })
    );
    assert_eq!(ai.team_queue.len(), 3);
    assert!(ai.team_queue[0].work_orders[0].factory_id.is_some());

    tick_ordinary_team(&mut world, &data);
    let ai = &world.behavior.ai_manager.ai_players[&1];
    assert_eq!(
        ai.ordinary_timing,
        Some(OrdinaryAiTiming {
            team_timer: -45,
            team_delay: 150,
            ..initial
        })
    );
    let child = ai
        .team_queue
        .iter()
        .find(|node| node.name == "Child")
        .unwrap();
    assert_eq!(child.frame_started, world.timing.frame);
    assert!(child.work_orders[0].factory_id.is_some());
    assert_eq!(ai.next_team_time, 100_000.0);
    assert_eq!(ai.next_team_queue_time, 100_000.0);
    let peer = &world.behavior.ai_manager.ai_players[&2];
    assert!(peer.team_queue.iter().any(|node| node.name == "PeerChild"));
    assert_eq!(peer.ordinary_timing.unwrap().team_delay, 0);
    assert_eq!(peer.ordinary_timing.unwrap().team_timer, 2);
    assert_eq!(peer.next_team_queue_time, 100_000.0);
}

fn tick_ordinary_team(world: &mut GameLogic, data: &AiDataView) {
    world.timing.frame += 1;
    world
        .update_owned_ordinary_ai_team_building_with_effects(
            1,
            world.timing.frame as f32 / LOGIC_FRAMES_PER_SECOND,
            data,
            &mut Default::default(),
        )
        .unwrap();
}

#[test]
fn ordinary_work_orders_recruit_again_after_an_active_singleton_trains() {
    const RANGER: &str = "AmericaInfantryRanger";
    const LOW: &str = "CampaignSingleton";
    const HIGH: &str = "CampaignUrgent";
    let mut world = callback_world();
    world
        .create_object_for_player("AmericaBarracks", 1, Vec3::new(80., 0., 0.))
        .unwrap();
    let template = world.definitions.templates.get_mut(RANGER).unwrap();
    template.set_cost(225, 0);
    template.construction.buildable_status =
        crate::game_logic::host_production_buildable_command_residual::BSTATUS_ONLY_BY_AI;
    template.set_authored_ai_update_interface(Some(true));
    let recruit = world
        .create_object_for_player(RANGER, 1, Vec3::new(25., 0., 30.))
        .unwrap();
    let unit = world.host_object_mut(recruit).unwrap();
    unit.orders.is_recruitable = true;
    unit.orders.last_command_source = crate::game_logic::HUNT_CMD_FROM_SCRIPT;

    prototype(&mut world, LOW, "CurrentOwner", "");
    prototype(&mut world, HIGH, "CurrentOwner", "");
    let low_id = {
        let mut factory = world.team_factory.lock().unwrap();
        for (name, priority, count) in [(LOW, 10, 2), (HIGH, 20, 1)] {
            let mut prototype = (*factory.find_team_prototype(name).unwrap()).clone();
            assert!(!prototype.has_home_location());
            prototype.set_singleton(name == LOW);
            prototype.set_ai_recruitable(name == LOW);
            prototype.set_production_priority(priority);
            prototype.set_units_info(
                0,
                generals_sim::team::CreateUnitsInfo {
                    min_units: count,
                    max_units: count,
                    unit_thing_name: RANGER.into(),
                },
            );
            factory.replace_team_prototype(prototype);
        }
        let low = factory
            .create_inactive_team_with_owned_effects(LOW)
            .unwrap()
            .0;
        low.write().unwrap().set_active();
        let id = low.read().unwrap().get_id();
        id
    };

    let base = Vec3::new(113., 0., 62.);
    let ai = world.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
    ai.team_queue.clear();
    ai.base_center = base;
    ai.base_center_set = true;
    ai.ordinary_timing = Some(OrdinaryAiTiming {
        ready_to_build_team: false,
        ready_to_build_structure: false,
        team_timer: 500,
        structure_timer: 500,
        build_delay: 500,
        team_delay: 0,
        team_seconds: 20,
        frame_last_building_built: 0,
        bridge_timer: 0,
    });
    assert!(world.build_owned_specific_ai_team(1, HIGH, false, None));
    assert!(world.build_owned_specific_ai_team(1, LOW, true, None));
    let ai = &world.behavior.ai_manager.ai_players[&1];
    assert_eq!(ai.team_queue[0].team_id, Some(low_id));
    let high_id = ai.team_queue[1].team_id.unwrap();
    let cash = world.host_authoritative_cash(1).unwrap();

    let mut definitions = world.definitions.map_definitions.ai_definitions.data().clone();
    definitions.max_recruit_distance = 200.;
    world.set_ai_definition_base(definitions);
    let data = AiDataView::from_world(&world);
    tick_ordinary_team(&mut world, &data);

    let ai = &world.behavior.ai_manager.ai_players[&1];
    let low = &ai.team_queue[0].work_orders[0];
    let high = &ai.team_queue[1].work_orders[0];
    assert_eq!(low.num_completed, 1);
    let producing = low
        .factory_id
        .expect("the first order starts its one remaining unit");
    assert_eq!(
        world
            .host_object(producing)
            .unwrap()
            .work.building_data
            .as_ref()
            .unwrap()
            .production_queue
            .len(),
        1
    );
    assert_eq!(high.num_completed, 1);
    assert_eq!(high.factory_id, None);
    assert_eq!(world.host_authoritative_cash(1), Some(cash - 225));
    assert!(ai.instance_member_ids(Some(low_id)).is_empty());
    assert_eq!(ai.instance_member_ids(Some(high_id)), [recruit.0]);
    let unit = world.host_object(recruit).unwrap();
    assert_eq!(unit.identity.team_instance_id, Some(high_id));
    assert_eq!(
        unit.orders.last_command_source,
        crate::game_logic::HUNT_CMD_FROM_AI
    );
    assert_eq!(unit.capture_base_ai_continuation().goals.position, base);
}

#[test]
fn ordinary_work_order_validation_yields_the_idle_factory_to_waiting_orders() {
    const RANGER: &str = "AmericaInfantryRanger";
    const MISSILE_DEFENDER: &str = "AmericaInfantryMissileDefender";

    let mut world = callback_world();
    let captured = world
        .host_objects()
        .registered_values()
        .find(|object| {
            object.identity.template_name == "AmericaBarracks" && object.owner_player_id == Some(1)
        })
        .unwrap()
        .id;
    let removed = world
        .create_object_for_player("AmericaBarracks", 1, Vec3::new(80.0, 0.0, 0.0))
        .unwrap();
    let replacement = world
        .create_object_for_player("AmericaBarracks", 1, Vec3::new(160.0, 0.0, 0.0))
        .unwrap();
    world.definitions.templates.get_mut(RANGER).unwrap().set_cost(225, 0);
    let mut missile_defender = ThingTemplate::new(MISSILE_DEFENDER);
    missile_defender
        .add_kind_of(KindOf::Infantry)
        .set_cost(300, 0);
    world
        .definitions.templates
        .insert(MISSILE_DEFENDER.into(), missile_defender);

    assert!(world.enqueue_production(captured, RANGER.into()));
    assert!(world.enqueue_production(removed, RANGER.into()));
    let ai = world.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
    ai.ordinary_timing = Some(OrdinaryAiTiming {
        ready_to_build_team: false,
        ready_to_build_structure: false,
        team_timer: 500,
        structure_timer: 500,
        build_delay: 500,
        team_delay: 0,
        team_seconds: 20,
        frame_last_building_built: 0,
        bridge_timer: 0,
    });
    let [first, second] = [captured, removed].map(|factory| {
        let mut order = AIWorkOrder::new(RANGER.into(), 1, 100);
        order.factory_id = Some(factory);
        order.queued_count = 1;
        order
    });
    let waiting = AIWorkOrder::new(MISSILE_DEFENDER.into(), 1, 100);
    ai.team_queue[0].work_orders = vec![first, second, waiting];

    assert!(world.transfer_object_to_player(captured, 2).unwrap());
    world.destroy_object(removed).unwrap();
    world.process_destroy_list();
    let captured_object = world.host_object(captured).unwrap();
    assert_eq!(captured_object.owner_player_id, Some(2));
    assert_eq!(captured_object.team, Team::USA);
    assert!(world.host_object(removed).is_none());
    let cash = world.host_authoritative_cash(1).unwrap();
    let peer_cash = world.host_authoritative_cash(2).unwrap();

    let data = AiDataView::from_world(&world);
    tick_ordinary_team(&mut world, &data);

    let orders = &world.behavior.ai_manager.ai_players[&1].team_queue[0].work_orders;
    assert_eq!(
        orders
            .iter()
            .map(|o| (o.factory_id, o.queued_count))
            .collect::<Vec<_>>(),
        [(None, 0), (None, 0), (Some(replacement), 1)]
    );
    let queue = &world
        .host_object(replacement)
        .unwrap()
        .work.building_data
        .as_ref()
        .unwrap()
        .production_queue;
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].template_name, MISSILE_DEFENDER);
    assert_eq!(world.host_authoritative_cash(1), Some(cash - 300));
    assert_eq!(world.host_authoritative_cash(2), Some(peer_cash));
}

#[test]
fn owned_condition_cache_preserves_delay_missing_and_difficulty_isolation() {
    let mut world = callback_world();
    assert!(world.evaluate_owned_team_condition(1, "Child"));
    let state = world
        .behavior.ai_manager
        .ai_players
        .get_mut(&1)
        .unwrap()
        .production_condition_states
        .get_mut("Child")
        .unwrap();
    state.script.as_mut().unwrap().delay_evaluation_seconds = 2;
    world.timing.frame = 10;
    assert!(world.evaluate_owned_team_condition(1, "Child"));
    assert_eq!(
        world.behavior.ai_manager.ai_players[&1].production_condition_states["Child"]
            .script
            .as_ref()
            .unwrap()
            .frame_to_evaluate_at,
        70
    );
    let mut snapshot = crate::save_load::WorldSnapshot::default();
    snapshot.ai_player_queue =
        Some(crate::save_load::snapshot::ai_player_queue_persist::capture(&world).unwrap());
    world
        .behavior.ai_manager
        .ai_players
        .get_mut(&1)
        .unwrap()
        .production_condition_states
        .clear();
    crate::save_load::snapshot::ai_player_queue_persist::apply_from_snapshot(&snapshot, &mut world)
        .unwrap();
    world.timing.frame = 69;
    assert!(!world.evaluate_owned_team_condition(1, "Child"));
    world.timing.frame = 70;
    assert!(world.evaluate_owned_team_condition(1, "Child"));
    assert!(!world.evaluate_owned_team_condition(1, "Absent"));
    assert!(world.behavior.ai_manager.ai_players[&1].production_condition_states["Absent"].always_false);
    assert!(
        world.behavior.ai_manager.ai_players[&2]
            .production_condition_states
            .is_empty()
    );
    let mut rejected = callback_world();
    let mut script = rejected
        .script_interpreter()
        .unwrap()
        .find_script_clone_by_name("BuildPeer")
        .unwrap();
    script.normal = false;
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let mut engine = crate::game_logic::detached_script_interpreter();
    engine
        .install_script_list(0, Some(Box::new(list)), |lo, _| lo, |_| None)
        .unwrap();
    rejected.install_script_interpreter(engine);
    rejected
        .behavior.ai_manager
        .ai_players
        .get_mut(&1)
        .unwrap()
        .difficulty = AIDifficulty::Medium;
    assert!(!rejected.evaluate_owned_team_condition(1, "Child"));
    assert!(rejected.behavior.ai_manager.ai_players[&1].production_condition_states["Child"].always_false);
}

#[test]
fn skirmish_command_center_retirement_undoes_only_the_owning_players_score() {
    use crate::fixture_content::FixtureObject;
    let mut world = callback_world_with(&[FixtureObject::new("AmericaCommandCenter")
        .kind_of("STRUCTURE COMMANDCENTER SCORE")
        .build_cost(2000)]);
    world.timing.frame = 1;
    for owner in [1, 2] {
        world
            .create_object_for_player("AmericaCommandCenter", owner, Vec3::X * (owner * 60) as f32)
            .unwrap();
        assert_eq!(
            world
                .get_player(owner)
                .unwrap()
                .statistics
                .structures_built(),
            1
        );
    }

    let position = world
        .retire_skirmish_command_center(1, &mut Default::default())
        .unwrap();
    let stats = &world.get_player(1).unwrap().statistics;
    assert_eq!(stats.structures_built(), 0);
    assert_eq!(
        stats.score_keeper().get_objects_built_map()["AmericaCommandCenter"],
        0
    );
    assert_eq!(
        world.get_player(2).unwrap().statistics.structures_built(),
        1
    );

    // A new map installs its initial structures before ordinary frame scoring begins.
    world.timing.frame = 0;
    let replacement = world
        .build_initial_skirmish_structure(
            "AmericaCommandCenter",
            1,
            position,
            &mut Default::default(),
        )
        .unwrap();
    assert!(
        !world
            .host_object(replacement)
            .unwrap()
            .under_construction_status()
    );
    let stats = &world.get_player(1).unwrap().statistics;
    assert_eq!(stats.structures_built(), 1);
    assert_eq!(stats.resources_spent(), 2000);
    assert_eq!(
        stats.score_keeper().get_objects_built_map()["AmericaCommandCenter"],
        1
    );
    world.set_scoring_enabled(false);
    world
        .retire_skirmish_command_center(2, &mut Default::default())
        .unwrap();
    assert_eq!(
        world.get_player(2).unwrap().statistics.structures_built(),
        1
    );
}

#[test]
fn startup_factory_collector_callback_observes_its_canonical_ai_owner() {
    // Retail AmericaSupplyCenter authors its free Chinook through
    // SpawnBehavior plus SupplyCenterProductionExitUpdate; all of it is
    // admitted before NewGame (GameEngine.cpp:428-458).
    use crate::fixture_content::FixtureObject;
    let mut world = callback_world_with(&[
        FixtureObject::new("AmericaCommandCenter")
            .kind_of("STRUCTURE COMMANDCENTER"),
        FixtureObject::new("AmericaSupplyCenter")
            .kind_of("STRUCTURE FS_SUPPLY_CENTER")
            .module("Behavior = SpawnBehavior SpawnTag\n OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = AmericaVehicleChinook\nEnd")
            .module("Behavior = SupplyCenterProductionExitUpdate ExitTag\n UnitCreatePoint = X:0 Y:0 Z:0\n NaturalRallyPoint = X:30 Y:0 Z:0\nEnd"),
        FixtureObject::new("AmericaVehicleChinook").kind_of("HARVESTER VEHICLE"),
    ]);
    let mut definitions = game_engine::common::ini::AIData::default();
    definitions.side_build_lists.clear();
    let mut list = game_engine::common::ini::AiSideBuildList::new("America".into());
    for (name, template, built, position) in [
        ("CC", "AmericaCommandCenter", true, (0.0, 0.0)),
        ("Supply", "AmericaSupplyCenter", true, (50.0, 0.0)),
    ] {
        list.entries.push(game_engine::common::ini::BuildListEntry {
            building_name: name.into(),
            template_name: template.into(),
            location: position,
            rebuilds: 0,
            angle_radians: 0.0,
            initially_built: built,
            rally_point_offset: (0.0, 0.0),
            automatically_build: true,
        });
    }
    definitions.side_build_lists.push(list);
    world.set_ai_definition_base(definitions);
    let original_cc = world
        .create_object_for_player("AmericaCommandCenter", 1, Vec3::new(10., 0., 20.))
        .unwrap();
    let unrelated = world
        .create_object_for_player("AmericaInfantryRanger", 1, Vec3::new(90., 0., 0.))
        .unwrap();
    let mut peer = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(
        &mut peer,
        &[FixtureObject::new("AmericaCommandCenter").kind_of("STRUCTURE COMMANDCENTER")],
    );
    peer.add_player(Player::new(1, Team::USA, "SameIdPeer", false));
    peer.set_next_object_id_for_restore(original_cc);
    let peer_cc = peer
        .create_object_for_player("AmericaCommandCenter", 1, Vec3::new(110., 0., 120.))
        .unwrap();
    assert_eq!(original_cc, peer_cc);
    let original_health = world.objects[&original_cc].active_body_ledger.health.current;
    let _ = world.destroy_object(unrelated);
    let ai = world.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
    ai.skirmish_new_map_applied = false;
    ai.next_team_queue_time = 999.0;
    let peer_timer = world.behavior.ai_manager.ai_players[&2].next_team_queue_time;
    let data = AiDataView::from_world(&world);
    world.initialize_owned_skirmish_ai(1, &data);
    // SpawnBehavior creates the free collector on its first update
    // (SpawnBehavior.cpp:186-247), not inside newMap.
    world.timing.frame += 1;
    world
        .update_spawn_behavior_with_effects(&mut Default::default())
        .unwrap();
    assert_eq!(world.behavior.ai_manager.ai_players[&1].next_team_queue_time, 0.0);
    assert_eq!(
        world.behavior.ai_manager.ai_players[&2].next_team_queue_time,
        peer_timer
    );
    let pad = world.behavior.ai_manager.ai_players[&1]
        .building_queue
        .iter()
        .find(|p| p.template_name == "AmericaSupplyCenter")
        .unwrap();
    assert!(world.host_objects().registered_values().any(|o| {
        o.identity.template_name == "AmericaVehicleChinook"
            && o.work.producer_id == pad.object_id
            && o.owner_player_id == Some(1)
    }));
    assert_eq!(world.behavior.ai_manager.ai_players.len(), 2);
    for id in [original_cc, unrelated] {
        assert!(
            world.objects.contains_key(&id),
            "startup callbacks cannot flush queued physical deletion"
        );
        assert!(world.objects.ordered_ids().contains(&id));
        assert!(world.objects[&id].status.destroyed);
    }
    assert_eq!(world.objects[&original_cc].active_body_ledger.health.current, original_health);
    assert!(world.has_pending_object_removals());
    assert!(!peer.objects[&peer_cc].status.destroyed);
    world
        .process_destroy_list_with_effects_checked(&mut Default::default())
        .unwrap();
    assert!(!world.objects.contains_key(&original_cc));
    assert!(!world.objects.contains_key(&unrelated));
    assert!(peer.objects.contains_key(&peer_cc));
    assert!(!peer.objects[&peer_cc].status.destroyed);
}

#[test]
fn factory_null_team_then_admitted_team_callbacks_do_not_inherit_caller_team() {
    let mut world = callback_world();
    let parent = world.behavior.ai_manager.ai_players[&1].team_queue.front().unwrap();
    let parent_id = parent.team_id.unwrap();
    let unit = parent.work_orders[0].observed_unit_ids[0];
    let frame = world.timing.frame;
    world.host_object_mut(unit).unwrap().set_ai_state(
        AIState::Moving,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    prototype(&mut world, "Leaf", "CurrentOwner", "LeafReceipt");
    let mut display = ScriptAction::new(ScriptActionType::DisplayText);
    display
        .add_parameter(Parameter::with_string(
            ParameterType::TextString,
            "leaf:phase".into(),
        ))
        .unwrap();
    let mut stop = ScriptAction::new(ScriptActionType::TeamStop);
    stop.add_parameter(Parameter::with_string(
        ParameterType::Team,
        generals_sim::scripting::program::THIS_TEAM.into(),
    ))
    .unwrap();
    display.next_action = Some(Box::new(stop));
    let mut script = Script::new();
    script.script_name = "LeafReceipt".into();
    script.action = Some(Box::new(display));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let mut engine = crate::game_logic::detached_script_interpreter();
    engine
        .install_script_list(0, Some(Box::new(list)), |lo, _| lo, |_| None)
        .unwrap();
    world.install_script_interpreter(engine);
    world.with_script_execution(|engine, world| {
        world.execute_script_team_actions(
            engine,
            &build("Leaf"),
            Some(parent_id),
        );
    });
    // CPP createInactiveTeam first passes null, then buildSpecificAITeam
    // passes the admitted Leaf. Neither callback can stop the caller Parent.
    assert_eq!(world.peek_new_script_messages(), vec!["leaf:phase"; 2]);
    assert_eq!(world.host_object(unit).unwrap().ai_state(), AIState::Moving);
    let leaf = world.behavior.ai_manager.ai_players[&1]
        .team_queue
        .iter()
        .find(|q| q.name == "Leaf")
        .unwrap();
    assert!(leaf.team_id.is_some());
    assert!(world.script_interpreter().is_some());
}

#[test]
fn promotion_restarts_queue_walk_after_synchronous_prepend() {
    let mut world = callback_world();
    let complete = AITeamQueue::new("Completed".into(), Vec::new(), false, 0);
    world
        .behavior.ai_manager
        .ai_players
        .get_mut(&1)
        .unwrap()
        .team_queue
        .push_back(complete);
    world.check_owned_ai_queued_teams(1, 0.0);
    assert_eq!(
        world.peek_new_script_messages(),
        vec!["nested:current-and-peer"; 8]
    );
    assert_eq!(world.behavior.ai_manager.ai_players[&2].team_queue.len(), 4);
    assert!(
        world.behavior.ai_manager.ai_players[&1]
            .team_ready_queue
            .iter()
            .any(|node| node.name == "Completed")
    );
}

#[test]
fn queued_condition_reads_actual_team_members_and_ai_idle_without_name_heuristics() {
    use generals_sim::object::ai::GuardPhase;
    let mut world = callback_world();
    let unit = world.behavior.ai_manager.ai_players[&1].team_queue[0].work_orders[0].observed_unit_ids[0];
    world.behavior.ai_manager.ai_players.get_mut(&1).unwrap().team_queue[0].work_orders[0]
        .observed_unit_ids
        .clear();
    let mut factory = world.team_factory.lock().unwrap();
    let mut parent = (*factory.find_team_prototype("Parent").unwrap()).clone();
    parent.set_production_condition("HuntNameOnly".into());
    factory.replace_team_prototype(parent);
    drop(factory);
    let mut script = Script::new();
    script.script_name = "HuntNameOnly".into();
    script.is_subroutine = true;
    let mut action = ScriptAction::new(ScriptActionType::DisplayText);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::TextString,
            "roster:idle".into(),
        ))
        .unwrap();
    script.action = Some(Box::new(action));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));
    let mut engine = crate::game_logic::detached_script_interpreter();
    engine
        .install_script_list(0, Some(Box::new(scripts)), |lo, _| lo, |_| None)
        .unwrap();
    world.install_script_interpreter(engine);
    let mut absent = ThingTemplate::new("NoAiMember");
    absent.add_kind_of(KindOf::Infantry);
    absent.set_authored_ai_update_interface(Some(false));
    world.definitions.templates.insert(absent.name.clone(), absent);
    let no_ai = world
        .create_object_for_player("NoAiMember", 1, Vec3::ZERO)
        .unwrap();
    let team_id = world.behavior.ai_manager.ai_players[&1].team_queue[0]
        .team_id
        .unwrap();
    let team = world
        .team_factory
        .lock()
        .unwrap()
        .instances()
        .find_by_id(team_id)
        .unwrap();
    team.write().unwrap().remove_member(unit.0);
    team.write().unwrap().add_member(no_ai.0);
    world.check_owned_ai_queued_teams(1, 0.0);
    assert!(world.peek_new_script_messages().is_empty());
    team.write().unwrap().remove_member(no_ai.0);
    team.write().unwrap().add_member(unit.0);
    let object = world.host_object_mut(unit).unwrap();
    object.restore_ai_state(AIState::GuardingArea);
    object
        .unit_ai_runtime
        .set_guard_phase(Some(GuardPhase::Return { goal: Vec3::ZERO }));
    world.check_owned_ai_queued_teams(1, 0.0);
    assert!(world.peek_new_script_messages().is_empty());
    world
        .host_object_mut(unit)
        .unwrap()
        .unit_ai_runtime
        .enter_guard_idle(30, Some(Vec3::ZERO));
    world.check_owned_ai_queued_teams(1, 0.0);
    assert_eq!(world.peek_new_script_messages(), ["roster:idle"]);
    assert_eq!(
        world.host_object(unit).unwrap().ai_state(),
        AIState::GuardingArea,
        "script name must not invent Hunt orders"
    );
}
include!("../native_ai_ui_tests.rs");
