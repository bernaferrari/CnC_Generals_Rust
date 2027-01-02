//! COMPLETE GAME INITIALIZATION FLOW
//!
//! Master orchestration module that ties together all initialization components based on:
//! - /GeneralsMD/Code/GameEngine/Source/GameLogic/GameLogic.cpp (startNewGame)
//! - /GeneralsMD/Code/GameEngine/Source/Common/GameEngine.cpp (init/reset)
//!
//! This module provides the complete game initialization flow from map loading
//! through player setup to game start.

use super::player_init::Difficulty;
use game_engine::common::ini::ini::{INI, INILoadType};

use std::fs;
use std::path::Path;

/// Difficulty setting for AI
/// Matches C++ difficulty levels
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GameDifficulty {
    Easy,
    Normal,
    Hard,
}

impl From<GameDifficulty> for Difficulty {
    fn from(diff: GameDifficulty) -> Self {
        match diff {
            GameDifficulty::Easy => Difficulty::Easy,
            GameDifficulty::Normal => Difficulty::Normal,
            GameDifficulty::Hard => Difficulty::Hard,
        }
    }
}

fn load_map_ini_create_overrides_with_target(
    contents: &str,
    target: Option<
        std::sync::Arc<std::sync::RwLock<game_engine::common::ini::ini_ai_data::AIDataStore>>,
    >,
) -> Result<(), String> {
    if contents.trim().is_empty() {
        return Ok(());
    }
    let nanos = game_engine::common::clock::wall_time()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "map_ini_create_overrides_{}_{}.ini",
        std::process::id(),
        nanos
    ));
    fs::write(&path, contents).map_err(|err| err.to_string())?;
    let result = load_map_ini_create_overrides_from_path(&path, target);
    let _ = fs::remove_file(&path);
    result
}

/// C++ loadMapINI dispatches the full block table. If a mixed Object block
/// aborts the file, still apply CommandSet/CommandButton/Upgrade overrides.
pub fn load_map_ini_ui_overrides_from_contents(contents: &str) -> Result<usize, String> {
    load_map_ini_ui_overrides_with_target(contents, None)
}

pub fn load_map_ini_ui_overrides_with_owned_upgrade_definitions(
    contents: &str,
    target: Option<&mut game_engine::common::ini::ini_ai_data::AIDataStore>,
    sciences: Option<std::sync::Arc<game_engine::common::rts::science::ScienceNameFacts>>,
    terrain: game_engine::common::ini::ini_terrain::TerrainTypes,
    roads: game_engine::common::ini::ini_road::TerrainRoadCollection,
    armor: game_engine::common::ini::ini::armor_definitions::ArmorDefinitions,
    object_definitions_admitted: bool,
    player_templates_admitted: bool,
    locomotor_definitions_admitted: bool,
    upgrades: game_engine::common::system::upgrade::UpgradeCenter,
) -> Result<
    (
        usize,
        game_engine::common::ini::ini_terrain::TerrainTypes,
        game_engine::common::ini::ini_road::TerrainRoadCollection,
        game_engine::common::ini::ini::armor_definitions::ArmorDefinitions,
        game_engine::common::system::upgrade::UpgradeCenter,
    ),
    String,
> {
    let mut ini = INI::new();
    ini.set_owned_upgrade_center_target(upgrades);
    ini.set_particle_definitions_admitted();
    if object_definitions_admitted {
        ini.set_object_definitions_admitted();
        ini.set_action_definitions_admitted();
        ini.set_science_definitions_admitted();
    }
    if player_templates_admitted {
        ini.set_player_templates_admitted();
    }
    if locomotor_definitions_admitted {
        ini.set_locomotor_definitions_admitted();
    }
    if let Some(target) = target.as_ref() {
        ini.set_owned_ai_data_store_target((**target).clone());
    }
    if let Some(sciences) = sciences {
        ini.set_receiving_science_names(sciences);
    }
    ini.set_terrain_types_target(terrain);
    ini.set_terrain_roads_target(roads);
    ini.set_armor_definitions_target(armor);
    ini.with_inline_source_and_load_type(contents, INILoadType::CreateOverrides, |ini| {
        ini.parse_current_file()
    })
    .map_err(|error| error.to_string())?;
    if let Some(target) = target {
        *target = ini
            .take_owned_ai_data_store_target()
            .ok_or("map INI lost its AIData draft")?;
    }
    let terrain = ini
        .take_terrain_types_target()
        .ok_or("map INI lost its terrain definitions")?;
    let armor = ini
        .take_armor_definitions_target()
        .ok_or("map INI lost its armor definitions")?;
    Ok((
        count_map_ini_blocks(contents, &["CommandButton", "CommandSet", "Upgrade"]),
        terrain,
        ini.take_terrain_roads_target()
            .ok_or("map INI lost its road definitions")?,
        armor,
        ini.take_owned_upgrade_center_target()
            .ok_or("map INI lost its upgrade draft")?,
    ))
}

fn load_map_ini_ui_overrides_with_target(
    contents: &str,
    target: Option<
        std::sync::Arc<std::sync::RwLock<game_engine::common::ini::ini_ai_data::AIDataStore>>,
    >,
) -> Result<usize, String> {
    const UI_BLOCKS: &[&str] = &["CommandButton", "CommandSet", "Upgrade"];
    match load_map_ini_create_overrides_with_target(contents, target.clone()) {
        Ok(()) => Ok(count_map_ini_blocks(contents, UI_BLOCKS)),
        Err(full_err) => {
            // A detached definition draft is transactional. UI-only recovery
            // must not turn a partially failed AIData parse into admission.
            if target.is_some() {
                return Err(full_err);
            }
            let mut applied = 0usize;
            let mut last_err = full_err;
            for token in UI_BLOCKS {
                let extracted = extract_map_ini_named_blocks(contents, &[token]);
                if extracted.trim().is_empty() {
                    continue;
                }
                match load_map_ini_create_overrides_with_target(&extracted, target.clone()) {
                    Ok(()) => applied += count_map_ini_blocks(&extracted, &[token]),
                    Err(err) => last_err = err,
                }
            }
            if applied == 0 {
                Err(last_err)
            } else {
                Ok(applied)
            }
        }
    }
}

fn load_map_ini_create_overrides_from_path<P: AsRef<Path>>(
    path: P,
    target: Option<
        std::sync::Arc<std::sync::RwLock<game_engine::common::ini::ini_ai_data::AIDataStore>>,
    >,
) -> Result<(), String> {
    let mut ini = INI::new();
    if let Some(target) = target {
        ini.set_ai_data_store_target(target);
    }
    ini.load(path, INILoadType::CreateOverrides)
        .map_err(|err| err.to_string())
}

fn extract_map_ini_named_blocks(contents: &str, block_names: &[&str]) -> String {
    let mut out = String::new();
    let mut in_block = false;
    for raw in contents.lines() {
        let line = raw.split(';').next().unwrap_or("").trim_end();
        let trimmed = line.trim();
        if !in_block {
            if trimmed.split_whitespace().next().is_some_and(|token| {
                block_names
                    .iter()
                    .any(|name| token.eq_ignore_ascii_case(name))
            }) {
                in_block = true;
                out.push_str(line);
                out.push('\n');
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
        if trimmed.eq_ignore_ascii_case("End") {
            in_block = false;
        }
    }
    out
}

fn count_map_ini_blocks(contents: &str, block_names: &[&str]) -> usize {
    contents
        .lines()
        .filter(|line| {
            line.split_whitespace().next().is_some_and(|token| {
                block_names
                    .iter()
                    .any(|name| token.eq_ignore_ascii_case(name))
            })
        })
        .count()
}

