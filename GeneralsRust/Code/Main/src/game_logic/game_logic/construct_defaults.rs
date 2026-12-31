// Each subsystem can construct a fresh, independent match without publishing global state.
impl Default for SimulationWork {
    fn default() -> Self {
        Self {
            object_lifecycle_callback_depth: 0,
            host_logic_step_active: false,
            tick_work: Default::default(),
            faults: Default::default(),
            snapshot_cache: SnapshotCache::default(),
            last_fixed_step_diagnostics: FixedStepDiagnostics::default(),
            recurring_updates: generals_sim::recurring::RecurringUpdates::new(),
            frame_scratch: FrameScratch {
                particle_bone_sync_cache: Default::default(),
                particle_bone_owners_scratch: Default::default(),
                radar_sync_specs_scratch: Vec::new(),
                #[cfg(feature = "game_client")]
                surface_impacts: Vec::new(),
                max_gun_reach: 0.,
                physics_ground_heights_scratch: Vec::new(),
                partition_contacts_scratch: Default::default(),
                movement_filtered_ids_scratch: Vec::new(),
                #[cfg(test)]
                observed_flight_steps: None,
                movement_mobile_ids_scratch: Vec::new(),
                combat_armed_ids_scratch: Vec::new(),
                physics_ground_cache_terrain_gen: 0,
                physics_ground_cache: Default::default(),
                radar_live_cache_context: None,
                radar_live_cache: Default::default(),
                frame_object_ids: Vec::new(),
            },
        }
    }
}

impl Default for SimulationRules {
    fn default() -> Self {
        Self {
            combat_rules: CombatRules::default(),
            motion_rules: Default::default(),
            combat_priorities: std::collections::HashMap::new(),
            enable_repulsors: false,
            retaliate_friends_radius: 120.0,
            max_retaliate_distance: 210.0,
            match_rules: MatchRules::default(),
        }
    }
}

impl Default for MatchRoster {
    fn default() -> Self {
        Self {
            ai_groups: Default::default(),
            players: Default::default(),
            local_player_id: None,
            object_ids: Default::default(),
            next_formation_id: 1,
        }
    }
}

impl Default for WorldEconomy {
    fn default() -> Self {
        let income = IncomeSources {
            warehouse_healing: Default::default(),
            cash_bounty: crate::game_logic::host_cash_bounty::HostCashBountyRegistry::new(),
            black_markets: crate::game_logic::host_black_market::HostBlackMarketRegistry::new(),
            oil_derricks: crate::game_logic::host_oil_derrick::HostOilDerrickRegistry::new(),
            hacker_income: crate::game_logic::host_hacker_income::HostHackerIncomeRegistry::new(),
            supply_drop_zones:
                crate::game_logic::host_supply_drop_zone::HostSupplyDropZoneRegistry::new(),
            host_deliver_payloads:
                crate::game_logic::host_deliver_payload::HostDeliverPayloadRegistry::new(),
            host_money_crates: crate::game_logic::host_money_crate::HostMoneyCrateRegistry::new(),
        };
        Self {
            infrastructure: TransportInfrastructure::default(),
            income,
            gathering: GatheringEvents::default(),
            sell_list: Default::default(),
        }
    }
}

impl Default for TransportOperations {
    fn default() -> Self {
        let transports = TransportUnits {
            host_dock_approach_queues: Default::default(),
            battle_bus: crate::game_logic::host_battle_bus::HostBattleBusRegistry::new(),
            combat_chinook: crate::game_logic::host_combat_chinook::HostCombatChinookRegistry::new(
            ),
            listening_outpost:
                crate::game_logic::host_listening_outpost::HostListeningOutpostRegistry::new(),
            troop_crawler: crate::game_logic::host_troop_crawler::HostTroopCrawlerRegistry::new(),
        };
        Self {
            field_operations: FieldOperations::default(),
            parked_hulls: Vec::new(),
            transports,
            healing: ArmyHealing::default(),
            airfields: Default::default(),
        }
    }
}

impl Default for WeaponSystems {
    fn default() -> Self {
        let bombs = BombAndFireEffects {
            car_bomb: crate::game_logic::host_car_bomb::HostCarBombRegistry::new(),
            nuclear_tanks: crate::game_logic::host_nuclear_tanks::HostNuclearTanksRegistry::new(),
            booby_trap: generals_sim::combat::booby_trap::BoobyTrapRegistry::new(),
            sticky_bomb_detonations_in_progress: Default::default(),
            helix_napalm: crate::game_logic::host_helix_napalm::HostHelixNapalmRegistry::new(),
            #[cfg(feature = "game_client")]
            firestorm_particles: Default::default(),
            fire_walls: crate::game_logic::host_firewall::HostFireWallRegistry::new(),
            inferno_fire_zones:
                crate::game_logic::host_inferno_cannon::HostInfernoFireZoneRegistry::new(),
            aurora_bombs: crate::game_logic::host_aurora_bomb::HostAuroraBombRegistry::new(),
        };

        let combat_particles = crate::game_logic::combat_particles::CombatParticleHost::new();

        let scud_storm_missile_flight_reg =
            crate::game_logic::host_scud_storm_missile_flight::HostScudStormMissileFlightRegistry::new(
            );

        let warheads = WarheadModules {
            spectre_gunship_deployment_reg: crate::game_logic::host_spectre_gunship_deployment::HostSpectreGunshipDeploymentRegistry::new(),
            smart_bomb_target_homing_reg: crate::game_logic::host_smart_bomb_target_homing::HostSmartBombTargetHomingRegistry::new(),
            ocl_special_power_reg: crate::game_logic::host_ocl_special_power::HostOclSpecialPowerRegistry::new(),
            debris_lod: generals_sim::debris::DebrisLodState::new(),
            ocl_fire_weapon_attack_reg: crate::game_logic::host_ocl_fire_weapon_attack::HostOclFireWeaponAttackRegistry::new(),
            fuel_air_gas_reg: crate::game_logic::host_fuel_air_gas_slow_death::HostFuelAirGasRegistry::new(),
            neutron_missile_update_reg: crate::game_logic::host_neutron_missile_update::HostNeutronMissileUpdateRegistry::new(),
            scud_storm_missile_flight_reg,
            mine_manual_detonations: 0,
            microwaves: crate::game_logic::host_microwave::HostMicrowaveRegistry::new(),
        };

        Self {
            gunnery: Gunnery::default(),
            combat_particles,
            warheads,
            bombs,
            contamination: ContaminationWeapons::default(),
            weapon_fire: WeaponFire::default(),
            combat_system: CombatSystem::new(),
        }
    }
}

impl Default for SpecialOperations {
    fn default() -> Self {
        let countermeasures = generals_sim::combat::countermeasures::CountermeasuresRegistry::new();
        let deployments = PowerDeployments {
            host_paradrops: crate::game_logic::host_paradrop::HostParadropRegistry::new(),
            host_ambushes: crate::game_logic::host_ambush::HostAmbushRegistry::new(),
            host_leaflet_drops: crate::game_logic::host_leaflet_drop::HostLeafletDropRegistry::new(
            ),
            host_sneak_attacks: generals_sim::sneak_attack::HostSneakAttackRegistry::new(),
        };
        let recon = Reconnaissance {
            radar_scans: crate::game_logic::host_radar_scan::HostRadarScanRegistry::new(),
            spy_satellites: crate::game_logic::host_spy_satellite::HostSpySatelliteRegistry::new(),
            #[cfg(feature = "game_client")]
            spy_grid_decals: Default::default(),
            spy_drones: crate::game_logic::host_spy_drone::HostSpyDroneRegistry::new(),
            cia_intelligence:
                crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry::new(),
            host_radar: crate::game_logic::host_radar::HostRadarRegistry::new(),
        };
        let special_power_strikes =
            crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistry::new();
        let unit_abilities = UnitAbilities {
            hero_abilities: crate::game_logic::host_hero_abilities::HostHeroAbilityRegistry::new(),
            saboteur: crate::game_logic::host_saboteur::HostSaboteurRegistry::new(),
            usa_pilot: crate::game_logic::host_usa_pilot::HostUsaPilotRegistry::new(),
            gla_worker: crate::game_logic::host_gla_worker::HostGlaWorkerRegistry::new(),
            bomb_truck_disguise:
                crate::game_logic::host_bomb_truck_disguise::HostBombTruckDisguiseRegistry::new(),
            angry_mobs: crate::game_logic::host_angry_mob::HostAngryMobRegistry::new(),
            mob_member_slaved_updates: Default::default(),
        };
        Self {
                special_power_strikes,
                deployments,
                deliveries: Default::default(),
                countermeasures,
                recon,
                unit_abilities,
                tactical_powers: TacticalPowers {
                    emp_pulses: crate::game_logic::host_emp_pulse::HostEmpPulseRegistry::new(),
                    baikonur_launches: crate::game_logic::host_baikonur_launch::HostBaikonurLaunchRegistry::new(),
                    defector_special: crate::game_logic::host_defector_special_power::HostDefectorSpecialPowerRegistry::new(),
                    frenzies: crate::game_logic::host_frenzy::HostFrenzyRegistry::new(),
                    battle_plans: crate::game_logic::host_strategy_center::HostBattlePlanRegistry::new(),
                    emergency_repairs: crate::game_logic::host_emergency_repair::HostEmergencyRepairRegistry::new(),
                    cleanup_areas: crate::game_logic::host_cleanup_area::HostCleanupAreaRegistry::new(),
                    gps_scramblers: crate::game_logic::host_gps_scrambler::HostGpsScramblerRegistry::new(),
                    bunker_buster: crate::game_logic::host_bunker_buster::HostBunkerBusterRegistry::new(),
                    pending_special_abilities: HashMap::new(),
                    special_power_completion_log: Default::default(),
                },
    }
    }
}

impl UnitBehaviors {
    fn new(ai_manager: AIManager) -> Self {
        let passengers_fire_upgrade_reg =
            crate::game_logic::host_passengers_fire_upgrade::HostPassengersFireUpgradeRegistry::new(
            );
        let behavior_modules = UnitBehaviorModules {
            deploy_style_reg: crate::game_logic::host_deploy_style::HostDeployStyleRegistry::new(),
            tensile_formation_reg:
                crate::game_logic::host_tensile_formation::HostTensileFormationRegistry::new(),
            status_bits_upgrade_reg:
                crate::game_logic::host_status_bits_upgrade::HostStatusBitsUpgradeRegistry::new(),
            base_regenerate_reg:
                crate::game_logic::host_base_regenerate::HostBaseRegenerateRegistry::new(),
            passengers_fire_upgrade_reg,
            animation_steering_reg:
                crate::game_logic::host_animation_steering::HostAnimationSteeringRegistry::new(),
            active_shroud_upgrade_reg:
                crate::game_logic::host_active_shroud_upgrade::HostActiveShroudUpgradeRegistry::new(
                ),
            float_update_reg: crate::game_logic::host_float_update::HostFloatUpdateRegistry::new(),
            prone_update_reg: crate::game_logic::host_prone_update::HostProneUpdateRegistry::new(),
            radius_decal_update_reg:
                crate::game_logic::host_radius_decal_update::HostRadiusDecalUpdateRegistry::new(),
            command_button_hunt_reg:
                crate::game_logic::host_command_button_hunt::HostCommandButtonHuntRegistry::new(),
            preorder_create_reg:
                crate::game_logic::host_preorder_create::HostPreorderCreateRegistry::new(),
            upgrade_die_reg: crate::game_logic::host_upgrade_die::HostUpgradeDieRegistry::new(),
        };
        let host_upgrades = crate::game_logic::host_upgrades::HostUpgradeRegistry::new();
        let replace_grant_command_upgrades =
            crate::game_logic::host_replace_object_upgrade::HostReplaceGrantCommandUpgradeLog::default(
            );

        let upgrade_effects = UpgradeEffects {
            host_upgrades,
            upgrade_module_log:
                crate::game_logic::host_upgrade_module::HostUpgradeModuleLog::default(),
            replace_grant_command_upgrades,
            sub_objects_upgrades:
                crate::game_logic::host_sub_objects_upgrade::HostSubObjectsUpgradeLog::default(),
            stealth_fighter_science:
                crate::game_logic::host_stealth_fighter::HostStealthFighterRegistry::new(),
            unit_training: crate::game_logic::host_unit_training::HostUnitTrainingRegistry::new(),
        };

        Self {
            behavior_modules,
            upgrade_effects,
            ai_manager,
        }
    }
}

impl Default for MatchTiming {
    fn default() -> Self {
        Self {
            frame: 0,
            replay_pending: crate::command_system::ReplayPendingState::default(),
            logic_random: game_engine::common::random_value::SessionRandom::default(),
            logic_base_seed: 0,
            is_paused: false,
            simulation_clock: generals_sim::time::SimulationClock::default(),
        }
    }
}

impl Default for MissionPresentation {
    fn default() -> Self {
        Self {
            alerts: PlayerAlerts::default(),
            script_view: ScriptedView::default(),
            script_hud: ScriptedHud::default(),
            beacons: MatchBeacons::default(),
            cinematics: Cinematics::default(),
        }
    }
}

impl Default for WorldSelection {
    fn default() -> Self {
        Self {
            selected_objects: Vec::new(),
            selection_changed_frame: 0,
        }
    }
}
