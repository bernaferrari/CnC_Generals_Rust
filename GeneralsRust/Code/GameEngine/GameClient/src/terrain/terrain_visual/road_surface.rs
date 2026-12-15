//! W3DRoadBuffer::loadFloat4PtSection raises each cross section to its
//! highest sample. At an oblique camera angle that leaves visible parallax
//! between the road and its surroundings. Keep the C++ footprint and UVs,
//! but split the uploaded surface on the same triangle edges as the ground.
use super::{ROAD_FLOAT_AMOUNT, RoadVertex, ScorchHeightSource, TerrainReceiverHeight};
use glam::Vec2;

fn planar(v: &RoadVertex) -> Vec2 {
    Vec2::new(v.position[0], v.position[2])
}

// Clip a convex polygon against one half plane, preserving atlas coordinates.
fn clip(src: &[RoadVertex], dst: &mut Vec<RoadVertex>, distance: impl Fn(Vec2) -> f32) {
    dst.clear();
    let Some(mut prev) = src.last() else { return };
    let mut a = distance(planar(prev));
    for v in src {
        let b = distance(planar(v));
        if (a < 0. && b > 0.) || (a > 0. && b < 0.) {
            // Adjacent faces traverse their shared edge in opposite directions.
            // Interpolate symmetrically, rounding once to the GPU coordinate.
            let (wa, wb) = (f64::from(b.abs()), f64::from(a.abs()));
            let intersect =
                |p: Vec2, q: Vec2| ((p.as_dvec2() * wa + q.as_dvec2() * wb) / (wa + wb)).as_vec2();
            let p = intersect(planar(prev), planar(v));
            let uv = intersect(
                Vec2::from_array(prev.tex_coords),
                Vec2::from_array(v.tex_coords),
            );
            dst.push(RoadVertex {
                position: [p.x, 0., p.y],
                tex_coords: uv.to_array(),
                ..*prev
            });
        }
        if b >= 0. {
            dst.push(*v);
        }
        prev = v;
        a = b;
    }
}

pub(super) fn conform(
    ground: &TerrainReceiverHeight<'_>,
    vertices: &mut Vec<RoadVertex>,
    indices: &mut Vec<u32>,
) {
    let map = ground.map;
    let scale = map.scale;
    if vertices.is_empty() || scale <= 0. || map.width < 2 || map.height < 2 {
        return;
    }
    let cell = |p: f32| (p / scale).floor() as i32 + map.border_size;
    let origin = |i: i32| (i - map.border_size) as f32 * scale;
    let range = |verts: &[RoadVertex], axis: usize, size: u32| {
        let lo = verts
            .iter()
            .map(|v| cell(v.position[axis]))
            .min()
            .unwrap()
            .max(0);
        let hi = verts
            .iter()
            .map(|v| cell(v.position[axis]))
            .max()
            .unwrap()
            .min(size as i32 - 2);
        lo..=hi
    };
    // Most roads are flat. Keep their compact strips unchanged.
    let xs = range(vertices, 0, map.width);
    let zs = range(vertices, 2, map.height);
    if xs.is_empty() || zs.is_empty() {
        return;
    }
    let height = |x: i32, z: i32| map.world_height_at_index(x as u32, z as u32);
    let first = height(*xs.start(), *zs.start());
    if (*zs.start()..=*zs.end() + 1)
        .all(|z| (*xs.start()..=*xs.end() + 1).all(|x| height(x, z) == first))
    {
        for v in vertices {
            v.position[1] = first + ROAD_FLOAT_AMOUNT;
        }
        return;
    }

    let mut output = Vec::new();
    let mut triangles = Vec::new();
    let mut scratch = Vec::with_capacity(8);
    let mut row = Vec::with_capacity(8);
    let mut quad = Vec::with_capacity(8);
    for tri in indices.chunks_exact(3) {
        let src = [
            vertices[tri[0] as usize],
            vertices[tri[1] as usize],
            vertices[tri[2] as usize],
        ];
        // A long diagonal can cross a flat base while its bounding box
        // contains hills. Keep one uninterrupted sheet through each flat run.
        let mut rows = range(&src, 2, map.height).peekable();
        while let Some(z) = rows.next() {
            let flat_height = |z: i32, row: &[RoadVertex]| {
                let columns = range(row, 0, map.width);
                if columns.is_empty() {
                    return None;
                }
                let h = height(*columns.start(), z);
                (*columns.start()..=*columns.end() + 1)
                    .all(|x| height(x, z) == h && height(x, z + 1) == h)
                    .then_some(h)
            };
            clip(&src, &mut scratch, |p| p.y - origin(z));
            clip(&scratch, &mut row, |p| origin(z + 1) - p.y);
            if row.len() < 3 {
                continue;
            }
            if let Some(h) = flat_height(z, &row) {
                let mut end = z + 1;
                while let Some(&next) = rows.peek() {
                    clip(&src, &mut scratch, |p| p.y - origin(next));
                    clip(&scratch, &mut row, |p| origin(next + 1) - p.y);
                    if row.len() < 3 || flat_height(next, &row) != Some(h) {
                        break;
                    }
                    end = next + 1;
                    rows.next();
                }
                clip(&src, &mut scratch, |p| p.y - origin(z));
                clip(&scratch, &mut row, |p| origin(end) - p.y);
                let base = output.len() as u32;
                for v in &mut row {
                    v.position[1] = h + ROAD_FLOAT_AMOUNT;
                }
                output.extend_from_slice(&row);
                for i in 2..row.len() as u32 {
                    triangles.extend([base, base + i - 1, base + i]);
                }
                continue;
            }
            for x in range(&row, 0, map.width) {
                clip(&row, &mut scratch, |p| p.x - origin(x));
                clip(&scratch, &mut quad, |p| origin(x + 1) - p.x);
                if quad.len() < 3 {
                    continue;
                }
                let flip = ground.flip_state(x, z);
                let local = |p: Vec2| {
                    let mut f = (p - Vec2::new(origin(x), origin(z))) / scale;
                    if flip {
                        f.x = 1. - f.x;
                    }
                    f
                };
                let left = x + i32::from(flip);
                let right = x + i32::from(!flip);
                let h00 = height(left, z);
                let h11 = height(right, z + 1);
                for upper in [false, true] {
                    clip(&quad, &mut scratch, |p| {
                        let f = local(p);
                        if upper { f.y - f.x } else { f.x - f.y }
                    });
                    if scratch.len() < 3 {
                        continue;
                    }
                    let mid = if upper {
                        height(left, z + 1)
                    } else {
                        height(right, z)
                    };
                    let base = output.len() as u32;
                    for v in &mut scratch {
                        let f = local(planar(v));
                        v.position[1] = h00 * (1. - f.max_element())
                            + mid * (f.x - f.y).abs()
                            + h11 * f.min_element()
                            + ROAD_FLOAT_AMOUNT;
                    }
                    output.extend_from_slice(&scratch);
                    for i in 2..scratch.len() as u32 {
                        triangles.extend([base, base + i - 1, base + i]);
                    }
                }
            }
        }
    }
    *vertices = output;
    *indices = triangles;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::HeightMap;

    #[test]
    fn road_surface_matches_ground_between_samples_and_keeps_uvs() {
        crate::test_support::ensure_ambient_host();
        let mut map = HeightMap::new(5, 5, 20., 10.);
        map.border_size = 1;
        map.set_raw_height(2, 2, 255);
        let mut vertices = [(1., 1.), (19., 1.), (19., 19.), (1., 19.)]
            .map(|(x, z)| RoadVertex::from_cpp_xyzduv(x, z, 20., u32::MAX, x / 20., z / 20.))
            .to_vec();
        let mut indices = vec![0, 1, 2, 0, 2, 3];
        conform(
            &TerrainReceiverHeight {
                map: &map,
                classes: &[],
                surfaces: &[],
            },
            &mut vertices,
            &mut indices,
        );
        let mut area = 0.;
        for tri in indices.chunks_exact(3) {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| vertices[i as usize]);
            let p = (planar(&a) + planar(&b) + planar(&c)) / 3.;
            let y = (a.position[1] + b.position[1] + c.position[1]) / 3.;
            assert!((y - map.get_height_at(p.x, p.y) - ROAD_FLOAT_AMOUNT).abs() < 1e-4);
            area += (planar(&b) - planar(&a))
                .perp_dot(planar(&c) - planar(&a))
                .abs()
                / 2.;
        }
        assert!((area - 324.).abs() < 1e-3);
        for v in vertices {
            assert!((Vec2::from_array(v.tex_coords) * 20. - planar(&v)).length() < 1e-4);
        }
    }

    #[test]
    fn road_surface_keeps_diagonal_unbroken_on_flat_ground_beside_hills() {
        crate::test_support::ensure_ambient_host();
        let mut map = HeightMap::new(20, 20, 20., 10.);
        map.set_raw_height(1, 15, 255);
        let mut vertices = [(4., 1.), (170., 167.), (166., 171.), (1., 5.)]
            .map(|(x, z)| RoadVertex::from_cpp_xyzduv(x, z, 20., u32::MAX, x / 20., z / 20.))
            .to_vec();
        let mut indices = vec![0, 1, 2, 0, 2, 3];
        conform(
            &TerrainReceiverHeight {
                map: &map,
                classes: &[],
                surfaces: &[],
            },
            &mut vertices,
            &mut indices,
        );
        assert_eq!(indices.len(), 6);
        assert!(vertices.iter().all(|v| v.position[1] == ROAD_FLOAT_AMOUNT));
    }

    #[test]
    fn road_surface_tracks_flipped_ridge_at_both_zoom_levels() {
        use crate::terrain::textures::BlendTileInfo;
        use glam::{Mat4, Vec3};
        crate::test_support::ensure_ambient_host();
        let mut map = HeightMap::new(3, 3, 20., 10.);
        map.set_raw_height(1, 0, 255);
        map.blended_tiles = vec![
            BlendTileInfo::default(),
            BlendTileInfo {
                right_diagonal: 1,
                ..Default::default()
            },
        ];
        map.blend_tile_ndxes[0] = 1;
        let ground = TerrainReceiverHeight {
            map: &map,
            classes: &[],
            surfaces: &[],
        };
        assert!(ground.flip_state(0, 0));
        let mut vertices = [(0., 0.), (10., 0.), (10., 10.), (0., 10.)]
            .map(|(x, z)| RoadVertex::from_cpp_xyzduv(x, z, 20., u32::MAX, x / 10., z / 10.))
            .to_vec();
        let mut indices = vec![0, 1, 2, 0, 2, 3];
        conform(&ground, &mut vertices, &mut indices);
        let midpoint = vertices
            .iter()
            .find(|v| planar(v) == Vec2::splat(5.))
            .unwrap();
        let road = Vec3::from_array(midpoint.position);
        let terrain = Vec3::new(5., 10., 5.);
        assert!((road.y - terrain.y - ROAD_FLOAT_AMOUNT).abs() < 1e-5);
        for distance in [120., 360.] {
            let eye = terrain + Vec3::new(0., distance, -distance);
            let vp = Mat4::perspective_rh(0.9, 16. / 9., 1., 2000.)
                * Mat4::look_at_rh(eye, terrain, Vec3::Y);
            let shift = (vp.project_point3(road).y - vp.project_point3(terrain).y).abs();
            assert!(
                shift * 540. < 0.5,
                "road drifted more than half a pixel at {distance}"
            );
        }
    }
}
