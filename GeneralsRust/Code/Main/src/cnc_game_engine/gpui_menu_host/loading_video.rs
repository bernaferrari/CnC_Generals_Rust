//! Capture LoadScreen.cpp's own repaint, including the Challenge portrait
//! streams, VS animation and timed labels. Never advance the decoder here.
use super::{GameWindow, GpuiMenuHost, MenuProjection, surface::Surface};
use game_client::gui::{
    load_screen::{LoadScreenKind, descriptor_for_kind},
    window_manager::WindowManagerOwner,
};
use gpui_kit::{Div, Window};

// The prelude pump runs independently of the battlefield render cadence.
// Sharing the HUD surface would discard a ready frame on the next menu tick.
#[derive(Default)]
pub(in crate::cnc_game_engine) struct LoadingVideo {
    kind: Option<LoadScreenKind>,
    surface: Surface,
}

fn live_movie(root: &GameWindow) -> bool {
    !root.is_hidden()
        && root
            .video_buffer()
            .is_some_and(|buffer| buffer.lock().valid())
}

impl GpuiMenuHost {
    pub(in crate::cnc_game_engine) fn loading_video_surface(
        &mut self,
        kind: Option<LoadScreenKind>,
        windows: &WindowManagerOwner,
    ) -> Option<&mut Surface> {
        if !self.in_process_mode {
            return None;
        }
        self.loading_video.kind = kind.filter(|&kind| {
            matches!(
                kind,
                LoadScreenKind::SinglePlayer | LoadScreenKind::Challenge
            ) && windows.with_manager_ref(|manager| {
                manager
                    .find_window_by_name(descriptor_for_kind(kind).root)
                    .is_some_and(|root| live_movie(&root.borrow()))
            })
        });
        self.loading_video
            .kind
            .map(|_| &mut self.loading_video.surface)
    }
}

impl LoadingVideo {
    fn keep_for(&mut self, layout: Option<&str>) -> bool {
        // Unchanged decoder ticks retain the last frame. A modal, another
        // mission, or closing the menu must immediately release it.
        self.kind = self.kind.filter(|&kind| {
            descriptor_for_kind(kind)
                .layout
                .rsplit('/')
                .next()
                .zip(layout)
                .is_some_and(|(expected, actual)| expected.eq_ignore_ascii_case(actual))
        });
        self.kind.is_some()
    }

    pub(in crate::cnc_game_engine) fn finish(
        &mut self,
        window: &mut Window,
        projection: &MenuProjection,
    ) -> bool {
        let layout = match projection {
            MenuProjection::Active(screen) => Some(screen.layout.as_str()),
            _ => None,
        };
        let enabled = self.keep_for(layout);
        self.surface.finish(window, enabled)
    }

    pub(in crate::cnc_game_engine) fn render(&self, window: &Window) -> Option<Div> {
        self.kind?;
        self.surface.render(window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::{
        gui::WindowStatus,
        video_buffer::{SoftwareVideoBuffer, VideoBufferHandle, VideoBufferType},
    };

    #[test]
    fn only_visible_allocated_movie_buffers_replace_the_static_briefing() {
        let mut root = GameWindow::new();
        root.clear_status(WindowStatus::HIDDEN);
        assert!(!live_movie(&root));
        let buffer = VideoBufferHandle::new(SoftwareVideoBuffer::new(VideoBufferType::X8R8G8B8));
        root.set_video_buffer(Some(buffer.clone()));
        assert!(!live_movie(&root));
        assert!(buffer.lock().allocate(2, 2));
        assert!(live_movie(&root));
        root.set_status(WindowStatus::HIDDEN);
        assert!(!live_movie(&root));
        root.clear_status(WindowStatus::HIDDEN);
        buffer.lock().free();
        assert!(!live_movie(&root));
    }

    #[test]
    fn decoder_waits_retain_frames_but_dialogs_and_layout_changes_clear_them() {
        let mut video = LoadingVideo::default();
        for next in [
            None,
            Some("messagebox.wnd"),
            Some("singleplayerloadscreen.wnd"),
        ] {
            video.kind = Some(LoadScreenKind::Challenge);
            assert!(video.keep_for(Some("challengeloadscreen.wnd")));
            assert!(video.keep_for(Some("challengeloadscreen.wnd")));
            assert!(!video.keep_for(next));
            assert!(!video.keep_for(Some("challengeloadscreen.wnd")));
        }
    }
}
