//! Receiving-client hook contracts.
//!
//! These traits are implemented by GameClient and passed to (or registered
//! with) the gameplay side. Moved verbatim from `gamelogic::helpers` under
//! hq-z1ahpj.1; the registrars live in `gamelogic::helpers::globals` because
//! they write into `engine_stores::WorldServices`.

use generals_game_domain::primitives::{Bool, Int, Real};

/// Borrowed receiving-client callbacks for the synchronous map-load operation.
///
/// These hooks are passed down the active GameLogic call stack; they are never
/// registered process-wide or retained after the load operation returns.
pub trait LoadScreenHooks {
    fn replay_controls_visibility(&mut self, _hidden: bool) -> Result<(), String> {
        Err("replay controls require their receiving UI".into())
    }
    fn ensure_background_window(&mut self) -> Result<(), String> {
        Err("new-game preparation requires its receiving window owner".into())
    }
    fn hide_shell(&mut self) -> Result<(), String> {
        Err("new-game preparation requires its receiving Shell".into())
    }
    fn begin_load_screen(&mut self, game_mode: Int, loading_save_game: Bool) -> Result<(), String>;
    fn update_load_screen(&mut self, progress: Int) -> Result<(), String>;
    fn run_load_screen_completion_transition(
        &mut self,
        _loading_save_game: Bool,
    ) -> Result<(), String> {
        Ok(())
    }
    fn end_load_screen(&mut self);
}

/// Hooks provided by GameClient so gameplay-side audio locality can query
/// observer camera focus when the local player is dead/spectating.
pub trait ObserverAudioLocalityHooks: Send + Sync {
    fn get_observer_look_at_player_index(&self) -> Option<Int>;
}

/// Hooks provided by GameClient so gameplay-side audio view resolver can pull
/// tactical-view/camera state instead of using zeroed placeholders.
pub trait ObserverAudioViewHooks: Send + Sync {
    fn get_tactical_view_position(&self) -> Option<(Real, Real, Real)>;
    fn get_tactical_view_angle(&self) -> Option<Real>;
    fn get_3d_camera_position(&self) -> Option<(Real, Real, Real)>;
}

/// UI dirty-marking hooks installed by the receiving ControlBar owner so the
/// logic-side bridge can mark the control bar dirty and report player
/// science/rank changes without knowing the concrete UI. (C++ routes these
/// through `TheControlBar`'s UI-facing side effects.)
pub trait ControlBarUiHooks: Send + Sync {
    fn mark_ui_dirty(&self);
    fn on_player_science_purchase_points_changed(&self, player_id: i32, points: i32);
    fn on_player_rank_changed(&self, player_id: i32, rank_level: i32, points: i32);
}
