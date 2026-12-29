//! C++ Player.cpp423–435 / 993–1009 through real prepared-side admission.
use super::*;
use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
use crate::skirmish_config::{apply_skirmish_config, golden_skirmish_config};

fn isolated(name: &str, run: impl FnOnce()) {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), name, run);
}

fn configured(cash: i32) -> GameLogic {
    configured_with(cash, "")
}

fn configured_with(cash: i32, templates: &str) -> GameLogic {
    let mut config = golden_skirmish_config("StartingCashAdmission.map");
    config.rules.starting_cash = cash;
    config.slots[1].slot_index = 3;
    let mut world = crate::skirmish_config::lobby_definition_tests::slot_world_with(templates);
    let config = crate::skirmish_config::lobby_definition_tests::slot_config(&world, &config);
    apply_skirmish_config(&mut world, &config).unwrap();
    world
}

fn rows(name: &str, money: Option<i32>) -> Vec<Dict> {
    let mut civilian = Dict::new();
    civilian.set_ascii_string(key_player_name(), name);
    civilian.set_ascii_string(key_player_faction(), "FactionCivilian");
    civilian.set_unicode_string(key_player_display_name(), "Authored civilian");
    if let Some(money) = money {
        civilian.set_int(key_player_start_money(), money);
    }
    let mut neutral = Dict::new();
    neutral.set_ascii_string(key_player_name(), "");
    neutral.set_ascii_string(key_player_faction(), "FactionCivilian");
    neutral.set_int(key_player_start_money(), 91_000);
    vec![neutral, civilian]
}

fn rows_for(world: &GameLogic, name: &str, money: Option<i32>) -> Vec<Dict> {
    world.with_own_services(|| rows(name, money))
}

fn key_in(world: &GameLogic, name: &str) -> game_engine::common::name_key_generator::NameKeyType {
    world
        .services.world_services
        .common()
        .name_key_namespace
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .name_to_key(name)
}

fn prepare(world: &mut GameLogic, rows: &[Dict]) -> u32 {
    world.with_own_services_mut(|world| {
        world.sync_legacy_sides_list_from_dicts(rows, &[], &[], &[], None);
        world
            .roster.players
            .values()
            .find(|p| p.map_side.map_player_name == rows[1].get_ascii_string(key_player_name()))
            .expect("retained civilian")
            .id
    })
}

// The direct SnapshotBuilder API receives an already map-prepared candidate,
// just as C++ TeamFactory::xfer expects the map's prototype table to exist.
// These are independent authored CKMP inputs, never reconstructed save entries.
fn encoded_fixture_map(path: &std::path::Path, rows: &[Dict]) {
    let mut out = game_engine::common::system::DataChunkOutput::new();
    out.open_data_chunk("HeightMapData", 3);
    for value in [21, 21, 1, 441] {
        out.write_int(value);
    }
    for _ in 0..441 {
        out.write_byte(0);
    }
    out.close_data_chunk();
    out.open_data_chunk("SidesList", 2);
    out.write_int(rows.len() as i32);
    for row in rows {
        out.write_dict(row);
        out.write_int(0); // no authored build list
    }
    out.write_int(0); // source admission supplies actual default singleton teams
    out.close_data_chunk();
    std::fs::write(path, out.into_ckmp_bytes()).unwrap();
}

fn loaded_prototypes(world: &GameLogic) -> Vec<(String, u32)> {
    let mut factory = world.team_factory.lock().unwrap();
    factory
        .prototype_names()
        .into_iter()
        .map(|name| {
            let id = factory.find_team_prototype(&name).unwrap().get_id();
            (name, id)
        })
        .collect()
}

#[test]
fn default_cash_and_reserved_neutral_calibrate_prepared_admission() {
    isolated(
        "default_cash_and_reserved_neutral_calibrate_prepared_admission",
        || {
            let mut world = configured(10_000);
            let input = rows_for(&world, "Civilian", None);
            let id = prepare(&mut world, &input);
            assert_eq!(world.roster.players[&id].resources.supplies, 10_000);
            assert_eq!(world.roster.players[&0].resources.supplies, 10_000);
            assert_eq!(
                world
                    .roster.players
                    .values()
                    .find(|p| p.is_reserved_neutral())
                    .unwrap()
                    .resources
                    .supplies,
                0
            );
        },
    );
}

#[cfg(feature = "game_client")]
#[test]
fn game_info_conversion_preserves_zero_and_unsigned_cash() {
    isolated(
        "game_info_conversion_preserves_zero_and_unsigned_cash",
        || {
            crate::skirmish_config::lobby_definition_tests::admit_slot_definitions();
            let lobby = std::sync::Arc::new(std::sync::Mutex::new(
                game_client::gui::skirmish_setup::SkirmishSetup::default(),
            ));
            for cash in [0, u32::MAX] {
                {
                    let setup_handle = std::sync::Arc::clone(&lobby);

                    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                    setup.set_selected_map(String::new());
                    let info = setup.lobby_mut();
                    info.reset();
                    info.set_map("StartingCashAdmission.map".into());
                    info.set_starting_cash(cash);
                    let slot = info.get_slot_mut(0).unwrap();
                    slot.set_state(game_client::gui::skirmish_setup::SlotState::Player, "Human".into(), 1);
                    slot.set_player_template(-1);
                }
                let config = crate::skirmish_config::config_from_client_skirmish_setup(
                    &lobby.lock().unwrap(),
                    None,
                    &game_engine::common::ini::ini_multiplayer::MultiplayerSettings::new(),
                )
                .unwrap();
                assert_eq!(
                    config.rules.starting_cash as u32, cash,
                    "GameInfo cash is present even when zero"
                );
            }
        },
    );
}

#[test]
fn authored_deposit_emits_money_audio_once_and_neutral_emits_none() {
    isolated(
        "authored_deposit_emits_money_audio_once_and_neutral_emits_none",
        || {
            use crate::game_logic::host_economy_log::{self, HostMoneyAudio, HostMoneyAudioEvent};
            let mut world = configured(12_500);
            world.events.economy_events.take_money_audio();
            let input = rows_for(&world, "Civilian", Some(700));
            let id = prepare(&mut world, &input);
            assert_eq!(
                world.events.economy_events.take_money_audio(),
                vec![HostMoneyAudioEvent {
                    player_id: id,
                    kind: HostMoneyAudio::Deposit
                }]
            );
            let input = rows_for(&world, "Civilian", Some(0));
            prepare(&mut world, &input);
            assert!(world.events.economy_events.take_money_audio().is_empty());
        },
    );
}

#[test]
fn custom_cash_reaches_civilian_and_replay_without_reading_a_wallet() {
    isolated(
        "custom_cash_reaches_civilian_and_replay_without_reading_a_wallet",
        || {
            let mut world = configured(12_500);
            world.roster.players.get_mut(&0).unwrap().resources.supplies = 9;
            let input = rows_for(&world, "Civilian", None);
            let id = prepare(&mut world, &input);
            assert_eq!(
                world.roster.players[&id].resources.supplies, 12_500,
                "configured admission cash"
            );
            let replay = world.replay_observer_player_id().unwrap();
            assert_eq!(world.roster.players[&replay].resources.supplies, 12_500);
            assert_eq!(
                world.roster.players[&0].resources.supplies, 9,
                "participant wallet is not an input"
            );
        },
    );
}

#[test]
fn chunky_map_load_uses_session_cash_for_retained_civilian() {
    isolated(
        "chunky_map_load_uses_session_cash_for_retained_civilian",
        || {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("StartingCashAdmission.map");
            let mut world = configured(12_500);
            world.roster.players.get_mut(&0).unwrap().resources.supplies = 9;
            let map_rows = rows_for(&world, "Civilian", Some(700));
            let mut out = game_engine::common::system::DataChunkOutput::new();
            out.open_data_chunk("HeightMapData", 3);
            for value in [21, 21, 1, 441] {
                out.write_int(value);
            }
            for _ in 0..441 {
                out.write_byte(0);
            }
            out.close_data_chunk();
            out.open_data_chunk("ObjectsList", 3);
            out.open_data_chunk("Object", 3);
            for value in [10.0, 10.0, 0.0, 0.0] {
                out.write_real(value);
            }
            out.write_int(0);
            out.write_ascii_string("CashAdmissionMarker");
            out.close_data_chunk();
            out.close_data_chunk();
            out.open_data_chunk("SidesList", 2);
            out.write_int(2);
            world.with_own_services(|| {
                for dict in &map_rows {
                    out.write_dict(dict);
                    out.write_int(0);
                }
            });
            out.write_int(0);
            out.close_data_chunk();
            std::fs::write(&path, out.into_ckmp_bytes()).unwrap();
            let mut marker = crate::game_logic::ThingTemplate::new("CashAdmissionMarker");
            marker.set_health(10.0);
            world.definitions.templates.insert("CashAdmissionMarker".into(), marker);
            assert!(
                world.load_map(path.to_str().unwrap()),
                "actual CKMP map must load"
            );
            assert!(world.battle.terrain.is_some());
            let civilian = world
                .roster.players
                .values()
                .find(|p| p.map_side.map_player_name == "Civilian")
                .unwrap();
            assert_eq!(
                civilian.resources.supplies, 13_200,
                "loaded map deposits onto session cash"
            );
            assert_eq!(world.roster.players[&0].resources.supplies, 9);
            assert_eq!(
                world
                    .roster.players
                    .values()
                    .find(|p| p.is_reserved_neutral())
                    .unwrap()
                    .resources
                    .supplies,
                0
            );
        },
    );
}

#[test]
fn present_zero_cash_is_not_the_default_cash() {
    isolated("present_zero_cash_is_not_the_default_cash", || {
        let mut world = configured(0);
        let input = rows_for(&world, "Civilian", None);
        let id = prepare(&mut world, &input);
        assert_eq!(
            world.roster.players[&id].resources.supplies, 0,
            "present zero GameInfo cash"
        );
        assert_eq!(world.roster.players[&0].resources.supplies, 0);
        assert_eq!(
            world.roster.players[&world.replay_observer_player_id().unwrap()]
                .resources
                .supplies,
            0
        );
    });
}

#[test]
fn unsigned_cash_and_authored_deposit_wrap_like_cpp_money() {
    isolated(
        "unsigned_cash_and_authored_deposit_wrap_like_cpp_money",
        || {
            let mut world = configured(-1);
            assert_eq!(
                world.roster.players[&0].resources.supplies,
                u32::MAX,
                "GameInfo unsigned bit pattern"
            );
            let input = rows_for(&world, "Civilian", Some(2));
            let id = prepare(&mut world, &input);
            assert_eq!(
                world.roster.players[&id].resources.supplies, 1,
                "unsigned deposit wraps"
            );
        },
    );
}

#[test]
fn authored_negative_money_is_an_unsigned_deposit() {
    isolated("authored_negative_money_is_an_unsigned_deposit", || {
        let mut world = configured(12_500);
        let input = rows_for(&world, "Civilian", Some(-1));
        let id = prepare(&mut world, &input);
        assert_eq!(
            world.roster.players[&id].resources.supplies, 12_499,
            "Int converts before addition"
        );
    });
}

#[test]
fn template_money_precedes_authored_money_and_color() {
    isolated("template_money_precedes_authored_money_and_color", || {
        let mut world = configured_with(
            12_500,
            "PlayerTemplate FactionCivilian\n Side = Civilian\n BaseSide = Civilian\n StartMoney = 4500\n PreferredColor = R:1 G:2 B:3\nEnd\n",
        );
        let mut input = rows_for(&world, "Civilian", Some(2_500));
        input[1].set_int(key_in(&world, "playerColor"), 0x00aa_3311);
        input[1].set_int(key_in(&world, "playerNightColor"), 0x0011_3355);
        let id = prepare(&mut world, &input);
        assert_eq!(
            world.roster.players[&id].resources.supplies, 7_000,
            "template assignment then authored deposit"
        );
        assert_eq!(world.roster.players[&id].color_rgb, (0xaa, 0x33, 0x11));
        assert_eq!(world.roster.players[&id].color_night_rgb, (0x11, 0x33, 0x55));
    });
}

#[test]
fn same_name_map_initialization_does_not_reuse_spent_cash_or_overrides() {
    isolated(
        "same_name_map_initialization_does_not_reuse_spent_cash_or_overrides",
        || {
            let mut world = configured(12_500);
            let input = rows_for(&world, "Civilian", Some(700));
            let id = prepare(&mut world, &input);
            let neutral = world
                .roster.players
                .values()
                .find(|p| p.is_reserved_neutral())
                .unwrap()
                .id;
            world.roster.players.get_mut(&neutral).unwrap().resources.supplies = 123;
            world.roster.players.get_mut(&id).unwrap().resources.supplies = 2;
            world.roster.players.get_mut(&id).unwrap().color_rgb = (9, 8, 7);
            world
                .roster.players
                .get_mut(&id)
                .unwrap()
                .set_map_relationship(0, game_engine::common::game_common::Relationship::Enemies);
            assert_eq!(prepare(&mut world, &input), id, "identity stays stable");
            assert_eq!(
                world.roster.players[&id].resources.supplies, 13_200,
                "new map init uses admission cash again"
            );
            assert_ne!(world.roster.players[&id].color_rgb, (9, 8, 7));
            assert_eq!(world.roster.players[&id].map_relationship(0), None);
            assert_eq!(
                world.roster.players[&neutral].resources.supplies, 0,
                "neutral init(NULL) resets at new-map admission"
            );
        },
    );
}

#[test]
fn relationship_admission_does_not_deposit_authored_money_twice() {
    isolated(
        "relationship_admission_does_not_deposit_authored_money_twice",
        || {
            let mut world = configured(12_500);
            let input = rows_for(&world, "Civilian", Some(700));
            world.with_own_services_mut(|world| {
                world.apply_host_players_from_side_dicts(&input, true, None);
            });
            let id = world
                .roster.players
                .values()
                .find(|p| p.map_side.map_player_name == "Civilian")
                .unwrap()
                .id;
            assert_eq!(
                world.roster.players[&id].resources.supplies, 13_200,
                "one deposit in initFromDict"
            );
        },
    );
}

#[test]
fn two_worlds_with_same_ids_keep_cash_across_foreign_reset_and_clone() {
    isolated(
        "two_worlds_with_same_ids_keep_cash_across_foreign_reset_and_clone",
        || {
            let mut first = configured(12_500);
            let input = rows_for(&first, "Civilian", None);
            let a = prepare(&mut first, &input);
            let mut second = configured(0);
            let input = rows_for(&second, "Civilian", None);
            let b = prepare(&mut second, &input);
            assert_eq!(a, b);
            second.reset();
            drop(second);
            first.roster.players.get_mut(&a).unwrap().resources.supplies = 7;
            let query = first.roster.players[&a].clone();
            assert_eq!(
                query.resources.supplies, 7,
                "query clone must not reinitialize"
            );
            first.add_player(query);
            let input = rows_for(&first, "NextCivilian", None);
            let id = prepare(&mut first, &input);
            assert_eq!(
                first.roster.players[&id].resources.supplies, 12_500,
                "foreign reset cannot change initial cash"
            );
            first.reset();
            first.rules.match_rules.game_mode = GameMode::Skirmish;
            first.add_player(Player::new(0, Team::USA, "Bootstrap", true));
            let input = rows_for(&first, "AfterReset", None);
            let id = prepare(&mut first, &input);
            assert_eq!(
                first.roster.players[&id].resources.supplies, 10_000,
                "own reset clears config cash"
            );
        },
    );
}

#[test]
fn encoded_restore_keeps_spent_balances_and_initial_cash_separately() {
    isolated(
        "encoded_restore_keeps_spent_balances_and_initial_cash_separately",
        || {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("StartingCashAdmission.map");
            let mut source = configured(12_500);
            let input = rows_for(&source, "Civilian", Some(700));
            source.with_own_services(|| encoded_fixture_map(&path, &input));
            assert!(
                source.load_map(path.to_str().unwrap()),
                "actual source map foundation"
            );
            let id = source
                .roster.players
                .values()
                .find(|player| player.map_side.map_player_name == "Civilian")
                .unwrap()
                .id;
            let prototypes = loaded_prototypes(&source);
            assert!(!prototypes.is_empty(), "real prepared map prototypes");
            source.roster.players.get_mut(&id).unwrap().resources.supplies = 2;
            source.roster.players.get_mut(&0).unwrap().resources.supplies = 3;
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            let bytes = generals_save::codec::encode(&snapshot).unwrap();
            let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
            let mut restored = configured(0);
            assert!(
                restored.load_map(path.to_str().unwrap()),
                "actual receiving map foundation"
            );
            assert_eq!(
                loaded_prototypes(&restored),
                prototypes,
                "same authored map order and IDs before Xfer"
            );
            builder
                .restore_from_snapshot(&decoded, &mut restored)
                .unwrap();
            assert_eq!(
                restored.roster.players[&id].resources.supplies, 2,
                "restore does not rerun deposits"
            );
            assert_eq!(restored.roster.players[&0].resources.supplies, 3);
            let input = rows_for(&restored, "NextCivilian", None);
            let next = prepare(&mut restored, &input);
            assert_eq!(
                restored.roster.players[&next].resources.supplies, 12_500,
                "saved admission input survives spent wallets"
            );
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "build original C++ cash component with scripts/run_cpp_player_cash.py"]
fn prepared_cash_matches_executed_original_cpp_component() {
    // The explicit parity runner launches this exact ignored test in its own
    // process with the freshly executed C++ output. No fixture mutex is needed.
    let path = std::env::var("GENERALS_CPP_PLAYER_CASH_ORACLE")
        .expect("executed original C++ oracle path is required");
    let cases = std::fs::read_to_string(path).unwrap();
    let mut world = configured(10_000);
    let mut count = 0;
    for line in cases.lines() {
        let fields: Vec<_> = line.split(',').collect();
        assert_eq!(fields.len(), 7, "original component record");
        let cash: u32 = fields[0].parse().unwrap();
        let template_cash: u32 = fields[1].parse().unwrap();
        let deposit: i32 = fields[2].parse().unwrap();
        let expected: u32 = fields[3].parse().unwrap();
        let mut config = golden_skirmish_config("StartingCashAdmission.map");
        config.rules.starting_cash = cash as i32;
        apply_skirmish_config(&mut world, &config).unwrap();
        let mut ini = game_engine::common::ini::INI::new();
        ini.with_inline_source(&format!("PlayerTemplate FactionCivilian\n Side = Civilian\n BaseSide = Civilian\n StartMoney = {template_cash}\nEnd\n"), |ini| ini.parse_current_file()).unwrap();
        let input = rows_for(&world, "Civilian", Some(deposit));
        let id = prepare(&mut world, &input);
        assert_eq!(
            world.roster.players[&id].resources.supplies, expected,
            "executed C++ cash input {line}"
        );
        count += 1;
    }
    assert_eq!(count, 6, "all original execution cases must be compared");
    // The remaining columns observe CPP audio/Academy adapters. Owner/ordinal
    // delivery and income timing have their own open Beads, not parity credit.
}
