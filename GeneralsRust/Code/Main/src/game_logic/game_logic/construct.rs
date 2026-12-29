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
        self.display_options.draw_icon_ui
    }

    pub(crate) fn set_draw_icon_ui(&mut self, enabled: bool) {
        self.display_options.draw_icon_ui = enabled;
    }

    pub(crate) fn show_behind_building_markers(&self) -> bool {
        self.display_options.show_behind_building_markers
    }

    pub(crate) fn set_show_behind_building_markers(&mut self, enabled: bool) {
        self.display_options.show_behind_building_markers = enabled;
    }

    pub(crate) fn show_dynamic_lod(&self) -> bool {
        self.display_options.show_dynamic_lod
    }

    pub(crate) fn set_show_dynamic_lod(&mut self, enabled: bool) {
        self.display_options.show_dynamic_lod = enabled;
    }

    pub(in crate::game_logic) fn drain_warehouse_set_value_requests(&self) -> Vec<(String, i32)> {
        self.scripting.mission_scripts.drain_warehouse_set_values()
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn queue_warehouse_set_value_request(&self, name: &str, cash: i32) {
        self.scripting
            .mission_scripts
            .queue_warehouse_set_value(name, cash);
    }

    pub fn new() -> Self {
        Self::from_world_services(gamelogic::system::engine_stores::new_world_services())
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
        let mission_hooks = MissionScriptHooks::new();

        let ai_definitions = crate::game_logic::ai_definitions::AiDefinitions::from_base(
            game_engine::common::ini::ini_ai_data::AIData::default(),
        );
        // The same existing playback namespace also binds lookup registration.
        // Hoisting this one allocation creates no additional identity owner.
        let live_draw_playback_world = std::sync::Arc::new(());
        // C++ TheTeamFactory belongs to this world: logic and its containers
        // share the one factory the world owns.
        let team_factory = world_services.team_factory().clone();
        let main_services = std::sync::Arc::new(crate::main_services::MainServices::new());
        // Upgrade.cpp:236–254 reserves the three bits before authored upgrades.
        let common = world_services.common();
        common.initialize_lifetime_upgrades();
        let mut upgrade_definitions = game_engine::common::system::upgrade::UpgradeCenter::new();
        common.seed_upgrade_center(&mut upgrade_definitions);

        // Some registries are constructed in interleaved phases. Keep those calls
        // in their original order before assembling the owning systems.
        let host_ghost_draws = Default::default();
        let radar = game_engine::common::system::radar::RadarSystem::new();
        let radar_map = Default::default();
        let combat_rules = CombatRules::default();
        let surface_work = Default::default();
        let landscape = Default::default();
        let atmosphere = Default::default();
        let motion_rules = Default::default();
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
        let weather_definition_updates = Vec::new();
        let feedback = MatchFeedback::default();

        // C++ GameEngine.cpp:468-481 admits content before the world.
        let host_world_services = std::sync::Arc::clone(&world_services);
        let host_main_services = std::sync::Arc::clone(&main_services);
        let host_team_factory = team_factory.clone();
        let prepared_map_sides = generals_sim::sides::SidesList::new();
        let prepared_player_controllers = Default::default();
        let draw_effects = ObjectDrawEffects {
            host_ghost_draws,
            #[cfg(feature = "game_client")]
            host_physics_visuals: Default::default(),
            drawable_tint_envelopes: crate::game_logic::DrawableTintEnvelopes::default(),
            native_hulk_max_lifetime_override: -1,
        };
        let combat_priorities = std::collections::HashMap::new();

        let objects = HostObjectStore::new_for_world(&live_draw_playback_world);
        let ai_groups = Default::default();
        let warehouse_healing = Default::default();
        let vision = VisionPass::default();
        let particle_bone_sync_cache = Default::default();
        let particle_bone_owners_scratch = Default::default();
        let radar_sync_specs_scratch = Vec::new();
        #[cfg(feature = "game_client")]
        let surface_impacts = Vec::new();
        let physics_ground_heights_scratch = Vec::new();
        let partition_contacts_scratch = Default::default();
        let movement_filtered_ids_scratch = Vec::new();
        let movement_mobile_ids_scratch = Vec::new();
        let tick_work = Default::default();
        let combat_armed_ids_scratch = Vec::new();
        let physics_ground_cache = Default::default();
        let radar_live_cache = Default::default();

        let players = game_engine::common::fast_hash::FxHashMap::default();
        let player_setup = PlayerSetup {
            prepared_map_sides,
            prepared_player_controllers,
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
        let object_ids = Default::default();
        let display_options = DisplayOptions::default();
        let replay_pending = crate::command_system::ReplayPendingState::default();
        let area_queries = TriggerAreaQueries::default();
        let host_dock_approach_queues = Default::default();
        let field_operations = FieldOperations::default();
        let parked_hulls = Vec::new();
        let faults = Default::default();
        let hazard_hum = Default::default();

        let gunnery = Gunnery::default();
        let match_rules = MatchRules::default();
        let victory = MatchVictory::default();
        let objects_to_destroy = VecDeque::new();
        let combat_particles = crate::game_logic::combat_particles::CombatParticleHost::new();

        let special_power_strikes =
            crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistry::new();
        let host_paradrops = crate::game_logic::host_paradrop::HostParadropRegistry::new();
        let host_ambushes = crate::game_logic::host_ambush::HostAmbushRegistry::new();
        #[cfg(test)]
        let observations = Default::default();
        let deployments = PowerDeployments {
            host_paradrops,
            host_ambushes,
            host_leaflet_drops: crate::game_logic::host_leaflet_drop::HostLeafletDropRegistry::new(
            ),
            host_sneak_attacks: generals_sim::sneak_attack::HostSneakAttackRegistry::new(),
        };
        let host_upgrades = crate::game_logic::host_upgrades::HostUpgradeRegistry::new();
        let cash_bounty = crate::game_logic::host_cash_bounty::HostCashBountyRegistry::new();
        let battle_bus = crate::game_logic::host_battle_bus::HostBattleBusRegistry::new();
        let deploy_style_reg = crate::game_logic::host_deploy_style::HostDeployStyleRegistry::new();
        let tensile_formation_reg =
            crate::game_logic::host_tensile_formation::HostTensileFormationRegistry::new();
        let status_bits_upgrade_reg =
            crate::game_logic::host_status_bits_upgrade::HostStatusBitsUpgradeRegistry::new();
        let base_regenerate_reg =
            crate::game_logic::host_base_regenerate::HostBaseRegenerateRegistry::new();
        let passengers_fire_upgrade_reg =
            crate::game_logic::host_passengers_fire_upgrade::HostPassengersFireUpgradeRegistry::new(
            );
        let animation_steering_reg =
            crate::game_logic::host_animation_steering::HostAnimationSteeringRegistry::new();
        let active_shroud_upgrade_reg =
            crate::game_logic::host_active_shroud_upgrade::HostActiveShroudUpgradeRegistry::new();
        let float_update_reg = crate::game_logic::host_float_update::HostFloatUpdateRegistry::new();
        let prone_update_reg = crate::game_logic::host_prone_update::HostProneUpdateRegistry::new();
        let radius_decal_update_reg =
            crate::game_logic::host_radius_decal_update::HostRadiusDecalUpdateRegistry::new();
        let spectre_gunship_deployment_reg = crate::game_logic::host_spectre_gunship_deployment::HostSpectreGunshipDeploymentRegistry::new();
        let smart_bomb_target_homing_reg =
            crate::game_logic::host_smart_bomb_target_homing::HostSmartBombTargetHomingRegistry::new();
        let ocl_special_power_reg =
            crate::game_logic::host_ocl_special_power::HostOclSpecialPowerRegistry::new();
        let debris_lod = generals_sim::debris::DebrisLodState::new();
        let ocl_fire_weapon_attack_reg =
            crate::game_logic::host_ocl_fire_weapon_attack::HostOclFireWeaponAttackRegistry::new();
        let fuel_air_gas_reg =
            crate::game_logic::host_fuel_air_gas_slow_death::HostFuelAirGasRegistry::new();
        let neutron_missile_update_reg =
            crate::game_logic::host_neutron_missile_update::HostNeutronMissileUpdateRegistry::new();
        let scud_storm_missile_flight_reg =
            crate::game_logic::host_scud_storm_missile_flight::HostScudStormMissileFlightRegistry::new(
            );

        let deliveries = Default::default();
        let behavior_modules = UnitBehaviorModules {
            deploy_style_reg,
            tensile_formation_reg,
            status_bits_upgrade_reg,
            base_regenerate_reg,
            passengers_fire_upgrade_reg,
            animation_steering_reg,
            active_shroud_upgrade_reg,
            float_update_reg,
            prone_update_reg,
            radius_decal_update_reg,
            command_button_hunt_reg:
                crate::game_logic::host_command_button_hunt::HostCommandButtonHuntRegistry::new(),
            preorder_create_reg:
                crate::game_logic::host_preorder_create::HostPreorderCreateRegistry::new(),
            upgrade_die_reg: crate::game_logic::host_upgrade_die::HostUpgradeDieRegistry::new(),
        };
        let infrastructure = TransportInfrastructure::default();
        let transports = TransportUnits {
            host_dock_approach_queues,
            battle_bus,
            combat_chinook: crate::game_logic::host_combat_chinook::HostCombatChinookRegistry::new(
            ),
            listening_outpost:
                crate::game_logic::host_listening_outpost::HostListeningOutpostRegistry::new(),
            troop_crawler: crate::game_logic::host_troop_crawler::HostTroopCrawlerRegistry::new(),
        };
        let healing = ArmyHealing::default();
        let warheads = WarheadModules {
            spectre_gunship_deployment_reg,
            smart_bomb_target_homing_reg,
            ocl_special_power_reg,
            debris_lod,
            ocl_fire_weapon_attack_reg,
            fuel_air_gas_reg,
            neutron_missile_update_reg,
            scud_storm_missile_flight_reg,
            mine_manual_detonations: 0,
            microwaves: crate::game_logic::host_microwave::HostMicrowaveRegistry::new(),
        };

        let airfields = Default::default();
        let emp_pulses = crate::game_logic::host_emp_pulse::HostEmpPulseRegistry::new();
        let baikonur_launches =
            crate::game_logic::host_baikonur_launch::HostBaikonurLaunchRegistry::new();
        let defector_special =
            crate::game_logic::host_defector_special_power::HostDefectorSpecialPowerRegistry::new();
        let upgrade_module_log =
            crate::game_logic::host_upgrade_module::HostUpgradeModuleLog::default();
        let replace_grant_command_upgrades =
            crate::game_logic::host_replace_object_upgrade::HostReplaceGrantCommandUpgradeLog::default(
            );
        let sub_objects_upgrades =
            crate::game_logic::host_sub_objects_upgrade::HostSubObjectsUpgradeLog::default();
        let frenzies = crate::game_logic::host_frenzy::HostFrenzyRegistry::new();
        let battle_plans = crate::game_logic::host_strategy_center::HostBattlePlanRegistry::new();
        let emergency_repairs =
            crate::game_logic::host_emergency_repair::HostEmergencyRepairRegistry::new();
        let cleanup_areas = crate::game_logic::host_cleanup_area::HostCleanupAreaRegistry::new();
        let gps_scramblers = crate::game_logic::host_gps_scrambler::HostGpsScramblerRegistry::new();
        let bunker_buster = crate::game_logic::host_bunker_buster::HostBunkerBusterRegistry::new();

        let radar_scans = crate::game_logic::host_radar_scan::HostRadarScanRegistry::new();
        let spy_satellites = crate::game_logic::host_spy_satellite::HostSpySatelliteRegistry::new();
        #[cfg(feature = "game_client")]
        let spy_grid_decals = Default::default();
        let spy_drones = crate::game_logic::host_spy_drone::HostSpyDroneRegistry::new();
        let countermeasures = generals_sim::combat::countermeasures::CountermeasuresRegistry::new();
        let cia_intelligence =
            crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry::new();
        let hero_abilities = crate::game_logic::host_hero_abilities::HostHeroAbilityRegistry::new();
        let income = IncomeSources {
            warehouse_healing,
            cash_bounty,
            black_markets: crate::game_logic::host_black_market::HostBlackMarketRegistry::new(),
            oil_derricks: crate::game_logic::host_oil_derrick::HostOilDerrickRegistry::new(),
            hacker_income: crate::game_logic::host_hacker_income::HostHackerIncomeRegistry::new(),
            supply_drop_zones:
                crate::game_logic::host_supply_drop_zone::HostSupplyDropZoneRegistry::new(),
            host_deliver_payloads:
                crate::game_logic::host_deliver_payload::HostDeliverPayloadRegistry::new(),
            host_money_crates: crate::game_logic::host_money_crate::HostMoneyCrateRegistry::new(),
        };
        let recon = Reconnaissance {
            radar_scans,
            spy_satellites,
            #[cfg(feature = "game_client")]
            spy_grid_decals,
            spy_drones,
            cia_intelligence,
            host_radar: crate::game_logic::host_radar::HostRadarRegistry::new(),
        };
        let car_bomb = crate::game_logic::host_car_bomb::HostCarBombRegistry::new();
        let saboteur = crate::game_logic::host_saboteur::HostSaboteurRegistry::new();
        let usa_pilot = crate::game_logic::host_usa_pilot::HostUsaPilotRegistry::new();
        let gla_worker = crate::game_logic::host_gla_worker::HostGlaWorkerRegistry::new();
        let bomb_truck_disguise =
            crate::game_logic::host_bomb_truck_disguise::HostBombTruckDisguiseRegistry::new();
        let bombs = BombAndFireEffects {
            car_bomb,
            nuclear_tanks: crate::game_logic::host_nuclear_tanks::HostNuclearTanksRegistry::new(),
            booby_trap: generals_sim::combat::booby_trap::BoobyTrapRegistry::new(),
            sticky_bomb_detonations_in_progress: Default::default(),
            helix_napalm: crate::game_logic::host_helix_napalm::HostHelixNapalmRegistry::new(),
            fire_walls: crate::game_logic::host_firewall::HostFireWallRegistry::new(),
            inferno_fire_zones:
                crate::game_logic::host_inferno_cannon::HostInfernoFireZoneRegistry::new(),
            aurora_bombs: crate::game_logic::host_aurora_bomb::HostAuroraBombRegistry::new(),
        };

        let unit_abilities = UnitAbilities {
            hero_abilities,
            saboteur,
            usa_pilot,
            gla_worker,
            bomb_truck_disguise,
            angry_mobs: crate::game_logic::host_angry_mob::HostAngryMobRegistry::new(),
            mob_member_slaved_updates: Default::default(),
        };
        let upgrade_effects = UpgradeEffects {
            host_upgrades,
            upgrade_module_log,
            replace_grant_command_upgrades,
            sub_objects_upgrades,
            stealth_fighter_science:
                crate::game_logic::host_stealth_fighter::HostStealthFighterRegistry::new(),
            unit_training: crate::game_logic::host_unit_training::HostUnitTrainingRegistry::new(),
        };
        let contamination = ContaminationWeapons::default();
        let weapon_fire = WeaponFire::default();

        let session_view = crate::presentation_frame::SessionView::default();
        let snapshot_cache = SnapshotCache::default();
        // Construction never consumes or adopts another world’s stream.
        let logic_random = game_engine::common::random_value::SessionRandom::default();
        let simulation_clock = generals_sim::time::SimulationClock::default();
        let last_fixed_step_diagnostics = FixedStepDiagnostics::default();

        let object_content = ObjectContent::default();
        let templates = HashMap::new();
        let template_cache = TemplateCache::default();
        let map_name = String::new();
        let map_loading_phase = Default::default();

        let combat_system = CombatSystem::new();
        let events = SimulationEvents::default();
        let pathfinding_system =
            PathfindingSystem::new_with_origin(world_min, bounds.world_width, bounds.world_height);
        let ai_manager = AIManager::with_team_factory(team_factory);
        let queued_audio_events = Default::default();
        let ambient_sound_retries = AmbientSoundRetries::default();
        let command_queue = VecDeque::new();
        let gathering = GatheringEvents::default();
        let pending_special_abilities = HashMap::new();

        let mut instance = Self {
            radar,
            radar_map,
            combat_rules,
            motion_rules,
            object_lifecycle_callback_depth: 0,
            map_definitions,
            feedback,
            world_services: host_world_services,
            main_services: host_main_services,
            application_assets: None,
            host_trigger_world,
            team_factory: host_team_factory,
            draw_effects,
            combat_priorities,
            enable_repulsors: false,
            retaliate_friends_radius: 120.0,
            max_retaliate_distance: 210.0,
            host_logic_step_active: false,
            objects,
            ai_groups,
            vision,
            tick_work,
            players,
            local_player_id: None,
            player_setup,
            object_ids,
            next_formation_id: 1,
            frame: 0,
            display_options,
            replay_pending,
            area_queries,
            field_operations,
            parked_hulls,
            faults,
            gunnery,
            visual_world_epoch: 1,
            next_visual_object_generation: 1,
            live_draw_playback_world,
            match_rules,
            bounds,
            victory,
            objects_to_destroy,
            combat_particles,
            special_power_strikes,
            #[cfg(test)]
            observations,
            deployments,
            deliveries,
            behavior_modules,
            infrastructure,
            transports,
            healing,
            warheads,
            airfields,
            countermeasures,
            income,
            recon,
            bombs,
            unit_abilities,
            upgrade_effects,
            contamination,
            weapon_fire,
            session_view,
            snapshot_cache,
            logic_random,
            logic_base_seed: 0,
            is_paused: false,
            simulation_clock,
            last_fixed_step_diagnostics,
            object_content,
            templates,
            template_cache,
            combat_system,
            events,
            pathfinding_system,
            ai_manager,
            scripts_loaded: false,
            mission_script_counter: 0,
            queued_audio_events,
            ambient_sound_retries,
            command_queue,
            gathering,
            selected_objects: Vec::new(),
            selection_changed_frame: 0,
            partition_manager: {
                let mut manager = PartitionManager::with_scalar_owner(world_services.shroud());
                manager.set_map_extent(world_min, world_max);
                manager
            },
            alerts: PlayerAlerts::default(),
            sell_list: Default::default(),
            tactical_powers: TacticalPowers {
                emp_pulses,
                baikonur_launches,
                defector_special,
                frenzies,
                battle_plans,
                emergency_repairs,
                cleanup_areas,
                gps_scramblers,
                bunker_buster,
                pending_special_abilities,
                special_power_completion_log: Default::default(),
            },
            script_view: ScriptedView::default(),
            script_hud: ScriptedHud::default(),
            beacons: MatchBeacons::default(),
            scripting: MatchScripts {
                mission_script_failures: 0,
                session_difficulty: None,
                session_scripts: Some(Box::new(
                    crate::game_logic::script_execution::SessionScripts::new(&world_services),
                )),
                script_input_enabled: true,
                intro_movie_playing: false,
                named_script_cache: Default::default(),
                script_event_pump_in_flight: Arc::new(AtomicBool::new(false)),
                loaded_script_lists: Vec::new(),
                mission_scripts: mission_hooks,
                script_broadcasts: Vec::new(),
                new_script_messages: Vec::new(),
            },
            cinematics: Cinematics::default(),
            objectives: MissionObjectives::default(),
            map_load: MapLoad {
                map_definition_source: None,
                preloaded_owned_chunky_map: None,
                weather_definition_updates,
                map_name,
                map_loaded: false,
                native_drawable_owner_required: false,
                map_loading_phase,
                last_map_settings: None,
                spawned_map_object_ids: Vec::new(),
                skirmish_starter_players: std::collections::HashSet::new(),
            },
            terrain: None,
            terrain_visuals: TerrainVisuals::default(),
            environment: MatchEnvironment {
                last_bolt: None,
                surface_work,
                landscape,
                atmosphere,
                ground_surface: None,
                hazard_hum,
                weather_state: RuntimeWeatherState::default(),
                rest_surface: None,
            },
            recurring_updates: generals_sim::recurring::RecurringUpdates::new(),
            frame_scratch: FrameScratch {
                particle_bone_sync_cache,
                particle_bone_owners_scratch,
                radar_sync_specs_scratch,
                #[cfg(feature = "game_client")]
                surface_impacts,
                max_gun_reach: 0.,
                physics_ground_heights_scratch,
                partition_contacts_scratch,
                movement_filtered_ids_scratch,
                #[cfg(test)]
                observed_flight_steps: None,
                movement_mobile_ids_scratch,
                combat_armed_ids_scratch,
                physics_ground_cache_terrain_gen: 0,
                physics_ground_cache,
                radar_live_cache_context: None,
                radar_live_cache,
                frame_object_ids: Vec::new(),
            },
        };
        instance.refresh_pathfinding_ai_definitions();
        instance.rebuild_objective_lookup();
        instance
    }

    /// Admit the canonical ordered GameData result into this receiving match.
    pub(crate) fn admit_historic_damage_limit(&mut self, limit: u32) {
        self.combat_system.admit_historic_damage_limit(limit);
    }

    /// Admit the effective ordered startup GameData sell percentage.
    pub(crate) fn admit_sell_percentage(&mut self, percentage: f32) {
        self.combat_rules.session_sell_percentage = percentage;
    }

    /// Admit the ordered startup Multiplayer.ini beacon cap into this world.
    pub fn admit_max_beacons_per_player(&mut self, maximum: i32) {
        self.combat_rules.max_beacons_per_player = maximum.max(0);
    }

    /// World bounds used for minimap/FOW projections.
    pub fn world_bounds(&self) -> (Vec3, Vec3) {
        (self.bounds.world_min, self.bounds.world_max)
    }

    pub fn fixed_step_diagnostics(&self) -> FixedStepDiagnostics {
        self.last_fixed_step_diagnostics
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
        self.bounds = WorldBounds::centered(width, height);
        self.refresh_receiving_object_map_status();
        let mut replacement =
            PathfindingSystem::new_with_origin(self.bounds.world_min, width, height);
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
        if self.scripting.session_scripts.is_none() {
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
        if !self.combat_particles.can_clear() {
            #[cfg(feature = "game_client")]
            {
                let manager = effects.particle_systems_mut().ok_or_else(|| {
                    generals_sim::GameLogicError::Configuration(
                        "GameLogic reset requires its live receiving particle manager".into(),
                    )
                })?;
                if !self.combat_particles.can_clear_with_client_manager(manager) {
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
            this.player_setup.command_overrides.clear();
            this.is_paused = false;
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
        self.scripting.intro_movie_playing = false;
        self.match_rules.campaign_session_kind = super::host::CampaignSessionKind::None;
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
        self.session_view.world_animations.clear();
        self.session_view.border_shroud_level = None;
        self.draw_effects.native_hulk_max_lifetime_override = -1;
        self.display_options.reset();
        self.combat_rules.restore_weapon_and_locomotor_baselines();
        if let Some(crate::game_logic::game_logic::host::ReceivingTemplateBaseline::Snapshot(
            baseline,
        )) = &self.object_content.receiving_template_baseline
        {
            self.templates = (**baseline).clone();
            self.invalidate_build_facility_template_names_cache();
        }
        self.object_content.receiving_map_overrides_applied = false;
        if let Some(content) = &mut self.object_content.receiving_module_content {
            content.reset_map_overrides();
        }
        if let Some(definitions) = &mut self.object_content.receiving_object_definitions {
            definitions.reset_map_overrides();
        }
        self.refresh_receiving_client_templates();
        log::debug!("GameLogic::reset() - resetting game state");
        self.session_view.camera.settings.clear_map_rules();
        self.session_view.camera.clip_policy = self.session_view.camera.clip_policy.reset_seed();
        self.session_view.camera.shake_policy.clear_map_rules();
        self.session_view.camera.movement_policy.clear_map_rules();
        self.session_view.camera.input_policy.clear_map_rules();
        self.map_load.clear_overrides();
        self.draw_effects.host_ghost_draws.clear();
        self.map_definitions.restore_ai_upgrades_and_power();
        self.combat_rules.physics_definitions.effective =
            self.combat_rules.physics_definitions.base;
        self.restore_projectile_definition_base()
            .expect("previously admitted projectile base must remain valid across reset");
        self.combat_rules.restore_damage_baselines();
        #[cfg(feature = "game_client")]
        self.reset_fx_definitions();
        self.combat_particles.reset_body_auto_particle_map_rules();
        self.combat_rules.lighting_definitions.effective =
            self.combat_rules.lighting_definitions.base.clone();
        self.map_definitions.terrain_road_definitions.reset_map();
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
        crate::lock_or_recover(self.world_services.shroud()).reset_for_new_game();
        self.world_services
            .terrain()
            .write()
            .expect("owned terrain reset")
            .begin_host_bridge_frame();
        crate::lock_factory(&self.team_factory).reset();
        #[cfg(feature = "game_client")]
        {
            self.draw_effects.host_physics_visuals = Default::default();
        }
        self.draw_effects.drawable_tint_envelopes.clear();
        self.finish_all_building_sounds();
        self.objects.clear();
        self.ai_groups.reset();
        self.partition_manager = PartitionManager::with_scalar_owner(self.world_services.shroud());
        self.partition_manager
            .set_map_extent(self.bounds.world_min, self.bounds.world_max);
        self.beacons.beacon_client.clear();
        self.scripting.named_script_cache.clear();
        self.scripting.session_difficulty = None;
        self.ambient_sound_retries.clear();
        // Projectile Objects, allocation, delayed damage, history, and pending
        // effects all end with this match; another world's combat is untouched.
        self.combat_system.reset_for_new_game();
        self.events.clear();
        self.income.warehouse_healing.clear();
        self.scripting.mission_scripts.clear_warehouse_set_values();
        self.transports.host_dock_approach_queues.clear();
        self.vision.clear();
        self.frame_scratch.clear_pass_caches();

        self.players.clear();
        self.select_local_player(None);
        self.match_rules.skirmish_rules.starting_cash = Player::DEFAULT_STARTING_MONEY;
        self.match_rules.skirmish_rules.starting_cash_default =
            Some(Player::DEFAULT_STARTING_MONEY);
        // C++ GameLogic::reset (GameLogic.cpp:1140): "m_rankLevelLimit = 1000;
        // this is reset every game", written to this world's own roster cap.
        self.set_rank_level_limit(generals_sim::player_rank::DEFAULT_RANK_LEVEL_LIMIT);
        self.world_services
            .common()
            .ini
            .gameplay_defs
            .write()
            .rank
            .reset();
        self.player_setup.clear_admission();
        self.object_ids = Default::default();
        self.next_formation_id = 1;
        self.frame = 0;
        self.reset_recurring_updates();
        // C++ GameLogic::reset (GameLogic.cpp:431).
        self.area_queries.clear();
        // Constructor/restore order is per world. A reset clears this
        // world's trigger slots and never touches another GameLogic.
        let mut trigger_world = crate::lock_or_recover(&self.host_trigger_world);
        trigger_world.clear();
        trigger_world.set_current_frame(0);
        drop(trigger_world);
        self.replay_pending.clear();
        self.gunnery.reset_discharges();
        self.field_operations.clear();
        self.environment.hazard_hum.clear();
        self.gunnery.clear_ballistics();
        self.parked_hulls.clear();
        self.visual_world_epoch = self.visual_world_epoch.wrapping_add(1).max(1);
        self.next_visual_object_generation = 1;
        self.objects_to_destroy.clear();
        self.gathering.clear();
        #[cfg(feature = "game_client")]
        if let Some(manager) = effects.particle_systems_mut() {
            self.combat_particles
                .clear_with_client_manager_checked(manager)
                .map_err(generals_sim::GameLogicError::Configuration)?;
        } else {
            self.combat_particles
                .clear()
                .map_err(generals_sim::GameLogicError::Configuration)?;
        }
        #[cfg(not(feature = "game_client"))]
        self.combat_particles
            .clear()
            .map_err(generals_sim::GameLogicError::Configuration)?;
        self.special_power_strikes.clear();
        self.deployments.clear_reinforcements();
        #[cfg(test)]
        {
            self.observations = Default::default();
        }
        self.deployments.clear_leaflets_and_tunnels();
        self.upgrade_effects.host_upgrades.clear();
        self.income.cash_bounty.clear();
        self.transports.battle_bus.clear();
        self.behavior_modules.clear_updates();
        self.warheads.clear_flights();
        self.deliveries.clear();
        self.behavior_modules.clear_command_and_lifecycle_modules();
        self.infrastructure.clear_passages();
        self.railroad_registry_reset();
        self.infrastructure.railed_waypoints.clear();
        self.transports.clear_carriers();
        self.warheads.mine_manual_detonations = 0;
        self.healing.clear();

        self.warheads.microwaves.clear();
        self.airfields.clear();
        self.tactical_powers.reset_offensive_powers();
        self.upgrade_effects.upgrade_module_log =
            crate::game_logic::host_upgrade_module::HostUpgradeModuleLog::default();
        self.tactical_powers.clear_area_effects();
        self.recon.clear_scans();
        self.countermeasures.clear();
        self.unit_abilities.hero_abilities.clear();
        self.income.clear_income_sources();
        self.recon.host_radar.clear();
        self.radar.reset();
        self.radar_map = Default::default();
        self.bombs.car_bomb.clear();
        self.unit_abilities.clear_specialists();
        self.bombs.clear_explosives();
        self.unit_abilities.clear_mobs();
        self.upgrade_effects.clear_unit_upgrades();
        #[cfg(test)]
        self.contamination.scud_poison_zones.clear();
        self.contamination.nuke_cannon_registry.clear();
        self.contamination.toxin_tractor.clear();
        self.weapon_fire.pending_patriot_assists.clear();
        // Restart this match's selected stream. Another world's setup or a
        // menu's process RNG reseed cannot change this owner.
        self.logic_random.seed_random(self.logic_base_seed);
        self.is_paused = false;
        self.simulation_clock = generals_sim::time::SimulationClock::default();
        self.last_fixed_step_diagnostics = FixedStepDiagnostics::default();
        self.map_load.reset_phase();
        self.victory.victory_conditions.reset();
        self.clear_victory_observation();
        self.feedback.clear_object_events();
        self.match_rules.is_scoring_enabled = true;
        self.feedback.eva_announcements.reset();
        self.scripts_loaded = false;
        self.player_setup.install_multiplayer_scripts = false;
        self.scripting.clear_script_events();
        self.cinematics.reset();
        self.map_load.clear_spawns();
        self.tactical_powers.pending_special_abilities.clear();
        self.objectives.mission_objectives.clear();
        self.rebuild_objective_lookup();
        self.alerts.clear();
        self.sell_list.clear();
        self.tactical_powers.special_power_completion_log =
            crate::game_logic::host_special_power_completion_die::HostSpecialPowerCompletionLog::default();
        self.script_view.pending_camera_focus = None;
        self.session_view.pending_focus_previous_target = None;
        self.session_view.scripted.motion = Default::default();
        self.session_view.scripted.path_arrived = false;
        self.session_view.camera.cancel_scalar_movements();
        self.session_view.scripted.camera_follow_target = None;
        self.session_view.scripted.camera_tether_play = None;
        self.session_view.pending_letterbox_visibility.clear();
        self.session_view
            .letterbox_visibility_delivered_since_present = false;
        self.session_view.scripted.script_default_camera_pitch = 0.0;
        self.session_view.scripted.script_default_camera_angle = 0.0;
        self.session_view.scripted.script_default_camera_max_height = 1.0;
        self.session_view.scripted.script_camera_freeze_time = false;
        self.script_view.reset_camera_requests();
        self.script_hud.reset();
        self.beacons.clear_markers();
        self.terrain = None;
        self.environment.clear_simulation();
        self.terrain_visuals.runtime_road_segments = Default::default();
        self.environment.weather_state = RuntimeWeatherState::default();
        // Host AI is match-scoped. Wipe so rematch / start_new_game cannot leave
        // orphan AI slots with stale object_ids while players were cleared above.
        // load_map does not call reset, so preserve_host_players still keeps AI.
        // GameLogic::reset -> AI::reset -> Pathfinder::reset clears the
        // receiving match's queued object IDs before the next match starts.
        self.pathfinding_system.reset_for_new_timeline();
        self.ai_manager = AIManager::with_team_factory(self.team_factory.clone());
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
            world.airfields.runways.ensure_layout(field, 1);
            assert!(world.airfields.runways.slots_mut(field)[0].reserve(plane, true));
            world.deliveries.carpet_bomb.transports_spawned = 2;
            world.observations.support.repair_vehicle_heals = 3;
            world.observations.support.last_crate_drop_spawned = 4;
        }
        let default_rank_by_destination = peer
            .field_operations
            .fieldcraft
            .experiment
            .rank_by_destination;
        first
            .field_operations
            .fieldcraft
            .experiment
            .rank_by_destination = !default_rank_by_destination;
        first.reset();
        assert!(first.airfields.runways.slots(field).is_empty());
        assert_eq!(first.deliveries.carpet_bomb.transports_spawned, 0);
        assert_eq!(first.observations.support.repair_vehicle_heals, 0);
        assert_eq!(first.observations.support.last_crate_drop_spawned, 0);
        assert_eq!(
            first
                .field_operations
                .fieldcraft
                .experiment
                .rank_by_destination,
            default_rank_by_destination
        );
        assert_eq!(peer.airfields.runways.slots(field)[0].occupant, Some(plane));
        assert_eq!(peer.deliveries.carpet_bomb.transports_spawned, 2);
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
            world.script_view.pending_camera_focus = Some(Vec3::X);
            world.script_view.visual_speed_multiplier = 2.0;
            world.alerts.eva_low_power_next_frame = 77;
            world.gunnery.next_weapon_discharge_sequence = 12;
        }

        first.reset();

        assert_eq!(first.combat_rules.session_sell_percentage, 0.625);
        assert!(first.get_draw_icon_ui());
        assert_eq!(first.script_view.pending_camera_focus, None);
        assert_eq!(first.script_view.visual_speed_multiplier, 1.0);
        assert_eq!(first.alerts.eva_low_power_next_frame, 0);
        assert_eq!(first.gunnery.next_weapon_discharge_sequence, 1);

        assert_eq!(peer.combat_rules.session_sell_percentage, 0.25);
        assert!(!peer.get_draw_icon_ui());
        assert_eq!(peer.script_view.pending_camera_focus, Some(Vec3::X));
        assert_eq!(peer.script_view.visual_speed_multiplier, 2.0);
        assert_eq!(peer.alerts.eva_low_power_next_frame, 77);
        assert_eq!(peer.gunnery.next_weapon_discharge_sequence, 12);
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
        a.world_services
            .session_flags()
            .game_start_rank_points
            .store(rank_a, std::sync::atomic::Ordering::Relaxed);
        b.world_services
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
                    &b.world_services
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
                &a.world_services
            ));
        });
    }

    #[test]
    fn constructing_candidate_does_not_publish_it() {
        let live = GameLogic::initialize();
        live.install_as_active_stores();

        let live_stores = Arc::clone(&live.world_services);

        let candidate = GameLogic::new();
        assert!(Arc::ptr_eq(
            &gamelogic::system::engine_stores::active_services(),
            &live_stores
        ));

        assert!(!Arc::ptr_eq(&candidate.world_services, &live_stores));
        drop(candidate);
        assert!(Arc::ptr_eq(
            &gamelogic::system::engine_stores::active_services(),
            &live_stores
        ));

        {
            let candidate = GameLogic::new();
            let _stage = crate::cnc_game_engine::runtime_world_stage::HostRuntimeWorldStage::begin(
                &candidate.world_services,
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
                .world_services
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
            let mut host = WorldTeamCatalogHost::new(&world.world_services);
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
