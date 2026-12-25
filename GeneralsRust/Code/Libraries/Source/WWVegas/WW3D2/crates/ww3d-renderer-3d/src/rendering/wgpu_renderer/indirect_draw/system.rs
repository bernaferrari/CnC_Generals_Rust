//! Persistent GPU-driven culling and indirect draw system owned per renderer.

use super::{CullStats, CullUniforms, DEFAULT_INITIAL_INSTANCES, DEFAULT_INITIAL_PROTOTYPES, DrawIndexedIndirectArgs, GPU_CULL_SHADER_SOURCE, GpuMeshPrototype, GpuObjectInstance};
use std::mem::size_of;
use std::num::NonZeroU64;
use std::ops::Range;

/// Persistent GPU-driven culling and indirect drawing subsystem owned per renderer.
pub struct IndirectDrawSystem {
    prototypes: wgpu::Buffer,
    input_instances: wgpu::Buffer,
    visible_instance_indices: wgpu::Buffer,
    indirect_args: wgpu::Buffer,
    cull_uniforms: wgpu::Buffer,

    bind_group_layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    reset_pipeline: wgpu::ComputePipeline,
    cull_pipeline: wgpu::ComputePipeline,

    prototype_capacity: usize,
    instance_capacity: usize,
    visible_index_capacity: usize,

    prototype_count: u32,
    instance_count: u32,
    buffer_reallocations: u64,
    last_visible_instances: u32,

    supports_multi_draw_indirect: bool,
    supports_multi_draw_indirect_count: bool,
}

impl IndirectDrawSystem {
    /// Create a new [`IndirectDrawSystem`] with default grow-only capacities.
    ///
    /// `supports_multi_draw_indirect` defaults to `true` only if `MULTI_DRAW_INDIRECT_COUNT`
    /// is enabled on `device`; callers that verify `DownlevelFlags::INDIRECT_EXECUTION` on
    /// the adapter can opt in via [`Self::with_capacity`] or
    /// [`Self::set_supports_multi_draw_indirect`].
    pub fn new(device: &wgpu::Device) -> Self {
        let supports_count = device
            .features()
            .contains(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT);
        Self::with_capacity(
            device,
            DEFAULT_INITIAL_PROTOTYPES,
            DEFAULT_INITIAL_INSTANCES,
            supports_count,
        )
    }

    /// Create a new [`IndirectDrawSystem`] with explicit initial capacities and
    /// multi-draw-indirect capability flag.
    pub fn with_capacity(
        device: &wgpu::Device,
        initial_prototypes: usize,
        initial_instances: usize,
        supports_multi_draw_indirect: bool,
    ) -> Self {
        let prototype_capacity = initial_prototypes.max(1);
        let instance_capacity = initial_instances.max(1);
        let visible_index_capacity = instance_capacity;

        let prototypes = create_prototypes_buffer(device, prototype_capacity);
        let input_instances = create_instances_buffer(device, instance_capacity);
        let visible_instance_indices = create_visible_indices_buffer(device, visible_index_capacity);
        let indirect_args = create_indirect_args_buffer(device, prototype_capacity);
        let cull_uniforms = create_buffer(
            device,
            "IndirectDraw Cull Uniforms",
            1,
            size_of::<CullUniforms>(),
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("IndirectDraw Cull BGL"),
            entries: &[
                buffer_layout_entry(
                    0,
                    wgpu::BufferBindingType::Uniform,
                    size_of::<CullUniforms>(),
                ),
                buffer_layout_entry(
                    1,
                    wgpu::BufferBindingType::Storage { read_only: true },
                    size_of::<GpuMeshPrototype>(),
                ),
                buffer_layout_entry(
                    2,
                    wgpu::BufferBindingType::Storage { read_only: true },
                    size_of::<GpuObjectInstance>(),
                ),
                buffer_layout_entry(
                    3,
                    wgpu::BufferBindingType::Storage { read_only: false },
                    size_of::<u32>(),
                ),
                buffer_layout_entry(
                    4,
                    wgpu::BufferBindingType::Storage { read_only: false },
                    size_of::<DrawIndexedIndirectArgs>(),
                ),
            ],
        });

        let bind_group = build_bind_group(
            device,
            &bind_group_layout,
            [
                &cull_uniforms,
                &prototypes,
                &input_instances,
                &visible_instance_indices,
                &indirect_args,
            ],
        );

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("IndirectDraw Cull Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("IndirectDraw GPU Cull Shader"),
            source: wgpu::ShaderSource::Wgsl(GPU_CULL_SHADER_SOURCE.into()),
        });

        let make_pipeline = |label, entry_point| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let reset_pipeline = make_pipeline("IndirectDraw Reset Counts Pipeline", "cs_reset_counts");
        let cull_pipeline =
            make_pipeline("IndirectDraw Cull & Compact Pipeline", "cs_cull_and_compact");

        let supports_multi_draw_indirect_count = device
            .features()
            .contains(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT);

        Self {
            prototypes,
            input_instances,
            visible_instance_indices,
            indirect_args,
            cull_uniforms,
            bind_group_layout,
            bind_group,
            reset_pipeline,
            cull_pipeline,
            prototype_capacity,
            instance_capacity,
            visible_index_capacity,
            prototype_count: 0,
            instance_count: 0,
            buffer_reallocations: 0,
            last_visible_instances: 0,
            supports_multi_draw_indirect: supports_multi_draw_indirect
                || supports_multi_draw_indirect_count,
            supports_multi_draw_indirect_count,
        }
    }

    /// Record indirect indexed draws for `prototype_range`.
    ///
    /// Uses `multi_draw_indexed_indirect` when [`Self::supports_multi_draw_indirect`] is
    /// enabled and more than one bucket is recorded; otherwise emits one
    /// `draw_indexed_indirect` call per bucket.
    pub fn record_draws<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        prototype_range: Range<u32>,
    ) {
        let start = prototype_range.start.min(self.prototype_count);
        let end = prototype_range.end.min(self.prototype_count);
        if start >= end {
            return;
        }

        let count = end - start;
        let start_offset = Self::indirect_args_offset(start);
        if self.supports_multi_draw_indirect && count > 1 {
            pass.multi_draw_indexed_indirect(&self.indirect_args, start_offset, count);
        } else {
            for proto_id in start..end {
                pass.draw_indexed_indirect(&self.indirect_args, Self::indirect_args_offset(proto_id));
            }
        }
    }

    /// Byte offset of `prototype_id`'s [`DrawIndexedIndirectArgs`] inside `indirect_args`.
    #[inline]
    pub fn indirect_args_offset(prototype_id: u32) -> u64 {
        prototype_id as u64 * size_of::<DrawIndexedIndirectArgs>() as u64
    }

    /// Current runtime statistics without stalling the GPU queue.
    pub fn stats(&self) -> CullStats {
        CullStats {
            submitted_instances: self.instance_count,
            visible_instances: self.last_visible_instances,
            draw_buckets: self.prototype_count,
            buffer_reallocations: self.buffer_reallocations,
        }
    }

    /// Whether [`Self::record_draws`] will batch multi-bucket ranges through
    /// `multi_draw_indexed_indirect`.
    pub fn supports_multi_draw_indirect(&self) -> bool {
        self.supports_multi_draw_indirect
    }

    /// Whether the owning device enabled [`wgpu::Features::MULTI_DRAW_INDIRECT_COUNT`].
    pub fn supports_multi_draw_indirect_count(&self) -> bool {
        self.supports_multi_draw_indirect_count
    }

    /// Toggle whether [`Self::record_draws`] may emit `multi_draw_indexed_indirect`.
    pub fn set_supports_multi_draw_indirect(&mut self, supported: bool) {
        self.supports_multi_draw_indirect = supported;
    }

    pub fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }

    pub fn bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.bind_group_layout
    }

    pub fn prototype_capacity(&self) -> usize {
        self.prototype_capacity
    }

    pub fn instance_capacity(&self) -> usize {
        self.instance_capacity
    }

    pub fn visible_index_capacity(&self) -> usize {
        self.visible_index_capacity
    }

    pub fn prototype_count(&self) -> u32 {
        self.prototype_count
    }

    pub fn instance_count(&self) -> u32 {
        self.instance_count
    }

    fn rebuild_bind_group(&mut self, device: &wgpu::Device) {
        self.bind_group = build_bind_group(
            device,
            &self.bind_group_layout,
            [
                &self.cull_uniforms,
                &self.prototypes,
                &self.input_instances,
                &self.visible_instance_indices,
                &self.indirect_args,
            ],
        );
    }
}

fn buffer_layout_entry(
    binding: u32,
    ty: wgpu::BufferBindingType,
    min_bytes: usize,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: NonZeroU64::new(min_bytes as u64),
        },
        count: None,
    }
}

fn create_buffer(
    device: &wgpu::Device,
    label: &str,
    capacity: usize,
    elem_size: usize,
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: (capacity.max(1) * elem_size) as u64,
        usage,
        mapped_at_creation: false,
    })
}

fn create_prototypes_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    create_buffer(
        device,
        "IndirectDraw Prototypes Buffer",
        capacity,
        size_of::<GpuMeshPrototype>(),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    )
}

fn create_instances_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    create_buffer(
        device,
        "IndirectDraw Input Instances Buffer",
        capacity,
        size_of::<GpuObjectInstance>(),
        wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
    )
}

fn create_visible_indices_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    create_buffer(
        device,
        "IndirectDraw Visible Instance Indices Buffer",
        capacity,
        size_of::<u32>(),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    )
}

fn create_indirect_args_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    create_buffer(
        device,
        "IndirectDraw Indirect Args Buffer",
        capacity,
        size_of::<DrawIndexedIndirectArgs>(),
        wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::INDIRECT
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
    )
}

/// Bindings in order: `[cull_uniforms, prototypes, input_instances, visible_indices, indirect_args]`.
fn build_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffers: [&wgpu::Buffer; 5],
) -> wgpu::BindGroup {
    let entries: [wgpu::BindGroupEntry<'_>; 5] = std::array::from_fn(|i| wgpu::BindGroupEntry {
        binding: i as u32,
        resource: buffers[i].as_entire_binding(),
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("IndirectDraw Cull Bind Group"),
        layout,
        entries: &entries,
    })
}
