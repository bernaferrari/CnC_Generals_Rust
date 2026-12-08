impl GameLogic {
    /// Create a new GameLogic instance
    pub fn new() -> Self {
        Self::default()
    }

    /// Create Core GameLogic with its receiving EngineStores for lifecycle
    /// callbacks that need the world's AI/pathfinder during object cleanup.
    /// This only retains the supplied owner; it never publishes active state.
    pub fn new_with_engine_stores(
        engine_stores: Arc<crate::system::engine_stores::EngineStores>,
    ) -> Self {
        let mut logic = Self::with_partition(Arc::clone(
            &engine_stores.services().logic_managers().partition,
        ));
        // C++ m_controlBarOverrides: shared with this world's ControlBar.
        logic.control_bar_overrides = Arc::clone(engine_stores.services().control_bar_overrides());
        logic.pathfinding_owner = Some(engine_stores);
        logic
    }

    /// Build the Main compatibility logic against its receiving services.
    pub(crate) fn new_with_world_services(
        services: Arc<crate::system::engine_stores::WorldServices>,
    ) -> Self {
        let mut logic = Self::with_partition(Arc::clone(&services.logic_managers().partition));
        logic.control_bar_overrides = Arc::clone(services.control_bar_overrides());
        logic.world_services = Some(Arc::downgrade(&services));
        logic
    }

    pub(crate) fn partition_weak(&self) -> std::sync::Weak<RwLock<PartitionManager>> {
        Arc::downgrade(&self.partition)
    }

    pub(crate) fn owning_world_services(
        &self,
    ) -> Option<Arc<crate::system::engine_stores::WorldServices>> {
        self.pathfinding_owner
            .as_ref()
            .map(|owner| Arc::clone(owner.services()))
            .or_else(|| {
                self.world_services
                    .as_ref()
                    .and_then(std::sync::Weak::upgrade)
            })
    }

    /// Shared access to the recorder owned by this logic's receiving world.
    /// Ownerless compatibility logic retains the transitional published-service lookup.
    pub(crate) fn with_owned_recorder<R>(
        &self,
        f: impl FnOnce(&game_engine::common::recorder::Recorder) -> R,
    ) -> Option<R> {
        match self.owning_world_services() {
            Some(services) => game_engine::common::recorder::with_recorder_in(services.common(), f),
            None => game_engine::common::recorder::with_recorder(f),
        }
    }

    /// Mutable access to the recorder owned by this logic's receiving world.
    pub(crate) fn with_owned_recorder_mut<R>(
        &self,
        f: impl FnOnce(&mut game_engine::common::recorder::Recorder) -> R,
    ) -> Option<R> {
        match self.owning_world_services() {
            Some(services) => {
                game_engine::common::recorder::with_recorder_mut_in(services.common(), f)
            }
            None => game_engine::common::recorder::with_recorder_mut(f),
        }
    }

    /// Pathfinder owned by this logic's Core runtime, when this logic has one.
    /// Main compatibility logic has no Core AI owner; callers must treat that
    /// as absent rather than substituting whichever world is process-active.
    pub(crate) fn owned_pathfinder_handle(&self) -> Option<Arc<RwLock<crate::ai::Pathfinder>>> {
        self.pathfinding_owner
            .as_ref()?
            .ai()
            .read()
            .ok()?
            .pathfinder()
    }

    /// Borrow this driving logic's cave system. There is no ownerless or
    /// compatibility cave selection: every cave operation reaches this value
    /// through the GameLogic driving the operation.
    pub(crate) fn cave_system(&self) -> &crate::system::cave_system::CaveSystem {
        &self.cave_system
    }

    /// Mutable counterpart used at construction, script, death/delete and
    /// snapshot boundaries already synchronized by this driving GameLogic.
    pub(crate) fn cave_system_mut(&mut self) -> &mut crate::system::cave_system::CaveSystem {
        &mut self.cave_system
    }

    /// The receiving world Objects built by this logic are assembled in.
    pub(crate) fn owned_object_world(&self) -> Option<crate::object::ObjectWorld> {
        self.owning_world_services()
            .map(|services| crate::object::ObjectWorld::of(&services))
    }

    /// C++ tunnel capacity belongs to the receiving world's GameData.
    pub(crate) fn owned_cave_capacity(&self) -> Option<i32> {
        let services = self.owning_world_services()?;
        let data = services.common().system.global_data.lock().ok()?.clone()?;
        let capacity = data.read().max_tunnel_capacity;
        Some(capacity)
    }

    pub(crate) fn owned_player_list(&self) -> Option<Arc<RwLock<crate::player::PlayerList>>> {
        self.owning_world_services()
            .map(|services| Arc::clone(services.players()))
    }

    /// This logic's script engine slot (C++ `TheScriptEngine` of the world
    /// this GameLogic belongs to). A logic built with an owner never consults
    /// the published world; an ownerless one falls back to it.
    pub(crate) fn script_engine_slot(&self) -> crate::scripting::engine::ScriptEngineHandle {
        match self.owning_world_services() {
            Some(services) => services.scripts().engine().clone(),
            None => get_script_engine(),
        }
    }

    /// C++ `TheScriptEngine->init()` against this logic's own world.
    /// C++ `TheControlBar->init()`/`reset()` of this logic's own GameEngine:
    /// rebuild the bridge of the world this logic belongs to. A logic bound to
    /// no world rebuilds the world published on its thread.
    fn refresh_owned_control_bar_bridge(&self) -> Result<(), String> {
        match self.owning_world_services() {
            Some(services) => {
                crate::control_bar::refresh_control_bar_bridge_for_world(&services, None)
            }
            // A GameLogic of no world has no ControlBar to rebuild.
            None => Ok(()),
        }
    }

    fn initialize_owned_script_engine(&self) -> crate::GameLogicResult<()> {
        match self.owning_world_services() {
            Some(services) => services.scripts().initialize_engine(&services),
            None => initialize_script_engine(),
        }
    }

    fn install_owned_thing_factory_bridge(&self) {
        match self.owning_world_services() {
            Some(services) => {
                crate::system::thing_factory_bridge::install_thing_factory_bridge_for_world(
                    &services,
                );
            }
            // An ownerless GameLogic has no receiving team factory, object
            // manager, or CommonServices bridge slot. Installing a creator
            // here would defer ownership to whichever world was published at
            // object birth, so ownerless initialization leaves the bridge
            // absent instead of installing compatibility resolution.
            None => {}
        }
    }

    /// Get whether draw icon UI indicators are enabled.
    pub fn get_draw_icon_ui(&self) -> Bool {
        self.draw_icon_ui
    }

    /// Set whether draw icon UI indicators are enabled.
    pub fn set_draw_icon_ui(&mut self, enabled: Bool) {
        self.draw_icon_ui = enabled;
    }

    /// Get whether behind-building markers (occlusion markers) are enabled.
    pub fn get_show_behind_building_markers(&self) -> Bool {
        self.show_behind_building_markers
    }

    /// Set whether behind-building markers (occlusion markers) are enabled.
    pub fn set_show_behind_building_markers(&mut self, enabled: Bool) {
        self.show_behind_building_markers = enabled;
    }

    /// Get whether dynamic LOD is enabled.
    pub fn get_show_dynamic_lod(&self) -> Bool {
        self.show_dynamic_lod
    }

    /// Set whether dynamic LOD is enabled.
    pub fn set_show_dynamic_lod(&mut self, enabled: Bool) {
        self.show_dynamic_lod = enabled;
    }

    /// Get whether scoring is enabled.
    pub fn is_scoring_enabled(&self) -> Bool {
        self.is_scoring_enabled
    }

    /// Enable/disable scoring updates and score screen accumulation.
    pub fn set_scoring_enabled(&mut self, enabled: Bool) {
        self.is_scoring_enabled = enabled;
    }

    /// Get the map/script rank level cap of this logic's world.
    /// C++ reference: GameLogic::getRankLevelLimit()
    pub fn get_rank_level_limit(&self) -> Int {
        match self.owning_world_services() {
            Some(services) => {
                let cap = services
                    .players()
                    .read()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .rank_level_limit();
                cap
            }
            None => self.standalone_rank_level_limit,
        }
    }

    /// Set a runtime buildability override for a template name.
    /// Mirrors C++ GameLogic::setBuildableStatusOverride.
    pub fn set_buildable_status_override(&mut self, template_name: &str, status: Int) {
        if template_name.is_empty() {
            return;
        }
        self.buildable_status_overrides
            .insert(template_name.to_string(), status);
    }

    /// Find a runtime buildability override for a template name.
    /// Mirrors C++ GameLogic::findBuildableStatusOverride.
    pub fn find_buildable_status_override(&self, template_name: &str) -> Option<Int> {
        self.buildable_status_overrides.get(template_name).copied()
    }

    /// Set the global map/script rank level cap.
    /// C++ reference: GameLogic::setRankLevelLimit()
    pub fn set_rank_level_limit(&mut self, level: Int) {
        match self.owning_world_services() {
            Some(services) => {
                services
                    .players()
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .set_rank_level_limit(level);
            }
            None => self.standalone_rank_level_limit = level.max(1),
        }
    }

    /// Initialize the GameLogic system
    ///
    /// ## C++ Reference: GameLogic::init() (GameLogic.cpp)
    pub fn init(&mut self) {
        info!("GameLogic::init() - Initializing game logic system");
        self.reset();
        let thing_init = match self.owning_world_services() {
            Some(services) => game_engine::common::common_services::with_common_services(
                services.common(),
                game_engine::common::thing::init_thing_system,
            ),
            None => game_engine::common::thing::init_thing_system(),
        };
        if let Err(err) = thing_init {
            warn!("Thing system initialization failed during init: {}", err);
        }
        self.install_owned_thing_factory_bridge();
        let overrides_result = match self.owning_world_services() {
            Some(services) => game_engine::common::common_services::with_common_services(
                services.common(),
                crate::contain_module_overrides::ensure_module_overrides_installed,
            ),
            None => crate::contain_module_overrides::ensure_module_overrides_installed(),
        };
        if let Err(err) = overrides_result {
            warn!("Failed to install module overrides during init: {}", err);
        }
        self.refresh_global_weapon_bonuses();
        install_energy_integration();
        crate::system::object_data_provider::install_object_data_provider();

        init_build_assistant();
        crate::system::build_assistant_bridge::install_build_assistant_backend();
        crate::terrain::init_terrain_physics_integration();

        crate::special_power_module::initialize();
        crate::control_bar::register_academy_template_context_provider();
        if let Err(e) = self.refresh_owned_control_bar_bridge() {
            warn!("Control bar bridge initialization failed: {}", e);
        }

        if let Err(e) =
            crate::commands::initialize_command_system(crate::common::MAX_PLAYER_COUNT as i32)
        {
            warn!("Command system initialization failed: {}", e);
        }

        if let Err(e) = self.initialize_owned_script_engine() {
            warn!("Script engine initialization failed: {}", e);
        }
        crate::system::object_data_provider::ensure_object_data_provider();
    }

    /// Reset the GameLogic to default state
    ///
    /// ## C++ Reference: GameLogic::reset() (GameLogic.cpp)
    pub fn reset(&mut self) {
        info!("GameLogic::reset() - Resetting game state");

        // C++ reset destroys objects before resetting their systems/clock.
        self.destroy_all_objects_immediate();
        self.objects_changed_trigger_areas.clear();
        self.frame_objects_changed_trigger_areas = 0;
        self.frame = 0;
        self.game_time = 0.0;
        self.is_in_update = false;
        self.last_update_was_empty_noop = false;
        self.empty_world_tick = 0;
        self.object_ids = ObjectIds::default();
        self.all_objects.clear();
        self.dead_objects.clear();
        self.objects.clear();
        self.event_queue.clear();
        self.command_queue.clear();
        self.formation_manager = crate::commands::FormationManager::new();
        self.radar_updates.clear();
        self.game_mode = GAME_NONE;
        self.saved_skirmish_info = None;
        self.game_paused = false;
        self.loading_map = false;
        self.loading_save = false;
        crate::helpers::TheGameLogic::clear_start_new_game_request();
        self.is_scoring_enabled = true;
        self.show_behind_building_markers = true;
        self.draw_icon_ui = true;
        self.show_dynamic_lod = true;
        self.set_rank_level_limit(crate::player::DEFAULT_RANK_LEVEL_LIMIT);
        self.buildable_status_overrides.clear();
        self.partition_manager_mut().reset_host_state();
        self.physics_world = PhysicsWorld::new();
        self.sleepy_updates.clear();
        self.normal_updates.clear();
        self.module_lookup.clear();
        // C++ GameLogic::reset (GameLogic.cpp:410) keeps authored rules.
        // Initial boot initializes the factories in init(); resetting a match
        // must not replace loaded definitions needed to rebuild saved objects.
        self.install_owned_thing_factory_bridge();
        if let Err(err) = crate::contain_module_overrides::ensure_module_overrides_installed() {
            warn!("Failed to install module overrides during reset: {}", err);
        }
        self.refresh_global_weapon_bonuses();
        install_energy_integration();
        crate::system::object_data_provider::install_object_data_provider();

        init_build_assistant();
        crate::system::build_assistant_bridge::install_build_assistant_backend();
        crate::terrain::init_terrain_physics_integration();

        // Keep global subsystems in a C++-like "reset, don't recreate" state.
        if let Err(e) = self.initialize_owned_script_engine() {
            warn!("Script engine initialization failed during reset: {}", e);
        }

        crate::special_power_module::initialize();
        if let Err(e) = self.refresh_owned_control_bar_bridge() {
            warn!("Control bar bridge refresh failed during reset: {}", e);
        }

        if let Ok(mut engine_guard) = self.script_engine_slot().write() {
            if let Some(engine) = engine_guard.as_mut() {
                engine.reset();
            }
        }

        // C++ line 413: m_controlBarOverrides.clear()
        self.control_bar_overrides
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();

        // C++ line 462: m_scriptHulkMaxLifetimeOverride = -1
        crate::helpers::TheGameLogic::set_hulk_max_lifetime_override(-1);

        // C++ line 472: m_rankPointsToAddAtGameStart = 0
        crate::helpers::TheGameLogic::set_rank_points_to_add_at_game_start(0);

        // C++ lines 469-470: clean up weather overrides
        game_engine::common::ini::ini_weather::clear_weather_setting_overrides();
    }
}
