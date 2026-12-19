//! Flattened `pub use` of always-on host gameplay items.
//!
//! Keeps public paths such as `crate::game_logic::HostAmbushKind`.

pub use super::host_ambush::{
    AMBUSH_RESIDUAL_TEMPLATE, GLA_AMBUSH1_UNIT_COUNT, HostAmbushKind, HostAmbushPhase,
    HostAmbushRegistry,
};
pub use super::host_angry_mob::{
    ANGRY_MOB_ATTACK_RANGE, ANGRY_MOB_DAMAGE_PER_MEMBER_TICK, ANGRY_MOB_EXPAND_INTERVAL_FRAMES,
    ANGRY_MOB_INITIAL_MEMBERS, ANGRY_MOB_MAX_MEMBERS, ANGRY_MOB_RESIDUAL_WEAPON,
    ANGRY_MOB_TICK_INTERVAL_FRAMES, HostAngryMobRegistry, HostAngryMobState,
    UPGRADE_GLA_ARM_THE_MOB, angry_mob_damage_for_tick, angry_mob_skips_stealthed_undetected,
    is_angry_mob_nexus_template, is_legal_angry_mob_damage_target,
};
pub use super::host_aurora_bomb::{
    AURORA_BOMB_DAMAGE, AURORA_BOMB_PRIMARY_WEAPON, HostAuroraBombKind, HostAuroraBombRegistry,
    is_aurora_aircraft_template,
};
pub use super::host_avenger::{
    AVENGER_AIR_LASER, AVENGER_TARGET_DESIGNATOR, HostAvengerRegistry,
    is_avenger_template,
};
pub use super::host_base_defense::{
    GATTLING_BUILDING_AIR_DAMAGE, GATTLING_BUILDING_BASE_DELAY_FRAMES,
    GATTLING_BUILDING_GROUND_DAMAGE, GATTLING_BUILDING_GROUND_RANGE,
    GATTLING_BUILDING_PRIMARY_WEAPON, GATTLING_BUILDING_SECONDARY_WEAPON, LAZR_PATRIOT_AIR_DAMAGE,
    LAZR_PATRIOT_GROUND_DAMAGE, LAZR_PATRIOT_PRIMARY_WEAPON, LAZR_PATRIOT_SECONDARY_WEAPON,
    PATRIOT_PRIMARY_WEAPON, PATRIOT_SECONDARY_WEAPON, STINGER_PRIMARY_WEAPON,
    STINGER_SECONDARY_WEAPON, SUPW_PATRIOT_AIR_DAMAGE, SUPW_PATRIOT_GROUND_DAMAGE,
    SUPW_PATRIOT_PRIMARY_WEAPON, SUPW_PATRIOT_SECONDARY_WEAPON, gattling_building_air_weapon,
    gattling_building_ground_weapon, is_base_defense_structure, is_dual_slot_base_defense,
    is_gattling_cannon_structure, is_legal_base_defense_target, is_patriot_battery_structure,
    is_stinger_site_structure, is_supw_patriot_template, patriot_air_weapon_for_template,
    preferred_dual_defense_slot, primary_weapon_name_for_defense, secondary_weapon_name_for_defense,
    stinger_air_weapon, stinger_ground_weapon,
};
pub use super::host_battle_bus::{
    BATTLE_BUS_TRANSPORT_SLOTS, HostBattleBusRegistry, battle_bus_passenger_dummy_weapon,
    is_battle_bus_template,
};
pub use super::host_battlemaster::{
    BATTLE_MASTER_DAMAGE, BATTLE_MASTER_TANK_GUN, UPGRADE_CHINA_URANIUM_SHELLS, UPGRADE_NATIONALISM,
    battlemaster_weapon, has_nationalism_upgrade, has_uranium_shells_upgrade,
    is_battlemaster_template,
};
pub use super::host_black_market::{
    BLACK_MARKET_DEPOSIT_AMOUNT, BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES, HostBlackMarketRegistry,
    deposit_interval_frames_from_ms, is_black_market_template, is_legal_black_market_income_source,
};
pub use super::host_bunker_buster::{
    HostBunkerBusterRegistry, STEALTH_JET_MISSILE_WEAPON, UPGRADE_AMERICA_BUNKER_BUSTERS,
    bunker_buster_structure_damage, is_bunker_structure_name, is_kill_garrisoned_clearer,
    kill_garrisoned_count,
};
pub use super::host_car_bomb::{HIJACK_AUDIO, HostCarBombRegistry, suicide_car_bomb_weapon};
pub use super::host_cash_bounty::{HostCashBountyRegistry, compute_bounty_award};
pub use super::host_cia_intelligence::{
    CIA_INTELLIGENCE_ACTIVATE_AUDIO, CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS,
    CIA_INTELLIGENCE_DURATION_FRAMES, HostCiaIntelligence, HostCiaIntelligenceRegistry,
    HostCiaIntelligenceSpiedUnit,
};
pub use super::host_cleanup_area::{
    CLEANUP_AREA_ACTIVATE_AUDIO, CLEANUP_AREA_HAZARD_AUDIO, CLEANUP_AREA_MINE_AUDIO,
    HOST_CLEANUP_AREA_RADIUS, HOST_CLEANUP_MAX_MOVE_DISTANCE, HOST_CLEANUP_SCAN_RANGE,
    HostCleanupArea, HostCleanupAreaRegistry, is_cleanup_area_caster,
};
pub use super::host_comanche_rocket_pods::{
    COMANCHE_ANTITANK_WEAPON, COMANCHE_AT_PRIMARY_DAMAGE, COMANCHE_CANNON_DAMAGE,
    COMANCHE_PRIMARY_WEAPON, COMANCHE_ROCKET_POD_WEAPON, ROCKET_POD_SECONDARY_RADIUS,
    UPGRADE_COMANCHE_ROCKET_PODS, comanche_antitank_weapon, comanche_cannon_weapon,
    comanche_rocket_pod_weapon, is_comanche_template, rocket_pod_damage_at_distance,
    rocket_pod_ground_fire_active,
};
pub use super::host_combat_chinook::{
    COMBAT_CHINOOK_TRANSPORT_SLOTS, HostCombatChinookRegistry,
    is_combat_chinook_template, is_passenger_dummy_weapon,
    listening_outpost_upgraded_dummy_weapon,
};
pub use super::host_combat_cycle::{
    COMBAT_CYCLE_TRANSPORT_SLOTS, CombatCycleRider, REBEL_BIKER_MG, REBEL_MG_DAMAGE,
    TUNNEL_DEFENDER_BIKER_ROCKET, combat_cycle_weapon_for_rider, rider_from_template_name,
};

pub use super::host_deliver_payload::{
    CARGO_PLANE_APPROACH_DELAY_FRAMES, CARGO_PLANE_DOOR_DELAY_FRAMES, CARGO_PLANE_DOOR_DELAY_MS,
    HostDeliverPayloadKind, HostDeliverPayloadPhase, HostDeliverPayloadRegistry,
    PARADROP_MAX_ATTEMPTS, PARADROP_PRE_OPEN_DISTANCE, SUPPLY_DROP_CARGO_TRANSPORT,
    SUPPLY_DROP_DROP_DELAY_FRAMES, SUPPLY_DROP_DROP_DELAY_MS, SUPPLY_DROP_DROP_OFFSET_Y,
    SUPPLY_DROP_MAX_ATTEMPTS, SUPPLY_DROP_PAYLOAD_COUNT, SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE,
    SUPPLY_DROP_PAYLOAD_TEMPLATE, SUPPLY_DROP_PRE_OPEN_DISTANCE, SUPPLY_DROP_PUT_IN_CONTAINER,
    drop_delay_frames_from_ms, residual_allowed_delivery_distance,
};
pub use super::host_dragon_tank::{
    DRAGON_SECONDARY_RADIUS, DRAGON_TANK_FLAME_WEAPON, DRAGON_TANK_FLAME_WEAPON_UPGRADED,
    UPGRADE_CHINA_BLACK_NAPALM, dragon_flame_damage_at, dragon_flame_weapon,
    has_black_napalm_upgrade,
};
pub use super::host_ecm_jam::{HOST_ECM_JAM_RADIUS, is_ecm_jammer};
pub use super::host_emergency_repair::{
    EMERGENCY_REPAIR_ACTIVATE_AUDIO, HOST_EMERGENCY_REPAIR_RADIUS, HostEmergencyRepair,
    HostEmergencyRepairLevel, HostEmergencyRepairRegistry, emergency_repair_is_ally,
    is_legal_emergency_repair_target,
};
pub use super::host_emp_pulse::{
    EMP_PULSE_ACTIVATE_AUDIO, EMP_PULSE_DISABLED_DURATION_FRAMES, HOST_EMP_PULSE_RADIUS,
    HostEmpPulse, HostEmpPulseRegistry, is_legal_emp_disable_target,
};

pub use super::host_firewall::{
    FIREWALL_ACTIVATE_AUDIO, FIREWALL_DAMAGE_PER_TICK, FIREWALL_DURATION_FRAMES,
    FIREWALL_SEGMENT_RADIUS, FIREWALL_TICK_INTERVAL_FRAMES, HostFireWall, HostFireWallRegistry,
    HostFireWallSegment,
};
pub use super::host_frenzy::{
    FRENZY_ACTIVATE_AUDIO, HOST_FRENZY_RADIUS, HostFrenzy, HostFrenzyLevel, HostFrenzyRegistry,
    is_legal_frenzy_target,
};

pub use super::host_gattling_tank::{
    GATTLING_BASE_DELAY_FRAMES, GATTLING_TANK_GUN, GATTLING_TANK_GUN_AIR, GattlingFireLevel,
    UPGRADE_CHINA_CHAIN_GUNS, gattling_air_weapon, gattling_delay_frames_for_level,
    gattling_ground_weapon, gattling_on_shot_fired, has_chain_guns_upgrade,
    is_gattling_tank_template,
};
pub use super::host_gla_rebel::{REBEL_MACHINE_GUN, is_gla_rebel_template, rebel_weapon};
pub use super::host_gla_worker::{
    HostGlaWorkerRegistry, UPGRADE_GLA_WORKER_SHOES, WORKER_SHOES_SPEED, is_gla_worker_template,
    worker_residual_speed,
};
pub use super::host_gps_scrambler::{
    GPS_SCRAMBLER_ACTIVATE_AUDIO, HOST_GPS_SCRAMBLER_RADIUS, HostGpsScrambler,
    HostGpsScramblerRegistry, is_legal_gps_scrambler_target,
};
pub use super::host_hacker_income::{
    HACKER_CASH_INTERVAL_FAST_FRAMES, HACKER_CASH_INTERVAL_FRAMES, HACKER_CASH_REGULAR,
    HostHackerIncomeRegistry, cash_amount_for_level, is_hacker_template,
    is_internet_center_template, is_legal_hacker_income_source,
};
pub use super::host_heal::{
    AMBULANCE_HEAL_DELAY_FRAMES, AMBULANCE_INFANTRY_HEAL_AMOUNT, AMBULANCE_VEHICLE_HEAL_AMOUNT,
    DEFAULT_AUTO_HEAL_AMOUNT, DEFAULT_AUTO_HEAL_DELAY_FRAMES, DEFAULT_AUTO_HEAL_START_DELAY_FRAMES,
    HOST_AMBULANCE_HEAL_RADIUS, HostAmbulanceAutoHealData, HostAmbulanceHealExclusivity,
    HostDefaultAutoHealData, ambulance_heal_is_ally, is_ambulance_healer,
    is_legal_ambulance_infantry_heal_target, is_legal_ambulance_vehicle_heal_target,
};
pub use super::host_satellite_hack::{
    SatelliteHackSpySpec, object_authors_spy_vision_update, satellite_hack_spy_spec,
};

pub use super::host_helix_minigun::{
    HELIX_MINIGUN_DAMAGE, HELIX_MINIGUN_RANGE, HELIX_MINIGUN_WEAPON,
};
pub use super::host_helix_napalm::{
    HELIX_FIRESTORM_DAMAGE_PER_TICK, HELIX_FIRESTORM_DURATION_FRAMES, HELIX_FIRESTORM_RADIUS,
    HELIX_FIRESTORM_TICK_INTERVAL_FRAMES, HELIX_NAPALM_PRIMARY_DAMAGE, HELIX_NAPALM_PRIMARY_RADIUS,
    HELIX_NAPALM_SECONDARY_DAMAGE, HELIX_NAPALM_SECONDARY_RADIUS, HostHelixNapalmRegistry,
    UPGRADE_HELIX_NAPALM_BOMB, helix_napalm_blast_damage_at, helix_napalm_unlocked,
    is_helix_napalm_caster,
};
pub use super::host_hero_abilities::{
    DISABLE_VEHICLE_HACK_DURATION_FRAMES, HostHeroAbilityRegistry, SNIPE_VEHICLE_AUDIO,
    STEAL_CASH_DEFAULT_AMOUNT,
};

pub use super::host_humvee::{
    HUMVEE_MISSILE_WEAPON_AIR, HUMVEE_TRANSPORT_SLOTS, is_humvee_template,
};
pub use super::host_inferno_cannon::{
    HostInfernoFireZoneRegistry, INFERNO_CANNON_FIRE_AUDIO, INFERNO_CANNON_PRIMARY_WEAPON,
    INFERNO_CANNON_SHELL_DAMAGE, INFERNO_FIRE_DAMAGE_PER_TICK,
    INFERNO_FIRE_DAMAGE_PER_TICK_UPGRADED, INFERNO_FIRE_DURATION_FRAMES, INFERNO_FIRE_RADIUS,
    INFERNO_FIRE_TICK_INTERVAL_FRAMES, is_inferno_cannon_template,
};
pub use super::host_leaflet_drop::{
    HOST_LEAFLET_RADIUS, HostLeafletDropKind, HostLeafletDropMission, HostLeafletDropPhase,
    HostLeafletDropRegistry, LEAFLET_DELAY_FRAMES, LEAFLET_DISABLED_DURATION_FRAMES,
    is_legal_leaflet_disable_target,
};
pub use super::host_listening_outpost::{
    HostListeningOutpostRegistry, LISTENING_OUTPOST_DETECTION_RANGE,
    LISTENING_OUTPOST_TRANSPORT_SLOTS, is_listening_outpost_template,
};
pub use super::host_marauder::{
    MARAUDER_DAMAGE, MARAUDER_TANK_GUN, MARAUDER_TANK_GUN_UPGRADE_ONE,
    MARAUDER_TANK_GUN_UPGRADE_TWO, MarauderWeaponTier, is_marauder_template,
    marauder_weapon_for_tier, marauder_weapon_name_for_tier, marauder_weapon_stats,
};

pub use super::host_mines::{
    DOZER_MINE_CLEAR_RANGE, DOZER_MINE_CLEAR_SCAN_RANGE, DemoTrapProfile, HostMineData,
    HostMineDetonateReason, HostMineKind, MINE_CLEARED_AUDIO, can_clear_mine_kind,
    demo_trap_damage_at, demo_trap_profile, is_mine_clearer,
};
pub use super::host_missile_defender::{
    MISSILE_DEFENDER_DAMAGE, MISSILE_DEFENDER_LASER_GUIDED_WEAPON, MISSILE_DEFENDER_MISSILE_WEAPON,
    is_missile_defender_template, missile_defender_laser_guided_weapon,
    missile_defender_primary_weapon,
};
pub use super::host_money_crate::{
    HostMoneyCrateEntry, HostMoneyCratePickup, HostMoneyCrateRegistry,
    MONEY_CRATE_BUILDING_PICKUP_RADIUS, MONEY_CRATE_PICKUP_AUDIO, MONEY_CRATE_UNIT_PICKUP_RADIUS,
    SUPPLY_DROP_CRATE_MONEY_PROVIDED, SUPPLY_DROP_CRATE_SUPPLY_LINES_BOOST,
};
pub use super::host_neutron_shell::{
    HOST_NEUTRON_BLAST_RADIUS, NUKE_CANNON_NEUTRON_WEAPON, NUKE_CANNON_PRIMARY_WEAPON,
    NeutronEffect, UPGRADE_CHINA_NEUTRON_SHELLS, is_nuke_cannon_template,
    neutron_effect_for_target, should_apply_neutron_blast,
};
pub use super::host_nuke_cannon::{HostNukeCannonRegistry, nuke_cannon_primary_damage_at};

pub use super::host_oil_derrick::{
    HostOilDerrickRegistry, OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS, OIL_DERRICK_DEPOSIT_AMOUNT,
    OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES, OIL_DERRICK_INITIAL_CAPTURE_BONUS,
    is_legal_oil_derrick_income_source, is_oil_derrick_template, structure_floating_text_scatter,
};
pub use super::host_overlord_addons::{
    HELIX_TRANSPORT_SLOTS, HostOverlordAddonRegistry, OVERLORD_GATTLING_GROUND_DAMAGE,
    UPGRADE_OVERLORD_GATTLING, is_overlord_tank_template,
};
pub use super::host_paradrop::{
    AMERICA_PARADROP_UNIT_COUNT, HostParadropKind, HostParadropMission, HostParadropPhase,
    HostParadropRegistry, PARADROP_RESIDUAL_TEMPLATE,
};
pub use super::host_point_defense::{
    AVENGER_PDL_FIRE_RANGE, PALADIN_PDL_FIRE_RANGE, is_point_defense_carrier,
};

pub use super::host_propaganda::{
    UPGRADE_CHINA_SUBLIMINAL_MESSAGING, is_legal_propaganda_target, is_propaganda_tower,
    propaganda_heal_amount,
};
pub use super::host_radar::HostRadarRegistry;
pub use super::host_radar_scan::{
    HostRadarScan, HostRadarScanRegistry, RADAR_SCAN_ACTIVATE_AUDIO, RADAR_SCAN_DURATION_FRAMES,
    RADAR_SCAN_RADIUS, RADAR_SCAN_SHRINK_DELAY_FRAMES, RADAR_SCAN_SHRINK_TIME_FRAMES,
    RADAR_SCAN_STEALTH_DETECTION_RANGE, RADAR_SCAN_VISION_RANGE, RADAR_VAN_PING_TEMPLATE,
    radar_scan_dynamic_shroud_radius_at_elapsed,
};
pub use super::host_railroad::{
    HostConductorState, HostRailroadCar, HostTrainTrack, RAILROAD_SPEED_MAX,
    RAILROAD_WAIT_AT_STATION_FRAMES, is_railroad_carriage_template, is_railroad_locomotive_template,
    is_railroad_template,
};

pub use generals_sim::bridge_behavior::{
    BRIDGE_SCAFFOLD_TEMPLATE, BRIDGE_SPLAT_DAMAGE, HostBridgeBehaviorRegistry,
    is_bridge_or_tower_template, is_bridge_span_template,
};
pub use super::host_red_guard::{REDGUARD_DAMAGE, is_red_guard_template, red_guard_weapon};

pub use generals_sim::target_acquisition::{
    AcquisitionCandidate, pick_nearest_service_target, pick_nearest_target, combat_target_kind,
};
pub use super::host_rng_residual::{
    HostRandomState, pure_client_structure_scatter, pure_logic_random_real,
};
pub use super::host_rpg_trooper::{
    RPG_TROOPER_DAMAGE, TUNNEL_DEFENDER_ROCKET_WEAPON, is_rpg_trooper_template,
    is_rpg_trooper_weapon_name, rpg_trooper_weapon,
};
pub use super::host_saboteur::{
    HostSaboteurRegistry, SABOTEUR_STEAL_CASH_AMOUNT, SABOTEUR_SUCCESS_AUDIO, SaboteurEffectKind,
    classify_sabotage_target, is_saboteur_template,
};

pub use super::host_sentry_drone::{
    SENTRY_DETECTION_RANGE, SENTRY_DRONE_GUN_WEAPON, UPGRADE_AMERICA_SENTRY_DRONE_GUN,
    is_sentry_drone_template,
};

pub use super::host_slave_drones::{
    HELLFIRE_MISSILE_WEAPON, SCOUT_DETECTION_RANGE, SlaveDroneKind, UPGRADE_AMERICA_HELLFIRE_DRONE,
    UPGRADE_AMERICA_SCOUT_DRONE, is_hellfire_drone_template, is_scout_drone_template,
    is_slave_drone_master_template,
};
pub use generals_sim::sneak_attack::{
    GLA_SNEAK_TUNNEL_TEMPLATE, HostSneakAttackKind, HostSneakAttackMission, HostSneakAttackPhase,
    HostSneakAttackRegistry, SNEAK_ATTACK_RESIDUAL_TEMPLATE, SNEAK_ATTACK_SHOCKWAVE_DAMAGE,
    SNEAK_ATTACK_SPAWN_DELAY_FRAMES,
};

pub use super::host_spy_satellite::{
    HostSpySatellite, HostSpySatelliteRegistry, SPY_SATELLITE_ACTIVATE_AUDIO,
    SPY_SATELLITE_DURATION_FRAMES, SPY_SATELLITE_GROW_TIME_FRAMES, SPY_SATELLITE_PING_TEMPLATE,
    SPY_SATELLITE_RADIUS, SPY_SATELLITE_STEALTH_DETECTION_RANGE, SPY_SATELLITE_VISION_RANGE,
};
pub use super::host_stealth_fighter::{
    HostStealthFighterRegistry, SCIENCE_STEALTH_FIGHTER, STEALTH_FIGHTER_DAMAGE,
    is_stealth_fighter_science, player_may_produce_stealth_aircraft,
    requires_stealth_fighter_science,
};
pub use super::host_strategy_center::{
    BATTLE_PLAN_PARALYZE_FRAMES, BOMBARDMENT_DAMAGE_MULT, HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR,
    HostBattlePlan, HostBattlePlanRegistry, HostBattlePlanSelection, SEARCH_AND_DESTROY_RANGE_MULT,
    SEARCH_AND_DESTROY_SIGHT_RANGE_SCALAR, battle_plan_paralyze_until_frame,
    is_strategy_center_template,
};
pub use super::host_structure_economy_residual::MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD;
pub use super::host_supply_drop_zone::{
    HostSupplyDropZoneRegistry, SUPPLY_DROP_ZONE_CRATE_COUNT, SUPPLY_DROP_ZONE_DELAY_MS,
    SUPPLY_DROP_ZONE_DROP_AUDIO, SUPPLY_DROP_ZONE_DROP_CASH,
    SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES, SUPPLY_DROP_ZONE_INTERVAL_FRAMES,
    SUPPLY_DROP_ZONE_MONEY_PER_CRATE, SUPPLY_DROP_ZONE_SUPPLY_LINES_BOOST_PER_CRATE,
    drop_cash_amount, drop_interval_frames_from_ms, is_legal_supply_drop_zone_income_source,
    is_supply_drop_zone_structure, is_supply_drop_zone_template,
};
pub use super::host_tank_hunter::{
    TANK_HUNTER_DAMAGE, TANK_HUNTER_MISSILE_WEAPON, TANK_HUNTER_RANGE, is_tank_hunter_template,
    tank_hunter_weapon,
};
pub use super::host_terrorist::{
    SUICIDE_DYNAMITE_PACK, TERRORIST_SUICIDE_WEAPON, is_terrorist_template,
    terrorist_suicide_weapon_for_profile,
};

pub use super::host_troop_crawler::{
    HostTroopCrawlerRegistry, TROOP_CRAWLER_ASSAULT_RANGE, TROOP_CRAWLER_ASSAULT_WEAPON,
    TROOP_CRAWLER_DETECTION_RANGE, TROOP_CRAWLER_INITIAL_PAYLOAD_COUNT,
    TROOP_CRAWLER_TRANSPORT_SLOTS, TROOP_CRAWLER_VISION_RANGE, is_troop_crawler_template,
    resolve_payload_template_name, troop_crawler_assault_weapon,
};
pub use super::host_tunnel_network::{
    HostTunnelNetworkRegistry, TUNNEL_FULL_HEAL_FRAMES, TUNNEL_NETWORK_GUN,
    TUNNEL_NETWORK_GUN_DAMAGE, TUNNEL_NETWORK_GUN_DUMMY, is_tunnel_network_template,
    tunnel_system_key,
};

pub use super::host_unit_training::{
    HostUnitTrainingRegistry, SCIENCE_BATTLEMASTER_TRAINING, SCIENCE_RED_GUARD_TRAINING,
    is_unit_training_science,
};
pub use super::host_upgrades::{
    HostUpgradeKind, HostUpgradePhase, HostUpgradeRegistry, HostUpgradeResearch,
};
pub use super::host_usa_pilot::{
    EJECT_PILOT_TEMPLATE, HostDeathType, HostUsaPilotRegistry, PILOT_EJECT_AUDIO,
    PILOT_RECREW_AUDIO, is_pilot_template,
};
pub use super::host_usa_tanks::{
    CRUSADER_TANK_GUN, LAZR_CRUSADER_TANK_GUN, LAZR_CRUSADER_TANK_GUN_DAMAGE, LAZR_PALADIN_TANK_GUN,
    LAZR_PALADIN_TANK_GUN_DAMAGE, PALADIN_TANK_GUN, UPGRADE_AMERICA_COMPOSITE_ARMOR,
};
