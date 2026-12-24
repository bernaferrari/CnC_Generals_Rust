//! Enhanced ground relief: the shape a fight leaves in the ground.
//!
//! Blasts dig a shallow bowl with a thrown-up rim; repeated tracked and
//! wheeled travel wears twin ruts. Like the rest of the environment field
//! this is presentation memory: it is never read by the simulation, never
//! saved and never enters the logic CRC, so pathing, heights and line of
//! sight stay exactly retail. (Retail only reshapes the heightmap through
//! the `createCraterInTerrain` script action.) The terrain shader sinks the
//! mesh by the bowl and relights the surface with the relief's normal.
//!
//! All updates are plain arithmetic on the events the field already
//! receives, so two clients that observe the same world agree exactly.
//! Coordinates are the field's ground plane (world x, z).

use crate::material::Material;
use glam::Vec2;

/// Ground resolution of the relief in world units (half a heightmap cell).
pub const RELIEF_CELL: f32 = 5.;
/// Span of the signed crater channel on the GPU, world units.
pub const CRATER_RANGE: f32 = 8.;
/// Span of the rut channel on the GPU, world units.
pub const RUT_RANGE: f32 = 2.;
/// Deepest bowl repeated blasts can dig, world units.
const MAX_BOWL: f32 = 5.;
/// Highest rim repeated blasts can throw up, world units.
const MAX_RIM: f32 = 1.5;
/// Deepest rut repeated travel can wear, world units.
const MAX_RUT: f32 = 1.2;
/// Seconds for a rut to relax to half its depth. Craters stay.
const RUT_HALF_LIFE: f32 = 600.;
/// Seconds of observed time between rut relaxation sweeps.
const RELAX_STEP: f32 = 1.;

/// Soft ground deforms, rock and pavement barely mark, water never holds a shape.
pub fn yielding(material: Material) -> f32 {
    match material {
        Material::Water => 0.,
        m => (1. - m.props().hardness).clamp(0., 1.),
    }
}

/// Crater cross-section at `d` = distance / crater radius, in units of the
/// bowl depth: a smooth bowl that reaches zero just inside the radius and
/// a low rim of thrown soil that fades out by 1.6 radii.
pub fn crater_profile(d: f32) -> f32 {
    let d = d.abs();
    let bowl = if d < 1. { -(1. - d * d).powi(2) } else { 0. };
    let rim = if d < 1.6 {
        let t = (d - 1.) / 0.27;
        0.24 * (-t * t).exp() * (1. - (d / 1.6).powi(8))
    } else {
        0.
    };
    bowl + rim
}

/// Bowl depth of one blast in world units before the ground's yield.
/// `radius` is the scorch radius, `energy` the field's blast energy.
pub fn bowl_depth(radius: f32, energy: f32) -> f32 {
    ((0.05 * radius + 0.8) * energy.clamp(0., 2.)).min(3.5)
}

#[derive(Clone, Debug, Default)]
pub struct GroundRelief {
    origin: Vec2,
    cols: usize,
    rows: usize,
    /// Signed height offset, negative in a bowl. Allocated on first use.
    crater: Vec<f32>,
    /// Rut depth, >= 0.
    rut: Vec<f32>,
    /// Revision that last changed each row, for partial uploads.
    row_revision: Vec<u64>,
    revision: u64,
    /// One entry per nonzero depression. Widely separated convoys must
    /// never schedule the untouched ground between their tracks.
    active_ruts: Vec<usize>,
    relax_clock: f32,
}

impl GroundRelief {
    pub fn new(origin: Vec2, width: f32, depth: f32) -> Self {
        let cells = |v: f32| if v.is_finite() && v > 0. { ((v / RELIEF_CELL).ceil() as usize).max(1) } else { 1 };
        Self { origin, cols: cells(width), rows: cells(depth), ..Default::default() }
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    pub fn origin(&self) -> Vec2 {
        self.origin
    }

    /// Nothing has marked the ground yet; the GPU binds a neutral word.
    pub fn is_empty(&self) -> bool {
        self.crater.is_empty()
    }

    /// Changes whenever any cell changes.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn allocate(&mut self) {
        if self.crater.is_empty() {
            let n = self.cols * self.rows;
            self.crater = vec![0.; n];
            self.rut = vec![0.; n];
            self.row_revision = vec![0; self.rows];
        }
    }

    fn stamp(&mut self, r0: usize, r1: usize) {
        self.revision += 1;
        self.row_revision[r0..=r1].fill(self.revision);
    }

    fn cell_center(&self, col: usize, row: usize) -> Vec2 {
        self.origin + Vec2::new(col as f32 + 0.5, row as f32 + 0.5) * RELIEF_CELL
    }

    /// Inclusive cell rectangle whose centres may lie within `reach`.
    fn window(&self, center: Vec2, reach: f32) -> Option<[usize; 4]> {
        if !center.is_finite() || !reach.is_finite() || reach <= 0. {
            return None;
        }
        let lo = ((center - reach - self.origin) / RELIEF_CELL).floor();
        let hi = ((center + reach - self.origin) / RELIEF_CELL).floor();
        if hi.x < 0. || hi.y < 0. || lo.x >= self.cols as f32 || lo.y >= self.rows as f32 {
            return None;
        }
        Some([
            lo.x.max(0.) as usize,
            lo.y.max(0.) as usize,
            (hi.x as usize).min(self.cols - 1),
            (hi.y as usize).min(self.rows - 1),
        ])
    }

    /// Reconstruct a fresh fine surface from saved simulation heights.
    /// Each sparse sample contributes one bilinear tent, with no new heat.
    pub(super) fn restore(&mut self, samples: impl Iterator<Item = (Vec2, f32)>) {
        use super::landscape::SPAN;
        debug_assert!(self.is_empty());
        for (at, height) in samples {
            let Some([x0, z0, x1, z1]) = self.window(at, SPAN) else { continue };
            self.allocate();
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let weight = (Vec2::ONE - (self.cell_center(x, z) - at).abs() / SPAN).max(Vec2::ZERO);
                    self.crater[z * self.cols + x] += height * weight.x * weight.y;
                }
            }
        }
        if !self.is_empty() {
            self.stamp(0, self.rows - 1);
        }
    }

    /// Dig the bowl of one blast. Repeated hits deepen it toward `MAX_BOWL`
    /// with diminishing returns instead of boring a shaft.
    pub fn crater(&mut self, center: Vec2, radius: f32, energy: f32, mut ground: impl FnMut(Vec2) -> Material) {
        self.crater_where(center, radius, energy, |p| Some(ground(p)));
    }

    pub(super) fn crater_where(
        &mut self, center: Vec2, radius: f32, energy: f32,
        mut ground: impl FnMut(Vec2) -> Option<Material>,
    ) {
        let depth = bowl_depth(radius, energy);
        let radius = 0.8 * radius;
        if depth <= 0. || depth.is_nan() || radius <= 1. || radius.is_nan() {
            return;
        }
        let Some([c0, r0, c1, r1]) = self.window(center, 1.6 * radius) else { return };
        self.allocate();
        let mut changed = false;
        for row in r0..=r1 {
            for col in c0..=c1 {
                let p = self.cell_center(col, row);
                let shape = crater_profile(p.distance(center) / radius);
                if shape == 0. {
                    continue;
                }
                let Some(material) = ground(p) else { continue };
                let give = yielding(material);
                if give <= 0. {
                    continue;
                }
                let i = row * self.cols + col;
                let h = self.crater[i];
                let dh = depth * give * shape;
                let room = if dh < 0. { 1. - (-h).max(0.) / MAX_BOWL } else { 1. - h.max(0.) / MAX_RIM };
                let next = (h + dh * room.max(0.)).clamp(-MAX_BOWL, MAX_RIM);
                if next != h {
                    self.crater[i] = next;
                    changed = true;
                }
            }
        }
        if changed {
            self.stamp(r0, r1);
        }
    }

    /// Wear the twin ruts of a hull rolling along `direction` (unit, ground
    /// plane) for `amount` = pace x seconds. Wet ground gives more.
    pub fn wear(
        &mut self, center: Vec2, direction: Vec2, radius: f32, amount: f32,
        mut ground: impl FnMut(Vec2) -> (Material, f32),
    ) {
        let along = direction.normalize_or_zero();
        if along == Vec2::ZERO
            || amount <= 0.
            || amount.is_nan()
            || radius <= 0.
            || radius.is_nan()
        {
            return;
        }
        let across = along.perp();
        let track = 0.55 * radius;
        let width = (0.16 * radius).max(2.);
        let length = 0.5 * radius;
        let Some([c0, r0, c1, r1]) = self.window(center, track + 2. * width) else { return };
        self.allocate();
        let mut changed = false;
        for row in r0..=r1 {
            for col in c0..=c1 {
                let p = self.cell_center(col, row);
                let d = p - center;
                let (a, c) = (d.dot(along) / length, d.dot(across));
                if a.abs() >= 1. {
                    continue;
                }
                let groove = |offset: f32| {
                    let t = (c - offset) / width;
                    (-t * t).exp()
                };
                let w = (1. - a * a) * (groove(track) + groove(-track));
                if w < 1.0e-3 {
                    continue;
                }
                let (material, wetness) = ground(p);
                let give = yielding(material) * (1. + 0.6 * wetness.clamp(0., 1.));
                let i = row * self.cols + col;
                let r = self.rut[i];
                let next = (r + 0.35 * amount * give * w * (1. - r / MAX_RUT)).clamp(0., MAX_RUT);
                if next != r {
                    if r == 0. {
                        self.active_ruts.push(i);
                    }
                    self.rut[i] = next;
                    changed = true;
                }
            }
        }
        if changed {
            self.stamp(r0, r1);
        }
    }

    /// Ruts relax slowly once traffic stops; craters keep their shape.
    pub fn advance(&mut self, dt: f32) {
        if self.active_ruts.is_empty() || dt <= 0. || dt.is_nan() {
            return;
        }
        self.relax_clock += dt;
        if self.relax_clock < RELAX_STEP {
            return;
        }
        let k = 0.5f32.powf(self.relax_clock / RUT_HALF_LIFE);
        self.relax_clock = 0.;
        self.revision += 1;
        self.active_ruts.retain(|&i| {
            self.row_revision[i / self.cols] = self.revision;
            let depth = &mut self.rut[i];
            *depth *= k;
            if *depth < 1.0e-3 { *depth = 0.; }
            *depth != 0.
        });
    }

    /// Net height offset (bowl and rim minus rut) at a cell, clamped to the grid.
    fn cell_height(&self, col: i64, row: i64) -> f32 {
        let c = col.clamp(0, self.cols as i64 - 1) as usize;
        let r = row.clamp(0, self.rows as i64 - 1) as usize;
        let i = r * self.cols + c;
        self.crater[i] - self.rut[i]
    }

    /// Bilinear between cell centres, matching `relief_height` in the shader.
    pub fn height_at(&self, p: Vec2) -> f32 {
        if self.is_empty() {
            return 0.;
        }
        let g = (p - self.origin) / RELIEF_CELL - 0.5;
        let base = g.floor();
        let f = g - base;
        let (c, r) = (base.x as i64, base.y as i64);
        let near = self.cell_height(c, r) * (1. - f.x) + self.cell_height(c + 1, r) * f.x;
        let far = self.cell_height(c, r + 1) * (1. - f.x) + self.cell_height(c + 1, r + 1) * f.x;
        near * (1. - f.y) + far * f.y
    }

    /// Ground-plane gradient by central differences, matching the shader.
    pub fn slope_at(&self, p: Vec2) -> Vec2 {
        let h = RELIEF_STEP;
        Vec2::new(
            self.height_at(p + Vec2::X * h) - self.height_at(p - Vec2::X * h),
            self.height_at(p + Vec2::Y * h) - self.height_at(p - Vec2::Y * h),
        ) / (2. * h)
    }

    /// Rows changed after revision `since`, as inclusive contiguous ranges.
    pub fn changed_rows(&self, since: u64) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (row, &rev) in self.row_revision.iter().enumerate() {
            if rev > since {
                match out.last_mut() {
                    Some((_, end)) if *end + 1 == row => *end = row,
                    _ => out.push((row, row)),
                }
            }
        }
        out
    }

    /// One word per cell for rows `r0..=r1`: `pack2x16snorm(crater / CRATER_RANGE, rut / RUT_RANGE)`.
    pub fn packed_rows(&self, r0: usize, r1: usize) -> Vec<u32> {
        if self.is_empty() {
            return Vec::new();
        }
        let r1 = r1.min(self.rows - 1);
        (r0 * self.cols..(r1 + 1) * self.cols)
            .map(|i| pack2x16snorm(self.crater[i] / CRATER_RANGE, self.rut[i] / RUT_RANGE))
            .collect()
    }
}

/// Finite-difference step for relief normals, world units.
pub const RELIEF_STEP: f32 = 0.75 * RELIEF_CELL;
/// Deepest the terrain mesh itself sinks into a bowl or rut, world units.
/// Rims never raise it. Mirrors `RELIEF_MAX_SINK` in `ground_relief.wgsl`.
pub const RELIEF_MAX_SINK: f32 = 2.;

/// WGSL `unpack2x16snorm`.
pub fn unpack2x16snorm(word: u32) -> (f32, f32) {
    let s = |v: u32| (f32::from(v as u16 as i16) / 32767.).max(-1.);
    (s(word & 0xffff), s(word >> 16))
}

impl GroundRelief {
    /// Net height of one cell as the GPU sees it: the uploaded snorm word
    /// decoded with the shader's ranges (`relief_cell` in the shader).
    fn uploaded_cell_height(&self, col: i64, row: i64) -> f32 {
        let c = col.clamp(0, self.cols as i64 - 1) as usize;
        let r = row.clamp(0, self.rows as i64 - 1) as usize;
        let i = r * self.cols + c;
        let (crater, rut) = unpack2x16snorm(pack2x16snorm(self.crater[i] / CRATER_RANGE, self.rut[i] / RUT_RANGE));
        crater * CRATER_RANGE - rut * RUT_RANGE
    }

    /// How far the terrain mesh is drawn below its logic height at `p`
    /// (zero or negative): the CPU twin of `relief_sink` in the shader, on
    /// the same quantized words, so whatever rests on the ground can be
    /// drawn on the dented surface instead of above it.
    pub fn sink_at(&self, p: Vec2) -> f32 {
        if self.is_empty() || !p.is_finite() {
            return 0.;
        }
        let g = (p - self.origin) / RELIEF_CELL - 0.5;
        let base = g.floor();
        let f = g - base;
        let (c, r) = (base.x as i64, base.y as i64);
        let mix = |a: f32, b: f32, t: f32| a * (1. - t) + b * t;
        let near = mix(self.uploaded_cell_height(c, r), self.uploaded_cell_height(c + 1, r), f.x);
        let far = mix(self.uploaded_cell_height(c, r + 1), self.uploaded_cell_height(c + 1, r + 1), f.x);
        mix(near, far, f.y).clamp(-RELIEF_MAX_SINK, 0.)
    }
}

/// WGSL `pack2x16snorm`.
pub fn pack2x16snorm(a: f32, b: f32) -> u32 {
    let s = |v: f32| ((0.5 + v.clamp(-1., 1.) * 32767.).floor() as i16 as u16) as u32;
    s(a) | (s(b) << 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn soil(_: Vec2) -> Material {
        Material::Soil
    }

    #[test]
    fn crater_profile_is_a_bowl_with_a_low_rim_and_compact_support() {
        assert!((crater_profile(0.) + 1.).abs() < 1.0e-5);
        assert!(crater_profile(0.5) < -0.5);
        let rim = (0..200).map(|i| crater_profile(0.8 + i as f32 * 0.004)).fold(f32::MIN, f32::max);
        assert!(rim > 0.1 && rim < 0.3, "rim {rim}");
        assert_eq!(crater_profile(1.6), 0.);
        assert_eq!(crater_profile(3.), 0.);
        // Continuous where the bowl ends.
        assert!((crater_profile(0.999) - crater_profile(1.001)).abs() < 0.01);
    }

    #[test]
    fn a_blast_digs_a_bowl_and_rim_in_soft_ground_only() {
        let mut relief = GroundRelief::new(Vec2::ZERO, 200., 200.);
        assert!(relief.is_empty());
        assert_eq!(relief.height_at(Vec2::splat(100.)), 0.);
        let c = Vec2::splat(100.);
        relief.crater(c, 20., 1., soil);
        let centre = relief.height_at(c);
        assert!(centre < -1.0 && centre > -3.5, "centre {centre}");
        let rim = relief.height_at(c + Vec2::X * 16.);
        assert!(rim > 0., "rim {rim}");
        assert_eq!(relief.height_at(c + Vec2::X * 40.), 0.);
        // Slopes point out of the bowl on its flank.
        assert!(relief.slope_at(c + Vec2::X * 8.).x > 0.);

        let mut rock = GroundRelief::new(Vec2::ZERO, 200., 200.);
        rock.crater(c, 20., 1., |_| Material::Stone);
        assert!(rock.height_at(c) > 0.2 * centre, "stone barely dents");
        let mut sea = GroundRelief::new(Vec2::ZERO, 200., 200.);
        sea.crater(c, 20., 1., |_| Material::Water);
        assert_eq!(sea.height_at(c), 0.);
        assert_eq!(sea.revision(), 0);
    }

    #[test]
    fn repeated_blasts_deepen_with_diminishing_returns() {
        let mut relief = GroundRelief::new(Vec2::ZERO, 200., 200.);
        let c = Vec2::splat(100.);
        let mut last = 0.;
        let mut steps = Vec::new();
        for _ in 0..40 {
            relief.crater(c, 30., 1.5, |_| Material::Sand);
            let h = relief.height_at(c);
            steps.push(last - h);
            last = h;
        }
        assert!(last >= -MAX_BOWL && last < -4., "{last}");
        assert!(steps[0] > steps[5] && steps[5] > steps[30]);
    }

    #[test]
    fn travel_wears_twin_ruts_that_saturate_and_relax() {
        let mut relief = GroundRelief::new(Vec2::ZERO, 200., 200.);
        let ground = |_| (Material::Soil, 0.);
        let radius = 15.;
        for step in 0..120 {
            let x = 40. + step as f32;
            relief.wear(Vec2::new(x, 100.), Vec2::X, radius, 0.5 / 30., ground);
        }
        let groove = relief.height_at(Vec2::new(100., 100. + 0.55 * radius));
        let between = relief.height_at(Vec2::new(100., 100.));
        let beside = relief.height_at(Vec2::new(100., 130.));
        assert!(groove < -0.02, "groove {groove}");
        assert!(between > groove && beside == 0.);
        // Many passes approach but never exceed the cap.
        for _ in 0..400 {
            for step in 0..60 {
                relief.wear(Vec2::new(70. + step as f32, 100.), Vec2::X, radius, 1. / 30., ground);
            }
        }
        let worn = relief.height_at(Vec2::new(100., 100. + 0.55 * radius));
        assert!(worn < -0.8 && worn >= -MAX_RUT, "{worn}");
        let rev = relief.revision();
        relief.advance(0.5);
        assert_eq!(relief.revision(), rev, "relaxation sweeps once per second");
        relief.advance(RUT_HALF_LIFE - 0.5);
        let relaxed = relief.height_at(Vec2::new(100., 100. + 0.55 * radius));
        assert!((relaxed - 0.5 * worn).abs() < 0.02, "{relaxed} vs {worn}");
        // A crater keeps its shape while ruts relax.
        relief.crater(Vec2::splat(40.), 20., 1., soil);
        let bowl = relief.height_at(Vec2::splat(40.));
        relief.advance(10. * RUT_HALF_LIFE);
        assert_eq!(relief.height_at(Vec2::splat(40.)), bowl);
    }

    #[test]
    fn distant_convoys_do_not_wake_rows_between_them() {
        let mut field = GroundRelief::new(Vec2::ZERO, 160., 4096.);
        for _ in 0..3 {
            for z in [32., 4000.] {
                field.wear(Vec2::new(80., z), Vec2::X, 16., 1., |_| (Material::Soil, 0.));
            }
        }
        assert_eq!(field.active_ruts.len(), field.rut.iter().filter(|&&r| r > 0.).count());
        let before = field.revision();
        field.advance(RUT_HALF_LIFE);
        let rows = field.changed_rows(before);
        assert!(rows.len() >= 2);
        assert!(rows.iter().all(|&(a, b)| b < 20 || a > 770));
        field.advance(30. * RUT_HALF_LIFE);
        assert!(field.active_ruts.is_empty());
        let quiet = field.revision();
        field.advance(RUT_HALF_LIFE);
        assert_eq!(quiet, field.revision());
    }

    #[test]
    fn wet_soft_ground_ruts_deeper_than_dry() {
        let run = |wet: f32| {
            let mut relief = GroundRelief::new(Vec2::ZERO, 100., 100.);
            for step in 0..30 {
                relief.wear(Vec2::new(30. + step as f32, 50.), Vec2::X, 12., 1. / 30., |_| (Material::Soil, wet));
            }
            relief.height_at(Vec2::new(45., 50. + 0.55 * 12.))
        };
        assert!(run(1.) < run(0.));
    }

    #[test]
    fn identical_events_produce_identical_relief() {
        let build = || {
            let mut relief = GroundRelief::new(Vec2::new(-30., 10.), 300., 160.);
            relief.crater(Vec2::new(50., 70.), 25., 1.2, soil);
            relief.wear(Vec2::new(20., 40.), Vec2::new(0.6, 0.8), 14., 0.05, |_| (Material::Turf, 0.3));
            relief.advance(2.);
            relief.packed_rows(0, usize::MAX)
        };
        assert_eq!(build(), build());
    }

    /// `sink_at` decodes exactly what the GPU decodes: rebuild the shader's
    /// `relief_sink` from the uploaded words and compare bit for bit.
    #[test]
    fn sink_matches_the_shader_on_uploaded_words() {
        let mut relief = GroundRelief::new(Vec2::new(-12., 7.), 160., 140.);
        assert_eq!(relief.sink_at(Vec2::splat(60.)), 0.);
        for _ in 0..3 {
            relief.crater(Vec2::new(60., 70.), 22., 1.3, soil);
        }
        relief.wear(Vec2::new(20., 30.), Vec2::new(0.6, 0.8), 14., 2., |_| (Material::Soil, 0.5));
        let (cols, rows) = relief.dimensions();
        let words = relief.packed_rows(0, rows - 1);
        let shader_sink = |p: Vec2| {
            let cell = |c: i64, r: i64| {
                let (c, r) = (c.clamp(0, cols as i64 - 1) as usize, r.clamp(0, rows as i64 - 1) as usize);
                let (a, b) = unpack2x16snorm(words[r * cols + c]);
                a * CRATER_RANGE - b * RUT_RANGE
            };
            let g = (p - relief.origin()) / RELIEF_CELL - 0.5;
            let base = g.floor();
            let f = g - base;
            let (c, r) = (base.x as i64, base.y as i64);
            let near = cell(c, r) * (1. - f.x) + cell(c + 1, r) * f.x;
            let far = cell(c, r + 1) * (1. - f.x) + cell(c + 1, r + 1) * f.x;
            (near * (1. - f.y) + far * f.y).clamp(-RELIEF_MAX_SINK, 0.)
        };
        let mut deepest = 0f32;
        for i in 0..400 {
            let p = Vec2::new(-20. + (i % 20) as f32 * 9.3, (i / 20) as f32 * 7.7);
            let sink = relief.sink_at(p);
            assert_eq!(sink.to_bits(), shader_sink(p).to_bits(), "{p}");
            assert!((sink - relief.height_at(p).clamp(-RELIEF_MAX_SINK, 0.)).abs() < 1.0e-3);
            deepest = deepest.min(sink);
        }
        assert_eq!(relief.sink_at(Vec2::new(60., 70.)), -RELIEF_MAX_SINK);
        assert!(deepest < -1.);
        // Rims never lift anything.
        assert!(relief.height_at(Vec2::new(60. + 16., 70.)) > 0.);
        assert_eq!(relief.sink_at(Vec2::new(60. + 16., 70.)), 0.);
        assert_eq!(unpack2x16snorm(0x8001_7fff), (1., -1.));
        assert_eq!(unpack2x16snorm(0x8000_0000).1, -1.);
    }

    #[test]
    fn changed_rows_and_packing_cover_only_what_moved() {
        let mut relief = GroundRelief::new(Vec2::ZERO, 100., 100.);
        relief.crater(Vec2::splat(50.), 10., 1., soil);
        let rows = relief.changed_rows(0);
        assert_eq!(rows.len(), 1);
        let (r0, r1) = rows[0];
        assert!(r0 > 0 && r1 < 19);
        assert!(relief.changed_rows(relief.revision()).is_empty());
        let words = relief.packed_rows(r0, r1);
        assert_eq!(words.len(), (r1 - r0 + 1) * 20);
        assert_eq!(pack2x16snorm(0., 0.), 0);
        assert_eq!(pack2x16snorm(1., -1.), 0x8001_7fff);
        assert_eq!(pack2x16snorm(-0.5, 0.25) & 0xffff, (-16383i16) as u16 as u32);
    }
}
