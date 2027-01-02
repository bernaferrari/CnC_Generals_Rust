//! The loading movie: the Challenge portrait streams, VS animation and timed
//! captions as the load screen last showed them.
use super::MenuProjection;
use crate::cnc_game_engine::shell::saved_load_screen::loading_layout;
use game_client::gui::load_screen::{LoadScreenKind, MissionMovieFrame};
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

#[derive(Default)]
pub(in crate::cnc_game_engine) struct LoadingVideo {
    shown: Option<(LoadScreenKind, NativeMovie)>,
    retired: Vec<Arc<RenderImage>>,
    changed: bool,
}

impl LoadingVideo {
    pub(in crate::cnc_game_engine) fn capture(
        &mut self,
        kind: Option<LoadScreenKind>,
        frame: Option<MissionMovieFrame>,
    ) {
        self.retire();
        self.shown = kind.zip(frame).map(|(kind, frame)| {
            let images = frame.layers.map(|layer| {
                let (w, h, data) = layer?;
                let image = image::RgbaImage::from_raw(w, h, data)?;
                Some(super::hud::gpui_image(image::DynamicImage::ImageRgba8(image)))
            });
            (kind, NativeMovie { labels: frame.labels, images })
        });
        self.changed = true;
    }

    fn retire(&mut self) {
        if let Some((_, frame)) = self.shown.take() {
            self.retired.extend(frame.images.into_iter().flatten());
            self.changed = true;
        }
    }

    /// A frame stays until the next one. A dialog, another mission or closing
    /// the menu releases it at once.
    fn keep_for(&mut self, layout: Option<&str>) {
        if self.shown.as_ref().is_some_and(|(kind, _)| {
            !layout.is_some_and(|layout| layout.eq_ignore_ascii_case(loading_layout(*kind)))
        }) {
            self.retire();
        }
    }

    pub(in crate::cnc_game_engine) fn finish(
        &mut self,
        window: &mut Window,
        projection: &MenuProjection,
    ) -> bool {
        self.keep_for(match projection {
            MenuProjection::Active(screen) => Some(&screen.layout),
            _ => None,
        });
        for image in self.retired.drain(..) {
            let _ = window.drop_image(image);
        }
        std::mem::take(&mut self.changed)
    }

    pub(in crate::cnc_game_engine) fn render(&self, window: &Window) -> Option<Div> {
        Some(self.shown.as_ref()?.1.render(window))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoder_waits_retain_frames_but_dialogs_and_layout_changes_clear_them() {
        let mut video = LoadingVideo::default();
        for next in [None, Some("messagebox.wnd"), Some("singleplayerloadscreen.wnd")] {
            let frame = MissionMovieFrame {
                layers: [Some((1, 1, vec![0; 4])), None, None, None],
                labels: Default::default(),
            };
            video.capture(Some(LoadScreenKind::Challenge), Some(frame));
            video.keep_for(Some("challengeloadscreen.wnd"));
            assert!(video.shown.is_some());
            video.keep_for(next);
            assert!(video.shown.is_none());
        }
        assert_eq!(video.retired.len(), 3);
    }
}
