//! Per-instance INI definition stores (C++ TheXxx registries on TheGameEngine).
//!
//! Owned by [`super::common_services::CommonServices`]. Free-function bridges
//! read the published instance via `common_services().ini`.
//!
//! Unsealed registries are grouped into four domain locks ([`UiIniDefs`],
//! [`WorldIniDefs`], [`GameplayIniDefs`], [`AssetIniDefs`]) to cut per-engine
//! `RwLock` count from 40 to 7 while keeping sealed, forbidden-caller, or
//! independently shared catalogs on their own locks.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use parking_lot::RwLock as ParkingRwLock;

use crate::common::ini::ini::BlockParse;
use crate::common::ini::ini_animation::Anim2DCollection;
use crate::common::ini::ini_audio_settings::AudioSettings;
use crate::common::ini::ini_campaign::CampaignStore;
use crate::common::ini::ini_challenge_generals::{ChallengeGenerals, ChallengeGeneralsLoadError};
use crate::common::ini::ini_command_button::ControlBar;
use crate::common::ini::ini_command_map::MetaMap;
use crate::common::ini::ini_command_set::CommandSetManager;
use crate::common::ini::ini_control_bar_scheme::ControlBarSchemeManager;
use crate::common::ini::ini_crate::ParsedCrateSystem;
use crate::common::ini::ini_damage_fx::DamageFXStore;
use crate::common::ini::ini_draw_group_info::DrawGroupInfo;
use crate::common::ini::ini_eva_event::EvaEventStore;
use crate::common::ini::ini_fx_list::FXListStore;
use crate::common::ini::ini_game_lod::GameLODManager;
use crate::common::ini::ini_header_template::HeaderTemplateManager;
use crate::common::ini::ini_in_game_ui::InGameUISettings;
use crate::common::ini::ini_language::GlobalLanguage;
use crate::common::ini::ini_locomotor::LocomotorStore;
use crate::common::ini::ini_map_cache::MapCache;
use crate::common::ini::ini_map_data::MapData;
use crate::common::ini::ini_mapped_image::ImageCollection;
use crate::common::ini::ini_misc_audio::MiscAudio;
use crate::common::ini::ini_model::ModelManager;
use crate::common::ini::ini_mouse::{CursorInfo, MouseSettings};
use crate::common::ini::ini_multiplayer::MultiplayerSettings;
use crate::common::ini::ini_object::ObjectDefinition;
use crate::common::ini::ini_particle_sys::ParticleSystemManager;
use crate::common::ini::ini_rank::RankInfoStore;
use crate::common::ini::ini_road::TerrainRoadCollection;
use crate::common::ini::ini_science::ScienceStore;
use crate::common::ini::ini_special_power::SpecialPowerStore;
use crate::common::ini::ini_terrain::TerrainTypes;
use crate::common::ini::ini_terrain_bridge::TerrainRoads;
use crate::common::ini::ini_video::VideoPlayer;
use crate::common::ini::ini_weapon::WeaponStore;
use crate::common::ini::ini_weather::WeatherSetting;
use crate::common::ini::ini_window_transition::WindowTransitionStore;
use crate::common::owned_lock::ProjectedRwLock;
use crate::common::rts::player_template::PlayerTemplateStore;
use crate::common::rts::science::ScienceStore as RtsScienceStore;
use crate::common::rts::special_power::SpecialPowerStore as RtsSpecialPowerStore;

/// UI / shell / command INI definitions sharing one per-instance lock.
pub struct UiIniDefs {
    pub anim2d: Anim2DCollection,
    pub draw_group_info: DrawGroupInfo,
    pub global_language: GlobalLanguage,
    pub header_template: HeaderTemplateManager,
    pub in_game_ui: InGameUISettings,
    pub window_transition: WindowTransitionStore,
    pub meta_map: MetaMap,
    pub mouse: MouseSettings,
    pub cursor_info: HashMap<String, CursorInfo>,
    pub mapped_image: ImageCollection,
    pub campaign: CampaignStore,
    pub control_bar: ControlBar,
    pub command_set: CommandSetManager,
    pub control_bar_scheme: ControlBarSchemeManager,
}

impl Default for UiIniDefs {
    fn default() -> Self {
        Self {
            anim2d: Anim2DCollection::new(),
            draw_group_info: DrawGroupInfo::new(),
            global_language: GlobalLanguage::new(),
            header_template: HeaderTemplateManager::new(),
            in_game_ui: InGameUISettings::default(),
            window_transition: WindowTransitionStore::new(),
            meta_map: MetaMap::new(),
            mouse: MouseSettings::new(),
            cursor_info: HashMap::new(),
            mapped_image: ImageCollection::new(),
            campaign: CampaignStore::new(),
            control_bar: ControlBar::new(),
            command_set: CommandSetManager::new(),
            control_bar_scheme: ControlBarSchemeManager::new(),
        }
    }
}

/// World / terrain / map / object-parser INI definitions sharing one per-instance lock.
pub struct WorldIniDefs {
    pub terrain_types: TerrainTypes,
    pub terrain_roads: TerrainRoads,
    pub road: TerrainRoadCollection,
    pub weather: Option<WeatherSetting>,
    pub map_data: MapData,
    pub map_cache: MapCache,
    pub object_definitions: HashMap<String, ObjectDefinition>,
    pub locomotor: LocomotorStore,
}

impl Default for WorldIniDefs {
    fn default() -> Self {
        Self {
            terrain_types: TerrainTypes::new(),
            terrain_roads: TerrainRoads::new(),
            road: TerrainRoadCollection::new(),
            weather: None,
            map_data: MapData::new(),
            map_cache: MapCache::new(),
            object_definitions: HashMap::new(),
            locomotor: LocomotorStore::new(),
        }
    }
}

/// Gameplay rule INI definitions sharing one per-instance lock.
pub struct GameplayIniDefs {
    pub crate_system: ParsedCrateSystem,
    pub eva: EvaEventStore,
    pub multiplayer: MultiplayerSettings,
    pub rank: RankInfoStore,
    pub rts_science: RtsScienceStore,
    pub rts_special_power: RtsSpecialPowerStore,
    pub damage_fx: DamageFXStore,
    pub weapon: WeaponStore,
}

impl Default for GameplayIniDefs {
    fn default() -> Self {
        Self {
            crate_system: ParsedCrateSystem::new(),
            eva: EvaEventStore::new(),
            multiplayer: MultiplayerSettings::new(),
            rank: RankInfoStore::new(),
            rts_science: RtsScienceStore::new(),
            rts_special_power: RtsSpecialPowerStore::new(),
            damage_fx: DamageFXStore::new(),
            weapon: WeaponStore::new(),
        }
    }
}

/// Audio / visual / special-power asset INI definitions sharing one per-instance lock.
pub struct AssetIniDefs {
    pub audio_settings: AudioSettings,
    pub misc_audio: MiscAudio,
    pub model_manager: ModelManager,
    pub particle_system: ParticleSystemManager,
    pub special_power: SpecialPowerStore,
    pub science: ScienceStore,
}

impl Default for AssetIniDefs {
    fn default() -> Self {
        Self {
            audio_settings: AudioSettings::new(),
            misc_audio: MiscAudio::default(),
            model_manager: ModelManager::new(),
            particle_system: ParticleSystemManager::new(),
            special_power: SpecialPowerStore::new(),
            science: ScienceStore::new(),
        }
    }
}

/// INI / definition registries owned by one game instance.
pub struct IniStores {
    pub ui_defs: Arc<ParkingRwLock<UiIniDefs>>,
    pub world_defs: Arc<ParkingRwLock<WorldIniDefs>>,
    pub gameplay_defs: Arc<ParkingRwLock<GameplayIniDefs>>,
    pub asset_defs: Arc<ParkingRwLock<AssetIniDefs>>,
    // Kept separate due to sealed/reentrant callers or independent Arc sharing:
    /// Runtime-registered INI block parsers (client overlays). Kept off
    /// `world_defs` so holding a write lock on a world registry (e.g.
    /// `TerrainTypes`) cannot deadlock `INI::find_block_parser`.
    pub extra_block_parsers: ParkingRwLock<Vec<BlockParse>>,
    pub video_player: Arc<parking_lot::Mutex<VideoPlayer>>,
    pub fx_list: Arc<ParkingRwLock<FXListStore>>,
    pub game_lod: Arc<ParkingRwLock<GameLODManager>>,
    pub player_template: Arc<ParkingRwLock<PlayerTemplateStore>>,
    /// Map-cache display-name text provider (GameTextManager bridge).
    pub game_text_provider: Mutex<Option<Arc<dyn Fn(&str) -> Option<String> + Send + Sync>>>,
    /// Authored ChallengeMode.ini personas (C++ TheChallengeGenerals table).
    pub challenge_generals:
        OnceLock<Result<(String, Arc<ChallengeGenerals>), ChallengeGeneralsLoadError>>,
}

impl Default for IniStores {
    fn default() -> Self {
        Self {
            ui_defs: Arc::new(ParkingRwLock::new(UiIniDefs::default())),
            world_defs: Arc::new(ParkingRwLock::new(WorldIniDefs::default())),
            gameplay_defs: Arc::new(ParkingRwLock::new(GameplayIniDefs::default())),
            asset_defs: Arc::new(ParkingRwLock::new(AssetIniDefs::default())),
            extra_block_parsers: ParkingRwLock::new(Vec::new()),
            video_player: Arc::new(parking_lot::Mutex::new(VideoPlayer::new())),
            fx_list: Arc::new(ParkingRwLock::new(FXListStore::new())),
            game_lod: Arc::new(ParkingRwLock::new(GameLODManager::new())),
            player_template: Arc::new(ParkingRwLock::new(PlayerTemplateStore::new())),
            game_text_provider: Mutex::new(None),
            challenge_generals: OnceLock::new(),
        }
    }
}

impl IniStores {
    pub fn new() -> Self {
        Self::default()
    }

    // --- UI group projections ---
    pub fn anim2d_handle(&self) -> ProjectedRwLock<UiIniDefs, Anim2DCollection> {
        ProjectedRwLock::new(Arc::clone(&self.ui_defs), |g| &g.anim2d, |g| &mut g.anim2d)
    }

    pub fn draw_group_info_handle(&self) -> ProjectedRwLock<UiIniDefs, DrawGroupInfo> {
        ProjectedRwLock::new(
            Arc::clone(&self.ui_defs),
            |g| &g.draw_group_info,
            |g| &mut g.draw_group_info,
        )
    }

    pub fn global_language_handle(&self) -> ProjectedRwLock<UiIniDefs, GlobalLanguage> {
        ProjectedRwLock::new(
            Arc::clone(&self.ui_defs),
            |g| &g.global_language,
            |g| &mut g.global_language,
        )
    }

    pub fn header_template_handle(&self) -> ProjectedRwLock<UiIniDefs, HeaderTemplateManager> {
        ProjectedRwLock::new(
            Arc::clone(&self.ui_defs),
            |g| &g.header_template,
            |g| &mut g.header_template,
        )
    }

    pub fn in_game_ui_handle(&self) -> ProjectedRwLock<UiIniDefs, InGameUISettings> {
        ProjectedRwLock::new(
            Arc::clone(&self.ui_defs),
            |g| &g.in_game_ui,
            |g| &mut g.in_game_ui,
        )
    }

    pub fn window_transition_handle(&self) -> ProjectedRwLock<UiIniDefs, WindowTransitionStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.ui_defs),
            |g| &g.window_transition,
            |g| &mut g.window_transition,
        )
    }

    pub fn meta_map_handle(&self) -> ProjectedRwLock<UiIniDefs, MetaMap> {
        ProjectedRwLock::new(
            Arc::clone(&self.ui_defs),
            |g| &g.meta_map,
            |g| &mut g.meta_map,
        )
    }

    pub fn mouse_handle(&self) -> ProjectedRwLock<UiIniDefs, MouseSettings> {
        ProjectedRwLock::new(Arc::clone(&self.ui_defs), |g| &g.mouse, |g| &mut g.mouse)
    }

    pub fn cursor_info_handle(&self) -> ProjectedRwLock<UiIniDefs, HashMap<String, CursorInfo>> {
        ProjectedRwLock::new(
            Arc::clone(&self.ui_defs),
            |g| &g.cursor_info,
            |g| &mut g.cursor_info,
        )
    }

    pub fn mapped_image_handle(&self) -> ProjectedRwLock<UiIniDefs, ImageCollection> {
        ProjectedRwLock::new(
            Arc::clone(&self.ui_defs),
            |g| &g.mapped_image,
            |g| &mut g.mapped_image,
        )
    }

    pub fn campaign_handle(&self) -> ProjectedRwLock<UiIniDefs, CampaignStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.ui_defs),
            |g| &g.campaign,
            |g| &mut g.campaign,
        )
    }

    pub fn control_bar_handle(&self) -> ProjectedRwLock<UiIniDefs, ControlBar> {
        ProjectedRwLock::new(
            Arc::clone(&self.ui_defs),
            |g| &g.control_bar,
            |g| &mut g.control_bar,
        )
    }

    pub fn command_set_handle(&self) -> ProjectedRwLock<UiIniDefs, CommandSetManager> {
        ProjectedRwLock::new(
            Arc::clone(&self.ui_defs),
            |g| &g.command_set,
            |g| &mut g.command_set,
        )
    }

    pub fn control_bar_scheme_handle(
        &self,
    ) -> ProjectedRwLock<UiIniDefs, ControlBarSchemeManager> {
        ProjectedRwLock::new(
            Arc::clone(&self.ui_defs),
            |g| &g.control_bar_scheme,
            |g| &mut g.control_bar_scheme,
        )
    }

    // --- World group projections ---
    pub fn terrain_types_handle(&self) -> ProjectedRwLock<WorldIniDefs, TerrainTypes> {
        ProjectedRwLock::new(
            Arc::clone(&self.world_defs),
            |g| &g.terrain_types,
            |g| &mut g.terrain_types,
        )
    }

    pub fn terrain_roads_handle(&self) -> ProjectedRwLock<WorldIniDefs, TerrainRoads> {
        ProjectedRwLock::new(
            Arc::clone(&self.world_defs),
            |g| &g.terrain_roads,
            |g| &mut g.terrain_roads,
        )
    }

    pub fn road_handle(&self) -> ProjectedRwLock<WorldIniDefs, TerrainRoadCollection> {
        ProjectedRwLock::new(Arc::clone(&self.world_defs), |g| &g.road, |g| &mut g.road)
    }

    pub fn weather_handle(&self) -> ProjectedRwLock<WorldIniDefs, Option<WeatherSetting>> {
        ProjectedRwLock::new(
            Arc::clone(&self.world_defs),
            |g| &g.weather,
            |g| &mut g.weather,
        )
    }

    pub fn map_data_handle(&self) -> ProjectedRwLock<WorldIniDefs, MapData> {
        ProjectedRwLock::new(
            Arc::clone(&self.world_defs),
            |g| &g.map_data,
            |g| &mut g.map_data,
        )
    }

    pub fn map_cache_handle(&self) -> ProjectedRwLock<WorldIniDefs, MapCache> {
        ProjectedRwLock::new(
            Arc::clone(&self.world_defs),
            |g| &g.map_cache,
            |g| &mut g.map_cache,
        )
    }

    pub fn locomotor_handle(&self) -> ProjectedRwLock<WorldIniDefs, LocomotorStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.world_defs),
            |g| &g.locomotor,
            |g| &mut g.locomotor,
        )
    }

    // --- Gameplay group projections ---
    pub fn crate_system_handle(&self) -> ProjectedRwLock<GameplayIniDefs, ParsedCrateSystem> {
        ProjectedRwLock::new(
            Arc::clone(&self.gameplay_defs),
            |g| &g.crate_system,
            |g| &mut g.crate_system,
        )
    }

    pub fn eva_handle(&self) -> ProjectedRwLock<GameplayIniDefs, EvaEventStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.gameplay_defs),
            |g| &g.eva,
            |g| &mut g.eva,
        )
    }

    pub fn multiplayer_handle(&self) -> ProjectedRwLock<GameplayIniDefs, MultiplayerSettings> {
        ProjectedRwLock::new(
            Arc::clone(&self.gameplay_defs),
            |g| &g.multiplayer,
            |g| &mut g.multiplayer,
        )
    }

    pub fn rank_handle(&self) -> ProjectedRwLock<GameplayIniDefs, RankInfoStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.gameplay_defs),
            |g| &g.rank,
            |g| &mut g.rank,
        )
    }

    pub fn rts_science_handle(&self) -> ProjectedRwLock<GameplayIniDefs, RtsScienceStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.gameplay_defs),
            |g| &g.rts_science,
            |g| &mut g.rts_science,
        )
    }

    pub fn rts_special_power_handle(
        &self,
    ) -> ProjectedRwLock<GameplayIniDefs, RtsSpecialPowerStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.gameplay_defs),
            |g| &g.rts_special_power,
            |g| &mut g.rts_special_power,
        )
    }

    pub fn damage_fx_handle(&self) -> ProjectedRwLock<GameplayIniDefs, DamageFXStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.gameplay_defs),
            |g| &g.damage_fx,
            |g| &mut g.damage_fx,
        )
    }

    pub fn weapon_handle(&self) -> ProjectedRwLock<GameplayIniDefs, WeaponStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.gameplay_defs),
            |g| &g.weapon,
            |g| &mut g.weapon,
        )
    }

    // --- Asset group projections ---
    pub fn audio_settings_handle(&self) -> ProjectedRwLock<AssetIniDefs, AudioSettings> {
        ProjectedRwLock::new(
            Arc::clone(&self.asset_defs),
            |g| &g.audio_settings,
            |g| &mut g.audio_settings,
        )
    }

    pub fn misc_audio_handle(&self) -> ProjectedRwLock<AssetIniDefs, MiscAudio> {
        ProjectedRwLock::new(
            Arc::clone(&self.asset_defs),
            |g| &g.misc_audio,
            |g| &mut g.misc_audio,
        )
    }

    pub fn model_manager_handle(&self) -> ProjectedRwLock<AssetIniDefs, ModelManager> {
        ProjectedRwLock::new(
            Arc::clone(&self.asset_defs),
            |g| &g.model_manager,
            |g| &mut g.model_manager,
        )
    }

    pub fn particle_system_handle(&self) -> ProjectedRwLock<AssetIniDefs, ParticleSystemManager> {
        ProjectedRwLock::new(
            Arc::clone(&self.asset_defs),
            |g| &g.particle_system,
            |g| &mut g.particle_system,
        )
    }

    pub fn special_power_handle(&self) -> ProjectedRwLock<AssetIniDefs, SpecialPowerStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.asset_defs),
            |g| &g.special_power,
            |g| &mut g.special_power,
        )
    }

    pub fn science_handle(&self) -> ProjectedRwLock<AssetIniDefs, ScienceStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.asset_defs),
            |g| &g.science,
            |g| &mut g.science,
        )
    }
}
