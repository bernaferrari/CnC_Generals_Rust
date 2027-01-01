//! Depth reconstruction and full-resolution coverage shared by sun queries.
use super::{SunOcclusionFrame, SunShadowMask};
use glam::Vec3;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ReceiverUniform {
    world_from_clip: [[f32; 4]; 4],
    rect: [f32; 4],
    scissor: [u32; 4],
    toward_sun: [f32; 4],
}

// Keep provider extension directives at the start of the module.
pub(crate) fn shader_source(source: &str) -> String {
    [source, "\n", include_str!("receiver.wgsl")].concat()
}

/// One per provider and device. The provider supplies binding 3 and a WGSL
/// function `blocked(origin: vec3f, toward_sun: vec3f) -> bool`.
pub(crate) struct ReceiverPass {
    pipeline: wgpu::ComputePipeline,
    mask: Option<SunShadowMask>,
}

impl ReceiverPass {
    pub(super) fn supported(limits: &wgpu::Limits) -> bool {
        limits.max_compute_workgroup_size_x >= 8
            && limits.max_compute_workgroup_size_y >= 8
            && limits.max_compute_workgroup_size_z >= 1
            && limits.max_compute_invocations_per_workgroup >= 64
            && limits.max_storage_textures_per_shader_stage >= 1
            && limits.max_uniform_buffer_binding_size >= size_of::<ReceiverUniform>() as u64
            && limits.max_compute_workgroups_per_dimension
                >= limits.max_texture_dimension_2d.div_ceil(8)
    }

    pub(crate) fn new(device: &wgpu::Device, source: &str) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sun_occlusion"),
            source: wgpu::ShaderSource::Wgsl(shader_source(source).into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("sun_occlusion"),
            layout: None,
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        Self {
            pipeline,
            mask: None,
        }
    }

    pub(crate) fn record(
        &mut self,
        frame: &SunOcclusionFrame<'_>,
        encoder: &mut wgpu::CommandEncoder,
        toward_sun: Vec3,
        blockers: wgpu::BindingResource<'_>,
    ) -> &SunShadowMask {
        let device = frame.device;
        if self
            .mask
            .as_ref()
            .is_some_and(|mask| !mask.matches(frame.depth))
        {
            self.mask = None;
        }
        let mask = self
            .mask
            .get_or_insert_with(|| SunShadowMask::new(device, frame.depth));
        let depth = frame.depth.create_view(&wgpu::TextureViewDescriptor {
            aspect: wgpu::TextureAspect::DepthOnly,
            ..Default::default()
        });
        // Each recorded view needs its own bytes until the encoder is submitted.
        let uniforms = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sun_receivers"),
            contents: bytemuck::bytes_of(&ReceiverUniform {
                world_from_clip: frame.receivers.world_from_clip.to_cols_array_2d(),
                rect: frame.receivers.viewport.rect,
                scissor: frame.receivers.viewport.scissor,
                toward_sun: toward_sun.extend(0.).to_array(),
            }),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sun_occlusion"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&depth),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(mask.view()),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: blockers,
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(
            frame.depth.width().div_ceil(8),
            frame.depth.height().div_ceil(8),
            1,
        );
        mask
    }
}
