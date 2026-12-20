//! Startup INI disk resolution and baseline rule loaders admitted before world creation.
#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

pub(super) struct StartupTerrainLod {
    level: StaticGameLODLevel,
    use_trees: bool,
    max_edges: i32,
    max_opaque_edges: i32,
    fade_delay: i32,
}

impl StartupTerrainLod {
    pub(super) fn capture(lod: &GameLODManager, use_trees: bool) -> Self {
        let level = lod.get_static_lod_level();
        // GameLOD init snapshots authored GameData tracks into Custom before Options.
        let index = level.to_index().unwrap_or(StaticGameLODLevel::Custom as usize);
        let preset = &lod.static_game_lod_info[index];
        Self {
            level,
            use_trees,
            max_edges: preset.max_tank_track_edges,
            max_opaque_edges: preset.max_tank_track_opaque_edges,
            fade_delay: preset.max_tank_track_fade_delay,
        }
    }

    pub(super) fn admit(self, world: &mut GameLogic, mut rules: LightingContentRules) {
        rules.terrain_tracks.max_tank_track_edges = self.max_edges;
        rules.terrain_tracks.max_tank_track_opaque_edges = self.max_opaque_edges;
        rules.terrain_tracks.max_tank_track_fade_delay = self.fade_delay;
        world.admit_lighting_rules_base(rules);
        world.admit_static_lod_level(Some(self.level));
        world.admit_map_tree_setting(self.use_trees);
    }
}

impl CnCGameEngine {
    pub(super) fn load_map_victory_rule_sources(
        assets: &StartupAssets,
    ) -> Result<Vec<(&'static str, String)>, String> {
        const SOURCES: [&str; 2] = ["Data/INI/MapVictoryRules.ini", "INI/MapVictoryRules.ini"];
        let mut ordered = Vec::new();
        for path in SOURCES {
            match Self::load_startup_ini_texts(&[path], Some(assets)) {
                Ok(mut sources) => ordered.append(&mut sources),
                // The previous loose-file loader warned and continued when an
                // individual rule file could not be read or decoded. Keep that
                // tolerance while allowing archive/asset-owner failures through.
                Err(error) if error.starts_with(&format!("{path}:")) => {
                    warn!("Skipping unreadable map victory rules {path}: {error}");
                }
                Err(error) => return Err(error),
            }
        }
        Ok(ordered)
    }

    /// Called after this application's mapped images have been admitted.
    /// GameData texts are the already captured default/retail/debug startup order.
    pub(in super::super) fn load_presentation_definitions(
        game_data: &[(&str, String)],
        image_exists: &dyn Fn(&str) -> bool,
        assets: &StartupAssets,
    ) -> Result<crate::game_logic::presentation_definitions::PresentationDefinitions, String> {
        // Original GameAudio::init loads MiscAudio.ini; Anim2DCollection::init
        // loads Animation2D.ini. No runtime global collection is consulted.
        let misc = Self::load_startup_ini_texts(&["Data/INI/MiscAudio.ini"], Some(assets))?;
        #[cfg(feature = "game_client")]
        let animations =
            Self::load_startup_ini_texts(&["Data/INI/Animation2D.ini"], Some(assets))?;
        #[cfg(not(feature = "game_client"))]
        let animations = Vec::new(); // No native Anim2D collection in this configuration.
        crate::game_logic::presentation_definitions::PresentationDefinitions::from_ordered_sources(
            game_data,
            &misc,
            &animations,
            image_exists,
        )
    }
    /// One application-boundary loose-file/archive resolver; constructors
    /// consume private parsed content and never select ambient game data.
    pub(crate) fn load_startup_game_data_texts(
        assets: Option<&StartupAssets>,
    ) -> Result<Vec<(&'static str, String)>, String> {
        Self::load_startup_game_data_with_images(assets, &[])
    }

    pub(in super::super) fn load_startup_game_data_with_images(
        assets: Option<&StartupAssets>,
        archive_images: &[crate::assets::archive::ArchiveImage],
    ) -> Result<Vec<(&'static str, String)>, String> {
        let mut paths = vec!["Data/INI/Default/GameData.ini", "Data/INI/GameData.ini"];
        #[cfg(any(debug_assertions, feature = "internal"))]
        paths.push("Data/INI/GameDataDebug.ini");
        Self::load_startup_ini_texts_with_images(&paths, assets, archive_images)
    }
    pub(in super::super) fn load_production_energy_baseline(
        assets: &StartupAssets,
    ) -> Result<game_engine::common::ini::ini_game_data::ProductionEnergyRules, String> {
        let mut rules = game_engine::common::ini::ini_game_data::ProductionEnergyRules::default();
        for (path, text) in Self::load_startup_game_data_texts(Some(assets))? {
            rules = rules
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
        }
        Ok(rules)
    }
    /// GameEngine.cpp initializes GlobalData before parsing `-mod`; consume
    /// the captured startup GameData sources rather than later archive mounts.
    pub(in super::super) fn load_power_bar_baseline(
        sources: &[(&str, String)],
    ) -> Result<game_engine::common::ini::ini_game_data::PowerBarRules, String> {
        let mut rules = game_engine::common::ini::ini_game_data::PowerBarRules::default();
        for (path, text) in sources {
            rules = rules
                .overlay_ini_text(text)
                .map_err(|error| format!("{path}: {error}"))?;
        }
        Ok(rules)
    }
    pub(in super::super) fn load_application_terrain_definitions(
        assets: &StartupAssets,
    ) -> Result<Arc<game_engine::common::ini::ini_terrain::TerrainTypes>, String> {
        let sources = Self::load_startup_ini_texts(
            &["Data/INI/Default/Terrain.ini", "Data/INI/Terrain.ini"],
            Some(assets),
        )?;
        crate::game_logic::terrain_definitions::parse_application_terrain_sources(&sources)
    }

    pub(in super::super) fn load_application_road_definitions(
        assets: &StartupAssets,
    ) -> Result<game_engine::common::ini::ini_road::TerrainRoadCollection, String> {
        let sources = Self::load_startup_ini_texts(
            &["Data/INI/Default/Roads.ini", "Data/INI/Roads.ini"],
            Some(assets),
        )?;
        crate::game_logic::terrain_definitions::parse_application_road_sources(&sources)
    }

    pub(in super::super) fn load_body_damage_baseline(
        assets: &StartupAssets,
    ) -> Result<crate::game_logic::body_damage_rules::BodyDamagePolicy, String> {
        use crate::game_logic::body_damage_rules::{BodyDamagePolicy, BodyDamageRules};
        let mut rules = BodyDamageRules::default();
        for (path, text) in Self::load_startup_game_data_texts(Some(assets))? {
            rules = rules
                .overlay_ini_text(&text)
                .map_err(|error| format!("{path}: {error}"))?;
        }
        Ok(BodyDamagePolicy::Receiving(rules))
    }
    pub(in super::super) fn load_lighting_rules_baseline(
        raw_args: &[String],
        assets: &StartupAssets,
    ) -> Result<game_engine::common::ini::ini_game_data::LightingContentRules, String> {
        let mut rules = game_engine::common::ini::ini_game_data::LightingContentRules::default();
        for (path, text) in Self::load_startup_game_data_texts(Some(assets))? {
            rules = rules
                .overlay_ini_text(&text)
                .map_err(|error| format!("{path}: {error}"))?;
        }
        for (path, text) in Self::load_startup_ini_texts(
            &["Data/INI/Default/Water.ini", "Data/INI/Water.ini"],
            Some(assets),
        )?
        {
            rules.water_definitions = rules
                .water_definitions
                .overlay_ini_text(&text, game_engine::common::ini::INILoadType::Overwrite)
                .map_err(|error| format!("{path}: {error}"))?;
        }
        let mut cli = game_engine::common::command_line::WritableGlobalData::default();
        Self::apply_ordered_startup_overrides_from_raw_args(
            raw_args,
            &mut cli,
            Self::allow_debug_startup_flags(),
        );
        rules.show_client_physics &= cli.show_client_physics;
        Ok(rules)
    }

    pub(in super::super) fn load_physics_rules_baseline(
        assets: &StartupAssets,
    ) -> Result<game_engine::common::ini::ini_game_data::PhysicsContentRules, String> {
        let mut rules =
            game_engine::common::ini::ini_game_data::PhysicsContentRules::from_global_data(
                &game_engine::common::global_data::GlobalData::default(),
            );
        for (path, text) in Self::load_startup_game_data_texts(Some(assets))? {
            rules = rules
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
        }
        rules.validate()
    }

    pub(in super::super) fn load_camera_rules_baseline(
        sources: Vec<(&'static str, String)>,
        user_data_root: &Path,
    ) -> Result<
        (
            game_engine::common::ini::ini_game_data::CameraContentRules,
            game_engine::common::ini::ini_game_data::CameraClipRules,
            game_engine::common::ini::ini_game_data::CameraShakeRules,
            game_engine::common::ini::ini_game_data::CameraMovementRules,
            game_engine::common::ini::ini_game_data::CameraInputRules,
            std::path::PathBuf,
            bool,
        ),
        String,
    > {
        let mut rules = game_engine::common::ini::ini_game_data::CameraContentRules::default();
        let mut clip = game_engine::common::ini::ini_game_data::CameraClipRules::default();
        let mut shake = game_engine::common::ini::ini_game_data::CameraShakeRules::default();
        let mut movement = game_engine::common::ini::ini_game_data::CameraMovementRules::default();
        let mut input = game_engine::common::ini::ini_game_data::CameraInputRules::default();
        let (_, replay_fast_forward) = crate::config::GlobalData::startup_options_from_texts(
            &sources
                .iter()
                .map(|(_, text)| text.clone())
                .collect::<Vec<_>>(),
            Some(user_data_root),
        )
        .map_err(|e| e.to_string())?;
        let options_path = user_data_root.join("Options.ini");
        for (path, text) in sources {
            rules = rules
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
            clip = clip
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
            shake = shake
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
            input = input
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
            movement = movement
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
        }
        Ok((
            rules.validate()?,
            clip,
            shake.validate()?,
            movement,
            input,
            options_path,
            replay_fast_forward,
        ))
    }

    pub(in super::super) fn admit_camera_movement_startup_switches(
        mut rules: game_engine::common::ini::ini_game_data::CameraMovementRules,
        raw_args: &[String],
        allow_debug_flags: bool,
    ) -> game_engine::common::ini::ini_game_data::CameraMovementRules {
        let mut camera_cli = game_engine::common::command_line::WritableGlobalData::default();
        Self::apply_ordered_startup_overrides_from_raw_args(
            raw_args,
            &mut camera_cli,
            allow_debug_flags,
        );
        if camera_cli.disable_camera_movement {
            rules.disable_camera_movement = true;
        }
        rules
    }

    pub(in super::super) fn startup_water_weather_ini_paths() -> [&'static str; 4] {
        [
            "Data/INI/Default/Water.ini",
            "Data/INI/Water.ini",
            "Data/INI/Default/Weather.ini",
            "Data/INI/Weather.ini",
        ]
    }

    /// Disk roots that hold extracted `Data/INI/...` trees (INIZH).
    pub(in super::super) fn startup_ini_disk_roots() -> [&'static str; 6] {
        [
            ".",
            "windows_game/extracted_big_files/INIZH",
            "windows_game/extracted_big_files_v2/INIZH",
            "../windows_game/extracted_big_files/INIZH",
            "../windows_game/extracted_big_files_v2/INIZH",
            "../../windows_game/extracted_big_files/INIZH",
        ]
    }

    /// Read a virtual INI path from extracted disk. Fail-open (None) — never hang.
    pub(crate) fn read_startup_ini_from_disk(virtual_path: &str) -> Option<String> {
        let virtual_path = virtual_path.replace('\\', "/");
        for root in Self::startup_ini_disk_roots() {
            let candidate = if root == "." {
                std::path::PathBuf::from(&virtual_path)
            } else {
                std::path::Path::new(root).join(&virtual_path)
            };
            if let Some(text) = Self::read_startup_ini_candidate(&candidate, root != ".") {
                return Some(text);
            }
        }
        None
    }

    /// Direct authored files retain the existing explicit-path behavior (Main
    /// also accepts [Paths] configuration). Discovered extraction roots follow
    /// Common's existing authority policy before archive fallback.
    pub(in super::super) fn read_startup_ini_candidate(
        candidate: &std::path::Path,
        discovered: bool,
    ) -> Option<String> {
        if discovered
            && !game_engine::common::system::install_layout::ini_loose_override_is_authoritative(
                candidate,
            )
        {
            return None;
        }
        std::fs::read_to_string(candidate).ok()
    }

    pub(in super::super) fn preload_startup_weather_inis() {
        // Water definitions were already parsed into the receiving application
        // baseline. Do not republish them through the compatibility singleton.
        for path in Self::startup_water_weather_ini_paths().into_iter().skip(2) {
            // Disk first (extracted INIZH). Archive `INI::load` can block on
            // FileSystem/asset locks held by the main thread during Loading.
            if let Some(text) = Self::read_startup_ini_from_disk(path) {
                let mut ini = game_engine::common::ini::INI::new();
                match ini.with_inline_source(&text, |ini| ini.parse_current_file()) {
                    Ok(()) => info!("Preloaded startup INI from disk: {}", path),
                    Err(err) => warn!(
                        "Failed to parse startup INI '{}' from disk; continuing: {}",
                        path, err
                    ),
                }
                continue;
            }
            let mut ini = game_engine::common::ini::INI::new();
            ini.set_ai_data_store_target(
                game_engine::common::ini::ini_ai_data::process_lifetime_ai_data_store(),
            );
            match ini.load(path, game_engine::common::ini::INILoadType::Overwrite) {
                Ok(()) => info!("Preloaded startup INI: {}", path),
                Err(err) => warn!(
                    "Failed to preload startup INI '{}' during init; continuing: {}",
                    path, err
                ),
            }
        }
    }

    /// C++ parity: GameEngine.cpp:480 — AIData.ini load paths.
    /// Loaded after Upgrade, before Crate.
    pub(in super::super) fn startup_ai_data_ini_paths() -> [&'static str; 2] {
        ["Data/INI/Default/AIData.ini", "Data/INI/AIData.ini"]
    }
}
