//! Skirmish match config builders from UI menus, golden presets, and client launch state.

use super::*;

fn ui_faction_name(f: Faction) -> String {
    match f {
        Faction::USA => "USA".into(),
        Faction::China => "China".into(),
        Faction::GLA => "GLA".into(),
        Faction::Random => "Random".into(),
    }
}

fn ui_player_template_selection(faction: Faction) -> SkirmishPlayerTemplateSelection {
    match faction {
        Faction::USA => SkirmishPlayerTemplateSelection::base_faction("USA"),
        Faction::China => SkirmishPlayerTemplateSelection::base_faction("China"),
        Faction::GLA => SkirmishPlayerTemplateSelection::base_faction("GLA"),
        Faction::Random => SkirmishPlayerTemplateSelection::Random,
    }
}

fn difficulty_from_player_type(t: PlayerType) -> Option<AIDifficulty> {
    match t {
        PlayerType::EasyAI => Some(AIDifficulty::Easy),
        PlayerType::MediumAI => Some(AIDifficulty::Medium),
        PlayerType::HardAI => Some(AIDifficulty::Hard),
        _ => None,
    }
}

fn difficulty_name(d: AIDifficulty) -> String {
    match d {
        AIDifficulty::Easy => "Easy".into(),
        AIDifficulty::Medium => "Medium".into(),
        AIDifficulty::Hard => "Hard".into(),
    }
}

pub(super) fn parse_difficulty(s: &str) -> AIDifficulty {
    match s.to_ascii_lowercase().as_str() {
        "easy" => AIDifficulty::Easy,
        "hard" => AIDifficulty::Hard,
        "brutal" => AIDifficulty::Hard,
        _ => AIDifficulty::Medium,
    }
}

/// Build match config from live skirmish menu state (shipped UI path).
pub fn config_from_skirmish_menu(
    map: &str,
    rules: &GameRules,
    slots: &[GameSlot],
    random_seed: u32,
) -> SkirmishMatchConfig {
    let mut out_slots = Vec::with_capacity(MAX_SLOTS);
    for slot in slots.iter().take(MAX_SLOTS) {
        let is_active = !matches!(slot.player_type, PlayerType::Open | PlayerType::Closed);
        let is_human = matches!(slot.player_type, PlayerType::Human);
        let ai = difficulty_from_player_type(slot.player_type);
        out_slots.push(SkirmishSlotConfig {
            slot_index: slot.slot_index,
            is_human,
            is_active,
            player_template: ui_player_template_selection(slot.faction),
            faction: ui_faction_name(slot.faction),
            color_rgb: slot.color.to_rgb(),
            team: slot.team,
            start_position: slot.start_position,
            player_name: slot.player_name.clone(),
            ai_difficulty: ai.map(difficulty_name),
        });
    }
    let mut config = SkirmishMatchConfig {
        source_game_info: None,
        recorded_palette: None,
        map: map.to_string(),
        // The fallback owns this retained seed before Start. Its caller
        // owns this retained seed explicitly; do not synthesize a transient
        // wall-clock value and present it as C++ GameInfo parity.
        random_seed,
        old_factions_only: false,
        rules: GameRulesSnapshot::from(rules),
        slots: out_slots,
    };
    #[cfg(feature = "game_client")]
    {
        config.source_game_info = fallback_admission::observe_start(&config, slots);
    }
    config
}

/// Golden skirmish: USA human vs Medium GLA AI on a fixed map name.
pub fn golden_skirmish_config(map: &str) -> SkirmishMatchConfig {
    golden_skirmish_config_with(map, SkirmishPlayerTemplateSelection::exact_template_name)
}

pub(crate) fn golden_skirmish_config_in(
    map: &str,
    store: &PlayerTemplateStore,
) -> SkirmishMatchConfig {
    golden_skirmish_config_with(map, |name| {
        SkirmishPlayerTemplateSelection::exact_template_name_in(name, store)
    })
}

pub(super) fn golden_skirmish_config_with(
    map: &str,
    select_template: impl Fn(&str) -> SkirmishPlayerTemplateSelection,
) -> SkirmishMatchConfig {
    SkirmishMatchConfig {
        source_game_info: None,
        recorded_palette: None,
        map: map.to_string(),
        random_seed: 0,
        old_factions_only: false,
        rules: GameRulesSnapshot {
            starting_cash: 10_000,
            game_speed: 1.0,
            limit_superweapons: false,
            allow_tech_buildings: true,
            crates_enabled: true,
            fog_of_war: true,
        },
        slots: vec![
            SkirmishSlotConfig {
                slot_index: 0,
                is_human: true,
                is_active: true,
                player_template: select_template("FactionAmerica"),
                faction: "USA".into(),
                color_rgb: (0, 0, 200),
                team: 0,
                start_position: 0,
                player_name: "Player".into(),
                ai_difficulty: None,
            },
            SkirmishSlotConfig {
                slot_index: 1,
                is_human: false,
                is_active: true,
                player_template: select_template("FactionGLA"),
                faction: "GLA".into(),
                color_rgb: (200, 0, 0),
                team: 1,
                start_position: 1,
                player_name: "GLA AI".into(),
                ai_difficulty: Some("Medium".into()),
            },
        ],
    }
}

/// Build match config from the live GameClient skirmish setup (WND Start path).
///
/// SkirmishGameOptionsMenu writes slots/map/cash into the client's lobby and
/// queues `GameMessageType::NewGame`. Main must convert that setup into
/// `SkirmishMatchConfig` so `start_game_from_ui` applies the same authority path
/// as the headless shell smoke / SkirmishMenu.
#[cfg(feature = "game_client")]
pub fn config_from_client_skirmish_setup(
    setup: &game_client::gui::skirmish_setup::SkirmishSetup,
    map_override: Option<&str>,
    multiplayer: &game_engine::common::ini::ini_multiplayer::MultiplayerSettings,
) -> Option<SkirmishMatchConfig> {
    config_from_client_skirmish_setup_with_definitions(setup, map_override, None, multiplayer)
}

#[cfg(feature = "game_client")]
pub(crate) fn config_from_client_skirmish_setup_with_definitions(
    setup: &game_client::gui::skirmish_setup::SkirmishSetup,
    map_override: Option<&str>,
    definitions: Option<&game_engine::common::rts::player_template::PlayerTemplateStore>,
    multiplayer: &game_engine::common::ini::ini_multiplayer::MultiplayerSettings,
) -> Option<SkirmishMatchConfig> {
    let (map, local_slot, old_factions_only) = {
        let info = setup.lobby();
        let map = map_override
            .map(str::trim)
            .filter(|map| !map.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                (!setup.selected_map().trim().is_empty())
                    .then(|| setup.selected_map().trim().to_owned())
            })
            .or_else(|| {
                (!info.get_map().trim().is_empty() && info.get_map() != "NOMAP")
                    .then(|| info.get_map().trim().to_owned())
            })?;
        (map, info.get_local_slot_num(), info.old_factions_only())
    };
    let descriptor = game_engine::common::message_stream::ClientSkirmishLaunch {
        map,
        game_info: game_client::gui::skirmish_setup::snapshot_skirmish_lobby(setup),
        local_slot,
        old_factions_only,
        fog_of_war: multiplayer.is_shroud_in_multiplayer,
        game_mode_code: 2,
        max_fps: 30,
    };
    config_from_skirmish_launch_with_definitions(&descriptor, definitions, multiplayer)
}

#[cfg(feature = "game_client")]
pub(crate) fn config_from_client_lan_setup_with_definitions(
    setup: &game_client::gui::lan_setup::LanSetup,
    map_override: Option<&str>,
    definitions: Option<&game_engine::common::rts::player_template::PlayerTemplateStore>,
    multiplayer: &game_engine::common::ini::ini_multiplayer::MultiplayerSettings,
) -> Option<SkirmishMatchConfig> {
    let info = setup.game_info();
    let map = map_override
        .map(str::trim)
        .filter(|map| !map.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            (!setup.selected_map().trim().is_empty())
                .then(|| setup.selected_map().trim().to_owned())
        })
        .or_else(|| {
            (!info.get_map().trim().is_empty() && info.get_map() != "NOMAP")
                .then(|| info.get_map().trim().to_owned())
        })?;
    let descriptor = game_engine::common::message_stream::ClientSkirmishLaunch {
        map,
        game_info: info.snapshot(),
        local_slot: info.get_local_slot_num(),
        old_factions_only: info.old_factions_only(),
        fog_of_war: multiplayer.is_shroud_in_multiplayer,
        game_mode_code: 1, // GAME_LAN
        max_fps: 30,
    };
    config_from_skirmish_launch_with_definitions(&descriptor, definitions, multiplayer)
}

#[cfg(feature = "game_client")]
pub fn config_from_skirmish_launch(
    descriptor: &game_engine::common::message_stream::ClientSkirmishLaunch,
    multiplayer: &game_engine::common::ini::ini_multiplayer::MultiplayerSettings,
) -> Option<SkirmishMatchConfig> {
    config_from_skirmish_launch_with_definitions(descriptor, None, multiplayer)
}

#[cfg(feature = "game_client")]
pub(crate) fn config_from_skirmish_launch_with_definitions(
    descriptor: &game_engine::common::message_stream::ClientSkirmishLaunch,
    definitions: Option<&game_engine::common::rts::player_template::PlayerTemplateStore>,
    multiplayer: &game_engine::common::ini::ini_multiplayer::MultiplayerSettings,
) -> Option<SkirmishMatchConfig> {
    match definitions {
        Some(store) => config_from_skirmish_launch_in(descriptor, store, multiplayer),
        None => {
            game_engine::common::ini::ensure_player_templates_loaded();
            config_from_skirmish_launch_in(
                descriptor,
                &game_engine::common::rts::player_template::get_player_template_store(),
                multiplayer,
            )
        }
    }
}

/// Decode a lobby's positional choices against the application that supplied them.
#[cfg(feature = "game_client")]
pub fn config_from_skirmish_launch_in(
    descriptor: &game_engine::common::message_stream::ClientSkirmishLaunch,
    store: &game_engine::common::rts::player_template::PlayerTemplateStore,
    multiplayer: &game_engine::common::ini::ini_multiplayer::MultiplayerSettings,
) -> Option<SkirmishMatchConfig> {
    use game_client::gui::skirmish_setup::{PLAYERTEMPLATE_OBSERVER, PLAYERTEMPLATE_RANDOM, SlotState};
    use game_engine::System::CHALLENGE_MAX_SLOTS as MAX_SLOTS;
    let info = &descriptor.game_info;
    let map = descriptor.map.trim();
    if map.is_empty() || map == "NOMAP" {
        return None;
    }
    let map = map.to_owned();
    // GameClient stores only an index; pair it with this application's name.
    let mut slots = Vec::with_capacity(MAX_SLOTS);
    for i in 0..MAX_SLOTS {
        let Some(slot) = info.slots.get(i) else {
            continue;
        };
        let state = slot.state;
        let is_active = [
            SlotState::Player as i32,
            SlotState::EasyAI as i32,
            SlotState::MedAI as i32,
            SlotState::BrutalAI as i32,
        ]
        .contains(&state);
        if !is_active {
            // Keep slot indices stable for apply_skirmish_config (slot_index = player id).
            slots.push(SkirmishSlotConfig {
                slot_index: i,
                is_human: false,
                is_active: false,
                player_template: SkirmishPlayerTemplateSelection::Random,
                faction: "USA".into(),
                color_rgb: (128, 128, 128),
                team: -1,
                start_position: -1,
                player_name: String::new(),
                ai_difficulty: None,
            });
            continue;
        }

        let is_human = state == SlotState::Player as i32;
        let ai_difficulty = match state {
            value if value == SlotState::EasyAI as i32 => Some("Easy".into()),
            value if value == SlotState::MedAI as i32 => Some("Medium".into()),
            value if value == SlotState::BrutalAI as i32 => Some("Hard".into()),
            _ => None,
        };

        let (faction, player_template) = {
            let tpl = slot.player_template;
            if tpl >= 0 {
                store
                    .get_nth_player_template(tpl as usize)
                    .map(|template| {
                        let side = template.get_side().trim();
                        let faction = if side.is_empty() {
                            "Unknown".to_string()
                        } else if side.eq_ignore_ascii_case("America") {
                            "USA".to_string()
                        } else {
                            side.to_string()
                        };
                        (
                            faction,
                            SkirmishPlayerTemplateSelection::Exact {
                                template_name: template.get_name().to_string(),
                                template_index: tpl,
                            },
                        )
                    })
                    .unwrap_or_else(|| {
                        // Keep the raw invalid index visible to host
                        // validation. C++ GameInfo never supplies a name for
                        // such a slot; Main must reject it rather than map it
                        // to a generic USA player.
                        (
                            "Invalid".to_string(),
                            SkirmishPlayerTemplateSelection::Exact {
                                template_name: String::new(),
                                template_index: tpl,
                            },
                        )
                    })
            } else if tpl == PLAYERTEMPLATE_OBSERVER {
                ("Observer".into(), SkirmishPlayerTemplateSelection::Observer)
            } else if tpl == PLAYERTEMPLATE_RANDOM {
                // PLAYERTEMPLATE_RANDOM is resolved once by the offline host
                // from the retained GameInfo seed before the map load.
                ("Random".into(), SkirmishPlayerTemplateSelection::Random)
            } else {
                // Observer or another invalid sentinel is not a Random
                // player. Keep its raw value as an invalid pair so the host
                // fails closed rather than silently converting it to Random.
                (
                    "Invalid".into(),
                    SkirmishPlayerTemplateSelection::Exact {
                        template_name: String::new(),
                        template_index: tpl,
                    },
                )
            }
        };

        let color_rgb = color_rgb_from_multiplayer_index(slot.color, i, multiplayer);

        slots.push(SkirmishSlotConfig {
            slot_index: i,
            is_human,
            is_active: true,
            player_template,
            faction,
            color_rgb,
            team: slot.team_number,
            start_position: slot.start_pos,
            player_name: {
                let n = slot.name.trim();
                if n.is_empty() {
                    if is_human {
                        "Player".into()
                    } else {
                        format!("AI {}", i)
                    }
                } else {
                    n.to_string()
                }
            },
            ai_difficulty,
        });
    }

    if !slots.iter().any(|s| s.is_active) {
        return None;
    }

    let starting_cash = info.starting_cash as i32;
    let limit_sw = info.superweapon_restriction != 0;
    let fog = descriptor.fog_of_war;
    let mut info = info.clone();
    // Honor GENERALS_CROWD_SEED for local skirmish launches so the lobby's
    // wall-clock seed does not overwrite start_game.rs during admission.
    // Keep source_game_info.seed in lockstep for SavedSkirmishAdmission.
    if descriptor.game_mode_code == 2
        && let Some(seed) = std::env::var("GENERALS_CROWD_SEED")
            .ok()
            .and_then(|value| value.parse::<u32>().ok())
    {
        info.seed = seed as i32;
    }
    let random_seed = info.seed as u32;
    let source_game_info = Some((info, descriptor.local_slot));
    Some(SkirmishMatchConfig {
        source_game_info,
        recorded_palette: None,
        map,
        // Preserve C++ `Int`'s two's-complement bit pattern as the unsigned
        // ADC seed consumed by `InitGameLogicRandom`.
        random_seed,
        old_factions_only: descriptor.old_factions_only,
        rules: GameRulesSnapshot {
            starting_cash,
            game_speed: 1.0,
            limit_superweapons: limit_sw,
            allow_tech_buildings: true,
            crates_enabled: true,
            fog_of_war: fog,
        },
        slots,
    })
}

fn color_rgb_from_multiplayer_index(
    color_idx: i32,
    slot_index: usize,
    multiplayer: &game_engine::common::ini::ini_multiplayer::MultiplayerSettings,
) -> (u8, u8, u8) {
    // Compatibility projection for Random/invalid selections before admission.
    // The legacy menu's broader fallback-palette ownership remains separate;
    // actual occupied Client slots retain their source indices for admission.
    const FALLBACK: [(u8, u8, u8); 8] = [
        (0, 0, 200),
        (200, 0, 0),
        (0, 180, 0),
        (200, 200, 0),
        (0, 200, 200),
        (180, 0, 180),
        (220, 120, 0),
        (220, 220, 220),
    ];

    if color_idx == -2 {
        // Observer is a real C++ special color in every receiving profile,
        // including headless builds; it is not a fallback palette position.
        let packed = multiplayer.get_color_value(-2)
            .expect("MultiplayerSettings always owns its observer color");
        return (
            ((packed >> 16) & 255) as u8,
            ((packed >> 8) & 255) as u8,
            (packed & 255) as u8,
        );
    }

    if color_idx >= 0 {
        if let Some(packed) = multiplayer.get_color_value(color_idx) {
            return (((packed >> 16) & 255) as u8, ((packed >> 8) & 255) as u8, (packed & 255) as u8);
        }
    }
    let _ = color_idx;
    FALLBACK[slot_index % FALLBACK.len()]
}
