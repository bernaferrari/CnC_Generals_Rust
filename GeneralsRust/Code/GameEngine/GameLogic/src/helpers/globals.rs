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

use game_engine::common::system::scene_submission::SceneSubmission;

