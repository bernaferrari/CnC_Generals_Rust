/// Weather, surfaces and the persistent environmental effects of combat.
pub(crate) struct MatchEnvironment {
    /// Frame and tip of the latest lightning, for the picture only.
    pub(crate) last_bolt: Option<(u32, glam::Vec3)>,
    pub(in crate::game_logic) surface_work: generals_sim::environment::landscape::SurfaceWork,
    pub(crate) landscape: generals_sim::environment::landscape::Landscape,
    pub(crate) atmosphere: generals_sim::environment::atmosphere::Atmosphere,
    /// Map-order geometry shared with frozen frames, also used for Enhanced traction.
    pub(super) roads: Arc<[generals_game_domain::terrain::RoadSegment]>,
    pub(crate) ground_surface: Option<crate::game_logic::ground_surface::GroundSurface>,
    pub(in crate::game_logic) hazard_hum: crate::game_logic::hazard_hum::HazardHum,
    pub(super) weather_state: RuntimeWeatherState,
    pub(super) rest_surface: Option<(u64, u64)>,
}

impl MatchEnvironment {
    pub(super) fn clear_simulation(&mut self) {
        self.landscape = Default::default();
        self.atmosphere = Default::default();
        self.roads = Default::default();
        self.ground_surface = None;
    }
}

/// Sightings and the cache used to compute visibility for this world.
#[derive(Default)]
pub(super) struct VisionPass {
    pub(super) sightings: generals_sim::shroud::ObjectSightings,
    pub(super) vision_pass_cache: super::world_objects::HostVisionPassCache,
}

impl VisionPass {
    pub(super) fn clear(&mut self) {
        self.sightings.clear();
        self.vision_pass_cache.clear();
    }
}

/// Reusable pass storage. Suspended frames retain their own object rosters.
pub(crate) struct FrameScratch {
    /// Per-instance cache for `sync_live_state_particles` when no client view
    /// override is attached (`!has_client_view()`), avoiding per-frame bone
    /// queries and sync walks for stationary unchanged objects.
    pub(super) particle_bone_sync_cache: game_engine::common::fast_hash::FxHashMap<
        ObjectId,
        (u64, u128, [u32; 3], u32, bool, Option<u32>, usize),
    >,
    /// Per-instance scratch buffers reused across frames (never serialized).
    pub(super) particle_bone_owners_scratch:
        game_engine::common::fast_hash::FxHashMap<ObjectId, Vec<u32>>,
    pub(super) radar_sync_specs_scratch: Vec<game_engine::common::system::radar::RadarObjectInsert>,
    #[cfg(feature = "game_client")]
    pub(crate) surface_impacts: Vec<generals_sim::environment::blast::SurfaceImpact>,
    /// Conservative extra search radius for attachments beyond registered
    /// chassis cells. Derived from resident vehicle meshes, never serialized.
    pub(super) max_gun_reach: f32,
    pub(super) physics_ground_heights_scratch: Vec<(ObjectId, std::sync::Weak<()>, f32)>,
    pub(super) partition_contacts_scratch: super::partition_manager::ContactBatch,
    pub(super) movement_filtered_ids_scratch: Vec<ObjectId>,
    /// Optional per-tick flight observations for retail integration tests.
    #[cfg(test)]
    pub(crate) observed_flight_steps: Option<HashMap<ObjectId, Vec<f32>>>,
    pub(super) movement_mobile_ids_scratch: Vec<ObjectId>,
    pub(super) combat_armed_ids_scratch: Vec<ObjectId>,
    pub(super) physics_ground_cache_terrain_gen: u64,
    pub(super) physics_ground_cache:
        game_engine::common::fast_hash::FxHashMap<ObjectId, (u32, u32, u8, f32)>,
    pub(super) radar_live_cache_context: Option<(Option<u32>, bool, u32, u8)>,
    pub(super) radar_live_cache: game_engine::common::fast_hash::FxHashMap<
        ObjectId,
        (
            u64,
            [u32; 3],
            Option<u32>,
            u8,
            u16,
            Option<u32>,
            Option<u32>,
            u32,
            usize,
        ),
    >,
    /// Empty storage between frames. A suspended command owns its roster until it resumes.
    pub(super) frame_object_ids: Vec<ObjectId>,
}

impl FrameScratch {
    pub(super) fn clear_pass_caches(&mut self) {
        self.particle_bone_sync_cache.clear();
        self.particle_bone_owners_scratch.clear();
        self.radar_sync_specs_scratch.clear();
        #[cfg(feature = "game_client")]
        self.surface_impacts.clear();
        self.max_gun_reach = 0.;
        self.physics_ground_heights_scratch.clear();
        self.partition_contacts_scratch.clear();
        self.movement_filtered_ids_scratch.clear();
        self.movement_mobile_ids_scratch.clear();
        self.combat_armed_ids_scratch.clear();
        self.physics_ground_cache_terrain_gen = 0;
        self.physics_ground_cache.clear();
        self.radar_live_cache_context = None;
        self.radar_live_cache.clear();
    }
}

/// Change stamp and occupancy history for synchronous trigger queries.
#[derive(Default)]
pub(crate) struct TriggerAreaQueries {
    /// C++ `getFrameObjectsChangedTriggerAreas`: a synchronous, instance-owned
    /// stamp. Guard queries borrow `&self`; the stamp has no concurrent readers.
    pub(crate) frame_objects_changed_trigger_areas: std::cell::Cell<u32>,
    /// Host guard scans compare polygon occupants synchronously on this world.
    /// Ephemeral comparison state; reset/recreation discards it, not saved
    /// Object trigger membership or ENTERED/EXITED flags.
    pub(in crate::game_logic) host_guard_area_occupancy:
        std::cell::RefCell<HashMap<String, std::collections::BTreeSet<u32>>>,
}

impl TriggerAreaQueries {
    pub(super) fn clear(&mut self) {
        self.frame_objects_changed_trigger_areas.set(0);
        self.host_guard_area_occupancy.get_mut().clear();
    }
}

/// Victory evaluation and its completed observations for the current match.
pub(in crate::game_logic) struct MatchVictory {
    /// Victory conditions subsystem (mirrors SAGE VictoryConditions)
    pub(super) victory_conditions: VictoryConditions,
    /// Presentation/diagnostic projection of the last completed victory update.
    /// Gameplay queries remain owned by VictoryConditions; this value never
    /// repairs or advances them. The mode prevents reads from a previous mode.
    pub(super) completed_victory_observation: Option<(GameMode, VictoryObservation)>,
    /// First kill per player on this timeline, before Team::killTeam clears the army.
    pub(in crate::game_logic) player_eliminations: Vec<crate::game_logic::PlayerElimination>,
}

impl Default for MatchVictory {
    fn default() -> Self {
        Self {
            victory_conditions: VictoryConditions::new(),
            completed_victory_observation: None,
            player_eliminations: Vec::new(),
        }
    }
}

/// Simulation event streams drained by production, economy and combat observers.
#[derive(Default)]
pub(crate) struct SimulationEvents {
    pub(crate) ownership_events: crate::game_logic::host_owner_log::OwnershipEvents,
    pub(crate) economy_events: crate::game_logic::host_economy_log::EconomyEvents,
    pub(crate) attack_events: crate::game_logic::host_attack_log::AttackEvents,
    pub(crate) production_events: crate::game_logic::host_production_log::ProductionEvents,
    pub(crate) production_spawn_completions:
        Vec<crate::game_logic::host_production_spawn_ready_log::HostProductionSpawnReadyEvent>,
}

impl SimulationEvents {
    pub(super) fn clear(&mut self) {
        self.ownership_events.clear();
        self.economy_events.clear();
        self.attack_events.clear();
        self.production_events.clear();
        self.production_spawn_completions.clear();
    }
}

/// Command acceptance and drop-off receipts for resource gathering.
#[derive(Default)]
pub(super) struct GatheringEvents {
    /// Narrow command-acceptance observation edge used to bind an actual
    /// physical right-click Gather input to the executor-confirmed carriers.
    pub(super) accepted_gather_commands: VecDeque<AcceptedGatherCommand>,
    /// Narrow economy observation edge emitted only by ReturningResources
    /// after crediting carried supplies to a concrete player.
    pub(super) supply_dropoff_events: VecDeque<SupplyDropoffEvent>,
}

impl GatheringEvents {
    pub(super) fn clear(&mut self) {
        self.accepted_gather_commands.clear();
        self.supply_dropoff_events.clear();
    }
}
