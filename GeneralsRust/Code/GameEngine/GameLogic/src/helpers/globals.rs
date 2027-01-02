// Weapon store, LOD, new-game/pause/load/audio hooks, scene, GlobalData
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

/// Hooks for GameClient integration during prepareNewGame.
/// Hooks provided by GameClient so pause transitions can mirror the original
/// C++ cursor/input restore behavior.
pub(crate) trait GamePauseHooks: Send + Sync {
    fn on_game_pause_state_changed(&self, paused: Bool);
}

// Receiving-client hook contracts moved to `generals_presentation::hooks`
// under hq-z1ahpj.1; re-exported so `gamelogic::helpers::X` keeps resolving.
pub(crate) use generals_presentation::hooks::ObserverAudioLocalityHooks;
pub(crate) use generals_presentation::hooks::ObserverAudioViewHooks;

fn game_pause_hooks() -> Option<Arc<dyn GamePauseHooks>> {
    let services = crate::system::engine_stores::try_active_services()?;
    services.game_pause_hooks().lock().clone()
}

/// Install observer tactical-view hooks into exactly the receiving world.
pub fn register_observer_audio_view_hooks_in(
    services: &crate::system::engine_stores::WorldServices,
    hooks: Arc<dyn ObserverAudioViewHooks>,
) -> bool {
    *services.observer_audio_view_hooks().lock() = Some(hooks);
    true
}

use game_engine::common::system::scene_submission::SceneSubmission;

pub(crate) fn active_scene_submission() -> Option<Arc<dyn SceneSubmission>> {
    let services = crate::system::engine_stores::try_active_services()?;
    lock_or_recover(services.scene_submission()).clone()
}

/// Global data singleton (matches C++ TheGlobalData)
pub(crate) struct TheGlobalData;

impl TheGlobalData {
    pub(crate) fn get() -> Option<&'static Self> {
        let _ = get_engine_global_data().unwrap_or_else(ensure_engine_global_data);
        static GLOBAL: TheGlobalData = TheGlobalData;
        Some(&GLOBAL)
    }

    /// Check if special powers use delay (matches C++ TheGlobalData->m_specialPowerUsesDelay)
    /// When false (debug/cheat mode), all special powers are instantly ready
    pub(crate) fn get_special_power_uses_delay(&self) -> bool {
        let data = get_engine_global_data().unwrap_or_else(ensure_engine_global_data);
        let guard = data.read();
        guard.balance.special_power_uses_delay
    }

    pub(crate) fn get_time_of_day(&self) -> TimeOfDay {
        let data = get_engine_global_data().unwrap_or_else(ensure_engine_global_data);
        map_time_of_day(data.read().lighting.time_of_day)
    }
}

pub(crate) fn map_time_of_day(value: IniTimeOfDay) -> TimeOfDay {
    match value {
        IniTimeOfDay::Invalid => TimeOfDay::Day,
        IniTimeOfDay::Morning => TimeOfDay::Morning,
        IniTimeOfDay::Evening => TimeOfDay::Evening,
        IniTimeOfDay::Night => TimeOfDay::Night,
        IniTimeOfDay::Afternoon => TimeOfDay::Day,
    }
}
