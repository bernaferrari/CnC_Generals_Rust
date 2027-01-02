//! Construct and reset each world in the original subsystem order.
#![allow(non_snake_case, unused_imports, dead_code)]
use super::authority::*;
use super::crate_tick::*;
use super::host::*;
use super::player::*;
use super::prelude::*;
use super::script_camera::*;
use super::*;

impl GameLogic {
    /// Instance value; ordinary reads never select the standalone Core world.
    pub(crate) fn get_draw_icon_ui(&self) -> bool {
        self.view.display_options.draw_icon_ui
    }

    /// C++ `Drawable::drawIconUI` (`Drawable.cpp:2740`) draws nothing while a
    /// script fades the screen.
    pub(crate) fn icons_are_drawn(&self) -> bool {
        use generals_sim::scripting::frame::TFade;

        self.get_draw_icon_ui()
            && self
                .script_interpreter()
                .is_none_or(|interpreter| interpreter.frame().fade.mode == TFade::None)
    }

    pub(crate) fn set_draw_icon_ui(&mut self, enabled: bool) {
        self.view.display_options.draw_icon_ui = enabled;
    }

    pub(crate) fn show_behind_building_markers(&self) -> bool {
        self.view.display_options.show_behind_building_markers
    }

    pub(crate) fn set_show_behind_building_markers(&mut self, enabled: bool) {
        self.view.display_options.show_behind_building_markers = enabled;
    }

    pub(crate) fn show_dynamic_lod(&self) -> bool {
        self.view.display_options.show_dynamic_lod
    }

    pub(crate) fn set_show_dynamic_lod(&mut self, enabled: bool) {
        self.view.display_options.show_dynamic_lod = enabled;
    }

    pub(in crate::game_logic) fn drain_warehouse_set_value_requests(&self) -> Vec<(String, i32)> {
        self.scenario.scripting.mission_scripts.drain_warehouse_set_values()
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn queue_warehouse_set_value_request(&self, name: &str, cash: i32) {
        self.scenario.scripting
            .mission_scripts
            .queue_warehouse_set_value(name, cash);
    }

    pub fn new() -> Self {
        Self::from_world_services(gamelogic::system::engine_stores::new_world_services())
    }

    /// Start a standalone match with explicit movement and combat timing rules.
    pub fn with_motion_rules(rules: generals_sim::world_rules::MotionRules) -> Self {
        let mut world = Self::new();
        world.apply_motion_rules(rules);
        world
    }

    pub(crate) fn apply_motion_rules(&mut self, rules: generals_sim::world_rules::MotionRules) {
        self.rules.motion_rules = rules;
        self.pathfinding_system.grid.courtesy = rules.enhanced();
    }

    pub(crate) fn in_application(
        application: &Arc<game_engine::common::common_services::ApplicationChannels>,
    ) -> Self {
        let services = gamelogic::system::engine_stores::WorldServices::in_application(Arc::clone(
            application,
        ));
        Self::from_world_services(Arc::new(services))
    }

    fn from_world_services(
        world_services: Arc<gamelogic::system::engine_stores::WorldServices>,
    ) -> Self {
        log::debug!("GameLogic::new() - creating new GameLogic instance");
        let bounds = WorldBounds::centered(512.0, 512.0);
        let (world_min, world_max) = (bounds.world_min, bounds.world_max);

        let host_trigger_world = Arc::new(Mutex::new(Default::default()));

        let ai_definitions = crate::game_logic::ai_definitions::AiDefinitions::from_base(
            game_engine::common::ini::ini_ai_data::AIData::default(),
        );
        // The same existing playback namespace also binds lookup registration.
        // Hoisting this one allocation creates no additional identity owner.
        let live_draw_playback_world = std::sync::Arc::new(());
        // C++ TheTeamFactory belongs to this world: logic and its containers
        // share the one factory the world owns.
        let team_factory = world_services.team_factory().clone();
        let common = world_services.common();
        let main_services = Arc::new(crate::main_services::MainServices::in_application(
            &common.application,
        ));
        let mission_hooks = MissionScriptHooks::in_application(
            &common.application,
            main_services.localization.clone(),
        );
        // Upgrade.cpp:236–254 reserves the three bits before authored upgrades.
        common.initialize_lifetime_upgrades();
        let mut upgrade_definitions = game_engine::common::system::upgrade::UpgradeCenter::new();
        common.seed_upgrade_center(&mut upgrade_definitions);

        let radar = game_engine::common::system::radar::RadarSystem::new();
        let map_definitions = MapDefinitions {
            terrain_definitions: Default::default(),
            terrain_road_definitions: Default::default(),
            object_creation_lists: Default::default(),
            production_energy: Default::default(),
            power_bar_definitions: Default::default(),
            ai_definitions,
            upgrade_definition_base: upgrade_definitions.clone(),
            upgrade_definitions,
        };

        // C++ GameEngine.cpp:468-481 admits content before the world.
        let host_world_services = std::sync::Arc::clone(&world_services);
        let host_main_services = std::sync::Arc::clone(&main_services);
        let host_team_factory = team_factory.clone();
        let draw_effects = ObjectDrawEffects {
            host_ghost_draws: Default::default(),
            #[cfg(feature = "game_client")]
            host_physics_visuals: Default::default(),
            drawable_tint_envelopes: crate::game_logic::DrawableTintEnvelopes::default(),
            native_hulk_max_lifetime_override: -1,
        };

        let objects = HostObjectStore::new_for_world(&live_draw_playback_world);

        let player_setup = PlayerSetup {
            prepared_map_sides: generals_sim::sides::SidesList::new(),
            prepared_player_controllers: Default::default(),
            rank_points_to_add_at_game_start: 0,
            rank_level_limit: generals_sim::player_rank::DEFAULT_RANK_LEVEL_LIMIT,
            command_overrides: Default::default(),
            player_template_bindings: HashMap::new(),
            player_template_definitions: None,
            multiplayer_definitions: None,
            initial_skirmish_admission: None,
            replay_fork_origin: None,
            install_multiplayer_scripts: false,
        };


        let pathfinding_system =
            PathfindingSystem::new_with_origin(world_min, bounds.world_width, bounds.world_height);
        let ai_manager = AIManager::with_team_factory(team_factory);

        let mut instance = Self {
            view: WorldView {
                radar,
                radar_map: Default::default(),
                draw_effects,
                display_options: DisplayOptions::default(),
                visual_world_epoch: 1,
                next_visual_object_generation: 1,
                live_draw_playback_world,
                session_view: crate::presentation_frame::SessionView::default(),
                terrain_visuals: TerrainVisuals::default(),
            },
            rules: Default::default(),
            work: Default::default(),
            definitions: Box::new(WorldDefinitions {
                map_definitions,
                player_setup,
                object_content: ObjectContent::default(),
                templates: HashMap::new(),
                template_cache: TemplateCache::default(),
            }),
            feedback: MatchFeedback::default(),
            services: Box::new(WorldDependencies {
                world_services: host_world_services,
                main_services: host_main_services,
                application_assets: None,
            }),
            host_trigger_world,
            team_factory: host_team_factory,
            objects,
            roster: Default::default(),
            battle: Battlefield {
                vision: VisionPass::default(),
                area_queries: TriggerAreaQueries::default(),
                bounds,
                terrain: None,
                environment: MatchEnvironment {
                    last_bolt: None,
                    surface_work: Default::default(),
                    landscape: Default::default(),
                    atmosphere: Default::default(),
                    roads: Default::default(),
                    ground_surface: None,
                    hazard_hum: Default::default(),
                    weather_state: RuntimeWeatherState::default(),
                    rest_surface: None,
                },
            },
            timing: Default::default(),
            logistics: Default::default(),
            weapons: Default::default(),
            scenario: Box::new(ScenarioState {
                victory: MatchVictory::default(),
                scripts_loaded: false,
                mission_script_counter: 0,
                scripting: MatchScripts {
                    mission_script_failures: 0,
                    session_difficulty: None,
                    session_scripts: Some(Box::new(
                        crate::game_logic::script_execution::new_script_interpreter(world_services.common()),
                    )),
                    script_input_enabled: true,
                    intro_movie_playing: false,
                    named_script_cache: Default::default(),
                    script_event_pump_in_flight: Arc::new(AtomicBool::new(false)),
                    loaded_script_lists: Vec::new(),
                    mission_scripts: mission_hooks,
                    script_broadcasts: Vec::new(),
                    new_script_messages: Vec::new(),
                    published_script_messages: 0,
                },
                objectives: MissionObjectives::default(),
                map_load: MapLoad {
                    map_definition_source: None,
                    preloaded_owned_chunky_map: None,
                    weather_definition_updates: Vec::new(),
                    map_name: String::new(),
                    map_loaded: false,
                    native_drawable_owner_required: false,
                    map_loading_phase: Default::default(),
                    last_map_settings: None,
                    spawned_map_object_ids: Vec::new(),
                    skirmish_starter_players: std::collections::HashSet::new(),
                },
            }),
            objects_to_destroy: VecDeque::new(),
            special_ops: Default::default(),
            #[cfg(test)]
            observations: Default::default(),
            behavior: UnitBehaviors::new(ai_manager),
            economy: Default::default(),
            events: SimulationEvents::default(),
            pathfinding_system,
            queued_audio_events: Default::default(),
            ambient_sound_retries: AmbientSoundRetries::default(),
            command_queue: VecDeque::new(),
            selection: Default::default(),
            partition_manager: {
                let mut manager = PartitionManager::with_scalar_owner(world_services.shroud());
                manager.set_map_extent(world_min, world_max);
                manager
            },
            mission: Default::default(),
        };
        instance.refresh_pathfinding_ai_definitions();
        instance.rebuild_objective_lookup();
        instance
    }

    /// Admit the canonical ordered GameData result into this receiving match.
    pub(crate) fn admit_historic_damage_limit(&mut self, limit: u32) {
        self.weapons.combat_system.admit_historic_damage_limit(limit);
    }

    /// Admit the effective ordered startup GameData sell percentage.
    pub(crate) fn admit_sell_percentage(&mut self, percentage: f32) {
        self.rules.combat_rules.session_sell_percentage = percentage;
    }

    /// Admit the ordered startup Multiplayer.ini beacon cap into this world.
    pub fn admit_max_beacons_per_player(&mut self, maximum: i32) {
        self.rules.combat_rules.max_beacons_per_player = maximum.max(0);
    }

    /// World bounds used for minimap/FOW projections.
    pub fn world_bounds(&self) -> (Vec3, Vec3) {
        (self.battle.bounds.world_min, self.battle.bounds.world_max)
    }

    pub fn fixed_step_diagnostics(&self) -> FixedStepDiagnostics {
        self.work.last_fixed_step_diagnostics
    }

    /// Override world dimensions when terrain provides authoritative size.
    pub fn override_world_size(&mut self, width: f32, height: f32) {
        self.override_world_size_with_effects(width, height, &mut Default::default())
    }

    pub(crate) fn override_world_size_with_effects(
        &mut self,
        width: f32,
        height: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.battle.bounds = WorldBounds::centered(width, height);
        self.refresh_receiving_object_map_status();
        let mut replacement =
            PathfindingSystem::new_with_origin(self.battle.bounds.world_min, width, height);
        replacement
            .grid
            .inherit_bridge_admission(&mut self.pathfinding_system.grid);
        replacement
            .grid
            .inherit_goal_ownership(&self.pathfinding_system.grid);
        self.pathfinding_system = replacement;
        self.refresh_pathfinding_ai_definitions();
        // Terrain-provided extent must seed TheRadar samples (C++ newMap).
        self.host_radar_on_map_loaded_with_effects(effects);
    }

    /// Reset method - matching C++ GameLogic interface
    pub fn reset(&mut self) {
        self.reset_with_effects_checked(&mut Default::default())
            .expect("GameLogic reset requires its receiving owners");
    }

    /// A reset must not discard an interpreter that is currently on a
    /// callback stack or erase a failed Team admission owned by this world.
    fn validate_reset_owners(&self) -> generals_sim::GameLogicResult<()> {
        if self.scenario.scripting.session_scripts.is_none() {
            return Err(generals_sim::GameLogicError::Configuration(
                "GameLogic reset requires its receiving script interpreter".into(),
            ));
        }
        if let Some(error) = self.team_creation_error() {
            return Err(error);
        }
        Ok(())
    }

    /// Validate the receiving reset boundary before NewGame changes its seed.
    pub(crate) fn validate_reset_with_effects(
        &self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.validate_reset_owners()?;
        if self.has_unregistered_host_objects() {
            return Err(generals_sim::GameLogicError::Configuration(
                "GameLogic reset cannot discard an unfinished Object constructor".into(),
            ));
        }
        self.validate_bulk_object_retirement_owners(effects)?;
        if !self.weapons.combat_particles.can_clear() {
            #[cfg(feature = "game_client")]
            {
                let manager = effects.particle_systems_mut().ok_or_else(|| {
                    generals_sim::GameLogicError::Configuration(
                        "GameLogic reset requires its live receiving particle manager".into(),
                    )
                })?;
                if !self.weapons.combat_particles.can_clear_with_client_manager(manager) {
                    return Err(generals_sim::GameLogicError::Configuration(
                        "GameLogic reset received a peer particle manager".into(),
                    ));
                }
            }
            #[cfg(not(feature = "game_client"))]
            return Err(generals_sim::GameLogicError::Configuration(
                "GameLogic reset requires its live receiving particle manager".into(),
            ));
        }
        Ok(())
    }

    /// Reset this world after retiring its registered Objects through the
    /// receiving presentation owner, when one is required.
    pub(crate) fn reset_with_effects_checked(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.with_own_services_mut(|this| {
            this.validate_reset_with_effects(effects)?;

            // C++ GameLogic::reset clears these controls and restores the
            // input/pause state before Object onDelete callbacks run.
            // Keep this prefix ahead of the ordered Object drain so callbacks
            // observe the reset session state.
            this.definitions.player_setup.command_overrides.clear();
            this.timing.is_paused = false;
            this.set_script_input_enabled(true);
            this.objects.suspend_ordinary_lookup_for_reset();

            this.destroy_all_objects_immediate_with_effects_checked(effects)?;
            this.reset_with_receiving_services(effects)
        })
    }

    fn reset_with_receiving_services(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.validate_reset_owners()?;
        self.scenario.scripting.intro_movie_playing = false;
        self.rules.match_rules.campaign_session_kind = super::host::CampaignSessionKind::None;
        crate::lock_or_recover(&self.host_trigger_world).admit_campaign_context(false);
        assert!(
            !self.has_unregistered_host_objects(),
            "GameLogic reset cannot discard an unfinished Object constructor"
        );
        // A partial native destructor is terminal. Replacing that session and
        // its native owner is a separate operation, never a successful reset.
        assert!(
            self.object_retirement_error().is_none(),
            "GameLogic reset cannot recover a failed native retirement; replace the session and native owner"
        );
        self.restore_combat_bonus_baseline();
        self.restore_tunnel_capacity_baseline();
        // Object teardown (run just before this) queues the stop requests for
        // every playing loop; the audio system outlives a logic reset (C++
        // TheAudio), so those stops are delivered rather than discarded.
        let teardown_stops: Vec<_> = self
            .queued_audio_events
            .drain_requests()
            .into_iter()
            .filter(|event| event.stop)
            .collect();
        self.queued_audio_events.reset();
        self.queued_audio_events.extend_admitted(teardown_stops);
        self.view.session_view.world_animations.clear();
        self.view.session_view.border_shroud_level = None;
        self.view.draw_effects.native_hulk_max_lifetime_override = -1;
        self.view.display_options.reset();
        self.rules.combat_rules.restore_weapon_and_locomotor_baselines();
        if let Some(crate::game_logic::game_logic::host::ReceivingTemplateBaseline::Snapshot(
            baseline,
        )) = &self.definitions.object_content.receiving_template_baseline
        {
            self.definitions.templates = (**baseline).clone();
            self.invalidate_build_facility_template_names_cache();
        }
        self.definitions.object_content.receiving_map_overrides_applied = false;
        if let Some(content) = &mut self.definitions.object_content.receiving_module_content {
            content.reset_map_overrides();
        }
        if let Some(definitions) = &mut self.definitions.object_content.receiving_object_definitions {
            definitions.reset_map_overrides();
        }
        self.refresh_receiving_client_templates();
        log::debug!("GameLogic::reset() - resetting game state");
        self.view.session_view.camera.settings.clear_map_rules();
        self.view.session_view.camera.clip_policy = self.view.session_view.camera.clip_policy.reset_seed();
        self.view.session_view.camera.shake_policy.clear_map_rules();
        self.view.session_view.camera.movement_policy.clear_map_rules();
        self.view.session_view.camera.input_policy.clear_map_rules();
        self.scenario.map_load.clear_overrides();
        self.view.draw_effects.host_ghost_draws.clear();
        self.definitions.map_definitions.restore_ai_upgrades_and_power();
        self.rules.combat_rules.physics_definitions.effective =
            self.rules.combat_rules.physics_definitions.base;
        self.restore_projectile_definition_base()
            .expect("previously admitted projectile base must remain valid across reset");
        self.rules.combat_rules.restore_damage_baselines();
        #[cfg(feature = "game_client")]
        self.reset_fx_definitions();
        self.weapons.combat_particles.reset_body_auto_particle_map_rules();
        self.rules.combat_rules.lighting_definitions.effective =
            self.rules.combat_rules.lighting_definitions.base.clone();
        self.definitions.map_definitions.terrain_road_definitions.reset_map();
        self.reset_ocl_map_definitions();
        self.apply_aidata_enable_repulsors();
        self.refresh_pathfinding_ai_definitions();
        Self::register_object_create_overrides_overlay();
        // Per-world shroud teardown — start_new_game /
        // clearGameData route through here (C++ GameLogic.cpp newGame calls
        // clearGameData before rebuilding the player list). Explicitly on
        // this world's own bundle. Constructors already create fresh state.
        self.objects
            .retire_owned_scalar_stamps(&mut self.partition_manager);
        crate::lock_or_recover(self.services.world_services.shroud()).reset_for_new_game();
        crate::write_or_recover(self.services.world_services.terrain()).begin_host_bridge_frame();
        crate::lock_factory(&self.team_factory).reset();
        #[cfg(feature = "game_client")]
        {
            self.view.draw_effects.host_physics_visuals = Default::default();
        }
        self.view.draw_effects.drawable_tint_envelopes.clear();
        self.finish_all_building_sounds();
        self.objects.clear();
        self.roster.ai_groups.reset();
        self.partition_manager = PartitionManager::with_scalar_owner(self.services.world_services.shroud());
        self.partition_manager
            .set_map_extent(self.battle.bounds.world_min, self.battle.bounds.world_max);
        self.mission.beacons.beacon_client.clear();
        self.scenario.scripting.named_script_cache.clear();
        self.scenario.scripting.session_difficulty = None;
        self.ambient_sound_retries.clear();
        // Projectile Objects, allocation, delayed damage, history, and pending
        // effects all end with this match; another world's combat is untouched.
        self.weapons.combat_system.reset_for_new_game();
        self.events.clear();
        self.economy.income.warehouse_healing.clear();
        self.scenario.scripting.mission_scripts.clear_warehouse_set_values();
        self.logistics.transports.host_dock_approach_queues.clear();
        self.battle.vision.clear();
        self.work.frame_scratch.clear_pass_caches();

        self.roster.players.clear();
        self.select_local_player(None);
        self.rules.match_rules.skirmish_rules.starting_cash = Player::DEFAULT_STARTING_MONEY;
        self.rules.match_rules.skirmish_rules.starting_cash_default =
            Some(Player::DEFAULT_STARTING_MONEY);
        // C++ GameLogic::reset (GameLogic.cpp:1140): "m_rankLevelLimit = 1000;
        // this is reset every game", written to this world's own roster cap.
        self.set_rank_level_limit(generals_sim::player_rank::DEFAULT_RANK_LEVEL_LIMIT);
        self.services.world_services
            .common()
            .ini
            .gameplay_defs
            .write()
            .rank
            .reset();
        self.definitions.player_setup.clear_admission();
        self.roster.object_ids = Default::default();
        self.roster.next_formation_id = 1;
        self.timing.frame = 0;
        self.reset_recurring_updates();
        // C++ GameLogic::reset (GameLogic.cpp:431).
        self.battle.area_queries.clear();
        // Constructor/restore order is per world. A reset clears this
        // world's trigger slots and never touches another GameLogic.
        let mut trigger_world = crate::lock_or_recover(&self.host_trigger_world);
        trigger_world.clear();
        trigger_world.set_current_frame(0);
        drop(trigger_world);
        self.timing.replay_pending.clear();
        self.weapons.gunnery.reset_discharges();
        self.logistics.field_operations.clear();
        self.battle.environment.hazard_hum.clear();
        self.weapons.gunnery.clear_ballistics();
        self.logistics.parked_hulls.clear();
        self.view.visual_world_epoch = self.view.visual_world_epoch.wrapping_add(1).max(1);
        self.view.next_visual_object_generation = 1;
        self.objects_to_destroy.clear();
        self.economy.gathering.clear();
        #[cfg(feature = "game_client")]
        if let Some(manager) = effects.particle_systems_mut() {
            self.weapons.combat_particles
                .clear_with_client_manager_checked(manager)
                .map_err(generals_sim::GameLogicError::Configuration)?;
        } else {
            self.weapons.combat_particles
                .clear()
                .map_err(generals_sim::GameLogicError::Configuration)?;
        }
        #[cfg(not(feature = "game_client"))]
        self.weapons
            .combat_particles
            .clear()
            .map_err(generals_sim::GameLogicError::Configuration)?;
        self.special_ops.special_power_strikes.clear();
        self.special_ops.deployments.clear_reinforcements();
        #[cfg(test)]
        {
            self.observations = Default::default();
        }
        self.special_ops.deployments.clear_leaflets_and_tunnels();
        self.behavior.upgrade_effects.host_upgrades.clear();
        self.economy.income.cash_bounty.clear();
        self.logistics.transports.battle_bus.clear();
        self.behavior.behavior_modules.clear_updates();
        self.weapons.warheads.clear_flights();
        self.special_ops.deliveries.clear();
        self.behavior.behavior_modules.clear_command_and_lifecycle_modules();
        self.economy.infrastructure.clear_passages();
        self.railroad_registry_reset();
        self.economy.infrastructure.railed_waypoints.clear();
        self.logistics.transports.clear_carriers();
        self.weapons.warheads.mine_manual_detonations = 0;
        self.logistics.healing.clear();

        self.weapons.warheads.microwaves.clear();
        self.logistics.airfields.clear();
        self.special_ops.tactical_powers.reset_offensive_powers();
        self.behavior.upgrade_effects.upgrade_module_log =
            crate::game_logic::host_upgrade_module::HostUpgradeModuleLog::default();
        self.special_ops.tactical_powers.clear_area_effects();
        self.special_ops.recon.clear_scans();
        self.special_ops.countermeasures.clear();
        self.special_ops.unit_abilities.hero_abilities.clear();
        self.economy.income.clear_income_sources();
        self.special_ops.recon.host_radar.clear();
        self.view.radar.reset();
        self.view.radar_map = Default::default();
        self.weapons.bombs.car_bomb.clear();
        self.special_ops.unit_abilities.clear_specialists();
        self.weapons.bombs.clear_explosives();
        self.special_ops.unit_abilities.clear_mobs();
        self.behavior.upgrade_effects.clear_unit_upgrades();
        #[cfg(test)]
        self.weapons.contamination.scud_poison_zones.clear();
        self.weapons.contamination.nuke_cannon_registry.clear();
        self.weapons.contamination.toxin_tractor.clear();
        self.weapons.weapon_fire.pending_patriot_assists.clear();
        // Restart this match's selected stream. Another world's setup or a
        // menu's process RNG reseed cannot change this owner.
        self.timing.logic_random.seed_random(self.timing.logic_base_seed);
        self.timing.is_paused = false;
        self.timing.simulation_clock = generals_sim::time::SimulationClock::default();
        self.work.last_fixed_step_diagnostics = FixedStepDiagnostics::default();
        self.scenario.map_load.reset_phase();
        self.scenario.victory.victory_conditions.reset();
        self.clear_victory_observation();
        self.feedback.clear_object_events();
        self.rules.match_rules.is_scoring_enabled = true;
        self.feedback.eva_announcements.reset();
        self.scenario.scripts_loaded = false;
        self.definitions.player_setup.install_multiplayer_scripts = false;
        self.scenario.scripting.clear_script_events();
        self.mission.cinematics.reset();
        self.scenario.map_load.clear_spawns();
        self.special_ops.tactical_powers.pending_special_abilities.clear();
        self.scenario.objectives.mission_objectives.clear();
        self.rebuild_objective_lookup();
        self.mission.alerts.clear();
        self.economy.sell_list.clear();
        self.special_ops.tactical_powers.special_power_completion_log =
            crate::game_logic::host_special_power_completion_die::HostSpecialPowerCompletionLog::default();
        self.mission.script_view.pending_camera_focus = None;
        self.view.session_view.pending_focus_previous_target = None;
        self.view.session_view.scripted.motion = Default::default();
        self.view.session_view.scripted.path_arrived = false;
        self.view.session_view.camera.cancel_scalar_movements();
        self.view.session_view.scripted.camera_follow_target = None;
        self.view.session_view.scripted.camera_tether_play = None;
        self.view.session_view.pending_letterbox_visibility.clear();
        self.view.session_view
            .letterbox_visibility_delivered_since_present = false;
        self.view.session_view.scripted.script_default_camera_pitch = 0.0;
        self.view.session_view.scripted.script_default_camera_angle = 0.0;
        self.view.session_view.scripted.script_default_camera_max_height = 1.0;
        self.view.session_view.scripted.script_camera_freeze_time = false;
        self.mission.script_view.reset_camera_requests();
        self.mission.script_hud.reset();
        self.mission.beacons.clear_markers();
        self.battle.terrain = None;
        self.battle.environment.clear_simulation();
        self.battle.environment.weather_state = RuntimeWeatherState::default();
        // Host AI is match-scoped. Wipe so rematch / start_new_game cannot leave
        // orphan AI slots with stale object_ids while players were cleared above.
        // load_map does not call reset, so preserve_host_players still keeps AI.
        // GameLogic::reset -> AI::reset -> Pathfinder::reset clears the
        // receiving match's queued object IDs before the next match starts.
        self.pathfinding_system.reset_for_new_timeline();
        self.behavior.ai_manager = AIManager::with_team_factory(self.team_factory.clone());
        // GameLogic.cpp resets the ScriptEngine after Object teardown and AI.
        // The owned command queue is not the already-admitted native command
        // batch: that batch remains with its continuation until the source
        // update reaches its ordinary end-of-frame command-list cleanup.
        self.script_interpreter_mut()
            .expect("reset preflight retained the receiving interpreter")
            .reset();
        self.command_queue.clear();
        log::debug!("GameLogic::reset() complete");
        Ok(())
    }
}

#[cfg(test)]
mod ownership_tests {
    use super::*;

    #[test]
    fn reset_releases_only_this_worlds_airfields_and_deliveries() {
        let mut first = GameLogic::new();
        let mut peer = GameLogic::new();
        let field = ObjectId(30);
        let plane = ObjectId(31);
        for world in [&mut first, &mut peer] {
            world.logistics.airfields.runways.ensure_layout(field, 1);
            assert!(world.logistics.airfields.runways.slots_mut(field)[0].reserve(plane, true));
            world.special_ops.deliveries.carpet_bomb.transports_spawned = 2;
            world.observations.support.repair_vehicle_heals = 3;
            world.observations.support.last_crate_drop_spawned = 4;
        }
        let default_rank_by_destination = peer
            .logistics.field_operations
            .fieldcraft
            .experiment
            .rank_by_destination;
        first
            .logistics.field_operations
            .fieldcraft
            .experiment
            .rank_by_destination = !default_rank_by_destination;
        first.reset();
        assert!(first.logistics.airfields.runways.slots(field).is_empty());
        assert_eq!(first.special_ops.deliveries.carpet_bomb.transports_spawned, 0);
        assert_eq!(first.observations.support.repair_vehicle_heals, 0);
        assert_eq!(first.observations.support.last_crate_drop_spawned, 0);
        assert_eq!(
            first
                .logistics.field_operations
                .fieldcraft
                .experiment
                .rank_by_destination,
            default_rank_by_destination
        );
        assert_eq!(peer.logistics.airfields.runways.slots(field)[0].occupant, Some(plane));
        assert_eq!(peer.special_ops.deliveries.carpet_bomb.transports_spawned, 2);
        assert_eq!(peer.observations.support.repair_vehicle_heals, 3);
    }

    #[test]
    fn reset_keeps_admitted_rules_and_restarts_only_the_selected_match() {
        let mut first = GameLogic::new();
        let mut peer = GameLogic::new();
        first.admit_sell_percentage(0.625);
        peer.admit_sell_percentage(0.25);
        for world in [&mut first, &mut peer] {
            world.set_draw_icon_ui(false);
            world.mission.script_view.pending_camera_focus = Some(Vec3::X);
            world.mission.script_view.visual_speed_multiplier = 2.0;
            world.mission.alerts.eva_low_power_next_frame = 77;
            world.weapons.gunnery.next_weapon_discharge_sequence = 12;
        }

        first.reset();

        assert_eq!(first.rules.combat_rules.session_sell_percentage, 0.625);
        assert!(first.get_draw_icon_ui());
        assert_eq!(first.mission.script_view.pending_camera_focus, None);
        assert_eq!(first.mission.script_view.visual_speed_multiplier, 1.0);
        assert_eq!(first.mission.alerts.eva_low_power_next_frame, 0);
        assert_eq!(first.weapons.gunnery.next_weapon_discharge_sequence, 1);

        assert_eq!(peer.rules.combat_rules.session_sell_percentage, 0.25);
        assert!(!peer.get_draw_icon_ui());
        assert_eq!(peer.mission.script_view.pending_camera_focus, Some(Vec3::X));
        assert_eq!(peer.mission.script_view.visual_speed_multiplier, 2.0);
        assert_eq!(peer.mission.alerts.eva_low_power_next_frame, 77);
        assert_eq!(peer.weapons.gunnery.next_weapon_discharge_sequence, 12);
    }

    #[test]
    fn test_observations_reset_with_their_match() {
        let mut first = GameLogic::new();
        let mut second = GameLogic::new();
        first.observations.support.last_cash_hack_request_amount = 800;
        first.observations.support.last_crate_drop_spawned = 7;
        first.observations.combat.weapon_laser_beams_spawned = 4;
        second.observations.combat.weapon_laser_beams_spawned = 2;
        first.reset();
        assert_eq!(first.observations.support.last_cash_hack_request_amount, 0);
        assert_eq!(first.observations.support.last_crate_drop_spawned, 0);
        assert_eq!(first.observations.combat.weapon_laser_beams_spawned, 0);
        assert_eq!(second.observations.combat.weapon_laser_beams_spawned, 2);
    }

    #[test]
    fn two_game_logic_instances_interleaved_on_one_thread_stay_isolated() {
        // Nested with_own_services: inner world wins; outer restored after.
        let a = GameLogic::new();
        let b = GameLogic::new();
        let rank_a = 11;
        let rank_b = 22;
        a.services.world_services
            .session_flags()
            .game_start_rank_points
            .store(rank_a, std::sync::atomic::Ordering::Relaxed);
        b.services.world_services
            .session_flags()
            .game_start_rank_points
            .store(rank_b, std::sync::atomic::Ordering::Relaxed);

        a.with_own_services(|| {
            assert_eq!(
                gamelogic::system::engine_stores::active_services()
                    .session_flags()
                    .game_start_rank_points
                    .load(std::sync::atomic::Ordering::Relaxed),
                rank_a
            );
            b.with_own_services(|| {
                assert_eq!(
                    gamelogic::system::engine_stores::active_services()
                        .session_flags()
                        .game_start_rank_points
                        .load(std::sync::atomic::Ordering::Relaxed),
                    rank_b
                );
                assert!(std::sync::Arc::ptr_eq(
                    &gamelogic::system::engine_stores::active_services(),
                    &b.services.world_services
                ));
            });
            assert_eq!(
                gamelogic::system::engine_stores::active_services()
                    .session_flags()
                    .game_start_rank_points
                    .load(std::sync::atomic::Ordering::Relaxed),
                rank_a
            );
            assert!(std::sync::Arc::ptr_eq(
                &gamelogic::system::engine_stores::active_services(),
                &a.services.world_services
            ));
        });
    }

    #[test]
    fn constructing_candidate_does_not_publish_it() {
        let live = GameLogic::initialize();
        live.install_as_active_stores();

        let live_stores = Arc::clone(&live.services.world_services);

        let candidate = GameLogic::new();
        assert!(Arc::ptr_eq(
            &gamelogic::system::engine_stores::active_services(),
            &live_stores
        ));

        assert!(!Arc::ptr_eq(&candidate.services.world_services, &live_stores));
        drop(candidate);
        assert!(Arc::ptr_eq(
            &gamelogic::system::engine_stores::active_services(),
            &live_stores
        ));

        {
            let candidate = GameLogic::new();
            let _stage = crate::cnc_game_engine::runtime_world_stage::HostRuntimeWorldStage::begin(
                &candidate.services.world_services,
            );
            let staged = GameLogic::initialize();
            assert!(Arc::ptr_eq(
                &gamelogic::system::engine_stores::active_services(),
                &live_stores
            ));

            drop(staged);
        }

        let initialized = GameLogic::initialize();
        assert!(Arc::ptr_eq(
            &gamelogic::system::engine_stores::active_services(),
            &live_stores
        ));

        drop(initialized);
        assert!(Arc::ptr_eq(
            &gamelogic::system::engine_stores::active_services(),
            &live_stores
        ));
    }

    #[test]
    fn same_named_team_home_is_resolved_in_each_constructed_world() {
        use game_engine::common::{dict::Dict, well_known_keys::key_team_home};
        use gamelogic::system::map_loader::{Coord3D, MapData, MapWaypoint};
        use gamelogic::team::WorldTeamCatalogHost;

        let seed_home = |world: &GameLogic, location| {
            let mut map = MapData::new();
            map.width = 2;
            map.height = 2;
            map.heightmap = vec![0; 4];
            map.waypoints.push(MapWaypoint {
                id: 53,
                name: "SharedHome".into(),
                location,
                path_label1: String::new(),
                path_label2: String::new(),
                path_label3: String::new(),
                bi_directional: false,
            });
            world
                .services.world_services
                .terrain()
                .write()
                .unwrap()
                .load_map_data(map);
        };

        let first = GameLogic::new();
        let first_home = Coord3D::new(17.0, 3.0, 0.0);
        seed_home(&first, first_home);
        let second = GameLogic::new();
        let second_home = Coord3D::new(81.0, 5.0, 0.0);
        seed_home(&second, second_home);

        let mut dict = Dict::new();
        dict.set_ascii_string(key_team_home(), "SharedHome");
        for (world, expected) in [(&second, second_home), (&first, first_home)] {
            let mut host = WorldTeamCatalogHost::new(&world.services.world_services);
            let (prototype, _) = world
                .team_factory
                .lock()
                .unwrap()
                .init_team_owned_with_effects_and_host(
                    "HomeTeam".into(),
                    "".into(),
                    false,
                    Some(&dict),
                    None,
                    &mut host,
                )
                .unwrap();
            assert!(prototype.has_home_location());
            assert_eq!(prototype.home_location(), expected);
        }
    }
}

include!("construct_defaults.rs");

#[cfg(test)]
mod script_owner_tests {
    use super::*;
    use game_engine::common::common_services::ApplicationChannels;

    fn popup(logic: &GameLogic) -> usize {
        let hooks = &logic.scenario.scripting.mission_scripts;
        hooks.push_popup_message(ScriptPopupMessageRequest {
            message: "Objective".to_owned(),
            x_percent: 50,
            y_percent: 50,
            width: 40,
            pause: false,
            pause_music: false,
            popup_generation: 0,
        });
        hooks.drain_popup_message_requests()[0].popup_generation
    }

    #[test]
    fn popup_acknowledgements_survive_world_replacement_in_the_same_application() {
        let application = Arc::new(ApplicationChannels::new());
        let first = GameLogic::in_application(&application);
        let peer = GameLogic::in_application(&Arc::new(ApplicationChannels::new()));
        let previous = first.with_own_services(|| popup(&first));
        drop(first);
        let replacement = GameLogic::in_application(&application);
        let current = peer.with_own_services(|| popup(&replacement));
        assert_ne!(current, previous, "a delayed ACK must not dismiss a new popup");
        assert_ne!(current, 0);
        assert_eq!(peer.with_own_services(|| popup(&peer)), previous);
    }

    #[test]
    fn speech_caption_uses_the_receiving_world_language_during_peer_callbacks() {
        let application = Arc::new(ApplicationChannels::new());
        let owner = GameLogic::in_application(&application);
        let peer = GameLogic::in_application(&Arc::new(ApplicationChannels::new()));
        let language = tempfile::tempdir().unwrap();
        let label = "DIALOGEVENT:OwnerSpeechSubtitle";
        std::fs::write(
            language.path().join("TestLanguage.json"),
            format!(r#"{{"{label}":"Hold the line"}}"#),
        )
        .unwrap();
        owner.with_own_services(|| {
            crate::localization::set_search_paths(&[language.path().to_owned()]);
            crate::localization::set_language("TestLanguage");
        });
        let hooks = &owner.scenario.scripting.mission_scripts;
        peer.with_own_services(|| hooks.admit_speech_caption("OwnerSpeech"));
        let captions = hooks.drain_military_captions();
        assert_eq!(captions.len(), 1);
        assert_eq!(captions[0].text, label);
        assert_eq!(captions[0].duration_ms, 8000);
        owner.with_own_services(|| {
            peer.scenario.scripting.mission_scripts.admit_speech_caption("OwnerSpeech");
        });
        assert!(
            peer.scenario.scripting.mission_scripts.drain_military_captions().is_empty()
        );
        drop(owner);
        let replacement = GameLogic::in_application(&application);
        let hooks = &replacement.scenario.scripting.mission_scripts;
        hooks.admit_speech_caption("OwnerSpeech");
        assert_eq!(hooks.drain_military_captions()[0].text, label);
    }
}
