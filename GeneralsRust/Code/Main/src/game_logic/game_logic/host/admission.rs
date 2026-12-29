/// Weapon and locomotor catalogs, combat tuning and damage rules admitted for this match.
pub(crate) struct CombatRules {
    /// Effective immutable Weapon INI rows admitted for this receiving match.
    /// None retains the explicitly unmigrated bootstrap route; Some(empty) never substitutes it.
    pub(crate) weapon_definition_base: Option<generals_sim::weapon::WeaponCatalog>,
    pub(crate) weapon_definitions: Option<generals_sim::weapon::WeaponCatalog>,
    /// Application and effective map locomotor definitions belong to this match.
    /// An unadmitted fixture resolves in this GameLogic's own fallback catalog.
    pub(crate) locomotor_definition_base:
        Option<game_engine::common::ini::ini_locomotor::LocomotorStore>,
    pub(crate) locomotor_definitions: crate::game_logic::locomotor_bootstrap::ReceivingLocomotors,
    /// Immutable SOLO WeaponBonus rows admitted with this session's weapon content.
    pub(crate) solo_weapon_bonus_set: generals_sim::weapon::WeaponBonusSet,
    /// Original application GameData values; map overrides are derived from this owner.
    pub(crate) combat_bonus_base: game_engine::common::ini::ini_game_data::CombatBonusRules,
    pub(crate) tunnel_capacity_base: i32,
    /// GameData SOLO health factors admitted with this receiving session.
    pub(crate) solo_player_health_bonus_for_difficulty: [[f32;
        game_engine::common::global_data::DIFFICULTY_COUNT];
        game_engine::common::global_data::PLAYERTYPE_COUNT],
    /// Global veterancy health factors admitted with this receiving session.
    pub(crate) veterancy_health_bonus: [f32; game_engine::common::global_data::LEVEL_COUNT],
    /// Effective ordered GameData SellPercentage admitted with this session.
    pub(crate) session_sell_percentage: f32,
    /// Immutable Multiplayer.ini beacon limit admitted with this session.
    /// Snapshot restoration inherits the receiving application's value.
    pub(crate) max_beacons_per_player: i32,
    pub(crate) projectile_definitions:
        crate::game_logic::projectile_definitions::ProjectileDefinitions,
    pub(crate) body_damage_definitions: crate::game_logic::body_damage_rules::BodyDamageDefinitions,
    /// Application and effective map DamageFX definitions for this session.
    pub(crate) damage_fx_base: game_engine::common::ini::ini_damage_fx::DamageFXStore,
    pub(crate) damage_fx_definitions: game_engine::common::ini::ini_damage_fx::DamageFXStore,
    pub(crate) lighting_definitions: crate::game_logic::lighting_rules::LightingDefinitions,
    pub(crate) physics_definitions: crate::game_logic::physics_rules::PhysicsDefinitions,
    /// Immutable current Armor.ini definitions; None is the explicit mapless residual profile.
    pub(crate) armor_definitions: Option<std::sync::Arc<generals_sim::armor::ArmorDefinitions>>,
}

impl Default for CombatRules {
    fn default() -> Self {
        Self {
            weapon_definition_base: None,
            weapon_definitions: None,
            locomotor_definition_base: None,
            locomotor_definitions: Default::default(),
            solo_weapon_bonus_set: generals_sim::weapon::WeaponBonusSet::new(),
            combat_bonus_base: Default::default(),
            tunnel_capacity_base: 10,
            solo_player_health_bonus_for_difficulty: [[1.0;
                game_engine::common::global_data::DIFFICULTY_COUNT];
                game_engine::common::global_data::PLAYERTYPE_COUNT],
            veterancy_health_bonus: [1.0; game_engine::common::global_data::LEVEL_COUNT],
            session_sell_percentage: 1.0,
            max_beacons_per_player:
                crate::game_logic::host_gamedata_lobby::MP_MAX_BEACONS_PER_PLAYER,
            projectile_definitions: Default::default(),
            body_damage_definitions: Default::default(),
            damage_fx_base: Default::default(),
            damage_fx_definitions: Default::default(),
            lighting_definitions: Default::default(),
            physics_definitions: Default::default(),
            armor_definitions: None,
        }
    }
}

impl CombatRules {
    pub(super) fn restore_weapon_and_locomotor_baselines(&mut self) {
        self.weapon_definitions = self.weapon_definition_base.clone();
        self.locomotor_definitions
            .set_admitted(self.locomotor_definition_base.clone());
    }

    pub(super) fn restore_damage_baselines(&mut self) {
        self.body_damage_definitions.effective = self.body_damage_definitions.base;
        self.damage_fx_definitions = self.damage_fx_base.clone();
    }
}

/// Map-specific catalogs and the application baselines used on reload.
pub(crate) struct MapDefinitions {
    pub(crate) terrain_definitions:
        std::sync::Arc<crate::game_logic::terrain_definitions::TerrainTypes>,
    /// Road and Bridge content belongs to the receiving session and map.
    pub(crate) terrain_road_definitions:
        crate::game_logic::terrain_definitions::TerrainRoadDefinitions,
    pub(super) object_creation_lists: generals_sim::object_creation_list::ObjectCreationLists,
    pub(crate) production_energy: crate::game_logic::production_energy::ProductionEnergyDefinitions,
    pub(crate) power_bar_definitions: crate::game_logic::production_energy::PowerBarDefinitions,
    /// Immutable AI definitions admitted by this match, including map overrides.
    pub(crate) ai_definitions: crate::game_logic::ai_definitions::AiDefinitions,
    pub(crate) upgrade_definition_base: game_engine::common::system::upgrade::UpgradeCenter,
    /// Immutable runtime lookup catalog plus pristine map-restart baseline.
    /// Purchased/completed upgrades remain on receiving Players/Objects.
    pub(crate) upgrade_definitions: game_engine::common::system::upgrade::UpgradeCenter,
}

impl MapDefinitions {
    pub(super) fn restore_ai_upgrades_and_power(&mut self) {
        self.ai_definitions.reset();
        self.upgrade_definitions = self.upgrade_definition_base.clone();
        self.production_energy.effective = self.production_energy.base;
        self.power_bar_definitions.effective = self.power_bar_definitions.base;
    }
}

/// Map admission, its one-shot preload and the spawn receipts for the installed map.
pub(crate) struct MapLoad {
    /// Original Map.ini/Solo.ini source when geometry came from an embedded save.
    pub(crate) map_definition_source: Option<String>,
    /// One-shot match-start chunky preload captured from this world's owning
    /// archive snapshot. The next load for the same requested identity consumes
    /// it; a mismatched or failed attempt drops it rather than reusing stale bytes.
    pub(crate) preloaded_owned_chunky_map: Option<(
        String,
        crate::game_logic::script_loader::OwnedChunkyMapPreload,
    )>,
    pub(crate) weather_definition_updates:
        Vec<game_engine::common::ini::ini_weather::WeatherSetting>,
    /// Map data
    pub(super) map_name: String,
    pub(super) map_loaded: bool,
    /// Native application contract; standalone/headless worlds need no Client.
    pub(super) native_drawable_owner_required: bool,
    pub(super) map_loading_phase: super::map_loading::MapLoadingPhase,
    pub(super) last_map_settings:
        Option<std::sync::Arc<super::script_loader::InstalledMapSettings>>,
    pub(super) spawned_map_object_ids: Vec<(ObjectId, usize)>,
    /// C++ startNewGame places each slot's starters exactly once; the
    /// receiving spawn pass can run twice per map load, so it records the
    /// players whose starting yard was already attempted.
    pub(super) skirmish_starter_players: std::collections::HashSet<u32>,
}

impl MapLoad {
    pub(super) fn clear_overrides(&mut self) {
        self.map_definition_source = None;
        self.weather_definition_updates.clear();
    }

    pub(super) fn reset_phase(&mut self) {
        self.map_loaded = false;
        self.map_loading_phase = Default::default();
    }

    pub(super) fn clear_spawns(&mut self) {
        self.spawned_map_object_ids.clear();
        self.skirmish_starter_players.clear();
    }
}

/// Authored player and controller bindings, starting rank and original admission.
pub(crate) struct PlayerSetup {
    /// Prepared map definitions in authored order, owned by this match. Runtime
    /// script state belongs to the session interpreter; no ambient SidesList.
    pub(crate) prepared_map_sides: generals_sim::sides::SidesList,
    pub(crate) prepared_player_controllers:
        crate::game_logic::player_controllers::PreparedControllers,
    // C++ GameLogic::m_rankPointsToAddAtGameStart, retained for restart/Xfer.
    pub(super) rank_points_to_add_at_game_start: i32,
    pub(super) rank_level_limit: i32,
    pub(super) command_overrides: generals_sim::command::CommandOverrides,
    /// Exact Campaign/Challenge PlayerTemplate binding for each host player.
    ///
    /// This is deliberately GameLogic session state rather than a `Player`
    /// field until the shared save schema owns its Xfer representation.  It is
    /// reset with a match, survives the existing SP/skirmish map-load preserve
    /// path, and never mutates GameNetwork.
    pub(super) player_template_bindings: HashMap<u32, PlayerTemplateIdentity>,
    /// Immutable PlayerTemplate definitions loaded for this application/session.
    pub(crate) player_template_definitions:
        Option<game_engine::common::rts::player_template::PlayerTemplateStore>,
    /// Immutable application definitions used by this session's skirmish admission.
    pub(crate) multiplayer_definitions:
        Option<std::sync::Arc<game_engine::common::ini::ini_multiplayer::MultiplayerSettings>>,
    /// Immutable once-resolved initial admission, distinct from current players.
    pub(crate) initial_skirmish_admission:
        Option<Box<crate::skirmish_config::saved_admission::SavedSkirmishAdmission>>,
    /// Script layout is determined by the replay's original controllers, even
    /// after a player takes over a different seat in the running match.
    pub(crate) replay_fork_origin:
        Option<Box<crate::skirmish_config::saved_admission::SavedSkirmishAdmission>>,
    /// C++ startNewGame installs MultiplayerScripts.scb when numTeams > 1.
    pub(super) install_multiplayer_scripts: bool,
}

impl PlayerSetup {
    pub(super) fn clear_admission(&mut self) {
        self.rank_points_to_add_at_game_start = 0;
        self.command_overrides.clear();
        self.player_template_bindings.clear();
        self.initial_skirmish_admission = None;
        self.replay_fork_origin = None;
        self.prepared_map_sides.reset();
        self.prepared_player_controllers = Default::default();
    }
}

/// Play mode and victory-scoring policy selected for this session.
pub(crate) struct MatchRules {
    /// CPP GameLogic ctor/reset/Xfer: scoring permission belongs to this match.
    pub(super) is_scoring_enabled: bool,
    /// Game mode
    pub(super) game_mode: GameMode,
    /// Read-only admission classification for the current campaign session.
    /// This is not duplicated campaign progress; it survives until reset/restore.
    pub(crate) campaign_session_kind: CampaignSessionKind,
    /// Active skirmish/match rules (from skirmish UI config).
    pub(super) skirmish_rules: SkirmishRulesState,
}

impl Default for MatchRules {
    fn default() -> Self {
        Self {
            is_scoring_enabled: true,
            game_mode: GameMode::None,
            campaign_session_kind: super::host::CampaignSessionKind::None,
            skirmish_rules: SkirmishRulesState::default(),
        }
    }
}

/// One coordinate system for the pathfinder, terrain and partition.
pub(super) struct WorldBounds {
    /// Game world dimensions
    pub(super) world_width: f32,
    pub(super) world_height: f32,
    pub(super) world_min: Vec3,
    pub(super) world_max: Vec3,
}

impl WorldBounds {
    pub(super) fn centered(world_width: f32, world_height: f32) -> Self {
        Self {
            world_width,
            world_height,
            world_min: Vec3::new(-world_width * 0.5, 0.0, -world_height * 0.5),
            world_max: Vec3::new(world_width * 0.5, 0.0, world_height * 0.5),
        }
    }
}

/// Admitted object modules, actions and the baseline for map overrides.
#[derive(Default)]
pub(crate) struct ObjectContent {
    /// Receiving typed module data and its one plain content name-key namespace.
    /// Startup moves the actual producer here before admitting host templates.
    pub(crate) receiving_module_content:
        Option<game_engine::common::thing::receiving_module_content::ReceivingModuleContent>,
    /// Explicit immutable action catalog for worlds without full Object content.
    /// Production sessions read actions from receiving_module_content.
    pub(crate) command_action_definitions:
        Option<game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions>,
    /// Immutable host projections travel with the originating typed content.
    pub(crate) receiving_object_definitions: Option<crate::assets::ReceivingObjectDefinitions>,
    /// Accepted immutable host definitions restored before each map admission.
    pub(crate) receiving_template_baseline: Option<ReceivingTemplateBaseline>,
    /// True once map-specific receiving overrides have mutated templates/catalogs
    /// away from `receiving_template_baseline`. Allows fresh worlds and maps with
    /// no Map.ini overrides to skip redundant 2,115-template baseline clones.
    pub(crate) receiving_map_overrides_applied: bool,
}

/// Derived lookups invalidated when the receiving templates change.
#[derive(Default)]
pub(crate) struct TemplateCache {
    /// Names used by the AI and script census until templates change.
    pub(crate) build_facility_template_names_cache:
        std::cell::RefCell<Option<std::sync::Arc<std::collections::HashSet<String>>>>,
    /// Template-name -> receiving Draw definitions for FX operations.
    pub(crate) fx_template_drawings_cache:
        std::cell::RefCell<Option<crate::game_logic::FxTemplateDrawings>>,
    /// KindOf bitmask -> Debug KindOf names for the script query snapshot.
    pub(crate) script_kind_names_cache:
        std::cell::RefCell<std::collections::HashMap<u128, std::sync::Arc<Vec<String>>>>,
    /// Frozen template data shared by all draws until a content change.
    pub(crate) known_template_names_cache:
        std::cell::RefCell<Option<crate::presentation_frame::PresentationTemplates>>,
    /// (template count, alias template names where `key != template.name`) for O(1)
    /// `literal_template_exists` negative lookups without scanning all 2,115 templates.
    pub(crate) template_alias_names_cache:
        std::cell::RefCell<Option<(usize, std::collections::HashSet<String>)>>,
    /// Names that already failed host-template + already-loaded Object INI lookup.
    /// Map spawn repeats the same decorative names; do not re-scan archives.
    pub(super) unresolved_spawn_templates: HashSet<String>,
}
