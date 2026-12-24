//! Break a building model into solid pieces. Tilted planes cut the space it
//! stands in until every part is small enough to be one piece, and its walls
//! are clipped along those cuts, so nothing shows until the pieces move.
//! Each piece is one bone of an ordinary skinned mesh.
use crate::assets::models::{W3DMesh, W3DModel, W3DVertex};
use crate::game_logic::gunnery::noise;
use glam::{Mat4, Vec2, Vec3};
use ww3d_core::w3d_format::{W3dRGBAStruct, W3dVertInfStruct};

pub(in crate::graphics::render_pipeline) const MODEL: &str = "@ruin:";
const WALL: f32 = 1.3;
const MOST: usize = 190;
/// Loose crumbs of concrete that cover the floor.
const CRUMBS: usize = 260;
/// Colours of the bare insides: concrete, darker concrete, steel.
const COLORS: [[u8; 4]; 4] = [[150, 144, 134, 255], [116, 111, 104, 255], [92, 58, 42, 255], [178, 170, 156, 255]];

#[derive(Clone, Copy, Debug)]
pub(super) struct Piece {
    /// Centre and half size in the model's own space, Y up.
    pub at: Vec3,
    pub half: Vec3,
    /// Bare concrete behind the cladding.
    pub solid: bool,
    /// Loose filling, unseen until its wall breaks.
    pub crumb: bool,
    /// Part of the floor. It cracks and follows the ground.
    pub floor: bool,
}

#[derive(Debug)]
pub(in crate::graphics) struct Shape {
    /// Index of the mesh it came from, and its pieces.
    pub skins: Vec<(usize, W3DMesh)>,
    pub core: W3DMesh,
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

fn quad(mesh: &mut W3DMesh, bones: &mut Vec<W3dVertInfStruct>, bone: u16, c: [Vec3; 4], paint: usize) {
    let n = (c[1] - c[0]).cross(c[2] - c[0]).normalize_or(Vec3::Y);
    let base = mesh.vertices.len() as u32;
    for p in c {
        mesh.vertices.push(W3DVertex {
            position: p.to_array(), normal: n.to_array(),
            uv: [(paint as f32 + 0.5) / COLORS.len() as f32, 0.5], color: [1.; 4],
        });
        bones.push(W3dVertInfStruct { bone_idx: bone, pad: [0; 6] });
    }
    mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
}

/// A rough lump of concrete, `fill` as big as its piece.
fn block(mesh: &mut W3DMesh, bones: &mut Vec<W3dVertInfStruct>, piece: &Piece, fill: f32, bone: u16, seed: u32) {
    let r = |lane: u32| noise(seed ^ (bone as u32).wrapping_mul(0x9E37), lane);
    let half = (piece.half * fill).min(Vec3::new(9., 7., 9.));
    let corner: Vec<Vec3> = (0..8u32).map(|i| {
        let sign = Vec3::new(if i & 1 > 0 { 1. } else { -1. }, if i & 2 > 0 { 1. } else { -1. }, if i & 4 > 0 { 1. } else { -1. });
        piece.at + sign * half * Vec3::new(0.62 + 0.38 * r(i), 0.62 + 0.38 * r(i + 8), 0.62 + 0.38 * r(i + 16))
    }).collect();
    let paint = [0, 1, 3, 0][(r(30) * 3.99) as usize];
    for f in [[1, 3, 7, 5], [0, 4, 6, 2], [2, 6, 7, 3], [0, 1, 5, 4], [4, 5, 7, 6], [0, 2, 3, 1]] {
        quad(mesh, bones, bone, f.map(|i| corner[i]), paint);
    }
}

fn lump(mesh: &mut W3DMesh, bones: &mut Vec<W3dVertInfStruct>, piece: &Piece, bone: u16, seed: u32) {
    block(mesh, bones, piece, 0.86, bone, seed);
    let r = |lane: u32| noise(seed ^ (bone as u32).wrapping_mul(0x9E37), lane);
    let half = piece.half * 0.86;
    // Steel that tore out of the break.
    for i in 0..(r(31) * 3.4) as u32 {
        let mut at = piece.at + half * Vec3::new(r(40 + i) - 0.5, r(50 + i) - 0.5, r(60 + i) - 0.5);
        let mut way = (Vec3::new(r(70 + i) - 0.5, 0.7 * r(80 + i), r(90 + i) - 0.5)).normalize_or(Vec3::Y);
        for part in 0..3 {
            let to = at + way * half.max_element() * 0.62;
            let (u, v) = way.any_orthonormal_pair();
            let (u, v) = (u * 0.17, v * 0.17);
            for (a, b) in [(u, v), (v, -u), (-u, -v), (-v, u)] { quad(mesh, bones, bone, [at + a, at + b, to + b, to + a], 2); }
            at = to;
            way = (way + Vec3::new(r(100 + i + part) - 0.5, -0.45, r(110 + i + part) - 0.5)).normalize_or(Vec3::Y);
        }
    }
}

pub(in crate::graphics::render_pipeline) fn colors() -> Vec<u8> { COLORS.concat() }

/// `pose` gives each mesh its place in the standing building.
pub(super) fn shatter(model: &W3DModel, axis: Mat4, pose: impl Fn(usize) -> Option<Mat4>) -> Option<Shape> {
    let (mut walls, mut slab) = (Vec::new(), Vec::new());
    let mut turns = vec![Mat4::IDENTITY; model.meshes.len()];
    for (index, mesh) in model.meshes.iter().enumerate() {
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
    let seed = crc32fast::hash(model.name.as_bytes());
    let mut size = (span.x * span.y.max(8.) * span.z / 150.).cbrt().clamp(6.5, 30.) * 1.35;
    let mut parts = Vec::new();
    loop {
        split(walls.clone(), size, seed, 0, &mut parts);
        if parts.len() <= MOST { break; }
        size *= 1.2;
        parts.clear();
    }
    // Floors crack into bigger tiles.
    let first_tile = parts.len();
    split(slab, size * 1.25, seed ^ 5, 0, &mut parts);
    // Bone 0 never moves. It carries nothing.
    let mut pieces = vec![Piece { at: Vec3::ZERO, half: Vec3::ONE, solid: false, crumb: false, floor: false }];
    let mut core = W3DMesh::new("RUIN".into());
    core.vertices_in_render_space = true;
    let mut bones = Vec::new();
    let mut skins: Vec<Option<Skin>> = model.meshes.iter().map(|_| None).collect();
    for (index, part) in parts.iter().enumerate() {
        let floor = index >= first_tile;
        let (low, high) = bounds(part);
        let bone = pieces.len() as u16;
        let mut area = 0.;
        for panel in part {
            let c = &panel.corners;
            let cross = (1..c.len() - 1).map(|k| (c[k].at - c[0].at).cross(c[k + 1].at - c[0].at)).sum::<Vec3>();
            area += cross.length() * 0.5;
            let Some(normal) = cross.try_normalize() else { continue };
            let skin = skins[panel.mesh].get_or_insert_with(|| Skin::new(&model.meshes[panel.mesh]));
            let turn = turns[panel.mesh];
            skin.polygon(panel.face, c, None, |n| turn.transform_vector3(n), bone);
            // Give the skin a body: an inside and broken edges.
            if cross.length() < 5. { continue; }
            let inner: Vec<Corner> = c.iter().map(|c| Corner { at: c.at - normal * WALL, ..*c }).collect();
            let back: Vec<Corner> = inner.iter().rev().copied().collect();
            skin.polygon(panel.face, &back, Some(-normal), |n| n, bone);
            for i in 0..c.len() {
                let j = (i + 1) % c.len();
                let out = (c[j].at - c[i].at).cross(normal).normalize_or(normal);
                if c[i].at.distance_squared(c[j].at) < 2. { continue; }
                skin.polygon(panel.face, &[c[i], inner[i], inner[j], c[j]], Some(out), |n| n, bone);
            }
        }
        let half = ((high - low) * 0.5).max(Vec3::splat(0.4));
        let piece = Piece { at: (low + high) * 0.5, half, solid: !floor && area > 60. && half.min_element() > 0.9, crumb: false, floor };
        if piece.solid { lump(&mut core, &mut bones, &piece, bone, seed); }
        pieces.push(piece);
    }
    let solid: Vec<Piece> = pieces.iter().filter(|p| p.solid).copied().collect();
    let r = |i: usize, lane| noise(seed ^ (i as u32).wrapping_mul(0x9E37_79B9), lane);
    for i in 0..if solid.is_empty() { 0 } else { CRUMBS.min(solid.len() * 5) } {
        let from = &solid[i % solid.len()];
        let size = 0.55 + 1.9 * r(i, 1).powi(3);
        let at = from.at + from.half * Vec3::new(r(i, 2) - 0.5, r(i, 3) - 0.5, r(i, 4) - 0.5) * 1.6;
        let half = Vec3::new(size * (0.7 + 0.8 * r(i, 5)), size * (0.5 + 0.4 * r(i, 6)), size * (0.7 + 0.8 * r(i, 7)));
        let piece = Piece { at, half, solid: false, crumb: true, floor: false };
        block(&mut core, &mut bones, &piece, 1., pieces.len() as u16, seed);
        pieces.push(piece);
    }
    core.vertex_influences = Some(bones);
    let skins = skins.into_iter().enumerate()
        .filter_map(|(i, s)| s.filter(|s| !s.mesh.indices.is_empty()).map(|s| (i, s.finish()))).collect();
    Some(Shape { skins, core, pieces, radius: Vec2::new(span.x, span.z).max_element() * 0.5 })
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
