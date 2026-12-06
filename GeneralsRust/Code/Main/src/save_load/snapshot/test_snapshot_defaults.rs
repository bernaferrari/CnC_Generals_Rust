//! Baseline typed records for snapshot fixtures.
use super::*;
use crate::game_logic::*;
use std::collections::BTreeMap;

pub(super) fn default_object_snapshot() -> ObjectSnapshot {
    ObjectSnapshot {
        lifecycle: Box::default(),
        spawn_behavior: None,
        id: ObjectId(0),
        template_name: String::new(),
        team: Team::Neutral,
        owner_player_id: None,
        producer_id: None,
        geometry: GeometryInfo::default(),
        status: ObjectStatusSnapshot::default(),
        health: Health {
            current: 0.0,
            maximum: 0.0,
        },
        movement: Movement::default(),
        experience: Experience::default(),
        weapons: [None, None, None],
        contained_objects: Vec::new(),
        container_object: None,
        target: None,
        target_location: None,
        supply: SupplyRuntimeSnapshot::default(),
        modules: BTreeMap::new(),
        object_type: ObjectTypeSnapshot::Unit(UnitSnapshot {
            unit_type: String::new(),
            formation_position: None,
            formation_id: None,
            group_id: None,
            waypoints: Vec::new(),
        }),
        hacker_disable_channel: None,
        last_weapon_discharge_sequence: 0,
        last_weapon_discharge_slot: 0,
        last_weapon_discharge_barrel: 0,
        last_weapon_discharge_frame: 0,
        temporary_weapon_runtime: None,
        aircraft_countermeasures: None,
        money_crate: None,
        point_defense: Vec::new(),
        laser_beam: None,
        production_door: None,
        stealth_detector: None,
        transport_movement: None,
        weapon_bonus_frenzy: false,
        weapon_bonus_frenzy_level: 0,
        weapon_bonus_frenzy_until_frame: 0,
        weapon_bonus_target_faerie_fire: false,
        weapon_bonus_garrisoned: false,
    }
}

pub(super) fn default_player_snapshot() -> PlayerSnapshot {
    PlayerSnapshot {
        id: 0,
        name: String::new(),
        general_name: String::new(),
        shared_special_power_cooldowns: Default::default(),
        authored_special_power_timers: Default::default(),
        team: Team::Neutral,
        is_human: false,
        is_active: false,
        resources: Resources::default(),
        population: PopulationInfo {
            current: 0,
            maximum: 0,
        },
        tech_tree: TechTreeSnapshot {
            unlocked_units: Vec::new(),
            unlocked_buildings: Vec::new(),
            unlocked_upgrades: Vec::new(),
            research_progress: BTreeMap::new(),
        },
        upgrades: Vec::new(),
        build_queue: Vec::new(),
        research_queue: Vec::new(),
        statistics: PlayerStatisticsSnapshot {
            units_built: 0,
            units_lost: 0,
            buildings_built: 0,
            buildings_lost: 0,
            damage_dealt: 0.0,
            damage_received: 0.0,
            resources_gathered: 0,
            experience_gained: 0.0,
        },
    }
}
