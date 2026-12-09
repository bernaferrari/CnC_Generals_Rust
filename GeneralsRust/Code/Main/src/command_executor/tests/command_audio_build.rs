use super::dispatch_test_command;

/// Authored build fixture: the structure and a DozerAIUpdate dozer whose
/// CommandSet offers DOZER_CONSTRUCT for it. C++ BuildAssistant::buildObjectNow
/// checks the constructor's live CommandSet and DozerAIUpdate owns the
/// construction order; both come from INI admitted before NewGame.
fn admit_build_fixture(
    logic: &mut crate::game_logic::GameLogic,
    structure: crate::fixture_content::FixtureObject,
    structure_name: &str,
    suffix: &str,
    dozer_at: glam::Vec3,
) -> crate::game_logic::ObjectId {
    use crate::fixture_content::{FixtureObject, admit_fixture_content_with_actions};
    let set = format!("FixtureDozerBuildSet{suffix}");
    let button = format!("FixtureDozerBuildButton{suffix}");
    admit_fixture_content_with_actions(
        logic,
        &[
            structure,
            FixtureObject::new("AmericaVehicleDozer")
                .kind_of("VEHICLE DOZER SELECTABLE")
                .health(200.0)
                .field(format!("CommandSet = {set}"))
                .walker()
                .dozer(),
        ],
        &[],
        &format!(
            "CommandButton {button}\n Command = DOZER_CONSTRUCT\n Object = {structure_name}\nEnd\nCommandSet {set}\n 1 = {button}\nEnd\n"
        ),
    );
    logic
        .create_object_for_player("AmericaVehicleDozer", 0, dozer_at)
        .expect("authored dozer")
}

#[test]
fn switch_weapons_locks_button_slot_not_cycle() {
    // C++ GameLogicDispatch.cpp:583-590 MSG_SWITCH_WEAPONS locks the
    // ControlBar button slot permanently instead of cycling 0→1→2.
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType};
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    logic
        .templates
        .insert("HumveeSlot".to_string(), ThingTemplate::new("HumveeSlot"));
    let id = logic
        .create_object("HumveeSlot", Team::USA, Vec3::ZERO)
        .expect("humvee");
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.owner_player_id = Some(0);
        crate::fixture_content::arm_slot_with_stats(
            obj,
            0,
            Weapon {
                damage: 1.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
        crate::fixture_content::arm_slot_with_stats(
            obj,
            1,
            Weapon {
                damage: 2.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
        crate::fixture_content::arm_slot_with_stats(
            obj,
            2,
            Weapon {
                damage: 3.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
        obj.active_weapon_slot = 0;
    }

    let result = {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        exec.execute_command(dispatch_test_command(
            CommandType::SwitchWeapons { slot: 1 },
            0,
            vec![id],
        ))
        .expect("execute")
    };
    assert!(result == CommandResult::Success);
    let obj = logic.host_object(id).expect("obj");
    assert_eq!(obj.weapon_lock_slot, 1, "must lock the button slot");
    assert_eq!(obj.active_weapon_slot, 1);
    assert_ne!(obj.weapon_lock_slot, 2, "must not cycle to the next slot");
}

#[test]
fn enable_retaliation_mode_sets_logical_flag() {
    // C++ GameLogicDispatch.cpp:603-614 MSG_ENABLE_RETALIATION_MODE.
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType};
    use crate::game_logic::{GameLogic, Player, Team};

    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    assert!(
        !logic
            .get_player(0)
            .unwrap()
            .logical_retaliation_mode_enabled
    );

    let result = {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        exec.execute_command(dispatch_test_command(
            CommandType::EnableRetaliationMode {
                player_index: 0,
                enabled: true,
            },
            0,
            vec![],
        ))
        .expect("execute")
    };
    assert!(result == CommandResult::Success);
    assert!(
        logic
            .get_player(0)
            .unwrap()
            .logical_retaliation_mode_enabled
    );
}

#[test]
fn self_destruct_transfers_to_living_ally_then_kills() {
    // C++ GameLogicDispatch.cpp:1762-1797 MSG_SELF_DESTRUCT arg0=true.
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType};
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut p0 = Player::new(0, Team::USA, "P0", true);
    p0.alliance_team = 1;
    logic.add_player(p0);
    let mut p1 = Player::new(1, Team::USA, "P1", false);
    p1.alliance_team = 1;
    logic.add_player(p1);

    let mut unit_tpl = ThingTemplate::new("Ranger");
    unit_tpl.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.templates.insert("Ranger".to_string(), unit_tpl);
    let unit = logic
        .create_object_for_player("Ranger", 0, Vec3::ZERO)
        .expect("unit");
    if let Some(obj) = logic.host_object_mut(unit) {
        obj.owner_player_id = Some(0);
    }

    // C++ GameLogicDispatch.cpp:1773-1777: an ally for whom
    // hasSinglePlayerBeenDefeated() is true is skipped, so the receiving
    // ally must own at least one object to be a living transfer target.
    let ally_unit = logic
        .create_object_for_player("Ranger", 1, Vec3::ZERO)
        .expect("ally unit");
    if let Some(obj) = logic.host_object_mut(ally_unit) {
        obj.owner_player_id = Some(1);
    }

    let result = {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        exec.execute_command(dispatch_test_command(
            CommandType::SelfDestruct {
                transfer_to_ally: true,
            },
            0,
            vec![],
        ))
        .expect("execute")
    };
    assert!(result == CommandResult::Success);
    assert!(!logic.get_player(0).unwrap().is_alive);
    assert_eq!(logic.host_object(unit).map(|o| o.owner_player_id),
        Some(Some(1)),
        "unit must transfer to the living mutual ally"
    );
}

#[test]
fn place_beacon_spawns_world_object_and_honors_cap() {
    // C++ GameLogicDispatch.cpp:1582-1671 MSG_PLACE_BEACON.
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType};
    use crate::game_logic::{GameLogic, Player, Team};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));

    let place = |logic: &mut GameLogic| {
        let mut exec = CommandExecutor::new(logic, 0);
        exec.execute_command(dispatch_test_command(
            CommandType::PlaceBeacon {
                location: Vec3::new(10.0, 0.0, 12.0),
                text: "here".into(),
            },
            0,
            vec![],
        ))
        .expect("execute")
    };

    assert!(place(&mut logic) == CommandResult::Success);
    let beacons: Vec<_> = logic
        .host_objects()
        .registered()
        .filter(|(_, o)| o.template_name.to_ascii_lowercase().contains("beacon"))
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(beacons.len(), 1);
    let id = beacons[0];
    assert_eq!(
        crate::command_executor::host_beacon_caption(&logic, id).as_deref(),
        Some("here")
    );

    let max = game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(|s| {
        s.max_beacons_per_player
    })
    .max(1);
    for _ in 1..max {
        assert!(place(&mut logic) == CommandResult::Success);
    }
    assert_eq!(place(&mut logic), CommandResult::InvalidCommand, "cap must refuse extra beacons");
}

/// C++ BuildAssistant.cpp:333-334 / :1365-1383 — placement clears trees/props.
#[test]
fn execute_build_clears_removable_and_map_trees() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut visual = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
    let peer = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
    {
        visual.tree_buffer_mut().clear_all_trees();
        visual
            .tree_buffer_mut()
            .set_bounds(game_client::terrain::TreeRegion2D::new(
                glam::Vec2::new(-200.0, -200.0),
                glam::Vec2::new(200.0, 200.0),
            ));
        let mut data = game_client::terrain::TreeModuleData::default();
        data.model_name = "Oak".into();
        visual
            .tree_buffer_mut()
            .add_tree(
                88,
                glam::Vec3::new(80.0, 80.0, 0.0),
                1.0,
                0.0,
                1.0,
                data,
                game_client::terrain::TreeSphere {
                    center: glam::Vec3::ZERO,
                    radius: 4.0,
                },
            )
            .expect("add tree");
        assert!(visual.add_prop(1, [80.0, 80.0, 0.0], 0.0, 1.0, "TreeProp"));
    }

    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 100_000;
    logic.add_player(player);


    let dozer = admit_build_fixture(
        &mut logic,
        crate::fixture_content::FixtureObject::new("TestClearFootprintBarracks")
            .kind_of("STRUCTURE")
            .build_cost(50)
            .health(1_000.0),
        "TestClearFootprintBarracks",
        "ClearFootprint",
        Vec3::new(40.0, 0.0, 80.0),
    );

    let mut shrub_t = ThingTemplate::new("TreeOakShrub");
    shrub_t.set_health(10.0);
    let mut shrub = Object::new(shrub_t, ObjectId(9102), Team::Neutral);
    shrub.set_position(Vec3::new(80.0, 0.0, 80.0));
    shrub.status.effectively_dead = true;
    logic.objects.insert(ObjectId(9102), shrub);

    let site = Vec3::new(80.0, 0.0, 80.0);
    let result = {
        let mut exec = CommandExecutor::new_with_effects(
            &mut logic,
            0,
            crate::game_logic::ScriptPresentationEffects {
                terrain: Some(&mut visual),
                ..Default::default()
},
        );
        exec.execute_build(&[dozer], "TestClearFootprintBarracks", site, 0.0).unwrap()
    };
    assert!(matches!(result, CommandResult::Success), "placement must succeed");

    let shrub = logic
        .host_object(ObjectId(9102))
        .expect("shrub still rostered");
    assert!(
        shrub.status.destroyed || !shrub.is_alive(),
        "hq-wtzcx: removable shrub under footprint must be destroyed"
    );

    assert!(
        peer.construction_removals().is_empty(),
        "peer terrain must stay unchanged"
    );
    assert!(
        !visual.construction_removals().is_empty(),
        "hq-wtzcx: execute_build must call removeTreesAndPropsForConstruction"
    );
    assert!(
        visual.terrain_props().is_empty(),
        "map prop under footprint must be removed"
    );
    assert!(
        visual
            .tree_buffer_mut()
            .trees()
            .iter()
            .all(|tree| tree.tree_type < 0),
        "map tree under footprint must be removed"
    );
}

#[test]
fn execute_build_clears_kindof_not_name_substrings() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 100_000;
    logic.add_player(player);


    let dozer = admit_build_fixture(
        &mut logic,
        crate::fixture_content::FixtureObject::new("TestKindOfClearBarracks")
            .kind_of("STRUCTURE")
            .build_cost(50)
            .health(1_000.0),
        "TestKindOfClearBarracks",
        "KindOfClear",
        Vec3::new(40.0, 0.0, 80.0),
    );

    let mut cleared_t = ThingTemplate::new("NoTokenProp");
    cleared_t
        .add_kind_of(KindOf::ClearedByBuild)
        .set_health(10.0);
    let mut cleared = Object::new(cleared_t, ObjectId(9202), Team::Neutral);
    cleared.set_position(Vec3::new(80.0, 0.0, 80.0));
    logic.objects.insert(ObjectId(9202), cleared);

    let mut named_tree_t = ThingTemplate::new("AmericaTreeDummy");
    named_tree_t.set_health(10.0);
    let mut named_tree = Object::new(named_tree_t, ObjectId(9203), Team::Neutral);
    named_tree.set_position(Vec3::new(400.0, 0.0, 400.0));
    logic.objects.insert(ObjectId(9203), named_tree);

    let mut inert_t = ThingTemplate::new("TreeDebrisRubble");
    inert_t.add_kind_of(KindOf::Inert).set_health(10.0);
    let mut inert = Object::new(inert_t, ObjectId(9204), Team::Neutral);
    inert.set_position(Vec3::new(78.0, 0.0, 80.0));
    logic.objects.insert(ObjectId(9204), inert);

    let site = Vec3::new(80.0, 0.0, 80.0);
    let result = {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        exec.execute_build(&[dozer], "TestKindOfClearBarracks", site, 0.0).unwrap()
    };
    assert!(matches!(result, CommandResult::Success));

    let cleared = logic.host_object(ObjectId(9202)).expect("cleared");
    assert!(
        cleared.status.destroyed || !cleared.is_alive(),
        "KINDOF_CLEARED_BY_BUILD must be removed even without a name token"
    );
    let named_tree = logic.host_object(ObjectId(9203)).expect("named tree");
    assert!(
        named_tree.is_alive() && !named_tree.status.destroyed,
        "name substring tree must not be removed without KindOf"
    );
    let inert = logic.host_object(ObjectId(9204)).expect("inert");
    assert!(
        inert.is_alive() && !inert.status.destroyed,
        "KINDOF_INERT must not be removable for construction"
    );
}

#[test]
fn execute_build_refuses_human_on_unmovables() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 10_000;
    logic.add_player(player);


    let dozer = admit_build_fixture(
        &mut logic,
        crate::fixture_content::FixtureObject::new("TestUnmovableBarracks")
            .kind_of("STRUCTURE")
            .build_cost(50)
            .health(1_000.0),
        "TestUnmovableBarracks",
        "Unmovable",
        Vec3::new(40.0, 0.0, 80.0),
    );

    // Neutral, no AI / not mobile — leftover moveObjects returns FALSE.
    let mut crate_t = ThingTemplate::new("UnmovableCrate");
    crate_t.set_health(10.0);
    let mut crate_obj = Object::new(crate_t, ObjectId(9302), Team::Neutral);
    crate_obj.set_position(Vec3::new(80.0, 0.0, 80.0));
    logic.objects.insert(ObjectId(9302), crate_obj);

    let site = Vec3::new(80.0, 0.0, 80.0);
    let money_before = logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    let result = {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        exec.execute_build(&[dozer], "TestUnmovableBarracks", site, 0.0).unwrap()
    };
    assert!(matches!(result, CommandResult::InvalidLocation), "hq-ys09u: human buildObjectNow must refuse when leftover moveObjects is FALSE");
    let money_after = logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(money_before, money_after, "human must not be charged");
    assert!(
        !logic
            .objects
            .registered_values()
            .any(|o| o.template_name == "TestUnmovableBarracks"),
        "no structure on un-scootable occupants"
    );
    let crate_obj = logic.host_object(ObjectId(9302)).expect("crate");
    assert!(crate_obj.is_alive() && !crate_obj.status.destroyed);
}

#[test]
fn execute_build_no_money_queues_insufficient_funds_eva_and_refuses() {
    // C++ PlaceEventTranslator.cpp:170-178 — confirming a placement without
    // cash plays EVA_InsufficientFunds + "GUI:NotEnoughMoneyToBuild" and
    // places nothing.
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 10;
    logic.add_player(player);


    let dozer = admit_build_fixture(
        &mut logic,
        crate::fixture_content::FixtureObject::new("TestPoorBarracks")
            .kind_of("STRUCTURE")
            .build_cost(50)
            .health(1_000.0),
        "TestPoorBarracks",
        "Poor",
        Vec3::new(40.0, 0.0, 80.0),
    );

    let site = Vec3::new(80.0, 0.0, 80.0);
    let result = {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        exec.execute_build(&[dozer], "TestPoorBarracks", site, 0.0).unwrap()
    };
    assert_eq!(result, CommandResult::InvalidCommand, "insufficient funds must refuse the placement");
    assert_eq!(logic
            .get_player(0)
            .map(|p| p.resources.supplies)
            .unwrap_or(0),
        10,
        "refused placement must not charge the player"
    );
    assert!(
        !logic
            .objects
            .registered_values()
            .any(|o| o.template_name == "TestPoorBarracks"),
        "no structure may be placed without funds"
    );
    let events = logic.take_eva_requests();
    assert!(
        events.contains(&EvaEvent::InsufficientFunds),
        "C++ PlaceEventTranslator NO_MONEY must pulse EVA_InsufficientFunds, got {events:?}"
    );
}

#[test]
fn dozer_place_and_cancel_use_calc_cost_to_build_handicap() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 1_000;
    player.map_side.handicap_build_cost_buildings = 0.75;
    logic.add_player(player);


    let dozer = admit_build_fixture(
        &mut logic,
        crate::fixture_content::FixtureObject::new("TestHandicapBarracks")
            .kind_of("STRUCTURE SELECTABLE")
            .build_cost(1000)
            .health(1_000.0),
        "TestHandicapBarracks",
        "Handicap",
        Vec3::new(0.0, 0.0, 0.0),
    );

    assert_eq!(
        logic.modified_build_cost_supplies(0, "TestHandicapBarracks", 1_000),
        750
    );

    let result = {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        exec.execute_build(
            &[dozer],
            "TestHandicapBarracks",
            Vec3::new(40.0, 0.0, 0.0),
            0.0,
        ).unwrap()
    };
    assert_eq!(result, CommandResult::Success, "handicap place must succeed");
    assert_eq!(logic.get_player(0).unwrap().effective_supplies(),
        250,
        "hq-iherw: place charges calcCostToBuild (1000 * 0.75)"
    );

    let building_id = logic
        .objects
        .registered_values()
        .find(|o| o.template_name == "TestHandicapBarracks")
        .map(|o| o.id)
        .expect("placed barracks");
    let building = logic.host_object(building_id).expect("placed scaffold");
    assert_eq!(building.producer_id, Some(dozer));
    assert_eq!(building.builder_id, Some(dozer));

    // Keep this actual cancel's output separate from the paid scaffold birth.
    logic.economy_events.clear();
    let cancel = {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        exec.execute_cancel_construction(building_id, 0).unwrap()
    };
    assert!(cancel == CommandResult::Success);
    assert_eq!(logic.get_player(0).unwrap().effective_supplies(),
        1_000,
        "hq-iherw: cancel refunds calcCostToBuild, not raw INI BuildCost"
    );
    logic.economy_events.complete_boundary();
    assert_eq!(
        logic
            .economy_events
            .take_completed()
            .last()
            .unwrap()
            .supplies,
        1_000
    );
    assert_eq!(
        logic.economy_events.take_money_audio(),
        vec![crate::game_logic::host_economy_log::HostMoneyAudioEvent {
            player_id: 0,
            kind: crate::game_logic::host_economy_log::HostMoneyAudio::Deposit
        }]
    );
    assert!(
        logic
            .host_object(building_id)
            .is_some_and(|object| object.status.destroyed)
    );
}

#[test]
fn context_move_plays_voice_move_not_unit_command() {
    // The template-voice hook is process-wide test state: run alone.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), "context_move_plays_voice_move_not_unit_command", || {
        use super::CommandExecutor;
        use crate::command_system::CommandResult;
        use crate::game_logic::audio_dispatch_impl::{
            UnitVoiceSlot, clear_test_template_voices, set_test_template_voice,
        };
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
        use glam::Vec3;

        clear_test_template_voices();
        set_test_template_voice("CTX_MV", UnitVoiceSlot::Move, "TestContextVoiceMove");
        let mut logic = GameLogic::new();
        let mut tpl = ThingTemplate::new("CTX_MV");
        tpl.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        logic.templates.insert("CTX_MV".into(), tpl);
        let a = logic
            .create_object("CTX_MV", Team::USA, Vec3::ZERO)
            .unwrap();
        logic.queued_audio_events.clear();
        {
            let mut exec = CommandExecutor::new(&mut logic, 0);
            assert!(
                exec.execute_move(&[a], Vec3::new(40.0, 0.0, 0.0)).unwrap() == CommandResult::Success);
        }
        assert!(
            logic.queued_audio_events.is_empty(),
            "deferred execution must not produce input VoiceMove feedback"
        );
        logic.queue_input_move_voice(&[a], false, None, false);
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestContextVoiceMove"),
            "admitted move input must play VoiceMove: {:?}",
            logic
                .queued_audio_events
                .iter()
                .map(|e| e.event_type.clone())
                .collect::<Vec<_>>()
        );
        assert!(
            logic
                .queued_audio_events
                .iter()
                .all(|e| e.event_type != "UnitCommand" && e.event_type != "UnitVoiceMove"),
            "execute_move must not invent UnitCommand"
        );

        logic.queued_audio_events.clear();
        logic.queue_input_move_voice(&[a], false, None, false);
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestContextVoiceMove"),
            "admitted MoveTo input must play VoiceMove"
        );

        logic.queued_audio_events.clear();
        logic.queue_input_move_voice(&[a], false, None, false);
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestContextVoiceMove"),
            "admitted AttackMoveTo input must play VoiceMove"
        );
        clear_test_template_voices();
    });
}

#[test]
fn salvage_click_plays_voice_salvage_not_voice_move() {
    // The template-voice hook is process-wide test state: run alone.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), "salvage_click_plays_voice_salvage_not_voice_move", || {
        // C++ CommandXlat.cpp:423-431 — valid VoiceSalvage replaces VoiceMove.
        use super::CommandExecutor;
        use crate::command_system::{CommandResult, CommandType};
        use crate::game_logic::audio_dispatch_impl::{
            UnitVoiceSlot, clear_test_template_voices, set_test_template_voice,
        };
        use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
        use glam::Vec3;

        clear_test_template_voices();
        set_test_template_voice("CTX_SAL", UnitVoiceSlot::Move, "TestContextVoiceMove");
        set_test_template_voice("CTX_SAL", UnitVoiceSlot::Salvage, "TestContextVoiceSalvage");
        let mut logic = GameLogic::new();
        logic
            .get_players_mut()
            .insert(0, Player::new(0, Team::GLA, "P0", true));
        let mut tpl = ThingTemplate::new("CTX_SAL");
        tpl.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Salvager)
            .set_health(100.0);
        logic.templates.insert("CTX_SAL".into(), tpl);
        let a = logic
            .create_object("CTX_SAL", Team::GLA, Vec3::ZERO)
            .unwrap();
        if let Some(obj) = logic.host_object_mut(a) {
            obj.owner_player_id = Some(0);
        }
        logic.queued_audio_events.clear();
        logic.queue_input_move_voice(&[a], false, None, true);
        let names: Vec<_> = logic
            .queued_audio_events
            .iter()
            .map(|e| e.event_type.as_str())
            .collect();
        assert!(
            names.contains(&"TestContextVoiceSalvage"),
            "admitted DoSalvage input must play VoiceSalvage: {names:?}"
        );
        assert!(
            !names.contains(&"TestContextVoiceMove"),
            "admitted DoSalvage input must not play VoiceMove when VoiceSalvage is valid: {names:?}"
        );
        clear_test_template_voices();
    });
}

#[test]
fn move_voice_upgrades_follow_selection_order_not_global_priority() {
    // The template-voice hook is process-wide test state: run alone.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), "move_voice_upgrades_follow_selection_order_not_global_priority", || {
        // C++ CommandXlat.cpp:403-440 — one pass in selection order; the first
        // object with any applicable upgrade owns the voice. Worker-shoes does
        // NOT preempt an earlier object's valid VoiceSalvage.
        use crate::game_logic::audio_dispatch_impl::{
            UnitVoiceSlot, clear_test_template_voices, set_test_template_voice,
        };
        use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
        use glam::Vec3;

        clear_test_template_voices();
        set_test_template_voice("ORD_SAL", UnitVoiceSlot::Move, "TestOrderVoiceMove");
        set_test_template_voice("ORD_SAL", UnitVoiceSlot::Salvage, "TestOrderVoiceSalvage");
        set_test_template_voice("ORD_WRK", UnitVoiceSlot::Move, "TestOrderVoiceMove");

        let build = |with_shoes: bool| {
            let mut logic = GameLogic::new();
            let mut player = Player::new(0, Team::GLA, "P0", true);
            if with_shoes {
                player
                    .completed_upgrades
                    .insert("Upgrade_GLAWorkerShoes".to_string());
            }
            logic.get_players_mut().insert(0, player);
            let mut sal = ThingTemplate::new("ORD_SAL");
            sal.add_kind_of(KindOf::Vehicle)
                .add_kind_of(KindOf::Selectable)
                .add_kind_of(KindOf::Salvager)
                .set_health(100.0);
            logic.templates.insert("ORD_SAL".into(), sal);
            let mut wrk = ThingTemplate::new("ORD_WRK");
            wrk.add_kind_of(KindOf::Infantry)
                .add_kind_of(KindOf::Dozer)
                .add_kind_of(KindOf::Harvester)
                .add_kind_of(KindOf::Selectable)
                .set_health(100.0);
            logic.templates.insert("ORD_WRK".into(), wrk);
            let salvager = logic
                .create_object("ORD_SAL", Team::GLA, Vec3::ZERO)
                .unwrap();
            let worker = logic
                .create_object("ORD_WRK", Team::GLA, Vec3::ZERO)
                .unwrap();
            for id in [salvager, worker] {
                if let Some(obj) = logic.host_object_mut(id) {
                    obj.owner_player_id = Some(0);
                }
            }
            (logic, salvager, worker)
        };
        let names = |logic: &GameLogic| {
            logic
                .queued_audio_events
                .iter()
                .map(|e| e.event_type.as_str().to_string())
                .collect::<Vec<_>>()
        };

        // Salvager first in selection order: its valid VoiceSalvage wins even
        // though a later worker has the shoes upgrade complete.
        let (mut logic, salvager, worker) = build(true);
        logic.queued_audio_events.clear();
        logic.queue_input_move_voice(&[salvager, worker], false, None, true);
        let first = names(&logic);
        assert!(
            first.contains(&"TestOrderVoiceSalvage".to_string()),
            "first-in-selection salvager must own the voice over a later shoes worker: {first:?}"
        );

        // Worker first in selection order: shoes skip wins even when the
        // authored VoiceMoveUpgraded cue is absent — silence, no salvage.
        let (mut logic, salvager, worker) = build(true);
        logic.queued_audio_events.clear();
        logic.queue_input_move_voice(&[worker, salvager], false, None, true);
        let second = names(&logic);
        assert!(
            !second.contains(&"TestOrderVoiceSalvage".to_string())
                && !second.contains(&"TestOrderVoiceMove".to_string()),
            "first-in-selection shoes worker must suppress later salvage and move: {second:?}"
        );
        clear_test_template_voices();
    });
}

#[test]
fn context_attack_plays_voice_attack_and_air() {
    // The template-voice hook is process-wide test state: run alone.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), "context_attack_plays_voice_attack_and_air", || {
        use super::CommandExecutor;
        use crate::command_system::CommandResult;
        use crate::game_logic::audio_dispatch_impl::{
            UnitVoiceSlot, clear_test_template_voices, set_test_template_voice,
        };
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon};
        use glam::Vec3;

        clear_test_template_voices();
        set_test_template_voice("CTX_ATK", UnitVoiceSlot::Attack, "TestContextVoiceAttack");
        set_test_template_voice(
            "CTX_ATK",
            UnitVoiceSlot::AttackAir,
            "TestContextVoiceAttackAir",
        );
        let mut logic = GameLogic::new();
        let mut atk = ThingTemplate::new("CTX_ATK");
        atk.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        logic.templates.insert("CTX_ATK".into(), atk);
        let mut ground = ThingTemplate::new("CTX_GND");
        ground
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        logic.templates.insert("CTX_GND".into(), ground);
        let mut air = ThingTemplate::new("CTX_AIR");
        air.add_kind_of(KindOf::Aircraft)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        logic.templates.insert("CTX_AIR".into(), air);

        let ranger = logic
            .create_object("CTX_ATK", Team::USA, Vec3::ZERO)
            .unwrap();
        let tank = logic
            .create_object("CTX_GND", Team::China, Vec3::new(30.0, 0.0, 0.0))
            .unwrap();
        let jet = logic
            .create_object("CTX_AIR", Team::China, Vec3::new(50.0, 20.0, 0.0))
            .unwrap();
        {
            let u = logic.host_object_mut(ranger).unwrap();
            crate::fixture_content::arm_slot_with_stats(
                u,
                0,
                Weapon {
                    damage: 10.0,
                    range: 80.0,
                    ..Weapon::default()
                },
            );
        }
        {
            let j = logic.host_object_mut(jet).unwrap();
            j.status.airborne_target = true;
        }

        logic.queued_audio_events.clear();
        logic.queue_input_attack_object_voice(&[ranger], tank, false);
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestContextVoiceAttack"),
            "admitted attack input must play VoiceAttack: {:?}",
            logic
                .queued_audio_events
                .iter()
                .map(|e| e.event_type.clone())
                .collect::<Vec<_>>()
        );
        assert!(
            logic
                .queued_audio_events
                .iter()
                .all(|e| e.event_type != "UnitCommand" && e.event_type != "UnitVoiceAttack"),
            "execute_attack must not invent UnitCommand"
        );

        logic.queued_audio_events.clear();
        logic.queue_input_attack_object_voice(&[ranger], jet, false);
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestContextVoiceAttackAir"),
            "air target must play VoiceAttackAir: {:?}",
            logic
                .queued_audio_events
                .iter()
                .map(|e| e.event_type.clone())
                .collect::<Vec<_>>()
        );
        clear_test_template_voices();
    });
}

#[test]
fn repair_heal_resume_snipe_and_special_play_authored_voices() {
    // The template-voice hook is process-wide test state: run alone.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), "repair_heal_resume_snipe_and_special_play_authored_voices", || {
        use super::CommandExecutor;
        use crate::command_system::{CommandResult, PowerTarget, SpecialPowerType};
        use crate::game_logic::audio_dispatch_impl::{
            UnitVoiceSlot, clear_test_template_voices, set_test_initiate_sound, set_test_template_voice,
        };
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
        use glam::Vec3;

        clear_test_template_voices();
        set_test_template_voice("VR_DOZ", UnitVoiceSlot::Repair, "TestVoiceRepair");
        set_test_template_voice(
            "VR_DOZ",
            UnitVoiceSlot::BuildResponse,
            "TestVoiceBuildResponse",
        );
        set_test_template_voice("VR_TANK", UnitVoiceSlot::Move, "TestVoiceMove");
        set_test_template_voice("VR_INF", UnitVoiceSlot::Move, "TestVoiceMoveInf");
        set_test_template_voice("VR_KELL", UnitVoiceSlot::SnipePilot, "TestVoiceSnipePilot");
        set_test_initiate_sound("SpySatellite", "TestInitiateSound");

        let mut logic = GameLogic::new();
        // C++ ActionManager.cpp:1523-1534 informational powers require an
        // admitted map extent. A freshly constructed owner has no loaded map.
        let mut map = game_engine::map_data::MapData::new();
        map.width = 32;
        map.height = 32;
        map.border_size = 1;
        map.heightmap = vec![0; 34 * 34];
        map.boundaries = vec![glam::IVec2::new(32, 32)];
        {
            let terrain = logic.world_services.terrain();
            let mut terrain = terrain.write().unwrap();
            terrain.load_map_geometry(map);
            assert_eq!(terrain.get_extent().hi.x, 320.0);
            assert_eq!(terrain.get_extent().hi.y, 320.0);
        }
        logic.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
        let mut doz = ThingTemplate::new("VR_DOZ");
        doz.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Dozer)
            .add_kind_of(KindOf::Selectable)
            .set_health(200.0);
        logic.templates.insert("VR_DOZ".into(), doz);
        let mut bld = ThingTemplate::new("VR_BLD");
        bld.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(1000.0);
        logic.templates.insert("VR_BLD".into(), bld);
        let mut tank = ThingTemplate::new("VR_TANK");
        tank.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(200.0);
        logic.templates.insert("VR_TANK".into(), tank);
        let mut pad = ThingTemplate::new("VR_PAD");
        pad.repair_dock_frames_for_full_heal = Some(150.0);
        pad.add_kind_of(KindOf::RepairPad)
            .add_kind_of(KindOf::Selectable)
            .set_health(1000.0);
        logic.templates.insert("VR_PAD".into(), pad);
        let mut inf = ThingTemplate::new("VR_INF");
        inf.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        inf.transport_slot_count = Some(1);
        logic.templates.insert("VR_INF".into(), inf);
        let mut heal = ThingTemplate::new("VR_HEAL");
        heal.add_kind_of(KindOf::HealPad)
            .add_kind_of(KindOf::Selectable)
            .set_health(1000.0);
        heal.contain_module = crate::game_logic::ContainModuleMetadata {
            kind: crate::game_logic::ContainModuleKind::Heal,
            slots: Some(2),
            admission: crate::game_logic::ContainAdmission::InfantryOnly,
            frames_for_full_heal: Some(60),
            ..Default::default()
        };
        logic.templates.insert("VR_HEAL".into(), heal);
        let mut kell = ThingTemplate::new("VR_KELL");
        kell.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        logic.templates.insert("VR_KELL".into(), kell);
        let mut veh = ThingTemplate::new("VR_VEH");
        veh.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(200.0);
        logic.templates.insert("VR_VEH".into(), veh);
        let mut sat = ThingTemplate::new("VR_SAT");
        sat.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(1000.0);
        sat.special_power_modules.push(crate::game_logic::SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: Some("SpecialPowerTag".into()),
            module_kind: crate::game_logic::SpecialPowerModuleKind::OclSpecialPower,
            special_power_template: "SpecialPowerSpySatellite".into(),
            special_power_template_id: 1,
            command_power: Some(SpecialPowerType::SpySatellite),
            reload_time_frames: 0,
            required_science: None,
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
        logic.templates.insert("VR_SAT".into(), sat);

        let dozer = logic
            .create_object("VR_DOZ", Team::USA, Vec3::ZERO)
            .unwrap();
        let damaged = logic
            .create_object("VR_BLD", Team::USA, Vec3::new(20.0, 0.0, 0.0))
            .unwrap();
        logic.host_object_mut(damaged).unwrap().health.current = 100.0;
        logic.queued_audio_events.clear();
        {
            let mut exec = CommandExecutor::new(&mut logic, 0);
            assert!(
                exec.execute_repair(&[dozer], damaged).unwrap() == CommandResult::Success);
        }
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceRepair"),
            "execute_repair must play VoiceRepair: {:?}",
            logic.queued_audio_events
        );

        let scaffold = logic
            .create_object("VR_BLD", Team::USA, Vec3::new(40.0, 0.0, 0.0))
            .unwrap();
        logic
            .host_object_mut(scaffold)
            .unwrap()
            .set_status_under_construction(true);
        logic.queued_audio_events.clear();
        {
            let mut exec = CommandExecutor::new(&mut logic, 0);
            assert!(exec.execute_resume_construction(&[dozer], scaffold).unwrap() == CommandResult::Success);
        }
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceBuildResponse"),
            "execute_resume_construction must play VoiceBuildResponse: {:?}",
            logic.queued_audio_events
        );

        let tank_id = logic
            .create_object("VR_TANK", Team::USA, Vec3::new(5.0, 0.0, 0.0))
            .unwrap();
        logic.host_object_mut(tank_id).unwrap().health.current = 10.0;
        let pad_id = logic
            .create_object("VR_PAD", Team::USA, Vec3::new(8.0, 0.0, 0.0))
            .unwrap();
        logic.queued_audio_events.clear();
        logic.queue_input_move_voice(&[tank_id], false, None, false);
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceMove"),
            "admitted GetRepaired input must play VoiceMove: {:?}",
            logic.queued_audio_events
        );

        let inf_id = logic
            .create_object("VR_INF", Team::USA, Vec3::new(9.0, 0.0, 0.0))
            .unwrap();
        logic.host_object_mut(inf_id).unwrap().health.current = 10.0;
        let heal_id = logic
            .create_object("VR_HEAL", Team::USA, Vec3::new(12.0, 0.0, 0.0))
            .unwrap();
        logic.queued_audio_events.clear();
        logic.queue_input_move_voice(&[inf_id], false, None, false);
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceMoveInf"),
            "admitted GetHealed input must play VoiceMove: {:?}",
            logic.queued_audio_events
        );

        let kell_id = logic
            .create_object("VR_KELL", Team::USA, Vec3::ZERO)
            .unwrap();
        let enemy = logic
            .create_object("VR_VEH", Team::China, Vec3::new(10.0, 0.0, 0.0))
            .unwrap();
        logic.queued_audio_events.clear();
        {
            let mut exec = CommandExecutor::new(&mut logic, 0);
            assert!(exec.execute_snipe_vehicle(&[kell_id], enemy).unwrap() == CommandResult::Success);
        }
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceSnipePilot"),
            "execute_snipe_vehicle must play VoiceSnipePilot: {:?}",
            logic.queued_audio_events
        );

        let sat_id = logic
            .create_object("VR_SAT", Team::USA, Vec3::new(60.0, 0.0, 0.0))
            .unwrap();
        {
            let o = logic.host_object_mut(sat_id).unwrap();
            o.special_power_cooldowns
                .insert(SpecialPowerType::SpySatellite, 0.0);
            o.special_power_ready = true;
        }
        logic.queued_audio_events.clear();
        {
            let mut exec = CommandExecutor::new(&mut logic, 0);
            assert!(exec.execute_special_power(
                    &[sat_id],
                    &SpecialPowerType::SpySatellite,
                    &PowerTarget::Location(Vec3::new(80.0, 0.0, 80.0)),
                ).unwrap() == CommandResult::Success);
        }
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestInitiateSound"),
            "execute_special_power must play InitiateSound: {:?}",
            logic.queued_audio_events
        );
        clear_test_template_voices();
    });
}

#[test]
fn specialty_attack_voices_replace_voice_attack() {
    // The template-voice hook is process-wide test state: run alone.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), "specialty_attack_voices_replace_voice_attack", || {
        use super::CommandExecutor;
        use crate::command_system::{CommandResult, WeaponSlot, WeaponTarget};
        use crate::game_logic::audio_dispatch_impl::{
            UnitVoiceSlot, clear_test_template_voices, set_test_template_voice,
        };
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon};
        use glam::Vec3;

        clear_test_template_voices();
        set_test_template_voice("SA_RNG", UnitVoiceSlot::Attack, "TestVoiceAttack");
        set_test_template_voice(
            "SA_RNG",
            UnitVoiceSlot::ClearBuilding,
            "TestVoiceClearBuilding",
        );
        set_test_template_voice("SA_RNG", UnitVoiceSlot::Subdue, "TestVoiceSubdue");
        set_test_template_voice("SA_COM", UnitVoiceSlot::Attack, "TestComancheAttack");
        set_test_template_voice(
            "SA_COM",
            UnitVoiceSlot::FireRocketPods,
            "TestVoiceFireRocketPods",
        );
        set_test_template_voice("SA_DRG", UnitVoiceSlot::Attack, "TestDragonAttack");
        set_test_template_voice(
            "SA_DRG",
            UnitVoiceSlot::FlameLocation,
            "TestVoiceFlameLocation",
        );
        set_test_template_voice("SA_BUR", UnitVoiceSlot::Attack, "TestBurtonAttack");
        set_test_template_voice("SA_BUR", UnitVoiceSlot::Melee, "TestVoiceMelee");

        let authored_weapon = |name: &str, damage: f32, range: f32, damage_type: &str| {
            Some(
                crate::fixture_content::FixtureWeapon::from_stats(
                    name,
                    &Weapon {
                        damage,
                        range,
                        ..Weapon::default()
                    },
                )
                .damage_type(damage_type),
            )
        };
        let mut logic = GameLogic::new();
        logic.add_player(crate::game_logic::Player::new(
            0,
            Team::USA,
            "VoiceHuman",
            true,
        ));
        logic.add_player(crate::game_logic::Player::new(
            1,
            Team::China,
            "VoiceEnemy",
            false,
        ));
        logic
            .get_player_mut(0)
            .unwrap()
            .set_map_relationship(1, game_engine::common::game_common::Relationship::Enemies);
        logic
            .get_player_mut(1)
            .unwrap()
            .set_map_relationship(0, game_engine::common::game_common::Relationship::Enemies);
        let mut ranger = ThingTemplate::new("SA_RNG");
        ranger
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0)
            .set_primary_weapon_name("RangerAdvancedCombatRifle")
            .set_secondary_weapon_name("RangerFlashBangGrenadeWeapon");
        logic.templates.insert("SA_RNG".into(), ranger);
        let mut bldg = ThingTemplate::new("SA_BLD");
        bldg.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(400.0);
        logic.templates.insert("SA_BLD".into(), bldg);
        let mut inf = ThingTemplate::new("SA_INF");
        inf.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(80.0);
        logic.templates.insert("SA_INF".into(), inf);
        let mut comanche = ThingTemplate::new("SA_COM");
        comanche
            .add_kind_of(KindOf::Aircraft)
            .add_kind_of(KindOf::Selectable)
            .set_health(200.0)
            .set_tertiary_weapon_name("ComancheRocketPodWeapon");
        logic.templates.insert("SA_COM".into(), comanche);
        let mut dragon = ThingTemplate::new("SA_DRG");
        dragon
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(200.0)
            .set_secondary_weapon_name("DragonTankFireWallWeapon");
        logic.templates.insert("SA_DRG".into(), dragon);
        let mut burton = ThingTemplate::new("SA_BUR");
        burton
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(200.0)
            .set_tertiary_weapon_name("BurtonKnifeWeapon");
        logic.templates.insert("SA_BUR".into(), burton);

        let ranger_id = logic
            .create_object("SA_RNG", Team::USA, Vec3::ZERO)
            .unwrap();
        let bldg_id = logic
            .create_object("SA_BLD", Team::China, Vec3::new(40.0, 0.0, 0.0))
            .unwrap();
        let inf_id = logic
            .create_object("SA_INF", Team::China, Vec3::new(20.0, 0.0, 0.0))
            .unwrap();
        {
            let u = logic.host_object_mut(ranger_id).unwrap();
            // The voice reads each Weapon's own authored DamageType
            // (CommandXlat.cpp:518-562 weapon->getDamageType()).
            crate::fixture_content::arm_slots(
                u,
                [
                    authored_weapon("RangerAdvancedCombatRifle", 5.0, 150.0, "SMALL_ARMS"),
                    authored_weapon("RangerFlashBangGrenadeWeapon", 35.0, 175.0, "SURRENDER"),
                    None,
                ],
            );
            // This unlocked current weapon must be observed before the new
            // command's AI is allowed to choose a different weapon.
            u.set_active_weapon_slot(1);
        }

        logic.queued_audio_events.clear();
        logic.queue_input_attack_object_voice(&[ranger_id], bldg_id, false);
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceClearBuilding"),
            "flashbang vs structure must play VoiceClearBuilding: {:?}",
            logic.queued_audio_events
        );
        assert!(
            !logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceAttack"),
            "specialty line must replace VoiceAttack: {:?}",
            logic.queued_audio_events
        );

        // The real right-click/input path uses the same pre-command observation.
        logic
            .host_object_mut(ranger_id)
            .unwrap()
            .set_active_weapon_slot(1);
        logic.get_player_mut(0).unwrap().selected_objects = vec![ranger_id];
        logic.queued_audio_events.clear();
        logic.command_attack(0, bldg_id);
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceClearBuilding")
        );
        assert!(
            !logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceAttack")
        );

        // Original command-button mode persists an explicit lock (WeaponSet782).
        // Keep this separate from the unlocked pre-command observation above.
        assert!(logic.host_object_mut(ranger_id).unwrap().set_weapon_lock(
            1,
            crate::game_logic::object::WeaponLockType::LockedPermanently
        ));
        logic.queued_audio_events.clear();
        logic.queue_input_attack_object_voice(&[ranger_id], inf_id, false);
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceSubdue"),
            "flashbang vs infantry must play VoiceSubdue: {:?}",
            logic.queued_audio_events
        );

        assert_eq!(logic.host_object(ranger_id).unwrap().selected_weapon_slot(),
            Some(1)
        );
        {
            let unit = logic.host_object_mut(ranger_id).unwrap();
            unit.release_weapon_lock(crate::game_logic::object::WeaponLockType::LockedPermanently);
            unit.set_active_weapon_slot(0);
        }
        logic.queued_audio_events.clear();
        logic.queue_input_attack_object_voice(&[ranger_id], inf_id, false);
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceAttack"),
            "the primary current weapon retains its ordinary attack voice"
        );
        logic.queued_audio_events.clear();
        assert!(CommandExecutor::new(&mut logic, 0)
                .execute_attack(&[ranger_id], crate::game_logic::ObjectId(u32::MAX))
                .expect("invalid target is an ordinary command result") == CommandResult::InvalidTarget);
        assert!(
            logic.queued_audio_events.is_empty(),
            "failed target emits no translated voice"
        );

        let com_id = logic
            .create_object("SA_COM", Team::USA, Vec3::new(0.0, 20.0, 0.0))
            .unwrap();
        {
            let u = logic.host_object_mut(com_id).unwrap();
            crate::fixture_content::arm_slots(
                u,
                [None, None, authored_weapon("ComancheRocketPodWeapon", 30.0, 200.0, "EXPLOSION")],
            );
        }
        logic.queued_audio_events.clear();
        {
            let mut exec = CommandExecutor::new(&mut logic, 0);
            assert!(exec.execute_weapon(
                    &[com_id],
                    &WeaponSlot::Tertiary,
                    -1,
                    &WeaponTarget::Location(Vec3::new(80.0, 0.0, 80.0)),
                ).unwrap() == CommandResult::Success);
        }
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceFireRocketPods"),
            "Comanche rocket pods must play VoiceFireRocketPods: {:?}",
            logic.queued_audio_events
        );

        let dragon_id = logic
            .create_object("SA_DRG", Team::China, Vec3::new(5.0, 0.0, 5.0))
            .unwrap();
        {
            let u = logic.host_object_mut(dragon_id).unwrap();
            crate::fixture_content::arm_slots(
                u,
                [None, authored_weapon("DragonTankFireWallWeapon", 20.0, 80.0, "FLAME"), None],
            );
        }
        logic.queued_audio_events.clear();
        {
            let mut exec = CommandExecutor::new(&mut logic, 0);
            assert!(exec.execute_weapon(
                    &[dragon_id],
                    &WeaponSlot::Secondary,
                    -1,
                    &WeaponTarget::Location(Vec3::new(60.0, 0.0, 60.0)),
                ).unwrap() == CommandResult::Success);
        }
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceFlameLocation"),
            "non-primary flame ground fire must play VoiceFlameLocation: {:?}",
            logic.queued_audio_events
        );

        let burton_id = logic
            .create_object("SA_BUR", Team::USA, Vec3::new(2.0, 0.0, 2.0))
            .unwrap();
        {
            let u = logic.host_object_mut(burton_id).unwrap();
            crate::fixture_content::arm_slots(
                u,
                [None, None, authored_weapon("BurtonKnifeWeapon", 40.0, 10.0, "MELEE")],
            );
        }
        logic.queued_audio_events.clear();
        {
            let mut exec = CommandExecutor::new(&mut logic, 0);
            assert!(exec.execute_weapon(
                    &[burton_id],
                    &WeaponSlot::Tertiary,
                    -1,
                    &WeaponTarget::Object(inf_id),
                ).unwrap() == CommandResult::Success);
        }
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TestVoiceMelee"),
            "specialty melee must play VoiceMelee: {:?}",
            logic.queued_audio_events
        );

        clear_test_template_voices();
    });
}

#[test]
fn click_to_gather_uses_gamedata_factor_and_cell_cap() {
    // C++ AIGroup.cpp:1559-1608 — retail GroupMoveClickToGatherAreaFactor=0.5
    // and cells<2000 (x-span used twice after ScaleRect2D).
    use super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.with_own_services_mut(|logic| {
        let prev_factor = game_engine::common::ini::get_global_data()
            .map(|d| d.read().group_move_click_to_gather_factor);
        if let Some(data) = game_engine::common::ini::get_global_data() {
            data.write().group_move_click_to_gather_factor = 0.5;
        }

        let mut tpl = ThingTemplate::new("CG_V");
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(200.0);
        logic.templates.insert("CG_V".to_string(), tpl);
        let a = logic
            .create_object("CG_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
            .unwrap();
        let b = logic
            .create_object("CG_V", Team::USA, Vec3::new(100.0, 0.0, 0.0))
            .unwrap();
        let exec = CommandExecutor::new(logic, 0);
        assert!(
            exec.should_tighten_group_move(&[a, b], Vec3::new(50.0, 0.0, 0.0)),
            "click in the central half of the bbox must tighten"
        );
        assert!(
            !exec.should_tighten_group_move(&[a, b], Vec3::new(5.0, 0.0, 0.0)),
            "click inside the full bbox but outside the 0.5 gather rect must not tighten"
        );

        if let Some(data) = game_engine::common::ini::get_global_data() {
            data.write().group_move_click_to_gather_factor = prev_factor.unwrap_or(0.5);
        }
    });
}

#[test]
fn click_to_gather_skips_wide_bbox_over_2000_cells() {
    // C++ AIGroup.cpp:1602-1608 — widely spread group keeps relative offsets.
    use super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("CW_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("CW_V".to_string(), tpl);
    let a = logic
        .create_object("CW_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("CW_V", Team::USA, Vec3::new(20000.0, 0.0, 0.0))
        .unwrap();
    let exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        !exec.should_tighten_group_move(&[a, b], Vec3::new(10000.0, 0.0, 0.0)),
        "screen-wide selection must not collapse onto the click"
    );
}

#[test]
fn attack_move_includes_immobile_attacker() {
    // C++ AIGroup.cpp:2260-2273 — no can_move gate. Turret stays engaging.
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut turret = ThingTemplate::new("AM_TUR");
    turret.add_kind_of(KindOf::Structure);
    turret.add_kind_of(KindOf::Immobile);
    turret.add_kind_of(KindOf::Selectable);
    turret.set_health(400.0);
    logic.templates.insert("AM_TUR".to_string(), turret);
    let mut tank = ThingTemplate::new("AM_TK");
    tank.add_kind_of(KindOf::Vehicle);
    tank.add_kind_of(KindOf::Selectable);
    tank.set_health(200.0);
    logic.templates.insert("AM_TK".to_string(), tank);
    let tur = logic
        .create_object("AM_TUR", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let tk = logic
        .create_object("AM_TK", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    for id in [tur, tk] {
        let o = logic.host_object_mut(id).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            o,
            0,
            Weapon {
                damage: 10.0,
                range: 150.0,
                ..Weapon::default()
            },
        );
    }
    assert!(
        !logic.host_object(tur).unwrap().can_move(),
        "turret fixture must be immobile"
    );
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_attack_move(&[tur, tk], Vec3::new(200.0, 0.0, 0.0), 4).unwrap() == CommandResult::Success);
    }
    let u = logic.host_object(tur).unwrap();
    assert_ne!(u.ai_state(), AIState::AttackMoving);
    assert!(!u.is_attack_path);
    assert_ne!(u.max_shots_to_fire, 4);
}

#[test]
fn group_path_thresholds_read_aidata_store() {
    // C++ friend_computeGroundPath uses AIData MinDistance/DistanceRequiresGroup.

    use super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    {
        let mut logic = GameLogic::new();
        let mut data = logic.ai_definitions.data().clone();
        data.min_distance_for_group = 10000.0;
        data.distance_requires_group = 50000.0;
        logic.set_ai_definition_base(data);
        let mut tpl = ThingTemplate::new("GP_TH");
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(200.0);
        logic.templates.insert("GP_TH".to_string(), tpl);
        let a = logic
            .create_object("GP_TH", Team::USA, Vec3::new(0.0, 0.0, 0.0))
            .unwrap();
        let b = logic
            .create_object("GP_TH", Team::USA, Vec3::new(40.0, 0.0, 0.0))
            .unwrap();
        {
            let exec = CommandExecutor::new(&mut logic, 0);
            assert!(
                !exec.compute_ground_path_should_group(&[a, b], Vec3::new(300.0, 0.0, 0.0)),
                "click below AIData MinDistanceForGroup must skip group path"
            );
        }
    }
}

#[test]
fn group_attack_object_orders_weaponless_and_dead_victim() {
    // C++ AIGroup::groupAttackObjectPrivate: no isAbleToAttack gate; dead-but-present
    // victim still receives aiAttackObject (AIGroup.cpp:2100-2173).
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut dozer = ThingTemplate::new("ATK_DOZ");
    dozer
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    logic.templates.insert("ATK_DOZ".into(), dozer);
    let mut vic_tpl = ThingTemplate::new("ATK_VIC");
    vic_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    logic.templates.insert("ATK_VIC".into(), vic_tpl);

    let dozer_id = logic
        .create_object("ATK_DOZ", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let victim = logic
        .create_object("ATK_VIC", Team::China, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    {
        let d = logic.host_object(dozer_id).unwrap();
        assert!(!d.can_attack(), "weaponless dozer must fail can_attack");
    }
    {
        let v = logic.host_object_mut(victim).unwrap();
        v.health.current = 0.0;
        assert!(!v.is_alive(), "dead-but-present victim");
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_attack(&[dozer_id], victim)
                .expect("valid attack fixture") == CommandResult::Success);
    }
    let d = logic.host_object(dozer_id).unwrap();
    assert_eq!(d.target, Some(victim));
    assert_eq!(d.ai_state(), AIState::Attacking);
}

#[test]
fn free_move_dissolves_mixed_formation_stamps() {
    // C++ groupMoveToPosition free-move: setFormationID(NO_FORMATION_ID) (AIGroup.cpp:1681).
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["FMX_A", "FMX_B", "FMX_C", "FMX_D", "FMX_E"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(200.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    let stamped: Vec<_> = ["FMX_A", "FMX_B", "FMX_C"]
        .iter()
        .enumerate()
        .map(|(i, name)| {
            logic
                .create_object(name, Team::USA, Vec3::new(i as f32 * 10.0, 0.0, 0.0))
                .unwrap()
        })
        .collect();
    let extra: Vec<_> = ["FMX_D", "FMX_E"]
        .iter()
        .enumerate()
        .map(|(i, name)| {
            logic
                .create_object(name, Team::USA, Vec3::new(30.0 + i as f32 * 10.0, 0.0, 0.0))
                .unwrap()
        })
        .collect();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_create_formation(&stamped) == CommandResult::Success);
    }
    assert_ne!(logic.host_object(stamped[0]).unwrap().formation_id, 0);
    // AIGroup.cpp:320-373 takes the first counted member's formation ID.
    // An unstamped leading member selects the free-move branch.
    let mut all = extra;
    all.extend(stamped.iter().copied());
    // Outside gather bbox, closer than MinDistanceForGroup so no column pack.
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_move(&all, Vec3::new(80.0, 0.0, 0.0)).unwrap() == CommandResult::Success);
    }
    for id in stamped {
        assert_eq!(logic.host_object(id).unwrap().formation_id,
            0,
            "free-move must dissolve stale formation stamps"
        );
    }
}

#[test]
fn tighten_scatter_include_stunned_members() {
    // C++ tighten/scatter/bbox: Held/Immobile/no-AI only. Stun still counts.
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("STN_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("STN_V".into(), tpl);
    let a = logic
        .create_object("STN_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("STN_V", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    {
        let u = logic.host_object_mut(b).unwrap();
        u.shock.stun_frames = 40;
        assert!(!u.can_move(), "stun must block can_move");
    }
    {
        let exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.should_tighten_group_move(&[a, b], Vec3::new(15.0, 0.0, 0.0)),
            "stunned member must still count in the gather bbox"
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_tighten_to_position(&[a, b], Vec3::new(15.0, 0.0, 0.0)) == CommandResult::Success);
    }
    assert_eq!(logic.host_object(b).unwrap().ai_state(), AIState::Moving);
    let frame = logic.frame;
    {
        let u = logic.host_object_mut(b).unwrap();
        u.shock.stun_frames = 40;
        u.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_scatter(&[a, b]) == CommandResult::Success);
    }
    assert_eq!(logic.host_object(b).unwrap().ai_state(), AIState::Moving);
}

#[test]
fn free_move_clamp_uses_geometry_not_selection_radius() {
    // C++ computeIndividualDestination: 6 * getBoundingCircleRadius (AIGroup.cpp:470-471).
    use super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["CL_A", "CL_B"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(200.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("CL_A", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("CL_B", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    for id in [a, b] {
        let o = logic.host_object_mut(id).unwrap();
        o.selection_radius = 100.0;
        o.set_geometry_radius(2.0);
        o.set_geometry_bounds_min(Vec3::new(-2.0, 0.0, -2.0));
        o.set_geometry_bounds_max(Vec3::new(2.0, 0.0, 2.0));
    }
    let click = Vec3::new(100.0, 0.0, 0.0);
    let exec = CommandExecutor::new(&mut logic, 0);
    let goals = exec.group_move_destinations(&[a, b], click);
    let ga = goals.iter().find(|(id, _)| *id == a).unwrap().1;
    // B is nearer the click → lead. A offset 40 clamps to 6 * 2 = 12.
    // selection_radius 100 would have allowed 600 (no clamp).
    assert!(
        (ga.x - 88.0).abs() < 1.0,
        "free-move clamp must use geometry radius, ga={ga:?}"
    );
}

#[test]
fn command_execution_preserves_foreign_scope_during_receiving_hint() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType};
    use crate::game_logic::{GameLogic, Player, ScriptPresentationEffects, ScriptUiEffects, Team};
    use glam::Vec3;
    use std::sync::Arc;

    struct HintProbe<'a> {
        peer: &'a GameLogic,
        observations: Vec<(u32, bool, bool, bool)>,
    }

    impl ScriptUiEffects for HintProbe<'_> {
        fn weather_visible(&mut self, _visible: bool) {}

        fn letterbox(
            &mut self,
            _camera: &mut crate::presentation_frame::camera::SessionCamera,
            _enabled: bool,
            _replay: bool,
            _upgrade_source: game_engine::common::thing::receiving_module_content::UpgradeTooltipSource<'_>,
            _game_ending: bool,
        ) {
        }

        fn command_hint(&mut self, _attack: bool, _position: Vec3, source: u32, _eligible: bool) {
            self.observations.push((
                source,
                gamelogic::system::engine_stores::is_services_active(&self.peer.world_services),
                crate::main_services::try_main_services()
                    .is_some_and(|active| Arc::ptr_eq(&active, &self.peer.main_services)),
                game_engine::common::common_services::try_common_services()
                    .is_some_and(|active| Arc::ptr_eq(&active, self.peer.world_services.common())),
            ));
        }
    }

    fn make_world(client_retaliates: bool) -> (GameLogic, crate::game_logic::ObjectId) {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        assert!(world.select_local_player(Some(0)));
        world.world_services.common().system.runtime_global_data.write()
            .client_retaliation_mode_enabled = client_retaliates;
        crate::fixture_content::admit_fixture_content_with_actions(
            &mut world,
            &[crate::fixture_content::FixtureObject::new("RetaliationProbe")
                .kind_of("INFANTRY SELECTABLE")
                .health(100.0)
                .walker()],
            &[],
            "",
        );
        let unit = world.create_object_for_player("RetaliationProbe", 0, Vec3::ZERO).unwrap();
        (world, unit)
    }

    let (mut driving, unit) = make_world(true);
    let (peer, peer_unit) = make_world(false);
    assert_eq!(unit, peer_unit);
    let mut probe = HintProbe { peer: &peer, observations: Vec::new() };
    let destination = Vec3::new(40.0, 0.0, 40.0);
    let result = peer.with_own_services(|| {
        let mut executor = CommandExecutor::new_with_effects(
            &mut driving,
            0,
            ScriptPresentationEffects { ui: Some(&mut probe), ..Default::default() },
        );
        executor.execute_command(dispatch_test_command(
            CommandType::Move { destination },
            0,
            vec![unit],
        ))
    });
    assert_eq!(result.unwrap(), CommandResult::Success);
    assert_eq!(probe.observations, [(unit.0, true, true, true)]);
    assert!(driving.get_player(0).unwrap().logical_retaliation_mode_enabled);
    assert!(!peer.get_player(0).unwrap().logical_retaliation_mode_enabled);
}

#[test]
fn group_move_and_attack_voice_come_from_first_selected_unit() {
    // The template-voice hook is process-wide test state: run alone.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), "group_move_and_attack_voice_come_from_first_selected_unit", || {
        // C++ pickAndPlayUnitVoiceResponse (CommandXlat.cpp:404-412, 500-508):
        // the base VoiceMove / VoiceAttack is adopted only while soundToPlayPtr
        // is null. Since missing fixed voices still yield a non-null NoSound
        // object, the FIRST selected unit supplies the event, its ObjectID and
        // the speaker — never the last.
        use super::CommandExecutor;
        use crate::command_system::CommandResult;
        use crate::game_logic::audio_dispatch_impl::{
            UnitVoiceSlot, clear_test_template_voices, set_test_template_voice,
        };
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon};
        use glam::Vec3;

        clear_test_template_voices();
        set_test_template_voice("GRP_VA", UnitVoiceSlot::Move, "TestGroupVoiceMoveA");
        set_test_template_voice("GRP_VA", UnitVoiceSlot::Attack, "TestGroupVoiceAttackA");
        set_test_template_voice("GRP_VB", UnitVoiceSlot::Move, "TestGroupVoiceMoveB");
        set_test_template_voice("GRP_VB", UnitVoiceSlot::Attack, "TestGroupVoiceAttackB");
        let mut logic = GameLogic::new();
        for name in ["GRP_VA", "GRP_VB"] {
            let mut tpl = ThingTemplate::new(name);
            tpl.add_kind_of(KindOf::Infantry)
                .add_kind_of(KindOf::Selectable)
                .set_health(100.0);
            logic.templates.insert(name.into(), tpl);
        }
        let mut target_tpl = ThingTemplate::new("GRP_TGT");
        target_tpl
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        logic.templates.insert("GRP_TGT".into(), target_tpl);

        let a = logic.create_object("GRP_VA", Team::USA, Vec3::ZERO).unwrap();
        let b = logic
            .create_object("GRP_VB", Team::USA, Vec3::new(5.0, 0.0, 0.0))
            .unwrap();
        let target = logic
            .create_object("GRP_TGT", Team::China, Vec3::new(30.0, 0.0, 0.0))
            .unwrap();
        for unit in [a, b] {
            let u = logic.host_object_mut(unit).unwrap();
            crate::fixture_content::arm_slot_with_stats(
                u,
                0,
                Weapon {
                    damage: 10.0,
                    range: 80.0,
                    ..Weapon::default()
                },
            );
        }

        logic.queued_audio_events.clear();
        logic.queue_input_move_voice(&[a, b], false, None, false);
        let moves: Vec<_> = logic
            .queued_audio_events
            .iter()
            .filter(|e| e.event_type.starts_with("TestGroupVoiceMove"))
            .collect();
        assert_eq!(moves.len(), 1, "one VoiceMove per group order: {moves:?}");
        assert_eq!(
            moves[0].event_type, "TestGroupVoiceMoveA",
            "first selected unit supplies the move voice"
        );
        assert_eq!(moves[0].object_id, Some(a));

        logic.queued_audio_events.clear();
        logic.queue_input_move_voice(&[b, a], false, None, false);
        let moves: Vec<_> = logic
            .queued_audio_events
            .iter()
            .filter(|e| e.event_type.starts_with("TestGroupVoiceMove"))
            .collect();
        assert_eq!(moves.len(), 1);
        assert_eq!(
            moves[0].event_type, "TestGroupVoiceMoveB",
            "selection order, not template order, picks the speaker"
        );
        assert_eq!(moves[0].object_id, Some(b));

        logic.queued_audio_events.clear();
        logic.queue_input_attack_object_voice(&[a, b], target, false);
        let attacks: Vec<_> = logic
            .queued_audio_events
            .iter()
            .filter(|e| e.event_type.starts_with("TestGroupVoiceAttack"))
            .collect();
        assert_eq!(attacks.len(), 1, "one VoiceAttack per group order: {attacks:?}");
        assert_eq!(
            attacks[0].event_type, "TestGroupVoiceAttackA",
            "first selected unit supplies the attack voice"
        );
        assert_eq!(attacks[0].object_id, Some(a));
        clear_test_template_voices();
    });
}
