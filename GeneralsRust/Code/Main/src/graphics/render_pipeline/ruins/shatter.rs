//! Break a building model into solid pieces. Tilted planes cut the space it
//! stands in until every part is small enough to be one piece, and its walls
//! are clipped along those cuts, so nothing shows until the pieces move.
//! Each piece is one bone of an ordinary skinned mesh.
use crate::assets::models::{BlendMode, W3DMesh, W3DVertex};
use crate::game_logic::gunnery::noise;
use glam::{Mat4, Quat, Vec2, Vec3, Vec3Swizzles};
use ww3d_core::w3d_format::{W3dRGBAStruct, W3dVertInfStruct};

pub(in crate::graphics::render_pipeline) const MODEL: &str = "@ruin:";
const WALL: f32 = 1.3;
const MOST: usize = 260;
/// Loose crumbs of concrete that cover the floor.
const CRUMBS: usize = 96;
/// Colours of the insides: three of concrete with steel, then boards, tiles,
/// plaster in three rooms' worth of paint, linen, red cloth, blue cloth, dark wood.
/// The last is no paint: the surface shader knows gravel by it.
const COLORS: [[u8; 4]; 13] = [
    [150, 144, 134, 255], [116, 111, 104, 255], [92, 58, 42, 255], [178, 170, 156, 255],
    [138, 98, 62, 255], [156, 150, 142, 255], [214, 196, 160, 255], [164, 186, 176, 255],
    [206, 160, 132, 255], [226, 220, 206, 255], [156, 52, 44, 255], [70, 96, 132, 255],
    [255, 0, 255, 255],
];
/// Floor to floor, a man and a half tall, and the most rooms one model gets.
const STOREY: f32 = 13.;
const ROOMS: usize = 130;

#[derive(Clone, Copy, Debug)]
pub(super) struct Piece {
    /// Centre and half size in the model's own space, Y up.
    pub at: Vec3,
    pub half: Vec3,
    /// How that box is turned. A slab is thin along the face it was cut from.
    pub frame: Quat,
    /// Bare concrete behind the cladding.
    pub solid: bool,
    /// Loose filling, unseen until its wall breaks.
    pub crumb: bool,
    /// Part of the floor. It cracks and follows the ground.
    pub floor: bool,
    /// A stretch of storey with what stands on it, seen once a wall is gone.
    pub room: bool,
}

/// The mound of gravel under the slabs, in the model's own space.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::graphics) struct Filling { high: f32, half: Vec2, mid: Vec2 }

impl Filling {
    fn new(span: Vec3, mid: Vec3) -> Self {
        Self { high: (span.y * 0.16).clamp(1.5, 7.).min(span.x.min(span.z) * 0.12), half: span.xz() * 0.5, mid: mid.xz() }
    }

    /// Height at a share of the way out, 1 below the walls.
    fn swell(&self, r: f32, rough: f32) -> f32 {
        let past = ((r - 0.55) / (REACH - 0.55)).clamp(0., 1.);
        self.high * (1. - r * r).max(0.) * (0.62 + 0.76 * rough) + 0.9 * (1. - past) + 0.35 * (rough - 0.5) * (1. - past) - 0.6 * past * past
    }

    pub fn at(&self, x: f32, z: f32) -> f32 {
        if self.high <= 0. { return 0.; }
        let q = ((Vec2::new(x, z) - self.mid) / self.half).abs();
        self.swell((q.x.powi(4) + q.y.powi(4)).powf(0.25), 0.5).max(0.)
    }
}

/// How far the gravel reaches, in half widths of the building.
const REACH: f32 = 1.75;

#[derive(Debug)]
pub(in crate::graphics) struct Shape {
    /// Index of the mesh it came from, and its pieces.
    pub skins: Vec<(usize, W3DMesh)>,
    pub core: W3DMesh,
    pub filling: Filling,
    pub(super) pieces: Vec<Piece>,
    pub(super) radius: f32,
}

#[derive(Clone, Copy)]
struct Corner {
    at: Vec3,
    /// Weights of the source triangle's corners.
    mix: Vec3,
}

#[derive(Clone)]
struct Panel {
    mesh: usize,
    face: usize,
    corners: Vec<Corner>,
}

fn clip(corners: &[Corner], normal: Vec3, level: f32) -> [Vec<Corner>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    for (i, a) in corners.iter().enumerate() {
        let b = &corners[(i + 1) % corners.len()];
        let (da, db) = (normal.dot(a.at) - level, normal.dot(b.at) - level);
        out[usize::from(da > 0.)].push(*a);
        if (da > 0.) != (db > 0.) {
            let t = da / (da - db);
            let cut = Corner { at: a.at.lerp(b.at, t), mix: a.mix.lerp(b.mix, t) };
            out[0].push(cut);
            out[1].push(cut);
        }
    }
    out.map(|side| if side.len() < 3 { Vec::new() } else { side })
}

fn bounds(panels: &[Panel]) -> (Vec3, Vec3) {
    panels.iter().flat_map(|p| &p.corners).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), c| (a.min(c.at), b.max(c.at)))
}

fn split(panels: Vec<Panel>, size: f32, seed: u32, depth: u32, out: &mut Vec<Vec<Panel>>) {
    if panels.is_empty() { return; }
    let (low, high) = bounds(&panels);
    // Walls break into upright slabs rather than cubes.
    let span = (high - low) * Vec3::new(1., 0.85, 1.);
    let axis = span.max_position();
    if span[axis] < size || depth > 9 {
        out.push(panels);
        return;
    }
    let r = |lane| noise(seed, lane) - 0.5;
    let normal = (Vec3::AXES[axis] + Vec3::new(r(1), r(2), r(3)) * 0.55).normalize();
    let level = normal.dot((low + high) * 0.5) + r(4) * 0.35 * span[axis];
    let mut sides = [Vec::new(), Vec::new()];
    for panel in panels {
        for (side, corners) in sides.iter_mut().zip(clip(&panel.corners, normal, level)) {
            if !corners.is_empty() { side.push(Panel { corners, ..panel }); }
        }
    }
    let [a, b] = sides;
    split(a, size, seed.wrapping_mul(0x9E37_79B1).wrapping_add(1), depth + 1, out);
    split(b, size, seed.wrapping_mul(0x85EB_CA77).wrapping_add(2), depth + 1, out);
}

fn facing(panel: &Panel) -> Vec3 {
    let c = &panel.corners;
    (1..c.len() - 1).map(|k| (c[k].at - c[0].at).cross(c[k + 1].at - c[0].at)).sum()
}

/// Sort what a model is made of into solids. Small things and posts stay in
/// one piece. A long wall is sorted by the way it faces, so that it breaks
/// into slabs and never into a corner of two walls that holds itself up.
fn solids(walls: Vec<Panel>, size: f32) -> Vec<Vec<Panel>> {
    // Whatever shares a corner belongs together.
    let mut owner: Vec<usize> = (0..walls.len()).collect();
    fn root(owner: &mut [usize], mut i: usize) -> usize {
        while owner[i] != i { owner[i] = owner[owner[i]]; i = owner[i]; }
        i
    }
    let mut corners = game_engine::common::fast_hash::FxHashMap::default();
    for (i, panel) in walls.iter().enumerate() {
        for c in &panel.corners {
            let near = (c.at * 12.).round().as_ivec3();
            let other = *corners.entry((near.x, near.y, near.z)).or_insert(i);
            let (a, b) = (root(&mut owner, i), root(&mut owner, other));
            owner[a.max(b)] = a.min(b);
        }
    }
    let mut bodies: std::collections::BTreeMap<usize, Vec<Panel>> = Default::default();
    for (i, panel) in walls.into_iter().enumerate() { bodies.entry(root(&mut owner, i)).or_default().push(panel); }
    let (mut out, mut small) = (Vec::new(), Vec::new());
    for body in bodies.into_values() {
        let (low, high) = bounds(&body);
        let mut span = (high - low).to_array();
        span.sort_by(f32::total_cmp);
        if span[2] < 0.7 * size { small.extend(body); continue; }
        if span[2] < 1.2 * size || span[1] < 4.5 { out.push(body); continue; }
        let mut faces: [Vec<Panel>; 5] = Default::default();
        for panel in body {
            let n = facing(&panel).normalize_or_zero();
            let side = if n.y.abs() > 0.8 { 4 } else { (n.z.atan2(n.x).rem_euclid(std::f32::consts::PI) / std::f32::consts::FRAC_PI_4).round() as usize % 4 };
            faces[side].push(panel);
        }
        out.extend(faces.into_iter().filter(|f| !f.is_empty()));
    }
    if !small.is_empty() { out.push(small); }
    out
}

/// Two walls that face the same way and are not the same wall.
fn layers(part: Vec<Panel>, out: &mut Vec<Vec<Panel>>) {
    let way = main_face(&part);
    let depth = |p: &Panel| p.corners.iter().map(|c| way.dot(c.at)).sum::<f32>() / p.corners.len() as f32;
    let flat: f32 = part.iter().map(|p| facing(p).dot(way).abs()).sum::<f32>() / part.iter().map(|p| facing(p).length()).sum::<f32>().max(1e-3);
    if flat < 0.85 { out.push(part); return; }
    let mut part: Vec<(f32, Panel)> = part.into_iter().map(|p| (depth(&p), p)).collect();
    part.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut now = Vec::new();
    let mut last = f32::NEG_INFINITY;
    for (at, panel) in part {
        if at - last > 3.2 && !now.is_empty() { out.push(std::mem::take(&mut now)); }
        last = at;
        now.push(panel);
    }
    out.push(now);
}

/// The way most of a part faces, whichever side of the wall it is on.
fn main_face(part: &[Panel]) -> Vec3 {
    let widest = part.iter().map(facing).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap_or(Vec3::X);
    part.iter().map(facing).map(|n| if n.dot(widest) < 0. { -n } else { n }).sum::<Vec3>().normalize_or(Vec3::X)
}

/// Turn of a box whose first side is the way a part faces.
fn frame(way: Vec3) -> Quat {
    if way.abs().max_element() > 0.985 { return Quat::IDENTITY; }
    let along = way.cross(Vec3::Y).normalize_or(Vec3::Z);
    Quat::from_mat3(&glam::Mat3::from_cols(way, along.cross(way), along))
}

/// Rebuild one mesh from its cut panels. Every attribute is interpolated from
/// the source triangle, so textures and shaders carry over untouched.
struct Skin<'a> {
    source: &'a W3DMesh,
    mesh: W3DMesh,
    bones: Vec<W3dVertInfStruct>,
    faces: Vec<usize>,
}

impl<'a> Skin<'a> {
    fn new(source: &'a W3DMesh) -> Self {
        let mut mesh = source.clone();
        mesh.vertices.clear();
        mesh.indices.clear();
        mesh.vertices_in_render_space = true;
        mesh.vertex_shade_indices = None;
        mesh.per_stage_face_texcoord_ids.clear();
        for layer in &mut mesh.stage_texcoords { layer.clear(); }
        for colors in mesh.per_pass_dcg_colors.iter_mut().chain(&mut mesh.per_pass_dig_colors) { colors.clear(); }
        Self { source, mesh, bones: Vec::new(), faces: Vec::new() }
    }

    fn vertex(&mut self, face: usize, mix: Vec3, at: Vec3, normal: Vec3, bone: u16) -> u32 {
        let s = self.source;
        let ids = [0, 1, 2].map(|k| s.indices[face * 3 + k] as usize);
        let uv = |k: [[f32; 2]; 3]| (Vec2::from(k[0]) * mix.x + Vec2::from(k[1]) * mix.y + Vec2::from(k[2]) * mix.z).to_array();
        let mut color = [0.; 4];
        for (k, w) in ids.iter().zip(mix.to_array()) {
            for (c, v) in color.iter_mut().zip(s.vertices[*k].color) { *c += v * w; }
        }
        self.mesh.vertices.push(W3DVertex {
            position: at.to_array(), normal: normal.to_array(), uv: uv(ids.map(|i| s.vertices[i].uv)), color,
        });
        for (layer, (out, src)) in self.mesh.stage_texcoords.iter_mut().zip(&s.stage_texcoords).enumerate() {
            let own = s.per_stage_face_texcoord_ids.get(layer).and_then(|f| f.get(face)).map(|f| f.map(|i| i as usize));
            let at = own.unwrap_or(ids).map(|i| src.get(i).copied());
            if let [Some(a), Some(b), Some(c)] = at { out.push(uv([a, b, c])); }
        }
        let tint = |src: &Vec<W3dRGBAStruct>, out: &mut Vec<W3dRGBAStruct>| {
            if let [Some(a), Some(b), Some(c)] = ids.map(|i| src.get(i)) {
                let m = |f: fn(&W3dRGBAStruct) -> u8| (f(a) as f32 * mix.x + f(b) as f32 * mix.y + f(c) as f32 * mix.z).round() as u8;
                out.push(W3dRGBAStruct { r: m(|c| c.r), g: m(|c| c.g), b: m(|c| c.b), a: m(|c| c.a) });
            }
        };
        for (src, out) in s.per_pass_dcg_colors.iter().zip(&mut self.mesh.per_pass_dcg_colors) { tint(src, out); }
        for (src, out) in s.per_pass_dig_colors.iter().zip(&mut self.mesh.per_pass_dig_colors) { tint(src, out); }
        self.bones.push(W3dVertInfStruct { bone_idx: bone, pad: [0; 6] });
        self.mesh.vertices.len() as u32 - 1
    }

    fn polygon(&mut self, face: usize, corners: &[Corner], normal: Option<Vec3>, turn: impl Fn(Vec3) -> Vec3, bone: u16) {
        let s = self.source;
        let ids = [0, 1, 2].map(|k| s.indices[face * 3 + k] as usize);
        let base: Vec<u32> = corners.iter().map(|c| {
            let n = normal.unwrap_or_else(|| turn(ids.iter().zip(c.mix.to_array())
                .map(|(i, w)| Vec3::from(s.vertices[*i].normal) * w).sum()).normalize_or(Vec3::Y));
            self.vertex(face, c.mix, c.at, n, bone)
        }).collect();
        for k in 1..base.len() - 1 {
            self.mesh.indices.extend([base[0], base[k], base[k + 1]]);
            self.faces.push(face);
        }
    }

    fn finish(mut self) -> W3DMesh {
        let faces = self.source.indices.len() / 3;
        let map = &self.faces;
        let follow = |ids: &mut Vec<u32>| if ids.len() > 1 && ids.len() == faces {
            *ids = map.iter().map(|f| ids[*f]).collect();
        };
        self.mesh.per_pass_shader_ids.iter_mut().for_each(follow);
        self.mesh.per_pass_stage_texture_ids.iter_mut().flatten().for_each(follow);
        self.mesh.vertex_influences = Some(self.bones);
        self.mesh
    }
}

fn face<const N: usize>(mesh: &mut W3DMesh, bones: &mut Vec<W3dVertInfStruct>, bone: u16, c: [Vec3; N], paint: usize) {
    let n = (c[1] - c[0]).cross(c[2] - c[0]).normalize_or(Vec3::Y);
    let base = mesh.vertices.len() as u32;
    for p in c {
        mesh.vertices.push(W3DVertex {
            position: p.to_array(), normal: n.to_array(),
            uv: [(paint as f32 + 0.5) / COLORS.len() as f32, 0.5], color: [1.; 4],
        });
        bones.push(W3dVertInfStruct { bone_idx: bone, pad: [0; 6] });
    }
    for i in 2..N as u32 {
        mesh.indices.extend([base, base + i - 1, base + i]);
    }
}

/// A rough lump of concrete, `fill` as big as its piece.
fn block(mesh: &mut W3DMesh, bones: &mut Vec<W3dVertInfStruct>, piece: &Piece, fill: f32, bone: u16, seed: u32) {
    let r = |lane: u32| noise(seed ^ (bone as u32).wrapping_mul(0x9E37), lane);
    let half = (piece.half * fill).min(Vec3::splat(9.));
    // An uneven fracture edge with two off-centre tips. The same eight
    // triangles cover a chip on the ground or the exposed core of a wall.
    let point = |x, y, z| piece.at + piece.frame * (half * Vec3::new(x, y, z));
    let phase = r(20) * std::f32::consts::TAU;
    let rim: [Vec3; 4] = std::array::from_fn(|i| {
        let j = i as u32;
        let (z, x) = (phase + (i as f32 + 0.32 * r(j)) * std::f32::consts::FRAC_PI_2).sin_cos();
        let radius = 0.74 + 0.26 * r(4 + j);
        point(x * radius, 0.48 * r(8 + j) - 0.24, z * radius)
    });
    let top = point(0.55 * r(12) - 0.28, 0.62 + 0.38 * r(13), 0.5 * r(14) - 0.25);
    let base = point(0.4 * r(15) - 0.2, -0.7 - 0.3 * r(16), 0.5 * r(17) - 0.25);
    let paint = [0, 1, 3, 0][(r(30) * 3.99) as usize];
    for i in 0..4 {
        let (a, b) = (rim[i], rim[(i + 1) % 4]);
        face(mesh, bones, bone, [a, top, b], paint);
        face(mesh, bones, bone, [a, b, base], 3);
    }
}

fn lump(mesh: &mut W3DMesh, bones: &mut Vec<W3dVertInfStruct>, piece: &Piece, bone: u16, seed: u32) {
    block(mesh, bones, piece, 0.86, bone, seed);
    let r = |lane: u32| noise(seed ^ (bone as u32).wrapping_mul(0x9E37), lane);
    let half = piece.half * 0.86;
    // Steel that tore out of the break.
    for i in 0..(r(31) * 3.4) as u32 {
        let mut at = piece.at + piece.frame * (half * Vec3::new(r(40 + i) - 0.5, 1.6 * r(50 + i) - 0.8, 1.6 * r(60 + i) - 0.8));
        let mut way = (Vec3::new(r(70 + i) - 0.5, 0.7 * r(80 + i), r(90 + i) - 0.5)).normalize_or(Vec3::Y);
        for part in 0..3 {
            let to = at + way * half.max_element() * 0.42;
            let (u, v) = way.any_orthonormal_pair();
            let (u, v) = (u * 0.17, v * 0.17);
            for (a, b) in [(u, v), (v, -u), (-u, -v), (-v, u)] { face(mesh, bones, bone, [at + a, at + b, to + b, to + a], 2); }
            at = to;
            way = (way + Vec3::new(r(100 + i + part) - 0.5, -0.45, r(110 + i + part) - 0.5)).normalize_or(Vec3::Y);
        }
    }
}

/// Broken plaster and gravel under the slabs. It swells up as they come down
/// and closes the gaps between them, then runs out thin over the ground.
fn mound(mesh: &mut W3DMesh, bones: &mut Vec<W3dVertInfStruct>, bone: u16, span: Vec3, mid: Vec3, seed: u32) {
    const ROUND: u32 = 40;
    const RINGS: u32 = 12;
    let filling = Filling::new(span, mid);
    let bump = |i: u32, k: u32, lane| noise(seed ^ (i % ROUND * 131 + k * 977), lane);
    let base = mesh.vertices.len() as u32;
    // Tongues of it lie farther out on some sides than on others.
    let lobes = |angle: f32| (2..7).map(|n| {
        (angle * n as f32 + noise(seed, 90 + n) * std::f32::consts::TAU).sin() * (0.4 + noise(seed, 80 + n)) / (n as f32 + 1.)
    }).sum::<f32>() * 0.17;
    let on = |angle: f32, r: f32, rough: f32| {
        let turn = Vec2::from_angle(angle);
        // A footprint between a circle and the rectangle of the walls.
        let edge = turn / (turn.x.abs().powi(4) + turn.y.abs().powi(4)).powf(0.25);
        let out = edge * r * (1. + lobes(angle) * r);
        // All rays meet in the middle, so they have to agree there.
        let rough = 0.5 + (rough - 0.5) * (r / 0.5).min(1.);
        Vec3::new(mid.x + out.x * span.x * 0.5, filling.swell(r, rough), mid.z + out.y * span.z * 0.5)
    };
    let at = |i: u32, k: u32| on((i % ROUND) as f32 / ROUND as f32 * std::f32::consts::TAU, k as f32 / RINGS as f32 * REACH, bump(i, k, 62));
    for k in 0..=RINGS {
        for i in 0..ROUND {
            let (a, b) = (at(i + 1, k) - at(i + ROUND - 1, k), at(i, (k + 1).min(RINGS)) - at(i, k.saturating_sub(1)));
            let n = a.cross(b).normalize_or(Vec3::Y);
            mesh.vertices.push(W3DVertex {
                position: at(i, k).to_array(), normal: if k == 0 { Vec3::Y } else { n * n.y.signum() }.to_array(),
                uv: [1. - 0.5 / COLORS.len() as f32, 0.5], color: [1.; 4],
            });
            bones.push(W3dVertInfStruct { bone_idx: bone, pad: [0; 6] });
        }
    }
    for (k, i) in (0..RINGS).flat_map(|k| (0..ROUND).map(move |i| (k, i))) {
        let v = |i: u32, k: u32| base + k * ROUND + i % ROUND;
        mesh.indices.extend([v(i, k), v(i + 1, k + 1), v(i, k + 1), v(i, k), v(i + 1, k), v(i + 1, k + 1)]);
    }
    // Chunks stick out of it all over, so it never looks like a blanket when
    // a blast has swept the slabs away.
    let stones = (span.x * span.z / 14.).clamp(90., 420.) as u32;
    for i in 0..stones {
        let r = |lane| noise(seed ^ i.wrapping_mul(0x9E37_79B9), lane);
        // Thick on the heap, with fewer and smaller ones strewn beyond it.
        let far = if i % 5 < 2 { 0.85 + 1.15 * r(70).powi(2) } else { r(70).sqrt() };
        let spot = on(r(71) * std::f32::consts::TAU, far, 0.5);
        let spot = spot.with_y(spot.y.max(0.));
        let size = (0.8 + 3.4 * r(72).powi(2)) * (1.75 - far).clamp(0.30, 1.);
        let half = Vec3::new(size * (0.7 + 0.9 * r(73)), size * (0.3 + 0.5 * r(74)), size * (0.6 + 0.6 * r(75)));
        let first = mesh.vertices.len();
        block(mesh, bones, &Piece { at: Vec3::ZERO, half, frame: Quat::IDENTITY, solid: false, crumb: true, floor: false, room: false }, 1., bone, seed ^ i.wrapping_mul(0x85EB_CA6B));
        let lie = Quat::from_euler(glam::EulerRot::YXZ, r(76) * 6.28, 1.1 * (r(77) - 0.5), 1.1 * (r(78) - 0.5));
        for v in &mut mesh.vertices[first..] {
            v.position = (spot + lie * Vec3::from(v.position)).to_array();
            v.normal = (lie * Vec3::from(v.normal)).to_array();
        }
    }
}

/// Distance along `way` to the nearest wall, if there is one.
fn sight(walls: &[Panel], from: Vec3, way: Vec3) -> Option<f32> {
    let mut near = f32::INFINITY;
    for p in walls {
        let c = &p.corners;
        for k in 1..c.len() - 1 {
            let (a, b) = (c[k].at - c[0].at, c[k + 1].at - c[0].at);
            let h = way.cross(b);
            let det = a.dot(h);
            if det.abs() < 1e-5 { continue; }
            let s = from - c[0].at;
            let u = s.dot(h) / det;
            let q = s.cross(a);
            let v = way.dot(q) / det;
            let t = b.dot(q) / det;
            if u >= 0. && v >= 0. && u + v <= 1. && t > 0. { near = near.min(t); }
        }
    }
    near.is_finite().then_some(near)
}

fn slab(mesh: &mut W3DMesh, bones: &mut Vec<W3dVertInfStruct>, bone: u16, low: Vec3, high: Vec3, top: usize, side: usize) {
    if (high - low).min_element() <= 0.05 { return; }
    let c = |i: u32| Vec3::new(if i & 1 > 0 { high.x } else { low.x }, if i & 2 > 0 { high.y } else { low.y }, if i & 4 > 0 { high.z } else { low.z });
    for (f, paint) in [([1, 3, 7, 5], side), ([0, 4, 6, 2], side), ([2, 6, 7, 3], top), ([0, 1, 5, 4], side), ([4, 5, 7, 6], side), ([0, 2, 3, 1], side)] {
        face(mesh, bones, bone, f.map(c), paint);
    }
}

/// Floors, inner walls and furniture wherever the model encloses space.
fn furnish(walls: &[Panel], low: Vec3, high: Vec3, seed: u32, mesh: &mut W3DMesh, bones: &mut Vec<W3dVertInfStruct>, pieces: &mut Vec<Piece>) {
    let span = high - low;
    if span.x.min(span.z) < 14. || span.y < 9. { return; }
    let storeys = ((span.y - 4.) / STOREY).ceil().clamp(1., 9.);
    let tall = (span.y / storeys).max(STOREY);
    let mut cell = 11f32;
    while (span.x / cell).ceil() * (span.z / cell).ceil() * storeys > ROOMS as f32 * 1.6 { cell *= 1.12; }
    let (nx, nz) = ((span.x / cell).ceil() as u32, (span.z / cell).ceil() as u32);
    let step = Vec2::new(span.x / nx as f32, span.z / nz as f32);
    let mut made = 0;
    for level in 0..storeys as u32 {
        for (i, k) in (0..nx).flat_map(|i| (0..nz).map(move |k| (i, k))) {
            if made >= ROOMS { return; }
            let base = low.y + level as f32 * tall;
            let at = Vec3::new(low.x + (i as f32 + 0.5) * step.x, base + tall * 0.45, low.z + (k as f32 + 0.5) * step.y);
            let Some(above) = sight(walls, at, Vec3::Y) else { continue };
            // How far this stretch reaches before it meets the outer wall.
            let ways = [Vec3::NEG_X, Vec3::X, Vec3::NEG_Z, Vec3::Z].map(|w| sight(walls, at, w));
            let [Some(l), Some(r), Some(b), Some(f)] = ways else { continue };
            let keep = |wall: f32, half: f32| (wall - WALL - 0.4).min(half);
            let from = Vec3::new(at.x - keep(l, step.x * 0.5), base, at.z - keep(b, step.y * 0.5));
            let to = Vec3::new(at.x + keep(r, step.x * 0.5), base, at.z + keep(f, step.y * 0.5));
            let room = (to - from).xz();
            if room.min_element() < 3. { continue; }
            let clear = (above + tall * 0.45 - 1.5).min(tall - 1.2);
            let r = |lane: u32| noise(seed ^ (i * 73 + k * 179 + level * 977), lane);
            // Neighbours share their paint, three cells to a flat.
            let flat = |lane| noise(seed ^ (i / 2 * 31 + k / 2 * 57 + level * 113), lane);
            let bone = pieces.len() as u16;
            let ground = level == 0;
            slab(mesh, bones, bone, from - Vec3::Y * if ground { 0. } else { 1.1 }, to + Vec3::Y * 0.12, 4 + usize::from(flat(1) > 0.6), 3);
            let paint = 6 + (flat(2) * 2.99) as usize;
            if clear > 5. {
                if r(3) < 0.42 && i + 1 < nx { slab(mesh, bones, bone, Vec3::new(to.x - 0.5, base, from.z), Vec3::new(to.x, base + clear, to.z - room.y * 0.3 * f32::from(u8::from(r(4) < 0.5))), paint, paint); }
                if r(5) < 0.42 && k + 1 < nz { slab(mesh, bones, bone, Vec3::new(from.x + room.x * 0.3 * f32::from(u8::from(r(6) < 0.5)), base, to.z - 0.5), Vec3::new(to.x, base + clear, to.z), paint, paint); }
                let spot = |w: f32, d: f32, lane| Vec3::new(from.x + 0.6 + (room.x - w - 1.8).max(0.) * r(lane), base + 0.12, from.z + 0.6 + (room.y - d - 1.8).max(0.) * r(lane + 1));
                let mut put = |p: Vec3, w: f32, h: f32, d: f32, top: usize, side: usize| if w < room.x - 1. && d < room.y - 1. { slab(mesh, bones, bone, p, p + Vec3::new(w, h, d), top, side) };
                match (r(7) * 5.) as u32 {
                    0 => { let p = spot(3.4, 6.4, 10); put(p, 3.4, 1.5, 6.4, 9 + (r(8) * 2.99) as usize, 4); put(p + Vec3::new(0., 1.5, 0.), 3.4, 0.6, 1.4, 9, 9); }
                    1 => { let p = spot(4.4, 3., 10); put(p + Vec3::Y * 2.2, 4.4, 0.35, 3., 4, 4); put(p + Vec3::new(1.7, 0., 1.), 1., 2.2, 1., 4, 4); }
                    2 => { let p = spot(1.4, 5., 10); put(p, 1.4, clear.min(7.), 5., 4, 4); }
                    3 => { let p = spot(6., 2.4, 10); let c = 10 + usize::from(r(8) > 0.5); put(p, 6., 1.4, 2.4, c, c); put(p + Vec3::Y * 1.4, 6., 1.6, 0.7, c, c); }
                    _ => {}
                }
            }
            let half = Vec3::new(room.x * 0.5, tall * 0.2, room.y * 0.5);
            pieces.push(Piece { at: Vec3::new((from.x + to.x) * 0.5, base + half.y - 1.1, (from.z + to.z) * 0.5), half, frame: Quat::IDENTITY, solid: false, crumb: false, floor: false, room: true });
            made += 1;
        }
    }
}

pub(in crate::graphics::render_pipeline) fn colors() -> Vec<u8> { COLORS.concat() }

/// Room behind each face before the next one, up to twice the wall. A pole or
/// a plank must not grow a body thicker than itself.
fn behind(walls: &[Panel]) -> Vec<f32> {
    let boxes: Vec<_> = walls.iter().map(|w| bounds(std::slice::from_ref(w))).collect();
    walls.iter().map(|w| {
        let Some(way) = facing(w).try_normalize().map(|n| -n) else { return 0. };
        let from = w.corners.iter().map(|c| c.at).sum::<Vec3>() / w.corners.len() as f32;
        let (near, far) = (from.min(from + way * 2. * WALL) - 0.05, from.max(from + way * 2. * WALL) + 0.05);
        let mut room = 2. * WALL;
        for (o, (low, high)) in walls.iter().zip(&boxes) {
            if std::ptr::eq(o, w) || low.cmpgt(far).any() || high.cmplt(near).any() { continue; }
            let n = facing(o);
            let slope = n.dot(way);
            // Only the far side of the same thing, not a wall that joins it.
            if slope < 0.25 * n.length() { continue; }
            let t = n.dot(o.corners[0].at - from) / slope;
            if !(-0.01..room).contains(&t) { continue; }
            let p = from + way * t;
            let inside = (0..o.corners.len()).all(|i| {
                let (a, b) = (o.corners[i].at, o.corners[(i + 1) % o.corners.len()].at);
                (b - a).cross(p - a).dot(n) >= -1e-3 * n.length()
            });
            if inside { room = t.max(0.); }
        }
        room
    }).collect()
}

/// `meshes` are those of every model the building is made of, and `pose` gives
/// each one its place in the standing building.
pub(super) fn shatter(name: &str, meshes: &[&W3DMesh], axis: Mat4, pose: impl Fn(usize) -> Option<Mat4>) -> Option<Shape> {
    let (mut walls, mut slab) = (Vec::new(), Vec::new());
    let mut turns = vec![Mat4::IDENTITY; meshes.len()];
    for (index, mesh) in meshes.iter().enumerate() {
        if mesh.vertex_influences.is_some() || mesh.vertices.is_empty() { continue; }
        let Some(local) = pose(index) else { continue };
        let place = if mesh.vertices_in_render_space { local } else { local * axis };
        turns[index] = place;
        for face in 0..mesh.indices.len() / 3 {
            let ids = [0, 1, 2].map(|k| mesh.indices[face * 3 + k] as usize);
            let Some(points) = ids.iter().map(|i| mesh.vertices.get(*i)).collect::<Option<Vec<_>>>() else { continue };
            let corners: Vec<Corner> = points.iter().zip(Vec3::AXES)
                .map(|(v, mix)| Corner { at: place.transform_point3(Vec3::from(v.position)), mix }).collect();
            if corners.iter().any(|c| !c.at.is_finite()) { continue; }
            let up = (corners[1].at - corners[0].at).cross(corners[2].at - corners[0].at).normalize_or_zero().y;
            let flat = up.abs() > 0.8 && corners.iter().all(|c| c.at.y < 3.);
            if flat { &mut slab } else { &mut walls }.push(Panel { mesh: index, face, corners });
        }
    }
    if walls.is_empty() { return None; }
    let (low, high) = bounds(&walls);
    let span = high - low;
    if span.max_element() > 900. || span.max_element() < 6. { return None; }
    let seed = crc32fast::hash(name.as_bytes());
    let bodies: std::collections::HashMap<(usize, usize), f32> = walls.iter().zip(behind(&walls))
        .map(|(w, room)| ((w.mesh, w.face), (room * 0.48).min(WALL))).collect();
    let mut size = (span.x * span.y.max(8.) * span.z / 150.).cbrt().clamp(6.5, 26.) * 1.05;
    let mut parts = Vec::new();
    // Roofs come in slabs of their own, small enough to go where their wall went.
    let (lids, sides): (Vec<Panel>, Vec<Panel>) = walls.iter().cloned().partition(|p| {
        let c = &p.corners;
        (c[1].at - c[0].at).cross(c[2].at - c[0].at).normalize_or_zero().y.abs() > 0.8
    });
    loop {
        let mut cut = Vec::new();
        for solid in solids(sides.clone(), size) { split(solid, size, seed, 0, &mut cut); }
        if !lids.is_empty() { split(lids.clone(), size * 0.9, seed ^ 3, 0, &mut cut); }
        for part in cut { layers(part, &mut parts); }
        if parts.len() <= MOST { break; }
        size *= 1.2;
        parts.clear();
    }
    // Floors crack into bigger tiles.
    let first_tile = parts.len();
    split(slab, size * 1.25, seed ^ 5, 0, &mut parts);
    // Bone 0 never moves. It carries nothing.
    let mut pieces = vec![Piece { at: Vec3::ZERO, half: Vec3::ONE, frame: Quat::IDENTITY, solid: false, crumb: false, floor: false, room: false }];
    let mut core = W3DMesh::new("RUIN".into());
    core.vertices_in_render_space = true;
    let mut bones = Vec::new();
    let mut skins: Vec<Option<Skin>> = meshes.iter().map(|_| None).collect();
    for (index, part) in parts.iter().enumerate() {
        let floor = index >= first_tile;
        let bone = pieces.len() as u16;
        let mut area = 0.;
        for panel in part {
            let c = &panel.corners;
            let cross = (1..c.len() - 1).map(|k| (c[k].at - c[0].at).cross(c[k + 1].at - c[0].at)).sum::<Vec3>();
            area += cross.length() * 0.5;
            let Some(normal) = cross.try_normalize() else { continue };
            let skin = skins[panel.mesh].get_or_insert_with(|| Skin::new(meshes[panel.mesh]));
            let turn = turns[panel.mesh];
            skin.polygon(panel.face, c, None, |n| turn.transform_vector3(n), bone);
            // Give the skin a body: an inside and broken edges.
            if cross.length() < 5. { continue; }
            // Wire and glass have no inside, and neither has what is drawn
            // from both sides.
            let cover = &meshes[panel.mesh].material;
            let wall = bodies.get(&(panel.mesh, panel.face)).copied().unwrap_or(WALL);
            if cover.alpha_test_enabled || !matches!(cover.blend_mode, BlendMode::Opaque) || wall < 0.05 { continue; }
            let inner: Vec<Corner> = c.iter().map(|c| Corner { at: c.at - normal * wall, ..*c }).collect();
            let back: Vec<Corner> = inner.iter().rev().copied().collect();
            skin.polygon(panel.face, &back, Some(-normal), |n| n, bone);
            for i in 0..c.len() {
                let j = (i + 1) % c.len();
                let out = (c[j].at - c[i].at).cross(normal).normalize_or(normal);
                if c[i].at.distance_squared(c[j].at) < 2. { continue; }
                skin.polygon(panel.face, &[c[i], inner[i], inner[j], c[j]], Some(out), |n| n, bone);
            }
        }
        // The box around it, with the thickness the wall was given.
        let frame = if floor { Quat::IDENTITY } else { frame(main_face(part)) };
        let back = frame.conjugate();
        let (low, high) = part.iter().flat_map(|p| {
            let inward = facing(p).normalize_or_zero() * WALL;
            p.corners.iter().flat_map(move |c| [c.at, c.at - inward])
        }).map(|p| back * p).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| (a.min(p), b.max(p)));
        let half = ((high - low) * 0.5).max(Vec3::splat(0.4));
        let piece = Piece { at: frame * ((low + high) * 0.5), half, frame, solid: !floor && area > 60., crumb: false, floor, room: false };
        if piece.solid { lump(&mut core, &mut bones, &piece, bone, seed); }
        pieces.push(piece);
    }
    furnish(&walls, low, high, seed, &mut core, &mut bones, &mut pieces);
    let solid: Vec<Piece> = pieces.iter().filter(|p| p.solid).copied().collect();
    let r = |i: usize, lane| noise(seed ^ (i as u32).wrapping_mul(0x9E37_79B9), lane);
    for i in 0..if solid.is_empty() { 0 } else { CRUMBS.min(solid.len() * 2) } {
        let from = &solid[i % solid.len()];
        let size = 0.36 + 1.28 * r(i, 1).powi(3);
        let at = from.at + from.frame * (from.half * Vec3::new(r(i, 2) - 0.5, r(i, 3) - 0.5, r(i, 4) - 0.5) * 1.6);
        let half = Vec3::new(size * (0.7 + 0.8 * r(i, 5)), size * (0.5 + 0.4 * r(i, 6)), size * (0.7 + 0.8 * r(i, 7)));
        let piece = Piece { at, half, frame: Quat::IDENTITY, solid: false, crumb: true, floor: false, room: false };
        block(&mut core, &mut bones, &piece, 1., pieces.len() as u16, seed);
        pieces.push(piece);
    }
    mound(&mut core, &mut bones, pieces.len() as u16, span, (low + high) * 0.5, seed);
    core.vertex_influences = Some(bones);
    let skins = skins.into_iter().enumerate()
        .filter_map(|(i, s)| s.filter(|s| !s.mesh.indices.is_empty()).map(|s| (i, s.finish()))).collect();
    Some(Shape { skins, core, filling: Filling::new(span, (low + high) * 0.5), pieces, radius: Vec2::new(span.x, span.z).max_element() * 0.5 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(size: f32) -> Vec<Corner> {
        [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|(x, y)| Corner { at: Vec3::new(x, y, 0.) * size, mix: Vec3::new(1. - x, x, y) }).to_vec()
    }

    fn area(c: &[Corner]) -> f32 {
        (1..c.len() - 1).map(|k| (c[k].at - c[0].at).cross(c[k + 1].at - c[0].at)).sum::<Vec3>().length() * 0.5
    }

    #[test]
    fn a_closed_house_gets_storeys_inside_its_walls_and_an_open_shed_none() {
        let side = |a: Vec3, b: Vec3, c: Vec3, d: Vec3| Panel { mesh: 0, face: 0, corners: [a, b, c, d].map(|at| Corner { at, mix: Vec3::X }).to_vec() };
        let p = |x: f32, y: f32, z: f32| Vec3::new(x * 40., y * 27., z * 30.);
        let mut walls = vec![
            side(p(0., 0., 0.), p(1., 0., 0.), p(1., 1., 0.), p(0., 1., 0.)), side(p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)),
            side(p(0., 0., 0.), p(0., 0., 1.), p(0., 1., 1.), p(0., 1., 0.)), side(p(1., 0., 0.), p(1., 0., 1.), p(1., 1., 1.), p(1., 1., 0.)),
            side(p(0., 1., 0.), p(1., 1., 0.), p(1., 1., 1.), p(0., 1., 1.)),
        ];
        let rooms = |walls: &[Panel]| {
            let (mut mesh, mut bones, mut pieces) = (W3DMesh::new("t".into()), Vec::new(), Vec::new());
            furnish(walls, Vec3::ZERO, p(1., 1., 1.), 3, &mut mesh, &mut bones, &mut pieces);
            assert!(mesh.vertices.iter().all(|v| Vec3::from(v.position).cmpge(Vec3::new(0., -2., 0.)).all() && Vec3::from(v.position).cmple(p(1., 1., 1.)).all()));
            pieces
        };
        let house = rooms(&walls);
        assert!((16..=ROOMS).contains(&house.len()), "{}", house.len());
        assert!(house.iter().any(|r| r.at.y > 10.));
        walls.truncate(1);
        assert!(rooms(&walls).is_empty());
    }

    #[test]
    fn a_pole_gets_no_body_thicker_than_itself() {
        let quad = |c: [Vec3; 4]| Panel { mesh: 0, face: 0, corners: c.map(|at| Corner { at, mix: Vec3::X }).to_vec() };
        let sheet = |x: f32, out: f32| {
            let mut c = [Vec3::new(x, 0., 0.), Vec3::new(x, 9., 0.), Vec3::new(x, 9., 1.), Vec3::new(x, 0., 1.)];
            if (c[1] - c[0]).cross(c[2] - c[0]).x * out < 0. { c.reverse(); }
            quad(c)
        };
        // Both sides of a pole, a sheet drawn from both sides, and a wall.
        let room = behind(&[sheet(0., -1.), sheet(1., 1.), sheet(20., -1.), sheet(20., 1.), sheet(40., 1.)]);
        assert!((room[0] - 1.).abs() < 0.01 && (room[1] - 1.).abs() < 0.01, "{room:?}");
        assert!(room[2] < 0.05 && room[3] < 0.05 && room[4] >= 2. * WALL, "{room:?}");
    }

    #[test]
    fn a_hall_breaks_into_flat_slabs_and_a_post_stays_whole() {
        let boxed = |low: Vec3, high: Vec3| {
            let p = |x: f32, y: f32, z: f32| low + (high - low) * Vec3::new(x, y, z);
            [[p(0., 0., 0.), p(1., 0., 0.), p(1., 1., 0.), p(0., 1., 0.)], [p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)],
                [p(0., 0., 0.), p(0., 0., 1.), p(0., 1., 1.), p(0., 1., 0.)], [p(1., 0., 0.), p(1., 0., 1.), p(1., 1., 1.), p(1., 1., 0.)]]
                .map(|c| Panel { mesh: 0, face: 0, corners: c.map(|at| Corner { at, mix: Vec3::X }).to_vec() })
        };
        let mut walls = boxed(Vec3::ZERO, Vec3::new(40., 20., 6.)).to_vec();
        walls.extend(boxed(Vec3::new(60., 0., 0.), Vec3::new(62., 20., 2.)));
        let mut parts = Vec::new();
        for solid in solids(walls, 12.) {
            let mut cut = Vec::new();
            split(solid, 12., 5, 0, &mut cut);
            for part in cut { layers(part, &mut parts); }
        }
        for part in &parts {
            let (low, high) = bounds(part);
            if low.x > 50. { assert_eq!(part.len() % 4, 0); continue; }
            assert!((high - low).min_element() < 0.01, "{low} {high}");
        }
    }

    #[test]
    fn cuts_lose_no_wall_and_leave_pieces_of_the_asked_size() {
        let mut parts = Vec::new();
        split(vec![Panel { mesh: 0, face: 0, corners: quad(60.) }], 14., 7, 0, &mut parts);
        assert!(parts.len() > 12);
        let total: f32 = parts.iter().flatten().map(|p| area(&p.corners)).sum();
        assert!((total - 3600.).abs() < 1., "{total}");
        for part in &parts {
            let (low, high) = bounds(part);
            assert!((high - low).max_element() < 18.);
        }
    }
}
