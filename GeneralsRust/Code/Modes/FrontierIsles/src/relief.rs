//! A continuous ridge field on the hex lattice. All six sectors share
//! their boundary vertices, with a level shoulder for roads and buildings.
use super::island::hash;
use glam::{Vec2, Vec3};
use std::f32::consts::TAU;

pub(super) fn noise(p: Vec2, seed: u32) -> f32 {
    let cell = p.floor().as_ivec2();
    let f = p - p.floor();
    let t = f * f * (3. - 2. * f);
    let sample = |x: i32, y: i32| {
        hash(seed ^ (x as u32).wrapping_mul(731) ^ (y as u32).wrapping_mul(19001)) as f32
            / u32::MAX as f32
    };
    let row = |y| sample(cell.x, y) * (1. - t.x) + sample(cell.x + 1, y) * t.x;
    row(cell.y) * (1. - t.y) + row(cell.y + 1) * t.y
}
fn elevation(p: Vec2, seed: u32, rotation: Vec2) -> f32 {
    let d = p.abs();
    let edge = d.x.max(0.5 * d.x + 0.8660254 * d.y);
    let rim = ((0.75 - edge.max(p.length() * 0.94)) / 0.34).clamp(0., 1.);
    let q = rotation.rotate(p);
    let fold = noise(q * 2.9, seed) - 0.5;
    let axis = q.y + 0.39 * fold + 0.09 * (q.x * 7.).sin();
    let ridge = (1. - axis.abs() * 2.4).max(0.);
    let spur = (1. - (q.x * 0.72 - q.y + fold * 0.3 + 0.17).abs() * 3.4).max(0.);
    let detail = (noise(q * 8., seed) - 0.5) * 0.115 + (noise(q * 18., seed) - 0.5) * 0.05;
    rim * rim
        * (3. - 2. * rim)
        * (0.085 + 0.33 * ridge.max(spur * 0.69) + detail + 0.13 * fold).max(0.005)
}
pub struct Surface {
    pub vertices: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub faces: Vec<[usize; 3]>,
}
pub fn build(seed: u32) -> Surface {
    const N: i32 = 32;
    let turn = Vec2::from_angle((seed % 360) as f32 * TAU / 360.);
    let mut vertices = Vec::new();
    let mut faces = Vec::new();
    let mut ids = [[0; 65]; 65];
    for i in -N..=N {
        for j in -N..=N {
            if (i + j).abs() > N {
                continue;
            }
            let p = Vec2::new(0.8660254 * i as f32, 0.5 * i as f32 + j as f32) * (1. / N as f32);
            ids[(i + N) as usize][(j + N) as usize] = vertices.len();
            vertices.push(p.extend(elevation(p, seed, turn)));
        }
    }
    let mut normals = vec![Vec3::ZERO; vertices.len()];
    for i in 0..2 * N as usize {
        for j in 0..2 * N as usize {
            let s = (i + j) as i32 - 2 * N;
            let [a, b, c, d] = [ids[i][j], ids[i + 1][j], ids[i][j + 1], ids[i + 1][j + 1]];
            if (-N..N).contains(&s) {
                faces.push([a, b, c]);
            }
            if (-N..N).contains(&(s + 1)) {
                faces.push([b, d, c]);
            }
        }
    }
    for indices in &faces {
        let [a, b, c] = indices.map(|k| vertices[k]);
        let normal = (b - a).cross(c - a);
        for &id in indices {
            normals[id] += normal
        }
    }
    for n in &mut normals {
        *n = n.normalize_or_zero()
    }
    Surface {
        vertices,
        normals,
        faces,
    }
}

#[test]
fn ridges_have_level_edges_and_shared_normals() {
    let m = build(7);
    assert_eq!(m.faces.len(), 6 * 32 * 32);
    assert!(m.normals.iter().all(|v| v.z > 0.));
    assert!(m.vertices.iter().any(|p| p.z > 0.3));
    assert!(
        m.vertices
            .iter()
            .filter(|p| p.truncate().length() > 0.8)
            .all(|p| p.z == 0.)
    );
}
