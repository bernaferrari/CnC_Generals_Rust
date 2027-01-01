//! Core snapshot trait, world snapshot, and shared utility types.

use super::camera_continuation::CameraContinuationSnapshot;
use super::initial_skirmish::InitialAdmissionRecord;
use super::lifecycle_records::LifecycleRecordSnapshots;
use super::player::PlayerTemplateBindingSnapshot;
use super::player_team_chunks::PlayerTeamChunks;
use super::{
    AIPlayerSnapshot, ClientDrawableWorldSnapshot, CombatParticleRegistrySnapshot,
    HostUpgradeRegistrySnapshot, ObjectSnapshot, ObjectStatusSnapshot,
    PlayerSnapshot, SpecialPowerStrikeRegistrySnapshot,
    TerrainSnapshot, WeatherSnapshot,
};
use crate::game_logic::*;
use crate::save_load::SaveLoadResult;
use generals_sim::shroud::{ObjectSightingsSnapshot, ShroudSnapshot};
use generals_sim::time::SimulationClockSnapshot;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::time::SystemTime;

pub(crate) fn validate_movement_path(movement: &Movement) -> SaveLoadResult<()> {
    if !movement.velocity.is_finite()
        || movement
            .target_position
            .is_some_and(|position| !position.is_finite())
        || ![
            movement.max_speed,
            movement.max_speed_damaged,
            movement.acceleration,
            movement.acceleration_damaged,
            movement.turn_rate,
            movement.turn_rate_damaged,
        ]
        .into_iter()
        .all(f32::is_finite)
    {
        return Err(crate::save_load::SaveLoadError::Corrupted(
            "non-finite movement state".into(),
        ));
    }
    movement
        .path
        .validate()
        .map_err(crate::save_load::SaveLoadError::Corrupted)?;
    if movement
        .path
        .cursor_from_raw(
            movement.path_cursor.previous(),
            movement.path_cursor.current(),
        )
        .is_none()
    {
        return Err(crate::save_load::SaveLoadError::Corrupted(
            "invalid movement path cursor".into(),
        ));
    }
    Ok(())
}

pub(crate) fn validate_world_path_links(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    for object in snapshot.objects.values() {
        validate_movement_path(&object.movement)?;
    }
    Ok(())
}

#[test]
fn malformed_path_nodes_reject_before_world_replacement() {
    use crate::save_load::SnapshotBuilder;

    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "PathOwner", true));
    let mut template = ThingTemplate::new("RouteUnit");
    template.set_health(100.);
    world.definitions.templates.insert(template.name.clone(), template);
    let id = world.create_object_for_player("RouteUnit", 0, Vec3::ZERO).unwrap();
    let builder = SnapshotBuilder::new();
    let mut saved = builder.create_world_snapshot(&world).unwrap();
    let movement = &mut saved.objects.get_mut(&id).unwrap().movement;
    movement.set_path_coords(vec![Vec3::ZERO, Vec3::X]);
    let valid = generals_save::named::encode(&*movement).unwrap();
    generals_save::named::decode_exact::<Movement>(&valid).unwrap();
    let survivor = Vec3::new(13., 0., 17.);
    world.host_object_mut(id).unwrap().motion.navigation.requested_destination = Some(survivor);

    for (position, layer) in [(Vec3::splat(f32::INFINITY), None), (Vec3::X, Some(u8::MAX))] {
        let movement = &mut saved.objects.get_mut(&id).unwrap().movement;
        movement.path.set_node_position(1, position);
        movement.path.set_node_layer(1, layer);
        let wire = generals_save::named::encode(&*movement).unwrap();
        assert!(generals_save::named::decode_exact::<Movement>(&wire).is_err());
        assert!(saved.to_bytes().is_err());
        let error = builder.restore_from_snapshot(&saved, &mut world).unwrap_err();
        assert!(error.to_string().contains("path node"), "{error}");
        assert_eq!(world.host_object(id).unwrap().motion.navigation.requested_destination, Some(survivor));
    }
}

/// Game world snapshot containing all persistent game state
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AudioPolicySnapshot {
    pub policy: game_engine::common::audio::script_policy::ScriptAudioPolicy,
}
impl AudioPolicySnapshot {
    pub fn validate(&self) -> SaveLoadResult<()> {
        self.policy
            .validate()
            .map_err(crate::save_load::SaveLoadError::Corrupted)
    }
}
#[derive(Debug, Serialize, Deserialize)]
pub struct WorldSnapshot {
    pub timestamp: SystemTime,
    pub frame_number: u64,
    pub random_seed: u64,

    // Game objects and state
    /// Ordered by `ObjectId`: the archive must encode deterministically and
    /// restore iterates this map, so it cannot be a randomized `HashMap`.
    pub objects: BTreeMap<ObjectId, ObjectSnapshot>,
    pub players: Vec<PlayerSnapshot>,
    pub player_team: PlayerTeamChunks,
    pub terrain: TerrainSnapshot,
    pub weather: WeatherSnapshot,

    pub ai_players: Vec<AIPlayerSnapshot>,
    pub ai_player_queue: Option<super::AiPlayerQueueSnapshot>,
    pub body_rules: super::BodyRulesSnapshot,
    /// Fixed-step elapsed time and pending time for the receiving simulation.
    pub session_clock: SimulationClockSnapshot,
    pub(crate) native_hulk_max_lifetime_override: i32,
    pub(crate) initial_skirmish: Option<Box<InitialAdmissionRecord>>,

    /// Host superweapon strike queue (DaisyCutter / A10 / …).
    pub special_power_strikes: SpecialPowerStrikeRegistrySnapshot,
    pub a10_flight: Option<super::A10FlightSnapshot>,

    /// Host combat particle registry (active systems).
    pub combat_particles: CombatParticleRegistrySnapshot,

    /// Host upgrade research queue.
    pub host_upgrades: HostUpgradeRegistrySnapshot,

    /// Next unused logical accepted-weapon-discharge sequence (`0` is reserved for unseen).
    pub next_weapon_discharge_sequence: u64,

    /// Renderer-local visual state companion.
    pub client_drawables: ClientDrawableWorldSnapshot,

    /// Exact offline Skirmish PlayerTemplate bindings.
    pub player_template_bindings: Vec<PlayerTemplateBindingSnapshot>,

    /// Exact C++ PartitionManager shroud counters and pending undo-reveal queue.
    pub shroud: ShroudSnapshot,
    /// Geometry of applied object looks and covers in the saved grid.
    pub object_sightings: ObjectSightingsSnapshot,

    /// Session-owned conductor continuations in Object registration order.
    pub railroad_cars: Vec<HostRailroadCar>,

    /// Session camera state and optional native input.
    pub camera_continuation: Option<CameraContinuationSnapshot>,

    pub cia_intelligence: crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry,
    pub sell_list: Vec<SellListEntrySnapshot>,
    pub is_scoring_enabled: bool,
    pub limit_superweapons: bool,
    pub cave_system: generals_sim::cave::CaveSystem,
    pub tunnel_network: crate::game_logic::HostTunnelNetworkRegistry,
    pub airfield_parking: AirfieldParkingWorldSnapshot,
    pub world_runtime: super::world_runtime_persist::WorldRuntimeSnapshot,

    /// The driving logic instance's exact six C++ `theGameLogicSeed` words.
    pub logic_rng_seed_words: [u32; 6],

    /// C++ `GameLogic::getObjectIDCounter`. Zero is valid after wraparound.
    pub next_object_id: u32,

    /// Exact accepted shots and absolute delayed-damage deadlines of this world.
    pub pending_combat: crate::game_logic::combat::PendingCombatSnapshot,
    pub combat_projectile: super::combat_projectile_persist::CombatContinuationSnapshot,
    /// Ordered flare creations that have not reached the receiving factory.
    pub pending_countermeasure_flares: Vec<generals_sim::combat::countermeasures::PendingCountermeasureFlareSpawn>,
    /// Match audio policy; physical device preferences are not a save field.
    pub audio_policy: AudioPolicySnapshot,

    /// Per-session dynamic debris generation continuation (C++ GameLOD parity).
    pub dynamic_debris_generations: u32,

    pub lifecycle_records: LifecycleRecordSnapshots,
    /// Physical removals resume in the same order after synchronous death callbacks.
    pub(crate) pending_object_removals: std::collections::VecDeque<crate::game_logic::DestructionEvent>,

    /// Fog-of-war ghost scene owned by `GameLogic`.
    pub(crate) w3d_ghost_archive: Option<super::w3d_ghost_save::W3DGhostObjectManagerArchive>,
}

/// C++ `BuildAssistant::xferTheSellList` (`ObjectSellInfo` id + sell frame).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SellListEntrySnapshot {
    pub object_id: ObjectId,
    pub sell_frame: u32,
}

/// C++ `FlightDeckBehavior` stall occupancy (poses rebuild after load).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct FlightDeckSpaceSnapshot {
    pub object_id: Option<ObjectId>,
    pub runway: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct FlightDeckRunwaySnapshot {
    pub in_use_takeoff: Option<ObjectId>,
    pub in_use_landing: Option<ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct FlightDeckPersistSnapshot {
    pub carrier_id: ObjectId,
    pub spaces: Vec<FlightDeckSpaceSnapshot>,
    pub runways: Vec<FlightDeckRunwaySnapshot>,
    pub got_info: bool,
    pub designated_target: Option<ObjectId>,
    pub designated_command: u8,
    pub pending_replacement: bool,
    pub healing: Vec<(ObjectId, u32)>,
    pub next_heal_frame: u32,
    pub next_cleanup_frame: u32,
    pub started_production_frame: u32,
    pub next_allowed_production_frame: u32,
    pub designated_position: Vec3,
    pub next_launch_wave_frame: [u32; 2],
    pub ramp_up_frame: [u32; 2],
    pub catapult_system_frame: [u32; 2],
    pub lower_ramp_frame: [u32; 2],
    pub ramp_up: [bool; 2],
}

/// C++ ParkingPlace / FlightDeck reservations and active helipad motion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AirfieldParkingWorldSnapshot {
    pub fields: Vec<generals_sim::airfield_parking::AirfieldParkingReservations>,
    pub runways: Vec<generals_sim::airfield_runways::AirfieldRunwayReservations>,
    pub helipad_motions: Vec<generals_sim::helipad_motion::HelipadMotionSnapshot>,
    pub flight_decks: Vec<FlightDeckPersistSnapshot>,
    pub healing: Vec<generals_sim::airfield_healing::AirfieldHealing>,
}

impl AirfieldParkingWorldSnapshot {
    pub(crate) fn validate(&self) -> SaveLoadResult<()> {
        if !generals_sim::airfield_parking::AirfieldParking::validate_snapshot(&self.fields) {
            return Err(crate::save_load::SaveLoadError::Corrupted(
                "invalid airfield parking reservations".into(),
            ));
        }
        if !generals_sim::airfield_runways::AirfieldRunways::validate_snapshot(&self.runways) {
            return Err(crate::save_load::SaveLoadError::Corrupted(
                "invalid airfield runway reservations".into(),
            ));
        }
        if !generals_sim::airfield_healing::AirfieldHealingRoster::validate_snapshot(&self.healing) {
            return Err(crate::save_load::SaveLoadError::Corrupted(
                "invalid airfield healing continuation".into(),
            ));
        }
        if !generals_sim::helipad_motion::HelipadMotions::validate_snapshot(&self.helipad_motions) {
            return Err(crate::save_load::SaveLoadError::Corrupted(
                "invalid helipad motion continuation".into(),
            ));
        }
        Ok(())
    }
}

pub const fn default_next_weapon_discharge_sequence() -> u64 {
    1
}

// Default implementations for snapshot types
impl Default for WorldSnapshot {
    fn default() -> Self {
        Self {
            timestamp: game_engine::common::clock::wall_time(),
            frame_number: 0,
            random_seed: 0,
            objects: BTreeMap::new(),
            players: Vec::new(),
            // The default carries the empty session's known starting cash.
            player_team: PlayerTeamChunks {
                players: Some(super::player_team_persist::PlayersChunkPersist {
                    host_starting_cash: Some(Player::DEFAULT_STARTING_MONEY),
                    host_starting_cash_source: Some(
                        super::player_team_persist::HostStartingCashSource::Definitions(
                            Player::DEFAULT_STARTING_MONEY,
                        ),
                    ),
                    ..Default::default()
                }),
                teams: None,
            },
            terrain: TerrainSnapshot::default(),
            weather: WeatherSnapshot::default(),
            ai_players: Vec::new(),
            ai_player_queue: None,
            body_rules: super::BodyRulesSnapshot::StandaloneRetail,
            initial_skirmish: None,
            a10_flight: None,
            session_clock: SimulationClockSnapshot::default(),
            native_hulk_max_lifetime_override: -1,
            special_power_strikes: SpecialPowerStrikeRegistrySnapshot::default(),
            combat_particles: CombatParticleRegistrySnapshot::default(),
            host_upgrades: HostUpgradeRegistrySnapshot::default(),
            next_weapon_discharge_sequence: default_next_weapon_discharge_sequence(),
            client_drawables: ClientDrawableWorldSnapshot::default(),
            player_template_bindings: Vec::new(),
            shroud: ShroudSnapshot::default(),
            object_sightings: ObjectSightingsSnapshot::default(),
            railroad_cars: Vec::new(),
            camera_continuation: None,
            cia_intelligence:
                crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry::new(),
            sell_list: Vec::new(),
            is_scoring_enabled: true,
            limit_superweapons: false,
            cave_system: generals_sim::cave::CaveSystem::new(),
            tunnel_network: crate::game_logic::HostTunnelNetworkRegistry::new(),
            airfield_parking: AirfieldParkingWorldSnapshot::default(),
            world_runtime: super::world_runtime_persist::WorldRuntimeSnapshot::default(),
            logic_rng_seed_words: game_engine::common::random_value::RandomState::default()
                .seed_words(),
            next_object_id: 1,
            pending_combat: Default::default(),
            combat_projectile: super::combat_projectile_persist::empty_record(),
            pending_countermeasure_flares: Vec::new(),
            audio_policy: Default::default(),
            dynamic_debris_generations: 0,
            lifecycle_records: LifecycleRecordSnapshots::default(),
            pending_object_removals: Default::default(),
            w3d_ghost_archive: None,
        }
    }
}
