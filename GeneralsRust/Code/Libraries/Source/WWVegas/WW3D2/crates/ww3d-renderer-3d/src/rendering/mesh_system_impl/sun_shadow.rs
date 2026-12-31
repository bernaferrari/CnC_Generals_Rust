//! Inputs shared by sun occlusion techniques. Borrow the frame graph's shadow
//! queue, never the visible color queue (it omits off-camera casters) or live
//! game objects (they include hidden enemies). This is the rigid mesh subset,
//! not a visibility policy for reflections, skinned characters or terrain.

use super::{
    FrozenFowVisibility, MeshClass, MeshMaterials, MeshModelClass, W3dTriangleStruct,
    W3dVectorStruct,
};
use crate::render_object_system::RenderInfoClass;
use crate::rendering::lighting_system::LightType;
use glam::{Mat4, Vec3};
use std::sync::{Arc, Weak};

#[derive(Clone, Copy)]
pub struct SunShadowScene<'a> {
    queue: &'a [Arc<MeshClass>],
    /// Direction light travels in world space. Trace towards the sun with its negative.
    pub direction: Vec3,
}

impl<'a> SunShadowScene<'a> {
    pub(crate) fn from_queue(queue: &'a [Arc<MeshClass>], info: &RenderInfoClass) -> Self {
        Self::new(queue, sun_direction(info))
    }

    pub(super) fn new(queue: &'a [Arc<MeshClass>], direction: Vec3) -> Self {
        Self {
            queue,
            direction: direction.normalize_or_zero(),
        }
    }

    pub(crate) fn has_candidates(self) -> bool {
        !self.queue.is_empty() && self.direction != Vec3::ZERO
    }

    /// Preserve queue order and multiplicity. The frame graph already selected
    /// opaque casters. A missing skin pose must never cast a bind-pose shadow.
    pub fn casters(self) -> impl Iterator<Item = RigidCaster<'a>> {
        self.queue.iter().filter_map(move |mesh| {
            if self.direction == Vec3::ZERO
                || !mesh.permits_scene_draw()
                || !mesh.permits_volume_shadow()
            {
                return None;
            }
            let model = mesh.model.as_ref()?;
            if !model.vertex_influences.is_empty() {
                return None;
            }
            Some(RigidCaster {
                geometry: ShadowGeometry(model),
                world_from_local: mesh.transform,
                length_scale: mesh.shadow_length_scale,
                visibility: mesh.frozen_fow_visibility(),
                projected_shroud: mesh.projected_shroud_eligible(),
            })
        })
    }
}

pub struct RigidCaster<'a> {
    pub geometry: ShadowGeometry<'a>,
    pub world_from_local: Mat4,
    pub length_scale: f32,
    pub visibility: FrozenFowVisibility,
    pub projected_shroud: bool,
}

/// W3DVolumetricShadow.cpp:2045 clamps shallow sun angles per model.
pub(crate) fn caster_direction(light_dir: Vec3, shadow_length_scale: f32) -> Vec3 {
    if shadow_length_scale > 0.0 && shadow_length_scale.is_finite() {
        let horiz = (light_dir.x * light_dir.x + light_dir.z * light_dir.z).sqrt();
        let min_drop = horiz * shadow_length_scale;
        if -light_dir.y < min_drop {
            Vec3::new(light_dir.x, -min_drop, light_dir.z).normalize_or_zero()
        } else {
            light_dir
        }
    } else {
        light_dir
    }
}

/// Original unwelded geometry. Material face indices address these triangles,
/// not stencil edges or reordered GPU draw indices.
#[derive(Clone, Copy)]
pub struct ShadowGeometry<'a>(&'a Arc<MeshModelClass>);

impl<'a> ShadowGeometry<'a> {
    pub fn vertices(self) -> &'a [W3dVectorStruct] {
        &self.0.vertices
    }
    pub fn triangles(self) -> &'a [W3dTriangleStruct] {
        &self.0.triangles
    }
    pub fn materials(self) -> MeshMaterials<'a> {
        self.0.resolved_materials()
    }

    /// Solid faces for ray queries, in original polygon order. A face can
    /// have several material passes. Include it once if any pass is opaque.
    /// Classic stencil silhouettes still use the entire admitted mesh
    /// (W3DVolumetricShadow.cpp:629–639).
    pub fn opaque_triangles(self) -> impl Iterator<Item = &'a W3dTriangleStruct> {
        let mut faces = self.triangles();
        let included = match self.materials() {
            whole @ MeshMaterials::WholeMesh(_) => {
                if !whole.has_opaque_shadow_pass() {
                    faces = &[];
                }
                None
            }
            MeshMaterials::FaceBatches(batches) => {
                let mut mask = vec![false; faces.len()];
                for batch in batches {
                    if batch.material_pass.casts_opaque_shadow() {
                        for &index in &batch.face_indices {
                            if let Some(flag) = mask.get_mut(index as usize) {
                                *flag = true;
                            }
                        }
                    }
                }
                Some(mask)
            }
        };
        let vertex_count = self.vertices().len();
        faces.iter().enumerate().filter_map(move |(index, face)| {
            let accepted = included.as_ref().is_none_or(|mask| mask[index])
                && face.vindex.iter().all(|&v| (v as usize) < vertex_count);
            accepted.then_some(face)
        })
    }

    pub fn key(self) -> GeometryKey {
        GeometryKey {
            owner: Arc::downgrade(self.0),
            revision: self.0.revision(),
        }
    }
}

/// A model cache can outlive a frame. Keep the allocation identity reserved
/// without keeping its vertex data or GPU resources alive. A transform change
/// only affects the instance, never this key.
#[derive(Clone)]
pub struct GeometryKey {
    owner: Weak<MeshModelClass>,
    revision: u64,
}

impl GeometryKey {
    /// Release derived geometry once the last source model owner disappears.
    pub fn is_live(&self) -> bool {
        self.owner.strong_count() != 0
    }
}

impl PartialEq for GeometryKey {
    fn eq(&self, other: &Self) -> bool {
        self.owner.ptr_eq(&other.owner) && self.revision == other.revision
    }
}
impl Eq for GeometryKey {}
impl std::hash::Hash for GeometryKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.owner.as_ptr().hash(state);
        self.revision.hash(state);
    }
}

/// Direction the first enabled directional light travels (C++ volumetric
/// shadows use `TheGlobalData->m_terrainLightPos[0]`, the sun).
fn sun_direction(render_info: &RenderInfoClass) -> Vec3 {
    render_info
        .lighting
        .as_ref()
        .and_then(|environment| {
            environment.lights.iter().find(|light| {
                light.enabled
                    && light.light_type == LightType::Directional
                    && light.direction.length_squared() > 1e-6
            })
        })
        .map(|light| light.direction)
        .unwrap_or(Vec3::new(0.35, -0.85, 0.35))
}

#[cfg(test)]
mod tests;
