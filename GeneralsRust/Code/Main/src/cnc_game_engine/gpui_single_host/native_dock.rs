//! The match HUD's ground: up to three sheets of dark smoked glass behind the
//! radar, the command grid and the selection card. A sheet is only there
//! while it has something to say. The rectangles are shared with the live
//! controls, so glass and hit targets always line up.
use super::*;
use crate::game_logic::Team;

/// Height of the header line above the command grid and the selection card.
pub(super) const RAIL_H: f32 = 28.;
/// Room above the sheets for their soft shadow. Not hit-tested.
const HEADROOM: f32 = 14.;
/// Frame between a pod's outline and the screens it carries.
const INSET: f32 = 10.;
/// Battlefield left open between neighbouring pods.
const OPEN: f32 = 18.;
/// Corner radius of a sheet.
const ROUND: f32 = 14.;
/// Corner radius of a command key.
pub(super) const CELL_ROUND: f32 = 6.;
/// Top of every sheet; the radar, the header and the name share this line.
const TOP: f32 = 3. - RAIL_H;
/// Pods anchored to a screen corner run past it so no frame shows there.
const BLEED: f32 = 40.;

/// Three sheets: the square radar with its utility keys in the left corner,
/// the command grid sized exactly to its cells in the middle under a header
/// with groups, money and rank, and the selection card in the right corner.
/// All rectangles are `[x, y, w, h]` with `y` measured from the top of the
/// grid; headers have negative `y`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Dock {
    pub(super) width: f32,
    pub(super) panel_h: f32,
    /// Whether the selection card in the right corner is shown. With
    /// nothing selected its pod and tab fold away, leaving open
    /// battlefield instead of an empty screen. The other screens never
    /// move, so the grid does not jump when a selection changes.
    pub(super) card: bool,
    /// Whether the selection has orders to give. Without them the grid
    /// folds away and its header settles on the screen edge as a slim bar.
    pub(super) orders: bool,
    /// Whether the header has control groups to list. A settled header
    /// without any shrinks to the money and the rank.
    pub(super) groups: bool,
}

impl Dock {
    pub(super) fn new(width: f32, panel_h: f32) -> Self {
        Self {
            width,
            panel_h,
            card: true,
            orders: true,
            groups: true,
        }
    }

    pub(super) fn showing(self, card: bool, orders: bool, groups: bool) -> Self {
        Self {
            card,
            orders,
            groups,
            ..self
        }
    }

    /// How far the header sits below its place above the grid.
    fn settle(self) -> f32 {
        if self.orders {
            0.
        } else {
            self.panel_h - self.margin() - 11.
        }
    }

    /// Gap between the bottom of every screen and the bottom of the window.
    pub(super) fn margin(self) -> f32 {
        (self.width * 0.006).clamp(6., 12.).round()
    }

    fn well_h(self) -> f32 {
        (self.panel_h - INSET - self.margin()).max(1.)
    }

    /// How far the radar corner rises above the other pods, so the map
    /// gets more room than the console height alone would give it.
    fn lift(self) -> f32 {
        -TOP
    }

    pub(super) fn radar(self) -> [f32; 4] {
        let side = self.well_h() + self.lift();
        [INSET, INSET - self.lift(), side, side]
    }

    /// The utility keys beside the radar.
    pub(super) fn utility(self) -> [f32; 4] {
        let [rx, ry, rw, rh] = self.radar();
        let w = (self.well_h() * 0.24).clamp(26., 40.).round();
        [rx + rw + 6., ry, w, rh]
    }

    /// Vertical band inside the header that holds its readouts.
    fn slot_band(self) -> (f32, f32) {
        (TOP + 6. + self.settle(), 24.)
    }

    /// The two things every order spends, side by side in the middle of
    /// the header: money, then power.
    fn stocks(self) -> [[f32; 4]; 2] {
        let [tx, _, tw, _] = self.tabs()[0];
        let (y, h) = self.slot_band();
        let cash = (tw * 0.2).clamp(118., 170.).round();
        let power = (tw * 0.2).clamp(132., 164.).round();
        let x = (tx + (tw - cash - power - 6.) * 0.5).round();
        [[x, y, cash, h], [x + cash + 6., y, power, h]]
    }

    pub(super) fn cash_slot(self) -> [f32; 4] {
        self.stocks()[0]
    }

    pub(super) fn power_slot(self) -> [f32; 4] {
        self.stocks()[1]
    }

    /// The general's rank at the end of the header.
    pub(super) fn rank_slot(self) -> [f32; 4] {
        let [tx, _, tw, _] = self.tabs()[0];
        let (y, h) = self.slot_band();
        [tx + tw - 16. - h, y, h, h]
    }

    /// The selected unit's name, across the top of the selection card.
    pub(super) fn name_slot(self) -> [f32; 4] {
        let [tx, _, _, _] = self.tabs()[1];
        let (y, h) = (TOP + 6., 24.);
        let x = tx + 14.;
        [x, y, (self.width - 12. - x).max(1.), h]
    }

    /// The unit card in the right corner.
    pub(super) fn detail(self) -> [f32; 4] {
        // Compact like the Red Alert 3 card: a portrait and its readouts,
        // not a slab of glass.
        let w = (self.well_h() * 1.6)
            .clamp(200., 330.)
            .min(self.width * 0.24)
            .round();
        [self.width - INSET - w, INSET, w, self.well_h()]
    }

    pub(super) fn grid(self) -> [f32; 4] {
        let [ux, _, uw, _] = self.utility();
        let [dx, ..] = self.detail();
        let (lo, hi) = (ux + uw + INSET + OPEN + INSET, dx - INSET - OPEN - INSET);
        // Same cell cap as `native_commands::grid_rect`: the well hugs the
        // fourteen cells instead of leaving dead glass beside them.
        let cell_h = (self.well_h() - 8.) * 0.5;
        let cell_w = (cell_h - 4.) * 1.45 + 4.;
        let w = (7. * cell_w + 8.).min(hi - lo).max(1.).round();
        let x = (self.width * 0.5 - w * 0.5)
            .clamp(lo, (hi - w).max(lo))
            .round();
        [x, INSET, w, self.well_h()]
    }

    /// Left, centre and right pods.
    pub(super) fn pods(self) -> [[f32; 4]; 3] {
        let h = self.panel_h + BLEED;
        let [ux, _, uw, _] = self.utility();
        let [gx, _, gw, _] = self.grid();
        let [dx, ..] = self.detail();
        let right = dx - INSET;
        let lift = self.lift();
        [
            [-BLEED, -lift, ux + uw + INSET + BLEED, h + lift],
            [gx - INSET, 0., gw + 2. * INSET, h],
            [right, 0., self.width + BLEED - right, h],
        ]
    }

    /// Headers of the centre and right sheets, as wide as the sheet itself.
    pub(super) fn tabs(self) -> [[f32; 4]; 2] {
        let [_, [cx, _, cw, _], [rx, _, rw, _]] = self.pods();
        let settle = self.settle();
        let slim = if self.orders || self.groups { cw } else { cw.min(344.) };
        [
            [(cx + (cw - slim) * 0.5).round(), TOP + settle, slim, 36.],
            [rx, TOP, rw, 36.],
        ]
    }

    /// The sheets on show.
    fn sheets(self) -> Vec<[f32; 4]> {
        let [left, centre, right] = self.pods();
        let [header, _] = self.tabs();
        let raise = |[x, y, w, h]: [f32; 4]| [x, y + TOP, w, h - TOP];
        let mut sheets = vec![left, if self.orders { raise(centre) } else { header }];
        if self.card {
            sheets.push(raise(right));
        }
        sheets
    }

    /// The sheets in strip coordinates (the strip starts at the header),
    /// clipped to the window: these own pointer input.
    pub(super) fn islands(self) -> impl Iterator<Item = [f32; 4]> {
        let width = self.width;
        let panel_h = self.panel_h;
        self.sheets().into_iter().map(move |[x, y, w, h]| {
            let x0 = x.max(0.);
            let x1 = (x + w).min(width);
            let y0 = y + RAIL_H;
            [x0, y0, (x1 - x0).max(0.), (h.min(panel_h - y)).max(0.)]
        })
    }
}

/// One of the fourteen command cells inside a grid panel of the given size,
/// relative to the panel. The live buttons and the faint places left for
/// absent ones share this rectangle.
pub(super) fn cell_rect(width: f32, height: f32, slot: usize) -> [f32; 4] {
    let h = (height - 8.) * 0.5;
    // Keep art readable on ultrawide screens without changing slot order.
    let w = ((width - 8.) / 7.).min((h - 4.) * 1.45 + 4.);
    let origin = (width - 7. * w) * 0.5;
    [
        origin + 2. + w * (slot / 2) as f32,
        6. + h * (slot % 2) as f32,
        (w - 4.).max(1.),
        (h - 4.).max(1.),
    ]
}

/// Signed distance inside a rounded rectangle, negative outside.
fn rounded([x0, y0, w, h]: [f32; 4], r: f32, x: f32, y: f32) -> f32 {
    let qx = (x - x0 - w * 0.5).abs() - w * 0.5 + r;
    let qy = (y - y0 - h * 0.5).abs() - h * 0.5 + r;
    r - qx.max(0.).hypot(qy.max(0.)) - qx.max(qy).min(0.)
}

#[derive(Default)]
pub(super) struct DockHousing {
    image: Option<(([u32; 3], Team, [bool; 3]), Arc<gpui::RenderImage>)>,
}

impl DockHousing {
    pub(super) fn backing(
        &mut self,
        dock: Dock,
        team: Team,
        window: &mut Window,
    ) -> impl IntoElement + use<> {
        let scale = window.scale_factor();
        let key = (
            [dock.width, dock.panel_h, scale].map(f32::to_bits),
            team,
            [dock.card, dock.orders, dock.groups],
        );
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
                let pixels = dock_pixels(dock, team, scale);
                let image = Arc::new(gpui::RenderImage::new([image::Frame::new(pixels)]));
                self.image = Some((key, image.clone()));
                image
            }
        };
        gpui::img(image)
            .absolute()
            .top(px(-HEADROOM))
            .left_0()
            .w(px(dock.width))
            .h(px(dock.panel_h + RAIL_H + HEADROOM))
            .object_fit(gpui::ObjectFit::Fill)
    }
}

/// The one colour each side adds to the glass.
pub(super) fn accent(team: Team) -> [f32; 3] {
    match team {
        Team::USA => [96., 190., 236.],
        Team::China => [240., 128., 76.],
        Team::GLA => [176., 204., 96.],
        Team::Neutral => [196., 200., 206.],
    }
}

/// Straight-alpha colour being layered up, light over dark.
struct Ink([f32; 4]);

impl Ink {
    fn over(&mut self, color: [f32; 3], alpha: f32) {
        let alpha = alpha.clamp(0., 1.);
        let out = alpha + self.0[3] * (1. - alpha);
        if out > 0. {
            for (c, new) in self.0.iter_mut().zip(color) {
                *c += (new - *c) * alpha / out;
            }
        }
        self.0[3] = out;
    }
}

/// BGRA pixels for `gpui::RenderImage`.
fn dock_pixels(dock: Dock, team: Team, scale: f32) -> image::RgbaImage {
    let w = (dock.width * scale).round().max(1.) as u32;
    let h = ((dock.panel_h + RAIL_H + HEADROOM) * scale).round().max(1.) as u32;
    let tone = accent(team);
    let sheets = dock.sheets();
    let grid = dock.grid();
    let [rank_x, rank_y, rank_w, rank_h] = dock.rank_slot();
    image::RgbaImage::from_fn(w, h, |i, j| {
        let x = (i as f32 + 0.5) / scale;
        let y = (j as f32 + 0.5) / scale - HEADROOM - RAIL_H;
        // How much of this pixel a shape covers, from the distance to its edge.
        let cover = |d: f32| (d * scale + 0.5).clamp(0., 1.);
        let mut ink = Ink([0.; 4]);
        let (mut e, mut sheet) = (f32::MIN, sheets[0]);
        for &rect in &sheets {
            let d = rounded(rect, ROUND, x, y);
            if d > e {
                (e, sheet) = (d, rect);
            }
        }
        let shade = (1. + e.min(0.) / 13.).max(0.);
        ink.over([0.; 3], shade * shade * 0.34 * (1. - cover(e)));
        if e < -1. {
            return bgra(ink);
        }
        // Smoked glass: a breath of the side's colour, lighter at the top.
        let down = ((y - sheet[1]) / 90.).clamp(0., 1.);
        let glass = [0, 1, 2].map(|k| [17., 22., 27.][k] - 6. * down + tone[k] * 0.05);
        ink.over(glass, (0.76 + 0.1 * down) * cover(e));
        // A hairline of light round the edge, strongest where it faces up,
        // and the accent resting on the top edge, fading to both ends.
        let up = (1. - (y - sheet[1]) / (ROUND * 1.6)).clamp(0., 1.);
        let hair = cover(e) - cover(e - 1.);
        ink.over([214., 230., 240.], hair * (0.1 + 0.16 * up));
        let mid = sheet[0].max(0.) * 0.5 + (sheet[0] + sheet[2]).min(dock.width) * 0.5;
        let reach = ((x - mid).abs() / (sheet[2] * 0.34)).min(1.);
        let rail = cover(y - sheet[1]) - cover(y - sheet[1] - 2.);
        ink.over(tone, rail * cover(e) * (1. - reach * reach) * 0.95);
        // The places the grid keeps for orders this unit does not have.
        if dock.orders {
            let [gx, gy, gw, gh] = grid;
            if x > gx && x < gx + gw && y > gy && y < gy + gh {
                for slot in 0..14 {
                    let [cx, cy, cw, ch] = cell_rect(gw, gh, slot);
                    let d = rounded([gx + cx, gy + cy, cw, ch], CELL_ROUND, x, y);
                    if d > -1. {
                        ink.over([255.; 3], 0.028 * cover(d));
                        ink.over([255.; 3], 0.05 * (cover(d) - cover(d - 1.)));
                    }
                }
            }
        }
        // The rank wears a thin ring.
        let r = (x - rank_x - rank_w * 0.5).hypot(y - rank_y - rank_h * 0.5);
        let ring = rank_h * 0.5 - 1. - r;
        ink.over(tone, 0.7 * (cover(ring) - cover(ring - 1.4)));
        bgra(ink)
    })
}

fn bgra(Ink([r, g, b, a]): Ink) -> image::Rgba<u8> {
    let c = |v: f32| v.round().clamp(0., 255.) as u8;
    image::Rgba([c(b), c(g), c(r), c(a * 255.)])
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(f32, f32); 5] = [
        (820., 90.),
        (1280., 174.),
        (1442., 166.),
        (1920., 174.),
        (3840., 174.),
    ];

    #[test]
    fn pods_hold_their_screens_and_leave_the_battlefield_open_between_them() {
        for (width, panel_h) in SIZES {
            let dock = Dock::new(width, panel_h);
            let wells = [dock.radar(), dock.utility(), dock.grid(), dock.detail()];
            let [r, _, g, e] = wells;
            // The radar is always square, whatever the screen aspect.
            assert_eq!(r[2], r[3]);
            assert!(r[0] > 0. && e[0] + e[2] < width);
            for pair in wells.windows(2) {
                assert!(pair[0][0] + pair[0][2] < pair[1][0], "{width}: {pair:?}");
            }
            for [_, y, _, h] in wells {
                assert!(y + RAIL_H > 0. && (y + h + dock.margin() - panel_h).abs() < 0.01);
            }
            for dock in [dock, dock.showing(false, false, false)] {
                let ([cx, _, cw, _], [px, _, pw, _]) = (dock.cash_slot(), dock.power_slot());
                assert!(cx >= dock.tabs()[0][0] && cx + cw < px && px + pw < dock.rank_slot()[0], "{width}");
            }
            // The map is taller than the other screens.
            assert!(r[3] > g[3] * 1.1);
            // The command well hugs its seven columns of cells.
            let cell_h = (g[3] - 8.) * 0.5;
            assert!(g[2] <= 7. * ((cell_h - 4.) * 1.45 + 4.) + 9.);
            let [left, centre, right] = dock.pods();
            assert!(left[0] + left[2] + OPEN <= centre[0] + 0.5);
            assert!(centre[0] + centre[2] + OPEN <= right[0] + 0.5);
            for [x, _, w, _] in [dock.radar(), dock.utility()] {
                assert!(x - INSET >= left[0] && x + w + INSET <= left[0] + left[2] + 0.01);
            }
            for [x, y, w, h] in dock.islands() {
                assert!(x >= 0. && x + w <= width && y >= 0. && y + h <= panel_h + RAIL_H + 0.01);
            }
        }
    }

    #[test]
    fn the_battlefield_shows_between_and_faintly_through_the_glass() {
        let dock = Dock::new(1280., 174.);
        let [x, y, w, h] = dock.grid();
        let gap = dock.pods()[1][0] - OPEN * 0.5;
        let row = |py: f32| (HEADROOM + RAIL_H + py) as u32;
        let rails = [Team::USA, Team::China, Team::GLA].map(|team| {
            let image = dock_pixels(dock, team, 1.);
            assert_eq!(image.width(), 1280);
            assert_eq!(image.height(), (174. + RAIL_H + HEADROOM) as u32);
            let glass = image.get_pixel((x + w * 0.5) as u32, row(y + h * 0.5)).0;
            assert!(glass[..3].iter().all(|&c| c < 64), "{glass:?}");
            assert!((180..250).contains(&glass[3]), "{glass:?}");
            assert!(image.get_pixel(gap as u32, row(40.)).0[3] < 60);
            image.get_pixel((x + w * 0.5) as u32, row(TOP)).0
        });
        assert_ne!(rails[0], rails[1]);
        assert_ne!(rails[1], rails[2]);
    }

    #[test]
    fn sheets_with_nothing_to_say_fold_away_and_the_radar_stays_still() {
        for (width, panel_h) in SIZES {
            let open = Dock::new(width, panel_h);
            let idle = open.showing(false, false, false);
            assert_eq!(open.radar(), idle.radar());
            assert_eq!(open.grid(), idle.grid());
            assert_eq!((open.islands().count(), idle.islands().count()), (3, 2));
            // The header settles just above the screen edge, readouts inside.
            let [_, y, _, h] = idle.tabs()[0];
            assert!((y + h + idle.margin() - panel_h).abs() < 0.01);
            for [_, sy, _, sh] in [idle.cash_slot(), idle.power_slot(), idle.rank_slot()] {
                assert!(sy > y && sy + sh < y + h);
            }
        }
        let open = Dock::new(1442., 166.);
        let [x, y, w, h] = open.detail();
        let at = |dock: Dock| {
            let row = (HEADROOM + RAIL_H + y + h * 0.5) as u32;
            dock_pixels(dock, Team::USA, 1.).get_pixel((x + w * 0.5) as u32, row).0[3]
        };
        assert!(at(open) > 180);
        assert!(at(open.showing(false, true, true)) < 8);
    }

    /// Writes the glass over a battlefield tone, for looking at.
    #[test]
    #[ignore]
    fn paint_the_dock() {
        let out = std::env::var("DOCK_PNG").expect("DOCK_PNG");
        for (n, dock) in [(0, Dock::new(1440., 166.)), (1, Dock::new(1440., 166.).showing(false, false, false))] {
            let mut image = dock_pixels(dock, Team::USA, 2.);
            for p in image.pixels_mut() {
                let a = p.0[3] as f32 / 255.;
                let ground = [118., 128., 96.];
                let c = |k: usize, g: usize| (p.0[k] as f32 * a + ground[g] * (1. - a)) as u8;
                *p = image::Rgba([c(2, 0), c(1, 1), c(0, 2), 255]);
            }
            image.save(format!("{out}{n}.png")).unwrap();
        }
    }
}
