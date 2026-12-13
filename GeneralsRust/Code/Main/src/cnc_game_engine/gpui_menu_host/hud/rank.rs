//! W3DControlBar.cpp::W3DCommandBarGenExpDraw. The foreground grille
//! remains a separate WND sibling, above this control in the draw order.
use super::*;

#[derive(PartialEq)]
pub(super) struct Meter {
    pub(super) id: i32,
    bounds: Rect,
    fill: Option<Fill>,
}

#[derive(PartialEq)]
struct Fill {
    top: Artwork,
    center: Artwork,
    bottom: Artwork,
    start: i32,
    end: i32,
}

impl Meter {
    pub(super) fn read(
        win: &GameWindow,
        percent: i32,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) -> Option<Self> {
        let bounds = Rect::from_window(win);
        if bounds.2 <= 0
            || bounds.3 <= 0
            || win.get_status().contains(WindowStatus::SEE_THRU)
            || win.instance_data().video_buffer.is_some()
            || !win.children().is_empty()
        {
            return None;
        }
        // At promotion (or defeat) own an empty draw, so an old player
        // sample from the standalone callback cannot resurrect the bar.
        let fill = if percent <= 0 {
            None
        } else {
            let top = resolve("GenExpBarTop1")?;
            let bottom = resolve("GenExpBarBottom1")?;
            let center = resolve("GenExpBar1")?;
            let range = bounds.3 * percent.min(100) / 100;
            let top_height = top.size(0).height.0;
            let end = bounds.3 - bottom.size(0).height.0;
            let start = bounds.3 - range - top_height;
            Some(Fill {
                top,
                center,
                bottom,
                start: if start >= end {
                    end - top_height
                } else {
                    start
                },
                end,
            })
        };
        Some(Self {
            id: win.get_id(),
            bounds,
            fill,
        })
    }

    pub(super) fn paint(&self, layer: Div, sx: f32, sy: f32) -> Div {
        let Some(fill) = &self.fill else { return layer };
        let width = self.bounds.2 as f32 * sx;
        let piece = |image: &Artwork, y: i32| {
            let height = image.size(0).height.0.max(1) as f32 * sy;
            img(image.clone())
                .absolute()
                .left_0()
                .top(px(y as f32 * sy))
                .w_full()
                .h(px(height))
                .aspect_ratio(width / height)
                .object_fit(ObjectFit::Fill)
        };
        // The last tile is clipped, never rescaled. Both caps are drawn over
        // the strip, preserving the retail two-pixel stripe cadence.
        let length = fill.end - fill.start;
        let step = fill.center.size(0).height.0.max(1) as usize;
        layer.child(
            self.bounds
                .layer(sx, sy)
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(fill.start as f32 * sy))
                        .w_full()
                        .h(px(length as f32 * sy))
                        .overflow_hidden()
                        .children((0..length).step_by(step).map(|y| piece(&fill.center, y))),
                )
                .child(piece(&fill.bottom, fill.end))
                .child(piece(&fill.top, fill.start)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artwork(name: &str) -> Option<Artwork> {
        let height = match name {
            "GenExpBar1" => 2,
            "GenExpBarTop1" | "GenExpBarBottom1" => 3,
            _ => return None,
        };
        Some(gpui_image(image::DynamicImage::new_rgba8(7, height)))
    }

    fn meter() -> GameWindow {
        let mut win = GameWindow::new();
        win.set_name("ControlBar.wnd:GeneralsExp");
        win.set_status(WindowStatus::ENABLED);
        win.set_id(92);
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            win.set_size(13, 87, effects).unwrap();
        });
        win
    }

    #[test]
    fn rank_meter_tracks_retail_caps_integer_progress_and_promotion_reset() {
        let win = meter();
        for (percent, start) in [(1, 81), (50, 41), (100, -3), (115, -3)] {
            let mut hud = Hud {
                rank_progress: Some(percent),
                ..Hud::default()
            };
            hud.visit(&win, &str::to_owned, &mut artwork);
            assert_eq!(hud.delegated, [92]);
            let fill = hud.rank_meter.unwrap().fill.unwrap();
            assert_eq!((fill.start, fill.end), (start, 84));
        }
        let mut hud = Hud {
            rank_progress: Some(0),
            ..Hud::default()
        };
        hud.visit(&win, &str::to_owned, &mut |_| {
            panic!("empty meter needs no art")
        });
        assert_eq!(hud.delegated, [92]);
        assert!(hud.rank_meter.unwrap().fill.is_none());
    }

    #[test]
    fn rank_meter_keeps_wnd_until_the_match_sample_and_all_images_are_ready() {
        let mut win = meter();
        let mut hud = Hud::default();
        hud.visit(&win, &str::to_owned, &mut artwork);
        assert!(hud.delegated.is_empty());
        hud.rank_progress = Some(35);
        hud.visit(&win, &str::to_owned, &mut |name| {
            if name == "GenExpBar1" {
                None
            } else {
                artwork(name)
            }
        });
        assert!(hud.delegated.is_empty());
        win.set_status(WindowStatus::SEE_THRU);
        hud.visit(&win, &str::to_owned, &mut artwork);
        assert!(hud.delegated.is_empty());
    }
}
