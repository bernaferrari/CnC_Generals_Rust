//! Refine rigid polygon tires once on a model cache miss. Preserve each
//! authored triangle's UV seams, including mirrored sidewalls and tread.
use crate::assets::models::W3DMesh;
use glam::{Vec2, Vec3};

pub(in crate::graphics) fn rounded(
    source: &W3DMesh,
    tree: Option<&crate::assets::models::W3dHierarchy>,
) -> Option<W3DMesh> {
    if !super::wheel_motion::tire(&source.name) {
        return None;
    }
    let n = source.vertices.len();
    if source.vertex_influences.is_some()
        || !(10..=128).contains(&n)
        || source
            .stage_texcoords
            .iter()
            .any(|uv| !uv.is_empty() && uv.len() != n)
        || source
            .per_pass_shader_ids
            .iter()
            .chain(source.per_pass_stage_texture_ids.iter().flatten())
            .any(|ids| ids.windows(2).any(|pair| pair[0] != pair[1]))
    {
        return None;
    }
    let points: Vec<_> = source
        .vertices
        .iter()
        .map(|v| Vec3::from_array(v.position))
        .collect();
    let min = points.iter().copied().reduce(Vec3::min)?;
    let max = points.iter().copied().reduce(Vec3::max)?;
    let center = (min + max) * 0.5;
    let half = (max - min) * 0.5;
    // Two concentric rings only. Reject bodywork, bent rims and compound wheels.
    let axis = (0..3).find(|&i| {
        half[i] > 0.01
            && points
                .iter()
                .all(|p| ((p[i] - center[i]).abs() - half[i]).abs() < half[i] * 0.005)
    })?;
    let radial = |p: Vec3| {
        let mut r = p - center;
        r[axis] = 0.;
        r
    };
    let radius = radial(points[0]).length();
    if radius < 0.01
        || points
            .iter()
            .any(|&p| (radial(p).length() - radius).abs() > 0.02 * radius)
    {
        return None;
    }
    let separation = |a: usize, b: usize| radial(points[a]).distance(radial(points[b])) / radius;
    let chord = (1..n)
        .map(|i| separation(0, i))
        .filter(|&d| d > 0.01)
        .reduce(f32::min)?;
    if !(0.38..=1.21).contains(&chord) {
        return None;
    }
    let steps = (chord * 4.0).ceil() as usize;
    let mut mesh = source.clone();
    mesh.indices.clear();
    // Keep the fitted rolling radius at every angle, including original corners.
    let rolling = half[(axis + 1) % 3].max(half[(axis + 2) % 3]);
    for (v, &p) in mesh.vertices.iter_mut().zip(&points) {
        let r = radial(p);
        let normal = r.normalize();
        v.position = (p - r + normal * rolling).to_array();
        if v.normal[axis].abs() < 0.5 {
            v.normal = normal.to_array();
        }
    }
    for face in source.indices.chunks_exact(3) {
        let ids = [face[0], face[1], face[2]].map(|i| i as usize);
        if ids.iter().any(|&i| i >= n) {
            return None;
        }
        let [a, b, c] = ids;
        let cap = ids
            .iter()
            .all(|&i| (points[i][axis] - points[a][axis]).abs() < 0.01 * half[axis]);
        let mut edge = |i: usize, j: usize, k: usize| {
            if k == 0 {
                return i as u32;
            }
            if k == steps {
                return j as u32;
            }
            let t = k as f32 / steps as f32;
            let p = points[i].lerp(points[j], t);
            let r = radial(p);
            let normal = r.normalize();

            let mut vertex = source.vertices[i];
            vertex.position = (p - r + normal * rolling).to_array();
            if !cap {
                vertex.normal = normal.to_array();
            }
            let uv = |x: [f32; 2], y: [f32; 2]| {
                Vec2::from_array(x).lerp(Vec2::from_array(y), t).to_array()
            };
            vertex.uv = uv(vertex.uv, source.vertices[j].uv);
            for stage in &mut mesh.stage_texcoords {
                if !stage.is_empty() {
                    stage.push(uv(stage[i], stage[j]));
                }
            }
            for (v, other) in vertex.color.iter_mut().zip(source.vertices[j].color) {
                *v += (other - *v) * t;
            }
            let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
            for colors in mesh
                .per_pass_dcg_colors
                .iter_mut()
                .chain(&mut mesh.per_pass_dig_colors)
            {
                if colors.len() == mesh.vertices.len() {
                    let (x, y) = (colors[i], colors[j]);
                    colors.push(ww3d_core::w3d_format::W3dRGBAStruct {
                        r: mix(x.r, y.r),
                        g: mix(x.g, y.g),
                        b: mix(x.b, y.b),
                        a: mix(x.a, y.a),
                    });
                }
            }
            let id = mesh.vertices.len() as u32;
            mesh.vertices.push(vertex);
            id
        };
        if cap {
            // A convex polygon fan extends only the perimeter chords. Internal
            // diagonals keep their original endpoints on both adjacent faces.
            let mut polygon = Vec::new();
            for (i, j) in [(a, b), (b, c), (c, a)] {
                polygon.push(i as u32);
                if (separation(i, j) - chord).abs() < 0.03 {
                    for k in 1..steps {
                        polygon.push(edge(i, j, k));
                    }
                }
            }
            for pair in polygon[1..].windows(2) {
                mesh.indices.extend([polygon[0], pair[0], pair[1]]);
            }
        } else {
            // Each tread triangle has an axial edge and an opposite corner.
            let index = (0..3).find(|&i| separation(ids[i], ids[(i + 1) % 3]) < 0.01)?;
            let [i, j, k] = [ids[index], ids[(index + 1) % 3], ids[(index + 2) % 3]];
            if (separation(i, k) - chord).abs() > 0.03 {
                return None;
            }
            let mut prev = [i as u32, j as u32];
            for s in 1..=steps {
                let next = [edge(i, k, s), edge(j, k, s)];
                mesh.indices.extend([prev[0], prev[1], next[0]]);
                if s < steps {
                    mesh.indices.extend([next[0], prev[1], next[1]]);
                }
                prev = next;
            }
        }
    }
    // Bridge the inside hub to the frame. Only add a shaft for an opposed
    // pair with a lateral spin axis and a real gap between the two tires.
    if let Some(tree) = tree
        && let Some(joint) = tree
            .pivots
            .iter()
            .find(|j| j.name.eq_ignore_ascii_case(&source.name))
    {
        let [x, y, z] = joint.translation;
        let lateral = if source.vertices_in_render_space {
            2
        } else {
            1
        };
        let spin = glam::Quat::from_array(joint.rotation) * Vec3::Y;
        if axis == lateral
            && spin.y.abs() > 0.99
            && y.abs() > half[axis] + 0.1
            && center.length() < radius * 0.1
            && tree.pivots.iter().any(|p| {
                p.parent_idx == joint.parent_idx
                    && super::wheel_motion::tire(&p.name)
                    && (Vec3::from_array(p.translation) - Vec3::new(x, -y, z)).length()
                        < radius * 0.25
            })
        {
            let inward = -(y * spin.y).signum();
            let start = mesh.vertices.len() as u32;
            let a = Vec3::AXES[axis];
            let b = Vec3::AXES[(axis + 1) % 3];
            for i in 0..8 {
                let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                let normal = b * cos + a.cross(b) * sin;
                let end = y.abs() + radius * 0.1;
                let mut bounds = [half[axis] * 0.85 * inward, end * inward];
                if inward < 0. {
                    bounds.swap(0, 1)
                }
                for offset in bounds {
                    let mut v = source.vertices[0];
                    v.position = (center + a * offset + normal * rolling * 0.27).to_array();
                    v.normal = normal.to_array();
                    for c in &mut v.color[..3] {
                        *c *= 0.32;
                    }
                    for uv in &mut mesh.stage_texcoords {
                        if !uv.is_empty() {
                            uv.push(uv[0]);
                        }
                    }
                    for colors in mesh
                        .per_pass_dcg_colors
                        .iter_mut()
                        .chain(&mut mesh.per_pass_dig_colors)
                    {
                        if colors.len() == mesh.vertices.len() {
                            colors.push(colors[0]);
                        }
                    }
                    mesh.vertices.push(v);
                }
                let j = start + 2 * i;
                let k = start + 2 * ((i + 1) % 8);
                mesh.indices.extend([j, k, j + 1, k, k + 1, j + 1]);
            }
        }
    }
    Some(mesh)
}

#[test]
#[ignore = "requires licensed base Generals W3D.big under GENERALS_BASE_DIR"]
fn dozer_keeps_four_circular_treads_and_complete_uv_channels() {
    use crate::assets::models::W3DLoader;
    use game_engine::common::system::archive_file_system::ArchiveFileSystem;
    use std::io::Read;

    let base = std::path::PathBuf::from(std::env::var_os("GENERALS_BASE_DIR").unwrap());
    let mut archive = ArchiveFileSystem::new();
    archive
        .open_archive_file(base.join("W3D.big").to_str().unwrap())
        .unwrap();
    let mut bytes = Vec::new();
    archive
        .open_file("Art/W3D/AVConstDoz.w3d", 0)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    let model = W3DLoader::new()
        .load_model_from_bytes(&bytes, "AVConstDoz")
        .unwrap();
    let mut count = 0;
    for src in model
        .meshes
        .iter()
        .filter(|m| super::wheel_motion::tire(&m.name))
    {
        let tire = rounded(src, None).unwrap();
        let connected = rounded(src, model.hierarchy_for_sampled_hlod_or_legacy()).unwrap();
        assert_eq!(connected.vertices.len(), tire.vertices.len() + 16);
        assert!(
            connected
                .stage_texcoords
                .iter()
                .all(|s| s.is_empty() || s.len() == connected.vertices.len())
        );
        count += 1;
        assert!(
            tire.stage_texcoords
                .iter()
                .all(|set| set.is_empty() || set.len() == tire.vertices.len())
        );
        let mut angles = Vec::new();
        for v in &tire.vertices {
            let [x, y, z] = v.position;
            let h = if tire.vertices_in_render_space { y } else { z };
            assert!((x.hypot(h) - 3.323).abs() < 0.01);
            angles.push((x.atan2(h) * 100.).round() as i32);
        }
        angles.sort_unstable();
        angles.dedup();
        assert!(angles.len() >= 32);
        for face in tire.indices.chunks_exact(3) {
            let [a, b, c] = [face[0], face[1], face[2]]
                .map(|i| Vec3::from_array(tire.vertices[i as usize].position));
            assert!((b - a).cross(c - a).length_squared() > 1e-8);
        }
    }
    assert_eq!(count, 4);
}
