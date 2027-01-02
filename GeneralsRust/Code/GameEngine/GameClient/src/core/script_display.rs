//! The movie player, gamma and display mode that scripts and menus drive.
use crate::display::display_fx::{DisplayFxState, PendingDeviceMode, is_valid_device_mode};
use crate::display::fullscreen_movie::FullscreenMovie;
use crate::video_player::{VideoPlayerHandle, VideoPlayerInterface};

/// One client's display effects. Device mode changes wait here until the
/// engine that owns the window picks them up.
#[derive(Default)]
pub struct ScriptDisplay {
    video_player_slot: Option<VideoPlayerHandle>,
    movie: FullscreenMovie,
    fx: DisplayFxState,
}

impl ScriptDisplay {
    pub(crate) fn bind_video_player_slot(&mut self, slot: VideoPlayerHandle) {
        self.video_player_slot = Some(slot);
    }

    /// Returns false when the movie cannot be opened.
    pub fn play_movie(&mut self, name: &str) -> bool {
        self.stop_movie();
        let stream = self
            .video_player_slot
            .as_ref()
            .and_then(|slot| slot.lock().ok()?.as_mut()?.open(name.to_owned()));
        stream.is_some_and(|stream| self.movie.start(stream, -1, -1))
    }

    pub(crate) fn is_movie_playing(&self) -> bool {
        self.movie.is_playing()
    }

    pub(crate) fn update_movie(&mut self) {
        self.movie.advance(&mut self.fx);
    }

    pub(crate) fn stop_movie(&mut self) {
        self.movie.stop(&mut self.fx);
    }

    pub fn fx(&self) -> &DisplayFxState {
        &self.fx
    }

    pub fn fx_mut(&mut self) -> &mut DisplayFxState {
        &mut self.fx
    }

    /// C++ `setDisplayMode`. Invalid modes are ignored.
    pub(crate) fn request_device_mode(
        &mut self,
        mode: PendingDeviceMode,
        mouse: Option<&mut crate::input::Mouse>,
    ) {
        if !is_valid_device_mode(mode.xres, mode.yres, mode.bit_depth) {
            return;
        }
        if let Some(mouse) = mouse {
            mouse.set_mouse_limits(mode.xres, mode.yres);
        }
        self.fx.queue_device_mode(mode);
    }
}
