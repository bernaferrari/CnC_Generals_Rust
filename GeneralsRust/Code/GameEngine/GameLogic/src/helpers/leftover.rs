// UI, radar, EVA, script-engine, and victory leftover helpers
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

#[derive(Debug, Default)]
pub(crate) struct InGameUIState {
    messages: Vec<String>,
    idle_workers: IdleWorkerEvents,
    last_selection_frame: UnsignedInt,
    superweapons: Vec<SuperweaponEntry>,
    /// Pending DISABLE_INPUT / ENABLE_INPUT cinematic lock (None = no request).
    cinematic_input_lock: Option<bool>,
}

#[derive(Debug, Clone)]
struct SuperweaponEntry {
    player_index: Int,
    power_name: String,
    object_id: ObjectID,
    template_id: u32,
    /// C++ `SuperweaponInfo` countdown source: the owning module's ready
    /// frame at attach, or frame + ReloadTime for a fresh full recharge.
    ready_frame: UnsignedInt,
}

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

/// C++ `TheControlBar->triggerRadarAttackGlow()` leftover + live consume hook.
pub struct TheControlBar;

impl TheControlBar {
    /// C++ `TheControlBar->triggerRadarAttackGlow()` of `world`'s engine.
    pub fn trigger_radar_attack_glow_in(world: &crate::system::engine_stores::WorldServices) {
        world
            .session_flags()
            .radar_attack_glow
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// C++ Radar.cpp:1180,1188,1206,1218,1261: resolve `TheAudio->getMiscAudio()->m_radar...Sound`
/// from the world's parsed `MiscAudio` (falling back to the retail AudioEvent names, NOT
/// the INI key names with trailing `Sound`), for `player_index`.
pub(crate) fn radar_notify_audio_event_for_world(
    world: &crate::system::engine_stores::WorldServices,
    event_name: &str,
    player_index: i32,
) -> Option<AudioEventRts> {
    let misc_audio_guard = world.common().ini.asset_defs.read();
    let misc = &misc_audio_guard.misc_audio;
    let configured = |ev: &game_engine::common::ini::ini_misc_audio::AudioEventRTS,
                      fallback: &'static str|
     -> String {
        let name = ev.playable_event_name();
        if !name.is_empty() {
            name.to_owned()
        } else {
            fallback.to_owned()
        }
    };
    let resolved = match event_name {
        "RadarHarvesterUnderAttackSound" => configured(
            &misc.radar_harvester_under_attack_sound,
            "RadarNotifyHarvesterUnderAttack",
        ),
        "RadarStructureUnderAttackSound" => configured(
            &misc.radar_structure_under_attack_sound,
            "RadarNotifyStructureUnderAttack",
        ),
        "RadarUnitUnderAttackSound" => configured(
            &misc.radar_unit_under_attack_sound,
            "RadarNotifyUnitUnderAttack",
        ),
        "RadarUnderAttackSound" => configured(
            &misc.radar_under_attack_sound,
            "RadarNotifyUnderAttack",
        ),
        // Retail Speech.ini: RadarNotifyInfiltrationSound = NoSound.
        "RadarInfiltrationSound" => configured(&misc.radar_infiltration_sound, ""),
        other => other.to_owned(),
    };
    let _ = misc;
    if resolved.is_empty() || resolved.eq_ignore_ascii_case("NoSound") {
        return None;
    }
    let mut event = AudioEventRts::with_event_name(&resolved);
    if player_index >= 0 {
        event.set_player_index(player_index);
    }
    Some(event)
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

/// TheScriptEngine singleton facade for minimal global script state.
/// Legacy callbacks follow the engine driving the synchronous operation.
/// Outside that scope, standalone callers retain the process-slot fallback.
pub struct TheScriptEngine;

impl TheScriptEngine {

    pub fn signal_ui_interact(hook_name: &str) {
        let _ = crate::scripting::engine::with_script_engine_mut(|engine| {
            engine.signal_ui_interact(hook_name);
        });
    }

    pub fn is_time_frozen() -> Bool {
        crate::scripting::engine::with_script_engine_ref(|engine| engine.is_time_frozen())
            .unwrap_or(false)
    }
}

