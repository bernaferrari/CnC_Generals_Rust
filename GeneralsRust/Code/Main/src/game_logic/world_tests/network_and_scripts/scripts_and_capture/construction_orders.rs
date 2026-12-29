use super::*;

#[test]
fn special_ability_state_without_pending_order_resets_to_idle() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let actor_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("actor should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(3.0, 0.0, 0.0))
        .expect("target should be created");

    {
        let ai_entry_frame = game_logic.timing.frame;
        let actor = game_logic
            .host_object_mut(actor_id)
            .expect("actor should exist");
        actor.targeting.target = Some(target_id);
        actor.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    game_logic
        .update_ai(&[actor_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let actor = game_logic
        .host_object(actor_id)
        .expect("actor should exist");
    assert_eq!(actor.ai_state(), AIState::Idle);
    assert!(actor.targeting.target.is_none());
}

#[test]
fn build_command_rejects_non_worker_constructor() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    let tank_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("tank should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DozerConstruct {
            template_name: "TestBuilding".to_string(),
            location: Vec3::new(20.0, 0.0, 20.0),
            orientation: 0.0,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tank_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let created_structures = game_logic
        .host_objects()
        .registered_values()
        .filter(|o| o.identity.template_name == "TestBuilding")
        .count();
    assert_eq!(created_structures, 0);

    let tank = game_logic.host_object(tank_id).expect("tank should exist");
    assert_ne!(tank.ai_state(), AIState::Constructing);
}

#[test]
fn dozer_line_ordinary_scaffolds_use_one_constructor_in_selection_order() {
    let mut game_logic = GameLogic::new();
    super::super::line_build_tests::admit_retail_line_build_rules(&mut game_logic);
    // C++ BuildAssistant::buildObjectLineNow tiles the line at
    // majorRadius*2 (BuildAssistant.cpp:441) and pre-checks each tile with
    // isLocationLegalToBuild during tiling (BuildAssistant.cpp:1173-1181);
    // buildObjectNow then places each tile with NO legality re-check. The
    // spacing/overlap contract under test is therefore geometry-driven, and
    // every retail structure template authors Geometry rows — author the
    // 10wu footprint so tiles sit at majorRadius*2 = 20wu, exactly touching
    // (dist 20 is NOT < place_r 10 + neighbour r 10), C++ isLocationClearOfObjects.
    // The constructor is an authored Dozer (DozerAIUpdate + Locomotor).
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    game_logic.admit_default_locomotors_if_unadmitted();
    crate::fixture_content::admit_fixture_objects(
        &mut game_logic,
        &[
            crate::fixture_content::FixtureObject::new("TestDozer")
                .kind_of("VEHICLE SELECTABLE DOZER SCORE")
                .health(300.0)
                .build_cost(1000)
                .field("Locomotor = SET_NORMAL AmericaVehicleDozerLocomotor")
                .dozer(),
            crate::fixture_content::FixtureObject::new("TestBuilding")
                .kind_of("STRUCTURE SELECTABLE")
                .health(1200.0)
                .build_cost(500)
                .field("Geometry = CYLINDER\n GeometryIsSmall = No\n GeometryHeight = 20\n GeometryMajorRadius = 10\n GeometryMinorRadius = 10\nEnd"),
        ],
    );

    // place_line_build_segment enforces the C++ exact-controller ownership
    // (builder.owner == issuing player), so the fixtures must spawn with the
    // player binding instead of faction-only ownerless spawns.
    let dozer_a = game_logic
        .create_object_for_player("TestDozer", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("dozer A should be created");
    let dozer_b = game_logic
        .create_object_for_player("TestDozer", 0, Vec3::new(-100.0, 0.0, 100.0))
        .expect("dozer B should be created");

    super::super::line_build_tests::admit_constructor_commands(
        &mut game_logic,
        dozer_a,
        "OrdinaryLineScaffoldOwner61",
        "TestBuilding",
    );
    let funds_before = game_logic.get_player(0).unwrap().resources.supplies;
    let start = Vec3::new(10.0, 0.0, 10.0);
    let end = Vec3::new(30.0, 0.0, 10.0);
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DozerConstructLine {
            template_name: "TestBuilding".to_string(),
            start,
            end,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![dozer_a, dozer_b],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let dozer_a_state = game_logic
        .host_object(dozer_a)
        .expect("dozer A should exist");
    let dozer_b_state = game_logic
        .host_object(dozer_b)
        .expect("dozer B should exist");
    // C++ reuses the first selected constructor for every ordinary tile.
    // Each construct retargets it; no task is assigned to the second worker.
    assert_eq!(dozer_b_state.ai_state(), AIState::Idle);

    assert!(dozer_b_state.movement.target_position.is_none());
    assert!(dozer_b_state.dozer_task_build_target().is_none());
    let mut tiles = game_logic
        .host_objects()
        .registered_values()
        .filter(|object| object.identity.template_name == "TestBuilding")
        .collect::<Vec<_>>();
    tiles.sort_by(|a, b| a.get_position().x.total_cmp(&b.get_position().x));
    assert_eq!(tiles.len(), 2);
    assert_eq!(tiles[0].get_position(), start);
    assert_eq!(tiles[1].get_position(), end);
    assert_eq!(dozer_a_state.dozer_task_build_target(), Some(tiles[1].id));
    for tile in tiles {
        assert!(tile.status.under_construction);
        assert_eq!(tile.active_body_ledger.health.current, 1.0);
        assert_eq!(tile.work.construction.percent, 0.0);
        assert_eq!(tile.work.construction.builder_id, Some(dozer_a));
        assert_eq!(tile.work.producer_id, Some(dozer_a));
    }
    assert_eq!(
        game_logic.get_player(0).unwrap().resources.supplies,
        funds_before - 2 * 500
    );

    let created_structures = game_logic
        .host_objects()
        .registered_values()
        .filter(|o| o.identity.template_name == "TestBuilding")
        .count();
    assert_eq!(created_structures, 2);
}
