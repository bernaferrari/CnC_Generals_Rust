//! Experimental in-process headless skirmish harness.
//!
//! Definition sources are shared, while each instance owns a `GameLogic` and
//! publishes its services for startup and updates. This does not establish
//! isolation of the remaining ambient engine state. In particular, running
//! the harness concurrently is an isolation probe, not a guarantee.
//!
//! The Rust logic CRC is a partial determinism witness, not the retail C++
//! checksum or a complete representation of game state.

mod ai_match;

use crate::cnc_game_engine::{StandaloneStartupSources, load_standalone_startup_sources};
use crate::game_logic::GameLogic;
use crate::skirmish_config::{SkirmishMatchConfig, apply_skirmish_config, golden_skirmish_config_in};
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
    definitions: RetailWorldDefinitions,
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
            power_bar: fold(startup, gd::PowerBarRules::default(), |r, t| r.overlay_ini_text(t))?,
            body_damage: fold(startup, gd::BodyDamageRules::default(), |r, t| r.overlay_ini_text(t))?,
            body_auto_particles: fold(startup, gd::BodyAutoParticleRules::default(), |r, t| {
                r.overlay_ini_text(t).map_err(|e| e.to_string())
            })?,
            combat_bonus: fold(startup, gd::CombatBonusRules::default(), |r, t| r.overlay_ini_text(t))?,
            tunnel_capacity: fold(startup, gd::TunnelCapacityRules::default(), |r, t| {
                r.overlay_ini_text(t).map_err(|e| e.to_string())
            })?
            .max_capacity,
            historic_damage_limit: fold(startup, gd::HistoricDamageLimitRules::default(), |r, t| {
                r.overlay_ini_text(t).map_err(|e| e.to_string())
            })?
            .frames,
            sell_percentage: fold(startup, gd::SellPercentageRules::default(), |r, t| {
                r.overlay_ini_text(t).map_err(|e| e.to_string())
            })?
            .percentage,
            armor: crate::cnc_game_engine::armor_definitions_from_texts(&armor_texts).map_err(invalid)?,
            terrain: crate::game_logic::terrain_definitions::parse_application_terrain_sources(&owned("Terrain.ini"))
                .map_err(invalid)?,
            roads: crate::game_logic::terrain_definitions::parse_application_road_sources(&owned("Roads.ini"))
                .map_err(invalid)?,
            object_creation_lists: owned("ObjectCreationList.ini").into_iter().map(|(_, text)| text).collect(),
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
            HarnessAssetError::Missing(format!("{HARNESS_MAP} and MapsZH.big at {}", install.display()))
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
                if let Some((install, map)) = crate::map_frame_scenario::find_lone_eagle_install_and_map() {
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
        let mut config = self.definitions.skirmish_config(&self.map_path.to_string_lossy());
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
            .ini.gameplay_defs.read().rank.clone();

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
            crates.apply_mixed_source(text).map_err(|error| invalid(path, &error))?;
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
                self.startup_prototype.get_or_init(|| self.startup.admit()).clone()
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
        logic.services.world_services.common().ini.gameplay_defs.write().rank = self.ranks.clone();
        logic.admit_startup_content(startup()?)?;
        logic.admit_player_template_definitions(self.player_templates.clone())?;
        logic.definitions.player_setup.multiplayer_definitions = Some(Arc::clone(&self.multiplayer));
        logic.definitions.map_definitions.upgrade_definition_base = self.upgrade_definitions.clone();
        logic.definitions.map_definitions.upgrade_definitions = self.upgrade_definitions.clone();
        logic.set_ai_definition_base(self.ai_data.clone());
        logic.services.world_services.common().ini.gameplay_defs.write().crate_system = self.crates.clone();
        Ok(())
    }

    /// Only the lobby catalogs (PlayerTemplate.ini, Multiplayer.ini) for a
    /// world whose Object content a fixture authored itself, so a Skirmish
    /// slot can resolve its retail faction (GameLogic.cpp:1318-1319).
    pub fn admit_lobby_catalogs(&self, logic: &mut GameLogic) -> Result<(), String> {
        logic.admit_player_template_definitions(self.player_templates.clone())?;
        logic.definitions.player_setup.multiplayer_definitions = Some(Arc::clone(&self.multiplayer));
        Ok(())
    }
}

/// Inputs that identify one instance's match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkirmishSpec {
    /// Unsigned bit pattern passed as C++ GameInfo's seed
    /// (`InitGameLogicRandom`).
    pub seed: u32,
    /// Logic frames to run after map load.
    pub frames: u32,
    /// Issue the scripted human orders ([`HumanOrders`]) for the human slot.
    pub human_orders: bool,
}

/// Real gameplay input for the golden config's human USA slot (player 0),
/// issued through the same `GameLogic::queue_command` path the UI uses:
/// before frame 1 the Command Center queues a Dozer (C++ MSG_QUEUE_UNIT_CREATE)
/// and the starting Dozer is ordered to build a Power Plant beside it (C++
/// MSG_DOZER_CONSTRUCT). The GLA slot is driven by its own skirmish AI.
pub struct HumanOrders;

impl HumanOrders {
    pub const PLAYER: u32 = 0;
    pub const PRODUCED_UNIT: &'static str = "AmericaVehicleDozer";
    pub const STRUCTURE: &'static str = "AmericaPowerPlant";
}

/// A bounded observation of one world, not a complete simulation snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkirmishObservation {
    pub frame: u32,
    pub logic_crc: u32,
    pub object_count: usize,
    pub players: Vec<(u32, u32, usize)>,
    /// Match seed and the logic stream's current C++ ADC state words.
    pub base_seed: u32,
    pub random_state: [u32; 6],
    /// FNV-1a over every registered object's id, template, owner, quantized
    /// position and health: catches gameplay divergence the CRC does not cover.
    pub world_digest: u64,
}

/// Initial observation and one observation after each logic step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkirmishTrace {
    pub spec: SkirmishSpec,
    pub initial: SkirmishObservation,
    pub frames: Vec<SkirmishObservation>,
}

/// A headless game instance with its own `GameLogic`.
pub struct HeadlessSkirmish {
    logic: GameLogic,
}

impl HeadlessSkirmish {
    /// Admit the shared content into a fresh world and start the skirmish.
    /// Must run on the thread that will drive the instance.
    pub fn start(assets: &SharedSkirmishAssets, seed: u32) -> Result<Self, String> {
        Ok(Self::from_prepared(assets.prepare_skirmish(seed)?))
    }

    /// Pin movement and combat timing for a reference run before the first
    /// logic tick. Ordinary runs use the build's configured rules.
    pub fn start_with_motion_rules(
        assets: &SharedSkirmishAssets,
        seed: u32,
        rules: generals_sim::world_rules::MotionRules,
    ) -> Result<Self, String> {
        let mut logic = assets.prepare_skirmish(seed)?;
        logic.apply_motion_rules(rules);
        Ok(Self::from_prepared(logic))
    }

    fn from_prepared(logic: GameLogic) -> Self {
        let mut game = Self { logic };
        // Hand out the world after its first logic frame, when a player first
        // has control: C++ DozerAIUpdate::getMostRecentCommand only selects a
        // task whose m_taskOrderFrame is above 0, so a frame-0 order is inert.
        game.advance();
        game
    }

    /// The instance's world, for read-only observation between frames.
    pub fn logic(&self) -> &GameLogic {
        &self.logic
    }

    /// Full authority for scenario authors and integration fixtures only.
    #[cfg(feature = "scenario-authoring")]
    pub fn scenario_logic_mut(&mut self) -> &mut GameLogic {
        &mut self.logic
    }

    /// Capture offers against the same world that will receive the commands.
    pub fn build_command_frame(
        &mut self,
        player: u32,
        selected: Vec<crate::game_logic::ObjectId>,
    ) -> Result<crate::presentation_frame::CommandFrame, String> {
        crate::presentation_frame::CommandFrame::capture(&mut self.logic, player, selected)
    }

    pub fn destroy_object(&mut self, id: crate::game_logic::ObjectId) -> generals_sim::GameLogicResult<()> {
        self.logic.destroy_object(id)
    }

    /// Build a frozen presentation frame on this instance's own services scope.
    pub fn build_presentation_frame(
        &mut self,
        local_player_id: u32,
    ) -> Result<crate::presentation_frame::PresentationFrame, String> {
        self.logic.with_own_services_mut(|logic| {
            crate::presentation_frame::PresentationFrame::try_build_from_logic(
                logic,
                local_player_id,
            )
        })
    }

    /// Authored default build placement angle (radians) for a structure template.
    pub fn placement_orientation(&self, template_name: &str) -> f32 {
        self.logic.placement_preview_facts(template_name).0
    }

    /// Advance one logic frame.
    pub fn advance(&mut self) {
        self.logic.with_own_services_mut(GameLogic::update);
    }

    /// Partial Rust logic checksum (not the retail C++ checksum).
    pub fn logic_crc(&self) -> u32 {
        self.logic.logic_crc()
    }

    /// Advance one logic frame and return the logic CRC after it.
    pub fn step(&mut self) -> u32 {
        self.advance();
        self.logic_crc()
    }

    /// `(player id, supplies, live objects owned)` in player-id order.
    pub fn player_summary(&self) -> Vec<(u32, u32, usize)> {
        let mut players: Vec<_> = self.logic.get_players().values().collect();
        players.sort_unstable_by_key(|player| player.id);
        players
            .into_iter()
            .map(|player| {
                let owned = self
                    .logic
                    .host_objects()
                    .registered_values()
                    .filter(|object| object.owner_player_id == Some(player.id))
                    .count();
                (player.id, player.resources.supplies, owned)
            })
            .collect()
    }

    pub fn frame(&self) -> u32 {
        self.logic.get_frame()
    }

    pub fn object_count(&self) -> usize {
        self.logic.host_objects().registered_len()
    }

    /// Observe owned state without advancing the simulation. This intentionally
    /// covers only the listed fields and the partial Rust logic checksum.
    pub fn observe(&self) -> SkirmishObservation {
        SkirmishObservation {
            frame: self.frame(),
            logic_crc: self.logic_crc(),
            object_count: self.object_count(),
            players: self.player_summary(),
            base_seed: self.logic.timing.logic_base_seed,
            random_state: self.logic.timing.logic_random.seed_words(),
            world_digest: self.world_digest(),
        }
    }

    fn world_digest(&self) -> u64 {
        fn mix(hash: &mut u64, bytes: &[u8]) {
            for byte in bytes {
                *hash ^= u64::from(*byte);
                *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        let mut objects: Vec<_> = self.logic.host_objects().registered_values().collect();
        objects.sort_unstable_by_key(|object| object.id.0);
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for object in objects {
            let position = object.get_position();
            mix(&mut hash, &object.id.0.to_le_bytes());
            mix(&mut hash, object.get_template().name.as_bytes());
            mix(&mut hash, &object.owner_player_id.unwrap_or(u32::MAX).to_le_bytes());
            for axis in [position.x, position.y, position.z] {
                mix(&mut hash, &((axis * 16.0).round() as i64).to_le_bytes());
            }
            mix(&mut hash, &((object.health_fraction() * 1024.0).round() as i32).to_le_bytes());
        }
        hash
    }

    /// `true` when `point` (ground plane x/z) lies inside `id`'s footprint.
    pub fn footprint_contains(&self, id: crate::game_logic::ObjectId, point: glam::Vec3) -> Option<bool> {
        let object = self.logic.host_objects().lookup(&id)?;
        let center = object.get_position();
        let shape = object.geometry_info();
        let (dx, dz) = (point.x - center.x, point.z - center.z);
        Some(match shape.geom_type {
            crate::game_logic::HostGeometryType::Box => {
                let (sin, cos) = object.get_orientation().sin_cos();
                let along = dx * cos + dz * sin;
                let across = -dx * sin + dz * cos;
                along.abs() < shape.major_radius && across.abs() < shape.minor_radius
            }
            _ => dx * dx + dz * dz < shape.major_radius * shape.major_radius,
        })
    }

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
        if logic.effective_tunnel_capacity() != usize::try_from(rules.tunnel_capacity).unwrap_or(0) {
            wrong.push("tunnel capacity");
        }
        // A map's Map.ini may overlay rows (map_settings), never drop them.
        if logic.current_armor_definitions().map_or(0, |armor| armor.len()) < rules.armor.len() {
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

    /// `(id, under construction, construction fraction)` of `player`'s `name` objects.
    pub fn construction(&self, player: u32, name: &str) -> Vec<(crate::game_logic::ObjectId, bool, f32)> {
        let mut sites: Vec<_> = self
            .logic
            .host_objects()
            .registered_values()
            .filter(|object| object.owner_player_id == Some(player))
            .filter(|object| object.get_template().name.eq_ignore_ascii_case(name))
            .map(|object| (object.id, object.status.under_construction, object.work.construction.percent))
            .collect();
        sites.sort_unstable_by_key(|site| site.0.0);
        sites
    }

    /// Authored `BuildTime` seconds of the loaded `name` template.
    pub fn template_build_seconds(&self, name: &str) -> Option<f32> {
        self.logic.definitions.templates.get(name).map(|template| template.construction.build_time)
    }

    /// GameData `(LowEnergyPenaltyModifier, MinLowEnergyProductionSpeed,
    /// MaxLowEnergyProductionSpeed)` admitted to this world.
    pub fn energy_rules(&self) -> (f32, f32, f32) {
        let rules = self.logic.production_energy_rules();
        (rules.penalty, rules.min_speed, rules.max_speed)
    }

    /// C++ `Energy::getEnergySupplyRatio` of `player` now.
    pub fn energy_supply_ratio(&self, player: u32) -> Option<f32> {
        let frame = self.frame();
        self.logic.get_players().get(&player).map(|p| p.energy_supply_ratio_at(frame))
    }

    /// Live objects of `player` whose template is `name`.
    pub fn owned_ids(&self, player: u32, name: &str) -> Vec<crate::game_logic::ObjectId> {
        let mut ids: Vec<_> = self
            .logic
            .host_objects()
            .registered_values()
            .filter(|object| object.owner_player_id == Some(player))
            .filter(|object| object.get_template().name.eq_ignore_ascii_case(name))
            .map(|object| object.id)
            .collect();
        ids.sort_unstable_by_key(|id| id.0);
        ids
    }

    /// Queue `command_type` for `player` from `selected` (deterministic id/time).
    pub fn issue(
        &mut self,
        player: u32,
        command_id: u32,
        selected: Vec<crate::game_logic::ObjectId>,
        command_type: crate::command_system::CommandType,
    ) {
        self.logic.queue_command(crate::command_system::GameCommand {
            command_type,
            player_id: player,
            command_id,
            timestamp: std::time::SystemTime::UNIX_EPOCH,
            selected_units: selected,
            modifier_keys: Default::default(),
        });
    }

    /// Issue [`HumanOrders`]; errors when the map start lacks the units.
    pub fn issue_human_orders(&mut self) -> Result<(), String> {
        use crate::command_system::CommandType;
        if self.frame() == 0 {
            return Err("orders issued on logic frame 0 are never selected by DozerAIUpdate".into());
        }
        let player = HumanOrders::PLAYER;
        let center = *self
            .owned_ids(player, "AmericaCommandCenter")
            .first()
            .ok_or("human slot has no AmericaCommandCenter")?;
        let dozer = *self
            .owned_ids(player, HumanOrders::PRODUCED_UNIT)
            .first()
            .ok_or("human slot has no starting AmericaVehicleDozer")?;
        let center_at = self
            .logic
            .host_objects()
            .registered_values()
            .find(|object| object.id == center)
            .map(|object| object.get_position())
            .ok_or("command center vanished")?;
        self.issue(player, 1, vec![center], CommandType::QueueUnitCreate {
            template_name: HumanOrders::PRODUCED_UNIT.into(),
            quantity: 1,
        });
        // First legal pad on rings around the Command Center (ground plane is
        // x/z), checked by the same C++ isLocationLegalToBuild residual the
        // placement UI uses.
        let site = (1..=8)
            .flat_map(|ring| {
                let distance = 40.0 + ring as f32 * 15.0;
                (0..12).map(move |step| {
                    let angle = step as f32 * std::f32::consts::TAU / 12.0;
                    glam::Vec3::new(angle.cos() * distance, 0.0, angle.sin() * distance)
                })
            })
            .map(|offset| center_at + offset)
            .find(|site| {
                self.logic.legal_build_code_at_for_builder(
                    crate::game_logic::Team::USA,
                    *site,
                    HumanOrders::STRUCTURE,
                    Some(dozer),
                ) == crate::game_logic::host_production_buildable_command_residual::LBC_OK
            })
            .ok_or("no legal Power Plant pad near the human Command Center")?;
        self.issue(player, 2, vec![dozer], CommandType::DozerConstruct {
            template_name: HumanOrders::STRUCTURE.into(),
            location: site,
            // Match the authored angle used by legal_build_code_at_for_builder.
            orientation: self.logic.placement_preview_facts(HumanOrders::STRUCTURE).0,
        });
        Ok(())
    }
}

#[cfg(test)]
mod powered_save_tests;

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
            assert_eq!(explicit_retail_install(candidate).unwrap(), selected_install);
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

/// Run one instance to completion on the calling thread.
pub fn run_headless_skirmish(
    assets: &SharedSkirmishAssets,
    spec: SkirmishSpec,
) -> Result<SkirmishTrace, String> {
    let mut game = HeadlessSkirmish::start(assets, spec.seed)?;
    let initial = game.observe();
    if spec.human_orders {
        game.issue_human_orders()?;
    }
    let mut frames = Vec::with_capacity(spec.frames as usize);
    for _ in 0..spec.frames {
        let previous = game.frame();
        game.advance();
        let actual = game.frame();
        if actual != previous.wrapping_add(1) {
            return Err(format!("expected one logic frame after {previous}, reached {actual}"));
        }
        frames.push(game.observe());
    }
    Ok(SkirmishTrace { spec, initial, frames })
}

/// Run specs on separate threads; results keep spec order.
/// A panicking instance is reported as an error for that instance only.
pub fn run_parallel_skirmishes(
    assets: &SharedSkirmishAssets,
    specs: &[SkirmishSpec],
) -> Vec<Result<SkirmishTrace, String>> {
    // Hold workers until all spawn attempts have completed. Unlike a barrier,
    // this also releases existing workers if spawning another thread fails.
    let start = parking_lot::RwLock::new(());
    let gate = start.write();
    std::thread::scope(|scope| {
        let handles: Vec<_> = specs
            .iter()
            .enumerate()
            .map(|(index, &spec)| {
                let start = &start;
                std::thread::Builder::new()
                    .name(format!("skirmish-{index}"))
                    .stack_size(HARNESS_THREAD_STACK)
                    .spawn_scoped(scope, move || {
                        drop(start.read());
                        run_headless_skirmish(assets, spec)
                    })
            })
            .collect();
        drop(gate);
        handles
            .into_iter()
            .enumerate()
            .map(|(index, handle)| {
                let handle = handle.map_err(|error| format!("could not start instance {index}: {error}"))?;
                handle.join().unwrap_or_else(|payload| {
                    Err(format!("instance panicked: {}", panic_message(&*payload)))
                })
            })
            .collect()
    })
}

/// Debug builds recurse deeply through map load and AI; match the main thread.
pub(crate) const HARNESS_THREAD_STACK: usize = 64 * 1024 * 1024;

pub(crate) fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_string()))
        .unwrap_or_else(|| "<non-string panic>".into())
}

/// Initialize a standalone world with real application-selected definitions.
/// Like the application boot (C++ GameEngine::init loads GameData.ini before
/// any map), this admits the GameData baselines, PlayerTemplate, Locomotor,
/// Multiplayer, Armor, Terrain, Roads, OCL and Upgrade catalogs with the Object INI;
/// a world holding only Objects has PartitionCellSize 0 (GlobalData.cpp:679)
/// and cannot partition a retail map.
pub fn start_standalone_game(
    world: &mut crate::game_logic::GameLogic,
    mode: crate::game_logic::GameMode,
) -> Result<(), String> {
    let definitions =
        RetailWorldDefinitions::load().map_err(|error| error.to_string())?;
    world.with_own_services_mut(|world| definitions.admit(world))?;
    world.start_new_game(mode)
}
