use crate::terrain::scorch_mesh::ScorchHeightSource;
use crate::terrain::tree_buffer::TreeDecalCaster;

const TREE_DECAL_TEXTURE: &str = "shadow.tga";

/// One visible W3DModelDraw shadow using an authored SHADOW_DECAL texture.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectedUnitShadow {
    /// A buried infantry model must never fall back to a floating disc.
    pub contact_only: bool,
    /// Enhanced infantry use the displayed skeleton regardless of decal artwork.
    /// The height supplies a rigid approximation for models without a rig.
    pub infantry_height: Option<f32>,
    pub joints: Option<[Vec3; 4]>,
    pub opacity: f32,
    pub object_id: u32,
    /// Exact receiving Draw module. Earlier callers may retain object-only identity.
    pub module_index: Option<u32>,
    pub transform: Mat4,
    pub size: Vec2,
    pub offset: Vec2,
    pub texture_name: String,
    /// Receiving bridge-layer height before the C++ BRIDGE_OFFSET_FACTOR.
    pub layer_height: Option<f32>,
}

#[derive(Clone, Copy)]
struct DecalProjection {
    transform: Mat4,
    size: Vec2,
    offset: Vec2,
    layer_height: Option<f32>,
}

impl ProjectedUnitShadow {
    fn projection(&self) -> DecalProjection {
        DecalProjection {
            transform: self.transform,
            size: self.size,
            offset: self.offset,
            layer_height: self.layer_height,
        }
    }
}

impl TreeDecalCaster {
    fn projection(self) -> DecalProjection {
        let [x, y, z] = self.position.to_array();
        DecalProjection {
            transform: Mat4::from_translation(Vec3::new(x, z, y)),
            // queueDecal uses the negative V reciprocal for signed -Y.
            // The shared geometry helper already applies that sign.
            size: self.signed_size.abs(),
            offset: Vec2::ZERO,
            layer_height: None,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ProjectedShadowVertex {
    position: [f32; 3],
    uv: [f32; 2],
    relative_height: f32,
    relief_scale: f32,
    pose: u32,
    opacity: f32,
}

// One full-precision pose per decal. Terrain tessellation can duplicate
// dozens of vertices, but it never changes the joints of the caster.
type ShadowPose = [[f32; 4]; 4];

#[derive(Default)]
struct ShadowPoses {
    previous: Vec<ShadowPose>,
    rows: Vec<ShadowPose>,
    buffer: Option<Buffer>,
    binding: Option<BindGroup>,
}

impl ShadowPoses {
    fn begin(&mut self) {
        std::mem::swap(&mut self.previous, &mut self.rows);
        self.rows.clear();
        self.rows.push([[0.; 4]; 4]);
    }

    fn assign(&mut self, vertices: &mut [ProjectedShadowVertex], pose: ShadowPose, opacity: f32) {
        if vertices.is_empty() {
            return;
        }
        let index = if pose == [[0.; 4]; 4] {
            0
        } else {
            self.rows.push(pose);
            (self.rows.len() - 1) as u32
        };
        // Mesh-cache hits may have a different predecessor this frame.
        for vertex in vertices {
            vertex.pose = index;
            vertex.opacity = opacity;
        }
    }

    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
    ) -> Option<usize> {
        let bytes = cast_slice(&self.rows);
        let size = bytes.len() as u64;
        let limits = device.limits();
        let limit = limits
            .max_buffer_size
            .min(u64::from(limits.max_storage_buffer_binding_size));
        if size > limit {
            self.rows.clear();
            return None;
        }
        let grow = self.buffer.as_ref().is_none_or(|b| b.size() < size);
        let written = upload_geometry(
            device, queue, &mut self.buffer, wgpu::BufferUsages::STORAGE,
            cast_slice(&self.previous), bytes, limit,
        );
        if grow {
            self.binding = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Shadow poses"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.buffer.as_ref()?.as_entire_binding(),
                }],
            }));
        }
        Some(written)
    }
}

struct ProjectedDecalGrid {
    caster_y: f32,
    bounds: [i32; 4],
    center: Vec2,
    u: Vec2,
    v: Vec2,
    size: Vec2,
    layer_height: Option<f32>,
}

impl ProjectedDecalGrid {
    // Measure separation in footprint widths so small units lose contact
    // faster than large aircraft. Use the actual receiver, including bridges.
    fn relief_scale(&self) -> f32 {
        if self.layer_height.is_some() { 0. } else { self.size.min_element().max(0.01).recip() }
    }

    fn relative_height(&self, receiver_y: f32) -> f32 {
        (self.caster_y - receiver_y) / self.size.min_element().max(0.01)
    }

    fn uv_at(&self, planar: Vec2) -> [f32; 2] {
        let rel = planar - self.center;
        // queueDecal applies addShadow's negative V scale.
        [
            rel.dot(self.u) / self.size.x + 0.5,
            0.5 - rel.dot(self.v) / self.size.y,
        ]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct DecalMeshKey {
    caster_y: u32,
    bounds: [i32; 4],
    center: [u32; 2],
    u: [u32; 2],
    v: [u32; 2],
    size: [u32; 2],
    layer_height: Option<u32>,
}

#[derive(Default)]
struct CachedDecalMesh {
    key: Option<DecalMeshKey>,
    generation: u64,
    vertices: std::ops::Range<usize>,
    indices: std::ops::Range<usize>,
}

#[derive(Default)]
struct DecalMeshCache {
    generation: u64,
    meshes: HashMap<(u32, Option<u32>), CachedDecalMesh>,
    previous_vertices: Vec<ProjectedShadowVertex>,
    previous_indices: Vec<u32>,
    #[cfg(test)]
    tessellations: usize,
}

impl DecalMeshCache {
    fn begin(&mut self, vertices: &mut Vec<ProjectedShadowVertex>, indices: &mut Vec<u32>) {
        // Retained ranges refer to the previous output. Reuse both sets of
        // buffers and tessellate misses directly into this frame's output.
        std::mem::swap(&mut self.previous_vertices, vertices);
        std::mem::swap(&mut self.previous_indices, indices);
        vertices.clear();
        indices.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    fn append(
        &mut self,
        ground: &TerrainReceiverHeight<'_>,
        draw_window: ([i32; 2], [i32; 2]),
        caster: (u32, Option<u32>),
        shadow: DecalProjection,
        vertices: &mut Vec<ProjectedShadowVertex>,
        indices: &mut Vec<u32>,
    ) {
        let Some(grid) = project_decal_grid(ground.map, draw_window.0, draw_window.1, shadow) else {
            return;
        };
        let key = DecalMeshKey {
            caster_y: grid.caster_y.to_bits(),
            bounds: grid.bounds,
            center: grid.center.to_array().map(f32::to_bits),
            u: grid.u.to_array().map(f32::to_bits),
            v: grid.v.to_array().map(f32::to_bits),
            size: grid.size.to_array().map(f32::to_bits),
            layer_height: grid.layer_height.map(f32::to_bits),
        };
        let mesh = self.meshes.entry(caster).or_default();
        let vertex_start = vertices.len();
        let index_start = indices.len();
        let from_previous_frame = mesh.generation == self.generation.wrapping_sub(1);
        let same_receiver = from_previous_frame
            && mesh.key.is_some_and(|old| {
                old.bounds == key.bounds && old.layer_height == key.layer_height
            });
        if same_receiver {
            vertices.extend_from_slice(&self.previous_vertices[mesh.vertices.clone()]);
            if mesh.key != Some(key) {
                // Inside the same cells, reuse the receiver even during flight.
                for vertex in &mut vertices[vertex_start..] {
                    vertex.relative_height = grid.relative_height(vertex.position[1]);
                    vertex.relief_scale = grid.relief_scale();
                    vertex.uv = grid.uv_at(Vec2::new(vertex.position[0], vertex.position[2]));
                }
            }
            let previous_base = mesh.vertices.start as u32;
            let base = vertex_start as u32;
            indices.extend(self.previous_indices[mesh.indices.clone()].iter().map(|&index| {
                base + (index - previous_base)
            }));
        } else {
            #[cfg(test)]
            {
                self.tessellations += 1;
            }
            append_decal_grid(ground, &grid, vertices, indices);
        }
        *mesh = CachedDecalMesh {
            key: Some(key),
            generation: self.generation,
            vertices: vertex_start..vertices.len(),
            indices: index_start..indices.len(),
        };
    }

    fn finish(&mut self) {
        // Keep only decals in this rebuilt draw list. A moving caster does not
        // accumulate old poses, and a clipped-out decal will be built on return.
        self.meshes.retain(|_, mesh| mesh.generation == self.generation);
    }

    fn invalidate(&mut self) {
        self.meshes.clear();
    }
}

#[derive(Default)]
struct TreeProjectedDecals {
    ready: bool,
    observed: Option<(std::sync::Arc<()>, u64)>,
    casters: Vec<(TreeDecalCaster, Vec3)>,
    sun_slope: Option<Vec2>,
    geometry_draw_window: Option<([i32; 2], [i32; 2])>,
    mesh_cache: DecalMeshCache,
    vertices: Vec<ProjectedShadowVertex>,
    indices: Vec<u32>,
    poses: ShadowPoses,
    vertex_buffer: Option<Buffer>,
    index_buffer: Option<Buffer>,
}

// A visible pose supplies the next contact. Once deposited, a print has no
// dependency on the unit, its subsequent visibility or reuse of its ID.
#[derive(Default)]
struct FootTrail {
    seen: bool,
    anchor: Option<Vec2>,
    last_time: Option<f32>,
}

#[derive(Clone, Copy)]
struct Footprint {
    foot: Vec3,
    direction: Vec2,
    born: f32,
}

impl FootTrail {
    fn observe(&mut self, center: Vec2, feet: [Vec3; 2], now: f32) -> Option<Footprint> {
        if self.last_time == Some(now) { return None; }
        if self.last_time.is_some_and(|last| now < last || now - last > 1.0) {
            self.anchor = None;
        }
        self.last_time = Some(now);
        let delta = center - *self.anchor.get_or_insert(center);
        if delta.length_squared() < 2.25 { return None; }
        self.anchor = Some(center);
        if delta.length_squared() > 144.0 { return None; }
        let foot = if feet[0].y <= feet[1].y { feet[0] } else { feet[1] };
        Some(Footprint { foot, direction: delta.try_normalize()?, born: now })
    }
}

#[derive(Default)]
struct Footprints {
    walkers: HashMap<(u32, Option<u32>), FootTrail>,
    marks: std::collections::VecDeque<Footprint>,
    last_time: Option<f32>,
}

impl Footprints {
    fn advance(&mut self, now: f32) -> bool {
        let before = self.marks.len();
        if self.last_time.is_some_and(|t| now < t) {
            self.walkers.clear();
            self.marks.clear();
        }
        self.last_time = Some(now);
        // The shader handles continuous fading, so only expiry dirties geometry.
        while self.marks.front().is_some_and(|mark| now - mark.born >= 5.) {
            self.marks.pop_front();
        }
        self.marks.len() != before
    }

    fn deposit(&mut self, mark: Footprint) {
        // Keep the existing rendering budget, shared fairly in time order.
        if self.marks.len() == 128 { self.marks.pop_front(); }
        self.marks.push_back(mark);
    }
}

struct ProjectedShadowGpu {
    footprints: Footprints,
    tree_decals: TreeProjectedDecals,
    pipeline: wgpu::RenderPipeline,
    texture_layout: wgpu::BindGroupLayout,
    pose_layout: wgpu::BindGroupLayout,
    sun_slope: Option<Vec2>,
    sampler: wgpu::Sampler,
    textures: HashMap<String, BindGroup>,
    infantry_masks: HashSet<String>,
    missing_texture: Option<BindGroup>,
    inputs: Vec<ProjectedUnitShadow>,
    pending_inputs: Option<Vec<ProjectedUnitShadow>>,
    geometry_draw_window: Option<([i32; 2], [i32; 2])>,
    mesh_cache: DecalMeshCache,
    vertices: Vec<ProjectedShadowVertex>,
    indices: Vec<u32>,
    batches: Vec<(String, std::ops::Range<u32>)>,
    poses: ShadowPoses,
    vertex_buffer: Option<Buffer>,
    index_buffer: Option<Buffer>,
}

fn projected_shadow_shader(clip: bool) -> std::borrow::Cow<'static, str> {
    const SOURCE: &str = concat!(
        include_str!("../../shaders/ground_memory.wgsl"),
        include_str!("../../shaders/ground_relief.wgsl"),
        include_str!("../../shaders/projected_shadow.wgsl"),
    );
    if clip {
        let vertex = include_str!("../../shaders/projected_shadow_clip.wgsl");
        format!("enable clip_distances;\n{SOURCE}\n{vertex}").into()
    } else {
        SOURCE.into()
    }
}

impl ProjectedShadowGpu {
    fn new(device: &wgpu::Device, camera_layout: &wgpu::BindGroupLayout, memory: &wgpu::BindGroupLayout) -> Self {
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Projected shadow texture layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Projected shadow clamp sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let pose_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Projected shadow poses"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(
                        std::mem::size_of::<ShadowPose>() as u64
                    ),
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Projected shadow pipeline layout"),
            bind_group_layouts: &[
                Some(camera_layout),
                Some(&texture_layout),
                Some(memory),
                Some(&pose_layout),
            ],
            immediate_size: 0,
        });
        let clip = device.features().contains(wgpu::Features::CLIP_DISTANCES);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Projected shadow shader"),
            source: wgpu::ShaderSource::Wgsl(projected_shadow_shader(clip)),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Projected terrain shadow"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some(if clip { "vs_clipped" } else { "vs_main" }),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<ProjectedShadowVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x2, 3 => Uint32, 4 => Float32],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::Src,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent::REPLACE,
                    }),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                // The terrain and the projected mesh are rasterized separately.
                // Keep a small depth margin at shallow camera angles, where the
                // authored world-space lift can round back onto the receiver.
                bias: wgpu::DepthBiasState {
                    constant: -2,
                    slope_scale: -0.5,
                    clamp: 0.0,
                },
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            tree_decals: TreeProjectedDecals::default(),
            pipeline,
            texture_layout,
            pose_layout,
            sun_slope: None,
            poses: ShadowPoses::default(),
            sampler,
            textures: HashMap::new(),
            infantry_masks: HashSet::new(),
            footprints: Footprints::default(),
            missing_texture: None,
            inputs: Vec::new(),
            pending_inputs: None,
            geometry_draw_window: None,
            mesh_cache: DecalMeshCache::default(),
            vertices: Vec::new(),
            indices: Vec::new(),
            batches: Vec::new(),
            vertex_buffer: None,
            index_buffer: None,
        }
    }

    fn admit_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture_name: &str,
        read: &mut impl FnMut(&str) -> Option<Vec<u8>>,
    ) {
        if self.textures.contains_key(texture_name) {
            return;
        }
        // WW3D Get_Texture requests TGA and tries its DDS counterpart first.
        let name = texture_name.trim_end_matches(".tga").trim_end_matches(".dds");
        let texture = ["dds", "tga"].into_iter().find_map(|extension| {
            let path = format!("Art/Textures/{name}.{extension}");
            let bytes = read(&path)?;
            // Only replace the stock ShadowI image. A mod can keep the same
            // texture name and supply its own silhouette.
            if name == "shadowi" && crc32fast::hash(&bytes) == 0xe9c5_6c2a {
                self.infantry_masks.insert(texture_name.to_owned());
            }
            // Average RGB independently of alpha. WW3D's road mip builder
            // truncates white to 252, which would darken the entire quad.
            let format = if extension == "dds" { image::ImageFormat::Dds } else { image::ImageFormat::Tga };
            let mask = image::load_from_memory_with_format(&bytes, format).ok()?.into_rgba8();
            Some(ww3d_gpu::mips::create_rgba8_texture_with_mips(
                device, queue, &path, wgpu::TextureFormat::Rgba8Unorm,
                mask.width(), mask.height(), &mask,
            ))
        });
        let layout = &self.texture_layout;
        let sampler = &self.sampler;
        let binding = if let Some(texture) = texture {
            Self::bind_texture(device, layout, sampler, &texture)
        } else {
            self.missing_texture
                .get_or_insert_with(|| {
                    // MissingTexture::_Init fills every texel with ARGB 0x7FFF00FF.
                    // One texel gives the same sample with the projected clamp sampler.
                    let texture = ww3d_gpu::mips::create_rgba8_texture_with_mips(
                        device,
                        queue,
                        "WW3D missing projected texture",
                        wgpu::TextureFormat::Rgba8Unorm,
                        1,
                        1,
                        &[255, 0, 255, 127],
                    );
                    Self::bind_texture(device, layout, sampler, &texture)
                })
                .clone()
        };
        self.textures.insert(texture_name.to_owned(), binding);
    }

    fn bind_texture(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        texture: &wgpu::Texture,
    ) -> BindGroup {
        let view = texture.create_view(&Default::default());
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Projected shadow texture"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }


}

impl TerrainVisualImpl {
    /// Admit this frame’s source descriptors with a borrowed mounted-content
    /// reader. The pending slice stays owned by the terrain pass.
    pub fn stage_projected_unit_shadows(
        &mut self,
        mut inputs: Vec<ProjectedUnitShadow>,
        mut read: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> &[ProjectedUnitShadow] {
        let (Some(device), Some(queue), Some(camera_layout)) = (
            self.gpu.device.as_ref(),
            self.gpu.queue.as_ref(),
            self.gpu.terrain_camera_bind_group_layout.as_ref(),
        ) else {
            return &[];
        };
        if inputs.is_empty() {
            if let Some(gpu) = self.overlays.projected_shadow_gpu.as_mut() {
                gpu.footprints.walkers.clear();
                gpu.pending_inputs = None;
                if !gpu.inputs.is_empty() {
                    gpu.inputs.clear();
                    gpu.geometry_draw_window = None;
                    gpu.mesh_cache.invalidate();
                    gpu.batches.clear();
                }
            }
            return &[];
        }
        let gpu = self
            .overlays.projected_shadow_gpu
            .get_or_insert_with(|| ProjectedShadowGpu::new(device, camera_layout,
                self.overlays.ground_memory_gpu.layout.as_deref().expect("terrain pipeline initializes ground layout")));
        inputs.retain_mut(|shadow| {
            if shadow.texture_name.is_empty() {
                return false;
            }
            shadow.texture_name.make_ascii_lowercase();
            gpu.admit_texture(device, queue, &shadow.texture_name, &mut read);
            true
        });
        gpu.pending_inputs.insert(inputs)
    }

    #[cfg(test)]
    fn admit_projected_unit_shadows(
        &mut self,
        inputs: Vec<ProjectedUnitShadow>,
        read: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> HashSet<u32> {
        self.stage_projected_unit_shadows(inputs, read).iter().map(|s| s.object_id).collect()
    }

    fn request_projected_tree_decal_texture(&mut self) {
        self.vegetation.tree_decal_texture_requested = self
            .overlays.projected_shadow_gpu
            .as_ref()
            .is_none_or(|gpu| !gpu.tree_decals.ready);
    }

    /// Realize the shared decal requested during the completed dirty mesh
    /// build for the next draw, retaining WW3D's texture on an asset miss.
    pub fn prepare_projected_tree_decal_texture(
        &mut self,
        mut read: impl FnMut(&str) -> Option<Vec<u8>>,
    ) {
        if !std::mem::take(&mut self.vegetation.tree_decal_texture_requested) {
            return;
        }
        let (Some(device), Some(queue), Some(camera_layout)) = (
            self.gpu.device.as_ref(),
            self.gpu.queue.as_ref(),
            self.gpu.terrain_camera_bind_group_layout.as_ref(),
        ) else {
            return;
        };
        let gpu = self
            .overlays.projected_shadow_gpu
            .get_or_insert_with(|| ProjectedShadowGpu::new(device, camera_layout,
                self.overlays.ground_memory_gpu.layout.as_deref().expect("terrain pipeline initializes ground layout")));
        gpu.admit_texture(device, queue, TREE_DECAL_TEXTURE, &mut read);
        gpu.tree_decals.ready = true;
    }

    /// C++ W3DTreeBuffer.cpp:1565–1584 uses the visibility established by
    /// cull, then queues the decal before any push, topple or sink changes.
    /// The receiver is already shrouded; queueDecal has no extra shroud test.
    pub fn observe_projected_tree_decals(&mut self, enabled: bool) {
        let Some(decals) = self.overlays.projected_shadow_gpu.as_mut().map(|gpu| &mut gpu.tree_decals)
        else {
            return;
        };
        // Interpolated displays reuse the last complete shadow geometry.
        if enabled && !self.vegetation.tree_buffer.stand.available() { return; }
        let active = enabled && decals.ready;
        if active {
            let (source, revision) = self.vegetation.tree_buffer.caster_stamp();
            if let Some((previous, pose)) = &decals.observed
                && std::sync::Arc::ptr_eq(previous, source)
                && *pose == revision
            {
                return;
            }
            decals.observed = Some((source.clone(), revision));
        } else {
            decals.observed = None;
        }
        let mut count = 0;
        // Map makers stack trees on one spot. Their shadow falls there once.
        let mut shaded = HashSet::new();
        if active {
            for caster in self.vegetation.tree_buffer.posed_decal_casters() {
                let spot = (caster.0.position.truncate() / 6.).round().as_ivec2();
                if !shaded.insert(spot) { continue; }
                match decals.casters.get_mut(count) {
                    Some(previous) if *previous == caster => {}
                    Some(previous) => {
                        *previous = caster;
                        decals.geometry_draw_window = None;
                    }
                    None => {
                        decals.casters.push(caster);
                        decals.geometry_draw_window = None;
                    }
                }
                count += 1;
            }
        }
        if decals.casters.len() != count {
            decals.casters.truncate(count);
            decals.geometry_draw_window = None;
        }
    }

    pub fn has_projected_unit_shadow_inputs(&self) -> bool {
        self.overlays.projected_shadow_gpu
            .as_ref()
            .is_some_and(|gpu| !gpu.pending_inputs.as_ref().unwrap_or(&gpu.inputs).is_empty())
    }

    pub fn resolve_posed_shadow_casters(
        &mut self,
        mut resolve: impl FnMut(&mut ProjectedUnitShadow, bool) -> Option<(Mat4, Vec2, Option<[Vec3; 4]>)>,
    ) {
        if let Some(gpu) = self.overlays.projected_shadow_gpu.as_mut() {
            let pending = gpu.pending_inputs.is_some();
            let inputs = gpu.pending_inputs.as_mut().unwrap_or(&mut gpu.inputs);
            let mut changed = false;
            inputs.retain_mut(|shadow| {
                let infantry = shadow.infantry_height.is_some()
                    || gpu.infantry_masks.contains(&shadow.texture_name);
                let opacity = shadow.opacity;
                let Some((transform, size, contacts)) = resolve(shadow, infantry) else {
                    changed = true;
                    return false;
                };
                let joints = contacts.filter(|_| infantry).or_else(|| {
                    shadow
                        .infantry_height
                        .map(|height| rigid_infantry_pose(transform, height))
                });
                if joints.is_none() && shadow.contact_only {
                    changed = true;
                    return false;
                }
                if shadow.transform != transform || shadow.size != size || shadow.joints != joints || opacity != shadow.opacity {
                    shadow.joints = joints;
                    shadow.transform = transform;
                    shadow.size = size;
                    changed = true;
                }
                true
            });
            if changed && !pending {
                gpu.geometry_draw_window = None;
            }
        }
    }

    fn invalidate_projected_unit_shadow_meshes(&mut self) {
        if let Some(gpu) = self.overlays.projected_shadow_gpu.as_mut() {
            gpu.geometry_draw_window = None;
            gpu.mesh_cache.invalidate();
            gpu.tree_decals.geometry_draw_window = None;
            gpu.tree_decals.mesh_cache.invalidate();
        }
    }

    /// Rebuild receiver geometry after changed casters or terrain.
    /// Return the total bytes queued for geometry and poses.
    fn update_projected_unit_shadow_meshes(&mut self) -> usize {
        let (Some(gpu), Some(map), Some(device), Some(queue)) = (
            self.overlays.projected_shadow_gpu.as_mut(),
            self.sources.height_map.as_ref(),
            self.gpu.device.as_ref(),
            self.gpu.queue.as_ref(),
        ) else {
            return 0;
        };
        if let Some(inputs) = gpu.pending_inputs.take()
            && inputs != gpu.inputs
        {
            gpu.inputs = inputs;
            gpu.geometry_draw_window = None;
        }
        if gpu.footprints.advance(self.clock.time) {
            gpu.geometry_draw_window = None;
        }
        let draw_window = shadow_receiver_bounds(map);
        let slope = Some(shadow_slope(self.lighting.sun_direction));
        if gpu.geometry_draw_window == Some(draw_window) && gpu.sun_slope == slope {
            return 0;
        }
        gpu.geometry_draw_window = Some(draw_window);
        gpu.sun_slope = slope;
        gpu.poses.begin();
        gpu.mesh_cache.begin(&mut gpu.vertices, &mut gpu.indices);
        gpu.batches.clear();
        let ground = TerrainReceiverHeight {
            map,
            classes: &self.sources.source_tile_classes,
            surfaces: &self.sources.source_surfaces,
        };
        for shadow in &gpu.inputs {
            // Retained snapshots may hide a caster before the next full
            // collection. Keep its descriptor for reappearance, but do not
            // reveal movement or bridge its footprint trail through fog.
            if shadow.opacity <= 0. { continue; }
            let before = gpu.indices.len() as u32;
            let start = gpu.vertices.len();
            let mut projection = shadow.projection();
            let points = shadow.joints.as_ref();
            let contacts = points.map_or([[0.; 4]; 4], |points| {
                let sunlight = slope.map(|slope| {
                    let anchor = shadow.transform.w_axis;
                    let ground = shadow
                        .layer_height
                        .unwrap_or_else(|| map.get_height_at(anchor.x, anchor.z));
                    (slope, ground)
                });
                posed_contact_grid(&mut projection, *points, sunlight)
            });
            gpu.mesh_cache.append(
                &ground,
                draw_window,
                (shadow.object_id, shadow.module_index),
                projection,
                &mut gpu.vertices,
                &mut gpu.indices,
            );
            // Pose changes inside the same terrain cells still need fresh joints.
            gpu.poses.assign(
                &mut gpu.vertices[start..],
                contacts,
                shadow.opacity.clamp(0., 1.),
            );
            let key = (shadow.object_id, shadow.module_index);
            if !shadow.contact_only && shadow.layer_height.is_none()
                && contacts[1][3] < 0.25 && let Some(joints) = points
            {
                let center = shadow.transform.w_axis;
                let trail = gpu.footprints.walkers.entry(key).or_default();
                trail.seen = true;
                if let Some(mark) = trail.observe(Vec2::new(center.x, center.z), [joints[0], joints[1]], self.clock.time)
                    && (mark.foot.y - map.get_height_at(mark.foot.x, mark.foot.z)).abs() < 2.24
                {
                    gpu.footprints.deposit(mark);
                }
            }
            let after = gpu.indices.len() as u32;
            if before == after {
                continue;
            }
            if let Some((texture, range)) = gpu.batches.last_mut()
                && texture == &shadow.texture_name
            {
                range.end = after;
            } else {
                gpu.batches
                    .push((shadow.texture_name.clone(), before..after));
            }
        }
        gpu.footprints
            .walkers
            .retain(|_, trail| std::mem::take(&mut trail.seen));
        // Procedural soles share the resident infantry binding, even after
        // the last caster leaves. No extra texture load or per-actor draw.
        if !gpu.footprints.marks.is_empty() && let Some(name) = gpu.infantry_masks.iter().min() {
            let before = gpu.indices.len() as u32;
            for &Footprint { foot, direction: dir, born } in &gpu.footprints.marks {
                let step = DecalProjection {
                    transform: Mat4::from_translation(foot),
                    size: Vec2::splat(2.8),
                    offset: Vec2::ZERO,
                    layer_height: None,
                };
                let Some(grid) = project_decal_grid(map, draw_window.0, draw_window.1, step) else { continue };
                let first = gpu.vertices.len();
                append_decal_grid(&ground, &grid, &mut gpu.vertices, &mut gpu.indices);
                let surface = ground.impact_surface(foot.x, foot.z);
                let mut pose = [[0.; 4]; 4];
                pose[0] = [dir.x, dir.y, born, -1.0];
                pose[1][0] = surface as u32 as f32;
                gpu.poses.assign(&mut gpu.vertices[first..], pose, 1.);
            }
            let after = gpu.indices.len() as u32;
            if before != after {
                gpu.batches.push((name.clone(), before..after));
            }
        }
        gpu.mesh_cache.finish();
        if gpu.indices.is_empty() {
            gpu.poses.rows.clear();
            return 0;
        }
        let limit = device.limits().max_buffer_size;
        let Some(pose_bytes) = gpu.poses.upload(device, queue, &gpu.pose_layout) else {
            gpu.batches.clear();
            gpu.mesh_cache.invalidate();
            gpu.vertices.clear();
            gpu.indices.clear();
            return 0;
        };
        let vertices = cast_slice(&gpu.vertices);
        let indices = cast_slice(&gpu.indices);
        if vertices.len() as u64 > limit || indices.len() as u64 > limit {
            gpu.batches.clear();
            gpu.mesh_cache.invalidate();
            gpu.vertices.clear();
            gpu.indices.clear();
            return 0;
        }
        let vertices_written = upload_geometry(
            device, queue, &mut gpu.vertex_buffer, wgpu::BufferUsages::VERTEX,
            cast_slice(&gpu.mesh_cache.previous_vertices), vertices, limit,
        );
        let indices_written = upload_geometry(
            device, queue, &mut gpu.index_buffer, wgpu::BufferUsages::INDEX,
            cast_slice(&gpu.mesh_cache.previous_indices), indices, limit,
        );
        pose_bytes + vertices_written + indices_written
    }

    fn update_projected_tree_decal_mesh(&mut self) -> usize {
        let (Some(gpu), Some(map), Some(device), Some(queue)) = (
            self.overlays.projected_shadow_gpu.as_mut(),
            self.sources.height_map.as_ref(),
            self.gpu.device.as_ref(),
            self.gpu.queue.as_ref(),
        ) else {
            return 0;
        };
        let tree = &mut gpu.tree_decals;
        let window = shadow_receiver_bounds(map);
        let slope = Some(shadow_slope(self.lighting.sun_direction));
        if tree.geometry_draw_window == Some(window) && tree.sun_slope == slope {
            return 0;
        }
        tree.sun_slope = slope;
        tree.geometry_draw_window = Some(window);
        tree.poses.begin();
        tree.mesh_cache.begin(&mut tree.vertices, &mut tree.indices);
        if tree.casters.is_empty() {
            tree.mesh_cache.invalidate();
            tree.poses.rows.clear();
            return 0;
        }
        let ground = TerrainReceiverHeight { map, classes: &self.sources.source_tile_classes, surfaces: &self.sources.source_surfaces };
        for &(caster, up) in &tree.casters {
            let mut projection = caster.projection();
            let mut profile = [0.; 4];
            if let Some(slope) = slope {
                // Project the tilted trunk, then add only the remaining
                // vertical separation from the receiver along the sun.
                let projected = up.truncate() + slope * up.z.max(0.);
                let axis = projected.try_normalize().unwrap_or(Vec2::X);
                let height = caster.height.max(1.);
                let reach = height * projected.length();
                let width = (projection.size.x * 0.72).clamp(height * 0.45, height);
                projection.transform.x_axis = Vec3::new(axis.x, 0., axis.y).extend(0.);
                projection.size = Vec2::new(reach + width, width);
                projection.offset.x = reach * 0.5;
                // Reuse the flat contact attribute. -1 denotes a footprint.
                profile = [reach, width, caster.drawable_id as f32 % 97., -2.];
            }
            let start = tree.vertices.len();
            tree.mesh_cache.append(
                &ground,
                window,
                (caster.drawable_id, None),
                projection,
                &mut tree.vertices,
                &mut tree.indices,
            );
            let mut pose = [[0.; 4]; 4];
            pose[0] = profile;
            tree.poses.assign(&mut tree.vertices[start..], pose, 1.);
        }
        tree.mesh_cache.finish();
        if tree.indices.is_empty() {
            tree.poses.rows.clear();
            return 0;
        }
        let limit = device.limits().max_buffer_size;
        let Some(pose_bytes) = tree.poses.upload(device, queue, &gpu.pose_layout) else {
            tree.indices.clear();
            tree.mesh_cache.invalidate();
            tree.vertices.clear();
            return 0;
        };
        let vertices = cast_slice(&tree.vertices);
        let indices = cast_slice(&tree.indices);
        if vertices.len() as u64 > limit || indices.len() as u64 > limit {
            tree.indices.clear();
            tree.mesh_cache.invalidate();
            tree.vertices.clear();
            return 0;
        }
        let vertices_written = upload_geometry(
            device, queue, &mut tree.vertex_buffer, wgpu::BufferUsages::VERTEX,
            cast_slice(&tree.mesh_cache.previous_vertices), vertices, limit,
        );
        let indices_written = upload_geometry(
            device, queue, &mut tree.index_buffer, wgpu::BufferUsages::INDEX,
            cast_slice(&tree.mesh_cache.previous_indices), indices, limit,
        );
        pose_bytes + vertices_written + indices_written
    }

    fn has_projected_tree_decals(&self) -> bool {
        self.overlays.projected_shadow_gpu
            .as_ref()
            .is_some_and(|gpu| !gpu.tree_decals.indices.is_empty())
    }

    fn record_projected_tree_decals(&self, pass: &mut RenderPass<'_>) {
        let (Some(gpu), Some(camera)) = (
            self.overlays.projected_shadow_gpu.as_ref(),
            self.gpu.terrain_camera_bind_group.as_ref(),
        ) else {
            return;
        };
        let tree = &gpu.tree_decals;
        let (Some(vertices), Some(indices), Some(texture)) = (
            tree.vertex_buffer.as_ref(), tree.index_buffer.as_ref(), gpu.textures.get(TREE_DECAL_TEXTURE),
        ) else {
            return;
        };
        if tree.indices.is_empty() {
            return;
        }
        let Some(poses) = &tree.poses.binding else { return };
        let Some(memory) = self.ground_memory_binding() else { return };
        pass.set_bind_group(2, memory, &[]);
        pass.set_bind_group(3, poses, &[]);
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, texture, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..tree.indices.len() as u32, 0, 0..1);
    }

    /// C++ `DoShadows(false)`, after terrain and before opaque scene models.
    pub fn record_projected_unit_shadows(&self, pass: &mut RenderPass<'_>) {
        let (Some(gpu), Some(camera)) = (
            self.overlays.projected_shadow_gpu.as_ref(),
            self.gpu.terrain_camera_bind_group.as_ref(),
        ) else {
            return;
        };
        let (Some(vertices), Some(indices)) =
            (gpu.vertex_buffer.as_ref(), gpu.index_buffer.as_ref())
        else {
            return;
        };
        if !self.enabled || gpu.batches.is_empty() {
            return;
        }
        let Some(poses) = &gpu.poses.binding else { return };
        let Some(memory) = self.ground_memory_binding() else { return };
        pass.set_bind_group(2, memory, &[]);
        pass.set_bind_group(3, poses, &[]);
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        for (name, range) in &gpu.batches {
            if let Some(texture) = gpu.textures.get(name) {
                pass.set_bind_group(1, texture, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
    }
}

// Same Y-up light and grazing-angle limit for trees and moving bodies.
/// Horizontal displacement per unit of caster height.
pub fn shadow_slope(sun: Vec3) -> Vec2 {
    (Vec2::new(sun.x, sun.z) / sun.y.abs().max(0.01)).clamp_length_max(1.6)
}

// Rigid or missing skeletons follow the displayed root, including its
// rotation during a fall. Never reintroduce a disc on a model change.
fn rigid_infantry_pose(world: Mat4, height: f32) -> [Vec3; 4] {
    let base = world.w_axis.truncate();
    let up = world.y_axis.truncate().normalize_or_zero() * height;
    let stance = world.z_axis.truncate().normalize_or_zero() * (height * 0.12);
    [
        base - stance,
        base + stance,
        base + up * 0.48,
        base + up * 0.91,
    ]
}

/// Unlike the authored queueDecal texture, these bones are already in world
/// space. Fit the mesh to the same radii used by the fragment shader. The
/// fourth components carry leg width, prone blend, torso width and head width.
fn posed_contact_grid(
    projection: &mut DecalProjection,
    joints: [Vec3; 4],
    sunlight: Option<(Vec2, f32)>,
) -> ShadowPose {
    // Measure posture before projection. The sun must never make a standing
    // actor look prone or alter the trajectory of its deposited footprints.
    let spine = joints[3] - joints[2];
    let length = spine.length();
    let tilt = ((spine.y.abs() / length.max(0.001) - 0.22) / 0.56).clamp(0., 1.);
    let prone = 1. - tilt * tilt * (3. - 2. * tilt);
    let base = (projection.size.min_element() * 0.09).clamp(0.4, 3.);
    let leg = base + prone * ((base * 1.16).max(length * 0.18) - base);
    let body = (1.65 + 0.52 * prone) * leg;
    let skull = 1.37 * leg;
    let [left, right, hip, head] = joints.map(|point| {
        let Some((slope, ground)) = sunlight else { return point };
        let shift = slope * (point.y - ground).max(0.);
        point + Vec3::new(shift.x, 0., shift.y)
    });
    let spine = head - hip;
    let shoulder = hip + spine * 0.76;
    let crown = head + spine * 0.16;
    // Each capsule fades out by 3.25 radii. Include both ends of the widest
    // segment and the head extension even for a very small authored decal.
    let mut lo = Vec2::splat(f32::INFINITY);
    let mut hi = Vec2::splat(f32::NEG_INFINITY);
    for (joint, radius) in [(left, leg), (right, leg), (hip, body), (shoulder, body), (crown, skull)] {
        let center = Vec2::new(joint.x, joint.z);
        let margin = Vec2::splat(3.25 * radius);
        lo = lo.min(center - margin);
        hi = hi.max(center + margin);
    }
    let center = (lo + hi) * 0.5;
    projection.transform = Mat4::from_translation(Vec3::new(center.x, hip.y, center.y));
    projection.offset = Vec2::ZERO;
    projection.size = hi - lo;
    [
        left.extend(leg).to_array(),
        right.extend(prone).to_array(),
        hip.extend(body).to_array(),
        head.extend(skull).to_array(),
    ]
}

/// The native renderer draws whole visible chunks, including ones beyond the
/// legacy draw area during cinematic camera moves. Unit and tree casters have
/// already passed visibility checks. Restrict their small footprints only to
/// valid map samples so a moving draw-area edge cannot bisect a visible decal.
fn shadow_receiver_bounds(map: &HeightMap) -> ([i32; 2], [i32; 2]) {
    ([0, 0], [map.width as i32 - 1, map.height as i32 - 1])
}

/// Clip the C++ queueDecal footprint before sampling receiver heights or diagonals.
fn project_decal_grid(
    map: &HeightMap,
    draw_start: [i32; 2],
    draw_end: [i32; 2],
    shadow: DecalProjection,
) -> Option<ProjectedDecalGrid> {
    if !shadow.transform.is_finite()
        || !shadow.offset.is_finite()
        || !shadow.size.is_finite()
        || shadow.size.min_element() <= 0.0
        || map.scale <= 0.0
        || draw_start[0] >= draw_end[0]
        || draw_start[1] >= draw_end[1]
    {
        return None;
    }
    let x = Vec2::new(shadow.transform.x_axis.x, shadow.transform.x_axis.z).normalize_or_zero();
    let (u, v) = if x != Vec2::ZERO {
        (x, -x.perp())
    } else {
        let y = Vec2::new(shadow.transform.z_axis.x, shadow.transform.z_axis.z).normalize_or_zero();
        let v = if y == Vec2::ZERO { Vec2::NEG_Y } else { y };
        (v.perp(), v)
    };
    // C++ addShadow stores -offset * inverse_size on each axis. The
    // midpoint therefore moves along the projected axes by the authored offset.
    let center = Vec2::new(shadow.transform.w_axis.x, shadow.transform.w_axis.z)
        + u * shadow.offset.x
        + v * shadow.offset.y;
    let half = (u.abs() * shadow.size.x + v.abs() * shadow.size.y) * 0.5;
    let min = ((center - half) / map.scale).floor().as_ivec2();
    let max = ((center + half) / map.scale).ceil().as_ivec2();
    let clamp = |a: i32, b: i32, draw_start: i32, draw_end: i32| {
        let mut lo = a
            .saturating_add(map.border_size)
            .clamp(draw_start, draw_end);
        let mut hi = b
            .saturating_add(map.border_size)
            .clamp(draw_start, draw_end);
        let excess = (hi - lo + 1 - 104).max(0);
        lo += excess / 2;
        hi -= excess - excess / 2;
        (lo, hi)
    };
    let (x0, x1) = clamp(min.x, max.x, draw_start[0], draw_end[0]);
    let (z0, z1) = clamp(min.y, max.y, draw_start[1], draw_end[1]);
    if x0 == x1 || z0 == z1 {
        return None;
    }
    Some(ProjectedDecalGrid {
        caster_y: shadow.transform.w_axis.y,
        bounds: [x0, x1, z0, z1],
        center,
        u,
        v,
        size: shadow.size,
        layer_height: shadow.layer_height,
    })
}

fn append_decal_grid(
    ground: &TerrainReceiverHeight<'_>,
    grid: &ProjectedDecalGrid,
    vertices: &mut Vec<ProjectedShadowVertex>,
    indices: &mut Vec<u32>,
) {
    let [x0, x1, z0, z1] = grid.bounds;
    let map = ground.map;
    let base = vertices.len() as u32;
    for z in z0..=z1 {
        for x in x0..=x1 {
            let planar =
                Vec2::new((x - map.border_size) as f32, (z - map.border_size) as f32) * map.scale;
            let height = ground.clip_height_world(x, z);
            let y = grid.layer_height.map_or_else(
                || height + 0.01 * map.scale,
                |layer| height.max(layer + 1.5),
            );
            vertices.push(ProjectedShadowVertex {
                position: [planar.x, y, planar.y],
                uv: grid.uv_at(planar),
                relative_height: grid.relative_height(y),
                relief_scale: grid.relief_scale(),
                pose: 0,
                opacity: 1.0,
            });
        }
    }
    let stride = (x1 - x0 + 1) as u32;
    for z in z0..z1 {
        for x in x0..x1 {
            let i = base + (z - z0) as u32 * stride + (x - x0) as u32;
            let right = i + 1;
            let next = i + stride;
            if ground.flip_state(x, z) {
                indices.extend_from_slice(&[right, next, i, right, next + 1, next]);
            } else {
                indices.extend_from_slice(&[i, next + 1, next, i, right, next + 1]);
            }
        }
    }
}

#[cfg(test)]
fn append_projected_shadow(
    ground: &TerrainReceiverHeight<'_>,
    draw_start: [i32; 2],
    draw_end: [i32; 2],
    shadow: DecalProjection,
    vertices: &mut Vec<ProjectedShadowVertex>,
    indices: &mut Vec<u32>,
) {
    if let Some(grid) = project_decal_grid(ground.map, draw_start, draw_end, shadow) {
        append_decal_grid(ground, &grid, vertices, indices);
    }
}

#[cfg(test)]
mod projected_unit_shadow_tests {
    use super::*;

    #[test]
    fn projected_shadow_validates_with_and_without_clip_distances() {
        for clip in [false, true] {
            let module = naga::front::wgsl::parse_str(&projected_shadow_shader(clip)).unwrap();
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&module).unwrap();
        }
    }

    #[test]
    fn shadow_poses_rebind_cached_vertices_when_casters_change_order() {
        let mut poses = ShadowPoses::default();
        let mut vertices = [ProjectedShadowVertex {
            position: [0.; 3],
            uv: [0.; 2],
            relative_height: 0.,
            relief_scale: 0.,
            pose: 0,
            opacity: 1.,
        }; 12];
        let joints = [[1., 2., 3., 4.]; 4];
        poses.begin();
        poses.assign(&mut vertices, joints, 0.4);
        assert_eq!(poses.rows.len(), 2);
        for vertex in &vertices {
            assert_eq!(poses.rows[vertex.pose as usize], joints);
            assert_eq!(vertex.opacity, 0.4);
        }
        poses.begin();
        poses.assign(&mut vertices, [[0.; 4]; 4], 1.);
        assert_eq!(poses.rows.len(), 1);
        assert!(vertices.iter().all(|v| v.pose == 0 && v.opacity == 1.));
        assert_eq!(std::mem::offset_of!(ProjectedShadowVertex, relief_scale), 24);
        assert_eq!(std::mem::offset_of!(ProjectedShadowVertex, pose), 28);
        assert_eq!(std::mem::size_of::<ProjectedShadowVertex>(), 36);
    }

    #[test]
    fn footprints_require_motion_and_never_bridge_discontinuities() {
        let mut trail = FootTrail::default();
        let feet = [Vec3::Y, Vec3::ZERO];
        assert!(trail.observe(Vec2::ZERO, feet, 1.).is_none());
        assert!(trail.observe(Vec2::X * 2., feet, 1.).is_none());
        let step = trail.observe(Vec2::X * 2., feet, 1.1).unwrap();
        assert_eq!(step.foot, Vec3::ZERO);
        assert!(trail.observe(Vec2::X * 75., feet, 1.4).is_none());
        assert!(trail.observe(Vec2::X * 77., feet, 1.5).is_some());
        assert!(trail.observe(Vec2::X * 78., feet, 0.).is_none());
    }

    #[test]
    fn footprints_have_a_shared_budget_and_expire_without_new_contacts() {
        let mut prints = Footprints::default();
        for i in 0..160 {
            let born = i as f32 / 100.;
            prints.advance(born);
            prints.deposit(Footprint { foot: Vec3::ZERO, direction: Vec2::X, born });
        }
        assert_eq!(prints.marks.len(), 128);
        assert_eq!(prints.marks.front().unwrap().born, 0.32);
        assert!(!prints.advance(1.59));
        assert!(prints.advance(5.5));
        assert!(prints.marks.front().unwrap().born > 0.5);
        assert!(prints.advance(0.));
        assert!(prints.marks.is_empty());
    }

    #[test]
    fn rigid_caster_falls_with_its_root_and_keeps_the_same_receiver() {
        let world = Mat4::from_translation(Vec3::new(13., 2., 18.));
        let upright = rigid_infantry_pose(world, 10.);
        let fallen = rigid_infantry_pose(
            world * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2),
            10.,
        );
        assert_eq!(upright[0], fallen[0]);
        assert!(upright[3].y > 11.);
        assert!((fallen[3].y - 2.).abs() < 0.001);
        assert!(fallen[3].x < 4.);
    }

    #[test]
    fn sunlight_keeps_planted_feet_and_moves_each_joint_by_its_height() {
        let mut projection = DecalProjection {
            transform: Mat4::IDENTITY,
            size: Vec2::splat(10.),
            offset: Vec2::ZERO,
            layer_height: Some(20.),
        };
        let points = [
            Vec3::new(1., 20., 3.),
            Vec3::new(2., 21., 4.),
            Vec3::new(1., 24., 3.),
            Vec3::new(1., 28., 3.),
        ];
        let slope = shadow_slope(Vec3::new(1., -2., -1.));
        let pose = posed_contact_grid(&mut projection, points, Some((slope, 20.)));
        assert_eq!(&pose[0][..3], &[1., 20., 3.]);
        assert_eq!(&pose[3][..3], &[5., 28., -1.]);
        let airborne = posed_contact_grid(
            &mut projection,
            points.map(|p| p + Vec3::Y * 12.),
            Some((slope, 20.)),
        );
        assert_eq!(&airborne[0][..3], &[7., 32., -3.]);
        assert_eq!(airborne[1][3], pose[1][3]);
        assert!(shadow_slope(Vec3::X).length() <= 1.601);
    }

    #[test]
    fn prone_contacts_cover_the_entire_pose_without_an_authored_offset() {
        let mut decal = DecalProjection {
            transform: Mat4::IDENTITY,
            size: Vec2::splat(4.),
            offset: Vec2::new(12., -8.),
            layer_height: Some(3.),
        };
        let joints = [
            Vec3::new(12., 4., 18.),
            Vec3::new(12., 4., 22.),
            Vec3::new(20., 4., 20.),
            Vec3::new(30., 4., 20.),
        ];
        let contacts = posed_contact_grid(&mut decal, joints, None);
        assert_eq!(decal.offset, Vec2::ZERO);
        assert_eq!(decal.layer_height, Some(3.));
        assert_eq!(contacts[1][3], 1.);
        let center = decal.transform.w_axis;
        let half = decal.size * 0.5;
        assert!(center.x - half.x <= 12. - 3. * contacts[0][3]);
        assert!(center.x + half.x >= 31.6 + 3. * contacts[3][3]);
        assert!(half.y >= 3. * contacts[2][3]);
    }

    #[test]
    fn decal_cache_reuses_static_casters_and_preserves_order_and_clipping() {
        let map = HeightMap::new(64, 64, 255.0, 10.0);
        let ground = TerrainReceiverHeight { map: &map, classes: &[], surfaces: &[] };
        let shadow = |x, z| DecalProjection {
            transform: Mat4::from_translation(Vec3::new(x, 0.0, z)),
            size: Vec2::splat(40.0),
            offset: Vec2::ZERO,
            layer_height: None,
        };
        let first = ((4, None), shadow(72.0, 81.0));
        let second = ((12, Some(3)), shadow(133.0, 122.0));
        let moved = (first.0, shadow(74.0, 81.0));
        let mut cache = DecalMeshCache::default();
        let mut actual_vertices = Vec::new();
        let mut actual_indices = Vec::new();

        let mut compare = |casters: &[((u32, Option<u32>), DecalProjection)], window, builds| {
            cache.begin(&mut actual_vertices, &mut actual_indices);
            let mut expected_vertices = Vec::new();
            let mut expected_indices = Vec::new();
            let (start, end) = window;
            for &(id, projection) in casters {
                cache.append(&ground, window, id, projection, &mut actual_vertices, &mut actual_indices);
                append_projected_shadow(&ground, start, end, projection, &mut expected_vertices, &mut expected_indices);
            }
            cache.finish();
            assert_eq!(cache.tessellations, builds);
            assert_eq!(cache.meshes.len(), casters.len());
            assert_eq!(cast_slice::<_, u8>(&actual_vertices), cast_slice::<_, u8>(&expected_vertices));
            assert_eq!(actual_indices, expected_indices);
        };
        compare(&[first, second], ([0, 0], [30, 30]), 2);
        let mut airborne = first;
        airborne.1.transform.w_axis.y += 50.;
        compare(&[airborne, second], ([0, 0], [30, 30]), 2);
        compare(&[second, moved], ([0, 0], [30, 30]), 2);
        compare(&[second, moved], ([1, 0], [31, 30]), 2);
        compare(&[second, moved], ([7, 0], [31, 30]), 3);
        compare(&[second], ([7, 0], [31, 30]), 3);
    }

    #[test]
    fn projected_unit_shadow_uses_rotated_offsets_and_receiver_triangles() {
        let mut map = HeightMap::new(8, 8, 255.0, 10.0);
        map.border_size = 1;
        map.set_raw_height(3, 2, 80);
        use crate::terrain::textures::BlendTileInfo;
        map.blended_tiles = vec![
            BlendTileInfo::default(),
            BlendTileInfo {
                right_diagonal: 1,
                ..Default::default()
            },
        ];
        map.blend_tile_ndxes[2 * 8 + 2] = 1;
        let ground = TerrainReceiverHeight {
            map: &map,
            classes: &[],
            surfaces: &[],
        };
        let mut decal = ProjectedUnitShadow {
            contact_only: false,
            infantry_height: None,
            joints: None,
            opacity: 1.0,
            object_id: 1,
            module_index: None,
            transform: Mat4::from_cols_array_2d(&[
                [0.0, 0.0, -1.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [1.0, 0.0, 0.0, 0.0],
                [19.0, 123.0, 21.0, 1.0],
            ]),
            size: Vec2::new(14.0, 10.0),
            offset: Vec2::new(4.0, 6.0),
            texture_name: "ShadowI".into(),
            layer_height: None,
        };
        let (mut vertices, mut indices) = (Vec::new(), Vec::new());
        append_projected_shadow(&ground, [0, 0], [7, 7], decal.projection(), &mut vertices, &mut indices);
        assert_eq!(vertices.len(), 9);
        assert_eq!(&indices[..6], &[0, 4, 3, 0, 1, 4]);
        assert_eq!(&indices[6..12], &[2, 4, 1, 2, 5, 4]);
        assert!(vertices.iter().all(|v| v.relief_scale == 0.1));
        assert!((vertices[2].position[1] - 80.1).abs() < 0.0001);
        assert_eq!(
            (vertices[2].position[0], vertices[2].position[2]),
            (20.0, 10.0)
        );
        // Original queueDecal projects U=(0,-1), V=(-1,0) in XY and shifts
        // the midpoint from (19,21) to (13,17). V uses the negative reciprocal.
        for (vertex, expected_v) in vertices.iter().zip([-0.8, 0.2, 1.2]) {
            assert!((vertex.uv[0] - 1.0).abs() < 0.0001);
            assert!((vertex.uv[1] - expected_v).abs() < 0.0001);
        }

        decal.layer_height = Some(33.0);
        vertices.clear();
        indices.clear();
        append_projected_shadow(&ground, [0, 0], [7, 7], decal.projection(), &mut vertices, &mut indices);
        assert!((vertices[2].position[1] - 80.0).abs() < 0.0001);
        assert_eq!(vertices[1].position[1], 34.5);
        assert!(vertices.iter().all(|v| v.relief_scale == 0.));
    }
}
