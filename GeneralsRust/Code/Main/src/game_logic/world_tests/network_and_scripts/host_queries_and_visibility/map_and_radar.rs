use super::*;

#[test]
fn network_mode_helpers_match_lan_internet_multiplayer() {
    let mut game_logic = GameLogic::new();

    game_logic.rules.match_rules.game_mode = GameMode::SinglePlayer;
    assert!(!game_logic.isInNetworkGame());

    game_logic.rules.match_rules.game_mode = GameMode::Multiplayer;
    assert!(game_logic.isInMultiplayerGame());
    assert!(game_logic.isInNetworkGame());

    game_logic.rules.match_rules.game_mode = GameMode::Lan;
    assert!(game_logic.isInLanGame());
    assert!(game_logic.isInNetworkGame());

    game_logic.rules.match_rules.game_mode = GameMode::Internet;
    assert!(game_logic.isInInternetGame());
    assert!(game_logic.isInNetworkGame());
}

#[test]
fn military_caption_script_duration_uses_milliseconds_like_cpp() {
    assert!((GameLogic::military_caption_duration_seconds(2500) - 2.5).abs() < f32::EPSILON);
    assert_eq!(GameLogic::military_caption_duration_seconds(0), 0.0);
    assert_eq!(GameLogic::military_caption_duration_seconds(-1), 0.0);
}

#[test]
fn radar_force_keeps_ui_radar_visible_until_reverted() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic.scenario.scripting.mission_scripts.push_radar_enabled(false);
    game_logic.evaluate_and_execute_scripts(0.0);
    let ui_state = game_logic.update_ui_state(0);
    assert!(!ui_state.radar_enabled);
    assert!(!ui_state.radar_forced);

    game_logic.scenario.scripting.mission_scripts.push_radar_forced(true);
    game_logic.evaluate_and_execute_scripts(0.0);
    let ui_state = game_logic.update_ui_state(0);
    assert!(ui_state.radar_enabled);
    assert!(ui_state.radar_forced);

    game_logic.scenario.scripting.mission_scripts.push_radar_forced(false);
    game_logic.evaluate_and_execute_scripts(0.0);
    let ui_state = game_logic.update_ui_state(0);
    assert!(!ui_state.radar_enabled);
    assert!(!ui_state.radar_forced);
}

#[test]
fn hud_drains_radar_in_order_and_keeps_the_last_ally_on_a_tie() {
    use crate::game_logic::radar_notifications::RadarKind;
    let mut logic = GameLogic::new();
    logic.queue_radar_message_at("first", Vec3::ZERO, RadarKind::Ally);
    logic.queue_radar_message_at("second", Vec3::X, RadarKind::Ally);
    logic.queue_radar_attack_at("attack", Vec3::Y);
    logic.queue_radar_message_at("generic", Vec3::Z, RadarKind::Generic);

    let ui = logic.update_ui_state(0);
    assert_eq!(ui.radar_messages, ["first", "second", "attack", "generic"]);
    assert_eq!(ui.radar_pings.len(), 4);
    assert_eq!(ui.last_radar_ping, Some(Vec3::X));

    let next = logic.update_ui_state(0);
    assert!(next.radar_events.is_empty());
    assert!(next.radar_pings.is_empty());
    assert_eq!(next.last_radar_ping, Some(Vec3::X));
}

#[test]
fn script_radar_event_reaches_ui_ping() {
    use game_engine::common::system::radar::{Coord3D, RadarEventType, get_radar_system};

    let mut owner = GameLogic::new();
    owner.timing.frame = 17;
    let peer = GameLogic::new();
    let action = script_radar_event(
        ScriptActionType::RadarCreateEvent,
        Parameter::with_coord(ParameterType::Coord3D, Vec3::new(42.0, 7.0, 3.0)),
        3,
    );
    peer.with_own_services(|| owner.execute_owned_script_action_for_test(&action));

    let events = owner.radar().get_active_events();
    assert_eq!(events.len(), 1);
    let event = events[0];
    assert_eq!(event.event_type, RadarEventType::UnderAttack);
    assert_eq!(event.world_loc, Coord3D::new(42.0, 7.0, 3.0));
    assert_eq!((event.create_frame, event.fade_frame, event.die_frame), (17, 122, 137));
    assert_eq!(owner.last_the_radar_event_host_position(), Some(Vec3::new(42.0, 3.0, 7.0)));
    assert!(owner.radar_notification_snapshot().is_empty());
    assert!(peer.radar().get_active_events().is_empty());
    for world in [&owner, &peer] {
        world.with_own_services(|| {
            assert!(get_radar_system().read().unwrap().get_active_events().is_empty());
        });
    }

    let builder = crate::save_load::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&owner).unwrap();
    let mut restored = GameLogic::new();
    builder.restore_from_snapshot(&saved, &mut restored).unwrap();
    assert_eq!(restored.last_the_radar_event_host_position(), owner.last_the_radar_event_host_position());
    for world in [&mut owner, &mut restored] {
        world.radar_mut().update_owned(137);
        assert_eq!(world.radar().get_active_events().len(), 1);
        world.radar_mut().update_owned(138);
        assert!(world.radar().get_active_events().is_empty());
    }
}

#[test]
fn host_ai_rebind_after_world_wipe_keeps_players_cash_and_rebuilds() {
    let mut logic = GameLogic::new();
    // A map restores authored (admitted) Objects, never proxies the rebind
    // installs: the faction CommandCenter and worker are admitted as startup
    // content (locomotors and Objects before NewGame), like the retail INI.
    crate::fixture_content::admit_fixture_content_with_actions(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("GLA_CommandCenter")
                .kind_of("STRUCTURE COMMANDCENTER SELECTABLE")
                .health(2000.0),
            crate::fixture_content::FixtureObject::new("GLAInfantryWorker")
                .kind_of("INFANTRY DOZER SELECTABLE")
                .health(100.0)
                .walker(),
        ],
        &[],
        "",
    );
    logic.start_new_game(GameMode::Skirmish).unwrap();
    logic.clear_all_players();

    let mut human = Player::new(0, Team::USA, "Player", true);
    human.resources.supplies = 10_000;
    logic.add_player(human);
    let mut ai = Player::new(1, Team::GLA, "GLA AI", false);
    ai.resources.supplies = 10_000;
    logic.add_player(ai);
    logic.add_ai_opponent(1, Team::GLA, AIDifficulty::Medium);
    logic.set_ai_active(1, true);

    // Force stale build refs: mark first GLA structure as "in progress" on AI queue.
    {
        let mut mgr = std::mem::take(&mut logic.behavior.ai_manager);
        if let Some(ai_player) = mgr.ai_players.get_mut(&1) {
            if let Some(b) = ai_player.building_queue.first_mut() {
                // Realistic stale map-load binding: a dead object id plus a
                // partially spent rebuild budget. Rebind must drop the dead
                // binding while PRESERVING the remaining rebuilds (C++
                // parity: a map load is not a combat loss), leaving the AI
                // free to start the rebuild soup.
                b.object_id = Some(ObjectId(9999));
                b.rebuild_count = 1;
                b.is_built = false;
            }
        }
        logic.behavior.ai_manager = mgr;
    }

    // Simulate load_map object wipe while preserving host players.
    logic.objects.clear();
    assert_eq!(logic.get_players().len(), 2);
    assert_eq!(
        logic.get_player(0).map(|p| p.resources.supplies),
        Some(10_000)
    );
    assert_eq!(
        logic.get_player(1).map(|p| p.resources.supplies),
        Some(10_000)
    );

    // Strip AI templates then rebind (must reinstall GLA_*).
    logic.definitions.templates.retain(|k, _| !k.starts_with("GLA_"));
    assert!(!logic.definitions.templates.contains_key("GLA_CommandCenter"));

    logic.rebind_host_ai_after_map_load();

    assert!(logic.definitions.templates.contains_key("GLA_CommandCenter"));
    assert!(logic.definitions.templates.contains_key("GLA_Soldier"));
    assert!(logic.is_host_ai_active(1));
    assert_eq!(logic.host_ai_difficulty(1), Some(AIDifficulty::Medium));
    // Rebind contract: dead binding dropped, remaining rebuilds preserved.
    {
        let mgr = &logic.behavior.ai_manager;
        let ai_player = mgr.ai_players.get(&1).expect("ai");
        let first = ai_player.building_queue.first().expect("layout");
        // Map load is not a combat loss: rebind clears the stale object
        // binding and keeps the remaining rebuilds (cpp_parity_tests pin this).
        assert_eq!(first.rebuild_count, 1);
        assert!(!first.is_built);
    }

    logic.set_ai_active(1, false);
    assert!(!logic.is_host_ai_active(1));
    logic.set_ai_active(1, true);
    assert!(logic.is_host_ai_active(1));

    // A retail map load restores the map-defined starting objects for every
    // skirmish player (map ObjectLists): the faction CommandCenter and the
    // starting construction unit. The rebuild soup needs both — C++
    // AIPlayer.cpp:3128-3171 queueDozer requires a live factory
    // (findFactory) and processBaseBuilding requires a dozer — so a fully
    // wiped world can never start it. Restore both at the AI's layout
    // anchor (base_center default Vec3::ZERO; pads at ±50/100 stay clear of
    // the +45 offset CC footprint), exactly as the map does.
    // (The map's CommandCenter and worker are authored at the top of this
    // test: with receiving content the factory spawns only admitted Objects.)
    logic
        .create_object_for_player_with_effects_checked(
            "GLA_CommandCenter",
            1,
            Vec3::new(45.0, 0.0, 45.0),
            None,
            &mut Default::default(),
        )
        .unwrap_or_else(|error| panic!("map-restored GLA CommandCenter: {error}"))
        .expect("map-restored GLA CommandCenter");
    logic
        .create_object_for_player_with_effects_checked(
            "GLAInfantryWorker",
            1,
            Vec3::new(52.0, 0.0, 52.0),
            None,
            &mut Default::default(),
        )
        .unwrap_or_else(|error| panic!("map-restored GLA worker: {error}"))
        .expect("map-restored GLA worker");

    // Non-panicking multi-frame AI update after rebind.
    for _ in 0..20 {
        logic.update();
    }
    assert!(logic.host_ai_player_count() >= 1);
    assert!(logic.get_player(0).is_some() && logic.get_player(1).is_some());
    // AI should be able to start at least one structure once rebuild budget is open.
    assert!(
        logic.host_ai_activity_count() >= 1
            || logic
                .host_objects()
                .registered_values()
                .any(|o| o.team == Team::GLA && o.is_kind_of(KindOf::Structure)),
        "AI rebuild soup should progress after rebind"
    );
}

#[test]
fn clear_game_data_scrubs_map_and_player_state() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    game_logic.rules.match_rules.game_mode = GameMode::Skirmish;
    game_logic.scenario.map_load.map_name = "Maps\\Test\\Test.map".to_string();
    game_logic.scenario.map_load.map_loaded = true;
    game_logic.objects.insert(
        ObjectId(7),
        Object::new(
            game_logic.definitions.templates.get("TestTank").cloned().unwrap(),
            ObjectId(7),
            Team::USA,
        ),
    );
    game_logic.add_player(Player::new(1, Team::USA, "Player1", true));

    game_logic.clearGameData();

    assert_eq!(game_logic.rules.match_rules.game_mode, GameMode::None);
    assert!(game_logic.scenario.map_load.map_name.is_empty());
    assert!(!game_logic.scenario.map_load.map_loaded);
    assert!(game_logic.objects.registered_is_empty());
    assert!(game_logic.roster.players.is_empty());
}

#[test]
fn map_fallback_reports_the_map_that_actually_loaded() {
    let mut game_logic = GameLogic::new();

    let loaded = game_logic.load_map_or_fallback("__map_start_missing_requested_map__", "TestMap");

    assert_eq!(loaded.as_deref(), Some("TestMap"));
    assert_eq!(game_logic.get_current_map_name(), "TestMap");
    assert!(game_logic.scenario.map_load.map_loaded);
}

#[test]
fn map_fallback_forwards_live_milestones_for_each_real_attempt() {
    let mut game_logic = GameLogic::new();
    let mut milestones = Vec::new();

    let loaded = game_logic.load_map_or_fallback_with_progress(
        "__map_start_missing_requested_map__",
        "TestMap",
        |progress, phase| milestones.push((progress, phase.to_string())),
    );

    assert_eq!(loaded.as_deref(), Some("TestMap"));
    assert_eq!(
        milestones
            .iter()
            .filter(|(_, phase)| phase == "Preparing map data")
            .count(),
        2,
        "both the requested map and the real fallback must expose their load start"
    );
    assert!(
        milestones
            .iter()
            .any(|(progress, phase)| *progress >= 0.96 && phase == "Map load complete"),
        "the successfully loaded fallback must forward its final real milestone"
    );
}

#[test]
fn corrupt_selected_map_uses_and_reports_the_loaded_fallback() {
    let temp = tempfile::tempdir().expect("temporary map directory");
    let corrupt_map = temp.path().join("corrupt.map");
    std::fs::write(&corrupt_map, b"not a Generals map").expect("write corrupt map fixture");

    let mut game_logic = GameLogic::new();
    let loaded = game_logic.load_map_or_fallback(
        corrupt_map.to_str().expect("UTF-8 temporary map path"),
        "TestMap",
    );

    assert_eq!(loaded.as_deref(), Some("TestMap"));
    assert_eq!(game_logic.get_current_map_name(), "TestMap");
    assert!(game_logic.scenario.map_load.map_loaded);
}

#[test]
fn map_fallback_failure_leaves_no_active_map_identity_or_playable_world() {
    let mut game_logic = GameLogic::new();
    game_logic.admit_object_ini_sources(std::iter::empty()).unwrap();
    game_logic.start_new_game(GameMode::Skirmish).unwrap();
    assert!(game_logic.load_map("TestMap"));
    assert!(game_logic.isInGame());

    let loaded = game_logic.load_map_or_fallback(
        "__map_start_missing_requested_map__",
        "__map_start_missing_fallback_map__",
    );

    assert_eq!(loaded, None);
    assert!(game_logic.get_current_map_name().is_empty());
    assert!(!game_logic.scenario.map_load.map_loaded);
    assert!(!game_logic.isInGame());
}

#[test]
fn asset_template_preserves_cpp_fs_kind_tokens() {
    let mut definition = ObjectDefinition::new("AmericaBarracks".to_string());
    definition
        .attributes
        .insert("KindOf".to_string(), "STRUCTURE FS_BARRACKS".to_string());

    let template =
        GameLogic::build_template_from_object_definition("AmericaBarracks", &definition, None);

    assert!(template.is_kind_of(KindOf::Structure));
    assert!(template.is_kind_of(KindOf::FSBarracks));
}

#[test]
fn asset_template_catalogue_seed_keeps_curated_templates_and_uses_exact_retail_fields() {
    let mut logic = GameLogic::new();
    let mut curated = ThingTemplate::new("AmericaTankCrusader");
    curated.set_health(777.0).set_model("CuratedExactModel");
    logic
        .definitions.templates
        .insert("AmericaTankCrusader".to_string(), curated);

    let mut existing = ObjectDefinition::new("AmericaTankCrusader".to_string());
    existing.object_type = "Vehicle".to_string();
    existing.hit_points = Some(480.0);
    existing.model_name = Some("AVCrusader".to_string());

    let mut added = ObjectDefinition::new("AmericaTankPaladin".to_string());
    added.object_type = "Vehicle".to_string();
    added.hit_points = Some(600.0);
    added.model_name = Some("AVPaladin".to_string());
    added.primary_weapon = Some("PaladinTankGun".to_string());
    added.secondary_weapon = Some("PaladinPointDefenseLaser".to_string());
    added.attributes.insert(
        "KindOf".to_string(),
        "VEHICLE SELECTABLE CAN_ATTACK".to_string(),
    );
    added
        .attributes
        .insert("BuildCost".to_string(), "1100".to_string());
    added
        .attributes
        .insert("BuildTime".to_string(), "12.5".to_string());

    let mut ambient_only = ObjectDefinition::new("AmbientOnlyRetailAnchor".to_string());
    ambient_only
        .attributes
        .insert("SoundAmbient".to_string(), "AmbientWind".to_string());

    assert_eq!(
        logic.seed_asset_definition_templates_from_snapshot(vec![
            ("AmericaTankPaladin".to_string(), added),
            ("AmericaTankCrusader".to_string(), existing),
            ("AmbientOnlyRetailAnchor".to_string(), ambient_only),
        ]),
        2
    );

    let curated_after = logic
        .definitions.templates
        .get("AmericaTankCrusader")
        .expect("curated template retained");
    assert_eq!(curated_after.body.max_health, 777.0);
    assert_eq!(curated_after.model_name.as_deref(), Some("AVCrusader"));

    let seeded = logic
        .definitions.templates
        .get("AmericaTankPaladin")
        .expect("retail definition seeded");
    assert_eq!(seeded.body.max_health, 600.0);
    assert_eq!(seeded.construction.build_cost.supplies, 1100);
    assert_eq!(seeded.construction.build_time, 12.5);
    assert_eq!(seeded.model_name.as_deref(), Some("AVPaladin"));
    assert_eq!(
        seeded.weapons.primary_weapon_name.as_deref(),
        Some("PaladinTankGun")
    );
    assert_eq!(
        seeded.weapons.secondary_weapon_name.as_deref(),
        Some("PaladinPointDefenseLaser")
    );
    assert!(seeded.is_kind_of(KindOf::Vehicle));
    let ambient = logic
        .definitions.templates
        .get("AmbientOnlyRetailAnchor")
        .expect("SoundAmbient-only map object is now a live template");
    assert_eq!(ambient.audio.sound_ambient.as_deref(), Some("AmbientWind"));
}

#[test]
fn shell_game_state_tracks_in_game_status() {
    let mut game_logic = GameLogic::new();
    game_logic.admit_object_ini_sources(std::iter::empty()).unwrap();
    assert!(!game_logic.isInGame());
    assert!(!game_logic.isInShellGame());

    game_logic.start_new_game(GameMode::Shell).unwrap();
    assert!(
        game_logic.isInShellGame(),
        "GAME_SHELL should report shell state before the map is marked loaded"
    );

    game_logic.scenario.map_load.map_loaded = true;
    assert!(game_logic.isInShellGame());

    game_logic.start_new_game(GameMode::Skirmish).unwrap();
    assert!(!game_logic.isInShellGame());
}

#[test]
fn exact_model_lookup_rejects_legacy_proxy_meshes() {
    let proxy_pairs = [
        ("PMRocks01b", "PMBoulders_D"),
        ("PTCypress01", "PTXARBVT01"),
        ("PMSwing", "PMBikeRack"),
        ("AVAMPHIB", "AVChinook"),
        ("AVChinook_A2", "AVChinook_A2MSH"),
        ("ABSupplyCT_A2", "ABSupplyCT_A2U"),
        ("AVPaladin", "AVCrusader_A"),
    ];

    for (requested, proxy) in proxy_pairs {
        assert_eq!(
            GameLogic::find_exact_available_model_name(
                requested,
                vec![format!("Art/W3D/{proxy}.W3D")].into_iter(),
            ),
            None,
            "a missing retail model must not be replaced with proxy mesh {proxy}"
        );
    }
}

#[test]
fn get_available_templates_filters_faction_prefixed_templates() {
    let mut game_logic = GameLogic::new();
    game_logic.definitions.templates.clear();
    game_logic.invalidate_build_facility_template_names_cache();

    let mut usa = ThingTemplate::new("USA_Tank");
    usa.add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Vehicle);
    game_logic.definitions.templates.insert(usa.name.clone(), usa);

    let mut china = ThingTemplate::new("China_Tank");
    china
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Vehicle);
    game_logic.definitions.templates.insert(china.name.clone(), china);

    let mut gla = ThingTemplate::new("GLA_Tank");
    gla.add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Vehicle);
    game_logic.definitions.templates.insert(gla.name.clone(), gla);

    let mut shared = ThingTemplate::new("TestScout");
    shared
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Infantry);
    game_logic.definitions.templates.insert(shared.name.clone(), shared);

    let available = game_logic.get_available_templates(Team::USA);
    assert!(available.contains(&"USA_Tank".to_string()));
    assert!(available.contains(&"TestScout".to_string()));
    assert!(!available.contains(&"China_Tank".to_string()));
    assert!(!available.contains(&"GLA_Tank".to_string()));
}
