//! Audio duration/completion queries, world action dispatch, and after-action callbacks.
use super::*;

impl HostScriptExecutionDriver<'_> {
    pub(super) fn drive_script_audio_duration_ms(&self, name: &str) -> Option<f32> {
        use game_engine::common::audio::{AudioEventRts, game_audio};
        use game_engine::common::common_services::with_common_services;

        Some(with_common_services(self.world.services.world_services.common(), || {
            let manager = game_audio::get_global_audio_manager()
                .unwrap_or_else(game_audio::initialize_global_audio_manager);
            manager.lock().map_or(0.0, |mut audio| {
                audio.get_audio_length_ms(&AudioEventRts::with_event_name(name))
            })
        }))
    }

    pub(super) fn drive_music_track_completed(
        &mut self,
        track: &str,
        number_of_times: i32,
    ) -> Option<generals_sim::GameLogicResult<bool>> {
        let extra_handles = if self.ui.audio.as_deref()
            .is_some_and(|audio| audio.needs_external_music_receipts(track))
        {
            self.owned_audio_extra_receipts()
        } else {
            Vec::new()
        };
        Some(match self.ui.audio.as_deref_mut() {
            Some(audio) => audio
                .music_track_completed(track, number_of_times, &extra_handles)
                .map_err(generals_sim::GameLogicError::Configuration),
            None => Ok(false),
        })
    }

    pub(super) fn drive_world(
        &mut self,
        request: generals_sim::scripting::world::ScriptWorldRequest<'_>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        use generals_sim::scripting::map_actions::ScriptMapWorld;
        use generals_sim::scripting::media_actions::ScriptMediaWorld;
        use generals_sim::scripting::mission_actions::{ScriptMissionWorld, ScriptUiRequest as Ui};
        use generals_sim::scripting::world::ScriptWorldRequest as Request;

        Some(match request {
            Request::MapSwitchBoundary(_) | Request::RadarRefreshTerrain | Request::RadarForced(_) => {
                ScriptMapWorld::world(self, request)
            }
            Request::Music { track, fade_out, fade_in } => self.music(track, fade_out, fade_in),
            Request::MovieFullscreen(name) => self.movie(name, true),
            Request::Freeze(frozen) => self.apply_script_ui(Ui::Freeze(frozen)),
            Request::VisualSpeed(multiplier) => self.apply_script_ui(Ui::VisualSpeed(multiplier)),
            Request::Weather(visible) => self.apply_script_ui(Ui::Weather(visible)),
            Request::Input { enabled } => self.apply_script_ui(Ui::Input(enabled)),
            Request::Timer { name, text, countdown } => {
                self.apply_script_ui(Ui::AddTimer { name, text, countdown })
            }
        })
    }

    pub(super) fn drive_after_action(&mut self) -> generals_sim::GameLogicResult<()> {
        *self.cached_player_difficulty.borrow_mut() = None;
        self.world
            .apply_script_action_requests_with_effects(self.interpreter, self.ui.reborrow())?;
        if let Some(ui) = self.ui.ui.as_deref_mut() {
            ui.flush_window_callbacks()?;
        }
        #[cfg(test)]
        if let Some(observer) = self.after_action_observer.as_deref_mut() {
            observer(self.world);
        }
        Ok(())
    }
}
