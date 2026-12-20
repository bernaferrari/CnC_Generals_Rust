//! Bottom-dock console: one machined, faction-tinted housing behind the GPUI
//! radar, command grid and selection bay. The three screens sit in recessed
//! wells whose rectangles are shared with the live controls, so artwork and
//! hit targets always line up.
use super::*;
use crate::game_logic::Team;

/// Height of the tabs that rise above the command and selection pods.
pub(super) const RAIL_H: f32 = 28.;
/// Paint above the tabs for their contact shadow. Not hit-tested.
const HEADROOM: f32 = 14.;
/// Frame between a pod's outline and the screens it carries.
const INSET: f32 = 10.;
/// Battlefield left open between neighbouring pods.
const OPEN: f32 = 18.;
/// Radius of a rivet head.
const RIVET: f32 = 2.2;
/// How far a tab's root reaches down into its pod. Deep enough that the
/// tab's own bottom edge, and its frame, stay buried behind the pod face.
const TAB_ROOT: f32 = 2. * INSET + 8.;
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
    /// Whether the selection card in the right corner is shown. With
    /// nothing selected its pod and tab fold away, leaving open
    /// battlefield instead of an empty screen. The other screens never
    /// move, so the grid does not jump when a selection changes.
    pub(super) card: bool,
}

impl Dock {
    pub(super) fn new(width: f32, panel_h: f32) -> Self {
        Self {
            width,
            panel_h,
            card: true,
        }
    }

    pub(super) fn with_card(self, card: bool) -> Self {
        Self { card, ..self }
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
        (self.well_h() * 0.22).min(28.).round()
    }

    /// The vertical power gauge to the left of the radar, the full height
    /// of the map, like the Red Alert 3 energy column.
    pub(super) fn power(self) -> [f32; 4] {
        let side = self.well_h() + self.lift();
        let w = (self.well_h() * 0.1).clamp(12., 18.).round();
        [INSET, INSET - self.lift(), w, side]
    }

    pub(super) fn radar(self) -> [f32; 4] {
        let [px, py, pw, side] = self.power();
        [px + pw + 5., py, side, side]
    }

    /// The utility keys beside the radar. They start below the pod's
    /// chamfered corner so the top key never runs into the cut.
    pub(super) fn utility(self) -> [f32; 4] {
        let [rx, ry, rw, rh] = self.radar();
        let w = (self.well_h() * 0.24).clamp(26., 40.).round();
        let clear = (self.chamfers()[0] - INSET + 6.).max(0.);
        [rx + rw + 5., ry + clear, w, rh - clear]
    }

    /// Vertical band inside a tab that holds its readout slots: from the
    /// tab's pinstripe down to just above the screens. The slots cut into
    /// the riveted frame, whose rivets continue on either side of them, so
    /// the tab carries no dead metal around its readouts.
    fn slot_band(self) -> (f32, f32) {
        let top = 3. - RAIL_H + 6.;
        (top, INSET - 5. - top)
    }

    /// The money readout, centred on the command tab.
    pub(super) fn cash_slot(self) -> [f32; 4] {
        let [tx, _, tw, _] = self.tabs()[0];
        let (y, h) = self.slot_band();
        let w = (tw * 0.3).clamp(140., 220.).round();
        [(tx + (tw - w) * 0.5).round(), y, w, h]
    }

    /// The general's rank socket at the angled end of the command tab.
    pub(super) fn rank_slot(self) -> [f32; 4] {
        let [tx, _, tw, _] = self.tabs()[0];
        let (y, h) = self.slot_band();
        [tx + tw - 16. - h, y, h, h]
    }

    /// The selected unit's name, across the selection card's tab.
    pub(super) fn name_slot(self) -> [f32; 4] {
        let [tx, _, _, _] = self.tabs()[1];
        let (y, h) = self.slot_band();
        let x = tx + 14.;
        [x, y, (self.width - 12. - x).max(1.), h]
    }

    fn slots(self) -> Vec<[f32; 4]> {
        let mut slots = vec![self.cash_slot(), self.rank_slot()];
        if self.card {
            slots.push(self.name_slot());
        }
        slots
    }

    /// The unit card in the right corner.
    pub(super) fn detail(self) -> [f32; 4] {
        // Compact like the Red Alert 3 card: a portrait and its readouts,
        // not a slab of glass.
        let w = (self.well_h() * 1.35)
            .clamp(190., 280.)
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
            [cx + inset, 3. - RAIL_H, cw - 2. * inset, RAIL_H + TAB_ROOT],
            [
                rx + 2. * self.chamfers()[2],
                3. - RAIL_H,
                rw - 2. * self.chamfers()[2],
                RAIL_H + TAB_ROOT,
            ],
        ]
    }

    /// Every painted outline with its top-corner chamfer: the pods, then
    /// the tabs. The selection card's pod and tab are left out while it
    /// is folded away.
    fn shapes(self) -> Vec<([f32; 4], f32)> {
        let [left, centre, right] = self.pods();
        let [c0, c1, c2] = self.chamfers();
        let [centre_tab, right_tab] = self.tabs();
        let mut shapes = vec![(left, c0), (centre, c1), (centre_tab, 11.)];
        if self.card {
            shapes.extend([(right, c2), (right_tab, 11.)]);
        }
        shapes
    }

    /// Rivet centres: evenly spaced along each straight run of every
    /// outline, inset to the middle of the frame slope, never on a chamfer,
    /// a seam between shapes or off screen.
    fn rivets(self) -> Vec<[f32; 2]> {
        let shapes = self.shapes();
        let lane = (5.4 + INSET) * 0.5;
        let mut out = Vec::new();
        let mut run = |a: [f32; 2], b: [f32; 2]| {
            let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            if len < 12. {
                return;
            }
            let n = (len / 46.).round().max(1.) as usize;
            for k in 0..=n {
                let t = k as f32 / n as f32;
                out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        };
        let floor = self.panel_h - lane;
        for &([x0, y0, w, h], c) in &shapes {
            let (x1, y1) = (x0 + w, (y0 + h).min(floor));
            let end = c + 9.;
            run([x0 + end, y0 + lane], [x1 - end, y0 + lane]);
            run([x0 + lane, y0 + end], [x0 + lane, y1]);
            run([x1 - lane, y0 + end], [x1 - lane, y1]);
        }
        out.retain(|&[x, y]| {
            if x < 3. || x > self.width - 3. {
                return false;
            }
            // Keep only rivets that sit in the frame of the merged outline.
            let e = shapes
                .iter()
                .map(|&(rect, c)| chamfered(rect, c, x, y).0)
                .fold(f32::MIN, f32::max);
            if (e - lane).abs() >= 0.6 {
                return false;
            }
            // Rivets stop short of the readout slots cut into the frame.
            if self
                .slots()
                .iter()
                .any(|&slot| octagon(slot, 4., x, y) > -5.)
            {
                return false;
            }
            // A pod's top row disappears under the tabs that rise from it,
            // leaving their faces clear for the readouts.
            !self
                .tabs()
                .iter()
                .any(|&[tx, ty, tw, _]| x > tx && x < tx + tw && y > ty + lane + 1.)
        });
        out
    }

    /// The recessed screens carried by the visible pods.
    fn wells(self) -> Vec<[f32; 4]> {
        let mut wells = vec![self.power(), self.radar(), self.utility(), self.grid()];
        if self.card {
            wells.push(self.detail());
        }
        wells
    }

    /// Pods and tabs in strip coordinates (the strip spans the tabs and
    /// pods), clipped to the window: these own pointer input.
    pub(super) fn islands(self) -> impl Iterator<Item = [f32; 4]> {
        let width = self.width;
        let panel_h = self.panel_h;
        self.shapes().into_iter().map(move |([x, y, w, h], _)| {
            let x0 = x.max(0.);
            let x1 = (x + w).min(width);
            let y0 = y + RAIL_H;
            [x0, y0, (x1 - x0).max(0.), (h.min(panel_h - y)).max(0.)]
        })
    }
}

/// One of the fourteen command cells inside a grid panel of the given size,
/// relative to the panel. The live buttons and the mesh sockets baked into
/// the housing share this rectangle.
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

/// Signed distance inside a rounded rectangle.
fn rounded([x0, y0, w, h]: [f32; 4], r: f32, x: f32, y: f32) -> f32 {
    let dx = (x - x0).min(x0 + w - x);
    let dy = (y - y0).min(y0 + h - y);
    if dx < r && dy < r {
        r - ((r - dx).powi(2) + (r - dy).powi(2)).sqrt()
    } else {
        dx.min(dy)
    }
}

#[derive(Default)]
pub(super) struct DockHousing {
    image: Option<(([u32; 3], Team, bool), Arc<gpui::RenderImage>)>,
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
            dock.card,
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

// Paint finish per faction: tint applied to a grey metal value, the bezel
// trim colour, and how coarse the brushing grain is.
fn finish(team: Team) -> ([f32; 3], [f32; 3], f32) {
    match team {
        Team::USA => ([0.90, 0.97, 1.08], [84., 200., 236.], 0.045),
        Team::China => ([1.08, 0.92, 0.84], [236., 170., 72.], 0.05),
        Team::GLA => ([1.0, 1.0, 0.86], [190., 206., 110.], 0.08),
        Team::Neutral => ([1.0, 0.98, 0.94], [204., 170., 96.], 0.05),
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

/// Signed distance inside a rectangle with all four corners chamfered.
fn octagon([x0, y0, w, h]: [f32; 4], c: f32, x: f32, y: f32) -> f32 {
    let dx = (x - x0).min(x0 + w - x);
    let dy = (y - y0).min(y0 + h - y);
    dx.min(dy)
        .min((dx + dy - c) * std::f32::consts::FRAC_1_SQRT_2)
}

/// BGRA pixels for `gpui::RenderImage`.
fn dock_pixels(dock: Dock, team: Team, scale: f32) -> image::RgbaImage {
    let w = (dock.width * scale).round().max(1.) as u32;
    let h = ((dock.panel_h + RAIL_H + HEADROOM) * scale).round().max(1.) as u32;
    let (tint, trim, rough) = finish(team);
    let shapes = dock.shapes();
    let wells = dock.wells();
    let grid = dock.grid();
    let rivets = dock.rivets();
    let slots = dock.slots();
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
        if e >= 5.4 {
            // Readout slots cut into the tabs: a chamfered bezel, a faction
            // pinstripe and dark glass, so text sits in the console itself.
            for &slot in &slots {
                let d = octagon(slot, 4., x, y);
                if d >= 0. {
                    let v = (y - slot[1]) / slot[3];
                    return match d {
                        d if d < 1. => metal(4.),
                        d if d < 2. => bgra(trim.map(|c| c * 0.75)),
                        d if d < 3. => metal(8.),
                        _ => {
                            let lift = if v < 0.45 { 7. } else { 0. };
                            bgra([6. + lift, 16. + lift * 1.4, 22. + lift * 1.6])
                        }
                    };
                }
                if d > -1.6 {
                    // A dark lip all round the cut. A lit lower edge read
                    // as a progress bar under the readout.
                    return metal(20.);
                }
            }
        }
        // Raised rim: dark outline, a lit or shaded outer bevel, a faction
        // pinstripe, then a slope falling away into the screens.
        match e {
            e if e < 1. => return metal(6.),
            e if e < 2.4 => return metal(if lit { 188. } else { 112. }),
            e if e < 3.4 => return metal(if lit { 140. } else { 92. }),
            e if e < 4.6 => return bgra(trim.map(|c| c * 0.82)),
            e if e < 5.4 => return metal(30.),
            e if e < INSET => {
                // Round rivet heads lit from the top left.
                for &[rx, ry] in &rivets {
                    let (dx, dy) = (x - rx, y - ry);
                    let r = (dx * dx + dy * dy).sqrt();
                    if r < RIVET {
                        if r > RIVET - 0.5 {
                            return metal(14.);
                        }
                        let light = 150. - 62. * (dx + dy) / RIVET;
                        let glint = ((dx + 0.8).powi(2) + (dy + 0.8).powi(2)).sqrt() < 0.6;
                        return metal(if glint { 220. } else { light });
                    }
                }
                let t = (e - 5.4) / (INSET - 5.4);
                return metal(if lit { 118. - 50. * t } else { 86. - 40. * t });
            }
            _ => {}
        }
        for &[wx, wy, ww, wh] in &wells {
            let inside_x = (x - wx).min(wx + ww - x);
            let inside_y = (y - wy).min(wy + wh - y);
            if inside_x >= 0. && inside_y >= 0. {
                if inside_x.min(inside_y) < 1. {
                    return metal(3.);
                }
                if [wx, wy, ww, wh] == grid {
                    for slot in 0..14 {
                        let [cx, cy, cw, ch] = cell_rect(ww, wh, slot);
                        let d = rounded([wx + cx, wy + cy, cw, ch], 4., x, y);
                        if d < 0. {
                            continue;
                        }
                        if d < 1. {
                            return metal(4.);
                        }
                        if d < 2.2 {
                            // Bevel: the lower edge catches the light, the
                            // upper edge is in shadow, the sides sit between.
                            let (top, bottom) = (y - wy - cy, wy + cy + ch - y);
                            let side = (x - wx - cx).min(wx + cx + cw - x);
                            return metal(if bottom <= side.min(top) {
                                82.
                            } else if top <= side {
                                12.
                            } else {
                                40.
                            });
                        }
                        // Perforated speaker mesh: staggered round holes.
                        let p = (4. * scale).round().max(3.);
                        let (fi, fj) = (i as f32, j as f32);
                        let row = (fj / p).floor();
                        let off = if row as i32 % 2 == 0 { 0. } else { p * 0.5 };
                        let hx = (fi + off).rem_euclid(p) - p * 0.5;
                        let hy = fj.rem_euclid(p) - p * 0.5;
                        let hole = (hx * hx + hy * hy).sqrt() < p * 0.3;
                        let shade = 1. - 0.35 * ((y - wy - cy) / ch);
                        return metal(if hole { 2. } else { 34. * shade });
                    }
                }
                // Tinted screen glass: shadowed under the top lip, a soft
                // pool of the faction colour low in the centre, darker
                // corners, and faint scanlines like the retail displays.
                let u = (x - wx) / ww - 0.5;
                let v = (y - wy) / wh;
                let lip = ((y - wy) / 9.).min(1.);
                let pool = (1. - (u * u * 2.6 + (v - 0.72) * (v - 0.72) * 2.2)).max(0.);
                let scan = if j % line == 0 { 0.82 } else { 1. };
                let glow = (0.05 + 0.11 * pool) * lip * scan;
                let base = (9. + 7. * lip) * scan;
                return bgra([0, 1, 2].map(|k| base * [0.62, 0.86, 1.0][k] + trim[k] * glow));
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
        // Bolted plates: a seam every 150 points with a lit edge.
        let seam = x.rem_euclid(150.);
        // Seams start below the pod rim, never as stubs under the tabs.
        let plated = y > INSET + 4.;
        if plated && seam < 1. {
            return metal(18.);
        }
        if plated && seam < 2. {
            return metal(104.);
        }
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
            assert!(screen[..3].iter().all(|&c| c < 64), "{screen:?}");
            // Battlefield shows between pods and beside the tabs.
            assert!(image.get_pixel(gap as u32, row(40.)).0[3] < 8);
            assert!(image.get_pixel(4, 1).0[3] < 8);
            // Bare tab metal beside the money slot carries the finish.
            let metal = (dock.tabs()[0][0] + 24.) as u32;
            assert_eq!(image.get_pixel(metal, row(-RAIL_H * 0.5)).0[3], 255);
            image.get_pixel(metal, row(-RAIL_H * 0.5)).0
        });
        assert_ne!(colors[0], colors[1]);
        assert_ne!(colors[1], colors[2]);
    }

    #[test]
    fn an_empty_selection_folds_the_card_and_keeps_the_other_screens_still() {
        let open = Dock::new(1442., 166.);
        let folded = open.with_card(false);
        assert_eq!(open.grid(), folded.grid());
        assert_eq!(open.radar(), folded.radar());
        assert_eq!(open.islands().count(), 5);
        assert_eq!(folded.islands().count(), 3);
        let [x, y, w, h] = open.detail();
        let row = (HEADROOM + RAIL_H + y + h * 0.5) as u32;
        let column = (x + w * 0.5) as u32;
        assert_eq!(
            dock_pixels(open, Team::USA, 1.).get_pixel(column, row).0[3],
            255
        );
        assert!(dock_pixels(folded, Team::USA, 1.).get_pixel(column, row).0[3] < 8);
    }
}
