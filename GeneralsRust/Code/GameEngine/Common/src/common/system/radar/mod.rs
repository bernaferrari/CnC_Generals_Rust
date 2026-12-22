////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// FILE: radar.rs //////////////////////////////////////////////////////////////
// Radar system functionality
// Port from C++ Radar.cpp and Radar.h (Colin Day, January 2002)
///////////////////////////////////////////////////////////////////////////////

use crate::common::fast_hash::FxHashMap;
use crate::common::game_common::ObjectShroudStatus;
use std::sync::{Arc, RwLock};

mod coverage;
mod draw_events;
mod events;
mod map_source;
mod objects;
mod overlay;
mod owned;
mod presentation;
mod shroud;
mod terrain;
mod try_event;
mod types;
mod window;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod terrain_refresh_tests;

pub use draw_events::play_radar_event_chirp;
use events::radar_feedback;
pub use events::{RadarEventFeedback, RadarEventOwner, register_radar_event_feedback};
pub use map_source::{RadarMapSource, register_radar_map_source, sample_radar_map_grid};
pub use objects::{
    RadarDataSink, RadarObjectInsert, RadarObjectProvider, register_radar_data_sink,
    register_radar_object_provider, resolve_radar_object_color,
};
use overlay::{radar_view_box_bottom_color, radar_view_box_top_color};
pub use overlay::{
    RadarEventMarker, RadarEventMarkerKind, RadarHeroReticleRect, RadarViewBoxLine,
    clip_line_to_rect, interpolate_color_for_height, legal_radar_point, radar_draw_positions,
    radar_event_marker, radar_to_pixel, should_refresh_w3d_object_overlay,
};
pub use presentation::RadarPresentation;
use shroud::PartitionPaint;
pub use terrain::{
    RadarBridgeSample, RadarTerrainPaintSource, register_radar_terrain_paint_source,
};
pub use types::{
    CellShroudStatus, JammingSource, RGBAColorInt, RadarEvent, RadarEventType, RadarObject,
    RadarPriorityType, RadarScan, RadarVictimInfo,
};
pub use window::{RadarWindowGeom, RadarWindowSource, register_radar_window_source};

/// 2D integer coordinates (matches C++ ICoord2D)
pub use crate::common::system::geometry::ICoord2D;
/// 3D coordinates (matches C++ Coord3D)
pub use crate::common::system::geometry::Coord3D;
/// 3D region (matches C++ Region3D)
pub use crate::common::system::geometry::Region3D;

/// Radar cell dimensions (matches C++ RADAR_CELL_WIDTH/HEIGHT)
/// Must be power of 2 for WW3D texture requirements
pub const RADAR_CELL_WIDTH: u32 = 128;
pub const RADAR_CELL_HEIGHT: u32 = 128;

/// Maximum radar events (matches C++ MAX_RADAR_EVENTS)
pub const MAX_RADAR_EVENTS: usize = 64;

/// W3D object overlay texture refresh cadence (matches `OVERLAY_REFRESH_RATE`).
pub const W3D_RADAR_OVERLAY_REFRESH_RATE: u32 = 6;

/// Radar queue terrain refresh delay (matches C++ RADAR_QUEUE_TERRAIN_REFRESH_DELAY)
/// 3 seconds worth of logic frames
pub const RADAR_QUEUE_TERRAIN_REFRESH_DELAY: u32 = 90; // 30 FPS * 3 seconds

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RadarTerrainSample {
    pub(crate) height: f32,
    pub(crate) is_water: bool,
}

#[derive(Default)]
struct RadarObjectIndices {
    regular: FxHashMap<u32, usize>,
    local: FxHashMap<u32, usize>,
    valid: bool,
}

impl RadarObjectIndices {
    fn rebuild(&mut self, regular: &[RadarObject], local: &[RadarObject]) {
        for (indices, objects) in [(&mut self.regular, regular), (&mut self.local, local)] {
            indices.clear();
            // Legacy saves can contain repeated IDs. The first list entry
            // has always received the update, so index it last.
            indices.extend(
                objects
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(i, obj)| (obj.object_id, i)),
            );
        }
        self.valid = true;
    }
}

/// Radar system manager (matches C++ Radar class)
pub struct RadarSystem {
    owner_identity: Arc<()>,
    event_identities: [Arc<()>; MAX_RADAR_EVENTS],
    /// Map extents for coordinate conversion
    map_extent: Region3D,

    /// Sampling intervals for world to radar conversion
    x_sample: f32,
    y_sample: f32,

    /// Average terrain height
    terrain_average_z: f32,

    /// Average water height
    water_average_z: f32,
    /// Effective water color supplied to this radar's world.
    water_radar_color: [f32; 3],

    /// Radar objects sorted by priority (regular list)
    object_list: Vec<RadarObject>,

    /// Radar objects for local player only
    local_object_list: Vec<RadarObject>,
    object_indices: RadarObjectIndices,

    /// Radar events array
    events: [RadarEvent; MAX_RADAR_EVENTS],

    /// Next free event index (circular buffer)
    next_free_event: usize,

    /// Last event index (for spacebar jump)
    last_event: Option<usize>,

    /// Is radar hidden
    radar_hidden: bool,

    /// Force radar on regardless of player state
    radar_force_on: bool,

    /// Frame to refresh terrain
    queue_terrain_refresh_frame: Option<u32>,

    /// Current frame counter
    current_frame: u32,

    /// Terrain texture data (RGBA8)
    terrain_texture: Arc<Vec<u8>>,

    /// Optional per-cell terrain samples for terrain-texture generation.
    terrain_samples: Arc<Vec<RadarTerrainSample>>,

    /// Is terrain texture dirty
    terrain_dirty: bool,

    /// Monotonic counter bumped every time `terrain_texture` is (re)built or
    /// cleared. C++ keeps the W3D terrain texture resident and repaints it only
    /// on `newMap` / `refreshTerrain`; client layers key their GPU uploads on
    /// this counter instead of re-uploading every frame.
    terrain_generation: u64,

    /// Monotonic counter bumped every time the shroud grid changes. C++ paints
    /// `m_shroudTexture` incrementally from `setShroudLevel` / `clearShroud`;
    /// clients key their shroud uploads on this revision.
    shroud_revision: u64,

    /// Shroud status grid (matches C++ shroud system)
    /// Indexed as [y * RADAR_CELL_WIDTH + x]
    shroud_grid: Vec<CellShroudStatus>,

    /// Has shroud been cleared (for scenarios without fog of war)
    shroud_cleared: bool,

    /// Cached geometry for projecting partition cells onto radar pixels.
    partition_paint: Option<PartitionPaint>,

    /// GPS satellite active (reveals all units/buildings for a duration)
    /// Frame when GPS expires (0 = not active)
    gps_active_until_frame: u32,

    /// Radar scan active (reveals area around location for a duration)
    /// List of active radar scans
    radar_scans: Vec<RadarScan>,

    /// Radar jamming sources (objects creating jamming fields)
    jamming_sources: Vec<JammingSource>,

    /// C++ `m_radarWindow` — bound `ControlBar.wnd:LeftHUD` rectangle.
    radar_window: Option<window::RadarWindowGeom>,
    /// C++ `ThePlayerList->getLocalPlayer()->isPlayerActive()`.
    local_player_active: bool,
    /// C++ `Player::hasRadar()` for the local (or observed) player.
    local_has_radar: bool,
}

impl RadarSystem {
    /// Create new radar system
    pub fn new() -> Self {
        let grid_size = (RADAR_CELL_WIDTH * RADAR_CELL_HEIGHT) as usize;
        Self {
            owner_identity: Arc::new(()),
            event_identities: std::array::from_fn(|_| Arc::new(())),
            map_extent: Region3D {
                lo: Coord3D::new(0.0, 0.0, 0.0),
                hi: Coord3D::new(0.0, 0.0, 0.0),
            },
            x_sample: 0.0,
            y_sample: 0.0,
            terrain_average_z: 0.0,
            water_average_z: 0.0,
            water_radar_color: [140.0 / 255.0, 140.0 / 255.0, 1.0],
            object_list: Vec::new(),
            local_object_list: Vec::new(),
            object_indices: RadarObjectIndices::default(),
            events: std::array::from_fn(|_| RadarEvent::default()),
            next_free_event: 0,
            last_event: None,
            radar_hidden: false,
            radar_force_on: false,
            queue_terrain_refresh_frame: None,
            current_frame: 0,
            terrain_texture: Arc::new(vec![0; (RADAR_CELL_WIDTH * RADAR_CELL_HEIGHT * 4) as usize]),
            terrain_samples: Arc::new(Vec::new()),
            terrain_dirty: true,
            terrain_generation: 0,
            shroud_revision: 0,
            shroud_grid: vec![CellShroudStatus::Shrouded; grid_size],
            shroud_cleared: false,
            partition_paint: None,
            gps_active_until_frame: 0,
            radar_scans: Vec::new(),
            jamming_sources: Vec::new(),
            radar_window: None,
            local_player_active: true,
            local_has_radar: false,
        }
    }

    /// Reset radar data and the W3D shroud (Radar::reset / W3DRadar::reset).
    pub fn reset(&mut self) {
        // Invalidate delayed render acknowledgments from the preceding match/map.
        self.owner_identity = Arc::new(());
        self.event_identities = std::array::from_fn(|_| Arc::new(()));
        self.object_list.clear();
        self.local_object_list.clear();
        self.object_indices.valid = false;
        self.clear_all_events();
        self.radar_force_on = false;
        self.terrain_generation = self.terrain_generation.wrapping_add(1);
        self.clear_shroud();
    }

    /// Update radar per frame (matches C++ Radar::update)
    pub fn update(&mut self, current_frame: u32) {
        self.current_frame = current_frame;
        if self.radar_window.is_none() {
            self.bind_left_hud_window();
        }
        if !self.has_map_extent() {
            let _ = self.try_new_map_from_source();
        }

        if self.update_owned(current_frame) {
            self.refresh_terrain();
        }
        self.sync_objects_from_provider();
    }

    /// Current logic frame used for radar animation and event expiry.
    pub fn current_frame(&self) -> u32 {
        self.current_frame
    }

    /// Current map extent used for radar/world coordinate conversion.
    pub fn map_extent(&self) -> Region3D {
        self.map_extent
    }

    pub fn terrain_average_z(&self) -> f32 {
        self.terrain_average_z
    }

    /// Owner token matching `RadarPresentation::identity()` so decoupled
    /// renderers can validate radar presentations without borrowing `RadarSystem`.
    pub fn owner_identity(&self) -> Arc<()> {
        Arc::clone(&self.owner_identity)
    }

    /// Initialize radar for new map (matches C++ Radar::newMap)
    pub fn new_map(
        &mut self,
        map_min: Coord3D,
        map_max: Coord3D,
        terrain_heights: &[(f32, f32, bool)],
    ) {
        self.bind_left_hud_window();
        self.admit_new_map(map_min, map_max, terrain_heights);
        self.refresh_terrain();
    }

    /// Refresh terrain texture (matches C++ Radar::refreshTerrain / W3DRadar::buildTerrainTexture).
    /// Re-samples the registered map source so water/height/bridge changes repaint.
    pub fn refresh_terrain(&mut self) {
        // C++ Radar::refreshTerrain consumes the request before W3DRadar paints.
        self.queue_terrain_refresh_frame = None;
        let _ = self.resample_terrain_from_source();
        self.build_terrain_texture_cpp();
    }

    /// Queue terrain refresh (matches C++ Radar::queueTerrainRefresh)
    pub fn queue_terrain_refresh(&mut self) {
        // C++ uses frame zero as the inactive sentinel.
        self.queue_terrain_refresh_frame = (self.current_frame != 0).then_some(self.current_frame);
    }

    /// Get terrain texture data
    pub fn get_terrain_texture(&self) -> &[u8] {
        &self.terrain_texture
    }

    /// Clear the cached W3D terrain texture surface.
    ///
    /// C++ `W3DRadar::reset` clears the terrain surface without releasing the texture
    /// resource. Keep this separate from `reset` because the base `Radar` reset does not
    /// own device surfaces.
    pub fn clear_terrain_texture_rgba(&mut self) {
        Arc::make_mut(&mut self.terrain_texture).fill(0);
        self.terrain_generation = self.terrain_generation.wrapping_add(1);
    }

    /// Check if terrain texture needs refresh
    pub fn is_terrain_dirty(&self) -> bool {
        self.terrain_dirty
    }

    /// Monotonic terrain-texture generation (C++ keeps `m_terrainTexture`
    /// resident and repaints only on refresh; callers cache uploads by this).
    #[must_use]
    pub fn terrain_generation(&self) -> u64 {
        self.terrain_generation
    }

    /// Monotonic shroud-grid revision (C++ paints `m_shroudTexture`
    /// incrementally from `setShroudLevel`; callers cache uploads by this).
    #[must_use]
    pub fn shroud_revision(&self) -> u64 {
        self.shroud_revision
    }

    /// Hide/show radar
    pub fn hide(&mut self, hidden: bool) {
        self.radar_hidden = hidden;
    }

    /// Check if radar is hidden
    pub fn is_radar_hidden(&self) -> bool {
        self.radar_hidden
    }

    /// Force radar on/off
    pub fn force_on(&mut self, force: bool) {
        self.radar_force_on = force;
    }

    /// Check if radar is forced on
    pub fn is_radar_forced(&self) -> bool {
        self.radar_force_on
    }

    /// C++ `Player::isPlayerActive` — observers / defeated locals see LOCAL_UNIT_ONLY.
    pub fn set_local_player_active(&mut self, active: bool) {
        self.local_player_active = active;
    }

    #[must_use]
    pub fn local_player_active(&self) -> bool {
        self.local_player_active
    }

    /// C++ `Player::hasRadar()` stamped from the live host each radar update.
    pub fn set_local_has_radar(&mut self, has_radar: bool) {
        self.local_has_radar = has_radar;
    }

    #[must_use]
    pub fn local_has_radar(&self) -> bool {
        self.local_has_radar
    }

    /// C++ `W3DRadar::draw` / LeftHUD: forced, or not hidden and local has radar.
    #[must_use]
    pub fn is_radar_shown(&self) -> bool {
        self.radar_force_on || (!self.radar_hidden && self.local_has_radar)
    }

    /// C++ `Radar::xfer` hidden/force-on + event ring.
    pub fn snapshot_persist_state(
        &self,
    ) -> (
        bool,
        bool,
        [RadarEvent; MAX_RADAR_EVENTS],
        usize,
        Option<usize>,
    ) {
        (
            self.radar_hidden,
            self.radar_force_on,
            self.events.clone(),
            self.next_free_event,
            self.last_event,
        )
    }

    pub fn restore_persist_state(
        &mut self,
        hidden: bool,
        forced: bool,
        events: [RadarEvent; MAX_RADAR_EVENTS],
        next_free: usize,
        last: Option<usize>,
    ) {
        self.radar_hidden = hidden;
        self.radar_force_on = forced;
        self.owner_identity = Arc::new(());
        self.event_identities = std::array::from_fn(|_| Arc::new(()));
        self.events = events;
        self.next_free_event = next_free.min(MAX_RADAR_EVENTS.saturating_sub(1));
        self.last_event = last.filter(|idx| *idx < MAX_RADAR_EVENTS);
    }
}

// ------------------------------------------------------------------------------------------------
// Snapshotable implementation for RadarObject
// C++ Reference: Radar.cpp lines 130-167
// ------------------------------------------------------------------------------------------------


// ------------------------------------------------------------------------------------------------
// Snapshotable implementation for RadarSystem
// C++ Reference: Radar.cpp lines 1352-1510
// ------------------------------------------------------------------------------------------------


impl Default for RadarSystem {
    fn default() -> Self {
        Self::new()
    }
}

/// Get instance radar system (C++ `TheRadar`).
pub fn get_radar_system() -> Arc<RwLock<RadarSystem>> {
    let services = crate::common::common_services::common_services();
    radar_system_for(&services)
}

#[inline]
fn lock_or_recover<T: ?Sized>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Resolve the standalone radar from the receiving world's explicit services.
pub fn radar_system_for(
    services: &crate::common::common_services::CommonServices,
) -> Arc<RwLock<RadarSystem>> {
    Arc::clone(
        lock_or_recover(&services.system.radar_system)
            .get_or_insert_with(|| Arc::new(RwLock::new(RadarSystem::new()))),
    )
}
