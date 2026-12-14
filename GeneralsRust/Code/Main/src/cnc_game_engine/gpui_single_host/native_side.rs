//! One logical-pixel layout for both docks. Only the anchor changes sides,
//! so the command keys, artwork and reading order stay the same.
use super::*;
use crate::game_logic::KindOf;
use crate::presentation_frame::{PresentationFrame, RenderableObject};
use gpui::FontWeight;

#[derive(Clone, Copy)]
pub(super) struct SideHud {
    pub(super) left: bool,
    pub(super) x: f32,
    pub(super) width: f32,
    pub(super) screen_h: f32,
    pub(super) cash_y: f32,
    pub(super) cash_h: f32,
    pub(super) power_h: f32,
    pub(super) actions_h: f32,
    pub(super) detail_h: f32,
    pub(super) grid_h: f32,
}

impl SideHud {
    fn layout(screen_w: f32, screen_h: f32, width: f32, left: bool) -> Self {
        let scale = (width / 215.).clamp(0.9, 1.8).min(screen_h / 455.);
        let cash_h = (38. * scale).round();
        let power_h = (24. * scale).round();
        let actions_h = (34. * scale).round();
        let free = screen_h - cash_h - power_h - actions_h;
        let grid_h = (width * 0.96).min(free * 0.45).round();
        let radar_h = width.min(free - grid_h - (108. * scale).round()).max(0.);
        let detail_h = (free - grid_h - radar_h).min((width * 0.68).round());
        Self {
            left,
            x: if left { 0. } else { screen_w - width },
            width,
            screen_h,
            cash_y: radar_h,
            cash_h,
            power_h,
            actions_h,
            detail_h,
            grid_h,
        }
    }

    pub(super) fn grid_y(self) -> f32 {
        self.cash_y + self.cash_h + self.power_h + self.actions_h
    }

    pub(super) fn deck_end(self) -> f32 {
        self.grid_y() + self.grid_h
    }

    pub(super) fn radar(self) -> [f32; 4] {
        [self.x + 9., 9., self.width - 18., self.cash_y - 18.]
    }

    pub(super) fn command(self, slot: usize) -> [f32; 4] {
        // Preserve the top/bottom pairs of the retail seven-column palette.
        let col = (slot / 2) % 4;
        let row = (slot / 8) * 2 + slot % 2;
        let w = (self.width - 8.) / 4.;
        let h = (self.grid_h - 8.) / 4.;
        [
            6. + col as f32 * w,
            6. + row as f32 * h,
            (w - 4.).max(1.),
            (h - 4.).max(1.),
        ]
    }
}

// One category per unit. Workers and aircraft often carry a second
// infantry or vehicle flag, but a quick selection must never pick them twice.
fn quick_category(kinds: &[KindOf]) -> Option<usize> {
    if kinds.contains(&KindOf::Worker) || kinds.contains(&KindOf::Dozer) {
        Some(0)
    } else if kinds.contains(&KindOf::Aircraft) {
        Some(3)
    } else if kinds.contains(&KindOf::Infantry) {
        Some(1)
    } else if kinds.contains(&KindOf::Vehicle) {
        Some(2)
    } else {
        None
    }
}

fn quick_candidates(frame: &PresentationFrame) -> impl Iterator<Item = (usize, &RenderableObject)> {
    frame.objects.iter().filter_map(|o| {
        if o.is_structure
            || o.sold
            || o.destroyed
            || o.health_current <= 0.
            || !frame.is_owned_by_local(o)
            || !crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
        {
            return None;
        }
        Some((quick_category(&o.kind_of)?, o))
    })
}

impl SideHud {
    pub(super) fn quick_selection(
        self,
        frame: &PresentationFrame,
        epoch: u64,
        cx: &mut Context<GeneralsGpuiHostView>,
    ) -> gpui::AnyElement {
        let mut counts = [0usize; 4];
        for (category, _) in quick_candidates(frame) {
            counts[category] += 1;
        }
        let font = (self.width / 18.).clamp(11., 20.);
        let labels = ["Builders", "Infantry", "Vehicles", "Aircraft"];
        let cell = |index: usize| {
            let enabled = counts[index] > 0;
            div()
                .id(("hud-quick-select", index))
                .flex_1()
                .h_full()
                .rounded_sm()
                .border_1()
                .border_color(rgba(if enabled { 0x375978ff } else { 0x1f354bff }))
                .bg(rgba(if enabled { 0x122b44ff } else { 0x0b1b2cff }))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(font + 4.))
                        .text_color(rgba(if enabled { 0xffd58aff } else { 0x8097acff }))
                        .child(counts[index].to_string()),
                )
                .child(
                    div()
                        .text_size(px(font))
                        .text_color(rgba(if enabled { 0xd8e6f6ff } else { 0x8ca1b6ff }))
                        .child(labels[index]),
                )
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .hover(|d| d.bg(rgba(0x21425eff)).border_color(rgba(0x96c0dcff)))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let Some(e) = view.engine.as_mut() else {
                                return;
                            };
                            if e.host_direct_visual_world_epoch != epoch
                                || !e.native_bar_visible()
                                || !e.side_hud()
                                || !e.modern_production_enabled()
                                || !e.host_effective_input_enabled()
                            {
                                return;
                            }
                            let Some(frame) = e
                                .last_presentation_frame
                                .as_ref()
                                .filter(|frame| frame.local_is_alive && frame.selected.is_empty())
                            else {
                                return;
                            };
                            let ids: Vec<_> = quick_candidates(frame)
                                .filter_map(|(category, o)| (category == index).then_some(o.id))
                                .collect();
                            if !ids.is_empty() {
                                e.host_set_selection(frame.local_player_id, ids);
                                cx.notify();
                            }
                        }))
                })
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .size_full()
            .p(px(8.))
            .child(
                div()
                    .text_size(px(font))
                    .line_height(px(font + 4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xb3c9deff))
                    .child("Quick selection"),
            )
            .child(div().flex().flex_1().gap_1().child(cell(0)).child(cell(1)))
            .child(div().flex().flex_1().gap_1().child(cell(2)).child(cell(3)))
            .into_any_element()
    }
}

impl CnCGameEngine {
    pub(super) fn side_layout(&self, window: &Window) -> Option<SideHud> {
        if !self.side_hud() {
            return None;
        }
        let size = window.viewport_size();
        let w = f32::from(size.width);
        let h = f32::from(size.height);
        let mut side = SideHud::layout(
            w,
            h,
            self.control_bar.native_side_width(w, h),
            self.left_hud(),
        );
        if self
            .last_presentation_frame
            .as_ref()
            .is_some_and(|frame| frame.local_power_consumed == 0 && frame.local_power_produced == 0)
        {
            // Omit the gauge when there is no grid.
            side.power_h = 0.;
        }
        Some(side)
    }

    pub(in crate::cnc_game_engine) fn native_radar_rect(&self, window: &Window) -> [f32; 4] {
        if let Some(side) = self.side_layout(window) {
            return side.radar();
        }
        let width = f32::from(window.viewport_size().width);
        let height = self.control_bar.native_panel_height(width);
        [
            0.,
            f32::from(window.viewport_size().height) - height,
            (width * 0.23).round(),
            height,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::gui::control_bar::ControlBar;

    #[test]
    fn side_hud_leaves_an_open_strip_across_both_rails() {
        for scale in [1., 2.] {
            let side = SideHud::layout(1280., 800., 204., false);
            let image = housing_pixels(side, scale);
            let top = (side.deck_end() * scale) as u32;
            let bottom = ((side.screen_h - side.detail_h) * scale) as u32;
            assert!(bottom > top + 40);
            for x in 0..image.width() {
                assert_eq!(image.get_pixel(x, top - 1)[3], 255);
                assert_eq!(image.get_pixel(x, bottom)[3], 255);
                for y in top..bottom {
                    assert_eq!(image.get_pixel(x, y)[3], 0);
                }
            }
        }
    }

    #[test]
    fn side_hud_quick_selection_keeps_workers_and_aircraft_distinct() {
        assert_eq!(quick_category(&[KindOf::Infantry, KindOf::Worker]), Some(0));
        assert_eq!(quick_category(&[KindOf::Vehicle, KindOf::Dozer]), Some(0));
        assert_eq!(
            quick_category(&[KindOf::Vehicle, KindOf::Aircraft]),
            Some(3)
        );
        assert_eq!(quick_category(&[KindOf::Vehicle]), Some(2));
        assert_eq!(quick_category(&[KindOf::Infantry]), Some(1));
        assert_eq!(quick_category(&[]), None);
    }

    #[test]
    fn side_hud_mirrors_radar_and_keeps_every_order_inside_the_palette() {
        crate::game_logic::ensure_world_ambient();
        let bar = ControlBar::new();
        for (w, h) in [
            (640., 480.),
            (960., 540.),
            (1280., 720.),
            (1920., 1080.),
            (3840., 2160.),
            (900., 1440.),
        ] {
            let width = bar.native_side_width(w, h);
            assert!(width <= w * 0.32 + 0.5);
            for left in [true, false] {
                let side = SideHud::layout(w, h, width, left);
                let [x, y, rw, rh] = side.radar();
                assert!(rh > 80. && x >= 0. && x + rw <= w && y + rh < side.cash_y);
                assert_eq!(if left { x } else { w - x - rw }, 9.);
                assert_eq!(
                    side.grid_y(),
                    side.cash_y + side.cash_h + side.power_h + side.actions_h
                );
                assert!(side.detail_h - 12. >= 83.);
                assert!(side.grid_y() + side.grid_h <= h - side.detail_h);
                for slot in 0..16 {
                    let [x, y, cw, ch] = side.command(slot);
                    assert!(cw >= 32. && ch >= 30. && x >= 5. && x + cw <= width - 5.);
                    assert!(y >= 5. && y + ch <= side.grid_h - 5.);
                    for other in 0..slot {
                        let [ox, oy, ow, oh] = side.command(other);
                        assert!(x + cw <= ox || ox + ow <= x || y + ch <= oy || oy + oh <= y);
                    }
                }
            }
        }
    }
}

/// BGRA brushed steel backing shared by the three native instrument bays.
/// The image is regenerated on a size or DPI change, never on a logic tick.
#[derive(Default)]
pub(super) struct Housing {
    image: Option<([u32; 7], Arc<gpui::RenderImage>)>,
}

impl Housing {
    pub(super) fn backing(
        &mut self,
        side: SideHud,
        window: &mut Window,
    ) -> impl IntoElement + use<> {
        let scale = window.scale_factor();
        let dimensions = [
            side.width,
            side.screen_h,
            side.cash_y,
            side.grid_y(),
            side.grid_h,
            side.detail_h,
            scale,
        ];
        let key = dimensions.map(f32::to_bits);
        if self.image.as_ref().is_none_or(|(old, _)| *old != key) {
            if let Some((_, old)) = self.image.take() {
                let _ = window.drop_image(old);
            }
            let pixels = housing_pixels(side, scale);
            self.image = Some((
                key,
                Arc::new(gpui::RenderImage::new([image::Frame::new(pixels)])),
            ));
        }
        gpui::img(self.image.as_ref().unwrap().1.clone())
            .absolute()
            .inset_0()
            .size_full()
            .object_fit(gpui::ObjectFit::Fill)
    }
}

fn housing_pixels(s: SideHud, scale: f32) -> image::RgbaImage {
    let w = (s.width * scale).round() as u32;
    let h = (s.screen_h * scale).round() as u32;
    let top = 0.;
    let bottom = s.cash_y;
    let deck = s.grid_y();
    let seam = s.deck_end();
    let foot = s.screen_h - s.detail_h;
    image::RgbaImage::from_fn(w, h, |i, j| {
        let x = (i as f32 + 0.5) / scale;
        let y = (j as f32 + 0.5) / scale;
        if y >= seam && y < foot {
            return image::Rgba([0; 4]);
        }
        let edge = x.min(s.width - x);
        let mut noise = (i / 6).wrapping_mul(0x27d4eb2d) ^ j.wrapping_mul(0x9e3779b9);
        noise ^= noise >> 16;
        let grain = ((noise & 255) as f32 - 128.) * 0.055;
        let steel = |v: f32| {
            let v = (v + grain).clamp(0., 244.);
            image::Rgba([
                (v * 1.02 + 12.) as u8,
                (v * 0.96 + 5.) as u8,
                (v * 0.86) as u8,
                255,
            ])
        };
        // Machined outside rail, reflected highlights interrupted at each joint.
        let joint = (y - bottom + 3.)
            .abs()
            .min((y - deck - 2.).abs())
            .min((y - top - 1.).abs());
        let bevel = edge
            .min(y)
            .min(s.screen_h - y)
            .min((seam - y).abs())
            .min((foot - y).abs());
        if bevel < 5.5 {
            let v = [5., 72., 171., 106., 66., 35., 48., 80., 44., 15., 4.][(bevel * 2.) as usize];
            let light = 0.84 + 0.16 * (y * 0.049).cos();
            return steel(if joint < 0.7 { 6. } else { v * light });
        }
        // Chamfered radar collar and recessed gasket.
        let d = edge.min(y - top).min(bottom - y);
        if d >= 0. && d < 10. {
            let corner = edge + (y - top).min(bottom - y);
            if corner < 13. {
                return steel(if corner < 12. { 41. } else { 146. });
            }
            if d < 3. {
                return steel([34., 152., 112.][d as usize]);
            }
            if d < 6. {
                return steel([64., 40., 12.][(d - 3.) as usize]);
            }
            if d < 7.5 {
                return image::Rgba([185, 150, 61, 255]);
            }
            return steel(9.);
        }
        if y > top + 12. && y < bottom - 12. && edge < 10. {
            return steel(28.);
        }
        if y >= foot {
            return steel(if y < foot + 2. {
                156.
            } else {
                49. + 23. * (y * 0.043).cos()
            });
        }
        if y > deck {
            // Inset perforated tray visible between the command sockets.
            let dot = (i % 6, j % 6);
            return steel(match dot {
                (1..=3, 1..=3) => 3.,
                (1..=3, 4) => 29.,
                _ => 15.,
            });
        }
        steel(39. + 14. * (y * 0.17).cos())
    })
}
