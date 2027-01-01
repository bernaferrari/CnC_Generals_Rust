//! Optional native ray-query builds. The caller owns device negotiation,
//! shader dispatch and submission, including when a draw falls back to stencil.
use super::{OpaqueCasterCache, OpaqueGeometry, SunOcclusionFrame};
use glam::Vec3;
use wgpu::util::{BufferInitDescriptor, DeviceExt};

/// One device's rigid model BLASes and reusable sun TLAS. Never carries
/// simulation state or accesses a model outside the planned caster queue.
pub struct SunAcceleration {
    device: wgpu::Device,
    limits: wgpu::Limits,
    models: OpaqueCasterCache<wgpu::Blas>,
    tlas: Option<wgpu::Tlas>,
}

impl SunAcceleration {
    /// Check what the host actually enabled, even on shared devices.
    pub fn new(device: &wgpu::Device) -> Option<Self> {
        let limits = device.limits();
        if !supported(device.features(), &limits) {
            return None;
        }
        Some(Self {
            device: device.clone(),
            limits,
            models: OpaqueCasterCache::default(),
            tlas: None,
        })
    }

    /// Record builds before dispatch. Bind the result with `tlas.as_binding()`
    /// and trace toward the returned direction with mask 0xff. Return None
    /// to the renderer on any miss. Never reuse a previous draw's bind group
    /// without checking the TLAS identity.
    pub fn prepare(
        &mut self,
        frame: &SunOcclusionFrame<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<(&wgpu::Tlas, Vec3)> {
        let previous = self.tlas.take();
        if frame.device != &self.device {
            return None;
        }
        let instances = self.models.prepare(frame.scene, |geometry| {
            build_model(frame.device, &self.limits, encoder, geometry)
        })?;
        let count = u32::try_from(instances.len()).ok()?;
        if count > self.limits.max_tlas_instance_count {
            return None;
        }
        let direction = shared_direction(instances.iter().map(|instance| instance.toward_sun))?;
        let mut tlas = previous
            .filter(|old| old.get().len() >= instances.len())
            .unwrap_or_else(|| {
                frame.device.create_tlas(&wgpu::CreateTlasDescriptor {
                    label: Some("sun casters"),
                    max_instances: count,
                    flags: wgpu::AccelerationStructureFlags::PREFER_FAST_BUILD,
                    update_mode: wgpu::AccelerationStructureUpdateMode::Build,
                })
            });
        let capacity = tlas.get().len();
        let slots = tlas.get_mut_slice(0..capacity)?;
        let (active, unused) = slots.split_at_mut(instances.len());
        unused.fill(None);
        for (slot, instance) in active.iter_mut().zip(instances) {
            *slot = Some(wgpu::TlasInstance::new(
                instance.resource,
                instance.transform_rows(),
                0,
                0xff,
            ));
        }
        encoder.build_acceleration_structures([], [&tlas]);
        Some((self.tlas.insert(tlas), direction))
    }
}

fn supported(features: wgpu::Features, limits: &wgpu::Limits) -> bool {
    features.contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
        && limits.max_blas_geometry_count > 0
        && limits.max_blas_primitive_count > 0
        && limits.max_tlas_instance_count > 0
        && limits.max_acceleration_structures_per_shader_stage > 0
        // The receiver shader also binds a camera uniform.
        && limits.max_buffers_and_acceleration_structures_per_shader_stage >= 2
}

// W3DVolumetricShadow.cpp:2045 can clamp elevation differently per model.
// One ray against the combined TLAS is valid only for a common direction.
fn shared_direction(mut directions: impl Iterator<Item = Vec3>) -> Option<Vec3> {
    let first = directions.next()?;
    (first.is_normalized() && directions.all(|other| other == first)).then_some(first)
}

fn model_size(
    limits: &wgpu::Limits,
    vertices: usize,
    triangles: usize,
) -> Option<wgpu::BlasTriangleGeometrySizeDescriptor> {
    let vertex_count = u32::try_from(vertices).ok()?;
    let faces = u32::try_from(triangles).ok()?;
    let index_count = faces.checked_mul(3)?;
    // wgpu-core 30 validates vertex count against the primitive limit as
    // well, and uses a u32 byte range for the index input.
    if vertex_count == 0
        || faces == 0
        || vertex_count.max(faces) > limits.max_blas_primitive_count
        || u64::from(vertex_count) * 12 > limits.max_buffer_size
        || u64::from(index_count.checked_mul(4)?) > limits.max_buffer_size
    {
        return None;
    }
    Some(wgpu::BlasTriangleGeometrySizeDescriptor {
        vertex_format: wgpu::VertexFormat::Float32x3,
        vertex_count,
        index_format: Some(wgpu::IndexFormat::Uint32),
        index_count: Some(index_count),
        flags: wgpu::AccelerationStructureGeometryFlags::OPAQUE,
    })
}

fn build_model(
    device: &wgpu::Device,
    limits: &wgpu::Limits,
    encoder: &mut wgpu::CommandEncoder,
    geometry: OpaqueGeometry,
) -> Option<wgpu::Blas> {
    let size = model_size(limits, geometry.positions.len(), geometry.triangles.len())?;
    let upload = |label, contents| {
        device.create_buffer_init(&BufferInitDescriptor {
            label: Some(label),
            contents,
            usage: wgpu::BufferUsages::BLAS_INPUT,
        })
    };
    let positions = upload("sun positions", bytemuck::cast_slice(&geometry.positions));
    let indices = upload("sun indices", bytemuck::cast_slice(&geometry.triangles));
    let blas = device.create_blas(
        &wgpu::CreateBlasDescriptor {
            label: Some("opaque sun model"),
            flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
            update_mode: wgpu::AccelerationStructureUpdateMode::Build,
        },
        wgpu::BlasGeometrySizeDescriptors::Triangles {
            descriptors: vec![size.clone()],
        },
    );
    let triangles = wgpu::BlasTriangleGeometry {
        size: &size,
        vertex_buffer: &positions,
        first_vertex: 0,
        vertex_stride: 12,
        index_buffer: Some(&indices),
        first_index: Some(0),
        transform_buffer: None,
        transform_buffer_offset: None,
    };
    // The command buffer retains build inputs. Only the BLAS is needed
    // for subsequent frames, since a model revision triggers a fresh build.
    encoder.build_acceleration_structures(
        [&wgpu::BlasBuildEntry {
            blas: &blas,
            geometry: wgpu::BlasGeometries::TriangleGeometries(vec![triangles]),
        }],
        [],
    );
    Some(blas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_enabled_queries_and_binding_capacity() {
        let feature = wgpu::Features::EXPERIMENTAL_RAY_QUERY;
        let mut limits =
            wgpu::Limits::default().using_minimum_supported_acceleration_structure_values();
        assert!(supported(feature, &limits));
        assert!(!supported(wgpu::Features::empty(), &limits));
        assert!(!supported(feature, &wgpu::Limits::default()));
        limits.max_buffers_and_acceleration_structures_per_shader_stage = 1;
        assert!(!supported(feature, &limits));
        limits.max_buffers_and_acceleration_structures_per_shader_stage = 2;
        limits.max_acceleration_structures_per_shader_stage = 0;
        assert!(!supported(feature, &limits));
    }

    #[test]
    fn one_query_cannot_cover_different_sun_clamps_or_empty_draws() {
        assert_eq!(shared_direction([Vec3::X; 2].into_iter()), Some(Vec3::X));
        assert_eq!(shared_direction([Vec3::X, Vec3::Y].into_iter()), None);
        assert_eq!(shared_direction([Vec3::ZERO].into_iter()), None);
        assert_eq!(shared_direction([Vec3::NAN].into_iter()), None);
        assert_eq!(shared_direction(std::iter::empty()), None);
    }

    #[test]
    fn validate_both_upload_ranges_and_primitive_limits_before_recording() {
        let mut limits = wgpu::Limits {
            max_buffer_size: 36,
            max_blas_primitive_count: 4,
            ..Default::default()
        };
        let size = model_size(&limits, 3, 2).unwrap();
        assert_eq!(size.index_count, Some(6));
        assert_eq!(size.vertex_count, 3);
        assert!(model_size(&limits, 4, 1).is_none());
        assert!(model_size(&limits, 3, 4).is_none());
        limits.max_buffer_size = u64::MAX;
        assert!(model_size(&limits, 5, 1).is_none());
        assert!(model_size(&limits, 3, 5).is_none());
        limits.max_blas_primitive_count = u32::MAX;
        assert!(model_size(&limits, 3, u32::MAX as usize / 4).is_none());
    }
}
