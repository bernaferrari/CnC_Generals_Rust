// Split from `terrain/terrain_visual.rs` dump. Included by `terrain_visual/mod.rs`.

// Re-export the main implementation
pub use TerrainVisualImpl as TerrainVisualSystem;

type PublishedTerrainVisual = std::sync::Arc<parking_lot::Mutex<Option<TerrainVisualImpl>>>;

use game_engine::common::system::critical_section::lock_or_recover;

/// The live client's terrain visual (C++ `TheTerrainVisual`), published on
/// this game instance's CommonServices rather than a process static.
pub(crate) fn publish_terrain_visual(visual: PublishedTerrainVisual) {
    if let Some(services) = game_engine::common::common_services::try_common_services() {
        *lock_or_recover(&services.system.terrain_visual_any) = Some(visual);
    }
}

fn published_terrain_visual() -> Option<PublishedTerrainVisual> {
    let services = game_engine::common::common_services::try_common_services()?;
    terrain_visual_in(&services)
}

fn terrain_visual_in(
    services: &game_engine::common::common_services::CommonServices,
) -> Option<PublishedTerrainVisual> {
    let any = lock_or_recover(&services.system.terrain_visual_any).clone()?;
    any.downcast::<parking_lot::Mutex<Option<TerrainVisualImpl>>>().ok()
}

/// Mutate the live/published terrain visual (preferred over `get_terrain_visual`).
pub fn with_terrain_visual_mut<R>(f: impl FnOnce(&mut Option<TerrainVisualImpl>) -> R) -> Option<R> {
    let arc = published_terrain_visual()?;
    let mut guard = arc.lock();
    Some(f(&mut guard))
}

/// Initialize terrain visual on the live GameClient (C++ GameClient constructs TheTerrainVisual).
pub fn init_terrain_visual() -> TerrainResult<()> {
    // Reuse the Arc a client published at registration so its own
    // `terrain_visual_gpu` observes the new visual; otherwise publish a
    // dedicated one (headless/tests).
    if let Some(arc) = published_terrain_visual() {
        *arc.lock() = Some(TerrainVisualImpl::new());
    } else {
        let arc = std::sync::Arc::new(parking_lot::Mutex::new(Some(TerrainVisualImpl::new())));
        publish_terrain_visual(arc);
    }
    connect_terrain_visual();
    Ok(())
}

/// Let the detail settings and the world's water reach the published terrain
/// visual. Safe to call more than once.
pub(crate) fn connect_terrain_visual() {
    register_overlay_rebuild_hooks();
    if let Some(world) = gamelogic::system::engine_stores::try_active_services() {
        register_terrain_water_receiver(world);
    }
}

fn register_terrain_water_receiver(
    world: std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
) {
    use gamelogic::helpers::{ClientVisualHandle, TerrainWaterUpdate};

    let common = std::sync::Arc::downgrade(world.common());
    ClientVisualHandle::new(world).set_terrain_water_receiver(std::sync::Arc::new(move |update| {
        let Some(terrain) = common.upgrade().and_then(|owner| terrain_visual_in(&owner)) else {
            return;
        };
        if let Some(visual) = terrain.lock().as_mut() {
            match update {
                TerrainWaterUpdate::Map(state) => visual.admit_map_water_configuration(state),
                TerrainWaterUpdate::Simulation(state) => visual.admit_water_state(state),
            }
        }
    }));
}

fn rebuild_shoreline_hook() {
    if let Ok(mut visual) = get_terrain_visual() {
        if let Some(visual) = visual.as_mut() {
            visual.rebuild_shoreline();
        }
    }
}

fn rebuild_tank_tracks_hook() {
    if let Ok(mut visual) = get_terrain_visual() {
        if let Some(visual) = visual.as_mut() {
            visual.rebuild_tank_tracks();
        }
    }
}

fn register_overlay_rebuild_hooks() {
    game_engine::common::game_lod::register_rebuild_shoreline(rebuild_shoreline_hook);
    game_engine::common::game_lod::register_rebuild_tank_tracks(rebuild_tank_tracks_hook);
}

pub fn rebuild_shoreline() {
    rebuild_shoreline_hook();
}

pub fn rebuild_tank_tracks() {
    rebuild_tank_tracks_hook();
}

/// Guard that keeps the published Arc alive while the inner mutex is locked.
pub struct TerrainVisualGuard {
    guard: parking_lot::ArcMutexGuard<parking_lot::RawMutex, Option<TerrainVisualImpl>>,
}

impl std::ops::Deref for TerrainVisualGuard {
    type Target = Option<TerrainVisualImpl>;
    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

impl std::ops::DerefMut for TerrainVisualGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.guard
    }
}

/// Lock the published/live terrain visual. Prefer [`with_terrain_visual_mut`].
pub fn get_terrain_visual() -> Result<TerrainVisualGuard, TerrainError> {
    let arc = published_terrain_visual().ok_or_else(|| {
        TerrainError::InitializationError(
            "no published terrain visual (need live GameClient or init_terrain_visual)".into(),
        )
    })?;
    let guard = arc.lock_arc();
    Ok(TerrainVisualGuard { guard })
}

