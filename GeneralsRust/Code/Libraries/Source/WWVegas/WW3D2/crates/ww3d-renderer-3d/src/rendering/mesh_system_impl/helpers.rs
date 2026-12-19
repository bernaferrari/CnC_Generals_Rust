#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unused_mut,
    unused_assignments,
    clippy::all
)]
use super::*;

pub(super) const RAY_EPSILON: f32 = 1e-5;
pub(super) const CLIP_EPSILON: f32 = 1e-4;

pub(super) fn normalize_or(vec: Vec3, fallback: Vec3) -> Vec3 {
    if vec.length_squared() > RAY_EPSILON {
        vec.normalize()
    } else {
        fallback
    }
}

#[derive(Clone, Debug)]
pub(super) struct ClipVertex {
    pub(super) obj_pos: Vec3,
    pub(super) world_pos: Vec3,
    pub(super) normal: Vec3,
    pub(super) local: Vec3,
}

pub(super) fn lerp_clip_vertex(a: &ClipVertex, b: &ClipVertex, t: f32) -> ClipVertex {
    let obj_pos = a.obj_pos.lerp(b.obj_pos, t);
    let world_pos = a.world_pos.lerp(b.world_pos, t);
    let blended_normal = a.normal.lerp(b.normal, t);
    let fallback_normal = if a.normal.length_squared() > RAY_EPSILON {
        a.normal
    } else if b.normal.length_squared() > RAY_EPSILON {
        b.normal
    } else {
        Vec3::Z
    };
    let normal = normalize_or(blended_normal, normalize_or(fallback_normal, Vec3::Z));
    let local = a.local.lerp(b.local, t);

    ClipVertex {
        obj_pos,
        world_pos,
        normal,
        local,
    }
}

pub(super) fn clip_polygon_against_plane(
    vertices: &[ClipVertex],
    axis: usize,
    limit: f32,
    keep_less: bool,
) -> Vec<ClipVertex> {
    if vertices.is_empty() {
        return Vec::new();
    }

    let inside = |value: f32| -> bool {
        if keep_less {
            value <= limit + CLIP_EPSILON
        } else {
            value >= limit - CLIP_EPSILON
        }
    };

    let Some(mut prev) = vertices.last() else {
        return Vec::new();
    };
    let mut output = Vec::new();
    let mut prev_value = prev.local[axis];
    let mut prev_inside = inside(prev_value);

    for curr in vertices {
        let curr_value = curr.local[axis];
        let curr_inside = inside(curr_value);

        if curr_inside != prev_inside {
            let denom = curr_value - prev_value;
            if denom.abs() > CLIP_EPSILON {
                let t = (limit - prev_value) / denom;
                let t = t.clamp(0.0, 1.0);
                output.push(lerp_clip_vertex(prev, curr, t));
            }
        }

        if curr_inside {
            output.push(curr.clone());
        }

        prev = curr;
        prev_value = curr_value;
        prev_inside = curr_inside;
    }

    output
}

pub(super) fn clip_polygon_to_projector(
    polygon: Vec<ClipVertex>,
    extents: Vec3,
) -> Vec<ClipVertex> {
    if polygon.len() < 3 {
        return Vec::new();
    }

    let mut output = clip_polygon_against_plane(&polygon, 0, extents.x, true);
    if output.len() < 3 {
        return Vec::new();
    }

    output = clip_polygon_against_plane(&output, 0, -extents.x, false);
    if output.len() < 3 {
        return Vec::new();
    }

    output = clip_polygon_against_plane(&output, 1, extents.y, true);
    if output.len() < 3 {
        return Vec::new();
    }

    output = clip_polygon_against_plane(&output, 1, -extents.y, false);
    if output.len() < 3 {
        return Vec::new();
    }

    output
}

pub(super) fn w3d_to_vec3(source: &W3dVectorStruct) -> Vec3 {
    Vec3::new(source.x, source.y, source.z)
}

pub(super) fn triangle_vertices(
    triangle: &W3dTriangleStruct,
    vertices: &[W3dVectorStruct],
) -> Option<[Vec3; 3]> {
    let idx0 = triangle.vindex[0] as usize;
    let idx1 = triangle.vindex[1] as usize;
    let idx2 = triangle.vindex[2] as usize;
    if idx0 >= vertices.len() || idx1 >= vertices.len() || idx2 >= vertices.len() {
        return None;
    }
    Some([
        w3d_to_vec3(&vertices[idx0]),
        w3d_to_vec3(&vertices[idx1]),
        w3d_to_vec3(&vertices[idx2]),
    ])
}

pub(super) fn box_cast_triangle_normal(
    triangle: &W3dTriangleStruct,
    vertices: &[Vec3; 3],
) -> Vec3 {
    let stored = w3d_to_vec3(&triangle.normal);
    if stored.length_squared() > RAY_EPSILON {
        return stored.normalize();
    }
    let computed = (vertices[1] - vertices[0]).cross(vertices[2] - vertices[0]);
    if computed.length_squared() > RAY_EPSILON {
        computed.normalize()
    } else {
        Vec3::Z
    }
}

/// Compute index ranges for each material pass
/// This maps each pass index to its start index and triangle count
/// Returns a vector where index i contains (start_index, count) for pass i
pub(super) fn compute_pass_index_ranges(
    model: &MeshModelClass,
    index_data: &[u32],
) -> Vec<(u32, u32)> {
    // If we have polygon renderers organized by pass, preserve per-pass ranges.
    if !model.polygon_renderer_list.is_empty() {
        let mut ranges: Vec<(u32, u32)> = vec![(0, 0); model.material_passes.len()];
        let mut current_index = 0;

        for (renderer_index, renderer) in model.polygon_renderer_list.iter().enumerate() {
            let pass_index = renderer
                .material_pass
                .as_ref()
                .map(|pass| pass.get_pass_index())
                .unwrap_or(renderer_index);

            if pass_index >= ranges.len() {
                ranges.resize(pass_index + 1, (0, 0));
            }

            if renderer.index_count > 0 {
                let (range_start, range_count) = &mut ranges[pass_index];
                if *range_count == 0 {
                    *range_start = current_index;
                }
                *range_count = range_count.saturating_add(renderer.index_count);
                current_index = current_index.saturating_add(renderer.index_count);
            }
        }

        if ranges.iter().any(|(_, count)| *count > 0) {
            return ranges;
        }
    }

    // Fallback: create a single range covering all available geometry.
    if !index_data.is_empty() {
        vec![(0, index_data.len() as u32)]
    } else if model.index_count > 0 {
        vec![(0, model.index_count)]
    } else if model.vertex_count > 0 {
        vec![(0, model.vertex_count)]
    } else {
        vec![]
    }
}
