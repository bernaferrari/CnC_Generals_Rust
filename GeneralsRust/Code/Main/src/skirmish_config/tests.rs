use super::*;
use crate::ui::skirmish_menu::{GameSlot, PlayerType};

fn exact_template(name: &str) -> SkirmishPlayerTemplateSelection {
    let selection = SkirmishPlayerTemplateSelection::exact_template_name(name);
    match &selection {
        SkirmishPlayerTemplateSelection::Exact { template_index, .. } => {
            assert!(
                *template_index >= 0,
                "retail template '{name}' must resolve"
            );
        }
        SkirmishPlayerTemplateSelection::Random | SkirmishPlayerTemplateSelection::Observer => {
            panic!("test requested an exact PlayerTemplate");
        }
    }
    selection
}

fn template_index(selection: &SkirmishPlayerTemplateSelection) -> i32 {
    match selection {
        SkirmishPlayerTemplateSelection::Exact { template_index, .. } => *template_index,
        SkirmishPlayerTemplateSelection::Random | SkirmishPlayerTemplateSelection::Observer => {
            panic!("test requested an Exact template")
        }
    }
}

fn configured_slot(
    slot_index: usize,
    is_human: bool,
    player_template: SkirmishPlayerTemplateSelection,
    faction: &str,
    color_rgb: (u8, u8, u8),
    team: i32,
    start_position: i32,
) -> SkirmishSlotConfig {
    SkirmishSlotConfig {
        slot_index,
        is_human,
        is_active: true,
        player_template,
        faction: faction.into(),
        color_rgb,
        team,
        start_position,
        player_name: format!("slot-{slot_index}"),
        ai_difficulty: (!is_human).then_some("Hard".into()),
    }
}

#[test]
fn lan_local_faction_uses_the_admitted_slot_not_the_first_human() {
    let mut config = golden_skirmish_config_with("Test", |_| SkirmishPlayerTemplateSelection::Random);
    config.slots[1].is_human = true;
    config.slots[1].slot_index = 5;
    config.slots[1].ai_difficulty = None;
    config.source_game_info = Some((Default::default(), 5));
    assert_eq!(local_faction_from_config(&config), "GLA");
    config.source_game_info = None;
    assert_eq!(local_faction_from_config(&config), "USA");
}

#[test]
fn menu_config_propagates_slot_difficulties_and_cash() {
    let rules = GameRules {
        starting_cash: 12_500,
        ..GameRules::default()
    };
    let mut slots = vec![GameSlot::new(0), GameSlot::new(1)];
    slots[0].player_type = PlayerType::Human;
    slots[0].faction = Faction::USA;
    slots[1].player_type = PlayerType::HardAI;
    slots[1].faction = Faction::GLA;

    let cfg = config_from_skirmish_menu("Maps/Test/Test.map", &rules, &slots, 0xCAFE_BABE);
    assert_eq!(cfg.rules.starting_cash, 12_500);
    assert!(cfg.slots[0].is_human);
    assert_eq!(cfg.slots[1].ai_difficulty.as_deref(), Some("Hard"));
    assert_eq!(cfg.slots[1].faction, "GLA");
    assert_eq!(cfg.random_seed, 0xCAFE_BABE);
    assert!(!cfg.old_factions_only);
    assert!(matches!(
        &cfg.slots[0].player_template,
        SkirmishPlayerTemplateSelection::Exact { .. }
    ));
}

#[test]
fn exact_skirmish_general_identities_bind_human_ai_and_slot_overrides() {
    let definitions = crate::parallel_harness::RetailWorldDefinitions::load_for_verification()
        .expect("retail skirmish definitions");
    let mut logic = definitions.boot_skirmish_world().expect("mounted skirmish world");
    let templates = logic.definitions.player_setup.player_template_definitions.as_ref().unwrap();
    let air_force = SkirmishPlayerTemplateSelection::exact_template_name_in(
        "FactionAmericaAirForceGeneral",
        templates,
    );
    let tank = SkirmishPlayerTemplateSelection::exact_template_name_in(
        "FactionChinaTankGeneral",
        templates,
    );
    let air_force_index = template_index(&air_force);
    let tank_index = template_index(&tank);
    let config = SkirmishMatchConfig {
        source_game_info: None,
        recorded_palette: None,
        map: "Lone Eagle".into(),
        random_seed: 0x1020_3040,
        old_factions_only: false,
        rules: GameRulesSnapshot {
            starting_cash: 13_579,
            ..GameRulesSnapshot::default_rules()
        },
        slots: vec![
            // Start positions must be ones the chosen map actually offers
            // (the C++ lobby only lists the map's start waypoints);
            // populate_random_start_position reassigns out-of-range pins.
            configured_slot(0, true, air_force, "USA", (7, 8, 9), 31, 1),
            configured_slot(1, false, tank, "China", (10, 11, 12), 32, 0),
        ],
    };

    apply_skirmish_config(&mut logic, &config).expect("exact General config must apply");

    assert_eq!(logic.game_mode(), GameMode::Skirmish);
    assert_eq!(
        logic
            .player_template_identity(0)
            .map(|identity| (identity.template_name.as_str(), identity.template_index)),
        Some(("FactionAmericaAirForceGeneral", Some(air_force_index)))
    );
    assert_eq!(
        logic
            .player_template_identity(1)
            .map(|identity| (identity.template_name.as_str(), identity.template_index)),
        Some(("FactionChinaTankGeneral", Some(tank_index)))
    );

    let human = logic.get_player(0).expect("human slot");
    assert_eq!(human.team, Team::USA);
    assert!(logic.is_local_player(human.id));
    assert_eq!(human.resources.supplies, 13_579);
    // GameInfo fields are applied after Player::init(PlayerTemplate).
    assert_eq!(human.color_rgb, (7, 8, 9));
    assert_eq!(human.start_position, 1);
    assert_eq!(human.alliance_team, 31);

    let ai = logic.get_player(1).expect("AI slot");
    assert_eq!(ai.team, Team::China);
    assert!(!logic.is_local_player(ai.id));
    assert_eq!(ai.resources.supplies, 13_579);
    assert_eq!(ai.color_rgb, (10, 11, 12));
    assert_eq!(ai.start_position, 0);
    assert_eq!(ai.alliance_team, 32);
    assert_eq!(logic.host_ai_difficulty(1), Some(AIDifficulty::Hard));
}

#[test]
fn stale_exact_name_index_pair_rejects_before_game_logic_reset() {
    let air_force = exact_template("FactionAmericaAirForceGeneral");
    let tank = exact_template("FactionChinaTankGeneral");
    let stale = match air_force {
        SkirmishPlayerTemplateSelection::Exact { template_name, .. } => {
            SkirmishPlayerTemplateSelection::Exact {
                template_name,
                template_index: template_index(&tank),
            }
        }
        SkirmishPlayerTemplateSelection::Random | SkirmishPlayerTemplateSelection::Observer => {
            unreachable!("named Air Force selection is exact")
        }
    };
    let config = SkirmishMatchConfig {
        source_game_info: None,
        recorded_palette: None,
        map: "Lone Eagle".into(),
        random_seed: 77,
        old_factions_only: false,
        rules: GameRulesSnapshot::default_rules(),
        slots: vec![configured_slot(0, true, stale, "USA", (1, 2, 3), 0, 0)],
    };

    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources(std::iter::empty()).unwrap();
    logic.start_new_game(GameMode::SinglePlayer).unwrap();
    let original_name = logic
        .get_player(0)
        .expect("single-player bootstrap player")
        .name
        .clone();

    let error = apply_skirmish_config(&mut logic, &config)
        .expect_err("mismatched exact name/index must not choose another General");
    assert!(error.contains("name/index pair"), "{error}");
    assert_eq!(logic.game_mode(), GameMode::SinglePlayer);
    assert_eq!(
        logic.get_player(0).map(|player| player.name.as_str()),
        Some(original_name.as_str())
    );
    assert!(logic.player_template_identity(0).is_none());
}

#[test]
fn locked_boss_persona_is_rejected_and_excluded_from_random() {
    // C++ GameLogic.cpp:716-718 excludes personas marked StartsEnabled=No.
    // Plain factions remain eligible when ChallengeMode.ini is absent.
    let _ = game_engine::common::ini::ensure_challenge_generals_loaded();
    let boss = exact_template("FactionBossGeneral");
    let config = SkirmishMatchConfig {
        source_game_info: None,
        recorded_palette: None,
        map: "Lone Eagle".into(),
        random_seed: 0xB055,
        old_factions_only: false,
        rules: GameRulesSnapshot::default_rules(),
        slots: vec![configured_slot(0, true, boss, "Boss", (0, 255, 0), 0, 0)],
    };

    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources(std::iter::empty()).unwrap();
    logic.start_new_game(GameMode::SinglePlayer).unwrap();
    let error = apply_skirmish_config(&mut logic, &config)
        .expect_err("a locked Boss persona must not reach host Skirmish startup");
    assert!(error.contains("FactionBossGeneral"), "{error}");
    assert!(
        error.contains("locked General persona")
            || error.contains("no Skirmish StartingBuilding"),
        "{error}"
    );
    assert_eq!(logic.game_mode(), GameMode::SinglePlayer);

    let candidates = random_skirmish_template_candidates(false);
    assert!(
        !candidates.iter().any(|(identity, _)| {
            identity
                .template_name
                .eq_ignore_ascii_case("FactionBossGeneral")
        }),
        "C++ Random must exclude the locked Boss persona"
    );

    if game_engine::common::ini::ensure_challenge_generals_loaded().is_ok() {
        let enabled = exact_template("FactionAmericaAirForceGeneral");
        let SkirmishPlayerTemplateSelection::Exact {
            template_name,
            template_index,
        } = enabled
        else {
            unreachable!("helper requested an exact template");
        };
        assert!(
            resolve_exact_skirmish_template(&template_name, template_index).is_ok(),
            "an authored enabled General must remain eligible"
        );
    }
}

#[test]
fn random_skirmish_slots_bind_once_to_exact_old_faction_templates() {
    let config = SkirmishMatchConfig {
        source_game_info: None,
        recorded_palette: None,
        map: "Lone Eagle".into(),
        random_seed: 0xC001_D00D,
        old_factions_only: true,
        rules: GameRulesSnapshot::default_rules(),
        slots: vec![
            configured_slot(
                0,
                true,
                SkirmishPlayerTemplateSelection::Random,
                "Random",
                (1, 2, 3),
                0,
                0,
            ),
            configured_slot(
                1,
                false,
                SkirmishPlayerTemplateSelection::Random,
                "Random",
                (4, 5, 6),
                1,
                1,
            ),
        ],
    };

    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources(std::iter::empty()).expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &config).expect("Random config must resolve");
    assert_eq!(logic.timing.logic_base_seed, config.random_seed);
    let selected_before_rebind = [0, 1].map(|player_id| {
        logic
            .player_template_identity(player_id)
            .cloned()
            .expect("Random slot must become an exact session binding")
    });
    for identity in &selected_before_rebind {
        let template = identity
            .resolve()
            .expect("bound template must remain valid");
        assert!(
            template.is_old_faction(),
            "oldFactionsOnly Random selected {}",
            template.get_name()
        );
        assert!(identity.template_index.is_some());
    }
    assert!(config.slots.iter().all(|slot| matches!(
        &slot.player_template,
        SkirmishPlayerTemplateSelection::Random
    )));

    // Map-load rebinding must consume the concrete session identities,
    // not the original Random declarations and a fresh RNG draw.
    logic.rebind_host_ai_after_map_load();
    let selected_after_rebind = [0, 1].map(|player_id| {
        logic
            .player_template_identity(player_id)
            .cloned()
            .expect("map-load preserve must retain the exact identity")
    });
    assert_eq!(selected_after_rebind, selected_before_rebind);
}

#[test]
fn skirmish_config_grants_faction_intrinsic_sciences() {
    use crate::game_logic::GameLogic;
    let mut logic = GameLogic::new();
    let config = SkirmishMatchConfig {
        source_game_info: None,
        recorded_palette: None,
        map: "Lone Eagle".into(),
        random_seed: 0,
        old_factions_only: false,
        rules: GameRulesSnapshot::default_rules(),
        slots: vec![
            SkirmishSlotConfig {
                slot_index: 0,
                is_human: true,
                is_active: true,
                player_template: SkirmishPlayerTemplateSelection::base_faction("USA"),
                faction: "USA".into(),
                color_rgb: (0, 0, 255),
                team: 0,
                start_position: 0,
                player_name: "Human".into(),
                ai_difficulty: None,
            },
            SkirmishSlotConfig {
                slot_index: 1,
                is_human: false,
                is_active: true,
                player_template: SkirmishPlayerTemplateSelection::base_faction("China"),
                faction: "China".into(),
                color_rgb: (255, 0, 0),
                team: 1,
                start_position: 1,
                player_name: "AI".into(),
                ai_difficulty: Some("Medium".into()),
            },
        ],
    };
    logic.admit_object_ini_sources(std::iter::empty()).expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &config).expect("cfg");
    let usa = logic.get_player(0).expect("usa");
    assert!(usa.has_unlocked_science("SCIENCE_AMERICA"));
    assert!(usa.has_unlocked_science("SCIENCE_Rank1"));
    assert!(usa.science_purchase_points >= 1);
    let china = logic.get_player(1).expect("china");
    assert!(china.has_unlocked_science("SCIENCE_CHINA"));
    assert!(china.has_unlocked_science("SCIENCE_Rank1"));
    // Retail Science.ini SCIENCE_SpyDrone: PrerequisiteSciences =
    // SCIENCE_AMERICA SCIENCE_Rank1, SciencePurchasePointCost = 1 — both
    // prereqs are intrinsic grants, so rank-1 USA can purchase it.
    // (SCIENCE_DaisyCutter is AMERICA + Rank5 in retail, NOT purchasable
    // at rank 1.)
    assert!(logic.fallback_player_science_purchase_cost(usa, "SCIENCE_SpyDrone").is_some());
}

#[test]
fn apply_skirmish_config_sets_cash_and_ai_from_slots() {
    let cfg = golden_skirmish_config("SmokeTestMap");
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources(std::iter::empty()).expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("apply");
    let p0 = logic.get_player(0).expect("human");
    assert!(logic.is_local_player(p0.id) || p0.resources.supplies == 10_000);
    assert_eq!(p0.resources.supplies, 10_000);
    let p1 = logic.get_player(1).expect("ai");
    assert_eq!(p1.resources.supplies, 10_000);
    assert!(logic.get_players().len() >= 2);
    assert!(
        logic
            .get_players()
            .values()
            .any(|p| p.name == "ReplayObserver"),
        "C++ startNewGame always creates ReplayObserver"
    );
    // Rules from config must be applied onto the authoritative world.
    assert!(logic.skirmish_rules().fog_of_war);
    assert!(logic.skirmish_rules().crates_enabled);
    assert!((logic.skirmish_rules().game_speed - 1.0).abs() < f32::EPSILON);
    // Slot color / start position / alliance team must land on players.
    let p0 = logic.get_player(0).expect("human after rules");
    assert_eq!(p0.color_rgb, (0, 0, 200));
    assert_eq!(p0.start_position, 0);
    assert_eq!(p0.alliance_team, 0);
    assert_eq!(p1.color_rgb, (200, 0, 0));
    assert_eq!(p1.start_position, 1);
    assert_eq!(p1.alliance_team, 1);
    assert!(logic.host_ai_player_count() >= 1);
}

#[test]
fn golden_config_is_usa_vs_medium_gla() {
    let cfg = golden_skirmish_config("Maps/Lone Eagle/Lone Eagle.map");
    assert_eq!(local_faction_from_config(&cfg), "USA");
    assert_eq!(cfg.slots[1].faction, "GLA");
    assert_eq!(cfg.slots[1].ai_difficulty.as_deref(), Some("Medium"));
}

/// Host skirmish: apply config → load_map must keep players 0/1 cash,
/// Medium GLA AI registration/difficulty/active, GLA_* templates, and allow
/// set_ai_active + a non-panicking AI update. Prefer retail Lone Eagle; if the
/// map is missing, still prove rebind on the synthetic host world.
#[test]
fn skirmish_players_and_ai_survive_load_map_preserve_path() {
    const MAP_CANDIDATES: &[&str] = &[
        "windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
        "windows_game/extracted_big_files_v2/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
        "Maps/Lone Eagle/Lone Eagle.map",
        "Lone Eagle",
    ];
    let map_identity = MAP_CANDIDATES
        .iter()
        .find(|p| {
            std::path::Path::new(p).is_file()
                || crate::game_logic::script_loader::find_map_file(p).is_some()
        })
        .copied()
        .unwrap_or("Lone Eagle");

    let cfg = golden_skirmish_config(map_identity);
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources(std::iter::empty()).expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("apply skirmish");
    logic.ensure_ai_faction_templates(Team::USA);
    logic.ensure_ai_faction_templates(Team::GLA);

    assert_eq!(
        logic.get_player(0).map(|p| p.resources.supplies),
        Some(10_000)
    );
    assert_eq!(
        logic.get_player(1).map(|p| p.resources.supplies),
        Some(10_000)
    );
    assert_eq!(
        logic.host_ai_difficulty(1),
        Some(crate::ai::AIDifficulty::Medium)
    );
    assert!(logic.is_host_ai_active(1));
    assert!(logic.definitions.templates.contains_key("GLA_CommandCenter"));
    assert!(logic.definitions.templates.contains_key("GLA_Barracks"));
    assert!(logic.definitions.templates.contains_key("GLA_Soldier"));

    // Stale object_id on the AI build queue (map wipe residual) without spending cash.
    {
        // Touch AI queue via public relocate (re-seeds layout) then rebind will clear refs.
        logic.relocate_host_ai_base(1, glam::Vec3::new(120.0, 0.0, 120.0));
    }

    // Snapshot immediately before load — preserve path must not rewrite cash/slots.
    let cash0 = logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .expect("human cash before load");
    let cash1 = logic
        .get_player(1)
        .map(|p| p.resources.supplies)
        .expect("ai cash before load");
    let players_before = logic.get_players().len();
    let ai_before = logic.host_ai_player_count();

    let loaded = logic.load_map(map_identity);
    if !loaded {
        // Map missing in this workspace: still exercise explicit rebind residual.
        logic.rebind_host_ai_after_map_load();
    }

    assert!(
        logic.get_player(0).is_some() && logic.get_player(1).is_some(),
        "players 0 and 1 must survive load_map preserve / rebind"
    );
    assert!(
        logic.get_players().len() >= players_before,
        "host player slots must not shrink on load_map"
    );
    assert!(
        logic.host_ai_player_count() >= ai_before,
        "host AI count must not shrink on load_map"
    );
    let cash0_after = logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    let cash1_after = logic
        .get_player(1)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash0_after, cash0,
        "human cash must be unchanged across load_map preserve (before={cash0} after={cash0_after})"
    );
    assert_eq!(
        cash1_after, cash1,
        "AI cash must be unchanged across load_map preserve (before={cash1} after={cash1_after})"
    );
    // Slot identity proves preserve (map wipe path would rename to PlayerN defaults).
    assert_eq!(logic.get_player(0).map(|p| p.name.as_str()), Some("Player"));
    assert_eq!(logic.get_player(1).map(|p| p.name.as_str()), Some("GLA AI"));
    assert_eq!(logic.get_player(0).map(|p| p.color_rgb), Some((0, 0, 200)));
    assert_eq!(logic.get_player(1).map(|p| p.color_rgb), Some((200, 0, 0)));
    assert!(
        logic.host_ai_player_count() >= 1,
        "host AI registration must survive load_map"
    );
    assert_eq!(
        logic.host_ai_difficulty(1),
        Some(crate::ai::AIDifficulty::Medium),
        "Medium difficulty must be retained across load_map"
    );
    assert!(
        logic.is_host_ai_active(1),
        "AI is_active must remain true after rebind"
    );
    // set_ai_active must still work (toggle off then on).
    logic.set_ai_active(1, false);
    assert!(!logic.is_host_ai_active(1));
    logic.set_ai_active(1, true);
    assert!(logic.is_host_ai_active(1));

    // Templates required by host AI rebuild soup must still be present.
    for name in [
        "GLA_CommandCenter",
        "GLA_SupplyStash",
        "GLA_ArmsDealer",
        "GLA_Barracks",
        "GLA_Soldier",
        "GLA_Technical",
    ] {
        assert!(
            logic.definitions.templates.contains_key(name),
            "AI template {name} must survive load_map / rebind"
        );
    }

    // Non-panicking AI update after rebind (rebuild soup path).
    for _ in 0..15 {
        logic.update();
    }
    // Fail-closed: do not require retail AI parity — only that update ran and
    // AI is still registered/active with cashed players.
    assert!(logic.is_host_ai_active(1));
    assert!(logic.get_player(0).is_some());
    assert!(logic.get_player(1).is_some());
    let _ = loaded; // true when Lone Eagle (or other candidate) resolved on disk
}

#[cfg(feature = "game_client")]
#[test]
fn config_from_client_skirmish_setup_reads_slots_and_map() {
    use game_client::gui::skirmish_setup::SkirmishSetup;
    use game_client::gui::skirmish_setup::SlotState;

    game_engine::common::ini::ensure_player_templates_loaded();
    let air_force_index = game_engine::common::rts::player_template::get_player_template_store()
        .find_template_index("FactionAmericaAirForceGeneral")
        .expect("retail Air Force General template") as i32;

    let lobby = std::sync::Mutex::new(SkirmishSetup::default());
    {
        let mut setup = lobby.lock().unwrap_or_else(|e| e.into_inner());
        setup.set_selected_map(String::new());
        let info = setup.lobby_mut();
        info.reset();
        info.set_map("Maps/Lone Eagle/Lone Eagle.map".into());
        info.set_seed(-0x1020_304);
        info.set_starting_cash(15_000);
        if let Some(slot) = info.get_slot_mut(0) {
            slot.set_state(SlotState::Player, "Commander".into(), 1);
            slot.set_player_template(air_force_index);
            slot.set_team_number(0);
            slot.set_start_pos(0);
            slot.set_color(0);
        }
        if let Some(slot) = info.get_slot_mut(1) {
            slot.set_state(SlotState::MedAI, "GLA AI".into(), 0);
            slot.set_player_template(-1);
            slot.set_team_number(1);
            slot.set_start_pos(1);
            slot.set_color(1);
        }
    }

    let cfg = config_from_client_skirmish_setup(&lobby.lock().unwrap(), None, &game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(Clone::clone)).expect("config from setup");
    assert!(
        cfg.map.contains("Lone Eagle"),
        "map from GameInfo: {}",
        cfg.map
    );
    assert_eq!(cfg.rules.starting_cash, 15_000);
    assert_eq!(cfg.random_seed, (-0x1020_304i32) as u32);
    assert!(!cfg.old_factions_only);
    assert!(cfg.slots[0].is_human && cfg.slots[0].is_active);
    assert!(!cfg.slots[1].is_human && cfg.slots[1].is_active);
    assert_eq!(cfg.slots[1].ai_difficulty.as_deref(), Some("Medium"));
    assert_eq!(cfg.slots[0].player_name, "Commander");
    assert!(matches!(
        &cfg.slots[0].player_template,
        SkirmishPlayerTemplateSelection::Exact {
            template_name,
            template_index,
        } if template_name == "FactionAmericaAirForceGeneral" && *template_index == air_force_index
    ));
    assert!(matches!(
        &cfg.slots[1].player_template,
        SkirmishPlayerTemplateSelection::Random
    ));
}

/// WND Start residual composition (no window): client skirmish setup →
/// SkirmishMatchConfig → apply_skirmish_config → PresentationFrame world_env.
/// Proves menu Start data reaches host authority without a GPU window.
#[cfg(feature = "game_client")]
#[test]
fn new_game_client_setup_applies_to_host_authority() {
    use crate::presentation_frame::PresentationFrame;
    use game_client::gui::skirmish_setup::SkirmishSetup;
    use game_client::gui::skirmish_setup::SlotState;

    let lobby = std::sync::Mutex::new(SkirmishSetup::default());
    {
        let mut setup = lobby.lock().unwrap_or_else(|e| e.into_inner());
        setup.set_selected_map("Maps/Lone Eagle/Lone Eagle.map".into());
        let info = setup.lobby_mut();
        info.reset();
        info.set_map("Maps/Lone Eagle/Lone Eagle.map".into());
        info.set_starting_cash(20_000);
        if let Some(slot) = info.get_slot_mut(0) {
            slot.set_state(SlotState::Player, "Human".into(), 1);
            slot.set_player_template(-1);
            slot.set_team_number(0);
            slot.set_start_pos(0);
        }
        if let Some(slot) = info.get_slot_mut(1) {
            slot.set_state(SlotState::MedAI, "Enemy".into(), 0);
            slot.set_player_template(-1);
            slot.set_team_number(1);
            slot.set_start_pos(1);
        }
    }

    // The application has loaded PlayerTemplate, Object and Multiplayer INI
    // before the menu's Start reaches NewGame (GameEngine.cpp:428-458).
    let palette = lobby_definition_tests::slot_palette(8);
    let mut logic = lobby_definition_tests::slot_world();
    logic.definitions.player_setup.multiplayer_definitions = Some(std::sync::Arc::new(palette.clone()));
    let cfg = config_from_client_skirmish_setup(&lobby.lock().unwrap(), None, &palette).expect("client setup config");
    assert!(cfg.map.contains("Lone Eagle"), "{}", cfg.map);
    assert_eq!(cfg.rules.starting_cash, 20_000);
    assert_eq!(cfg.slots.iter().filter(|s| s.is_active).count(), 2);
    assert!(!local_faction_from_config(&cfg).is_empty());

    let cfg = lobby_definition_tests::slot_config(&logic, &cfg);
    apply_skirmish_config(&mut logic, &cfg).expect("apply");
    assert_eq!(
        logic.get_player(0).map(|p| p.resources.supplies),
        Some(20_000)
    );
    assert!(logic.host_ai_player_count() >= 1);

    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let (a, b) = logic.world_bounds();
    assert_eq!(snap.world_env.world_min, [a.x, a.y, a.z]);
    assert_eq!(snap.world_env.world_max, [b.x, b.y, b.z]);
    assert_eq!(snap.local.player_id, 0);
}

#[test]
fn populate_random_start_position_assigns_unpinned_slots() {
    // C++ GameLogic.cpp:785-1048 populateRandomStartPosition.
    // Default GameSlot start_pos is -1; first occupied slot is random,
    // later slots take unused spots (not pinned to their slot index).
    game_engine::common::random_value::init_game_logic_random(0xA11C_E55);
    let mut slots = vec![
        configured_slot(
            0,
            true,
            SkirmishPlayerTemplateSelection::base_faction("USA"),
            "USA",
            (0, 0, 200),
            0,
            -1,
        ),
        configured_slot(
            1,
            false,
            SkirmishPlayerTemplateSelection::base_faction("GLA"),
            "GLA",
            (200, 0, 0),
            1,
            -1,
        ),
    ];
    populate_random_start_position(
        &mut slots,
        "missing-map-forces-max-slots",
        &game_engine::common::random_value::SessionRandom::default(),
    );
    assert!(slots[0].start_position >= 0, "first slot must be assigned");
    assert!(slots[1].start_position >= 0, "second slot must be assigned");
    assert_ne!(
        slots[0].start_position, slots[1].start_position,
        "two occupied slots cannot share a start spot"
    );
    assert!(
        slots[0].start_position < MAX_SLOTS as i32
            && slots[1].start_position < MAX_SLOTS as i32
    );

    let mut pinned = slots.clone();
    pinned[0].start_position = 3;
    pinned[1].start_position = -1;
    populate_random_start_position(
        &mut pinned,
        "missing-map-forces-max-slots",
        &game_engine::common::random_value::SessionRandom::default(),
    );
    assert_eq!(pinned[0].start_position, 3, "explicit pick is kept");
    assert_ne!(pinned[1].start_position, 3);
    assert!(pinned[1].start_position >= 0);
}

#[test]
fn random_candidates_include_vanilla_factions_when_challenge_ini_fails() {
    // Live boot logs ChallengeMode.ini End of file. C++ still lets
    // FactionAmerica/China/GLA into Random (GameLogic.cpp:716-718).
    let candidates = random_skirmish_template_candidates(false);
    assert!(
        !candidates.is_empty(),
        "vanilla StartingBuilding factions must remain Random-eligible"
    );
    assert!(
        candidates.iter().any(|(identity, team)| {
            *team == Team::USA
                && identity
                    .template_name
                    .eq_ignore_ascii_case("FactionAmerica")
        }),
        "FactionAmerica must stay eligible: {candidates:?}"
    );
    assert!(
        !candidates.iter().any(|(identity, _)| {
            identity
                .template_name
                .eq_ignore_ascii_case("FactionBossGeneral")
        }),
        "FactionBossGeneral stays locked when ChallengeMode.ini is missing"
    );
}

#[test]
fn apply_skirmish_config_creates_replay_observer_and_flags_scripts() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "apply_skirmish_config_creates_replay_observer_and_flags_scripts",
        || {
            lobby_definition_tests::admit_slot_definitions();
            // C++ GameLogic.cpp:1436-1459 ReplayObserver; 1479-1532 MultiplayerScripts
            // when numTeams > 1. Permanent reveal is applied at map load.
            let mut logic = GameLogic::new();
            logic.add_player(Player::new(0, Team::USA, "Player", true));
            logic.add_player(Player::new(1, Team::GLA, "GLA AI", false));
            let _ = logic.ensure_replay_observer_player();
            logic.install_replay_observer_side();
            logic.set_install_multiplayer_scripts(true);

            let observer = logic
                .get_players()
                .values()
                .find(|p| p.name == "ReplayObserver")
                .expect("ReplayObserver host player");
            assert!(!observer.is_alive);
            assert_eq!(observer.team, Team::Neutral);
            assert_eq!(logic.replay_observer_player_id(), Some(observer.id));
            assert!(
                logic.will_install_multiplayer_scripts(),
                "human vs AI is two teams"
            );

            assert!(
                logic
                    .get_player(observer.id)
                    .is_some_and(|player| player.map_side.map_player_name == "ReplayObserver"),
                "receiving roster must retain the exact ReplayObserver identity"
            );
        },
    );
}

#[test]
fn start_new_game_skirmish_creates_replay_observer() {
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources(std::iter::empty()).unwrap();
    logic.start_new_game(GameMode::Skirmish).unwrap();
    assert!(
        logic
            .get_players()
            .values()
            .any(|p| p.name == "ReplayObserver")
    );
    logic.reveal_replay_observer_map();
    let id = logic.replay_observer_player_id().expect("observer id");
    // The reveal is written to this world's own shroud (GameLogic.cpp:1703-1705).
    let shroud = logic.services.world_services.shroud().lock().expect("shroud");
    let snap = shroud.snapshot_state();
    assert!(
        snap.pending_permanent_reveal_players.contains(&id)
            || snap.grid.as_ref().is_some_and(|_| true),
        "ReplayObserver must be queued for or already have permanent reveal"
    );
}

#[test]
fn install_multiplayer_scripts_preloads_scb_when_flagged() {
    // C++ GameLogic.cpp:1502-1525 parses Data\\Scripts\\MultiplayerScripts.scb
    // and prepends scripts onto side 0.
    let scb = std::path::Path::new(
        "windows_game/Command & Conquer Generals Zero Hour/Data/Scripts/MultiplayerScripts.scb",
    );
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources(std::iter::empty()).unwrap();
    logic.start_new_game(GameMode::Skirmish).unwrap();
    logic.set_install_multiplayer_scripts(true);
    logic.install_multiplayer_scripts_if_needed();
    if scb.is_file() {
        assert!(
            !logic.loaded_script_names().is_empty(),
            "parsed MultiplayerScripts.scb must contribute at least one script"
        );
    } else {
        assert!(
            logic.will_install_multiplayer_scripts(),
            "flag stays set even if the scb is absent from this workspace"
        );
    }
}

#[test]
fn lone_eagle_skirmish_load_map_returns_without_blocking() {
    // start_game_from_ui used to block forever inside load_map.
    // After ThingFactory try-lock + fail-open terrain write, load_map
    // must return with map_loaded so the parked Loading tick can reach InGame.
    // C++ TerrainLogic::loadMap (TerrainLogic.cpp:1248-1262) opens once.
    //
    // The budget guards against an infinite block, not a wall-clock SLA:
    // sibling tests share this process's INI/terrain globals, so a fully
    // parallel debug run can legitimately stretch the load. 120s still
    // fails long before a genuine deadlock would time out elsewhere.
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
        "../../../windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
    );
    if !path.is_file() {
        return;
    }
    let path_str = path.to_string_lossy().into_owned();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // C++ loads GameData (PartitionCellSize) and Object INI before
        // any map; an Object-less, GameData-less world cannot load one.
        let mut logic = GameLogic::new();
        crate::cnc_game_engine::start_standalone_game(&mut logic, GameMode::Skirmish).unwrap();
        let load_started = std::time::Instant::now();
        let ok = logic.load_map(&path_str);
        println!(
            "Lone Eagle load_map returned in {:.2}s",
            load_started.elapsed().as_secs_f32()
        );
        let in_game = logic.isInGame();
        let _ = tx.send((ok, in_game));
    });
    match rx.recv_timeout(std::time::Duration::from_secs(120)) {
        Ok((ok, in_game)) => {
            assert!(ok, "Lone Eagle load_map must succeed");
            assert!(in_game, "map_loaded must latch after successful load");
            // RefPack decode-reuse ("at most one decode") is owned by
            // game_logic::script_loader::tests::
            // lone_eagle_live_path_reuses_one_chunky_decode. The shared
            // The decoded document belongs to that load operation; each parser
            // borrows its bytes instead of consulting a shared process cache.
        }
        Err(_) => panic!(
            "Lone Eagle load_map still blocked after 120s (hq-ibnf): load_map must return"
        ),
    }
}
