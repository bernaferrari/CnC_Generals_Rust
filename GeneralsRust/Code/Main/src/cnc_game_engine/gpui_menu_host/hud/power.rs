//! W3DControlBar.cpp::W3DPowerDraw. WND still owns the tooltip and input.
use super::*;
use game_client::gui::window_draw_context::ReceivingPowerObservation as Power;

#[derive(PartialEq)]
pub(super) struct Meter {
    pub(super) id: i32,
    bounds: Rect,
    gauge: Option<Gauge>,
}

#[derive(PartialEq)]
struct Gauge {
    point: Artwork,
    slider: Artwork,
    filled: i32,
    slider_x: i32,
}

fn point_name(power: Power) -> &'static str {
    if power.consumption > power.production {
        "PowerPointR"
    } else if power.consumption > power.production.saturating_sub(power.rules.yellow_range) {
        "PowerPointY"
    } else {
        "PowerPointG"
    }
}

fn ranges(power: Power, width: i32) -> (i32, i32) {
    let base = (power.rules.base.max(2) as f32).log10();
    let pixels = width as f32 / power.rules.intervals.max(1.);
    // The C++ assignment to Int truncates both logarithmic positions.
    let position = |value: f32| ((value.max(1.).log10() / base * pixels) as i32).min(width);
    let used = if power.consumption == 1 {
        1.5
    } else {
        power.consumption as f32
    };
    (position(power.production as f32), position(used))
}

impl Meter {
    pub(super) fn read(
        win: &GameWindow,
        power: Power,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) -> Option<Self> {
        let bounds = Rect::from_window(win);
        let width = bounds.2;
        if width <= 0
            || bounds.3 <= 0
            || win.get_status().contains(WindowStatus::SEE_THRU)
            || win.instance_data().video_buffer.is_some()
            || !win.children().is_empty()
        {
            return None;
        }
        let (filled, needle) = ranges(power, width);
        let gauge = if filled == 0 && needle == 0 {
            None
        } else {
            // These live on different atlas pages. Until both have decoded
            // keep the whole WND callback, including its consumption marker.
            let point = resolve(point_name(power))?;
            let slider = resolve("PowerBarSlider")?;
            let slider_width = slider.size(0).width.0;
            let slider_x = (needle - slider_width / 2).clamp(0, (width - slider_width).max(0));
            let step = point.size(0).width.0.max(1);
            // Retail draws whole points plus one final point clipped to the
            // window's right edge. A disabled plant has no production fill.
            let filled = if filled > 0 {
                (filled - filled % step + step).min(width)
            } else {
                0
            };
            Some(Gauge {
                point,
                slider,
                filled,
                slider_x,
            })
        };
        Some(Self {
            id: win.get_id(),
            bounds,
            gauge,
        })
    }

    pub(super) fn paint(&self, layer: Div, sx: f32, sy: f32) -> Div {
        let Some(gauge) = &self.gauge else {
            return layer;
        };
        let tile = gauge.point.size(0).width.0.max(1);
        let tile_width = tile as f32 * sx;
        let slider = gauge.slider.size(0);
        let slider_width = slider.width.0 as f32 * sx;
        let slider_height = slider.height.0 as f32 * sy;
        let height = self.bounds.3 as f32 * sy;
        layer.child(
            self.bounds
                .layer(sx, sy)
                .when(gauge.filled > 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .h_full()
                            .w(px(gauge.filled as f32 * sx))
                            .overflow_hidden()
                            .children((0..gauge.filled).step_by(tile as usize).map(|x| {
                                img(gauge.point.clone())
                                    .absolute()
                                    .top_0()
                                    .left(px(x as f32 * sx))
                                    .w(px(tile_width))
                                    .h_full()
                                    .aspect_ratio(tile_width / height)
                                    .object_fit(ObjectFit::Fill)
                            })),
                    )
                })
                .child(
                    img(gauge.slider.clone())
                        .absolute()
                        .bottom_0()
                        .left(px(gauge.slider_x as f32 * sx))
                        .w(px(slider_width))
                        .h(px(slider_height))
                        .aspect_ratio(slider_width / slider_height)
                        .object_fit(ObjectFit::Fill),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::ini_game_data::PowerBarRules;

    fn sample(production: i32, consumption: i32) -> Power {
        Power {
            production,
            consumption,
            rules: PowerBarRules {
                base: 2,
                intervals: 8.,
                yellow_range: 5,
            },
        }
    }

    fn window() -> GameWindow {
        let mut win = GameWindow::new();
        win.set_name("ControlBar.wnd:PowerWindow");
        win.set_status(WindowStatus::ENABLED);
        win.set_id(95);
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            win.set_size(283, 7, effects).unwrap();
        });
        win
    }

    fn artwork(name: &str) -> Option<Artwork> {
        let width = match name {
            "PowerPointG" | "PowerPointY" | "PowerPointR" => 6,
            "PowerBarSlider" => 11,
            _ => return None,
        };
        Some(gpui_image(image::DynamicImage::new_rgba8(width, 6)))
    }

    #[test]
    fn power_meter_uses_world_thresholds_and_logarithmic_positions() {
        for (used, expected) in [
            (1, "PowerPointG"),
            (2, "PowerPointY"),
            (6, "PowerPointY"),
            (7, "PowerPointR"),
        ] {
            assert_eq!(point_name(sample(6, used)), expected);
        }
        let mut custom = sample(6, 2);
        custom.rules.yellow_range = 4;
        assert_eq!(point_name(custom), "PowerPointG");
        assert_eq!(ranges(sample(2, 1), 283), (35, 20));
        assert_eq!(ranges(sample(2, 1), 566), (70, 41));
        custom.rules.base = 10;
        custom.rules.intervals = 2.;
        custom.production = 10;
        assert_eq!(ranges(custom, 283).0, 141);
    }

    #[test]
    fn power_meter_projects_full_points_and_keeps_the_needle_inside_the_bar() {
        let win = window();
        for (produced, used, filled, x) in [(2, 0, 36, 0), (0, 1, 0, 15), (512, 512, 283, 272)] {
            let mut hud = Hud {
                power_sample: Some(sample(produced, used)),
                ..Hud::default()
            };
            hud.visit(&win, &str::to_owned, &mut artwork);
            assert_eq!(hud.delegated, [95]);
            let gauge = hud.power_meter.unwrap().gauge.unwrap();
            assert_eq!((gauge.filled, gauge.slider_x), (filled, x));
        }
        let empty = Meter::read(&win, sample(0, 0), &mut |_| panic!("GLA has no meter")).unwrap();
        assert!(empty.gauge.is_none());
    }

    #[test]
    fn power_meter_keeps_wnd_when_either_atlas_page_is_missing() {
        let mut win = window();
        let mut hud = Hud::default();
        hud.visit(&win, &str::to_owned, &mut artwork);
        assert!(hud.delegated.is_empty());
        hud.power_sample = Some(sample(8, 2));
        for missing in ["PowerPointG", "PowerBarSlider"] {
            hud.visit(&win, &str::to_owned, &mut |name| {
                if name == missing { None } else { artwork(name) }
            });
            assert!(hud.delegated.is_empty());
        }
        win.set_status(WindowStatus::SEE_THRU);
        hud.visit(&win, &str::to_owned, &mut artwork);
        assert!(hud.delegated.is_empty());
    }
}
