/// Per-object visuals and debris lifetime policy retained by this world.
pub(crate) struct ObjectDrawEffects {
    /// Completed native render observations are valid only for this Object birth.
    pub(super) host_ghost_draws:
        HashMap<ObjectId, super::world_objects::fog_ghosts::CommittedHostGhostDraw>,
    /// Client tint history is scoped to this instance, including synthetic render IDs.
    #[cfg(feature = "game_client")]
    pub(crate) host_physics_visuals:
        crate::presentation_frame::physics_visual_host::HostPhysicsVisualState,
    pub(crate) drawable_tint_envelopes: crate::game_logic::DrawableTintEnvelopes,
    pub(crate) native_hulk_max_lifetime_override: i32,
}

/// Ordered object and EVA notifications awaiting their consumers.
#[derive(Default)]
pub(crate) struct MatchFeedback {
    /// Ordered health transport and presentation receipts for this world.
    pub(crate) health_events: crate::game_logic::HostHealthEvents,
    /// Ordered movement observations and completed frame output for this match.
    pub(crate) eva_announcements: crate::game_logic::host_eva_log::HostEvaAnnouncements,
    pub(crate) movement_events: crate::game_logic::movement_events::MovementEvents,
    pub(crate) construction_events: crate::game_logic::host_construction_log::ConstructionEvents,
}

impl MatchFeedback {
    pub(super) fn clear_object_events(&mut self) {
        self.health_events.clear();
        self.movement_events.reset();
        self.construction_events.reset();
    }
}

/// Visibility switches controlled by the game and its cinematics.
pub(crate) struct DisplayOptions {
    /// C++ GameLogic::m_drawIconUI, owned by this match.
    pub(crate) draw_icon_ui: bool,
    /// C++ GameLogic::m_showBehindBuildingMarkers, including cinematic overrides.
    pub(crate) show_behind_building_markers: bool,
    /// C++ GameLogic::m_showDynamicLOD, read by the receiving display.
    pub(super) show_dynamic_lod: bool,
}

impl Default for DisplayOptions {
    fn default() -> Self {
        Self {
            draw_icon_ui: true,
            show_behind_building_markers: true,
            show_dynamic_lod: true,
        }
    }
}

impl DisplayOptions {
    pub(super) fn reset(&mut self) {
        self.draw_icon_ui = true;
        self.show_behind_building_markers = true;
        self.show_dynamic_lod = true;
    }
}

/// Reusable observations for this world’s next presentation snapshot.
#[derive(Default)]
pub(crate) struct SnapshotCache {
    /// Only active during one worker batch. Every intermediate step uses
    /// the same collection, even if the renderer skipped an earlier step.
    #[cfg(feature = "game_client")]
    pub(crate) worker_pose_changes: Option<WorkerPoseChanges>,
    pub(crate) snapshot_lists: crate::presentation_frame::SnapshotLists,
    pub(crate) projected_shroud_cache: crate::fow_rendering::ProjectedShroudCache,
    pub(crate) cached_coarse_height_grid: Option<crate::presentation_frame::CachedCoarseHeightGrid>,
}

/// Radar notices and the deadlines and counters for EVA announcements.
pub(super) struct PlayerAlerts {
    pub(super) radar_notifications: RadarNotifications,
    pub(super) last_radar_event: Option<RadarEntry>,
    /// C++ Radar tryUnderAttackEvent throttle (frame, xz pos).
    pub(super) under_attack_event_history: Vec<(u32, f32, f32)>,
    /// EVA BaseUnderAttack residual honesty fires.
    pub(super) eva_base_under_attack: u32,
    /// EVA AllyUnderAttack residual honesty fires.
    pub(super) eva_ally_under_attack: u32,
    /// EVA LowPower residual honesty fires.
    pub(super) eva_low_power: u32,
    /// Next frame LowPower may re-fire (C++ framesBetweenChecks residual).
    pub(super) eva_low_power_next_frame: u32,
    /// Tracks previous low-power state for edge.
    pub(super) eva_low_power_active: bool,
    /// EVA InsufficientFunds residual honesty fires.
    pub(super) eva_insufficient_funds: u32,
    /// EVA BeaconDetected residual honesty fires.
    pub(super) eva_beacon_detected: u32,
}

impl Default for PlayerAlerts {
    fn default() -> Self {
        Self {
            radar_notifications: RadarNotifications::new(),
            last_radar_event: None,
            under_attack_event_history: Vec::new(),
            eva_base_under_attack: 0,
            eva_ally_under_attack: 0,
            eva_low_power: 0,
            eva_low_power_next_frame: 0,
            eva_low_power_active: false,
            eva_insufficient_funds: 0,
            eva_beacon_detected: 0,
        }
    }
}

impl PlayerAlerts {
    pub(super) fn clear(&mut self) {
        self.radar_notifications.clear(); // C++ InGameUI::reset/freeMessageResources.
        self.last_radar_event = None;
        self.under_attack_event_history.clear();
        self.eva_base_under_attack = 0;
        self.eva_ally_under_attack = 0;
        self.eva_low_power = 0;
        self.eva_low_power_next_frame = 0;
        self.eva_low_power_active = false;
        self.eva_insufficient_funds = 0;

        self.eva_beacon_detected = 0;
    }
}

/// Live, recorded and recently displayed player beacons.
#[derive(Default)]
pub(crate) struct MatchBeacons {
    /// Position-only markers from replay events that do not carry an object.
    pub(super) replay_beacons: Vec<Vec3>,
    pub(crate) beacon_client: super::beacon_client_state::BeaconClientState,
    /// Beacon locations created this frame for HUD highlighting/bloom.
    pub(super) recent_beacons: Vec<Vec3>,
}

impl MatchBeacons {
    pub(super) fn clear_markers(&mut self) {
        self.replay_beacons.clear();
        self.recent_beacons.clear();
    }
}

/// Road geometry and terrain texture classes for the installed map.
#[derive(Default)]
pub(super) struct TerrainVisuals {
    pub(super) runtime_road_segments: Arc<[crate::presentation_frame::PresentationRoadSegment]>,
    pub(super) runtime_terrain_texture_classes: Vec<super::script_loader::BlendTileTextureClass>,
}
