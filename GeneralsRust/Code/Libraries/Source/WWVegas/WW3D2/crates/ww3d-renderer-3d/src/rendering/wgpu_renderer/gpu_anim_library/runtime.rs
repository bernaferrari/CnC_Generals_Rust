//! Persistent GPU buffers, lazy compute pipeline, bind groups, and dispatch
//! for [`GpuAnimLibrary`].

use super::{
    AnimInstanceParams, DISPATCH_FLAG_WRITE_HEADERS, DispatchUniforms, GpuAnimLibrary,
    GpuAnimOutput, GpuBonePose, GpuClipHeader,
};
use glam::Mat4;
use std::collections::HashMap;
use std::mem::size_of;
use std::num::NonZeroU64;
use std::sync::{Arc, Weak};
use ww3d_core::errors::{W3DError, W3DResult};

const WORKGROUP_SIZE: u32 = 64;
const INITIAL_CLIP_CAPACITY: u64 = 16;
const INITIAL_POSE_CAPACITY: u64 = 256;
const INITIAL_PARENT_CAPACITY: u64 = 64;
const INITIAL_INSTANCE_CAPACITY: u64 = 64;
const INITIAL_OUTPUT_BONE_CAPACITY: u64 = 1024;

/// Cached group-2 bind group pairing a pipeline, output bones buffer, and UV arena page.
type SkinnedOutputGroupCache =
    HashMap<(usize, usize, usize), (Weak<wgpu::Buffer>, Weak<wgpu::Buffer>, Arc<wgpu::BindGroup>)>;

struct ComputePipelineState {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

struct GrowBuffer {
    buffer: Option<Arc<wgpu::Buffer>>,
    capacity: u64,
    dirty: bool,
    min_elems: u64,
    elem_bytes: u64,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl GrowBuffer {
    fn new(
        min_elems: u64,
        elem_bytes: u64,
        usage: wgpu::BufferUsages,
        label: &'static str,
    ) -> Self {
        Self {
            buffer: None,
            capacity: 0,
            dirty: false,
            min_elems,
            elem_bytes,
            usage,
            label,
        }
    }

    fn ensure(
        &mut self,
        device: &wgpu::Device,
        needed_elems: u64,
        reallocations: &mut u64,
        rebind: &mut bool,
    ) -> (Arc<wgpu::Buffer>, bool) {
        if let Some(existing) = self.buffer.as_ref()
            && self.capacity >= needed_elems
        {
            return (Arc::clone(existing), false);
        }
        let next_capacity = needed_elems.max(self.min_elems).next_power_of_two();
        let buffer = Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(self.label),
            size: (next_capacity * self.elem_bytes).max(16),
            usage: self.usage,
            mapped_at_creation: false,
        }));
        self.buffer = Some(Arc::clone(&buffer));
        self.capacity = next_capacity;
        self.dirty = true;
        *reallocations += 1;
        *rebind = true;
        (buffer, true)
    }

    fn sync_table(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: &[u8],
        elem_count: u64,
        reallocations: &mut u64,
        rebind: &mut bool,
    ) -> Arc<wgpu::Buffer> {
        let (buf, _) = self.ensure(device, elem_count, reallocations, rebind);
        if self.dirty {
            queue.write_buffer(&buf, 0, bytes);
            self.dirty = false;
        }
        buf
    }
}

pub(super) struct GpuAnimRuntime {
    clip_headers: GrowBuffer,
    poses: GrowBuffer,
    parents: GrowBuffer,
    instances: GrowBuffer,
    output_bones: GrowBuffer,
    output_bones_generation: u64,
    dispatch_uniforms: Option<Arc<wgpu::Buffer>>,
    pipeline_state: Option<ComputePipelineState>,
    compute_bind_group: Option<wgpu::BindGroup>,
    /// Cached group-2 bind groups for `skinned.wgsl` referencing `output_bones`.
    output_group_cache: SkinnedOutputGroupCache,
    buffer_reallocations: u64,
}

impl GpuAnimRuntime {
    pub(super) fn new() -> Self {
        let ro_storage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
        Self {
            clip_headers: GrowBuffer::new(
                INITIAL_CLIP_CAPACITY,
                size_of::<GpuClipHeader>() as u64,
                ro_storage,
                "GPU Anim Clip Headers",
            ),
            poses: GrowBuffer::new(
                INITIAL_POSE_CAPACITY,
                size_of::<GpuBonePose>() as u64,
                ro_storage,
                "GPU Anim Pose Table",
            ),
            parents: GrowBuffer::new(
                INITIAL_PARENT_CAPACITY,
                size_of::<i32>() as u64,
                ro_storage,
                "GPU Anim Parent Indices",
            ),
            instances: GrowBuffer::new(
                INITIAL_INSTANCE_CAPACITY,
                size_of::<AnimInstanceParams>() as u64,
                ro_storage,
                "GPU Anim Instance Params",
            ),
            output_bones: GrowBuffer::new(
                INITIAL_OUTPUT_BONE_CAPACITY,
                size_of::<Mat4>() as u64,
                ro_storage | wgpu::BufferUsages::COPY_SRC,
                "GPU Anim Output Bones",
            ),
            output_bones_generation: 0,
            dispatch_uniforms: None,
            pipeline_state: None,
            compute_bind_group: None,
            output_group_cache: HashMap::new(),
            buffer_reallocations: 0,
        }
    }

    pub(super) fn mark_poses_and_clips_dirty(&mut self) {
        self.poses.dirty = true;
        self.clip_headers.dirty = true;
    }

    pub(super) fn mark_parents_dirty(&mut self) {
        self.parents.dirty = true;
    }

    fn ensure_pipeline(&mut self, device: &wgpu::Device) -> &ComputePipelineState {
        self.pipeline_state.get_or_insert_with(|| {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("gpu_skin_sample.wgsl"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("../../shader_system/gpu_skin_sample.wgsl").into(),
                ),
            });
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("GPU Anim Compute BGL"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: NonZeroU64::new(size_of::<DispatchUniforms>() as u64),
                        },
                        count: None,
                    },
                    storage_entry(1, true),
                    storage_entry(2, true),
                    storage_entry(3, true),
                    storage_entry(4, true),
                    storage_entry(5, false),
                ],
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("GPU Anim Compute Pipeline Layout"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("GPU Anim Compute Pipeline"),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
            ComputePipelineState { layout, pipeline }
        })
    }
}

impl GpuAnimLibrary {
    /// Total GPU buffer allocations / growths performed by this library.
    #[inline]
    pub fn buffer_reallocations(&self) -> u64 {
        self.runtime.buffer_reallocations
    }

    /// Current capacity of `output_bones_buffer` in `mat4x4<f32>` elements.
    #[inline]
    pub fn output_bones_capacity(&self) -> u64 {
        self.runtime.output_bones.capacity
    }

    /// Current persistent output bone storage buffer, if allocated.
    #[inline]
    pub fn output_bones_buffer(&self) -> Option<&Arc<wgpu::Buffer>> {
        self.runtime.output_bones.buffer.as_ref()
    }

    /// Prune cached `skinned.wgsl` group-2 bind groups whose buffers have retired.
    pub fn prune_bind_groups(&mut self) {
        self.runtime
            .output_group_cache
            .retain(|_, (bones, uv, _)| bones.strong_count() != 0 && uv.strong_count() != 0);
    }

    /// Retrieve or create a cached group-2 bind group binding `bones_buffer` + `uv_buffer`.
    pub(crate) fn get_or_create_output_group(
        &mut self,
        device: &wgpu::Device,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        bones_buffer: &Arc<wgpu::Buffer>,
        uv_buffer: &Arc<wgpu::Buffer>,
        uv_binding_size: u64,
    ) -> Arc<wgpu::BindGroup> {
        let key = (
            pipeline as *const wgpu::RenderPipeline as usize,
            Arc::as_ptr(bones_buffer) as usize,
            Arc::as_ptr(uv_buffer) as usize,
        );
        if let Some((_, _, group)) = self.runtime.output_group_cache.get(&key) {
            return Arc::clone(group);
        }
        let group = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("GPU Anim Output Skinned Group2 BG"),
            layout: &pipeline.get_bind_group_layout(slot),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: bones_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: uv_buffer.as_ref(),
                        offset: 0,
                        size: NonZeroU64::new(uv_binding_size),
                    }),
                },
            ],
        }));
        self.runtime.output_group_cache.insert(
            key,
            (
                Arc::downgrade(bones_buffer),
                Arc::downgrade(uv_buffer),
                Arc::clone(&group),
            ),
        );
        group
    }

    /// Upload any dirty tables, grow persistent buffers as needed, and record
    /// the compute sampling pass into `encoder`.
    ///
    /// Callers submitting multiple batches within a single command encoder
    /// should coalesce them into one `dispatch` call because
    /// `queue.write_buffer` executes ahead of command buffer submission.
    pub fn dispatch(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        instances: &[AnimInstanceParams],
        total_output_bones: u32,
        write_instance_headers: bool,
    ) -> W3DResult<Option<GpuAnimOutput>> {
        if instances.is_empty() || total_output_bones == 0 || self.clip_headers.is_empty() {
            return Ok(None);
        }

        let instance_count = u32::try_from(instances.len())
            .map_err(|_| W3DError::InvalidParameter("instance count exceeds u32".into()))?;
        let clip_count = u32::try_from(self.clip_headers.len())
            .map_err(|_| W3DError::InvalidParameter("clip count exceeds u32".into()))?;
        let pose_count = u32::try_from(self.poses.len())
            .map_err(|_| W3DError::InvalidParameter("pose count exceeds u32".into()))?;
        let parent_count = u32::try_from(self.parent_indices.len())
            .map_err(|_| W3DError::InvalidParameter("parent count exceeds u32".into()))?;

        let rt = &mut self.runtime;
        rt.ensure_pipeline(device);
        let mut rebind = rt.compute_bind_group.is_none();

        let clip_buf = rt.clip_headers.sync_table(
            device,
            queue,
            bytemuck::cast_slice(&self.clip_headers),
            clip_count as u64,
            &mut rt.buffer_reallocations,
            &mut rebind,
        );
        let pose_buf = rt.poses.sync_table(
            device,
            queue,
            bytemuck::cast_slice(&self.poses),
            pose_count as u64,
            &mut rt.buffer_reallocations,
            &mut rebind,
        );
        let parent_buf = rt.parents.sync_table(
            device,
            queue,
            bytemuck::cast_slice(&self.parent_indices),
            parent_count as u64,
            &mut rt.buffer_reallocations,
            &mut rebind,
        );
        let (inst_buf, _) = rt.instances.ensure(
            device,
            instance_count as u64,
            &mut rt.buffer_reallocations,
            &mut rebind,
        );
        queue.write_buffer(&inst_buf, 0, bytemuck::cast_slice(instances));

        let (out_buf, out_grown) = rt.output_bones.ensure(
            device,
            total_output_bones as u64,
            &mut rt.buffer_reallocations,
            &mut rebind,
        );
        if out_grown {
            rt.output_bones_generation += 1;
        }

        let uniform_buf = match rt.dispatch_uniforms.as_ref() {
            Some(existing) => Arc::clone(existing),
            None => {
                let created = Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("GPU Anim Dispatch Uniforms"),
                    size: size_of::<DispatchUniforms>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
                rt.dispatch_uniforms = Some(Arc::clone(&created));
                rt.buffer_reallocations += 1;
                rebind = true;
                created
            }
        };

        let uniforms = DispatchUniforms {
            instance_count,
            clip_count,
            pose_count,
            parent_count,
            output_bone_count: total_output_bones,
            header_base: 0,
            flags: u32::from(write_instance_headers) * DISPATCH_FLAG_WRITE_HEADERS,
            pad: 0,
        };
        queue.write_buffer(&uniform_buf, 0, bytemuck::bytes_of(&uniforms));

        if rebind {
            let Some(layout) = rt.pipeline_state.as_ref().map(|s| &s.layout) else {
                return Err(W3DError::RenderError("GPU anim layout missing".into()));
            };
            rt.compute_bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("GPU Anim Compute Bind Group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: clip_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: pose_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: parent_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: inst_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: out_buf.as_entire_binding(),
                    },
                ],
            }));
        }

        let (Some(state), Some(bind_group)) =
            (rt.pipeline_state.as_ref(), rt.compute_bind_group.as_ref())
        else {
            return Err(W3DError::RenderError("GPU anim pipeline missing".into()));
        };

        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU Anim Sample Pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&state.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.dispatch_workgroups(instance_count.div_ceil(WORKGROUP_SIZE), 1, 1);
        drop(pass);

        Ok(Some(GpuAnimOutput {
            bones_buffer: out_buf,
            header_base: 0,
            instance_count,
            total_output_bones,
            buffer_generation: rt.output_bones_generation,
        }))
    }
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}
