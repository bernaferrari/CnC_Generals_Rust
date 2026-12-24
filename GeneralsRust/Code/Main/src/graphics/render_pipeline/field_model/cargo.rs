//! Pick-up crates: one ribbed field case on a pallet, strapped down, with a
//! lid that says from above what is inside.
use super::{W3DMesh, W3DVertex};
use glam::Vec3;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Goods { Money, Salvage }

const COLORS: [[u8; 4]; 7] = [
    [74, 84, 48, 255], [24, 26, 28, 255], [226, 158, 34, 255], [150, 112, 68, 255],
    [104, 110, 116, 255], [206, 214, 190, 255], [214, 82, 30, 255],
];
const OLIVE: usize = 0;
const BLACK: usize = 1;
const GOLD: usize = 2;
const WOOD: usize = 3;
const STEEL: usize = 4;
const PAPER: usize = 5;
const ORANGE: usize = 6;

fn vertex(position: Vec3, normal: Vec3, paint: usize) -> W3DVertex {
    W3DVertex {
        position: position.to_array(), normal: normal.to_array(),
        uv: [(paint as f32 + 0.5) / COLORS.len() as f32, 0.5], color: [1.; 4],
    }
}

/// What is inside, and how far below this mesh's pivot the ground lies.
/// The last part is false for loose panels the new case has no use for.
fn part(mesh: &W3DMesh) -> Option<(Goods, f32, bool)> {
    let (goods, body, below) = match mesh.container_name.to_ascii_lowercase().as_str() {
        "pmuncrate" | "pmuncrate02" => (Goods::Money, "BOX01", 8.99),
        "pmuncrate03" => (Goods::Money, "BOX01", 0.),
        "pmjnkcrate" => (Goods::Salvage, "PMJNKCRATE1", 0.),
        _ => return None,
    };
    let named = |name: &str| mesh.name.eq_ignore_ascii_case(name);
    Some((goods, below, named(body)))
}

pub(in crate::graphics::render_pipeline) fn supported(mesh: &W3DMesh) -> bool { part(mesh).is_some() }

/// A box from `low` to `high`, turned about the vertical through its middle.
fn block(mesh: &mut W3DMesh, low: Vec3, high: Vec3, turn: f32, paint: usize) {
    let (mid, half) = ((low + high) * 0.5, (high - low) * 0.5);
    let spin = glam::Quat::from_rotation_y(turn);
    for axis in 0..3 {
        for side in [-1., 1.] {
            let mut n = Vec3::ZERO;
            n[axis] = side;
            let (u, v) = (Vec3::new(n.y, n.z, n.x), n.cross(Vec3::new(n.y, n.z, n.x)));
            let base = mesh.vertices.len() as u32;
            for (a, b) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                mesh.vertices.push(vertex(mid + spin * ((n + a * u + b * v) * half), spin * n, paint));
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
        }
    }
}

pub(super) fn build(source: &W3DMesh) -> Option<(W3DMesh, Vec<u8>)> {
    let (goods, below, body) = part(source)?;
    let mut mesh = W3DMesh::new(source.name.clone());
    mesh.vertices_in_render_space = true;
    mesh.source_attributes = source.source_attributes;
    if !body {
        mesh.vertices = vec![W3DVertex { ..vertex(Vec3::ZERO, Vec3::Y, 0) }; 3];
        mesh.indices = vec![0, 1, 2];
        return Some((mesh, COLORS.concat()));
    }
    let (shell, mark) = match goods {
        Goods::Money => (OLIVE, GOLD),
        Goods::Salvage => (STEEL, ORANGE),
    };
    let mut put = |x: [f32; 2], y: [f32; 2], z: [f32; 2], turn: f32, paint| block(
        &mut mesh, Vec3::new(x[0], y[0] - below, z[0]), Vec3::new(x[1], y[1] - below, z[1]), turn, paint);
    // Pallet: three runners under slats that let the ground show through.
    for x in [-5.6, 0., 5.6] { put([x - 0.7, x + 0.7], [0., 1.1], [-8.2, 8.2], 0., WOOD); }
    for k in 0..5 { let z = -7.2 + 3.6 * k as f32; put([-6.6, 6.6], [1.1, 1.6], [z - 1.2, z + 1.2], 0., WOOD); }
    // Case and lid, with a dark seam between them.
    put([-5.6, 5.6], [1.6, 7.0], [-7.2, 7.2], 0., shell);
    put([-5.35, 5.35], [7.0, 7.4], [-6.95, 6.95], 0., BLACK);
    put([-5.8, 5.8], [7.4, 9.4], [-7.4, 7.4], 0., shell);
    // Corner guards and ribs catch the light, and give the sides a shadow.
    for x in [-5.6, 5.6] { for z in [-7.2, 7.2] { put([x - 0.6, x + 0.6], [1.6, 9.7], [z - 0.6, z + 0.6], 0., BLACK); } }
    for z in [-3.6, 3.6] {
        put([-6.05, 6.05], [1.7, 9.65], [z - 0.55, z + 0.55], 0., mark);
        put([-6.4, 6.4], [6.4, 7.6], [z - 0.8, z + 0.8], 0., STEEL);
    }
    // The emblem lies on the lid, where the player looks.
    match goods {
        Goods::Money => for (k, turn) in [0.12, -0.2, 0.05].into_iter().enumerate() {
            let y = 9.4 + 0.9 * k as f32;
            put([-2.9, 2.9], [y, y + 0.85], [-1.7, 1.7], turn, PAPER);
            put([-0.6, 0.6], [y, y + 0.9], [-1.75, 1.75], turn, GOLD);
        },
        // Gun barrels and a spare wheel hub, roped to the lid.
        Goods::Salvage => {
            for (z, turn) in [(-2.4, 0.15), (-0.4, -0.1), (1.4, 0.3)] {
                put([-6.4, 5.2], [9.4, 10.5], [z - 0.55, z + 0.55], turn, BLACK);
            }
            put([-1.2, 2.6], [9.5, 11.4], [2.2, 6.0], 0.6, ORANGE);
            put([-0.4, 1.8], [11.4, 11.8], [3.0, 5.2], 0.6, BLACK);
        }
    }
    Some((mesh, COLORS.concat()))
}

#[test]
fn every_crate_is_a_closed_case_with_its_own_lid() {
    let mut seen = Vec::new();
    for model in ["PMUNCRATE", "PMJNKCRATE"] {
        let mut source = W3DMesh::new(if model == "PMUNCRATE" { "BOX01" } else { "PMJNKCRATE1" }.into());
        source.container_name = model.into();
        let (mesh, _) = build(&source).unwrap();
        assert!(mesh.indices.len() / 3 < 450);
        for tri in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| &mesh.vertices[tri[i] as usize]);
            let [p, q, r] = [a, b, c].map(|v| Vec3::from_array(v.position));
            assert!((q - p).cross(r - p).dot(Vec3::from_array(a.normal)) > 0., "{model}");
        }
        let shape: Vec<_> = mesh.vertices.iter().map(|v| (v.position, v.uv)).collect();
        assert!(!seen.contains(&shape));
        seen.push(shape);
    }
    assert!(build(&W3DMesh::new("BOX01".into())).is_none());
}
