//! Capture LoadScreen.cpp's own repaint, including the Challenge portrait
//! streams, VS animation and timed labels. Never advance the decoder here.
use super::{GameWindow, GpuiMenuHost, MenuProjection, surface::Surface};
use game_client::gui::load_screen::MissionMovieFrame;
use game_client::gui::{
    load_screen::{LoadScreenKind, descriptor_for_kind},
    window_manager::WindowManagerOwner,
};
use gpui_kit::{Div, FontWeight, ObjectFit, RenderImage, Window, div, img, prelude::*, px, rgb};
use std::sync::Arc;

struct NativeMovie {
    images: [Option<Arc<RenderImage>>; 4],
    labels: [[String; 4]; 2],
}

impl NativeMovie {
    fn render(&self, window: &Window) -> Div {
        // ChallengeLoadScreen's four streams share an 800 × 600 authoring
        // space. Scale once so the VS overlay stays registered on wide screens.
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width);
        let height = f32::from(viewport.height);
        let scale = (width / 800.).min(height / 600.);
        let mut stage = div()
            .absolute()
            .left(px((width - 800. * scale) / 2.))
            .top(px((height - 600. * scale) / 2.))
            .w(px(800. * scale))
            .h(px(600. * scale))
            .overflow_hidden();
        let rects = [
            (0., 0., 800., 600.),
            (4., 105., 394., 329.),
            (404., 105., 394., 329.),
            (351., 206., 104., 119.),
        ];
        for (image, (x, y, w, h)) in self.images.iter().zip(rects) {
            if let Some(image) = image {
                stage = stage.child(
                    img(image.clone())
                        .object_fit(ObjectFit::Fill)
                        .absolute()
                        .left(px(x * scale))
                        .top(px(y * scale))
                        .w(px(w * scale))
                        .h(px(h * scale)),
                );
            }
        }
        for (side, labels) in self.labels.iter().enumerate() {
            for (line, text) in labels.iter().enumerate() {
                if text.is_empty() {
                    continue;
                }
                let top = [56., 440., 463., 486.][line];
                stage = stage.child(
                    div()
                        .absolute()
                        .top(px(top * scale))
                        .left(px((20. + 400. * side as f32) * scale))
                        .w(px(360. * scale))
                        .text_center()
                        .truncate()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(if line == 0 { 27. } else { 15. } * scale))
                        .text_color(rgb(if line == 0 { 0xffda94 } else { 0xf0f6ff }))
                        .child(text.clone()),
                );
            }
        }
        div().relative().size_full().bg(rgb(0x030810)).child(stage)
    }
}

// The prelude pump runs independently of the battlefield render cadence.
// Sharing the HUD surface would discard a ready frame on the next menu tick.
#[derive(Default)]
pub(in crate::cnc_game_engine) struct LoadingVideo {
    kind: Option<LoadScreenKind>,
    surface: Surface,
    native: Option<NativeMovie>,
    retired: Vec<Arc<RenderImage>>,
    changed: bool,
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
    pub(in crate::cnc_game_engine) fn capture_native(
        &mut self,
        kind: LoadScreenKind,
        frame: Option<MissionMovieFrame>,
    ) {
        self.retire_native();
        self.native = frame.map(|frame| NativeMovie {
            labels: frame.labels,
            images: frame.layers.map(|layer| {
                let (w, h, data) = layer?;
                let image = image::RgbaImage::from_raw(w, h, data)?;
                Some(super::hud::gpui_image(image::DynamicImage::ImageRgba8(
                    image,
                )))
            }),
        });
        self.kind = self.native.as_ref().map(|_| kind);
        self.changed = true;
    }

    fn retire_native(&mut self) {
        if let Some(frame) = self.native.take() {
            self.retired.extend(frame.images.into_iter().flatten());
            self.changed = true;
        }
    }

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
        if !enabled {
            self.retire_native();
        }
        for image in self.retired.drain(..) {
            let _ = window.drop_image(image);
        }
        self.surface
            .finish(window, enabled && self.native.is_none())
            || std::mem::take(&mut self.changed)
    }

    pub(in crate::cnc_game_engine) fn render(&self, window: &Window) -> Option<Div> {
        self.kind?;
        if let Some(frame) = self.native.as_ref() {
            return Some(frame.render(window));
        }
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
