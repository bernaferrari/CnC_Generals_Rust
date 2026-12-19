//! Welded-edge silhouette adjacency and rigid shadow-volume extrusion matching
//! `shadow_volume.rs` (C++ `W3DVolumetricShadow`).

use std::collections::HashMap;
use std::mem::size_of;

use glam::{Mat4, Vec3};

use crate::bounding_volumes::aabox::AABoxClass;

use super::super::MeshModelClass;

/// Extra extrusion below the ground plane (`y = 0`), matching `shadow_volume.rs`.
const GROUND_MARGIN: f32 = 20.0;
/// Shallowest light slope used for extrusion length, matching `shadow_volume.rs`.
const MIN_LIGHT_DROP: f32 = 0.2;
/// Safety upper bound on world-space extrusion distance (`C++ MAX_EXTRUSION_LENGTH`).
const MAX_EXTRUSION_LENGTH: f32 = 4000.0;

fn clamp_shadow_light(light_dir: Vec3, shadow_length_scale: f32) -> Vec3 {
    if shadow_length_scale > 0.0 && shadow_length_scale.is_finite() {
        let horiz = (light_dir.x * light_dir.x + light_dir.z * light_dir.z).sqrt();
        let min_drop = horiz * shadow_length_scale;
        if -light_dir.y < min_drop {
            return Vec3::new(light_dir.x, -min_drop, light_dir.z).normalize_or_zero();
        }
    }
    light_dir
}

/// Welded triangle soup plus edge adjacency matching `shadow_volume.rs::EdgeMesh`.
pub(super) struct CachedEdgeMesh {
    positions: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
    /// `(a, b, face using a->b, face using b->a if any)`
    edges: Vec<(u32, u32, u32, Option<u32>)>,
}

impl CachedEdgeMesh {
    pub(super) fn build(model: &MeshModelClass) -> Self {
        let mut weld: HashMap<[i32; 3], u32> = HashMap::new();
        let mut positions = Vec::new();
        let remap: Vec<u32> = model
            .vertices
            .iter()
            .map(|v| {
                let key = [
                    (v.x * 1000.0).round() as i32,
                    (v.y * 1000.0).round() as i32,
                    (v.z * 1000.0).round() as i32,
                ];
                *weld.entry(key).or_insert_with(|| {
                    positions.push(Vec3::new(v.x, v.y, v.z));
                    (positions.len() - 1) as u32
                })
            })
            .collect();
        let triangles: Vec<[u32; 3]> = model
            .triangles
            .iter()
            .filter_map(|t| {
                let [Some(a), Some(b), Some(c)] = t.vindex.map(|v| remap.get(v as usize).copied())
                else {
                    return None;
                };
                (a != b && b != c && a != c).then_some([a, b, c])
            })
            .collect();
        let mut open: HashMap<(u32, u32), usize> = HashMap::new();
        let mut edges: Vec<(u32, u32, u32, Option<u32>)> = Vec::new();
        for (face, tri) in triangles.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                if let Some(index) = open.remove(&(b, a))
                    && edges[index].3.is_none()
                {
                    edges[index].3 = Some(face as u32);
                    continue;
                }
                open.insert((a, b), edges.len());
                edges.push((a, b, face as u32, None));
            }
        }
        Self {
            positions,
            triangles,
            edges,
        }
    }

    pub(super) fn resident_bytes(&self) -> usize {
        self.positions.len() * size_of::<Vec3>()
            + self.triangles.len() * size_of::<[u32; 3]>()
            + self.edges.len() * size_of::<(u32, u32, u32, Option<u32>)>()
    }

    /// Extrude world-space silhouette quads into `out`, returning the extruded world AABB.
    pub(super) fn extrude(
        &self,
        transform: &Mat4,
        light_dir: Vec3,
        shadow_length_scale: f32,
        out: &mut Vec<[f32; 4]>,
    ) -> Option<AABoxClass> {
        let light_dir = clamp_shadow_light(light_dir, shadow_length_scale);
        let world: Vec<Vec3> = self
            .positions
            .iter()
            .map(|p| transform.transform_point3(*p))
            .collect();
        if world.is_empty() || light_dir == Vec3::ZERO {
            return None;
        }
        let (min_y, max_y) = world
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
        let drop = (-light_dir.y).max(MIN_LIGHT_DROP);
        let floor_y = min_y.min(0.0) - GROUND_MARGIN;
        let extrude = light_dir * ((max_y - floor_y) / drop).min(MAX_EXTRUSION_LENGTH);
        let lit: Vec<bool> = self
            .triangles
            .iter()
            .map(|[a, b, c]| {
                let (a, b, c) = (world[*a as usize], world[*b as usize], world[*c as usize]);
                (b - a).cross(c - a).dot(-light_dir) > 0.0
            })
            .collect();

        let mut min_pt = Vec3::splat(f32::INFINITY);
        let mut max_pt = Vec3::splat(f32::NEG_INFINITY);
        let mut emit_quad = |a: Vec3, b: Vec3| {
            let (a2, b2) = (a + extrude, b + extrude);
            for p in [b, a, a2, b, a2, b2] {
                min_pt = min_pt.min(p);
                max_pt = max_pt.max(p);
                out.push([p.x, p.y, p.z, 1.0]);
            }
        };
        for &(a, b, face, other) in &self.edges {
            let face_lit = lit[face as usize];
            let (pa, pb) = (world[a as usize], world[b as usize]);
            match other.map(|f| lit[f as usize]) {
                Some(other_lit) if other_lit != face_lit => {
                    if face_lit {
                        emit_quad(pa, pb);
                    } else {
                        emit_quad(pb, pa);
                    }
                }
                None if face_lit => emit_quad(pa, pb),
                _ => {}
            }
        }
        min_pt
            .x
            .is_finite()
            .then(|| AABoxClass::from_min_max(min_pt, max_pt))
    }
}
