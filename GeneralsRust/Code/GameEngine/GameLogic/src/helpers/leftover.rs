pub(crate) struct TheRadar;

impl TheRadar {
    pub(crate) fn get() -> Option<&'static Self> {
        static RADAR: TheRadar = TheRadar;
        Some(&RADAR)
    }

    pub(crate) fn queue_terrain_refresh(&self) {
        let radar = get_radar_system();
        if let Ok(mut guard) = radar.write() {
            guard.queue_terrain_refresh();
        }
    }
}

/// Terrain visual effects bridge (matching C++ TheTerrainVisual).
pub(crate) struct TheTerrainVisual;

fn terrain_visuals() -> Arc<crate::system::engine_stores::WorldServices> {
    crate::system::engine_stores::active_services()
}

impl TheTerrainVisual {
    pub(crate) fn get() -> Option<&'static Self> {
        static VISUAL: OnceLock<TheTerrainVisual> = OnceLock::new();
        Some(VISUAL.get_or_init(|| TheTerrainVisual))
    }

    /// C++ `TheTerrainRenderObject->addProp(drawID, pos, orientation, scale, modelName)`.
    pub(crate) fn add_prop(
        &self,
        drawable_id: u32,
        position: Coord3D,
        angle: Real,
        scale: Real,
        model_name: &str,
    ) {
        if model_name.is_empty() {
            return;
        }
        let location = [position.x, position.y, position.z];
        let visuals = terrain_visuals();
        let hook = visuals
            .client_visuals()
            .hooks
            .lock()
            .terrain_visual_add_prop;
        if let Some(hook) = hook {
            hook(drawable_id, location, angle, scale, model_name);
        } else {
            visuals
                .client_visuals()
                .terrain_visual_pending_props
                .lock()
                .push((drawable_id, location, angle, scale, model_name.to_string()));
        }
    }
}

pub(crate) use generals_sim::eva::EvaEvent;

#[derive(Debug, Default)]
pub(crate) struct EvaState {
    pub(crate) enabled: bool,
    pub(crate) queued: Vec<EvaEvent>,
}

impl EvaState {
    pub(crate) fn new_enabled() -> Self {
        Self {
            enabled: true,
            queued: Vec::new(),
        }
    }
}

pub struct TheEva;

impl TheEva {
    /// C++ `Eva::setEnabled` (Eva.cpp:371-377) on `world`'s Eva.
    pub fn set_enabled_in(
        world: &crate::system::engine_stores::WorldServices,
        enabled: bool,
    ) -> Result<(), GameError> {
        Self::set_enabled_on(world.eva(), enabled)
    }

    /// C++ `Eva::setEnabled` on one Eva owner (a world's, or the one its
    /// script engine was built with).
    pub(crate) fn set_enabled_on(
        eva: &std::sync::Mutex<EvaState>,
        enabled: bool,
    ) -> Result<(), GameError> {
        let mut guard = eva.lock().map_err(|_| GameError::LockError)?;
        guard.enabled = enabled;
        if !enabled {
            guard.queued.clear();
        }
        Ok(())
    }

    pub fn is_enabled_in(world: &crate::system::engine_stores::WorldServices) -> Result<bool, GameError> {
        let guard = world.eva().lock().map_err(|_| GameError::LockError)?;
        Ok(guard.enabled)
    }

    /// Hand `world`'s pending logic EVA events to that world's client Eva.
    pub fn drain_events_in(
        world: &crate::system::engine_stores::WorldServices,
    ) -> Result<Vec<EvaEvent>, GameError> {
        let mut guard = world.eva().lock().map_err(|_| GameError::LockError)?;
        Ok(std::mem::take(&mut guard.queued))
    }
}
