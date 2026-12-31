//! Device-local geometry for opaque rigid sun rays. The provider chooses the
//! resource (for example, a BLAS and its buffers). The renderer supplies the
//! same indexed geometry and instance order to software and hardware queries.
use crate::rendering::mesh_system::sun_shadow::{
    GeometryKey, RigidCaster, ShadowGeometry, SunShadowScene, caster_direction,
};
use std::collections::{HashMap, hash_map::Entry};

/// Tightly packed Float32x3 positions and Uint32 triangle indices in local space.
pub struct OpaqueGeometry {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

impl OpaqueGeometry {
    fn collect(source: ShadowGeometry<'_>) -> Option<Self> {
        let triangles: Vec<_> = source.opaque_triangles().map(|face| face.vindex).collect();
        let positions = source
            .vertices()
            .iter()
            .map(|v| [v.x, v.y, v.z])
            .collect::<Vec<_>>();
        positions
            .iter()
            .flatten()
            .all(|v| v.is_finite())
            .then_some(Self {
                positions,
                triangles,
            })
    }
}

/// One entry per admitted occurrence, including duplicate models. References
/// expire before preparing another draw, so removal cannot leave stale slots.
pub struct RayInstance<'a, T> {
    /// Group instances by this direction or decline mixed-direction draws.
    pub toward_sun: glam::Vec3,
    pub resource: &'a T,
    pub caster: RigidCaster<'a>,
}

impl<T> RayInstance<'_, T> {
    /// wgpu TlasInstance uses three rows, including the translation column.
    pub fn transform_rows(&self) -> [f32; 12] {
        let m = self.caster.world_from_local;
        let mut rows = [0.; 12];
        rows.copy_from_slice(&m.transpose().to_cols_array()[..12]);
        rows
    }
}

/// Own one cache per provider and device. Drop it on device replacement.
/// Empty opaque subsets have a cached negative result. Failed builds do not.
pub struct OpaqueCasterCache<T> {
    resources: HashMap<GeometryKey, Option<T>>,
}

impl<T> Default for OpaqueCasterCache<T> {
    fn default() -> Self {
        Self {
            resources: HashMap::new(),
        }
    }
}

impl<T> OpaqueCasterCache<T> {
    /// Record new builds on the supplied frame's encoder. Return None from
    /// the build callback to decline the entire draw and retry next time.
    /// Earlier successful builds still belong to that encoder, which the
    /// renderer submits even on stencil fallback.
    pub fn prepare<'a>(
        &'a mut self,
        scene: SunShadowScene<'a>,
        mut build: impl FnMut(OpaqueGeometry) -> Option<T>,
    ) -> Option<Vec<RayInstance<'a, T>>> {
        self.resources.retain(|key, _| key.is_live());
        for caster in scene.casters() {
            let m = caster.world_from_local;
            let det = m.determinant();
            if !m.is_finite() || m.row(3) != glam::Vec4::W || !det.is_finite() || det == 0. {
                return None;
            }
            if let Entry::Vacant(entry) = self.resources.entry(caster.geometry.key()) {
                let geometry = OpaqueGeometry::collect(caster.geometry)?;
                let resource = if geometry.triangles.is_empty() {
                    None
                } else {
                    Some(build(geometry)?)
                };
                entry.insert(resource);
            }
        }
        // Borrow only after the last insertion so T need not be cloned or shared.
        Some(
            scene
                .casters()
                .filter_map(|caster| {
                    let resource = self.resources[&caster.geometry.key()].as_ref()?;
                    Some(RayInstance {
                        toward_sun: -caster_direction(scene.direction, caster.length_scale),
                        resource,
                        caster,
                    })
                })
                .collect(),
        )
    }
}
