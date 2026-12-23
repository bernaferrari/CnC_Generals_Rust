//! Fixed-cost upload for the current view. Each bit identifies one source.
//! Hash collisions only add candidates. The exact pressure test rejects them.
use glam::{Mat4, Vec2, Vec3};

const CAPACITY: usize = u32::BITS as usize;
pub(super) type Sources = [[f32; 4]; CAPACITY];
const CELL: f32 = 64.;
const SIDE: usize = 8;

#[derive(Default, Debug, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub(super) struct FlowGrid {
    cells: [[[u32; 4]; SIDE]; SIDE],
}

impl FlowGrid {
    pub(super) fn index(&mut self, layer: usize, sources: &Sources, spread: f32) {
        for (i, &[x, _, z, radius]) in sources.iter().enumerate() {
            if radius == 0. {
                break;
            }
            let reach = radius.abs() * spread;
            visit_cells(x, z, reach, |row, col| {
                self.cells[row][col][layer] |= 1 << i
            });
        }
    }

    pub(super) fn index_wake(&mut self, i: usize, wake: generals_sim::airflow::WingWake) {
        let (p, reach) = wake.bounds();
        visit_cells(p.x, p.y, reach, |row, col| {
            self.cells[row][col][i / CAPACITY] |= 1 << (i % CAPACITY);
        });
    }

    pub(super) fn candidates(&self, point: Vec2) -> [u32; 4] {
        let cell = (point / CELL).floor().as_ivec2();
        self.cells[cell.y as usize & (SIDE - 1)][cell.x as usize & (SIDE - 1)]
    }
}

// Keep the complete terrain uniform below Lone Eagle’s 9020-byte split
// buffer test. Two wing cells fit in one word. CPU sampling remains uncapped.
const WINGS: usize = 16;

/// Per-view wing footprints and solid obstructions. A source has a mask of
/// nearby structures, so a distant city adds no per-fragment intersection work.
#[repr(C)]
#[derive(Default, Debug, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct SurfaceCover {
    wings: [[[f32; 4]; 2]; WINGS],
    cells: [[u32; SIDE / 2]; SIDE],
    walls: [[[f32; 4]; 2]; CAPACITY],
    masks: [[u32; CAPACITY]; 4],
    wing_masks: [u32; WINGS],
}

impl SurfaceCover {
    pub(super) fn has_wings(&self) -> bool {
        self.wings[0][0][3] > 0.
    }

    pub(super) fn collect(
        view: SurfaceView,
        live: &Sources,
        deposits: &[Sources; 3],
        wings: impl Iterator<Item = generals_sim::airflow::WingWake>,
        buildings: impl Iterator<Item = generals_sim::airflow::AirObstacle>,
    ) -> Self {
        use glam::Vec3Swizzles;
        let mut out = Self::default();
        let mut candidates = Vec::new();
        for wake in wings {
            let (p, reach) = wake.bounds();
            let (dir, length, width, lift) = wake.profile();
            let center = Vec3::new(p.x, wake.origin.y, p.y);
            if let Some(score) = view.priority(center, reach.hypot(width * 1.5)) {
                candidates.push((score, p, reach, [
                    wake.origin.extend(length).to_array(), [dir.x, dir.y, width, lift],
                ]));
            }
        }
        candidates.sort_by(|a,b| a.0.total_cmp(&b.0));
        let mut regions = Vec::new();
        for (i, (_, p, reach, data)) in candidates.into_iter().take(WINGS).enumerate() {
            out.wings[i] = data;
            visit_cells(p.x, p.y, reach, |r, c| {
                out.cells[r][c / 2] |= 1 << (i + WINGS * (c % 2));
            });
            regions.push((4, i, p, reach));
        }
        for (layer, group) in std::iter::once(live).chain(deposits).enumerate() {
            for (i, &[x, _, z, radius]) in group.iter().enumerate() {
                if radius == 0. { break; }
                // Include residual spread and wave distortion at the receiver.
                regions.push((layer, i, Vec2::new(x, z), radius.abs() * 1.62 + 14.));
            }
        }
        if regions.is_empty() { return out; }
        let mut nearby = Vec::new();
        for wall in buildings {
            let radius = wall.half.xz().length();
            let Some(score) = view.priority(wall.center, wall.half.length() + 128.) else { continue };
            let mut masks = [0u32; 5];
            for &(layer, i, p, reach) in &regions {
                if wall.center.xz().distance_squared(p) <= (reach + radius).powi(2) {
                    masks[layer] |= 1 << i;
                }
            }
            if masks != [0; 5] { nearby.push((score, wall, masks)); }
        }
        nearby.sort_by(|a,b| a.0.total_cmp(&b.0));
        for (slot, (_, wall, masks)) in nearby.into_iter().take(CAPACITY).enumerate() {
            let z = if wall.round { -wall.half.x } else { wall.half.z };
            out.walls[slot] = [wall.center.extend(wall.half.y).to_array(),
                [wall.axis.x, wall.axis.y, wall.half.x, z]];
            for (layer, mut mask) in masks.into_iter().enumerate() {
                while mask != 0 {
                    let index = mask.trailing_zeros() as usize;
                    if layer == 4 {
                        out.wing_masks[index] |= 1 << slot;
                    } else {
                        out.masks[layer][index] |= 1 << slot;
                    }
                    mask &= mask - 1;
                }
            }
        }
        out
    }
}

// Source coordinates are Z-up. Store both footprint rows and the slopes
// relative to the first corner, avoiding large world-space plane constants.
#[repr(C)]
#[derive(Default, Debug, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct WindShelter {
    decks: [[[f32; 4]; 3]; CAPACITY],
    cells: [[u32; SIDE]; SIDE],
}

impl WindShelter {
    pub(super) fn collect(spans: impl IntoIterator<Item = [Vec3; 4]>) -> Self {
        let mut out = Self::default();
        let mut slot = 0;
        for [a, b, c, d] in spans {
            let n = (b - a).cross(d - a);
            if n.z.abs() <= f32::EPSILON || !n.is_finite() || !c.is_finite() {
                continue;
            }
            out.decks[slot] = [
                [a.x, a.y, b.x, b.y],
                [c.x, c.y, d.x, d.y],
                [-n.x / n.z, -n.y / n.z, a.z, 0.],
            ];
            let lo = a.min(b).min(c).min(d);
            let hi = a.max(b).max(c).max(d);
            let center = (lo + hi) * 0.5;
            let reach = (hi - lo).truncate().max_element() * 0.5;
            visit_cells(center.x, center.y, reach, |row, col| out.cells[row][col] |= 1 << slot);
            slot += 1;
            if slot == CAPACITY {
                break;
            }
        }
        out
    }

    pub(super) fn ceiling(&self, point: Vec2, height: f32) -> f32 {
        let cell = (point / CELL).floor().as_ivec2();
        let mut mask = self.cells[cell.y as usize & (SIDE - 1)][cell.x as usize & (SIDE - 1)];
        let mut ceiling = f32::MAX;
        while mask != 0 {
            let [ab, cd, plane] = self.decks[mask.trailing_zeros() as usize];
            mask &= mask - 1;
            let [a, b, c, d] = [Vec2::new(ab[0], ab[1]), Vec2::new(ab[2], ab[3]),
                Vec2::new(cd[0], cd[1]), Vec2::new(cd[2], cd[3])].map(|v| v - point);
            let z = plane[2] - a.dot(Vec2::new(plane[0], plane[1]));
            if z <= height || z >= ceiling {
                continue;
            }
            let sides = [a.perp_dot(b), b.perp_dot(c), c.perp_dot(d), d.perp_dot(a)];
            if sides.iter().all(|&s| s >= 0.) || sides.iter().all(|&s| s <= 0.) {
                ceiling = z;
            }
        }
        ceiling
    }
}

fn visit_cells(x: f32, y: f32, reach: f32, mut visit: impl FnMut(usize, usize)) {
    let range = |v: f32| {
        let lo = ((v - reach) / CELL).floor() as i32;
        let hi = ((v + reach) / CELL).floor() as i32;
        lo..=hi.min(lo.saturating_add(SIDE as i32 - 1))
    };
    for row in range(y) {
        for col in range(x) {
            visit(row as usize & (SIDE - 1), col as usize & (SIDE - 1));
        }
    }
}

// Both particle and terrain shaders read this layout in source (Z-up) space.
#[repr(C)]
#[derive(Debug, Default, PartialEq, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ScatterLight {
    pub center_inv_range: [f32; 4],
    pub rgb: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Default, PartialEq, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct SurfacePulses {
    pub lights: [ScatterLight; CAPACITY],
    inner_radii: [f32; CAPACITY],
    cells: [[u32; SIDE]; SIDE],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GroundActivity {
    Undisturbed,
    Marked,
    Wake,
}

impl SurfacePulses {
    /// Query exactly the candidate masks read by ground_light and surface_flow.
    /// The enclosing square includes the edge cells of neighbouring chunks.
    pub(super) fn ground_activity(
        &self,
        wash: &super::airflow::WashSamples,
        lo: [f32; 2],
        hi: [f32; 2],
    ) -> GroundActivity {
        let center = (Vec2::from(lo) + Vec2::from(hi)) * 0.5;
        let radius = (Vec2::from(hi) - Vec2::from(lo)).max_element() * 0.5 + 0.1;
        let mut activity = GroundActivity::Undisturbed;
        visit_cells(center.x, center.y, radius, |r, c| {
            let wings = wash.cover.cells[r][c / 2] >> (WINGS * (c % 2));
            if wash.grid.cells[r][c] != [0; 4] || wings & 0xffff != 0 {
                activity = GroundActivity::Wake;
            } else if self.cells[r][c] != 0 && activity == GroundActivity::Undisturbed {
                activity = GroundActivity::Marked;
            }
        });
        activity
    }

    pub(crate) fn collect<'a>(
        lights: impl IntoIterator<Item = &'a crate::fx_list::DisplayDynamicLight>,
        eye: [f32; 3],
    ) -> Self {
        let mut field = Self::default();
        let mut scores = [0.; CAPACITY];
        let mut used = 0;
        for light in lights {
            let r = light.far_atten_end;
            let color = Vec3::from(light.color);
            let pos = Vec3::from(light.pos);
            if !light.enabled
                || !light.far_attenuation
                || !r.is_finite()
                || r <= 0.1
                || !light.far_atten_start.is_finite()
                || !pos.is_finite()
                || !color.is_finite()
                || color.max_element() <= 0.
            {
                continue;
            }
            // Approximate screen contribution only for overflow. Keep the
            // normal scene order and never change the simulation's light list.
            let score = color.max_element() / (1. + pos.distance_squared(eye.into()) / (r * r));
            let slot = if used < CAPACITY {
                used += 1;
                used - 1
            } else {
                let mut weakest = 0;
                for i in 1..CAPACITY {
                    if scores[i] < scores[weakest] {
                        weakest = i;
                    }
                }
                if score <= scores[weakest] {
                    continue;
                }
                weakest
            };
            scores[slot] = score;
            let age = light.decay_frames.saturating_sub(light.cur_decay_frames);
            field.inner_radii[slot] = light.far_atten_start;
            field.lights[slot] = ScatterLight {
                center_inv_range: pos.extend(r.recip()).to_array(),
                rgb: color.extend(age as f32).to_array(),
            };
        }
        field.index();
        field
    }

    pub(crate) fn index(&mut self) {
        self.cells = Default::default();
        for (i, light) in self.lights.iter().enumerate() {
            let [x, y, _, inv] = light.center_inv_range;
            if inv <= 0. {
                break;
            }
            visit_cells(x, y, inv.recip(), |row, col| self.cells[row][col] |= 1 << i);
        }
    }
}

/// World history never depends on these bounds. Only the local upload does.
#[derive(Clone, Copy)]
pub struct SurfaceView {
    projection: Mat4,
    margin: Vec2,
}

impl SurfaceView {
    pub fn new(projection: Mat4) -> Self {
        let span =
            |i| projection.row(i).truncate().length() + projection.row(3).truncate().length();
        Self {
            projection,
            margin: Vec2::new(span(0), span(1)),
        }
    }

    fn priority(self, center: Vec3, radius: f32) -> Option<f32> {
        let p = self.projection * center.extend(1.);
        let reach = self.margin * radius;
        let d = p.truncate().truncate().abs();
        if d.cmpgt(reach + Vec2::splat(p.w)).any() {
            return None;
        }
        let relative = d / (p.w.abs() + reach).max(Vec2::splat(0.001));
        let score = relative.length_squared();
        score.is_finite().then_some(score)
    }

    /// Favor rotor wash, then the closest screen-space disturbances. Keep
    /// stable order for equal scores and avoid allocating per visible unit.
    pub fn select(self, sources: impl IntoIterator<Item = [f32; 4]>) -> Sources {
        let mut selected = Sources::default();
        let mut scores = [f32::INFINITY; CAPACITY];
        let mut used = 0;
        for source @ [x, y, z, radius] in sources {
            if radius == 0. || !source.iter().all(|x| x.is_finite()) {
                continue;
            }
            // Include the whole column beneath a rotor, even when the rotor
            // itself is outside the view. Residual wash spreads to 1.62r.
            let drop = radius.max(0.) * 1.67;
            let Some(priority) = self.priority(Vec3::new(x, y - drop, z), drop.hypot(radius.abs() * 1.62))
                else { continue };
            let score = priority + if radius < 0. { 3. } else { 0. };
            if score >= scores[CAPACITY - 1] {
                continue;
            }
            let i = scores.partition_point(|&old| old <= score);
            used = (used + 1).min(CAPACITY);
            selected[i..used].rotate_right(1);
            scores[i..used].rotate_right(1);
            scores[i] = score;
            selected[i] = source;
        }
        // A pan may change priority, but must not reorder the same puffs
        // during alpha blending. Keep positive sources in the leading slots.
        selected[..used].sort_unstable_by(|a, b| {
            b[3].total_cmp(&a[3])
                .then_with(|| a[0].total_cmp(&b[0]))
                .then_with(|| a[2].total_cmp(&b[2]))
                .then_with(|| a[1].total_cmp(&b[1]))
        });
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_variants_consider_wrapped_lights_history_and_both_wing_cells() {
        let mut pulses = SurfacePulses::default();
        let mut wash = super::super::airflow::WashSamples::default();
        use GroundActivity::*;
        let hit = |p: &SurfacePulses, w: &super::super::airflow::WashSamples| {
            p.ground_activity(w, [-80., -90.], [-65., -75.])
        };
        assert_eq!(hit(&pulses, &wash), Undisturbed);
        pulses.cells[6][6] = 1;
        assert_eq!(hit(&pulses, &wash), Marked);
        wash.grid.cells[6][6][3] = 1 << 31;
        assert_eq!(hit(&pulses, &wash), Wake);
        wash.grid.cells[6][6][3] = 0;
        pulses.cells[6][6] = 0;
        wash.cover.cells[6][3] = 1 << 31;
        assert_eq!(hit(&pulses, &wash), Undisturbed);
        assert_eq!(pulses.ground_activity(&wash, [-64., -90.], [-55., -75.]), Wake);
        wash.cover.cells[6][3] = 1;
        assert_eq!(hit(&pulses, &wash), Wake);
        pulses.cells[6][7] = 1;
        wash.cover.cells[6][3] = 0;
        wash.grid.cells[6][6][0] = 1;
        assert_eq!(pulses.ground_activity(&wash, [-80., -90.], [-55., -75.]), Wake);
    }

    #[test]
    fn cover_filters_remote_geometry_and_indexes_each_source_independently() {
        use generals_sim::airflow::{AirObstacle, WingWake};
        let view = SurfaceView::new(Mat4::from_scale(Vec3::splat(0.001)));
        let mut live = Sources::default();
        live[0] = [100., 25., 0., 30.];
        live[1] = [-100., 25., 0., 30.];
        let mut history = [Sources::default(); 3];
        history[2][0] = live[1];
        let wall = AirObstacle {
            center: Vec3::new(-105., 10., 0.), half: Vec3::new(1., 10., 8.),
            axis: Vec2::X, round: false,
        };
        let wing = WingWake::new(Vec3::new(-80., 30., 0.), Vec3::X * 100., 16.).unwrap();
        let distant = AirObstacle { center: Vec3::splat(850.), ..wall };
        let walls = std::iter::repeat_n(distant, 60).chain([wall]);
        let cover = SurfaceCover::collect(view, &live, &history, [wing].into_iter(), walls);
        assert_eq!(cover.masks[0][0], 0);
        assert_eq!(cover.masks[0][1], 1);
        assert_eq!(cover.masks[3][0], 1);
        assert_eq!(cover.wing_masks[0], 1);
        // Wake bounds span cells -3 and -2. These wrap to slots 5 and 6,
        // on opposite halves of consecutive words.
        assert_eq!(cover.cells[0][2], 1 << 16);
        assert_eq!(cover.cells[0][3], 1);
        assert_eq!(cover.cells[0][0], 0);
    }

    #[test]
    fn pulses_cover_negative_boundaries_and_both_ends_of_the_mask() {
        use crate::fx_list::{DisplayLightPulse, DisplayLightScene};
        let mut scene = DisplayLightScene::default();
        for i in 0..CAPACITY {
            assert!(scene.create_pulse(DisplayLightPulse {
                pos: [i as f32 * 64. - 1024., -64., 8.],
                color: [0.2, 0.5, 1.],
                inner_radius: 10.,
                outer_radius: 20.,
                increase_frames: 0,
                decay_frames: 10,
            }));
        }
        let field = SurfacePulses::collect(scene.lights(), [0.; 3]);
        for (i, light) in scene.lights().iter().enumerate() {
            let x = (light.pos[0] / CELL) as i32;
            for row in [6, 7] {
                for col in [x - 1, x] {
                    assert_ne!(field.cells[row][col as usize & 7] & (1 << i), 0);
                }
            }
        }
        assert_eq!(field.cells[0], [0; SIDE]);
    }

    #[test]
    fn a_pan_changes_priority_without_reordering_visible_dust() {
        let view = |x| {
            SurfaceView::new(
                Mat4::from_scale(Vec3::splat(0.01)) * Mat4::from_translation(Vec3::X * x),
            )
        };
        let sources = [
            [-70., 24., 0., 30.],
            [70., 24., 0., 30.],
            [0., 0., 0., -16.],
        ];
        let first = view(-50.).select(sources);
        assert_eq!(&first[..3], &sources);
        assert_eq!(first, view(50.).select(sources));
    }

    #[test]
    fn every_in_range_source_survives_cell_edges_and_hash_wrap() {
        let sources =
            std::array::from_fn(|i| [i as f32 * 65. - 1024., 20., 384. - i as f32 * 72., 58.]);
        let mut grid = FlowGrid::default();
        grid.index(3, &sources, 1.62);
        for (i, [x, _, z, r]) in sources.into_iter().enumerate() {
            for angle in 0..64 {
                let p = Vec2::new(x, z) + Vec2::from_angle(angle as f32 * 0.1) * (r * 1.619);
                let masks = grid.candidates(p);
                assert_ne!(masks[3] & (1 << i), 0);
                assert_eq!(masks[..3], [0; 3]);
                assert_ne!(masks[3], u32::MAX);
            }
        }
    }
}
