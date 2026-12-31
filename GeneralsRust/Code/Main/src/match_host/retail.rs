//! Read immutable retail definitions once and admit them into each new match.
use super::HeadlessSkirmish;
use crate::assets::object_ini_boot::{StandaloneStartupSources, load_standalone_startup_sources};
use crate::game_logic::GameLogic;
use crate::skirmish_config::{
    SkirmishMatchConfig, apply_skirmish_config, golden_skirmish_config_in,
};
use game_engine::common::common_services::ApplicationChannels;
use game_engine::common::ini::INILoadType;
use game_engine::common::ini::ini_game_data::{CameraMovementRules, ProductionEnergyRules};
use game_engine::common::ini::ini_locomotor::LocomotorStore;
use game_engine::common::ini::ini_multiplayer::MultiplayerSettings;
use game_engine::common::rts::player_template::PlayerTemplateStore;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Retail map every harness instance plays.
pub const HARNESS_MAP: &str = "Lone Eagle";
const HARNESS_MAP_FILE: &str = "Maps/Lone Eagle/Lone Eagle.map";

/// Immutable retail content read once and shared by all instances.
pub struct SharedSkirmishAssets {
    pub(super) definitions: RetailWorldDefinitions,
    map_path: PathBuf,
}

/// Everything C++ GameEngine::init loads before a game can start (GlobalData,
/// PlayerTemplate, Locomotor, Multiplayer, Armor, Terrain, Roads, OCL,
/// Upgrade and the ordered Object INI), read once and admitted into each receiving world in
/// the application boot order.
pub struct RetailWorldDefinitions {
    install_root: Option<PathBuf>,
    startup_prototype: OnceLock<Result<crate::assets::ReceivingStartupContent, String>>,
    /// Mounted read-only loose/BIG FileSystem shared across worlds started from
    /// this `RetailWorldDefinitions` (each world still owns independent mutable
    /// `ApplicationChannels` / `WorldServices` / `GameLogic`).
    mounted_file_system: OnceLock<
        Result<
            (
                Arc<ApplicationChannels>,
                Arc<std::sync::Mutex<game_engine::common::system::file_system::FileSystem>>,
            ),
            String,
        >,
    >,
    startup: StandaloneStartupSources,
    game_data: CameraMovementRules,
    /// GameData.ini Low/Min/MaxLowEnergy* rules (ThingTemplate::calcTimeToBuild).
    energy: ProductionEnergyRules,
    /// The remaining simulation baselines the application boot admits.
    rules: RetailLogicRules,
    ranks: game_engine::common::ini::ini_rank::RankInfoStore,
    pub(crate) player_templates: PlayerTemplateStore,
    locomotors: LocomotorStore,
    multiplayer: Arc<MultiplayerSettings>,
    upgrade_definitions: game_engine::common::system::upgrade::UpgradeCenter,
    /// AIData.ini (GameEngine.cpp:480): SideInfo and SkirmishBuildList.
    ai_data: game_engine::common::ini::ini_ai_data::AIData,
    crates: game_engine::common::ini::ParsedCrateSystem,
}

/// The GameData / definition baselines `CnCGameEngine` boot admits into the
/// live world (C++ GameEngine::init: GlobalData, Armor, Terrain, Roads,
/// ObjectCreationList), read once from the shared retail sources.
#[derive(Clone)]
struct RetailLogicRules {
    physics: game_engine::common::ini::ini_game_data::PhysicsContentRules,
    power_bar: game_engine::common::ini::ini_game_data::PowerBarRules,
    body_damage: game_engine::common::ini::ini_game_data::BodyDamageRules,
    body_auto_particles: game_engine::common::ini::ini_game_data::BodyAutoParticleRules,
    combat_bonus: game_engine::common::ini::ini_game_data::CombatBonusRules,
    tunnel_capacity: i32,
    historic_damage_limit: u32,
    sell_percentage: f32,
    armor: Arc<generals_sim::armor::ArmorDefinitions>,
    terrain: Arc<game_engine::common::ini::ini_terrain::TerrainTypes>,
    roads: game_engine::common::ini::ini_road::TerrainRoadCollection,
    object_creation_lists: Vec<String>,
}

impl RetailLogicRules {
    fn read(startup: &StandaloneStartupSources) -> Result<Self, HarnessAssetError> {
        use game_engine::common::ini::ini_game_data as gd;
        fn fold<R>(
            startup: &StandaloneStartupSources,
            init: R,
            overlay: impl Fn(R, &str) -> Result<R, String>,
        ) -> Result<R, HarnessAssetError> {
            startup
                .definition_texts("GameData.ini")
                .try_fold(init, |rules, (path, text)| {
                    overlay(rules, text)
                        .map_err(|error| HarnessAssetError::Invalid(format!("{path}: {error}")))
                })
        }
        let owned = |file: &'static str| -> Vec<(&'static str, String)> {
            startup
                .definition_texts(file)
                .map(|(path, text)| (path, text.to_owned()))
                .collect()
        };
        let invalid = HarnessAssetError::Invalid;
        let physics = fold(
            startup,
            gd::PhysicsContentRules::from_global_data(
                &game_engine::common::global_data::GlobalData::default(),
            ),
            |r, t| r.overlay_ini_text(t),
        )?
        .validate()
        .map_err(invalid)?;
        let armor_texts: Vec<_> = startup.definition_texts("Armor.ini").collect();
        Ok(Self {
            physics,
            power_bar: fold(startup, gd::PowerBarRules::default(), |r, t| {
                r.overlay_ini_text(t)
            })?,
            body_damage: fold(startup, gd::BodyDamageRules::default(), |r, t| {
                r.overlay_ini_text(t)
            })?,
            body_auto_particles: fold(startup, gd::BodyAutoParticleRules::default(), |r, t| {
                r.overlay_ini_text(t).map_err(|e| e.to_string())
            })?,
            combat_bonus: fold(startup, gd::CombatBonusRules::default(), |r, t| {
                r.overlay_ini_text(t)
            })?,
            tunnel_capacity: fold(startup, gd::TunnelCapacityRules::default(), |r, t| {
                r.overlay_ini_text(t).map_err(|e| e.to_string())
            })?
            .max_capacity,
            historic_damage_limit: fold(
                startup,
                gd::HistoricDamageLimitRules::default(),
                |r, t| r.overlay_ini_text(t).map_err(|e| e.to_string()),
            )?
            .frames,
            sell_percentage: fold(startup, gd::SellPercentageRules::default(), |r, t| {
                r.overlay_ini_text(t).map_err(|e| e.to_string())
            })?
            .percentage,
            armor: crate::assets::armor_content::armor_definitions_from_texts(&armor_texts)
                .map_err(invalid)?,
            terrain: crate::game_logic::terrain_definitions::parse_application_terrain_sources(
                &owned("Terrain.ini"),
            )
            .map_err(invalid)?,
            roads: crate::game_logic::terrain_definitions::parse_application_road_sources(&owned(
                "Roads.ini",
            ))
            .map_err(invalid)?,
            object_creation_lists: owned("ObjectCreationList.ini")
                .into_iter()
                .map(|(_, text)| text)
                .collect(),
        })
    }

    fn admit(&self, logic: &mut GameLogic) -> Result<(), String> {
        logic.admit_combat_bonus_baseline(self.combat_bonus.clone());
        logic.admit_tunnel_capacity_baseline(self.tunnel_capacity);
        logic.admit_historic_damage_limit(self.historic_damage_limit);
        logic.admit_sell_percentage(self.sell_percentage);
        logic.admit_armor_definitions(Arc::clone(&self.armor));
        logic.admit_terrain_definitions(Arc::clone(&self.terrain))?;
        logic.admit_terrain_road_definitions(self.roads.clone())?;
        logic.admit_ocl_application_sources(&self.object_creation_lists)?;
        logic.admit_body_damage_baseline(
            crate::game_logic::body_damage_rules::BodyDamagePolicy::Receiving(self.body_damage),
        );
        logic.admit_physics_rules_base(self.physics)?;
        logic.admit_power_bar_base(self.power_bar);
        logic.admit_body_auto_particle_baseline(self.body_auto_particles.clone());
        Ok(())
    }
}

/// Why the shared retail content could not be prepared.
#[derive(Debug)]
pub enum HarnessAssetError {
    /// Retail archives or the harness map are not installed.
    Missing(String),
    /// Retail content exists but could not be admitted.
    Invalid(String),
}

impl std::fmt::Display for HarnessAssetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(what) => write!(f, "retail assets missing: {what}"),
            Self::Invalid(what) => write!(f, "retail assets invalid: {what}"),
        }
    }
}

pub(crate) fn explicit_retail_install(path: &Path) -> Result<PathBuf, HarnessAssetError> {
    use game_engine::common::system::install_layout::find_file_case_insensitive;

    let root = path.canonicalize().map_err(|error| {
        HarnessAssetError::Missing(format!(
            "GENERALS_RETAIL_CONTENT_ROOT {} ({error})",
            path.display()
        ))
    })?;
    let root = if root
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("Data"))
    {
        root.parent().unwrap_or(&root).to_path_buf()
    } else {
        root
    };
    [
        root.join("Command & Conquer Generals Zero Hour"),
        root.join("Command and Conquer Generals Zero Hour"),
        root,
    ]
    .into_iter()
    .find(|install| {
        install.join("Data").is_dir() || find_file_case_insensitive(install, "INIZH.big").is_some()
    })
    .ok_or_else(|| HarnessAssetError::Missing(format!("Zero Hour install at {}", path.display())))
}

pub(crate) fn explicit_retail_map(install: &Path) -> Result<PathBuf, HarnessAssetError> {
    use game_engine::common::system::{
        archive_file_system::ArchiveFileSystem, install_layout::find_file_case_insensitive,
    };

    let loose_map = install.join(HARNESS_MAP_FILE);
    if loose_map.is_file() {
        return Ok(loose_map);
    }
    let maps = [install, &install.join("Data")]
        .into_iter()
        .find_map(|dir| find_file_case_insensitive(dir, "MapsZH.big"))
        .ok_or_else(|| {
            HarnessAssetError::Missing(format!(
                "{HARNESS_MAP} and MapsZH.big at {}",
                install.display()
            ))
        })?;
    let mut archive = ArchiveFileSystem::new();
    archive
        .open_archive_file(&maps.to_string_lossy())
        .map_err(|error| HarnessAssetError::Invalid(format!("{}: {error}", maps.display())))?;
    if !archive.does_file_exist(HARNESS_MAP_FILE) {
        return Err(HarnessAssetError::Missing(format!(
            "{HARNESS_MAP_FILE} in {}",
            maps.display()
        )));
    }
    // Keep the virtual path so the mounted world can resolve Map.ini and
    // other companions from the same directory inside the retail archives.
    Ok(PathBuf::from(HARNESS_MAP_FILE))
}

impl SharedSkirmishAssets {
    /// Read the retail definition sources and resolve [`HARNESS_MAP`].
    /// `GENERALS_RETAIL_CONTENT_ROOT` overrides automatic install discovery.
    pub fn load_retail() -> Result<Self, HarnessAssetError> {
        let (install_root, map_path) = match std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
            Some(root) => {
                let install = explicit_retail_install(Path::new(&root))?;
                let map = explicit_retail_map(&install)?;
                (Some(install), map)
            }
            None => {
                if let Some((install, map)) =
                    crate::map_frame_scenario::find_lone_eagle_install_and_map()
                {
                    (Some(install), map)
                } else {
                    let map = crate::map_frame_scenario::lone_eagle_map_path()
                        .ok_or_else(|| HarnessAssetError::Missing(format!("{HARNESS_MAP}.map")))?;
                    (None, PathBuf::from(map))
                }
            }
        };
        Ok(Self {
            definitions: RetailWorldDefinitions::load_from_install(install_root.as_deref())?,
            map_path,
        })
    }

    /// Path of the shared retail map.
    pub fn map_path(&self) -> &std::path::Path {
        &self.map_path
    }

    /// Root directory of the mounted retail install, if discovered.
    pub fn install_root(&self) -> Option<&std::path::Path> {
        self.definitions.install_root.as_deref()
    }

    /// Start a skirmish on an explicit map path (virtual archive or loose file).
    pub fn start_map(&self, map_path: &str, seed: u32) -> Result<HeadlessSkirmish, String> {
        let mut logic = self.definitions.boot_skirmish_world()?;
        let mut config = self.definitions.skirmish_config(map_path);
        config.random_seed = seed;
        logic.with_own_services_mut(|logic| -> Result<(), String> {
            apply_skirmish_config(logic, &config)?;
            if !logic.load_map(map_path) {
                return Err(format!("load_map failed for {map_path}"));
            }
            Ok(())
        })?;
        Ok(HeadlessSkirmish::from_prepared(logic))
    }

    fn match_config(&self, seed: u32) -> SkirmishMatchConfig {
        let mut config = self
            .definitions
            .skirmish_config(&self.map_path.to_string_lossy());
        config.random_seed = seed;
        config
    }

    pub(crate) fn prepare_skirmish(&self, seed: u32) -> Result<GameLogic, String> {
        let mut logic = self.definitions.boot_skirmish_world()?;
        logic.with_own_services_mut(|logic| -> Result<(), String> {
            apply_skirmish_config(logic, &self.match_config(seed))?;
            if !logic.load_map(&self.map_path.to_string_lossy()) {
                return Err(format!("load_map failed for {}", self.map_path.display()));
            }
            Ok(())
        })?;
        Ok(logic)
    }
}

impl RetailWorldDefinitions {
    pub(crate) fn skirmish_config(&self, map: &str) -> SkirmishMatchConfig {
        golden_skirmish_config_in(map, &self.player_templates)
    }

    /// A fresh receiving world with the same loose files and BIG archives as its INIs.
    pub(crate) fn new_mounted_world(&self) -> Result<GameLogic, String> {
        let shared_fs = self
            .mounted_file_system
            .get_or_init(|| {
                let bootstrap_app = Arc::new(ApplicationChannels::new());
                let mut file_system = bootstrap_app
                    .file_system
                    .lock()
                    .map_err(|error| format!("cannot lock the skirmish filesystem: {error}"))?;
                if let Some(install) = &self.install_root {
                    use game_engine::common::system::{
                        big_file_system::BigArchiveBackend, local_file_system::LocalFileSystem,
                    };
                    file_system
                        .ensure_backend(LocalFileSystem::new)
                        .add_search_path(install);
                    file_system
                        .ensure_backend(BigArchiveBackend::new)
                        .add_search_path(install);
                }
                crate::subsystem_manager::FileSystemSubsystem::mount_common_files(
                    &mut file_system,
                    &bootstrap_app,
                )
                .map_err(|error| error.to_string())?;
                drop(file_system);
                let shared_fs = Arc::clone(&bootstrap_app.file_system);
                Ok((bootstrap_app, shared_fs))
            })
            .as_ref()
            .map(|(_, fs)| Arc::clone(fs))
            .map_err(Clone::clone)?;
        let application = Arc::new(
            ApplicationChannels::with_shared_file_system(shared_fs).without_audio_output(),
        );
        Ok(GameLogic::in_application(&application))
    }

    pub(crate) fn load_for_verification() -> Result<Self, HarnessAssetError> {
        let root = match std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
            Some(root) => Some(explicit_retail_install(Path::new(&root))?),
            None => crate::map_frame_scenario::find_lone_eagle_retail_install(),
        };
        Self::load_from_install(root.as_deref())
    }

    /// Read the retail definition sources the application boot admits.
    pub fn load() -> Result<Self, HarnessAssetError> {
        Self::load_from_install(None)
    }

    pub(crate) fn load_from_install(install: Option<&Path>) -> Result<Self, HarnessAssetError> {
        // Owned parse scope: these catalogs are built here, then handed to
        // every instance by value; no instance's services observe the parse.
        let _scope = game_engine::common::common_services::CommonServicesScope::new();
        let startup = match install {
            Some(install) => StandaloneStartupSources::load_from_retail_install(install),
            None => load_standalone_startup_sources(),
        }
        .map_err(HarnessAssetError::Invalid)?;
        for file in [
            "GameData.ini",
            "PlayerTemplate.ini",
            "Locomotor.ini",
            "Multiplayer.ini",
            "Upgrade.ini",
        ] {
            if startup.definition_texts(file).next().is_none() {
                return Err(HarnessAssetError::Missing(file.into()));
            }
        }
        let invalid = |path: &str, error: &dyn std::fmt::Display| {
            HarnessAssetError::Invalid(format!("{path}: {error}"))
        };

        let mut game_data = CameraMovementRules::default();
        let mut energy = ProductionEnergyRules::default();
        for (path, text) in startup.definition_texts("GameData.ini") {
            game_data = game_data
                .overlay_ini_text(text)
                .map_err(|error| invalid(path, &error))?;
            energy = energy
                .overlay_ini_text(text)
                .map_err(|error| invalid(path, &error))?;
        }

        let rules = RetailLogicRules::read(&startup)?;

        // GameEngine.cpp:427 loads Rank.ini after Science.ini. Resolve the
        // awards against this installation, then copy the isolated parse
        // into each world just as the shell hands off its worker catalog.
        for (path, text) in startup.definition_texts("Rank.ini") {
            let mut ini = game_engine::common::ini::INI::new();
            ini.set_receiving_science_names(startup.sciences());
            ini.with_inline_source(text, |ini| ini.parse_current_file())
                .map_err(|error| invalid(path, &error))?;
        }
        let ranks = game_engine::common::common_services::common_services()
            .ini
            .gameplay_defs
            .read()
            .rank
            .clone();

        let mut player_templates = PlayerTemplateStore::new_owned();
        for (path, text) in startup.definition_texts("PlayerTemplate.ini") {
            player_templates
                .apply_source(text, INILoadType::Overwrite)
                .map_err(|error| invalid(path, &error))?;
        }

        let mut locomotors = LocomotorStore::new_owned();
        for (path, text) in startup.definition_texts("Locomotor.ini") {
            locomotors
                .apply_source(text)
                .map_err(|error| invalid(path, &error))?;
        }
        crate::game_logic::locomotor_bootstrap::seed_missing_host_locomotors(&mut locomotors);

        let mut multiplayer = MultiplayerSettings::new();
        for (path, text) in startup.definition_texts("Multiplayer.ini") {
            let mut ini = game_engine::common::ini::INI::new();
            ini.with_inline_source(text, |ini| {
                ini.parse_current_file_into_multiplayer_settings(&mut multiplayer)
            })
            .map_err(|error| invalid(path, &error))?;
        }
        let multiplayer = Arc::new(multiplayer);

        // GameEngine.cpp:468 initializes the three veterancy bits, then
        // applies Default/Upgrade.ini and Upgrade.ini in source order.
        let mut upgrade_definitions = game_engine::common::system::upgrade::UpgradeCenter::new();
        upgrade_definitions.init();
        for (path, text) in startup.definition_texts("Upgrade.ini") {
            crate::assets::ini_template_loader::load_upgrade_ini_text(
                &mut upgrade_definitions,
                text,
            )
            .map_err(|error| invalid(path, &error))?;
        }

        let mut ai_store = game_engine::common::ini::ini_ai_data::AIDataStore::default();
        for (path, text) in startup.definition_texts("AIData.ini") {
            let mut ini = game_engine::common::ini::INI::new();
            ini.set_owned_ai_data_store_target(ai_store);
            ini.set_receiving_science_names(startup.sciences());
            let result = ini.with_inline_source(text, |ini| ini.parse_current_file());
            ai_store = ini
                .take_owned_ai_data_store_target()
                .expect("AIData parse owns its draft store");
            result.map_err(|error| invalid(path, &error))?;
        }
        let ai_data = ai_store.get_active().cloned().unwrap_or_default();
        let mut crates = game_engine::common::ini::ParsedCrateSystem::new();
        for (path, text) in startup.crate_sources() {
            crates
                .apply_mixed_source(text)
                .map_err(|error| invalid(path, &error))?;
        }

        Ok(Self {
            install_root: install.map(Path::to_path_buf),
            startup_prototype: OnceLock::new(),
            mounted_file_system: OnceLock::new(),
            startup,
            game_data,
            energy,
            rules,
            ranks,
            player_templates,
            locomotors,
            multiplayer,
            upgrade_definitions,
            ai_data,
            crates,
        })
    }

    /// Admit these definitions into a fresh world in CnCGameEngine boot
    /// order, before NewGame (C++ GameEngine::init, GameEngine.cpp:428-458).
    pub fn admit(&self, logic: &mut GameLogic) -> Result<(), String> {
        self.admit_with_startup(logic, || self.startup.admit())
    }

    /// Repeated matches share the pristine parse. Each match forks its mutable
    /// module data after installing its own baselines and before map overrides.
    pub(crate) fn boot_skirmish_world(&self) -> Result<GameLogic, String> {
        let mut logic = self.new_mounted_world()?;
        logic.with_own_services_mut(|logic| {
            self.admit_with_startup(logic, || {
                self.startup_prototype
                    .get_or_init(|| self.startup.admit())
                    .clone()
            })
        })?;
        Ok(logic)
    }

    fn admit_with_startup(
        &self,
        logic: &mut GameLogic,
        startup: impl FnOnce() -> Result<crate::assets::ReceivingStartupContent, String>,
    ) -> Result<(), String> {
        logic.admit_camera_application_movement(self.game_data);
        // The application boot admits GameData's energy rules before any
        // build; without them every calcTimeToBuild hits the 0.01 floor.
        logic.admit_production_energy_base(self.energy);
        // Boot order (boot.rs): GameData baselines, Armor, Terrain,
        // Roads and OCL before any object content is admitted.
        self.rules.admit(logic)?;
        logic.admit_locomotor_definitions(self.locomotors.clone())?;
        logic
            .services
            .world_services
            .common()
            .ini
            .gameplay_defs
            .write()
            .rank = self.ranks.clone();
        logic.admit_startup_content(startup()?)?;
        logic.admit_player_template_definitions(self.player_templates.clone())?;
        logic.definitions.player_setup.multiplayer_definitions =
            Some(Arc::clone(&self.multiplayer));
        logic.definitions.map_definitions.upgrade_definition_base =
            self.upgrade_definitions.clone();
        logic.definitions.map_definitions.upgrade_definitions = self.upgrade_definitions.clone();
        logic.set_ai_definition_base(self.ai_data.clone());
        logic
            .services
            .world_services
            .common()
            .ini
            .gameplay_defs
            .write()
            .crate_system = self.crates.clone();
        Ok(())
    }

    /// Only the lobby catalogs (PlayerTemplate.ini, Multiplayer.ini) for a
    /// world whose Object content a fixture authored itself, so a Skirmish
    /// slot can resolve its retail faction (GameLogic.cpp:1318-1319).
    pub fn admit_lobby_catalogs(&self, logic: &mut GameLogic) -> Result<(), String> {
        logic.admit_player_template_definitions(self.player_templates.clone())?;
        logic.definitions.player_setup.multiplayer_definitions =
            Some(Arc::clone(&self.multiplayer));
        Ok(())
    }
}

impl HeadlessSkirmish {
    /// Boot-admitted rules this world does not hold at their shared retail
    /// value (GameData physics/power bar/sell/tunnel, Armor, Terrain).
    pub fn retail_rule_mismatches(&self, assets: &SharedSkirmishAssets) -> Vec<&'static str> {
        let rules = &assets.definitions.rules;
        let logic = &self.logic;
        let mut wrong = Vec::new();
        if logic.physics_rules_baseline() != rules.physics {
            wrong.push("physics");
        }
        if logic.power_bar_baseline() != rules.power_bar {
            wrong.push("power bar");
        }
        if logic.rules.combat_rules.session_sell_percentage != rules.sell_percentage {
            wrong.push("sell percentage");
        }
        if logic.effective_tunnel_capacity() != usize::try_from(rules.tunnel_capacity).unwrap_or(0)
        {
            wrong.push("tunnel capacity");
        }
        // A map's Map.ini may overlay rows (map_settings), never drop them.
        if logic
            .current_armor_definitions()
            .map_or(0, |armor| armor.len())
            < rules.armor.len()
        {
            wrong.push("armor");
        }
        if rules.armor.is_empty() {
            wrong.push("retail armor catalog empty");
        }
        if rules.object_creation_lists.is_empty() {
            wrong.push("retail ObjectCreationList missing");
        }
        wrong
    }
}

#[cfg(test)]
mod retail_root_tests {
    use super::*;

    #[test]
    fn retail_world_ranks_resolve_with_their_own_sciences() {
        let definitions = RetailWorldDefinitions::load_for_verification().unwrap();
        let world = definitions.boot_skirmish_world().unwrap();
        let catalog = world.services.world_services.common().ini.rank_handle();
        {
            let ranks = catalog.read();
            assert_eq!(ranks.get_rank_level_count(), 5);
            let award = &ranks.get_rank_info(2).unwrap().sciences_granted;
            assert!(!award.is_empty());
            let sciences = definitions.startup.sciences();
            assert!(award.iter().all(|&id| sciences.name(id).is_some()));
        }
        catalog.write().init();
        assert!(catalog.read().is_empty());
        assert_eq!(definitions.ranks.get_rank_level_count(), 5);
    }

    #[test]
    fn explicit_retail_root_preserves_the_selected_install() {
        let content = tempfile::tempdir().unwrap();
        let install = content.path().join("Command & Conquer Generals Zero Hour");
        let data = install.join("Data");
        std::fs::create_dir_all(&data).unwrap();
        let selected_install = install.canonicalize().unwrap();
        for candidate in [content.path(), &install, &data] {
            assert_eq!(
                explicit_retail_install(candidate).unwrap(),
                selected_install
            );
        }
        assert!(explicit_retail_install(&content.path().join("absent")).is_err());
        assert!(explicit_retail_map(&install).is_err());
        let loose_map = install.join(HARNESS_MAP_FILE);
        std::fs::create_dir_all(loose_map.parent().unwrap()).unwrap();
        std::fs::write(&loose_map, []).unwrap();
        assert_eq!(explicit_retail_map(&install).unwrap(), loose_map);

        let archive_only = content.path().join("archive-only");
        std::fs::create_dir(&archive_only).unwrap();
        std::fs::write(archive_only.join("inizh.big"), []).unwrap();
        assert_eq!(
            explicit_retail_install(&archive_only).unwrap(),
            archive_only.canonicalize().unwrap()
        );
    }
}
