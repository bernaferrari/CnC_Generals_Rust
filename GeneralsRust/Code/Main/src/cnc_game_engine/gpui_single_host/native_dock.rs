//! Bottom-dock console: one machined, faction-tinted housing behind the GPUI
//! radar, command grid and selection bay. The three screens sit in recessed
//! wells whose rectangles are shared with the live controls, so artwork and
//! hit targets always line up.
use super::*;
use crate::game_logic::Team;

/// Height of the tabs that rise above the command and selection pods.
pub(super) const RAIL_H: f32 = 34.;
/// Paint above the tabs for their contact shadow. Not hit-tested.
const HEADROOM: f32 = 14.;
/// Frame between a pod's outline and the screens it carries.
const INSET: f32 = 10.;
/// Battlefield left open between neighbouring pods.
const OPEN: f32 = 18.;
/// Pods anchored to a screen corner run past it so no frame shows there.
const BLEED: f32 = 40.;

/// Bottom console laid out as three framed pods, Red Alert 3 style: the
/// square radar with its utility keys in the left corner, the command
/// grid sized exactly to its cells in the middle, and the selection card
/// under the general's rank plaque in the right corner. All rectangles
/// are `[x, y, w, h]` with `y` measured from the top of the pods; tabs
/// have negative `y`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Dock {
    pub(super) width: f32,
    pub(super) panel_h: f32,
}

impl Dock {
    pub(super) fn new(width: f32, panel_h: f32) -> Self {
        Self { width, panel_h }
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
        (self.well_h() * 0.22).min(RAIL_H - 6.).round()
    }

    pub(super) fn radar(self) -> [f32; 4] {
        let side = self.well_h() + self.lift();
        [INSET, INSET - self.lift(), side, side]
    }

    pub(super) fn utility(self) -> [f32; 4] {
        let [rx, ry, rw, rh] = self.radar();
        let w = (self.well_h() * 0.24).clamp(26., 40.).round();
        [rx + rw + 5., ry, w, rh]
    }

    /// The unit card in the right corner.
    pub(super) fn detail(self) -> [f32; 4] {
        let w = (self.well_h() * 1.9)
            .clamp(230., 380.)
            .min(self.width * 0.3)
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

    /// Top-corner chamfer of each pod. The unit card gets the steep,
    /// angular cut of the Red Alert 3 selection panel.
    fn chamfers(self) -> [f32; 3] {
        [16., 14., (self.well_h() * 0.2).clamp(18., 34.).round()]
    }

    /// Tabs above the centre pod (power and cash) and the right pod (the
    /// general's rank plaque). They overlap their pod so outlines merge.
    pub(super) fn tabs(self) -> [[f32; 4]; 2] {
        let [_, [cx, _, cw, _], [rx, _, rw, _]] = self.pods();
        let inset = (cw * 0.06).clamp(14., 28.).round();
        [
            [cx + inset, 3. - RAIL_H, cw - 2. * inset, RAIL_H + 8.],
            [
                rx + 2. * self.chamfers()[2],
                3. - RAIL_H,
                rw - 2. * self.chamfers()[2],
                RAIL_H + 8.,
            ],
        ]
    }

    /// Pods and tabs in strip coordinates (the strip spans the tabs and
    /// pods), clipped to the window: these own pointer input.
    pub(super) fn islands(self) -> impl Iterator<Item = [f32; 4]> {
        let width = self.width;
        let panel_h = self.panel_h;
        self.pods()
            .into_iter()
            .chain(self.tabs())
            .map(move |[x, y, w, h]| {
                let x0 = x.max(0.);
                let x1 = (x + w).min(width);
                let y0 = y + RAIL_H;
                [x0, y0, (x1 - x0).max(0.), (h.min(panel_h - y)).max(0.)]
            })
    }
}

#[derive(Default)]
pub(super) struct DockHousing {
    image: Option<(([u32; 3], Team), Arc<gpui::RenderImage>)>,
}

impl DockHousing {
    pub(super) fn backing(
        &mut self,
        dock: Dock,
        team: Team,
        window: &mut Window,
    ) -> impl IntoElement + use<> {
        let scale = window.scale_factor();
        let key = ([dock.width, dock.panel_h, scale].map(f32::to_bits), team);
        if self.image.as_ref().is_none_or(|(old, _)| *old != key) {
            if let Some((_, old)) = self.image.take() {
                let _ = window.drop_image(old);
            }
            let pixels = dock_pixels(dock, team, scale);
            self.image = Some((
                key,
                Arc::new(gpui::RenderImage::new([image::Frame::new(pixels)])),
            ));
        }
        gpui::img(self.image.as_ref().unwrap().1.clone())
            .absolute()
            .top(px(-HEADROOM))
            .left_0()
            .w(px(dock.width))
            .h(px(dock.panel_h + RAIL_H + HEADROOM))
            .object_fit(gpui::ObjectFit::Fill)
    }
}

// Paint finish per faction: tint applied to a grey metal value, the bezel
// trim colour, and how coarse the brushing grain is.
fn finish(team: Team) -> ([f32; 3], [f32; 3], f32) {
    match team {
        Team::USA => ([0.82, 0.95, 1.12], [96., 196., 236.], 0.045),
        Team::China => ([1.16, 0.80, 0.64], [236., 170., 72.], 0.06),
        Team::GLA => ([0.98, 1.0, 0.70], [184., 204., 112.], 0.10),
        Team::Neutral => ([1.02, 0.97, 0.88], [204., 170., 96.], 0.06),
    }
}

/// Signed distance inside a rectangle whose two top corners are chamfered,
/// and whether the nearest edge faces up (catches the light).
fn chamfered([x0, y0, w, h]: [f32; 4], c: f32, x: f32, y: f32) -> (f32, bool) {
    let (x1, y1) = (x0 + w, y0 + h);
    let top = y - y0;
    let corners = (x - x0 + top - c).min(x1 - x + top - c) * std::f32::consts::FRAC_1_SQRT_2;
    let up = top.min(corners);
    let sides = (x - x0).min(x1 - x).min(y1 - y);
    (up.min(sides), up <= sides)
}

/// BGRA pixels for `gpui::RenderImage`.
fn dock_pixels(dock: Dock, team: Team, scale: f32) -> image::RgbaImage {
    let w = (dock.width * scale).round().max(1.) as u32;
    let h = ((dock.panel_h + RAIL_H + HEADROOM) * scale).round().max(1.) as u32;
    let (tint, trim, rough) = finish(team);
    let shapes = dock
        .pods()
        .into_iter()
        .zip(dock.chamfers())
        .chain(dock.tabs().into_iter().map(|r| (r, 11.)))
        .collect::<Vec<_>>();
    let wells = [dock.radar(), dock.utility(), dock.grid(), dock.detail()];
    let line = (3. * scale).round().max(1.) as u32;
    let bgra = |[r, g, b]: [f32; 3]| {
        let c = |v: f32| v.round().clamp(0., 255.) as u8;
        image::Rgba([c(b), c(g), c(r), 255])
    };
    let span = dock.panel_h + RAIL_H;
    image::RgbaImage::from_fn(w, h, |i, j| {
        let x = (i as f32 + 0.5) / scale;
        // Pod tops sit at y = 0; tabs and their shadow above.
        let y = (j as f32 + 0.5) / scale - HEADROOM - RAIL_H;
        let (mut e, mut lit) = (f32::MIN, false);
        for &(rect, c) in &shapes {
            let (d, up) = chamfered(rect, c, x, y);
            if d > e {
                (e, lit) = (d, up);
            }
        }
        if e < 0. {
            // Soft contact shadow seats the pods on the battlefield.
            let t = (1. + e / 10.).max(0.);
            return image::Rgba([0, 0, 0, (t * t * 160.) as u8]);
        }
        // Horizontal brushing: long streaks, short vertical correlation.
        let mut n = (i / 11).wrapping_mul(0x27d4_eb2d) ^ j.wrapping_mul(0x9e37_79b9);
        n ^= n >> 15;
        n = n.wrapping_mul(0x85eb_ca6b);
        n ^= n >> 13;
        let grain = ((n & 255) as f32 - 128.) * rough;
        let metal = |v: f32| {
            let v = (v + grain).clamp(0., 235.);
            bgra([v * tint[0] + 9., v * tint[1] + 6., v * tint[2] + 3.])
        };
        // Raised rim: dark outline, a lit or shaded outer bevel, a faction
        // pinstripe, then a slope falling away into the screens.
        match e {
            e if e < 1. => return metal(6.),
            e if e < 2.4 => return metal(if lit { 188. } else { 112. }),
            e if e < 3.4 => return metal(if lit { 140. } else { 92. }),
            e if e < 4.6 => return bgra(trim.map(|c| c * 0.82)),
            e if e < 5.4 => return metal(30.),
            e if e < INSET => {
                let t = (e - 5.4) / (INSET - 5.4);
                return metal(if lit { 118. - 50. * t } else { 86. - 40. * t });
            }
            _ => {}
        }
        for [wx, wy, ww, wh] in wells {
            let inside_x = (x - wx).min(wx + ww - x);
            let inside_y = (y - wy).min(wy + wh - y);
            if inside_x >= 0. && inside_y >= 0. {
                if inside_x.min(inside_y) < 1. {
                    return metal(3.);
                }
                // Dark screen glass, deeper under the top lip, with faint
                // scanlines like the retail control bar displays.
                let shade = ((y - wy) / 7.).min(1.);
                let scan = if j % line == 0 { -2.5 } else { 0. };
                let v = (6. + 8. * shade + scan + 2. * (1. - (y - wy) / wh)).max(0.);
                return bgra([v * 0.72 + 2., v * 0.98 + 4., v * 1.02 + 5.]);
            }
            let out_x = if x < wx {
                wx - x
            } else {
                (x - wx - ww).max(0.)
            };
            let out_y = if y < wy {
                wy - y
            } else {
                (y - wy - wh).max(0.)
            };
            let out = out_x.max(out_y);
            if out < 1.2 {
                return bgra(trim.map(|c| c * 0.5));
            }
            if out < 3.2 {
                // Lip sloping into the well: lower and right faces lit.
                let up = y > wy + wh || (x > wx + ww && out_y <= 0.);
                return metal(if up { 120. } else { 16. });
            }
        }
        let t = (y + RAIL_H) / span;
        let face = if y < 0. { 92. } else { 66. };
        metal(face - 22. * t + 3. * (x * 0.031).sin())
    })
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
    fn faction_finishes_differ_and_screens_stay_dark() {
        let dock = Dock::new(1280., 174.);
        let [x, y, w, h] = dock.grid();
        let [_, centre, _] = dock.pods();
        let gap = centre[0] - OPEN * 0.5;
        let colors = [Team::USA, Team::China, Team::GLA].map(|team| {
            let image = dock_pixels(dock, team, 1.);
            assert_eq!(image.width(), 1280);
            assert_eq!(image.height(), (174. + RAIL_H + HEADROOM) as u32);
            let row = |py: f32| (HEADROOM + RAIL_H + py) as u32;
            let screen = image.get_pixel((x + w * 0.5) as u32, row(y + h * 0.5)).0;
            assert!(screen[..3].iter().all(|&c| c < 40));
            // Battlefield shows between pods and beside the tabs.
            assert!(image.get_pixel(gap as u32, row(40.)).0[3] < 8);
            assert!(image.get_pixel(4, 1).0[3] < 8);
            assert_eq!(image.get_pixel(640, row(-RAIL_H * 0.5)).0[3], 255);
            image.get_pixel(640, row(-RAIL_H * 0.5)).0
        });
        assert_ne!(colors[0], colors[1]);
        assert_ne!(colors[1], colors[2]);
    }
}
