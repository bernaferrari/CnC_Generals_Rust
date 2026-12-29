//! Actual map preparation boundary: C++ SidesList467 / PlayerList110–121.
use super::*;
use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
use crate::skirmish_config::{apply_skirmish_config, golden_skirmish_config};

fn isolated(name: &str, run: impl FnOnce()) {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), name, run);
}

fn configured() -> GameLogic {
    let mut config = golden_skirmish_config("PreparedSideAdmission.map");
    config.slots[1].slot_index = 3;
    let mut world = crate::skirmish_config::lobby_definition_tests::slot_world();
    let config = crate::skirmish_config::lobby_definition_tests::slot_config(&world, &config);
    apply_skirmish_config(&mut world, &config).unwrap();
    world
}

fn map_rows(named: &str, include_neutral: bool) -> (Vec<Dict>, Vec<ScriptList>) {
    let mut civilian = Dict::new();
    civilian.set_ascii_string(key_player_name(), named);
    civilian.set_ascii_string(key_player_faction(), "FactionCivilian");
    civilian.set_unicode_string(key_player_display_name(), "ReplayObserver");
    let mut faction = Dict::new();
    faction.set_ascii_string(key_player_name(), "MapFactionSource");
    faction.set_ascii_string(key_player_faction(), "FactionGLA");
    let mut script = ScriptList::new();
    script.append_script(Box::new(generals_sim::scripting::program::Script::new()));
    let mut rows = vec![civilian, faction];
    let mut scripts = vec![ScriptList::new(), script];
    if include_neutral {
        let mut neutral = Dict::new();
        neutral.set_ascii_string(key_player_name(), "");
        neutral.set_ascii_string(key_player_faction(), "FactionCivilian");
        neutral.set_bool(key_player_is_human(), true);
        neutral.set_int(key_player_start_money(), 91_000);
        rows.insert(0, neutral);
        scripts.insert(0, ScriptList::new());
    }
    (rows, scripts)
}

fn prepare(world: &mut GameLogic, name: &str, include_neutral: bool) -> Vec<Dict> {
    world.with_own_services_mut(|world| {
        let (rows, scripts) = map_rows(name, include_neutral);
        let source_index = if include_neutral { 2 } else { 1 };
        let builds = [super::script_loader::SideBuildEntry {
            building_name: "SourceBase".into(),
            template: "GLACommandCenter".into(),
            position: generals_sim::scripting::program::Coord3D::new(40.0, 70.0, 0.0),
            angle: 0.75,
            initially_built: true,
            num_rebuilds: 2,
            side_index: source_index,
            script_name: Some("BuildSource".into()),
            health: Some(80),
            whiner: Some(false),
            unsellable: Some(true),
            repairable: Some(true),
        }];
        world.sync_legacy_sides_list_from_dicts(&rows, &[], &builds, &scripts, None)
    })
}

// The direct snapshot API receives an already-loaded map foundation, exactly
// as the production stage admits saved initial slots then loads map definitions.
fn prepare_restore_foundation(world: &mut GameLogic) {
    world.with_own_services_mut(|world| {
        let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
        world.install_owned_script_engine(engine);
    });
    let definitions = prepare(world, "PlyrCivilian", false);
    assert!(world.with_own_services_mut(|world| {
        world.sync_legacy_team_factory_from_team_dicts(&definitions)
    }));
}

fn retained(world: &GameLogic, name: &str) -> u32 {
    world
        .roster.players
        .values()
        .find(|p| p.map_side.map_player_name == name)
        .unwrap_or_else(|| panic!("missing retained owner {name}"))
        .id
}

fn prepared_row_names(world: &GameLogic) -> Vec<String> {
    world.with_own_services(|| {
        (0..world.prepared_map_sides().get_num_sides())
            .map(|i| {
                world
                    .prepared_map_sides()
                    .get_side_info(i)
                    .unwrap()
                    .get_dict()
                    .get_ascii_string(key_player_name())
            })
            .collect()
    })
}

#[test]
fn skirmish_scripts_use_receiving_team_prototypes_and_draw_in_slot_order() {
    use game_engine::common::random_value::SessionRandom;
    use gamelogic::scripting::engine::ScriptEngine;
    use generals_sim::team::TeamPrototype;
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script,
    };

    let mut owner = configured();
    let peer = configured();
    prepare(&mut owner, "PlyrCivilian", false);
    for (world, limits) in [(&owner, [1, 3]), (&peer, [3, 1])] {
        let mut factory = world.team_factory.lock().unwrap();
        for (name, limit) in ["Alpha", "Beta"].into_iter().zip(limits) {
            let mut prototype = TeamPrototype::new(name.into());
            prototype.set_max_instances(limit);
            factory.replace_team_prototype(prototype);
        }
    }
    // A legacy adapter can carry another factory. Native admission takes its
    // prototype facts from the receiving world while retaining the interpreter.
    owner.install_owned_script_engine(
        ScriptEngine::new_with_services(&peer.services.world_services).unwrap(),
    );

    owner.with_own_services_mut(|owner| {
        for (side, name) in [("player3", "DelayedThird"), ("player0", "DelayedFirst")] {
            let mut condition = Condition::new(ConditionType::ConditionTrue);
            for team in ["Alpha", "Beta"] {
                condition
                    .add_parameter(Parameter::with_string(ParameterType::Team, team.into()))
                    .unwrap();
            }
            let mut branch = OrCondition::new();
            branch.first_and = Some(Box::new(condition));
            let mut script = Script::new();
            script.script_name = name.into();
            script.delay_evaluation_seconds = 2;
            script.condition = Some(Box::new(branch));
            let mut list = ScriptList::new();
            list.append_script(Box::new(script));
            let sides = &mut owner.definitions.player_setup.prepared_map_sides;
            let row = sides.find_side_info(side, key_player_name).unwrap();
            sides
                .get_side_info_mut(row)
                .unwrap()
                .set_script_list(Some(Box::new(list)));
        }
    });

    owner.timing.logic_random.seed_random(81);
    peer.timing.logic_random.seed_random(19);
    let expected = SessionRandom::from_state(owner.timing.logic_random.snapshot());
    let peer_before = peer.timing.logic_random.seed_words();
    owner.with_own_services_mut(|owner| owner.install_skirmish_side_scripts());

    for (slot, name) in [(0, "DelayedFirst"), (3, "DelayedThird")] {
        let installed = owner
            .script_interpreter()
            .unwrap()
            .sides()
            .find_script(name, false, Script::clone)
            .unwrap();
        assert_eq!(installed.condition_team_name, "Beta");
        assert_eq!(
            installed.frame_to_evaluate_at,
            expected.next_int(0, 60) as u32
        );
        assert_eq!(
            owner.scenario.scripting.loaded_script_lists[slot]
                .get_script()
                .unwrap()
                .script_name,
            name
        );
        assert!(
            peer.script_interpreter()
                .unwrap()
                .sides()
                .find_script(name, false, Script::clone)
                .is_none()
        );
    }
    assert_eq!(owner.timing.logic_random.seed_words(), expected.seed_words());
    assert_eq!(peer.timing.logic_random.seed_words(), peer_before);
}

#[test]
fn prepared_map_adapter_calibration_preserves_source_order_and_scripts() {
    isolated(
        "prepared_map_adapter_calibration_preserves_source_order_and_scripts",
        || {
            let mut world = configured();
            prepare(&mut world, "PlyrCivilian", false);
            world.with_own_services(|| {
                let sides = world.prepared_map_sides();
                let names: Vec<_> = (0..sides.get_num_sides())
                    .map(|i| {
                        sides
                            .get_side_info(i)
                            .unwrap()
                            .get_dict()
                            .get_ascii_string(key_player_name())
                    })
                    .collect();
                assert_eq!(
                    names,
                    ["PlyrCivilian", "player0", "player3", "ReplayObserver", ""],
                    "missing neutral is appended, never normalized to row zero"
                );
                assert!(
                    sides
                        .find_side_info(
                            "MapFactionSource",
                            game_engine::common::well_known_keys::key_player_name
                        )
                        .is_none()
                );
                let source = sides
                    .find_skirmish_side_info(
                        "MapFactionSource",
                        game_engine::common::well_known_keys::key_player_name,
                    )
                    .unwrap();
                assert!(
                    sides
                        .get_skirmish_side_info(source)
                        .unwrap()
                        .get_script_list()
                        .unwrap()
                        .get_script()
                        .is_some()
                );
                let build = sides
                    .get_skirmish_side_info(source)
                    .unwrap()
                    .get_build_list()
                    .unwrap();
                assert_eq!(build.get_template_name().as_str(), "GLACommandCenter");
                assert_eq!(build.get_angle(), 0.75);
                assert_eq!(build.get_script().as_str(), "BuildSource");
            });
            assert_eq!(world.roster.players[&3].map_side.map_player_name, "player3");
        },
    );
}

#[test]
fn prepared_skirmish_admits_retained_owners_without_raw_side_overwrite() {
    isolated(
        "prepared_skirmish_admits_retained_owners_without_raw_side_overwrite",
        || {
            let mut world = configured();
            prepare(&mut world, "PlyrCivilian", true);
            assert_eq!(
                world.roster.players.len(),
                5,
                "final prepared rows admit both retained owners"
            );
            assert_eq!(world.roster.players[&0].map_side.map_player_name, "player0");
            assert_eq!(world.roster.players[&3].map_side.map_player_name, "player3");
            assert!(
                !world
                    .roster.players
                    .values()
                    .any(|p| p.map_side.map_player_name == "MapFactionSource")
            );
            let neutral = retained(&world, "");
            let named = retained(&world, "PlyrCivilian");
            assert_ne!(neutral, named);
            assert!(world.roster.players[&neutral].is_reserved_neutral());
            assert_eq!(world.roster.players[&neutral].resources.supplies, 0);
            assert!(!world.roster.players[&neutral].is_human);
            assert_eq!(world.roster.players[&named].resources.supplies, 10_000);
            assert_eq!(world.roster.players[&named].name, "ReplayObserver");
            assert_ne!(world.replay_observer_player_id(), Some(named));
            prepare(&mut world, "PlyrCivilian", true);
            assert_eq!(
                world.roster.players.len(),
                5,
                "same admitted rows do not allocate again"
            );
            assert_eq!(retained(&world, "PlyrCivilian"), named);
        },
    );
}

#[test]
fn busy_compatibility_adapter_cannot_skip_host_admission() {
    isolated(
        "busy_compatibility_adapter_cannot_skip_host_admission",
        || {
            let mut world = configured();
            let services = gamelogic::system::engine_stores::active_services();
            let adapter = services.sides();
            let mut foreign = adapter.write().unwrap();
            foreign.reset();
            let mut marker = Dict::new();
            marker.set_ascii_string(key_player_name(), "ForeignOwner");
            foreign.add_side(&marker);
            prepare(&mut world, "PlyrCivilian", false);
            assert_eq!(
                world.roster.players.len(),
                5,
                "host admission precedes compatibility publication"
            );
            assert!(
                foreign
                    .find_side_info(
                        "ForeignOwner",
                        game_engine::common::well_known_keys::key_player_name
                    )
                    .is_some()
            );
            assert!(
                foreign
                    .find_side_info(
                        "PlyrCivilian",
                        game_engine::common::well_known_keys::key_player_name
                    )
                    .is_none()
            );
            assert!(world.roster.players[&retained(&world, "")].is_reserved_neutral());
        },
    );
}

#[test]
fn prepared_owners_survive_foreign_same_id_world_reset_and_query_clone() {
    isolated(
        "prepared_owners_survive_foreign_same_id_world_reset_and_query_clone",
        || {
            let mut first = configured();
            prepare(&mut first, "FirstCivilian", false);
            let owner = retained(&first, "FirstCivilian");
            let mut second = configured();
            prepare(&mut second, "SecondCivilian", false);
            assert_eq!(retained(&second, "SecondCivilian"), owner);
            second.roster.players.get_mut(&owner).unwrap().name = "Foreign mutation".into();
            second.reset();
            drop(second);
            assert_eq!(first.roster.players[&owner].name, "ReplayObserver");
            let clone = first.roster.players[&owner].clone();
            first.add_player(clone);
            prepare(&mut first, "FirstCivilian", false);
            assert_eq!(retained(&first, "FirstCivilian"), owner);
            assert_eq!(first.roster.players.len(), 5);
            first.reset();
            assert!(
                !first
                    .roster.players
                    .values()
                    .any(|p| p.map_side.map_player_name == "FirstCivilian")
            );
        },
    );
}

#[test]
fn prepared_admission_roles_survive_encoded_snapshot_restore() {
    isolated(
        "prepared_admission_roles_survive_encoded_snapshot_restore",
        || {
            let mut source = configured();
            prepare_restore_foundation(&mut source);
            let civilian = retained(&source, "PlyrCivilian");
            let neutral = retained(&source, "");
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            let bytes = generals_save::codec::encode(&snapshot).unwrap();
            let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
            let mut foreign = configured();
            prepare(&mut foreign, "ForeignCivilian", true);
            foreign.reset();
            let mut restored = crate::skirmish_config::lobby_definition_tests::slot_world();
            restored
                .start_new_game_for_restore(GameMode::Skirmish)
                .unwrap();
            crate::save_load::snapshot::initial_skirmish::read_for_restore(&decoded, None)
                .unwrap()
                .expect("resolved initial admission")
                .admit(&mut restored)
                .unwrap();
            prepare_restore_foundation(&mut restored);
            builder
                .restore_from_snapshot(&decoded, &mut restored)
                .unwrap();
            assert_eq!(retained(&restored, "PlyrCivilian"), civilian);
            assert!(restored.roster.players[&neutral].is_reserved_neutral());
            assert_eq!(restored.roster.players[&0].map_side.map_player_name, "player0");
            prepare(&mut restored, "PlyrCivilian", false);
            assert_eq!(restored.roster.players.len(), 5);
            assert_eq!(retained(&restored, "PlyrCivilian"), civilian);
        },
    );
}

#[test]
fn empty_map_bootstrap_is_not_mistaken_for_an_admitted_lobby() {
    isolated(
        "empty_map_bootstrap_is_not_mistaken_for_an_admitted_lobby",
        || {
            crate::skirmish_config::lobby_definition_tests::admit_slot_definitions();
            let mut world = GameLogic::new();
            world.rules.match_rules.game_mode = GameMode::Skirmish;
            prepare(&mut world, "PlyrCivilian", false);
            assert!(
                world.roster.players.is_empty(),
                "empty bootstrap must reach its later map-player admission"
            );
            world.rules.match_rules.game_mode = GameMode::SinglePlayer;
            prepare(&mut world, "PlyrCivilian", false);
            assert!(
                world.roster.players.is_empty(),
                "campaign bootstrap must reach its later map-player admission"
            );
        },
    );
}

#[test]
fn retry_with_different_map_retires_previous_authored_owners() {
    isolated(
        "retry_with_different_map_retires_previous_authored_owners",
        || {
            let mut world = configured();
            // Seed through the existing dictionary admission boundary so OLD also
            // owns the first map. The control must detect retirement itself.
            let rows = world.with_own_services(|| map_rows("FirstCivilian", true).0);
            world.with_own_services_mut(|world| {
                world.apply_host_players_from_side_dicts(&rows, false, None);
            });
            prepare(&mut world, "FirstCivilian", false);
            let previous = retained(&world, "FirstCivilian");
            world.roster.players.get_mut(&0).unwrap().set_map_relationship(
                previous,
                game_engine::common::game_common::Relationship::Enemies,
            );
            let lobby_team_id = world.roster.players[&0].default_team_id.unwrap();
            let lobby_team = world
                .team_factory
                .lock()
                .unwrap()
                .instances()
                .find_by_id(lobby_team_id)
                .unwrap();
            lobby_team
                .write()
                .unwrap()
                .set_override_player_relationship(
                    previous as i32,
                    game_engine::common::game_common::Relationship::Enemies,
                );
            prepare(&mut world, "SecondCivilian", true);
            assert_eq!(
                world.roster.players.len(),
                5,
                "a new map does not retain prior authored owners"
            );
            assert!(
                !world
                    .roster.players
                    .values()
                    .any(|p| p.map_side.map_player_name == "FirstCivilian"),
                "new map roster must not include FirstCivilian"
            );
            assert_eq!(
                retained(&world, "SecondCivilian"),
                previous,
                "fixture exercises retired identity reuse"
            );

            assert_eq!(
                world.roster.players[&0].map_relationship(previous),
                None,
                "retired map relationship does not attach to reused identity"
            );
            assert_eq!(
                lobby_team
                    .read()
                    .unwrap()
                    .override_relationship_with_player(previous as i32),
                None,
                "retired team override does not attach to reused identity"
            );
            world.with_own_services(|| {
                let sides = world.prepared_map_sides();
                assert!(
                    sides
                        .find_side_info(
                            "FirstCivilian",
                            game_engine::common::well_known_keys::key_player_name
                        )
                        .is_none(),
                    "old map owner must not be emitted as a lobby slot"
                );
                assert!(
                    sides
                        .find_team_info(
                            "teamFirstCivilian",
                            game_engine::common::well_known_keys::key_team_name
                        )
                        .is_none()
                );
                assert!(
                    sides
                        .find_side_info(
                            "SecondCivilian",
                            game_engine::common::well_known_keys::key_player_name
                        )
                        .is_some()
                );
            });
            assert_eq!(world.roster.players[&3].map_side.map_player_name, "player3");
        },
    );
}

#[test]
fn receiving_prepared_sides_survive_peer_reset_restore_and_busy_global_adapter() {
    isolated(
        "receiving_prepared_sides_survive_peer_reset_restore_and_busy_global_adapter",
        || {
            crate::skirmish_config::lobby_definition_tests::admit_slot_definitions();
            let services = gamelogic::system::engine_stores::active_services();
            let adapter = services.sides();
            let mut foreign = adapter.write().unwrap();
            foreign.reset();
            let mut marker = Dict::new();
            marker.set_ascii_string(key_player_name(), "UnrelatedGlobalSide");
            foreign.add_side(&marker);
            let mut inert = GameLogic::new();
            assert_eq!(inert.prepared_map_sides().get_num_sides(), 0);
            inert.reset();
            assert!(
                foreign
                    .find_side_info(
                        "UnrelatedGlobalSide",
                        game_engine::common::well_known_keys::key_player_name
                    )
                    .is_some()
            );

            let mut receiving = configured();
            prepare_restore_foundation(&mut receiving);
            let original_rows = prepared_row_names(&receiving);
            assert_eq!(
                original_rows,
                ["PlyrCivilian", "player0", "player3", "ReplayObserver", ""],
                "receiving world must retain actual prepared source rows"
            );
            let owner = retained(&receiving, "PlyrCivilian");
            let mut peer = configured();
            prepare(&mut peer, "PeerCivilian", false);
            assert_eq!(retained(&peer, "PeerCivilian"), owner);
            peer.reset();
            assert_eq!(peer.prepared_map_sides().get_num_sides(), 0);
            drop(peer);
            assert_eq!(prepared_row_names(&receiving), original_rows);
            assert!(
                foreign
                    .find_side_info(
                        "PlyrCivilian",
                        game_engine::common::well_known_keys::key_player_name
                    )
                    .is_none()
            );
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&receiving).unwrap();
            let encoded = generals_save::codec::encode(&snapshot).unwrap();
            let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
            let mut restored = crate::skirmish_config::lobby_definition_tests::slot_world();
            restored
                .start_new_game_for_restore(GameMode::Skirmish)
                .unwrap();
            crate::save_load::snapshot::initial_skirmish::read_for_restore(&decoded, None)
                .unwrap()
                .expect("resolved initial admission")
                .admit(&mut restored)
                .unwrap();
            prepare_restore_foundation(&mut restored);
            builder
                .restore_from_snapshot(&decoded, &mut restored)
                .unwrap();
            assert_eq!(retained(&restored, "PlyrCivilian"), owner);
            assert_eq!(prepared_row_names(&restored), original_rows);
            restored.reset();
            assert_eq!(restored.prepared_map_sides().get_num_sides(), 0);
            assert!(
                foreign
                    .find_side_info(
                        "UnrelatedGlobalSide",
                        game_engine::common::well_known_keys::key_player_name
                    )
                    .is_some()
            );
            assert_eq!(foreign.get_num_sides(), 1);
        },
    );
}
