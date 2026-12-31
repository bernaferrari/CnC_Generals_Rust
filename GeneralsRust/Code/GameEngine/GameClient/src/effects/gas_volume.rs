//! Smoke, dust, steam and fire as one ray-marched medium.
//!
//! Sprites that overlap stay two sprites. Here every soft effect becomes a
//! body of gas in a single density field, so neighbouring blasts share one
//! surface, block each other's sunlight and cast one shadow. The pass draws
//! into the reduced-resolution target owned by [`super::volumetric_pass`] and
//! reuses its depth proxy and depth-aware upsample.
//!
//! Cost is bounded: at most [`MAX_BODIES`] bodies per frame (small ones are
//! joined first), a 32x32 screen grid of body masks, and up to 32 steps along
//! the stretch of each ray that crosses gas. Frames without gas do nothing.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3, Vec4};
use std::collections::HashMap;

use super::volumetric_pass::VolumeCoverage;
use super::{FieldShader, ParticleShaderType, ParticleUniforms, ParticleVertex};

pub(super) const MAX_BODIES: usize = 1024;
const WORDS: usize = MAX_BODIES / 32;
const TILES: usize = 32 * 32;
// Two summaries per tile, naming the nonempty view and shadow words, followed
// by those words.
const TILE_WORDS: usize = 2 + 2 * WORDS;
const SUN_BINS: usize = 128;
const BIN_WORDS: usize = 1 + WORDS;
const MASK_WORDS: usize = TILES * TILE_WORDS + 2 * SUN_BINS * BIN_WORDS;

fn index_gas_tiles(tiles: &mut [u32]) {
    for tile in tiles.chunks_exact_mut(TILE_WORDS) {
        let (summaries, words) = tile.split_at_mut(2);
        for (summary, words) in summaries.iter_mut().zip(words.chunks_exact(WORDS)) {
            *summary = words.iter().enumerate().fold(0, |sum, (i, word)| sum | u32::from(*word != 0) << i);
        }
    }
}

// Project on two axes perpendicular to sunlight. Every point on a shadow
// ray has the same two coordinates. Intersecting these masks with the
// screen tile keeps the original body order and the original shadow reach.
fn index_sun(bins: &mut [u32], bodies: &[RayBody], eye: Vec3, sun: Vec3) {
    let horizontal = Vec3::new(-sun.y, sun.x, 0.);
    let axes = [(horizontal, 16.), (sun.cross(horizontal), 8.)];
    for (bank, (axis, width)) in bins.chunks_exact_mut(SUN_BINS * BIN_WORDS).zip(axes) {
        // Clamp outliers into the edge bins on both CPU and GPU. At zenith
        // both axes collapse, leaving the screen mask as the only filter.
        let bin = |x: f32| ((SUN_BINS / 2) as f32 + x / width).clamp(0., (SUN_BINS - 1) as f32) as usize;
        for (id, b) in bodies.iter().enumerate() {
            let center = (Vec3::from_slice(&b.center) - eye).dot(axis);
            let radius = b.shape[0] + b.center[3];
            let extent = if b.axis[3] > 0. {
                // Include the blended ends of a trail as well as its width.
                b.axis[3] + 2. * b.shape[0]
            } else {
                // Support of the same ellipsoid used by cast_light, including rings.
                (axis * Vec3::new(radius, radius, b.shape[1])).length()
            };
            // One world unit of slack covers rounding at bin boundaries.
            for i in bin(center - extent - 1.)..=bin(center + extent + 1.) {
                let offset = i * BIN_WORDS;
                bank[offset] |= 1 << (id / 32);
                bank[offset + 1 + id / 32] |= 1 << (id % 32);
            }
        }
    }
}

const NOISE: u32 = 64;
const NOISE_MIPS: u32 = 4;

/// Light for this frame. Vectors are in particle space, Z up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GasLight {
    pub to_sun: Vec3,
    pub night: bool,
    pub time: f32,
}

/// Gas requested for one prepared frame.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct GasFrame {
    pub light: GasLight,
    pub bodies: Vec<GasBody>,
    /// Explosions the rest of the air has to make way for.
    pub blows: Vec<super::gas_blow::Blow>,
}

impl GasFrame {
    pub(super) fn new(light: GasLight) -> Self { Self { light, bodies: Vec::new(), blows: Vec::new() } }

    /// State how long everything added since `first` has been in the air.
    pub(super) fn aged(&mut self, first: usize, seconds: f32) {
        for body in self.bodies.iter_mut().skip(first).filter(|b| b.age == 0.) { body.age = seconds; }
    }

    /// The one place where gas from different sources meets.
    pub(super) fn settle(&mut self) { super::gas_blow::blow(&mut self.bodies, &mut self.blows); }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GasKind {
    Smoke,
    Dust,
    /// Toxins and mist that cling to the ground.
    Haze,
    /// Charged dust. The ground itself shows it, so its puddle art never draws.
    Fallout,
    /// A flat ring sprite: the shock lifting dust, or a ring of fire.
    Ring { burning: bool },
    /// A lens flare that stood in for an explosion.
    Flash,
    /// A tongue of standing fire, taller than it is wide.
    Flame,
    Fire,
}

impl GasKind {
    /// What a sprite batch depicts, from its field or its original artwork.
    pub(super) fn of(shader: ParticleShaderType, field: FieldShader, artwork: &str, flat: bool) -> Option<Self> {
        let art = |names: &[&str]| {
            names.iter().any(|name| artwork.get(..name.len()).is_some_and(|s| s.eq_ignore_ascii_case(name)))
        };
        if flat && art(&["EXFireRing", "EXShockWav"]) {
            return Some(Self::Ring { burning: art(&["EXFireRing"]) });
        }
        if shader == ParticleShaderType::Additive && !flat && art(&["EXLnzFlar"]) {
            return Some(Self::Flash);
        }
        match (shader, field) {
            (ParticleShaderType::Alpha, FieldShader::Plume { .. } | FieldShader::Column | FieldShader::Crown) => {
                Some(Self::Smoke)
            }
            (_, FieldShader::Mist { .. }) => Some(Self::Haze),
            (_, FieldShader::Radiance { .. }) => Some(Self::Fallout),
            (ParticleShaderType::Alpha, FieldShader::Puff { .. }) => Some(if flat { Self::Haze } else { Self::Smoke }),
            (ParticleShaderType::Additive, FieldShader::Flame { .. }) => Some(Self::Flame),
            (ParticleShaderType::Alpha, FieldShader::DustFront) => Some(Self::Dust),
            (ParticleShaderType::Additive, FieldShader::Fireball | FieldShader::Burst { .. }) => Some(Self::Fire),
            (ParticleShaderType::Alpha, FieldShader::Classic) => {
                art(&["EXCloud0", "EXSmokePuf", "EXSmokNew", "EXRedSmokePuff"]).then_some(Self::Smoke)
            }
            (ParticleShaderType::Additive, FieldShader::Classic) => {
                art(&["EXexplo0", "EXFireball0"]).then_some(Self::Fire)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Zeroable)]
pub(super) struct GasBody {
    pub center: [f32; 3],
    /// Major radius of a torus around Z; zero for an ellipsoid.
    pub ring: f32,
    pub radius: f32,
    pub height: f32,
    /// Optical depth per world unit.
    pub density: f32,
    pub heat: f32,
    pub tint: [f32; 3],
    /// 0 holds solid billows together, 1 tears them into wisps.
    pub torn: f32,
    /// Radians rolled around the torus tube.
    pub roll: f32,
    /// Share of the noise that travels with the body.
    pub carry: f32,
    /// Seconds this gas has been in the air. Zero for gas that answers to
    /// nothing but its source.
    pub age: f32,
    /// Unit axis and half length of one piece of a smoke trail. A half length
    /// of zero is an ellipsoid or a torus.
    pub axis: [f32; 4],
}

/// A body as the shader reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct RayBody {
    center: [f32; 4],
    shape: [f32; 4],
    tint: [f32; 4],
    motion: [f32; 4],
    axis: [f32; 4],
}

impl From<&GasBody> for RayBody {
    fn from(b: &GasBody) -> Self {
        let four = |[x, y, z]: [f32; 3], w| [x, y, z, w];
        Self {
            center: four(b.center, b.ring),
            shape: [b.radius, b.height, b.density, b.heat],
            tint: four(b.tint, b.torn),
            motion: [b.roll, b.carry, b.radius.recip(), b.height.recip()],
            axis: b.axis,
        }
    }
}

/// `torn` of heavy vapour, which the shader folds and lights in its own way.
pub(super) const VAPOUR: f32 = 2.;

impl GasBody {
    pub(super) fn is_vapour(&self) -> bool { self.torn > 1. }

    pub(super) fn ball(center: Vec3, radius: f32, height: f32) -> Self {
        Self { center: center.to_array(), radius, height, ..Self::zeroed() }
    }

    /// Smoke along a path. Neighbours that share an end blend into one trail.
    pub(super) fn tube(from: Vec3, to: Vec3, radius: f32) -> Self {
        let half = 0.5 * (to - from);
        let long = half.length().max(0.05);
        Self { axis: (half / long).extend(long).to_array(), ..Self::ball(0.5 * (from + to), radius, radius) }
    }

    fn is_tube(&self) -> bool { self.axis[3] > 0. }

    fn visible(&self) -> bool {
        Vec3::from(self.center).is_finite()
            && self.radius > 0.2
            && self.height > 0.2
            && (self.radius + self.ring + self.height).is_finite()
            && self.density * self.radius.min(self.height) > 0.004
    }

    fn bound(&self) -> f32 {
        if self.is_tube() { return self.radius + self.axis[3]; }
        (self.radius + self.ring).max(self.height)
    }

    /// Optical depth this body puts between the eye and a point.
    fn depth_before(&self, eye: Vec3, point: Vec3) -> f32 {
        let size = Vec2::splat(self.radius + self.ring).extend(self.height);
        let (o, d) = ((eye - Vec3::from(self.center)) / size, (point - eye) / size);
        let (dd, half) = (d.length_squared(), o.dot(d));
        let disc = half * half - dd * (o.length_squared() - 1.);
        if disc <= 0. || dd <= 0. { return 0. }
        let root = disc.sqrt();
        let (enter, leave) = (((-half - root) / dd).max(0.), ((root - half) / dd).min(1.));
        // The gas is densest in the middle of a chord and thin at its rim.
        let open = (disc / dd).min(1.);
        (leave - enter).max(0.) * (point - eye).length() * self.density * open * 0.67
    }

    /// Optical mass, conserved when bodies join.
    fn mass(&self) -> f32 {
        self.density * self.radius * self.radius * self.height
    }

    /// The gas behind one soft particle. Small puffs and flames stay sprites:
    /// at half resolution they would lose their shape.
    pub(super) fn from_particle(v: &ParticleVertex, kind: GasKind, additive: bool) -> Option<Self> {
        let size = Vec2::from(v.size).abs() * 0.5;
        let rgb = Vec3::new(v.color[0], v.color[1], v.color[2]);
        // Classic sprites carry texture corners where field sprites keep age.
        let aged = v.uv_rect != [0., 0., 1., 1.];
        // A standing fire is always young. Its slot carries a running clock.
        let standing = kind == GasKind::Flame && v.uv_rect[2] > 1.;
        let age = if standing { 0.22 } else if aged { v.uv_rect[2].clamp(0., 1.) } else { 0.45 };
        // Additive art fades through colour, not alpha.
        let amount = if standing { v.alpha } else if additive { rgb.max_element() } else { v.alpha * v.color[3] }.clamp(0., 1.6);
        let (thickness, heat, tint, torn, swell) = match kind {
            GasKind::Fallout => return None,
            GasKind::Fire => {
                let left = 1. - smooth(0.60, 1., age);
                (5.4 * amount * left, cooling(age), Vec3::splat(0.21), 0.15, 1.18)
            }
            GasKind::Smoke => {
                let fade = if aged { 1. - smooth(0.70, 0.98, age) } else { 1. };
                (3.1 * amount * fade, 0., rgb.max(Vec3::splat(0.085)), 0.28 + 0.60 * age, 1.22)
            }
            GasKind::Ring { burning } => {
                // Colour fades to nothing as the ring expands past its reach.
                let mut body = Self::ball(Vec3::from(v.position), 1.6 + 0.10 * size.x, 1.4 + 0.07 * size.x);
                body.ring = size.x * 0.80;
                body.density = if burning { 2.6 } else { 1.5 } * amount.min(1.) / (body.radius + body.height);
                body.heat = if burning { 0.75 * amount.min(1.) } else { 0. };
                body.tint = if burning { [0.24, 0.19, 0.16] } else { [0.62, 0.53, 0.42] };
                body.torn = 0.5;
                body.center[2] += body.height * 0.4;
                return (size.x > 6. && Vec3::from(v.position).is_finite()).then_some(body);
            }
            GasKind::Flash => {
                // Blue flares belong to beams and lights, not to burning fuel.
                if size.x < 12. || rgb.z > rgb.x * 1.1 { return None; }
                let heat = cooling(age);
                let reach = (size.x * 0.42).min(26.);
                (5. * amount * (1. - smooth(0.45, 0.95, age)), heat, Vec3::splat(0.17), 0.15, reach / size.x)
            }
            GasKind::Flame => {
                let heat = (0.98 - 0.75 * age).clamp(0., 1.);
                (4.2 * amount.min(1.) * (1. - smooth(0.55, 1., age)), heat, Vec3::splat(0.13), 0.55, 0.92)
            }
            GasKind::Haze => (0.6 * amount.min(1.), 0., (rgb / rgb.max_element().max(0.05) * 0.62).max(Vec3::splat(0.16)), 0.92, 1.05),
            GasKind::Dust => (2.5 * amount, 0., rgb.max(Vec3::splat(0.12)), 0.45 + 0.40 * age, 1.15),
        };
        let radius = size.x * swell;
        // A broad fuel cloud burns up its air: soot wraps it while the folds glow.
        let heat = heat * (1. - 0.50 * smooth(12., 34., radius) * smooth(0.06, 0.32, age));
        // A flat ground sprite still describes a low layer of dust.
        let height = if kind == GasKind::Haze {
            size.min_element() * 0.42
        } else if v.billboard > 0.5 { size.y * swell } else { size.min_element() * 0.35 };
        let smallest = match kind {
            GasKind::Flame => 5.,
            GasKind::Fire => 3.4,
            _ => 2.4,
        };
        if radius < smallest { return None; }
        let body = Self {
            density: thickness / (radius + height),
            heat,
            tint: tint.min(Vec3::splat(1.1)).to_array(),
            torn,
            carry: 0.45,
            // A flame belongs to what feeds it. Smoke is on its own.
            age: if aged && kind != GasKind::Flame { 3. * age } else { 0. },
            ..Self::ball(Vec3::from(v.position), radius, height)
        };
        Vec3::from(v.position).is_finite().then_some(body)
    }

    /// How much of the picture changes if these two become one body.
    fn change_if_joined(&self, other: &Self, eye: Vec3) -> f32 {
        let (a, b) = (Vec3::from(self.center), Vec3::from(other.center));
        let thin = (self.density * self.radius).min(other.density * other.radius).min(2.);
        let size = self.radius + other.radius;
        let moved = (a.distance(b) / size).powi(2);
        let resized = ((self.radius - other.radius) / size).powi(2);
        let recolored = 0.2 * (self.heat - other.heat).powi(2)
            + 0.2 * Vec3::from(self.tint).distance_squared(Vec3::from(other.tint));
        thin * (moved + resized + recolored + 1e-4) * size * size / a.distance_squared(eye).max(1.)
    }

    fn join(&mut self, other: &Self) {
        let (a, b) = (self.mass(), other.mass());
        let t = b / (a + b).max(1e-6);
        let (ca, cb) = (Vec3::from(self.center), Vec3::from(other.center));
        let apart = (ca - cb).abs();
        let mix = |x: f32, y: f32| x + (y - x) * t;
        self.radius = mix(self.radius, other.radius) + apart.truncate().length() * 0.32;
        self.height = mix(self.height, other.height) + apart.z * 0.32;
        self.density = (a + b) / (self.radius * self.radius * self.height).max(1e-6);
        self.center = ca.lerp(cb, t).to_array();
        self.tint = Vec3::from(self.tint).lerp(Vec3::from(other.tint), t).to_array();
        self.heat = mix(self.heat, other.heat);
        self.torn = mix(self.torn, other.torn);
        self.age = mix(self.age, other.age);
    }
}

/// Burning fuel flashes, then spends most of its life as glowing soot.
fn cooling(age: f32) -> f32 {
    (1.10 - 1.40 * age.powf(0.6)).clamp(0., 1.)
}

pub(super) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Tile-major masks, one bit per body in input order. The GPU interleaves
/// view and shadow masks; sprite visibility only needs the view mask.
fn mark_tiles(tiles: &mut [u32], stride: usize, id: usize, mask: [u32; 32]) {
    let bit = 1 << (id % 32);
    for (y, mut left) in mask.into_iter().enumerate() {
        while left != 0 {
            let x = left.trailing_zeros() as usize;
            left &= left - 1;
            tiles[(y * 32 + x) * stride + id / 32] |= bit;
        }
    }
}

/// Sprites draw after the medium. Index the original bodies before GPU
/// merging, so the optical depth and order are independent of the GPU budget.
pub(super) struct GasSight<'a> {
    bodies: &'a [GasBody],
    eye: Vec3,
    index: Option<(VolumeCoverage, Vec<u32>)>,
}

impl<'a> GasSight<'a> {
    pub(super) fn new(bodies: &'a [GasBody], camera: &ParticleUniforms, sprites: usize) -> Self {
        let eye = Mat4::from_cols_array_2d(&camera.view_matrix).inverse().w_axis.truncate();
        // Small batches are cheaper to scan. Orthographic rays have no
        // perspective divide and always use the original segment test.
        let index = (sprites >= 32 && bodies.len() >= 16 && camera.projection_matrix[2][3] != 0.).then(|| {
            let words = bodies.len().div_ceil(32);
            let mut tiles = vec![0; TILES * words];
            // Half a tile of guard space for projection roundoff at the rim.
            let mut grid = VolumeCoverage::new(camera, (128, 128));
            for (id, body) in bodies.iter().enumerate() {
                let radii = Vec2::new(body.radius + body.ring, body.height);
                let mask = grid.ray_rows(Vec3::from(body.center) - eye, radii);
                mark_tiles(&mut tiles, words, id, mask);
            }
            (grid, tiles)
        });
        Self { bodies, eye, index }
    }

    fn depth(&self, point: Vec3) -> f32 {
        let mut depth = 0.;
        if let Some((grid, tiles)) = &self.index
            && let Some(tile) = grid.ray_tile(point - self.eye)
        {
            let words = self.bodies.len().div_ceil(32);
            for (i, &word) in tiles[tile * words..(tile + 1) * words].iter().enumerate() {
                let mut bits = word;
                while bits != 0 {
                    let id = i * 32 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    depth += self.bodies[id].depth_before(self.eye, point);
                    if depth > 5. { return depth; }
                }
            }
        } else {
            for body in self.bodies {
                depth += body.depth_before(self.eye, point);
                if depth > 5. { break; }
            }
        }
        depth
    }

    pub(super) fn hide_behind(&self, sprites: &mut Vec<ParticleVertex>, additive: bool) {
        sprites.retain_mut(|v| {
            let depth = self.depth(Vec3::from(v.position));
            if depth > 5. { return false; }
            if depth > 0.02 {
                let left = (-depth).exp();
                v.alpha *= left;
                if additive { for c in &mut v.color[..3] { *c *= left; } }
            }
            true
        });
    }
}

/// Join bodies whose centres share a cell, if `small` says they may. The
/// result follows input order, never hash order.
pub(super) fn join_cells(bodies: &[GasBody], cell: f32, small: impl Fn(&GasBody) -> bool) -> Vec<GasBody> {
    let mut slots: HashMap<(i32, i32, i32), usize> = HashMap::new();
    let mut joined: Vec<GasBody> = Vec::with_capacity(bodies.len());
    for body in bodies {
        if !small(body) {
            joined.push(*body);
            continue;
        }
        let key = (Vec3::from(body.center) / cell).floor().as_ivec3();
        match slots.entry((key.x, key.y, key.z)) {
            std::collections::hash_map::Entry::Occupied(slot) => joined[*slot.get()].join(body),
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(joined.len());
                joined.push(*body);
            }
        }
    }
    joined
}

// A single explosion can put thousands of puffs in one cell. Limit the
// expensive cost evaluations and candidate storage to this many per puff.
const JOIN_NEIGHBORS: usize = 16;

fn join_candidates(bodies: &[GasBody], eye: Vec3, cell: f32) -> Vec<(f32, usize, usize)> {
    let key = |b: &GasBody| (Vec3::from(b.center) / cell).floor().as_ivec3();
    let mut slots: HashMap<glam::IVec3, Vec<usize>> = HashMap::new();
    for (i, b) in bodies.iter().enumerate() {
        if b.ring == 0. && !b.is_tube() && b.bound() <= cell * 2.5 {
            slots.entry(key(b)).or_default().push(i);
        }
    }

    let mut pairs = Vec::new();
    let mut nearby = Vec::new();
    for &home in slots.keys() {
        // Gather each cell's neighborhood once. A puff is in at most 27
        // neighborhoods and starts a search only in its own cell.
        nearby.clear();
        for step in 0..27 {
            let offset = glam::IVec3::new(step % 3 - 1, step / 3 % 3 - 1, step / 9 - 1);
            if let Some(indices) = slots.get(&home.wrapping_add(offset)) {
                nearby.extend_from_slice(indices);
            }
        }
        // A consistent spatial order across cells visits each pair at most
        // once. Sparse neighborhoods still consider every possible pair.
        nearby.sort_unstable_by(|&i, &j| {
            let [x, y, z] = bodies[i].center;
            let [a, b, c] = bodies[j].center;
            x.total_cmp(&a)
                .then_with(|| y.total_cmp(&b))
                .then_with(|| z.total_cmp(&c))
                .then(i.cmp(&j))
        });
        for (start, &id) in nearby.iter().enumerate() {
            if key(&bodies[id]) != home {
                continue;
            }
            for &other in nearby[start + 1..].iter().take(JOIN_NEIGHBORS) {
                // Cost uses the first body's eye distance. Preserve the
                // original operand order even when the spatial order differs.
                let (i, j) = (id.min(other), id.max(other));
                let cost = bodies[i].change_if_joined(&bodies[j], eye);
                if cost.is_finite() {
                    pairs.push((cost, i, j));
                }
            }
        }
    }
    pairs
}

/// Join the least visible candidate pairs until the frame fits. Rolling
/// bodies and tubes keep their shape.
fn fit(bodies: &mut Vec<GasBody>, eye: Vec3) {
    let mut cell = 12.;
    while bodies.len() > MAX_BODIES && cell < 2_000. {
        let mut pairs = join_candidates(bodies, eye, cell);
        // Ties break by input order, never by hash order.
        pairs.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        // A few at a time, so a tight knot joins again before anything
        // further apart has to.
        let mut spare = (bodies.len() - MAX_BODIES).min(bodies.len() / 8);
        let before = bodies.len();
        let mut taken = vec![false; bodies.len()];
        let mut gone = taken.clone();
        for (_, i, j) in pairs {
            if spare == 0 { break; }
            if taken[i] || taken[j] { continue; }
            let other = bodies[j];
            bodies[i].join(&other);
            (taken[i], taken[j], gone[j]) = (true, true, true);
            spare -= 1;
        }
        let mut index = 0;
        bodies.retain(|_| { index += 1; !gone[index - 1] });
        if before - bodies.len() < 8 { cell *= 1.5; }
    }
    if bodies.len() > MAX_BODIES {
        bodies.sort_by(|a, b| b.mass().total_cmp(&a.mass()));
        bodies.truncate(MAX_BODIES);
    }
}

const FIRES: usize = 8;

/// Burning gas gathered into one light for the smoke, air and ground near it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct Fire {
    center: [f32; 3],
    radius: f32,
    light: [f32; 3],
    reach: f32,
}

/// Hotter gas shines whiter and far brighter.
fn fire_color(heat: f32) -> Vec3 {
    let t = heat.clamp(0., 1.);
    let white = (heat - 1.).clamp(0., 1.);
    (Vec3::new(1., 0.27 + 0.42 * t, 0.045 + 0.36 * t * t) * (0.25 + 1.35 * t)).lerp(Vec3::new(5.2, 5., 4.7), white)
}

/// Gather hot bodies into at most `FIRES` lights. The strongest ones lead and
/// every other joins the leader that already lights it best, so no energy is
/// lost and a spreading blaze brightens without popping.
fn fires(bodies: &[GasBody], night: bool) -> Vec<Fire> {
    let power = |b: &GasBody| {
        // A jet shines from its skin, not from the ball around its length.
        // Its pieces overlap, so each counts for less.
        let face = if b.is_tube() { 0.4 * b.radius * (b.radius + b.axis[3]) } else { b.bound() * b.bound() };
        b.heat * b.heat * smooth(0.10, 0.22, b.heat) * (b.density * b.radius).min(1.) * face
    };
    let mut hot: Vec<(f32, &GasBody)> = bodies.iter().map(|b| (power(b), b)).filter(|(p, _)| *p > 0.05).collect();
    hot.sort_by(|a, b| b.0.total_cmp(&a.0));
    struct Group { sum: Vec3, power: f32, heat: f32, radius: f32 }
    let mut groups: Vec<Group> = Vec::new();
    for (p, b) in hot {
        let at = Vec3::from(b.center);
        let near = (0..groups.len())
            .map(|i| (at.distance(groups[i].sum / groups[i].power), i))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match near {
            Some((gap, i)) if groups.len() == FIRES || gap < 1.1 * (groups[i].radius + b.bound()) => {
                let g = &mut groups[i];
                g.sum += at * p;
                g.heat += b.heat * p;
                g.power += p;
            }
            _ => groups.push(Group { sum: at * p, power: p, heat: b.heat * p, radius: b.bound() }),
        }
    }
    groups.into_iter().map(|g| {
        let heat = g.heat / g.power;
        // Total power sets the size of an equal single ball.
        // A new sun reaches much further than a burning one.
        let radius = (g.power / (heat * heat).max(0.01)).sqrt().min(3. * g.radius) * (1. + 4. * (heat - 1.).clamp(0., 1.));
        let gain = smooth(0.10, 0.35, heat) * if night { 1.25 } else { 1.20 };
        Fire {
            center: (g.sum / g.power).to_array(),
            radius,
            light: (fire_color(heat) * gain).to_array(),
            reach: radius * if night { 5.5 } else { 3.8 },
        }
    }).collect()
}

impl GasFrame {
    /// Air shimmering above each fire large enough to see it.
    pub fn rising_heat(&self, tick: u32) -> impl Iterator<Item = crate::effects::heat_haze::HeatHazeSmudge> {
        let phase = (tick % 36_000) as f32 * 0.1;
        fires(&self.bodies, false).into_iter().filter(|f| f.radius > 6.).map(move |f| {
            let strength = (Vec3::from(f.light).x * 0.9).min(1.);
            crate::effects::heat_haze::HeatHazeSmudge::rising(
                Vec3::from(f.center) + Vec3::Z * (f.radius * 0.9), f.radius * 4.4, strength, phase,
            )
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GasUniforms {
    clip_to_world: [[f32; 4]; 4],
    eye: [f32; 4],
    sun: [f32; 4],
    size: [f32; 4],
    rows: [u32; 32],
    fires: [Fire; FIRES],
}

/// CPU result: visible bodies and the tiles their gas and shadows touch.
pub(super) struct GasPlan {
    bodies: Vec<RayBody>,
    tiles: Vec<u32>,
    pub rows: [u32; 32],
    uniforms: GasUniforms,
}

impl GasPlan {
    pub(super) fn new(
        frame: &GasFrame,
        camera: &ParticleUniforms,
        half: (u32, u32),
    ) -> Option<Self> {
        let mut bodies: Vec<GasBody> = frame.bodies.iter().copied().filter(GasBody::visible).collect();
        let sun = frame.light.to_sun.normalize_or(Vec3::Z);
        let mut coverage = VolumeCoverage::new(camera, half);
        // Use the same envelope as the view-ray intersection. A low dust
        // sheet should not put a sphere of bodies in every tile above it.
        let envelope = |b: &GasBody| Vec2::new(b.radius + b.ring, b.height);
        // A trail spans the box between its two ends.
        let view_rows = |b: &GasBody, coverage: &mut VolumeCoverage| {
            let center = Vec3::from(b.center);
            if !b.is_tube() { return coverage.ellipsoid_rows(center, envelope(b)); }
            let arm = Vec3::from_slice(&b.axis) * b.axis[3];
            coverage.tube_rows(center - arm, center + arm, 2. * b.radius)
        };
        // A shadow lands down-sun of its body. Low suns stop at a fixed reach.
        let shadow = |b: &GasBody, coverage: &mut VolumeCoverage| {
            let center = Vec3::from(b.center);
            let drop = (center.z + b.height).clamp(0., 320.) / sun.z.max(0.30);
            // It may land anywhere on the way, so no gaps between the parts.
            let mut rows = [0; 32];
            for i in 1..=4 {
                let r = coverage.tube_rows(center - sun * (drop * (i - 1) as f32 / 4.), center - sun * (drop * i as f32 / 4.), b.bound());
                for (row, add) in rows.iter_mut().zip(r) { *row |= add; }
            }
            rows
        };
        bodies.retain(|b| {
            view_rows(b, &mut coverage) != [0; 32] || shadow(b, &mut coverage) != [0; 32]
        });
        if bodies.is_empty() { return None; }
        let view = Mat4::from_cols_array_2d(&camera.view_matrix);
        let eye = view.inverse().w_axis.truncate();
        fit(&mut bodies, eye);
        let mut tiles = vec![0_u32; MASK_WORDS];
        let mut rows = [0_u32; 32];
        let glowing = fires(&bodies, frame.light.night);
        let mut lamps = [Fire::zeroed(); FIRES];
        for (lamp, fire) in lamps.iter_mut().zip(&glowing) {
            *lamp = *fire;
            // Everything its light can reach is drawn, gas or not.
            let lit = coverage.ellipsoid_rows(Vec3::from(fire.center), Vec2::splat(fire.reach));
            for (row, add) in rows.iter_mut().zip(lit) { *row |= add; }
        }
        for (id, b) in bodies.iter().enumerate() {
            let gas = view_rows(b, &mut coverage);
            let shade = shadow(b, &mut coverage);
            for (half, mask) in [gas, shade].into_iter().enumerate() {
                for (row, bits) in rows.iter_mut().zip(mask) { *row |= bits; }
                mark_tiles(&mut tiles[2 + half * WORDS..], TILE_WORDS, id, mask);
            }
        }
        let bodies: Vec<_> = bodies.iter().map(RayBody::from).collect();
        let (screen, sunlight) = tiles.split_at_mut(TILES * TILE_WORDS);
        index_gas_tiles(screen);
        index_sun(sunlight, &bodies, eye, sun);
        let clip = Mat4::from_cols_array_2d(&camera.projection_matrix) * view;
        let uniforms = GasUniforms {
            clip_to_world: clip.inverse().to_cols_array_2d(),
            eye: eye.extend(frame.light.time).to_array(),
            sun: sun.extend(f32::from(u8::from(frame.light.night))).to_array(),
            size: Vec4::new(half.0 as f32, half.1 as f32, bodies.len() as f32, glowing.len() as f32).to_array(),
            rows,
            fires: lamps,
        };
        Some(Self { bodies, tiles, rows, uniforms })
    }
}

/// Tileable billow noise: R broad lobes, G medium lobes, B fine grain.
fn noise_texels() -> Vec<u8> {
    fn hash(x: u32, y: u32, z: u32, k: u32) -> f32 {
        let mut h = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841)
            ^ z.wrapping_mul(0xcb1a_b31f) ^ k.wrapping_mul(0x1656_67b1);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2c1b_3c6d);
        h ^= h >> 12;
        h = h.wrapping_mul(0x297a_2d39);
        h ^= h >> 15;
        h as f32 / u32::MAX as f32
    }
    /// Feature points of one wrapped lattice, and 1 - distance to the nearest.
    struct Cells { n: i32, points: Vec<Vec3> }
    impl Cells {
        fn new(n: i32) -> Self {
            let mut points = Vec::with_capacity((n * n * n) as usize);
            for z in 0..n as u32 { for y in 0..n as u32 { for x in 0..n as u32 {
                let k = n as u32 * 4;
                points.push(Vec3::new(hash(x, y, z, k), hash(x, y, z, k + 1), hash(x, y, z, k + 2)));
            }}}
            Self { n, points }
        }
        fn at(&self, p: Vec3) -> f32 {
            let p = p * self.n as f32;
            let base = p.floor().as_ivec3();
            let f = p - p.floor();
            let mut best = 9.0_f32;
            for z in -1..=1 { for y in -1..=1 { for x in -1..=1 {
                let c = |v: i32| v.rem_euclid(self.n);
                let i = (c(base.z + z) * self.n + c(base.y + y)) * self.n + c(base.x + x);
                let d = Vec3::new(x as f32, y as f32, z as f32) + self.points[i as usize] - f;
                best = best.min(d.length_squared());
            }}}
            (1. - best.sqrt()).clamp(0., 1.)
        }
    }
    let lattices = [4, 8, 16, 21].map(Cells::new);
    let mut out = Vec::with_capacity((NOISE * NOISE * NOISE * 4) as usize);
    for z in 0..NOISE { for y in 0..NOISE { for x in 0..NOISE {
        let p = (Vec3::new(x as f32, y as f32, z as f32) + 0.5) / NOISE as f32;
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| lattices[i].at(p));
        // Stretch the useful middle of the distribution over a byte.
        let byte = |v: f32| (((v - 0.12) / 0.76).clamp(0., 1.) * 255.).round() as u8;
        out.extend([byte(a * 0.68 + b * 0.32), byte(b * 0.68 + c * 0.32), byte(d), 255]);
    }}}
    out
}

/// Average each 2x2x2 block of RGBA texels.
fn half_volume(texels: &[u8], n: usize) -> Vec<u8> {
    let half = n / 2;
    let mut out = Vec::with_capacity(half * half * half * 4);
    for i in 0..half * half * half {
        let (x, y, z) = (i % half * 2, i / half % half * 2, i / (half * half) * 2);
        for channel in 0..4 {
            let sum: u32 = (0..8)
                .map(|c| ((z + c / 4) * n + y + c / 2 % 2) * n + x + c % 2)
                .map(|at| u32::from(texels[at * 4 + channel]))
                .sum();
            out.push((sum / 8) as u8);
        }
    }
    out
}

struct Resources {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    bodies: wgpu::Buffer,
    tiles: wgpu::Buffer,
    noise: wgpu::TextureView,
    sampler: wgpu::Sampler,
    group: Option<(wgpu::TextureView, wgpu::BindGroup)>,
}

/// GPU half of the medium. Built the first time a frame contains gas.
#[derive(Default)]
pub(super) struct GasVolume(Option<Resources>);

impl GasVolume {
    pub(super) fn prepare(
        &mut self, device: &wgpu::Device, queue: &wgpu::Queue, plan: &GasPlan, depth: &wgpu::TextureView,
    ) {
        let r = self.0.get_or_insert_with(|| Resources::new(device, queue));
        queue.write_buffer(&r.uniforms, 0, bytemuck::bytes_of(&plan.uniforms));
        queue.write_buffer(&r.bodies, 0, bytemuck::cast_slice(&plan.bodies));
        queue.write_buffer(&r.tiles, 0, bytemuck::cast_slice(&plan.tiles));
        if r.group.as_ref().is_none_or(|(old, _)| old != depth) {
            let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Gas volume"),
                layout: &r.layout,
                entries: &[
                    entry(0, r.uniforms.as_entire_binding()),
                    entry(1, r.bodies.as_entire_binding()),
                    entry(2, r.tiles.as_entire_binding()),
                    entry(3, wgpu::BindingResource::TextureView(depth)),
                    entry(4, wgpu::BindingResource::TextureView(&r.noise)),
                    entry(5, wgpu::BindingResource::Sampler(&r.sampler)),
                ],
            });
            r.group = Some((depth.clone(), group));
        }
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(Resources { pipeline, group: Some((_, group)), .. }) = &self.0 else { return };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..6, 0..TILES as u32);
    }
}

impl Resources {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        use wgpu::*;
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Gas volume"),
            source: ShaderSource::Wgsl(include_str!("shaders/gas_volume.wgsl").into()),
        });
        let entry = |binding, visibility, ty| BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let storage = BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None,
        };
        let texture = |sample_type, view_dimension| BindingType::Texture { sample_type, view_dimension, multisampled: false };
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("Gas volume"),
            entries: &[
                entry(0, ShaderStages::VERTEX_FRAGMENT, BindingType::Buffer {
                    ty: BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None,
                }),
                entry(1, ShaderStages::FRAGMENT, storage),
                entry(2, ShaderStages::FRAGMENT, storage),
                entry(3, ShaderStages::FRAGMENT, texture(TextureSampleType::Depth, TextureViewDimension::D2)),
                entry(4, ShaderStages::FRAGMENT, texture(TextureSampleType::Float { filterable: true }, TextureViewDimension::D3)),
                entry(5, ShaderStages::FRAGMENT, BindingType::Sampler(SamplerBindingType::Filtering)),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("Gas volume"), bind_group_layouts: &[Some(&layout)], immediate_size: 0,
        });
        let over = BlendComponent {
            src_factor: BlendFactor::One, dst_factor: BlendFactor::OneMinusSrcAlpha, operation: BlendOperation::Add,
        };
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Gas volume"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &shader, entry_point: Some("vs_gas"), buffers: &[], compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_gas"),
                targets: &[Some(ColorTargetState {
                    format: super::volumetric_pass::VOLUMETRIC_COLOR_FORMAT,
                    blend: Some(BlendState { color: over, alpha: over }),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(DepthStencilState {
                format: super::volumetric_pass::VOLUMETRIC_DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let buffer = |label, size, usage| device.create_buffer(&BufferDescriptor {
            label: Some(label), size: size as u64, usage: usage | BufferUsages::COPY_DST, mapped_at_creation: false,
        });
        let extent = Extent3d { width: NOISE, height: NOISE, depth_or_array_layers: NOISE };
        let noise = device.create_texture(&TextureDescriptor {
            label: Some("Gas billows"),
            size: extent,
            mip_level_count: NOISE_MIPS,
            sample_count: 1,
            dimension: TextureDimension::D3,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut texels = noise_texels();
        for mip in 0..NOISE_MIPS {
            let n = NOISE >> mip;
            queue.write_texture(
                TexelCopyTextureInfo { mip_level: mip, ..noise.as_image_copy() },
                &texels,
                TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(n * 4), rows_per_image: Some(n) },
                Extent3d { width: n, height: n, depth_or_array_layers: n },
            );
            texels = half_volume(&texels, n as usize);
        }
        Self {
            pipeline,
            layout,
            uniforms: buffer("Gas camera", std::mem::size_of::<GasUniforms>(), BufferUsages::UNIFORM),
            bodies: buffer("Gas bodies", MAX_BODIES * std::mem::size_of::<RayBody>(), BufferUsages::STORAGE),
            tiles: buffer("Gas tiles", MASK_WORDS * 4, BufferUsages::STORAGE),
            noise: noise.create_view(&Default::default()),
            sampler: device.create_sampler(&SamplerDescriptor {
                address_mode_u: AddressMode::Repeat,
                address_mode_v: AddressMode::Repeat,
                address_mode_w: AddressMode::Repeat,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                mipmap_filter: MipmapFilterMode::Linear,
                ..Default::default()
            }),
            group: None,
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "gas_volume_gpu_tests.rs"]
mod gpu_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_summary_preserves_sparse_view_and_shadow_order() {
        let mut tiles = vec![0; TILE_WORDS * TILES];
        let mut rows = [0; 32];
        rows[31] = 1 << 31;
        for (offset, id) in [(2, 0), (2, 1023), (2 + WORDS, 64), (2 + WORDS, 254)] {
            mark_tiles(&mut tiles[offset..], TILE_WORDS, id, rows);
        }
        index_gas_tiles(&mut tiles);
        let (rest, last) = tiles.split_at((TILES - 1) * TILE_WORDS);
        assert!(rest.iter().all(|&word| word == 0));
        assert_eq!((last[0], last[1]), (1 << 31 | 1, 1 << 7 | 1 << 2));
        assert_eq!((last[2], last[33], last[36], last[41]), (1, 1 << 31, 1, 1 << 30));
    }

    #[test]
    fn sunlight_masks_keep_receivers_on_the_same_ray() {
        let eye = Vec3::new(512., 128., 330.);
        let center = Vec3::new(512., 192., 74.);
        let mut ring = GasBody::ball(center, 14., 3.);
        ring.ring = 48.;
        let trail = GasBody::tube(center - Vec3::Y * 70., center + Vec3::Y * 70., 4.);
        let mut bodies = vec![RayBody::from(&ring); MAX_BODIES];
        bodies[31] = RayBody::from(&trail);
        bodies[32] = RayBody::from(&GasBody::ball(center, 2., 65.));
        // A distant cloud clamps to the outermost bin instead of vanishing.
        let distant = center + Vec3::Y * 3000.;
        bodies[1023] = RayBody::from(&GasBody::ball(distant, 3., 4.));
        for sun in [Vec3::X, Vec3::Z, Vec3::new(-0.9, 0.2, 0.15).normalize()] {
            let mut bins = vec![0; 2 * SUN_BINS * BIN_WORDS];
            index_sun(&mut bins, &bodies, eye, sun);
            let h = Vec3::new(-sun.y, sun.x, 0.);
            let admits = |point: Vec3, id: usize| {
                let offset = point - eye;
                [offset.dot(h) / 16., offset.dot(sun.cross(h)) / 8.]
                    .into_iter()
                    .enumerate()
                    .all(|(bank, x)| {
                        let bin = (64. + x).clamp(0., 127.) as usize;
                        let start = (bank * SUN_BINS + bin) * BIN_WORDS;
                        bins[start] & (1 << (id / 32)) != 0
                            && bins[start + 1 + id / 32] & (1 << (id % 32)) != 0
                    })
            };
            for (id, point) in [
                (0, center - Vec3::Y * 62.),
                (31, center + Vec3::Y * 73.),
                (32, center + Vec3::Z * 65.),
                (1023, distant),
            ] {
                for distance in [0., 20., 1024.] {
                    assert!(admits(point - sun * distance, id), "lost body {id} at {distance}");
                }
            }
            if sun == Vec3::X {
                assert!(!admits(center + Vec3::Y * 128., 0));
                assert!(!admits(center + Vec3::Z * 80., 31));
                assert!(!admits(center, 1023));
            }
        }
    }

    #[test]
    fn gas_shader_validates_and_matches_the_host_layout() {
        let module = naga::front::wgsl::parse_str(include_str!("shaders/gas_volume.wgsl")).expect("gas parses");
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .expect("gas validates");
        let size = |name: &str| module.types.iter()
            .find(|(_, ty)| ty.name.as_deref() == Some(name))
            .map(|(_, ty)| ty.inner.size(module.to_ctx()) as usize);
        assert_eq!(size("GasMasks"), Some(MASK_WORDS * 4));
        assert_eq!(size("Gas"), Some(std::mem::size_of::<GasUniforms>()));
        assert_eq!(size("Body"), Some(std::mem::size_of::<RayBody>()));
    }

    #[test]
    fn tiled_sight_matches_the_full_ray_for_overlapping_blasts() {
        let eye = Vec3::new(1100., 320., 240.);
        let view = Mat4::look_at_rh(eye, Vec3::new(1080., 640., 40.), Vec3::Z);
        let camera = ParticleUniforms {
            source_z_up: 1,
            view_matrix: view.to_cols_array_2d(),
            projection_matrix: Mat4::perspective_rh(1.1, 1.6, 20., 500.).to_cols_array_2d(),
            ..Default::default()
        };
        // Cross several mask words and exceed the GPU's eventual merge budget.
        let mut bodies: Vec<_> = (0..273).map(|i| {
            let p = Vec3::new(((i * 57) % 331) as f32 - 165., ((i * 41) % 213) as f32 - 106.,
                -40. - ((i * 17) % 400) as f32);
            GasBody {
                ring: if i % 5 == 0 { 13. } else { 0. },
                density: 0.05,
                ..GasBody::ball(view.inverse().transform_point3(p), 8. + (i % 11) as f32, 6.)
            }
        }).collect();
        // Gas between the eye and the near plane must still occlude a spark.
        bodies.push(GasBody { density: 0.4,
            ..GasBody::ball(view.inverse().transform_point3(-Vec3::Z * 8.), 2., 2.) });
        for inside in [false, true] {
            if inside {
                bodies.push(GasBody { density: 0.1, ..GasBody::ball(eye, 5., 8.) });
            }
            let tiled = GasSight::new(&bodies, &camera, 2000);
            let direct = GasSight::new(&bodies, &camera, 1);
            assert!(tiled.index.is_some() && direct.index.is_none());
            let mut hits = 0;
            for z in [-520., -200., -6., 0., 30.] {
                for y in -12..=12 {
                    for x in -19..=19 {
                        let p = view.inverse().transform_point3(Vec3::new(x as f32 * 15., y as f32 * 13., z));
                        let depth = direct.depth(p);
                        hits += usize::from(depth > 0.02);
                        assert_eq!(tiled.depth(p), depth, "{p:?}");
                    }
                }
            }
            assert!(hits > 100);
        }
    }

    #[test]
    fn half_volumes_keep_the_average() {
        let texels: Vec<u8> = (0..4 * 4 * 4 * 4).map(|i| (i * 7 % 251) as u8).collect();
        let half = half_volume(&texels, 4);
        assert_eq!(half.len(), 2 * 2 * 2 * 4);
        let mean = |v: &[u8]| v.iter().step_by(4).map(|&x| f32::from(x)).sum::<f32>() / (v.len() / 4) as f32;
        assert!((mean(&texels) - mean(&half)).abs() < 1.);
    }

    /// `fires` columns, each a rising, widening, fading column of puffs.
    pub(super) fn burning_base(fires: usize, time: f32) -> Vec<GasBody> {
        let mut bodies = Vec::new();
        for fire in 0..fires {
            let foot = Vec3::new((fire % 8) as f32 * 45., (fire / 8) as f32 * 45., 0.);
            for puff in 0..14 {
                let age = (time / 60. + puff as f32 / 14. + fire as f32 * 0.137).fract();
                let sway = ((puff * 7 + fire * 3) as f32).sin() * 6.;
                bodies.push(GasBody {
                    density: 0.09 * smooth(0., 0.1, age) * (1. - smooth(0.6, 1., age)),
                    tint: [0.3; 3],
                    ..GasBody::ball(foot + Vec3::new(sway + age * 20., sway, 4. + age * 70.), 5. + age * 9., 5. + age * 9.)
                });
            }
        }
        bodies.retain(GasBody::visible);
        bodies
    }

    #[test]
    fn crowded_smoke_does_not_flicker() {
        let eye = Vec3::new(150., -260., 300.);
        let sight = |bodies: &[GasBody]| -> Vec<f32> {
            (0..900).map(|i| {
                let ground = Vec3::new((i % 30) as f32 * 12., (i / 30) as f32 * 8., 0.);
                (-bodies.iter().map(|b| b.depth_before(eye, ground)).sum::<f32>()).exp()
            }).collect()
        };
        let worst = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0_f32, f32::max);
        // A burning base, and then more fires than the frame has room for.
        for (fires, slack) in [(40, 0.01), (84, 0.08)] {
            let (mut truth, mut shown): (Vec<f32>, Vec<f32>) = Default::default();
            let (mut honest, mut flicker, mut most) = (0_f32, 0_f32, 0);
            for frame in 0..60 {
                let all = burning_base(fires, frame as f32 * 0.5);
                let mut fitted = all.clone();
                most = most.max(all.len());
                fit(&mut fitted, eye);
                let (now, drawn) = (sight(&all), sight(&fitted));
                if frame > 0 {
                    honest = honest.max(worst(&truth, &now));
                    flicker = flicker.max(worst(&shown, &drawn));
                }
                (truth, shown) = (now, drawn);
            }
            println!("{fires} fires, {most} puffs: changes {honest} a frame, drawn {flicker}");
            assert!(flicker < honest + slack, "{fires}: {flicker} against {honest}");
        }
    }

    #[test]
    fn gas_candidates_preserve_sparse_pairs_across_cell_boundaries() {
        let eye = Vec3::new(4., 0., 120.);
        let puff = |x| GasBody {
            density: 0.1,
            ..GasBody::ball(Vec3::new(x, 0., 5.), 3., 3.)
        };
        let bodies = [
            puff(12.5),
            puff(-0.1),
            puff(11.5),
            puff(3.),
            GasBody {
                ring: 5.,
                ..puff(2.)
            },
            GasBody::tube(Vec3::ZERO, Vec3::X, 1.),
        ];
        let mut pairs = join_candidates(&bodies, eye, 12.);
        pairs.sort_unstable_by_key(|&(_, i, j)| (i, j));
        let expected = [(0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
            .map(|(i, j)| (bodies[i].change_if_joined(&bodies[j], eye), i, j));
        assert_eq!(pairs, expected);
    }

    #[test]
    fn dense_gas_candidate_budget_and_fit() {
        let eye = Vec3::new(0., 0., 300.);
        let puff = GasBody {
            density: 0.1,
            ..GasBody::ball(Vec3::splat(3.), 6., 6.)
        };
        let mut bodies = vec![puff; MAX_BODIES * 4];
        let n = bodies.len();
        let pairs = join_candidates(&bodies, eye, 12.);
        assert_eq!(
            pairs.len(),
            JOIN_NEIGHBORS * n - JOIN_NEIGHBORS * (JOIN_NEIGHBORS + 1) / 2
        );
        assert!(
            pairs
                .iter()
                .all(|&(_, i, j)| i < j && j - i <= JOIN_NEIGHBORS)
        );
        let before = n as f32 * puff.mass();
        let mut again = bodies.clone();
        let start = std::time::Instant::now();
        fit(&mut bodies, eye);
        println!(
            "dense fit: {n} puffs, {} candidates vs {} exhaustive, {:?}",
            pairs.len(),
            n * (n - 1) / 2,
            start.elapsed()
        );
        fit(&mut again, eye);
        assert_eq!(bodies, again);
        assert_eq!(bodies.len(), MAX_BODIES);
        let after: f32 = bodies.iter().map(GasBody::mass).sum();
        assert!((after / before - 1.).abs() < 0.001, "{before} -> {after}");
    }

    #[test]
    fn crowded_gas_joins_without_losing_optical_mass() {
        let mut bodies: Vec<_> = (0..1500)
            .map(|i| GasBody {
                density: 0.1,
                tint: [0.4; 3],
                ..GasBody::ball(Vec3::new((i % 50) as f32 * 4., (i / 50) as f32 * 4., 5.), 6., 6.)
            })
            .collect();
        let rolling = GasBody { ring: 40., ..bodies[0] };
        bodies.push(rolling);
        let before: f32 = bodies.iter().map(GasBody::mass).sum();
        let mut again = bodies.clone();
        let eye = Vec3::new(0., 0., 300.);
        fit(&mut bodies, eye);
        fit(&mut again, eye);
        assert!(bodies.len() <= MAX_BODIES);
        assert!(bodies.contains(&rolling));
        let after: f32 = bodies.iter().map(GasBody::mass).sum();
        assert!((after / before - 1.).abs() < 0.01, "{before} -> {after}");
        assert_eq!(bodies, again);
    }
}
