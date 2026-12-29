//! One logical-pixel layout for both docks. Only the anchor changes sides,
//! so the command keys, artwork and reading order stay the same.
use super::*;
use crate::game_logic::{KindOf, Team};
use crate::presentation_frame::{PresentationFrame, RenderableObject};
use gpui::FontWeight;

// Keep health, power, income and warning colors independent of the console.
#[derive(Clone, Copy)]
pub(super) struct Console {
    pub(super) panel: u32,
    pub(super) recess: u32,
    pub(super) key: u32,
    pub(super) rim: u32,
    pub(super) light: u32,
    pub(super) reflection: u32,
}

impl Console {
    pub(super) fn for_team(team: Team) -> Self {
        match team {
            Team::China => Self {
                panel: 0x371b1aff,
                recess: 0x1d100fff,
                key: 0x642923ff,
                rim: 0xad7350ff,
                light: 0xffdfa1ff,
                reflection: 0x98463aff,
            },
            Team::GLA => Self {
                panel: 0x202b1cff,
                recess: 0x10180fff,
                key: 0x354f2fff,
                rim: 0x849360ff,
                light: 0xd0f6a4ff,
                reflection: 0x547344ff,
            },
            Team::USA | Team::Neutral => Self {
                panel: 0x102438ff,
                recess: 0x091727ff,
                key: 0x1a394fff,
                rim: 0x638da2ff,
                light: 0xb5ecffff,
                reflection: 0x286381ff,
            },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Deck {
    Commands,
    QuickSelection,
    Empty,
}

#[derive(Clone, Copy)]
pub(super) struct SideHud {
    pub(super) left: bool,
    pub(super) x: f32,
    pub(super) width: f32,
    pub(super) screen_h: f32,
    pub(super) cash_y: f32,
    pub(super) cash_h: f32,
    pub(super) power_w: f32,
    pub(super) actions_h: f32,
    pub(super) detail_h: f32,
    pub(super) grid_h: f32,
    team: Team,
    deck: Deck,
    pub(super) portrait_w: f32,
}

impl SideHud {
    fn layout(screen_w: f32, screen_h: f32, width: f32, left: bool) -> Self {
        let scale = (width / 215.).clamp(0.9, 1.8).min(screen_h / 455.);
        let cash_h = (38. * scale).round();
        let power_w = (18. * scale).round();
        let actions_h = (26. * scale).round() + 6.;
        let free = screen_h - cash_h - actions_h;
        let grid_h = (width * 0.96).min(free * 0.45).round();
        let radar_h = (width - power_w)
            .min(free - grid_h - (108. * scale).round())
            .max(0.);
        let detail_h = (free - grid_h - radar_h).min((width * 0.68).round());
        Self {
            left,
            x: if left { 0. } else { screen_w - width },
            width,
            screen_h,
            cash_y: radar_h,
            cash_h,
            power_w,
            actions_h,
            detail_h,
            grid_h,
            team: Team::Neutral,
            deck: Deck::Commands,
            portrait_w: width,
        }
    }

    pub(super) fn grid_y(self) -> f32 {
        self.cash_y + self.cash_h + self.actions_h
    }

    pub(super) fn action_h(self) -> f32 {
        self.actions_h - 6.
    }

    pub(super) fn shows_quick_selection(self) -> bool {
        self.deck == Deck::QuickSelection
    }

    pub(super) fn visible_grid_h(self) -> f32 {
        match self.deck {
            Deck::Commands => self.grid_h,
            Deck::QuickSelection => (self.width * 0.36).clamp(58., 100.).round(),
            Deck::Empty => 6.,
        }
    }

    pub(super) fn deck_end(self) -> f32 {
        self.grid_y() + self.visible_grid_h()
    }

    pub(super) fn covers_deck(self, position: gpui::Point<gpui::Pixels>) -> bool {
        (self.x..self.x + self.width).contains(&f32::from(position.x))
            && (self.grid_y()..self.deck_end()).contains(&f32::from(position.y))
    }

    pub(super) fn radar(self) -> [f32; 4] {
        [
            self.x + 9. + if self.left { 0. } else { self.power_w },
            9.,
            self.width - 18. - self.power_w,
            self.cash_y - 18.,
        ]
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
            || o.construction.sold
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
        let console = Console::for_team(self.team);
        let labels = ["Builders", "Infantry", "Vehicles", "Aircraft"];
        let icons = [
            "icons/hard-hat.svg",
            "icons/user.svg",
            "icons/truck.svg",
            "icons/plane.svg",
        ];
        let cell = |index: usize| {
            let enabled = counts[index] > 0;
            div()
                .id(("hud-quick-select", index))
                .flex_1()
                .h_full()
                .rounded(px(3.))
                .border_1()
                .border_color(rgba(if enabled { console.rim } else { 0x273945ff }))
                .bg(rgba(if enabled { console.key } else { 0x08141eff }))
                .text_color(rgba(if enabled { console.light } else { 0x546d7cff }))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(2.))
                .child(
                    gpui_kit::component::Icon::default()
                        .path(icons[index])
                        .size(px(font + 3.)),
                )
                .when(enabled, |d| {
                    d.child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(font))
                            .text_color(rgba(0xffd58aff))
                            .child(counts[index].to_string()),
                    )
                })
                .tooltip(move |_, cx| {
                    cx.new(|_| {
                        super::native_commands::HudTip::new(
                            labels[index].into(),
                            format!("{} available", counts[index]),
                            "",
                        )
                    })
                    .into()
                })
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .hover(move |d| {
                            d.bg(rgba(console.reflection))
                                .border_color(rgba(console.light))
                        })
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let Some(e) = view.engine.as_mut() else {
                                return;
                            };
                            if e.render.host_direct_visual_world_epoch != epoch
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
                                .filter(|frame| frame.local.is_alive && frame.selected.is_empty())
                            else {
                                return;
                            };
                            let ids: Vec<_> = quick_candidates(frame)
                                .filter_map(|(category, o)| (category == index).then_some(o.id))
                                .collect();
                            if !ids.is_empty() {
                                e.host_set_selection(frame.local.player_id, ids);
                                cx.notify();
                            }
                        }))
                })
        };
        let progress = frame.local_rank_progress_percent().clamp(0, 100);
        div()
            .flex()
            .flex_col()
            .size_full()
            .px(px(7.))
            .pb(px(6.))
            .gap(px(3.))
            .child(div().flex().flex_1().gap(px(3.)).children((0..4).map(cell)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(px(font))
                    .line_height(px(font + 3.))
                    .text_color(rgba(0xffd28aff))
                    .child(
                        gpui_kit::component::Icon::default()
                            .path("icons/chevrons-up.svg")
                            .size(px(font + 2.)),
                    )
                    .child(frame.local.rank_level.to_string())
                    .child(
                        div()
                            .flex_1()
                            .child(super::native_bar::meter(progress as f32 / 100., 0xffc562ff)),
                    ),
            )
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
            self.control.control_bar.native_side_width(w, h),
            self.left_hud(),
        );
        if self.last_presentation_frame.as_ref().is_some_and(|frame| {
            frame.local_team() == crate::game_logic::Team::GLA
                && frame.local.power_consumed == 0
                && frame.local.power_produced == 0
        }) {
            // Omit the gauge when there is no grid.
            side.cash_y += side
                .power_w
                .min((h - side.deck_end() - side.detail_h).max(0.));
            side.power_w = 0.;
        }
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            side.team = frame.local_team();
            if frame.selected.is_empty() {
                if self.control.control_bar.get_context().available_commands.is_empty() {
                    side.deck = if self.modern_production_enabled() && frame.local.is_alive {
                        Deck::QuickSelection
                    } else {
                        Deck::Empty
                    };
                }
                side.portrait_w = 0.;
            } else if frame.selected.len() == 1
                && self.presentation_ro(frame.selected[0]).is_some_and(|o| {
                    !frame.is_owned_by_local(o)
                        || (o.production.queue.is_empty() && o.construction.dozer_build_target.is_none())
                })
            {
                side.portrait_w = (side.width * 0.82).max(144.).min(side.width).round();
            }
        }
        Some(side)
    }

    pub(in crate::cnc_game_engine) fn native_radar_rect(&self, window: &Window) -> [f32; 4] {
        if let Some(side) = self.side_layout(window) {
            return side.radar();
        }
        let width = f32::from(window.viewport_size().width);
        let height = self.control.control_bar.native_panel_height(width);
        let [x, y, w, h] = super::native_dock::Dock::new(width, height).radar();
        [x, f32::from(window.viewport_size().height) - height + y, w, h]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::gui::control_bar::ControlBar;

    #[test]
    fn faction_rails_have_distinct_finishes_without_moving_the_radar() {
        for scale in [1., 2.] {
            let base = SideHud::layout(1280., 800., 204., false);
            let finishes = [Team::USA, Team::China, Team::GLA].map(|team| {
                let side = SideHud { team, ..base };
                let image = housing_pixels(side, scale);
                assert_eq!(side.radar(), base.radar());
                assert_eq!(image.width(), (base.width * scale) as u32);
                image.get_pixel(scale as u32, (32. * scale) as u32).0
            });
            let [usa, china, gla] = finishes;
            assert!(usa[2] > usa[0] && china[0] > china[1] && gla[1] > gla[2]);
            assert_ne!(gla, china);
        }
    }

    #[test]
    fn side_hud_leaves_an_open_strip_across_both_rails() {
        for scale in [1., 2.] {
            let side = SideHud::layout(1280., 800., 204., false);
            let image = housing_pixels(side, scale);
            let top = (side.deck_end() * scale) as u32;
            assert_eq!(image.height(), top);
            assert!(side.screen_h - side.detail_h > side.deck_end() + 40.);
            let idle = SideHud {
                deck: Deck::QuickSelection,
                ..side
            };
            assert!(idle.deck_end() < side.deck_end());
            for x in 0..image.width() {
                assert_eq!(image.get_pixel(x, top - 1)[3], 255);
            }
        }
    }

    #[test]
    fn side_hud_fits_one_action_row_at_each_density() {
        for (w, h) in [(640., 480.), (960., 600.), (1280., 800.), (3840., 2160.)] {
            for density in [0.84, 1.] {
                let width = ((h * 0.255_f32).clamp(176., 480.) * density)
                    .max(156.)
                    .round();
                let side = SideHud::layout(w, h, width, false);
                assert!(side.action_h() >= 23.);
                let first = side.cash_y + side.cash_h + 3.;
                assert_eq!(first + side.action_h() + 3., side.grid_y());
                assert!(side.deck_end() + side.detail_h <= h);
                let quick = SideHud {
                    deck: Deck::QuickSelection,
                    ..side
                };
                let empty = SideHud {
                    deck: Deck::Empty,
                    ..side
                };
                assert!(empty.deck_end() < quick.deck_end() && quick.deck_end() < side.deck_end());
                assert_eq!(empty.radar(), side.radar());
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
                assert_eq!(rw + side.power_w + 18., width);
                assert_eq!(side.grid_y(), side.cash_y + side.cash_h + side.actions_h);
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
/// The image is regenerated on a size, DPI or faction change, never on a logic tick.
#[derive(Default)]
pub(super) struct Housing {
    image: Option<(([u32; 5], Team), Arc<gpui::RenderImage>)>,
}

impl Housing {
    pub(super) fn backing(
        &mut self,
        side: SideHud,
        window: &mut Window,
    ) -> impl IntoElement + use<> {
        let scale = window.scale_factor();
        let dimensions = [side.width, side.cash_y, side.grid_y(), side.grid_h, scale];
        let key = (dimensions.map(f32::to_bits), side.team);
        let cached = self
            .image
            .as_ref()
            .filter(|(old, _)| *old == key)
            .map(|(_, image)| image.clone());
        let image = match cached {
            Some(image) => image,
            None => {
                if let Some((_, old)) = self.image.take() {
                    let _ = window.drop_image(old);
                }
                let pixels = housing_pixels(side, scale);
                let image = Arc::new(gpui::RenderImage::new([image::Frame::new(pixels)]));
                self.image = Some((key, image.clone()));
                image
            }
        };
        div()
            .absolute()
            .top_0()
            .w_full()
            .h(px(side.deck_end()))
            .overflow_hidden()
            .border_b_1()
            .border_color(rgba(Console::for_team(side.team).rim))
            .child(
                gpui::img(image)
                    .absolute()
                    .top_0()
                    .w_full()
                    .h(px(side.grid_y() + side.grid_h))
                    .object_fit(gpui::ObjectFit::Fill),
            )
    }
}

fn housing_pixels(s: SideHud, scale: f32) -> image::RgbaImage {
    let w = (s.width * scale).round() as u32;
    let h = ((s.grid_y() + s.grid_h) * scale).round() as u32;
    let top = 0.;
    let bottom = s.cash_y;
    let deck = s.grid_y();
    let seam = deck + s.grid_h;
    // Blue anodized aluminum, red oxide and brass, or worn olive paint.
    let (tint, trim, roughness) = match s.team {
        Team::USA => ([0.74, 0.98, 1.18], [102, 210, 246, 255], 0.032),
        Team::China => ([1.19, 0.69, 0.52], [239, 179, 69, 255], 0.055),
        Team::GLA => ([0.93, 1.02, 0.65], [181, 203, 109, 255], 0.105),
        Team::Neutral => ([1.02, 0.96, 0.86], [185, 150, 61, 255], 0.055),
    };
    image::RgbaImage::from_fn(w, h, |i, j| {
        let x = (i as f32 + 0.5) / scale;
        let y = (j as f32 + 0.5) / scale;
        let edge = x.min(s.width - x);
        let mut noise = (i / 6).wrapping_mul(0x27d4eb2d) ^ j.wrapping_mul(0x9e3779b9);
        noise ^= noise >> 16;
        let grain = ((noise & 255) as f32 - 128.) * roughness;
        let steel = |v: f32| {
            let v = (v + grain).clamp(0., 244.);
            image::Rgba([
                (v * tint[0] + 12.) as u8,
                (v * tint[1] + 5.) as u8,
                (v * tint[2]) as u8,
                255,
            ])
        };
        // Machined outside rail, reflected highlights interrupted at each joint.
        let joint = (y - bottom + 3.)
            .abs()
            .min((y - deck - 2.).abs())
            .min((y - top - 1.).abs());
        let bevel = edge.min(y).min((seam - y).abs());
        if bevel < 5.5 {
            let v = [5., 72., 171., 106., 66., 35., 48., 80., 44., 15., 4.][(bevel * 2.) as usize];
            let light = 0.84 + 0.16 * (y * 0.049).cos();
            return steel(if joint < 0.7 { 6. } else { v * light });
        }
        // Chamfered radar collar and recessed gasket.
        let d = edge.min(y - top).min(bottom - y);
        if (0. ..10.).contains(&d) {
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
                let tick = match s.team {
                    Team::USA => ((x + y) % 16.) < 1.5,
                    Team::China => ((x - y).rem_euclid(10.)) < 3.,
                    Team::GLA => noise % 13 == 0,
                    Team::Neutral => false,
                };
                return if tick { steel(28.) } else { image::Rgba(trim) };
            }
            return steel(9.);
        }
        if y > top + 12. && y < bottom - 12. && edge < 10. {
            return steel(28.);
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
