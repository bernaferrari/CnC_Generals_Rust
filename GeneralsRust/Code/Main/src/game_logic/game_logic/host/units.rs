/// Survivors, infantry maneuvers, contested supplies and exposed last bases.
#[derive(Default)]
pub(crate) struct FieldOperations {
    /// Occupants and delayed effects of damaged buildings. Saved with their deadlines.
    pub(in crate::game_logic) crews: crate::game_logic::crew::Crews,
    /// What each soldier in a fight is up to.
    pub(crate) fieldcraft: crate::game_logic::fieldcraft::Fieldcraft,
    /// Crates from the sky, and who holds the ground around them.
    pub(crate) air_drops: crate::game_logic::air_drops::AirDrops,
    /// Players too weak to keep their last buildings hidden.
    pub(crate) last_bases: crate::game_logic::last_bases::LastBases,
}

impl FieldOperations {
    pub(super) fn clear(&mut self) {
        self.crews.clear();
        self.fieldcraft.clear();
        self.air_drops = Default::default();
        self.last_bases = Default::default();
    }
}

/// Update, upgrade and lifecycle callbacks attached to units.
pub(super) struct UnitBehaviorModules {
    /// C++ DeployStyleAIUpdate residual counters.
    pub(super) deploy_style_reg: crate::game_logic::host_deploy_style::HostDeployStyleRegistry,
    /// C++ TensileFormationUpdate residual counters.
    pub(super) tensile_formation_reg:
        crate::game_logic::host_tensile_formation::HostTensileFormationRegistry,
    /// C++ StatusBitsUpgrade residual counters.
    pub(super) status_bits_upgrade_reg:
        crate::game_logic::host_status_bits_upgrade::HostStatusBitsUpgradeRegistry,
    /// C++ BaseRegenerateUpdate residual counters.
    pub(super) base_regenerate_reg:
        crate::game_logic::host_base_regenerate::HostBaseRegenerateRegistry,
    /// C++ PassengersFireUpgrade residual counters.
    pub(super) passengers_fire_upgrade_reg:
        crate::game_logic::host_passengers_fire_upgrade::HostPassengersFireUpgradeRegistry,
    /// C++ AnimationSteeringUpdate residual counters.
    pub(super) animation_steering_reg:
        crate::game_logic::host_animation_steering::HostAnimationSteeringRegistry,
    /// C++ ActiveShroudUpgrade residual counters.
    pub(super) active_shroud_upgrade_reg:
        crate::game_logic::host_active_shroud_upgrade::HostActiveShroudUpgradeRegistry,
    /// C++ FloatUpdate residual counters.
    pub(super) float_update_reg: crate::game_logic::host_float_update::HostFloatUpdateRegistry,
    /// C++ ProneUpdate residual counters.
    pub(super) prone_update_reg: crate::game_logic::host_prone_update::HostProneUpdateRegistry,
    /// C++ RadiusDecalUpdate residual counters.
    pub(super) radius_decal_update_reg:
        crate::game_logic::host_radius_decal_update::HostRadiusDecalUpdateRegistry,
    /// C++ CommandButtonHuntUpdate residual counters.
    pub(super) command_button_hunt_reg:
        crate::game_logic::host_command_button_hunt::HostCommandButtonHuntRegistry,
    /// C++ PreorderCreate residual counters.
    pub(super) preorder_create_reg:
        crate::game_logic::host_preorder_create::HostPreorderCreateRegistry,
    /// C++ UpgradeDie residual removals.
    pub(super) upgrade_die_reg: crate::game_logic::host_upgrade_die::HostUpgradeDieRegistry,
}

impl UnitBehaviorModules {
    pub(super) fn clear_updates(&mut self) {
        self.deploy_style_reg.clear();
        self.tensile_formation_reg.clear();
        self.status_bits_upgrade_reg.clear();
        self.base_regenerate_reg.clear();
        self.passengers_fire_upgrade_reg.clear();
        self.animation_steering_reg.clear();
        self.active_shroud_upgrade_reg.clear();
        self.float_update_reg.clear();
        self.prone_update_reg.clear();
        self.radius_decal_update_reg.clear();
    }

    pub(super) fn clear_command_and_lifecycle_modules(&mut self) {
        self.command_button_hunt_reg.clear();
        self.preorder_create_reg.clear();
        self.upgrade_die_reg.clear();
    }
}

/// Tunnels, caves, rail and bridge behavior for this map.
pub(crate) struct TransportInfrastructure {
    /// Host GLA Tunnel Network (TunnelContain shared MaxTunnelCapacity=10).
    /// Enter any allied tunnel; exit/evacuate at any allied tunnel (cross-tunnel).
    /// Last-tunnel cave-in, heal, and GuardTunnelNetwork nemesis are live.
    pub(crate) tunnel_network: crate::game_logic::host_tunnel_network::HostTunnelNetworkRegistry,
    /// C++ CaveSystem + CaveContain shared CaveIndex tracker.
    pub(super) cave_system: generals_sim::cave::CaveSystem,
    pub(crate) railroad: crate::game_logic::host_railroad::HostRailroadRegistry,
    pub(crate) railed_waypoints: Vec<crate::game_logic::host_railroad::HostWaypointSnap>,
    /// C++ BridgeBehavior scaffolding + rubble restamp/splat.
    pub(crate) bridge_behavior: generals_sim::bridge_behavior::HostBridgeBehaviorRegistry,
}

impl Default for TransportInfrastructure {
    fn default() -> Self {
        Self {
            tunnel_network: crate::game_logic::host_tunnel_network::HostTunnelNetworkRegistry::new(
            ),
            cave_system: generals_sim::cave::CaveSystem::new(),
            railroad: crate::game_logic::host_railroad::HostRailroadRegistry::default(),
            railed_waypoints: Vec::new(),
            bridge_behavior: generals_sim::bridge_behavior::HostBridgeBehaviorRegistry::new(),
        }
    }
}

impl TransportInfrastructure {
    pub(super) fn clear_passages(&mut self) {
        self.tunnel_network.clear();
        // CaveSystem::reset retires the per-index trackers after Object callbacks.
        self.cave_system.clear();
    }
}

/// Carrier behavior and the queues for approaching a dock.
pub(super) struct TransportUnits {
    /// Per-world DockUpdate approach reservations and arrival state.
    /// Object cancellation epochs are reconciled before each queue observation.
    pub(super) host_dock_approach_queues: generals_sim::docking::DockApproachQueues,
    /// Host GLA Battle Bus residual honesty counters
    /// (load / unload / passenger fire / armed-riders weapon-set).
    /// Fail-closed: not SlowDeath undeath SECOND_LIFE / multi-door exit matrix.
    pub(super) battle_bus: crate::game_logic::host_battle_bus::HostBattleBusRegistry,
    /// Host AirF Combat Chinook residual honesty counters
    /// (load / unload / passenger fire / armed-riders weapon-set).
    /// Fail-closed: not ChinookAIUpdate ropes / supply / rappel / combat drop.
    pub(super) combat_chinook: crate::game_logic::host_combat_chinook::HostCombatChinookRegistry,
    /// Host China Listening Outpost residual honesty counters
    /// (detect / load / unload / passenger fire / armed-riders / InitialPayload).
    /// Fail-closed: not IR FX / multi-door exit / RIDERS_ATTACKING uncloak matrix.
    pub(super) listening_outpost:
        crate::game_logic::host_listening_outpost::HostListeningOutpostRegistry,
    /// Host China Troop Crawler residual honesty counters
    /// (load / unload / initial payload / assault deploy / detect).
    /// Fail-closed: not multi-exit-path / HealthRegen / wounded retrieve matrix.
    pub(super) troop_crawler: crate::game_logic::host_troop_crawler::HostTroopCrawlerRegistry,
}

impl TransportUnits {
    pub(super) fn clear_carriers(&mut self) {
        self.combat_chinook.clear();
        self.listening_outpost.clear();
        self.troop_crawler.clear();
    }
}

/// Passive healing pulses and propaganda scans.
pub(crate) struct ArmyHealing {
    /// Authored whole-player AutoHeal module pulse clocks (tech hospital/repair bay).
    pub(crate) whole_player_auto_heal:
        crate::game_logic::host_whole_player_auto_heal::HostWholePlayerAutoHealRegistry,
    pub(super) propaganda_scan: crate::game_logic::host_propaganda::HostPropagandaScanState,
}

impl Default for ArmyHealing {
    fn default() -> Self {
        Self {
            whole_player_auto_heal: Default::default(),
            propaganda_scan: crate::game_logic::host_propaganda::HostPropagandaScanState::new(),
        }
    }
}

impl ArmyHealing {
    pub(super) fn clear(&mut self) {
        self.whole_player_auto_heal.clear();

        self.propaganda_scan.clear();
    }
}

/// Research completion, module grants and training records.
pub(super) struct UpgradeEffects {
    /// Host upgrade queue/complete (Capture / FlashBang / TOW / SupplyLines).
    /// Completes research into unlocked_sciences and applies observable unit unlocks.
    pub(super) host_upgrades: crate::game_logic::host_upgrades::HostUpgradeRegistry,
    /// Host CostModifier/Unpause/WeaponBonus upgrade module.
    pub(super) upgrade_module_log: crate::game_logic::host_upgrade_module::HostUpgradeModuleLog,
    /// Host ReplaceObject / GrantScience / CommandSet upgrade.
    pub(super) replace_grant_command_upgrades:
        crate::game_logic::host_replace_object_upgrade::HostReplaceGrantCommandUpgradeLog,
    /// Host SubObjectsUpgrade residual log.
    pub(super) sub_objects_upgrades:
        crate::game_logic::host_sub_objects_upgrade::HostSubObjectsUpgradeLog,
    /// Host SCIENCE_StealthFighter production gate residual honesty.
    /// Fail-closed: not full PrerequisiteSciences rank tree / control-bar science UI.
    pub(super) stealth_fighter_science:
        crate::game_logic::host_stealth_fighter::HostStealthFighterRegistry,
    /// Host SCIENCE unit-training (VeterancyGainCreate StartingLevel).
    /// Fail-closed: not full PrerequisiteSciences rank tree / IsTrainable matrix.
    pub(super) unit_training: crate::game_logic::host_unit_training::HostUnitTrainingRegistry,
}

impl UpgradeEffects {
    pub(super) fn clear_unit_upgrades(&mut self) {
        self.stealth_fighter_science.clear();
        self.unit_training.clear();
    }
}

/// Resource production, pickups and kill rewards on this timeline.
pub(crate) struct IncomeSources {
    /// C++ `SupplyWarehouseCripplingBehavior` clocks, scoped to this game.
    pub(in crate::game_logic) warehouse_healing: generals_sim::resource_gathering::WarehouseHealing,
    /// Host cash bounty (GLA SCIENCE_CashBounty → kill awards cash).
    /// Fail-closed: not full CashBountyPower palace module / floating text.
    pub(super) cash_bounty: crate::game_logic::host_cash_bounty::HostCashBountyRegistry,
    /// Host GLA Black Market residual cash (AutoDepositUpdate residual).
    /// Fail-closed: not full floating text / InitialCaptureBonus / upgrade boost matrix.
    pub(crate) black_markets: crate::game_logic::host_black_market::HostBlackMarketRegistry,
    /// Host Tech Oil Derrick residual cash (AutoDepositUpdate residual).
    /// AutoDeposit residual (SupplyLines boost + floating text host residual closed).
    pub(crate) oil_derricks: crate::game_logic::host_oil_derrick::HostOilDerrickRegistry,
    /// Host China Hacker / Internet Center residual cash (HackInternetAIUpdate).
    /// Fail-closed: not full unpack/pack state machine / variation / floating text.
    pub(crate) hacker_income: crate::game_logic::host_hacker_income::HostHackerIncomeRegistry,
    /// Host America Supply Drop Zone residual cash (OCLUpdate residual).
    /// Fail-closed: not full CreateAtEdge cargo plane / parachute crate fall path
    /// (delayed DeliverPayload spawn residual via host_deliver_payloads).
    pub(crate) supply_drop_zones:
        crate::game_logic::host_supply_drop_zone::HostSupplyDropZoneRegistry,
    /// Host DeliverPayload cargo (delayed payload spawn at location).
    /// Fail-closed: not full AmericaJetCargoPlane Object / DeliverPayloadAIUpdate
    /// flight state machine / parachute container physics (DropDelay stagger +
    /// DropOffset / MaxAttempts / PreOpenDistance constants residual closed).
    pub(super) host_deliver_payloads:
        crate::game_logic::host_deliver_payload::HostDeliverPayloadRegistry,
    /// Host MoneyCrateCollide (unit + BuildingPickup).
    /// Fail-closed: not full CollideModule partition pair / Anim2D MoneyPickUp.
    pub(crate) host_money_crates: crate::game_logic::host_money_crate::HostMoneyCrateRegistry,
}

impl IncomeSources {
    pub(super) fn clear_income_sources(&mut self) {
        self.black_markets.clear();
        self.oil_derricks.clear();
        self.hacker_income.clear();
        self.supply_drop_zones.clear();
        self.host_deliver_payloads.clear();
        self.host_money_crates.clear();
    }
}

/// Specialists, disguises and mob formations controlled by this world.
pub(crate) struct UnitAbilities {
    /// Host hero special-ability (snipe / timed C4 / cash hack).
    /// Fail-closed: not full SpecialAbilityUpdate preparation / flee / upgrade matrix.
    pub(super) hero_abilities: crate::game_logic::host_hero_abilities::HostHeroAbilityRegistry,
    /// Host GLA Saboteur structure sabotage (power/cash/factory/superweapon).
    /// Fail-closed: not full BuildingPickup CrateCollide / EVA floating-text matrix.
    pub(super) saboteur: crate::game_logic::host_saboteur::HostSaboteurRegistry,
    /// USA Pilot recrew residual honesty.
    pub(super) usa_pilot: crate::game_logic::host_usa_pilot::HostUsaPilotRegistry,
    /// GLA Worker / WorkerShoes residual honesty.
    pub(super) gla_worker: crate::game_logic::host_gla_worker::HostGlaWorkerRegistry,
    /// Host GLA Bomb Truck disguise (SpecialAbilityDisguiseAsVehicle).
    /// Fail-closed: not full StealthUpdate transition opacity / model swap matrix.
    pub(super) bomb_truck_disguise:
        crate::game_logic::host_bomb_truck_disguise::HostBombTruckDisguiseRegistry,
    /// Host GLA Angry Mob (nexus damages nearby enemies / expands members).
    /// SpawnBehavior member SpecialObject residual closed.
    pub(crate) angry_mobs: crate::game_logic::host_angry_mob::HostAngryMobRegistry,
    /// C++ MobMemberSlavedUpdate per-module runtime state for this world.
    pub(crate) mob_member_slaved_updates:
        generals_sim::object::mob_member_slaved_update::MobMemberSlavedUpdateRegistry,
}

impl UnitAbilities {
    pub(super) fn clear_specialists(&mut self) {
        self.saboteur.clear();
        self.usa_pilot.clear();
        self.gla_worker.clear();
        self.bomb_truck_disguise.clear();
    }

    pub(super) fn clear_mobs(&mut self) {
        self.angry_mobs.clear();
        self.mob_member_slaved_updates.clear();
    }
}
