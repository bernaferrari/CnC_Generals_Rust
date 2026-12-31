//! Persistent GPU instance storage, frustum visibility culling, and indirect
//! drawing (renderer plan step 4).
//!
//! Instance headers (world matrix + normal/anim matrix) are uploaded once per
//! frame into a grow-only storage buffer. Two compute dispatches compact the visible
//! subset into dense per-batch spans read directly by the mesh vertex
//! shaders, while atomically filling each batch's `DrawIndexedIndirectArgs`.
//! Each run draws once per available level of detail. On adapters supporting
//! INDIRECT_FIRST_INSTANCE the distant draw starts after the near span.
//! Both address palettes relative to the same batch base.

use std::collections::HashMap;
use std::sync::Arc;
use ww3d_gpu::device::GpuDevice;

pub const CULL_SHADER: &str = include_str!("../shader_system/cull_indirect.wgsl");

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuInstanceInput {
    pub world: [[f32; 4]; 4],
    /// col0..3 xyz = normal matrix; col0.w = opacity;
    /// col3.xyz carries root motion and col3.w addresses the shared pose table.
    pub normal_and_anim: [[f32; 4]; 4],
    /// Model-space bounding sphere: xyz = center, w = radius (<= 0.0 means always visible).
    pub local_sphere: [f32; 4],
    /// [batch_index, out_base_mat4, flags, distant_first_instance (zero disables LOD)]
    pub batch_meta: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct DrawIndexedIndirectArgs {
    pub index_count: u32,
    pub instance_count: u32,
    pub first_index: u32,
    pub base_vertex: i32,
    pub first_instance: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CullUniforms {
    /// 6 normalized camera frustum planes (a, b, c, d) where a*x + b*y + c*z + d >= 0 is inside.
    pub planes: [[f32; 4]; 6],
    pub instance_count: u32,
    pub frame_lag: f32,
    pub palette_base: u32,
    pub _pad: u32,
    view_projection: [[f32; 4]; 4],
    viewport: [f32; 4],
}

/// Gribb-Hartmann extraction of the six frustum planes from a
/// view-projection matrix, normalized so plane.xyz is unit length.
/// `dot(plane.xyz, p) + plane.w >= 0` on all six planes means inside.
pub fn extract_frustum_planes(view_proj: &glam::Mat4) -> [[f32; 4]; 6] {
    let m = view_proj.to_cols_array_2d();
    let c0 = m[0];
    let c1 = m[1];
    let c2 = m[2];
    let c3 = m[3];
    // Row i of the matrix gathered across the column-major columns.
    let row = |i: usize| [c0[i], c1[i], c2[i], c3[i]];
    let (r0, r1, r2, r3) = (row(0), row(1), row(2), row(3));
    let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
    let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
    // The engine's cameras project with glam::perspective_rh (clip z spans
    // [-w, w]), so near = row3 + row2 and far = row3 - row2.
    let mut planes = [
        add(r3, r0), // left
        sub(r3, r0), // right
        add(r3, r1), // bottom
        sub(r3, r1), // top
        add(r3, r2), // near
        sub(r3, r2), // far
    ];
    for plane in planes.iter_mut() {
        let len = (plane[0] * plane[0] + plane[1] * plane[1] + plane[2] * plane[2]).sqrt();
        if len > 1e-6 {
            let inv = 1.0 / len;
            plane[0] *= inv;
            plane[1] *= inv;
            plane[2] *= inv;
            plane[3] *= inv;
        }
    }
    planes
}

/// One planned indirect batch as consumed by the render pass: where its
/// args live and how many input meshes it replaces.
#[derive(Clone, Copy, Debug)]
pub struct IndirectBatchDraw {
    /// Byte offset of this batch's args inside the indirect buffer.
    pub indirect_byte_offset: u64,
    pub split_lod: bool,
    /// Base offset (in mat4 slots) of this batch's dense output span inside
    /// the visible-instances buffer.
    pub out_base_mat4: u32,
    /// Number of consecutive scene meshes this batch replaces.
    pub input_count: u32,
    /// True for skinned batches with a shared pose table.
    pub skinned: bool,
    /// Skinned palette length carried in `mapper_meta.y`.
    pub bone_count: u16,
}

/// Integer HRawAnim frames already evaluated in the model's render basis.
/// Keep the CPU matrices for exact attachment, shadow and fallback queries.
/// The compute pass selects directly from these resident frames, without
/// reconstructing rotations or adding a second skinning dispatch.
#[derive(Debug)]
pub struct RawSkinClip {
    frames: Vec<Arc<Vec<glam::Mat4>>>,
    bones: usize,
}

#[derive(Clone, Debug)]
pub struct RawSkinFrame {
    pub(super) clip: Arc<RawSkinClip>,
    phase: f32,
}

impl RawSkinClip {
    pub fn new(frames: Vec<Arc<Vec<glam::Mat4>>>) -> Option<Arc<Self>> {
        let bones = frames.first()?.len();
        if !(1..=256).contains(&bones) || frames.iter().any(|f| f.len() != bones) {
            return None;
        }
        Some(Arc::new(Self { frames, bones }))
    }

    pub fn sample(self: &Arc<Self>, phase: f32) -> Option<RawSkinFrame> {
        let index = phase.round_ties_even();
        (index >= 0. && index < self.frames.len() as f32)
            .then(|| RawSkinFrame { clip: self.clone(), phase })
    }

    pub(super) fn len(&self) -> usize {
        self.bones * self.frames.len()
    }
}

impl RawSkinFrame {
    /// Encode the sample consumed by cull_indirect.wgsl. The affine last
    /// row is restored before any matrix arithmetic. The clip address is
    /// measured backwards from the end of the visible matrix buffer.
    pub(super) fn pack_sample(
        &self,
        world: &mut glam::Mat4,
        normal: &mut glam::Mat4,
        clip_offset: usize,
    ) -> u32 {
        debug_assert_eq!(world.x_axis.w, 0.);
        world.x_axis.w = self.phase;
        normal.w_axis.w = clip_offset as f32;
        (self.clip.bones as u32) << 2
    }

    pub fn palette(&self) -> &Arc<Vec<glam::Mat4>> {
        &self.clip.frames[self.phase.round_ties_even() as usize]
    }
}

/// The frame's indirect plan: inputs/args for the cull pass plus the
/// per-run lookup consumed while drawing. Keyed by the `Arc` pointer of the
/// first mesh of each run so the render walk can consume batches without
/// re-deriving the grouping.
#[derive(Default)]
pub struct IndirectFramePlan {
    pub(crate) viewport: [f32; 4],
    /// Space needed by all visible spans before the pose table.
    pub(crate) header_matrices: usize,
    pub inputs: Vec<GpuInstanceInput>,
    pub(crate) packed: usize,
    pub(crate) dirty: Option<UploadRanges>,
    // Exact W3D palettes shared across all runs in this scene. The compacted
    // instance headers reference this read-only tail of visible_buffer.
    pub palettes: Vec<glam::Mat4>,
    // Clips grow down from the high end, independently of dynamic poses.
    pub(super) clips: Vec<Arc<RawSkinClip>>,
    pub(super) clip_matrices: usize,
    pub args: Vec<DrawIndexedIndirectArgs>,
    pub by_first_mesh: HashMap<usize, IndirectBatchDraw>,
    /// Interpolation lag awaiting the ground pass. Consumed once before
    /// drawing the corresponding batches, even if depth is unavailable.
    pub(crate) after_ground: Option<f32>,
}

// Keep resident poses in place through casualties and changes in LOD
// capacity. Use spare header space only within the existing allocation.
fn pose_base(previous: usize, headers: usize, poses: usize, capacity: usize) -> usize {
    let last = capacity - poses;
    if (headers..=last).contains(&previous) {
        previous
    } else {
        headers.next_power_of_two().min(last)
    }
}

#[test]
fn pose_tail_stays_resident_until_growth_would_overlap_it() {
    let base = pose_base(0, 1050, 256, 4096);
    assert_eq!(base, 2048);
    assert_eq!(pose_base(base, 1024, 256, 4096), base);
    assert_eq!(pose_base(base, 1400, 512, 4096), base);
    assert_eq!(pose_base(base, 2050, 256, 4096), 3840);
    assert_eq!(pose_base(base, 1400, 2600, 4096), 1496);
}

// Keep the seven largest clean gaps, not just the first seven. A burst
// of motion near the front must not cause a whole static town to upload
// when one more soldier moves at the other end of the buffer.
const MAX_WRITES: usize = 8;
#[derive(Default)]
pub(crate) struct UploadRanges {
    runs: [std::ops::Range<usize>; MAX_WRITES],
    count: usize,
}

impl UploadRanges {
    fn mark(&mut self, start: usize, end: usize) {
        let runs = &mut self.runs;
        let count = self.count;
        // Absorb tiny gaps rather than allocating another staging area.
        if count > 0 && start - runs[count - 1].end <= 2 {
            runs[count - 1].end = end;
            return;
        }
        if count == MAX_WRITES {
            let mut join = count - 1;
            let mut shortest = start - runs[join].end;
            for i in 0..count - 1 {
                let gap = runs[i + 1].start - runs[i].end;
                if gap < shortest {
                    shortest = gap;
                    join = i;
                }
            }
            if join == count - 1 {
                runs[join].end = end;
                return;
            }
            runs[join].end = runs[join + 1].end;
            runs[join + 1..].rotate_left(1);
            self.count -= 1;
        }
        runs[self.count] = start..end;
        self.count += 1;
    }
}

impl IndirectFramePlan {
    pub(super) fn pack(&mut self, row: GpuInstanceInput) {
        let i = self.packed;
        self.packed += 1;
        if let Some(old) = self.inputs.get_mut(i) {
            if bytemuck::bytes_of(old) == bytemuck::bytes_of(&row) { return; }
            *old = row;
        } else {
            self.inputs.push(row);
        }
        self.dirty.get_or_insert_with(Default::default).mark(i, i + 1);
    }

    pub(super) fn finish_packing(&mut self) {
        self.inputs.truncate(self.packed);
    }
}

// Compare exact GPU bytes (including packed pose indices). Keep the unused
// tail on shrink: it still matches storage until the next capacity change.
fn sync_instances<T: bytemuck::Pod>(
    resident: &mut Vec<T>,
    inputs: &[T],
    mut write: impl FnMut(usize, &[T]),
) {
    const PAGE: usize = 32;
    let mut changes = UploadRanges::default();
    for (page, rows) in inputs.chunks(PAGE).enumerate() {
        let mut start = page * PAGE;
        let mut end = start + rows.len();
        if resident.get(start..end).is_some_and(|old| {
            bytemuck::cast_slice::<_, u8>(old) == bytemuck::cast_slice::<_, u8>(rows)
        }) {
            continue;
        }
        let matches = |i: usize| {
            resident.get(i).is_some_and(|old| bytemuck::bytes_of(old) == bytemuck::bytes_of(&inputs[i]))
        };
        while matches(start) { start += 1; }
        while matches(end - 1) { end -= 1; }

        changes.mark(start, end);
    }
    for run in changes.runs.into_iter().take(changes.count) {
        write(run.start, &inputs[run.clone()]);
        if run.end > resident.len() {
            resident.truncate(run.start);
            resident.extend_from_slice(&inputs[run]);
        } else {
            resident[run.clone()].copy_from_slice(&inputs[run]);
        }
    }
}

#[test]
fn completed_plan_reuses_pose_capacity_without_replaying_old_rows() {
    let mut gpu = GpuIndirectDrawSystem::new();
    let mut first = gpu.begin_plan([0.; 4]);
    first.palettes.resize(2048, glam::Mat4::IDENTITY);
    let allocated = first.palettes.as_ptr();
    gpu.finish_plan(&mut first);
    let next = gpu.begin_plan([0.; 4]);
    assert!(next.palettes.is_empty());
    assert_eq!(next.palettes.as_ptr(), allocated);
    assert!(next.palettes.capacity() >= 2048);
}

#[test]
fn installed_rows_survive_only_committed_batches_and_track_exact_changes() {
    use bytemuck::Zeroable;
    let mut gpu = GpuIndirectDrawSystem::new();
    let build = |gpu: &mut GpuIndirectDrawSystem, count, changed| {
        let mut plan = gpu.begin_plan([0.; 4]);
        for i in 0..count {
            let mut row = GpuInstanceInput::zeroed();
            row.batch_meta[0] = i;
            if i == changed { row.world[0][0] = -0.; }
            plan.pack(row);
        }
        plan.finish_packing();
        plan
    };
    let mut first = build(&mut gpu, 100, 200);
    assert_eq!(first.dirty.as_ref().unwrap().runs[0], 0..100);
    gpu.finish_plan(&mut first);
    let mut quiet = build(&mut gpu, 90, 200);
    assert_eq!(quiet.dirty.as_ref().unwrap().count, 0);
    gpu.finish_plan(&mut quiet);
    let cancelled = build(&mut gpu, 100, 4);
    assert_eq!(cancelled.dirty.as_ref().unwrap().runs[..2], [4..5, 90..100]);
    drop(cancelled);
    let next = build(&mut gpu, 100, 200);
    assert_eq!(next.dirty.as_ref().unwrap().runs[0], 0..100);
}

#[test]
fn fragmented_motion_leaves_distant_static_instances_on_device() {
    let mut resident = vec![0u32; 16_384];
    let mut next = resident.clone();
    for i in (0..512).step_by(64).chain([16_383]) {
        next[i] = 1;
    }
    let mut uploads = Vec::new();
    sync_instances(&mut resident, &next, |start, rows| uploads.push(start..start + rows.len()));
    assert_eq!(resident, next);
    assert_eq!(uploads.len(), 8);
    assert_eq!(uploads.last(), Some(&(16_383..16_384)));
    assert_eq!(uploads.iter().map(|r| r.len()).sum::<usize>(), 72);
}

#[test]
fn instance_updates_preserve_packed_bits_and_resident_tail() {
    use bytemuck::Zeroable;
    let mut next = vec![GpuInstanceInput::zeroed(); 1024];
    let mut resident = Vec::new();
    let mut sync = |rows: &[GpuInstanceInput]| {
        let mut writes = Vec::new();
        sync_instances(&mut resident, rows, |start, data| {
            writes.push(start..start + data.len())
        });
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&resident[..rows.len()]),
            bytemuck::cast_slice::<_, u8>(rows)
        );
        writes
    };
    assert_eq!(sync(&next), [0..1024]);
    assert!(sync(&next[..4]).is_empty());
    assert!(sync(&next).is_empty());
    next[1].normal_and_anim[1][3] = f32::from_bits(0x7fc00001);
    next[990].world[0][0] = -0.0;
    assert_eq!(sync(&next), [1..2, 990..991]);
    assert!(sync(&next).is_empty());
    for row in next.iter_mut().step_by(64) {
        row.world[0][1] = 3.0;
    }
    assert_eq!(sync(&next).len(), 8);
    next.push(GpuInstanceInput::zeroed());
    assert_eq!(sync(&next), [1024..1025]);
    for row in &mut next {
        row.world[1][2] = 4.0;
    }
    assert_eq!(sync(&next), [0..1025]);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CullStage {
    Frustum,
    Depth,
    Compact,
}

pub struct GpuIndirectDrawSystem {
    visibility: Option<wgpu::Buffer>,
    input_buffer: Option<Arc<wgpu::Buffer>>,
    input_capacity: usize,
    uploaded: Vec<GpuInstanceInput>,
    palette_base: usize,
    resident_poses: Vec<glam::Mat4>,
    // The packing buffer and the last uploaded poses are distinct. An
    // abandoned plan may discard its scratch space, never resident data.
    pose_scratch: Vec<glam::Mat4>,
    resident_clips: Vec<(usize, std::sync::Weak<RawSkinClip>)>,
    /// Dense per-batch output spans, exact `array<mat4x4<f32>>` layout.
    visible_buffer: Option<Arc<wgpu::Buffer>>,
    visible_capacity_mat4: usize,
    indirect_buffer: Option<Arc<wgpu::Buffer>>,
    indirect_capacity: usize,
    cull_uniform_buffer: Option<Arc<wgpu::Buffer>>,
    pipelines: [Option<wgpu::ComputePipeline>; 3],
    groups: [Option<wgpu::BindGroup>; 3],
    depth: Option<(wgpu::Texture, wgpu::BindGroup)>,
}

impl GpuIndirectDrawSystem {
    pub(super) fn begin_plan(&mut self, viewport: [f32; 4]) -> IndirectFramePlan {
        IndirectFramePlan {
            viewport,
            inputs: std::mem::take(&mut self.uploaded),
            palettes: std::mem::take(&mut self.pose_scratch),
            dirty: Some(UploadRanges::default()),
            ..Default::default()
        }
    }

    pub(super) fn finish_plan(&mut self, plan: &mut IndirectFramePlan) {
        self.uploaded = std::mem::take(&mut plan.inputs);
        // Reuse several MiB of matrix storage in a marching crowd. The
        // encoder has already copied all changed ranges into staging.
        plan.palettes.clear();
        self.pose_scratch = std::mem::take(&mut plan.palettes);
    }

    /// Reuse addresses in upload order, independent of this draw's sort
    /// order. Only the Draw owner can extend the lifetime of a cached clip.
    pub(super) fn live_clips(&self) -> impl Iterator<Item = Arc<RawSkinClip>> + '_ {
        self.resident_clips.iter().filter_map(|(_, clip)| clip.upgrade())
    }

    pub fn new() -> Self {
        Self {
            visibility: None,
            input_buffer: None,
            input_capacity: 0,
            uploaded: Vec::new(),
            palette_base: 0,
            resident_poses: Vec::new(),
            pose_scratch: Vec::new(),
            resident_clips: Vec::new(),
            visible_buffer: None,
            visible_capacity_mat4: 0,
            indirect_buffer: None,
            indirect_capacity: 0,
            cull_uniform_buffer: None,
            pipelines: [None, None, None],
            groups: [None, None, None],
            depth: None,
        }
    }

    /// Compile the culling compute pipeline up front so the first
    /// indirect-batched frame does not pay a synchronous driver compile.
    pub fn prewarm(&mut self, device: &wgpu::Device) {
        for stage in [CullStage::Frustum, CullStage::Depth, CullStage::Compact] {
            self.pipeline_for(device, stage);
        }
    }

    fn pipeline_for(&mut self, device: &wgpu::Device, stage: CullStage) -> &wgpu::ComputePipeline {
        self.pipelines[stage as usize].get_or_insert_with(|| {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("cull_indirect.wgsl"),
                source: wgpu::ShaderSource::Wgsl(CULL_SHADER.into()),
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("cull_indirect"),
                layout: None,
                module: &module,
                entry_point: Some(match stage {
                    CullStage::Frustum => "cs_cull",
                    CullStage::Depth => "cs_depth",
                    CullStage::Compact => "cs_compact",
                }),
                compilation_options: Default::default(),
                cache: None,
            })
        })
    }

    /// Ensure the persistent buffers hold `instances` inputs producing at
    /// most `instances * 2` output matrices and `batches` indirect args.
    /// Reallocation happens only on growth (power-of-two); once warm the
    /// frame performs zero buffer creations.
    fn ensure_capacity(&mut self, gpu: &GpuDevice, instances: usize, batches: usize, matrices: usize) {
        let device = gpu.wgpu_device();
        let mut input_dirty = false;
        if instances > self.input_capacity {
            let capacity = instances.max(1024).next_power_of_two();
            self.input_buffer = Some(Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("GpuIndirect inputs"),
                size: (capacity * std::mem::size_of::<GpuInstanceInput>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })));
            self.uploaded.clear();
            // Three u32 masks per 32 inputs, fully overwritten on each dispatch.
            self.visibility = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("GpuIndirect visibility masks"),
                size: (capacity.div_ceil(32) * 12) as u64,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }));
            self.input_capacity = capacity;
            input_dirty = true;
        }
        let mut visible_dirty = false;
        let needed_mat4 = matrices.max(2);
        if needed_mat4 > self.visible_capacity_mat4 {
            let capacity = needed_mat4.max(2048).next_power_of_two();
            self.visible_buffer = Some(Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("GpuIndirect visible instances"),
                size: (capacity * 64) as u64,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            })));
            self.resident_poses.clear();
            self.resident_clips.clear();
            self.visible_capacity_mat4 = capacity;
            visible_dirty = true;
        }
        let mut indirect_dirty = false;
        if batches.max(1) > self.indirect_capacity {
            let capacity = batches.max(64).next_power_of_two();
            self.indirect_buffer = Some(Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("GpuIndirect draw args"),
                size: (capacity * std::mem::size_of::<DrawIndexedIndirectArgs>()) as u64,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::INDIRECT
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            })));
            self.indirect_capacity = capacity;
            indirect_dirty = true;
        }
        if self.cull_uniform_buffer.is_none() {
            self.cull_uniform_buffer =
                Some(Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("GpuIndirect cull uniforms"),
                    size: std::mem::size_of::<CullUniforms>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })));
        }
        if input_dirty || visible_dirty || indirect_dirty {
            self.groups = [None, None, None];
        }
    }

    fn rebuild_bind_group(&mut self, gpu: &GpuDevice, stage: CullStage) {
        let device = gpu.wgpu_device();
        let layout = self.pipeline_for(device, stage).get_bind_group_layout(0);
        let (Some(inputs), Some(visible), Some(indirect), Some(uniforms)) = (
            self.input_buffer.as_ref(),
            self.visible_buffer.as_ref(),
            self.indirect_buffer.as_ref(),
            self.cull_uniform_buffer.as_ref(),
        ) else {
            return;
        };
        self.groups[stage as usize] = Some(device.create_bind_group(
            &wgpu::BindGroupDescriptor {
                label: Some("GpuIndirect cull BG"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: inputs.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: visible.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: self.visibility.as_ref().expect("allocated with inputs").as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: indirect.as_entire_binding(),
                    },
                ][..if stage == CullStage::Compact { 5 } else { 4 }],
            },
        ));
    }

    /// Both paths compact into the same persistent buffers. Only a dense
    /// scene with current, single-sampled terrain can use depth rejection.
    pub(crate) fn record_cull_pass(
        &mut self,
        gpu: &GpuDevice,
        encoder: &mut wgpu::CommandEncoder,
        plan: &IndirectFramePlan,
        view_projection: &glam::Mat4,
        frame_lag: f32,
        ground: Option<&wgpu::Texture>,
    ) {
        let IndirectFramePlan { inputs, args, palettes, .. } = plan;
        let headers = plan.header_matrices;
        if inputs.is_empty() || args.is_empty() {
            return;
        }
        let old_capacity = self.input_capacity;
        self.ensure_capacity(gpu, inputs.len(), args.len(), headers + palettes.len() + plan.clip_matrices);
        let clip_start = self.visible_capacity_mat4 - plan.clip_matrices;
        let base = pose_base(self.palette_base, headers, palettes.len(), clip_start);
        let use_depth = ground.is_some();
        let classify = if use_depth { CullStage::Depth } else { CullStage::Frustum };
        for stage in [classify, CullStage::Compact] {
            if self.groups[stage as usize].is_none() {
                self.rebuild_bind_group(gpu, stage);
            }
        }
        if let Some(texture) = ground
            && self.depth.as_ref().is_none_or(|(old, _)| old != texture)
        {
            let device = gpu.wgpu_device();
            let layout = self.pipeline_for(device, CullStage::Depth).get_bind_group_layout(1);
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                aspect: wgpu::TextureAspect::DepthOnly,
                ..Default::default()
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Current terrain depth"),
                layout: &layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                }],
            });
            self.depth = Some((texture.clone(), group));
        }
        // Compute can overwrite every header slot. If the boundary moves,
        // the old CPU mirror can no longer prove that any pose is resident.
        if base != self.palette_base {
            self.resident_poses.clear();
            self.palette_base = base;
        }
        if let Some(visible) = self.visible_buffer.as_ref() {
            // An expanding clip region may supersede a formerly valid pose tail.
            self.resident_poses.truncate(clip_start - base);
            let mut uploaded = 0;
            let mut end = self.visible_capacity_mat4;
            self.resident_clips.truncate(plan.clips.len());
            for (i, clip) in plan.clips.iter().enumerate() {
                end -= clip.len();
                if self.resident_clips.get(i).is_some_and(|(start, old)| {
                    *start == end && std::ptr::eq(old.as_ptr(), Arc::as_ptr(clip))
                }) {
                    continue;
                }
                let Some(size) = wgpu::BufferSize::new((clip.len() * 64) as u64) else { continue };
                uploaded += clip.len() * 64;
                let mut upload = gpu.queue().write_buffer_with(visible, (end * 64) as u64, size)
                    .expect("nonempty raw skin upload within the visible buffer");
                for (index, frame) in clip.frames.iter().enumerate() {
                    let start = index * clip.bones * 64;
                    upload.slice(start..start + clip.bones * 64).copy_from_slice(bytemuck::cast_slice(frame));
                }
                let entry = (end, Arc::downgrade(clip));
                if i == self.resident_clips.len() {
                    self.resident_clips.push(entry);
                } else {
                    self.resident_clips[i] = entry;
                }
            }
            log::debug!(target: "ww3d::skin",
                "indirect={} raw={} pages={} clip_bytes={} pose_matrices={}",
                inputs.len(), inputs.iter().filter(|i| i.batch_meta[2] >> 2 != 0).count(),
                plan.clips.len(), uploaded, palettes.len());
            sync_instances(&mut self.resident_poses, palettes, |start, rows| {
                gpu.queue().write_buffer(
                    visible,
                    ((base + start) * 64) as u64,
                    bytemuck::cast_slice(rows),
                );
            });
        }
        let (Some(input_buffer), Some(indirect_buffer), Some(cull_uniform_buffer)) = (
            self.input_buffer.as_ref(),
            self.indirect_buffer.as_ref(),
            self.cull_uniform_buffer.as_ref(),
        ) else {
            return;
        };
        let queue = gpu.queue();
        if let Some(dirty) = &plan.dirty && old_capacity == self.input_capacity {
            for run in &dirty.runs[..dirty.count] {
                let offset = (run.start * std::mem::size_of::<GpuInstanceInput>()) as u64;
                queue.write_buffer(input_buffer.as_ref(), offset, bytemuck::cast_slice(&inputs[run.clone()]));
            }
        } else {
            // A resized buffer has no previous rows. Direct callers that
            // supplied their own inputs also invalidate the planning mirror.
            self.uploaded.clear();
            queue.write_buffer(input_buffer.as_ref(), 0, bytemuck::cast_slice(inputs));
        }
        // Instance counts are written by compute and must always be reset.
        queue.write_buffer(indirect_buffer.as_ref(), 0, bytemuck::cast_slice(args));
        let uniforms = CullUniforms {
            planes: extract_frustum_planes(view_projection),
            view_projection: view_projection.to_cols_array_2d(),
            viewport: plan.viewport,
            instance_count: inputs.len() as u32,
            frame_lag,
            palette_base: base as u32,
            _pad: 0,
        };
        queue.write_buffer(
            cull_uniform_buffer.as_ref(),
            0,
            bytemuck::bytes_of(&uniforms),
        );
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GpuIndirect cull"),
            timestamp_writes: None,
        });
        for stage in [classify, CullStage::Compact] {
            let pipeline = self.pipelines[stage as usize].as_ref().expect("prepared cull pipeline");
            let group = self.groups[stage as usize].as_ref().expect("prepared cull bindings");
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            if stage == CullStage::Depth {
                pass.set_bind_group(1, &self.depth.as_ref().expect("prepared terrain depth").1, &[]);
            }
            pass.dispatch_workgroups(inputs.len().div_ceil(64) as u32, 1, 1);
        }
    }

    pub fn visible_buffer(&self) -> Option<&Arc<wgpu::Buffer>> {
        self.visible_buffer.as_ref()
    }

    pub fn indirect_buffer(&self) -> Option<&Arc<wgpu::Buffer>> {
        self.indirect_buffer.as_ref()
    }
}

impl Default for GpuIndirectDrawSystem {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frustum_planes_enclose_points_inside_and_reject_outside() {
        let proj = glam::Mat4::perspective_rh(1.2, 16.0 / 9.0, 1.0, 100.0);
        let view = glam::Mat4::look_at_rh(
            glam::Vec3::new(0.0, 0.0, 10.0),
            glam::Vec3::ZERO,
            glam::Vec3::Y,
        );
        let planes = extract_frustum_planes(&(proj * view));
        let inside = |p: glam::Vec3| {
            planes
                .iter()
                .all(|pl| pl[0] * p.x + pl[1] * p.y + pl[2] * p.z + pl[3] >= 0.0)
        };
        assert!(inside(glam::Vec3::ZERO), "origin in front of camera");
        assert!(inside(glam::Vec3::new(2.0, 1.0, -5.0)));
        assert!(
            !inside(glam::Vec3::new(0.0, 0.0, 20.0)),
            "behind the camera"
        );
        assert!(
            !inside(glam::Vec3::new(0.0, 0.0, -200.0)),
            "beyond far plane"
        );
        assert!(
            !inside(glam::Vec3::new(100.0, 0.0, -5.0)),
            "far off the right edge"
        );
    }

    #[test]
    fn indirect_args_layout_keeps_first_instance_zeroed() {
        let args = DrawIndexedIndirectArgs {
            index_count: 36,
            instance_count: 0,
            first_index: 0,
            base_vertex: 0,
            first_instance: 0,
        };
        assert_eq!(std::mem::size_of::<DrawIndexedIndirectArgs>(), 20);
        assert_eq!(args.first_instance, 0);
    }

    pub(super) fn test_gpu() -> Option<GpuDevice> {
        use std::sync::Arc;
        use ww3d_gpu::device::GpuDevice;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let Some(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            }))
            .ok()
        else {
            return None;
        };
        // STANDALONE DEVICE: #[cfg(test)] culling verification, not on the game path.
        let Ok((raw_device, queue)) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                label: Some("gpu-indirect-cull-test"),
                ..Default::default()
            }))
        else {
            return None;
        };
        Some(GpuDevice::from_shared(
            Arc::new(raw_device),
            Arc::new(queue),
        ))
    }

    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn current_depth_only_rejects_fully_covered_bounds() {
        let Some(gpu) = test_gpu() else { return };
        let device = gpu.wgpu_device();
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("terrain depth witness"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = depth.create_view(&Default::default());
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(
                r#"
                @vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
                    let p = array(vec2f(-1,-1), vec2f(3,-1), vec2f(-1,3));
                    return vec4f(p[i], 0.25, 1.);
                }
            "#
                .into(),
            ),
        });
        let wall = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth.format(),
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let mut system = GpuIndirectDrawSystem::new();
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut count = |width, z, radius, viewport| {
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&wall);
                pass.set_scissor_rect(0, 0, width, 64);
                pass.draw(0..3, 0..1);
            }
            let inst = GpuInstanceInput {
                world: glam::Mat4::IDENTITY.to_cols_array_2d(),
                normal_and_anim: glam::Mat4::IDENTITY.to_cols_array_2d(),
                local_sphere: [0., 0., z, radius],
                batch_meta: [0; 4],
            };
            let args = DrawIndexedIndirectArgs {
                index_count: 3,
                instance_count: 0,
                first_index: 0,
                base_vertex: 0,
                first_instance: 0,
            };
            system.record_cull_pass(
                &gpu,
                &mut encoder,
                &IndirectFramePlan {
                    inputs: vec![inst], args: vec![args], header_matrices: 2,
                    viewport, ..Default::default()
                },
                &glam::Mat4::IDENTITY,
                0.,
                Some(&depth),
            );
            encoder.copy_buffer_to_buffer(system.indirect_buffer().unwrap(), 4, &readback, 0, 4);
            gpu.queue().submit([encoder.finish()]);
            let slice = readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |res| tx.send(res).unwrap());
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            rx.recv().unwrap().unwrap();
            let n = u32::from_ne_bytes(slice.get_mapped_range().unwrap()[..4].try_into().unwrap());
            readback.unmap();
            n
        };
        let full = [0., 0., 64., 64.];
        assert_eq!(count(64, 0.6, 0.125, full), 0, "a solid wall hides it");
        assert_eq!(
            count(35, 0.6, 0.125, full),
            1,
            "open edge with hidden center"
        );
        assert_eq!(count(35, 0.6, 0.125, [0., 0., 32., 64.]), 0);
        assert_eq!(count(35, 0.6, 0.125, [32., 0., 32., 64.]), 1);
        assert_eq!(count(64, 0.375, 0.125, full), 1, "equal depth");
        assert_eq!(count(64, 0.1, 0.125, full), 1, "near plane");
        assert_eq!(count(64, 0.6, 0., full), 1, "unbounded");
    }

    /// Adjacent runs share a word. The longest run spans 33 words and
    /// begins on a rejected input. Check exact draw order in both LODs.
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn compact_preserves_source_order_across_workgroups_and_lod_splits() {
        let gpu = test_gpu().expect("native GPU");
        let device = gpu.wgpu_device();
        let mut system = GpuIndirectDrawSystem::new();
        for sizes in [[31, 1024, 5], [2, 65, 32], [1, 1024, 31]] {
            let mut plan = IndirectFramePlan {
                viewport: [0., 0., 128., 128.],
                ..Default::default()
            };
            let mut expected = Vec::new();
            for size in sizes {
                let base = plan.header_matrices as u32;
                let batch = plan.args.len() as u32;
                let mut buckets = [Vec::new(), Vec::new()];
                for i in 0..size {
                    let far = i % 3 == 0;
                    let hidden = i % 7 == 0;
                    let id = plan.inputs.len() as f32 + 1.;
                    let mut header = glam::Mat4::IDENTITY.to_cols_array_2d();
                    header[3][3] = id;
                    plan.inputs.push(GpuInstanceInput {
                        world: glam::Mat4::from_scale(glam::Vec3::splat(if far { 0.05 } else { 1. })).to_cols_array_2d(),
                        normal_and_anim: header,
                        local_sphere: [if hidden { 100. } else { 0. }, 0., 0., 0.1],
                        batch_meta: [batch, base, 0, size],
                    });
                    if !hidden {
                        buckets[usize::from(far)].push(id);
                    }
                }
                for (first_instance, ids) in [0, size].into_iter().zip(buckets) {
                    plan.args.push(DrawIndexedIndirectArgs {
                        index_count: 3, instance_count: 0, first_index: 0, base_vertex: 0, first_instance,
                    });
                    expected.push((base + 2 * first_instance, ids));
                }
                plan.header_matrices += size as usize * 4;
            }
            let mut encoder = device.create_command_encoder(&Default::default());
            system.record_cull_pass(&gpu, &mut encoder, &plan, &glam::Mat4::IDENTITY, 0., None);
            let bytes = (plan.header_matrices * 64) as u64;
            let args = std::mem::size_of_val(plan.args.as_slice()) as u64;
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("stable compaction"),
                size: bytes + args,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_buffer_to_buffer(system.visible_buffer().unwrap(), 0, &buffer, 0, bytes);
            encoder.copy_buffer_to_buffer(system.indirect_buffer().unwrap(), 0, &buffer, bytes, args);
            gpu.queue().submit([encoder.finish()]);
            buffer.slice(..).map_async(wgpu::MapMode::Read, |result| result.unwrap());
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            let data = buffer.slice(..).get_mapped_range().unwrap();
            let (headers, args) = data.split_at(bytes as usize);
            let headers: &[[f32; 16]] = bytemuck::cast_slice(headers);
            let args: &[DrawIndexedIndirectArgs] = bytemuck::cast_slice(args);
            for ((base, ids), arg) in expected.into_iter().zip(args) {
                assert_eq!(arg.instance_count as usize, ids.len());
                for (slot, id) in ids.into_iter().enumerate() {
                    assert_eq!(headers[base as usize + 2 * slot + 1][15], id, "slot {slot}");
                }
            }
            drop(data);
            buffer.unmap();
        }
    }

    /// A moving rigid batch followed by two detail levels of the same skin.
    /// Check visibility, instance addressing and the shared pose tail together.
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn compute_cull_compacts_visible_instances_and_counts_args() {
        let Some(gpu) = test_gpu() else { return };
        let device = gpu.wgpu_device();
        let proj = glam::Mat4::perspective_rh(1.2, 1.0, 1.0, 100.0);
        let view = glam::Mat4::look_at_rh(
            glam::Vec3::new(0.0, 0.0, 10.0),
            glam::Vec3::ZERO,
            glam::Vec3::Y,
        );
        let input = |x: f32, batch: u32, out_base: u32| {
            let world = glam::Mat4::from_translation(glam::Vec3::new(x, 0.0, 0.0));
            GpuInstanceInput {
                world: world.to_cols_array_2d(),
                normal_and_anim: world.inverse().transpose().to_cols_array_2d(),
                local_sphere: [0.0, 0.0, 0.0, 1.0],
                batch_meta: [batch, out_base, 0, 0],
            }
        };
        // Batch 0 tests rigid interpolation, batch 1 tests the posed skin.
        // The current endpoint is outside. Only interpolation BEFORE culling
        // brings it into the frustum for this presentation.
        let mut moving = input(100.0, 0, 0);
        moving.normal_and_anim[3] = [-200., 0., 0., 1.];
        moving.batch_meta[2] = 1;
        // Both bind poses would make the opposite visibility decision.
        // The first pose moves a limb into view from far outside, and the
        // second moves the whole model out of view.
        let mut posed = input(100., 1, 4);
        // Posed center x=8.3. The unit sphere crosses the right plane
        // under shear, although no single basis column is long enough.
        posed.world[1] = [1., 0.05, 0., 0.];
        posed.world[2] = [1., 0., 0.05, 0.];
        posed.local_sphere[0] = -91.7;
        let mut hidden = input(1., 1, 4);
        hidden.local_sphere[0] = -100.;
        // One nearby, one far and one hidden skinned instance share one pose.
        let mut far = input(0., 1, 4);
        far.world[3][2] = -75.;
        for skin in [&mut posed, &mut hidden, &mut far] {
            skin.batch_meta[2..].copy_from_slice(&[2, 3]);
            skin.normal_and_anim[3][3] = 0.; // first pose in the shared table
        }
        // The near skin moves from outside into view. The far skin must
        // select its LOD after motion and keep the same pose and opacity.
        posed.world[3][0] = 200.;
        posed.normal_and_anim[3][0] = -200.;
        posed.batch_meta[2] |= 1;
        far.world[3][2] = 0.;
        far.normal_and_anim[3][2] = -150.;
        far.normal_and_anim[0][3] = 0.75;
        far.batch_meta[2] |= 1;
        let inputs = vec![moving, input(100.0, 0, 0), posed, hidden, far];
        let args = vec![
            DrawIndexedIndirectArgs {
                index_count: 3,
                instance_count: 0,
                first_index: 0,
                base_vertex: 0,
                first_instance: 0,
            },
            DrawIndexedIndirectArgs {
                index_count: 3,
                instance_count: 0,
                first_index: 0,
                base_vertex: 0,
                first_instance: 0,
            },
            DrawIndexedIndirectArgs {
                index_count: 6, instance_count: 0, first_index: 3, base_vertex: 0, first_instance: 3,
            },
        ];
        let mut system = GpuIndirectDrawSystem::new();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        system.record_cull_pass(
            &gpu,
            &mut encoder,
            &IndirectFramePlan {
                inputs, args, palettes: vec![glam::Mat4::IDENTITY], header_matrices: 16,
                viewport: [0., 0., 384., 384.], ..Default::default()
            },
            &(proj * view),
            0.5,
            None,
        );

        let arg_bytes = std::mem::size_of::<DrawIndexedIndirectArgs>() * 3;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cull-test-readback"),
            size: (arg_bytes + 17 * 64) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(
            system.indirect_buffer().unwrap().as_ref(),
            0,
            &readback,
            0,
            arg_bytes as u64,
        );
        encoder.copy_buffer_to_buffer(
            system.visible_buffer().unwrap().as_ref(),
            0,
            &readback,
            arg_bytes as u64,
            (17 * 64) as u64,
        );
        gpu.queue().submit([encoder.finish()]);
        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        receiver.recv().expect("readback cb").expect("readback map");
        let data = slice.get_mapped_range().expect("map").to_vec();
        readback.unmap();

        let out_args: &[DrawIndexedIndirectArgs] = bytemuck::cast_slice(&data[..arg_bytes]);
        assert_eq!(
            out_args[0].instance_count, 1,
            "batch 0 keeps only the in-frustum instance"
        );
        assert_eq!(
            out_args[1].instance_count, 1,
            "batch 1 keeps only the in-frustum instance"
        );
        assert_eq!(out_args[0].first_instance, 0);
        assert_eq!(out_args[0].index_count, 3);

        let mats: &[f32] = bytemuck::cast_slice(&data[arg_bytes..]);
        assert_eq!(
            &mats[16 * 16..],
            &glam::Mat4::IDENTITY.to_cols_array(),
            "compacting headers must preserve the resident pose tail"
        );
        // batch 0 output base 0: the x=0 translation survives at mat4 slot 0.
        assert!(
            (mats[12] - 0.0).abs() < 1e-4,
            "batch0 survivor x in slot0 col3: {}",
            mats[12]
        );
        assert_eq!(&mats[28..32], &[0., 0., 0., 1.]);
        // The posed header must keep the real transform and palette offset.
        let base1 = 4 * 16;
        assert!(
            (mats[base1 + 12] - 100.0).abs() < 1e-4,
            "batch1 survivor x at out_base: {}",
            mats[base1 + 12]
        );
        assert_eq!(mats[base1 + 31], 12.);
        assert_eq!(out_args[2].instance_count, 1);
        assert_eq!(out_args[2].first_instance, 3);
        let distant = base1 + 2 * 3 * 16;
        assert_eq!(mats[distant + 14], -75.);
        assert_eq!(mats[distant + 19], 0.75);
        assert_eq!(&mats[distant + 28..distant + 32], &[0., 0., 0., 12.]);
    }
}

#[cfg(test)]
mod raw_skin_gpu_tests;
