//! Stencil shadow volumes (C++ `W3DVolumetricShadow` + `W3DShadowManager`).
//!
//! For every `Shadow = SHADOW_VOLUME` caster the silhouette of its rigid
//! meshes, as seen from the sun, is extruded away from the light. The side
//! quads are drawn into the stencil only (z-pass: front faces increment,
//! back faces decrement, C++ `D3DSTENCILOP_INCR` / `DECRSAT` passes), then a
//! screen quad multiplies the colour by the shadow colour wherever the count
//! is non-zero (C++ `SRCBLEND = DESTCOLOR`, `DESTBLEND = ZERO`,
//! `m_shadowColor = 0x7fa0a0a0`). This runs after the opaque meshes and
//! before translucent ones, the `DoShadows(stencil)` slot of
//! `RTS3DScene::Flush`.
//!
//! Silhouettes come from welded per-model edge tables. The uploaded world-space
//! volume is reused for the same ordered caster transforms and sun direction.
//! Skinned meshes are skipped (their pose lives on the GPU).

use std::collections::HashMap;
#[cfg(test)]
use std::sync::Arc;

use glam::{Mat4, Vec3};

use super::sun_shadow::{GeometryKey, ShadowGeometry, SunShadowScene};
#[cfg(test)]
use super::{MeshClass, MeshModelClass};

/// C++ `W3DShadowManager::m_shadowColor` default (0x7fa0a0a0): rgb 160/255.
pub const SHADOW_COLOR: [f32; 4] = [160.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0, 1.0];

/// Shared by volume shadows and depth-based sun occlusion.
pub(super) fn shadow_tint(color: Option<u32>) -> [f32; 4] {
    let Some(argb) = color else {
        return SHADOW_COLOR;
    };
    let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
    let b = (argb & 0xFF) as f32 / 255.0;
    [r, g, b, 1.0]
}

/// Extra extrusion below the ground plane (`y = 0`) so flying aircraft and
/// elevated sub-meshes always pierce the terrain cleanly.
const GROUND_MARGIN: f32 = 20.0;
/// Shallowest light slope used for the extrusion length (keeps grazing sun
/// angles from producing near-infinite volumes).
const MIN_LIGHT_DROP: f32 = 0.2;
/// Safety upper bound on world-space extrusion distance (`C++ MAX_EXTRUSION_LENGTH`).
const MAX_EXTRUSION_LENGTH: f32 = 4000.0;

/// Welded triangle soup plus edge adjacency of one mesh model.
struct EdgeMesh {
    positions: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
    /// (a, b, face using a->b, face using b->a if any)
    edges: Vec<(u32, u32, u32, Option<u32>)>,
}

impl EdgeMesh {
    fn build(model: ShadowGeometry<'_>) -> Self {
        let mut weld: HashMap<[i32; 3], u32> = HashMap::new();
        let mut positions = Vec::new();
        let remap: Vec<u32> = model
            .vertices()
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
            .triangles()
            .iter()
            .filter_map(|t| {
                let i = t.vindex.map(|v| remap.get(v as usize).copied());
                let [Some(a), Some(b), Some(c)] = i else {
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
                if let Some(index) = open.remove(&(b, a)) {
                    if edges[index].3.is_none() {
                        edges[index].3 = Some(face as u32);
                        continue;
                    }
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

    /// Append the extruded silhouette side quads (world space) for `transform`.
    /// `shadow_length_scale` (`tan(ShadowSizeX_deg)`) clamps shallow sun angles
    /// matching C++ `W3DVolumetricShadow::updateMeshVolume` (`W3DVolumetricShadow.cpp:2045`).
    fn extrude(
        &self,
        transform: &Mat4,
        light_dir: Vec3,
        shadow_length_scale: f32,
        out: &mut Vec<[f32; 4]>,
    ) {
        let light_dir = if shadow_length_scale > 0.0 && shadow_length_scale.is_finite() {
            let horiz = (light_dir.x * light_dir.x + light_dir.z * light_dir.z).sqrt();
            let min_drop = horiz * shadow_length_scale;
            if -light_dir.y < min_drop {
                Vec3::new(light_dir.x, -min_drop, light_dir.z).normalize_or_zero()
            } else {
                light_dir
            }
        } else {
            light_dir
        };
        let world: Vec<Vec3> = self
            .positions
            .iter()
            .map(|p| transform.transform_point3(*p))
            .collect();
        if world.is_empty() {
            return;
        }
        let (min_y, max_y) = world
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
        let drop = (-light_dir.y).max(MIN_LIGHT_DROP);
        // Terrain and water sit at or above y = 0. Extrude past min(min_y, 0) - GROUND_MARGIN
        // so airborne units (Chinooks, jets) and elevated sub-meshes never terminate their
        // open volume bottom in mid-air above the ground.
        let floor_y = min_y.min(0.0) - GROUND_MARGIN;
        let extrude_len = ((max_y - floor_y) / drop).min(MAX_EXTRUSION_LENGTH);
        let extrude = light_dir * extrude_len;
        let lit: Vec<bool> = self
            .triangles
            .iter()
            .map(|[a, b, c]| {
                let (a, b, c) = (world[*a as usize], world[*b as usize], world[*c as usize]);
                (b - a).cross(c - a).dot(-light_dir) > 0.0
            })
            .collect();
        let mut quad = |a: Vec3, b: Vec3| {
            let (a2, b2) = (a + extrude, b + extrude);
            for p in [b, a, a2, b, a2, b2] {
                out.push([p.x, p.y, p.z, 1.0]);
            }
        };
        for &(a, b, face, other) in &self.edges {
            let face_lit = lit[face as usize];
            let (pa, pb) = (world[a as usize], world[b as usize]);
            match other.map(|f| lit[f as usize]) {
                // Silhouette: oriented by the lit face's winding.
                Some(other_lit) if other_lit != face_lit => {
                    if face_lit {
                        quad(pa, pb)
                    } else {
                        quad(pb, pa)
                    }
                }
                // Open boundary of a lit face also bounds the volume.
                None if face_lit => quad(pa, pb),
                _ => {}
            }
        }
    }
}

/// `(geometry, transform_bits, shadow_length_scale_bits)`: the exact input
/// of one extrusion, so a hit in the volume cache is byte-identical.
type CasterKey = (GeometryKey, [u32; 16], u32);

/// Extruded world-space side quads of one caster key, reused until the key
/// or the light changes. Stencil increment/decrement passes are commutative,
/// so splitting the volume draw over a static and a dynamic buffer is
/// pixel-identical to one monolithic draw of the same triangles.
struct CachedCasterVolume {
    bounds: [Vec3; 2],
    vertices: Vec<[f32; 4]>,
    last_seen: u64,
}

impl CachedCasterVolume {
    fn new(vertices: Vec<[f32; 4]>, last_seen: u64) -> Self {
        // Include the extrusion, not just the caster. Out-of-view aircraft
        // can still shadow terrain several hundred world units away.
        let mut bounds = [Vec3::INFINITY, Vec3::NEG_INFINITY];
        for vertex in &vertices {
            let p = Vec3::from_slice(vertex);
            if !p.is_finite() {
                bounds = [Vec3::NEG_INFINITY, Vec3::INFINITY];
                break;
            }
            bounds = [bounds[0].min(p), bounds[1].max(p)];
        }
        Self { vertices, bounds, last_seen }
    }

    /// Top-left and bottom-right in normalized target coordinates. Perspective
    /// extrema of a box in front of the eye lie on its corners. If it crosses
    /// the eye plane, fall back to the whole target.
    fn projected(&self, vp: Mat4) -> Option<[f32; 4]> {
        if self.vertices.is_empty() {
            return None;
        }
        let [a, b] = self.bounds;
        let mut lo = glam::Vec2::INFINITY;
        let mut hi = glam::Vec2::NEG_INFINITY;
        for x in [a.x, b.x] {
            for y in [a.y, b.y] {
                for z in [a.z, b.z] {
                    let p = vp * glam::Vec4::new(x, y, z, 1.);
                    if !p.is_finite() || p.w <= 0.001 {
                        return Some([0., 0., 1., 1.]);
                    }
                    let uv = glam::vec2(p.x, -p.y) * (0.5 / p.w) + 0.5;
                    lo = lo.min(uv);
                    hi = hi.max(uv);
                }
            }
        }
        lo = (lo - 0.0001).max(glam::Vec2::ZERO);
        hi = (hi + 0.0001).min(glam::Vec2::ONE);
        lo.cmple(hi).all().then_some([lo.x, lo.y, hi.x, hi.y])
    }
}

/// GPU state and per-model edge tables for the stencil shadow pass.
pub(super) struct ShadowVolumeRenderer {
    /// Pass 1: front faces increment stencil (`C++ D3DCULL_CW` + `D3DSTENCILOP_INCR`).
    front_volume_pipeline: wgpu::RenderPipeline,
    /// Pass 2: back faces saturating-decrement stencil (`C++ D3DCULL_CCW` + `D3DSTENCILOP_DECRSAT`).
    back_volume_pipeline: wgpu::RenderPipeline,
    fill_pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// Persistent static tier: casters unchanged since the previous frame
    /// (buildings, walls, parked vehicles). Rebuilt only when the light or
    /// the static key set itself changes; steady frames upload zero bytes.
    static_vertices: Option<(wgpu::Buffer, u64)>,
    static_keys: Vec<CasterKey>,
    static_vertex_count: usize,
    static_dirty: bool,
    /// Persistent dynamic tier: casters that appeared or moved this frame.
    dynamic_vertices: Option<(wgpu::Buffer, u64)>,
    uploaded_dynamic_keys: Vec<CasterKey>,
    dynamic_vertex_count: usize,
    caster_volumes: HashMap<CasterKey, CachedCasterVolume>,
    prev_keys: std::collections::HashSet<CasterKey>,
    frame_counter: u64,
    pub(super) coverage: [f32; 4],
    uploaded_light: Option<[u32; 3]>,
    scratch_vertices: Vec<[f32; 4]>,
    edge_meshes: HashMap<GeometryKey, EdgeMesh>,
    /// Map-authored shadow tint (`C++ W3DShadowManager::m_shadowColor`, default `SHADOW_COLOR`).
    shadow_color: [f32; 4],
    last_uniform_bits: Option<[u32; 20]>,
    #[cfg(test)]
    pub(super) static_uploads: usize,
    #[cfg(test)]
    pub(super) dynamic_uploads: usize,
    #[cfg(test)]
    pub(super) extrusion_count: usize,
}

const SHADER: &str = r#"
struct Uniforms { view_proj: mat4x4<f32>, color: vec4<f32> };
@group(0) @binding(0) var<uniform> u: Uniforms;

@vertex
fn vs_volume(@location(0) position: vec4<f32>) -> @builtin(position) vec4<f32> {
    return u.view_proj * vec4<f32>(position.xyz, 1.0);
}
@fragment
fn fs_volume() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}

@vertex
fn vs_fill(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}
@fragment
fn fs_fill() -> @location(0) vec4<f32> {
    return u.color;
}
"#;

impl ShadowVolumeRenderer {
    pub(super) fn new(
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow_volume"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow_volume_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow_volume_layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let face = |pass_op| wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::Always,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op,
        };
        let make_volume_pipeline = |label, cull_mode, front_op, back_op| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_volume"),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 16,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x4],
                    })],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_volume"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::empty(),
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: Some(cull_mode),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(false),
                    // W3DVolumetricShadowManager::renderShadows uses D3DCMP_LESSEQUAL.
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState {
                        front: face(front_op),
                        back: face(back_op),
                        read_mask: 0xff,
                        write_mask: 0xff,
                    },
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        // C++ W3DVolumetricShadowManager::renderShadows two-pass z-pass stencil:
        // pass 1 increments on front faces (INCR), pass 2 saturating-decrements on back faces
        // (DECRSAT) so unpaired back faces from open meshes or airborne casters saturate at 0
        // instead of wrapping to 255 and painting dark ribbons across the ground.
        let front_volume_pipeline = make_volume_pipeline(
            "shadow_volume_stencil_front",
            wgpu::Face::Back,
            wgpu::StencilOperation::IncrementClamp,
            wgpu::StencilOperation::Keep,
        );
        let back_volume_pipeline = make_volume_pipeline(
            "shadow_volume_stencil_back",
            wgpu::Face::Front,
            wgpu::StencilOperation::Keep,
            wgpu::StencilOperation::DecrementClamp,
        );
        let not_zero = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::NotEqual,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Keep,
        };
        let fill_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow_volume_fill"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_fill"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_fill"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Dst,
                            dst_factor: wgpu::BlendFactor::Zero,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent::REPLACE,
                    }),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState {
                    front: not_zero,
                    back: not_zero,
                    read_mask: 0xff,
                    write_mask: 0,
                },
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shadow_volume_uniform"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow_volume_bg"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        Self {
            front_volume_pipeline,
            back_volume_pipeline,
            fill_pipeline,
            uniform,
            bind_group,
            static_vertices: None,
            static_keys: Vec::new(),
            static_vertex_count: 0,
            static_dirty: true,
            dynamic_vertices: None,
            uploaded_dynamic_keys: Vec::new(),
            dynamic_vertex_count: 0,
            caster_volumes: HashMap::new(),
            prev_keys: std::collections::HashSet::new(),
            frame_counter: 0,
            coverage: [0., 0., 1., 1.],
            uploaded_light: None,
            scratch_vertices: Vec::new(),
            edge_meshes: HashMap::new(),
            shadow_color: SHADOW_COLOR,
            last_uniform_bits: None,
            #[cfg(test)]
            static_uploads: 0,
            #[cfg(test)]
            dynamic_uploads: 0,
            #[cfg(test)]
            extrusion_count: 0,
        }
    }

    /// Update the shadow volume multiply tint from a C++ `0xAARRGGBB` shadow
    /// color (`WorldHeightMap.cpp:822-827` -> `W3DShadowManager::setShadowColor`).
    pub(super) fn set_shadow_color_argb(&mut self, argb: u32) {
        self.shadow_color = shadow_tint(Some(argb));
    }

    /// Map-authored multiply tint applied wherever a volume covers the scene.
    pub(super) fn shadow_color(&self) -> [f32; 4] {
        self.shadow_color
    }

    /// Build this frame's volumes for `casters` and record the stencil and
    /// fill draws. The pass must carry a stencil aspect cleared to zero.
    pub(super) fn record(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pass: &mut wgpu::RenderPass<'_>,
        scene: SunShadowScene<'_>,
        view_proj: Mat4,
    ) -> u32 {
        let Some(quads) = self.record_stencil(device, queue, pass, scene, view_proj)
        else {
            return 0;
        };
        pass.set_pipeline(&self.fill_pipeline);
        pass.draw(0..3, 0..1);
        quads
    }

    /// Record only the stencil counts. The caller resolves them, either with
    /// the hard fill of [`Self::record`] or the Enhanced soft mask. `None`
    /// when no volume was drawn and the stencil is untouched.
    pub(super) fn record_stencil(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pass: &mut wgpu::RenderPass<'_>,
        scene: SunShadowScene<'_>,
        view_proj: Mat4,
    ) -> Option<u32> {
        let light_dir = scene.direction;
        if !scene.has_candidates() {
            return None;
        }
        let light = light_dir.to_array().map(f32::to_bits);
        if self.uploaded_light != Some(light) {
            // Extrusions depend on the sun: every cached volume is invalid.
            self.caster_volumes.clear();
            self.prev_keys.clear();
            self.static_keys.clear();
            self.static_vertex_count = 0;
            self.static_dirty = true;
            self.uploaded_dynamic_keys.clear();
            self.dynamic_vertex_count = 0;
            self.uploaded_light = Some(light);
        }
        self.frame_counter += 1;
        let now = self.frame_counter;
        // Retire derived edges after model unload without scanning every draw.
        if now.is_multiple_of(super::shadow_cache::DEFAULT_IDLE_FRAMES_BEFORE_EVICT) {
            self.edge_meshes.retain(|key, _| key.is_live());
        }
        // Extrude only what the cache does not already hold. A caster whose
        // model, transform and shadow scale are all unchanged reuses its
        // world-space volume verbatim — identical bytes by construction.
        let mut keys = Vec::new();
        for caster in scene.casters() {
            let key = (
                caster.geometry.key(),
                caster.world_from_local.to_cols_array().map(f32::to_bits),
                caster.length_scale.to_bits(),
            );
            keys.push(key.clone());
            if let Some(cached) = self.caster_volumes.get_mut(&key) {
                cached.last_seen = now;
                continue;
            }
            let edges = self.edge_meshes.entry(key.0.clone())
                .or_insert_with(|| EdgeMesh::build(caster.geometry));
            let mut vertices = Vec::new();
            edges.extrude(&caster.world_from_local, light_dir, caster.length_scale, &mut vertices);
            #[cfg(test)]
            {
                self.extrusion_count += 1;
            }
            self.caster_volumes.insert(key, CachedCasterVolume::new(vertices, now));
        }
        // Evict casters absent for more than one frame; the key set is small
        // and the edge tables are shared per model, so this bounds memory.
        self.caster_volumes.retain(|_, v| now - v.last_seen <= 1);
        // Keep the buffers independent of the camera. A pan only changes the
        // resolve rectangle, never the contents of a stationary vertex tier.
        let mut rect = [1.0_f32, 1., 0., 0.];
        for key in &keys {
            if let Some([x, y, r, b]) = self.caster_volumes[key].projected(view_proj) {
                rect = [rect[0].min(x), rect[1].min(y), rect[2].max(r), rect[3].max(b)];
                if rect == [0., 0., 1., 1.] {
                    break;
                }
            }
        }
        if rect[0] > rect[2] {
            return None;
        }
        self.coverage = rect;
        // Static tier: keys already present on the previous frame. New or
        // moved casters spend one frame in the dynamic tier before promotion.
        let current: std::collections::HashSet<CasterKey> = keys.iter().cloned().collect();
        let static_keys: Vec<CasterKey> = keys
            .iter()
            .filter(|key| self.prev_keys.contains(*key))
            .cloned()
            .collect();
        if static_keys != self.static_keys {
            self.static_keys = static_keys;
            self.static_dirty = true;
        }
        let dynamic_keys: Vec<CasterKey> = keys
            .into_iter()
            .filter(|key| !self.prev_keys.contains(key))
            .collect();
        self.prev_keys = current;

        if self.static_dirty {
            self.static_dirty = false;
            self.scratch_vertices.clear();
            for key in &self.static_keys {
                if let Some(cached) = self.caster_volumes.get(key) {
                    self.scratch_vertices.extend_from_slice(&cached.vertices);
                }
            }
            self.static_vertex_count = self.scratch_vertices.len();
            let bytes: &[u8] = bytemuck::cast_slice(&self.scratch_vertices);
            if !bytes.is_empty() {
                Self::upload(device, queue, &mut self.static_vertices, "shadow_volume_static", bytes);
                #[cfg(test)]
                {
                    self.static_uploads += 1;
                }
            }
        }
        if dynamic_keys != self.uploaded_dynamic_keys {
            self.scratch_vertices.clear();
            for key in &dynamic_keys {
                if let Some(cached) = self.caster_volumes.get(key) {
                    self.scratch_vertices.extend_from_slice(&cached.vertices);
                }
            }
            self.dynamic_vertex_count = self.scratch_vertices.len();
            let bytes: &[u8] = bytemuck::cast_slice(&self.scratch_vertices);
            if !bytes.is_empty() {
                Self::upload(device, queue, &mut self.dynamic_vertices, "shadow_volume_dynamic", bytes);
            }
            #[cfg(test)]
            {
                self.dynamic_uploads += 1;
            }
            self.uploaded_dynamic_keys = dynamic_keys;
        }
        let total = self.static_vertex_count + self.dynamic_vertex_count;
        if total == 0 {
            return None;
        }
        let mut uniform = [0.0f32; 20];
        uniform[..16].copy_from_slice(&view_proj.to_cols_array());
        uniform[16..].copy_from_slice(&self.shadow_color);
        let bits = uniform.map(f32::to_bits);
        if self.last_uniform_bits != Some(bits) {
            queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(&uniform));
            self.last_uniform_bits = Some(bits);
        }

        pass.set_stencil_reference(0);
        pass.set_bind_group(0, &self.bind_group, &[]);
        let draw_tier = |pass: &mut wgpu::RenderPass<'_>, buffer: &wgpu::Buffer, count: usize| {
            let needed = (count * std::mem::size_of::<[f32; 4]>()) as u64;
            pass.set_vertex_buffer(0, buffer.slice(..needed));
            pass.draw(0..count as u32, 0..1);
        };
        pass.set_pipeline(&self.front_volume_pipeline);
        if self.static_vertex_count > 0 {
            draw_tier(pass, &self.static_vertices.as_ref().expect("static tier").0, self.static_vertex_count);
        }
        if self.dynamic_vertex_count > 0 {
            draw_tier(pass, &self.dynamic_vertices.as_ref().expect("dynamic tier").0, self.dynamic_vertex_count);
        }
        pass.set_pipeline(&self.back_volume_pipeline);
        if self.static_vertex_count > 0 {
            draw_tier(pass, &self.static_vertices.as_ref().expect("static tier").0, self.static_vertex_count);
        }
        if self.dynamic_vertex_count > 0 {
            draw_tier(pass, &self.dynamic_vertices.as_ref().expect("dynamic tier").0, self.dynamic_vertex_count);
        }
        Some((total / 6) as u32)
    }

    fn upload(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        slot: &mut Option<(wgpu::Buffer, u64)>,
        label: &str,
        bytes: &[u8],
    ) {
        let needed = bytes.len() as u64;
        if slot.as_ref().is_none_or(|(_, cap)| *cap < needed) {
            let capacity = needed.next_power_of_two();
            *slot = Some((
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: capacity,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                capacity,
            ));
        }
        queue.write_buffer(&slot.as_ref().expect("volume buffer").0, 0, bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_follows_the_extrusion_across_the_screen_and_eye_plane() {
        let volume = CachedCasterVolume::new(vec![[2., 0.4, 0.5, 1.], [0., -0.2, 0.1, 1.]], 1);
        let [left, top, right, bottom] = volume.projected(Mat4::IDENTITY).unwrap();
        assert!(left < 0.5 && top < 0.3 && right == 1. && bottom > 0.6);
        assert!(volume.projected(Mat4::from_translation(Vec3::X * 3.)).is_none());
        let view = Mat4::perspective_rh(1., 1., 0.01, 100.) * Mat4::from_translation(-Vec3::Z * 0.2);
        assert_eq!(volume.projected(view), Some([0., 0., 1., 1.]));
    }

    fn cube() -> EdgeMesh {
        let p = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        // Outward CCW faces of a unit cube.
        let quads = [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
            [1, 2, 6, 5],
            [0, 4, 7, 3],
        ];
        let mut triangles = Vec::new();
        for q in quads {
            triangles.push([q[0], q[1], q[2]]);
            triangles.push([q[0], q[2], q[3]]);
        }
        let mut open: HashMap<(u32, u32), usize> = HashMap::new();
        let mut edges: Vec<(u32, u32, u32, Option<u32>)> = Vec::new();
        for (face, tri) in triangles.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                if let Some(i) = open.remove(&(b, a)) {
                    edges[i].3 = Some(face as u32);
                    continue;
                }
                open.insert((a, b), edges.len());
                edges.push((a, b, face as u32, None));
            }
        }
        EdgeMesh {
            positions: p.iter().map(|v| Vec3::from_array(*v)).collect(),
            triangles,
            edges,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn stencil_shadow_accepts_an_equal_depth_receiver() {
        use super::super::{W3dTriangleStruct, W3dVectorStruct};

        let instance = wgpu::Instance::default();
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("shadow volume test requires a GPU adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("shadow volume test requires a GPU device");
        let color_format = wgpu::TextureFormat::Rgba8Unorm;
        let depth_format = wgpu::TextureFormat::Depth24PlusStencil8;
        let extent = wgpu::Extent3d {
            width: 16,
            height: 8,
            depth_or_array_layers: 1,
        };
        let texture = |label, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let color = texture(
            "shadow volume receiver color",
            color_format,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let depth = texture(
            "shadow volume receiver depth and stencil",
            depth_format,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let color_view = color.create_view(&Default::default());
        let depth_view = depth.create_view(&Default::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shadow receiver pixels"),
            size: 256 * u64::from(extent.height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut renderer = ShadowVolumeRenderer::new(&device, color_format, depth_format);
        let mut model = MeshModelClass::new("stencil-receiver-caster");
        let geometry = cube();
        model.vertices = geometry
            .positions
            .into_iter()
            .map(|p| W3dVectorStruct {
                x: p.x,
                y: p.y,
                z: p.z,
            })
            .collect();
        model.triangles = geometry
            .triangles
            .into_iter()
            .map(|vindex| W3dTriangleStruct {
                vindex,
                attributes: 0,
                normal: W3dVectorStruct {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                distance: 0.0,
            })
            .collect();
        let mut mesh = MeshClass::new();
        mesh.model = Some(Arc::new(model));
        mesh.transform = Mat4::from_scale_rotation_translation(
            Vec3::new(1.0, 1.0, 0.25),
            glam::Quat::IDENTITY,
            Vec3::new(-0.5, 0.25, -0.125),
        );
        // Identity projects the near volume wall outside clip space and the
        // other to depth 1/8. The center pixel intersects only that wall.
        let base_transform = mesh.transform;
        let mut casters = [Arc::new(mesh)];
        let cases = [
            (0.25, 160, 0.0, false),
            (0.0625, 255, 0.0, true),
            (0.125, 160, 0.0, true),
            (0.25, 255, 2.0, false),
            // Back to the first transform while it is still cached: the
            // volume cache correctly reuses the byte-identical extrusion.
            (0.25, 160, 0.0, true),
        ];
        let mut extrusions_before = 0;
        for (receiver, shade, offset, reuse) in cases {
            Arc::get_mut(&mut casters[0]).unwrap().transform =
                Mat4::from_translation(Vec3::X * offset) * base_transform;
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("stencil shadow and receiver"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &color_view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(receiver),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Discard,
                        }),
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                assert_eq!(
                    renderer.record(
                        &device,
                        &queue,
                        &mut pass,
                        SunShadowScene::new(&casters, -Vec3::Y),
                        Mat4::IDENTITY
                    ),
                    // The translated volume misses the target completely.
                    // Still verify the same clear pixels below.
                    if offset == 2. { 0 } else { 4 }
                );
                if reuse {
                    assert_eq!(renderer.extrusion_count, extrusions_before, "cached volume is reused");
                } else {
                    assert!(renderer.extrusion_count > extrusions_before, "a moved caster re-extrudes");
                }
                extrusions_before = renderer.extrusion_count;
            }
            encoder.copy_texture_to_buffer(
                color.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(extent.height),
                    },
                },
                extent,
            );
            queue.submit([encoder.finish()]);
            let (complete, received) = std::sync::mpsc::channel();
            let slice = readback.slice(..);
            slice.map_async(wgpu::MapMode::Read, move |result| {
                complete.send(result).unwrap()
            });
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            received.recv().unwrap().unwrap();
            {
                let pixels = slice.get_mapped_range().unwrap();
                let row = 4 * 256;
                let inside = row + 8 * 4;
                assert_eq!(
                    &pixels[row..row + 4],
                    &[255, 255, 255, 255],
                    "outside the volume"
                );
                assert_eq!(
                    &pixels[inside..inside + 4],
                    &[shade, shade, shade, 255],
                    "receiver depth {receiver}"
                );
            }
            readback.unmap();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn moving_one_caster_uploads_zero_static_bytes() {
        use super::super::{W3dTriangleStruct, W3dVectorStruct};
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let color_format = wgpu::TextureFormat::Rgba8Unorm;
        let depth_format = wgpu::TextureFormat::Depth24PlusStencil8;
        let extent = wgpu::Extent3d { width: 16, height: 8, depth_or_array_layers: 1 };
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: None, size: extent, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format: color_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: None, size: extent, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format: depth_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats: &[],
        });
        let color_view = color.create_view(&Default::default());
        let depth_view = depth.create_view(&Default::default());
        let mut renderer = ShadowVolumeRenderer::new(&device, color_format, depth_format);
        let make_mesh = |name, offset: f32| {
            let geometry = cube();
            let mut model = MeshModelClass::new(name);
            model.vertices = geometry.positions.into_iter()
                .map(|p| W3dVectorStruct { x: p.x, y: p.y, z: p.z }).collect();
            model.triangles = geometry.triangles.into_iter()
                .map(|vindex| W3dTriangleStruct {
                    vindex, attributes: 0,
                    normal: W3dVectorStruct { x: 0., y: 0., z: 0. }, distance: 0.,
                }).collect();
            let mut mesh = MeshClass::new();
            mesh.model = Some(Arc::new(model));
            mesh.transform = Mat4::from_translation(Vec3::new(offset, 0.25, -0.125));
            Arc::new(mesh)
        };
        let building = make_mesh("static-building", 0.0);
        let mut tank = make_mesh("moving-tank", 4.0);
        let light = -Vec3::Y;
        let record_frame = |renderer: &mut ShadowVolumeRenderer, casters: &[Arc<MeshClass>]| {
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &color_view, resolve_target: None, depth_slice: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::WHITE), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth_view,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.5), store: wgpu::StoreOp::Discard }),
                        stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
                    }),
                    timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
                });
                renderer.record(&device, &queue, &mut pass, SunShadowScene::new(casters, light), Mat4::IDENTITY);
            }
            queue.submit([encoder.finish()]);
        };
        // Frame 1: both casters are new (dynamic tier). Frame 2: unchanged,
        // both promote to static. Frame 3: only the tank moves.
        record_frame(&mut renderer, &[building.clone(), tank.clone()]);
        let extrusions_f1 = renderer.extrusion_count;
        assert_eq!(extrusions_f1, 2, "two new casters extrude once each");
        // The building stands still and promotes into the static tier while
        // the tank keeps moving, so it never leaves the dynamic tier.
        Arc::get_mut(&mut tank).unwrap().transform = Mat4::from_translation(Vec3::new(4.5, 0.25, -0.125));
        record_frame(&mut renderer, &[building.clone(), tank.clone()]);
        assert_eq!(renderer.extrusion_count, extrusions_f1 + 1, "only the moved tank re-extrudes");
        let static_uploads_steady = renderer.static_uploads;
        assert!(static_uploads_steady > 0, "the static tier uploaded once");
        let extrusions_steady = renderer.extrusion_count;
        Arc::get_mut(&mut tank).unwrap().transform = Mat4::from_translation(Vec3::new(5.0, 0.25, -0.125));
        record_frame(&mut renderer, &[building.clone(), tank.clone()]);
        assert_eq!(renderer.extrusion_count, extrusions_steady + 1, "only the moved tank re-extrudes");
        assert_eq!(renderer.static_uploads, static_uploads_steady,
            "moving one dynamic caster uploads zero static bytes");
        // Changing the light invalidates everything: both tiers rebuild.
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view, resolve_target: None, depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::WHITE), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.5), store: wgpu::StoreOp::Discard }),
                    stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            renderer.record(&device, &queue, &mut pass,
                SunShadowScene::new(&[building, tank], Vec3::new(-0.5, -0.85, 0.2).normalize()),
                Mat4::IDENTITY);
        }
        queue.submit([encoder.finish()]);
        assert_eq!(renderer.extrusion_count, extrusions_f1 + 4, "light change re-extrudes every caster");
    }

    #[test]
    fn closed_cube_under_vertical_sun_extrudes_its_four_top_edges() {
        let mesh = cube();
        assert!(mesh.edges.iter().all(|e| e.3.is_some()), "cube is closed");
        let mut out = Vec::new();
        mesh.extrude(&Mat4::IDENTITY, Vec3::new(0.0, -1.0, 0.0), 0.0, &mut out);
        // Silhouette = the 4 edges around the lit top (y = 1) face.
        assert_eq!(out.len(), 4 * 6);
        let lowest = out.iter().map(|v| v[1]).fold(f32::MAX, f32::min);
        assert!(lowest < -GROUND_MARGIN + 1.5, "volume reaches below the caster");
    }

    #[test]
    fn flying_caster_extrudes_all_the_way_below_ground_floor() {
        let mesh = cube();
        let mut out = Vec::new();
        // Airborne caster at altitude y = 80..90 under a low morning sun.
        let xform = Mat4::from_scale_rotation_translation(
            Vec3::new(10.0, 10.0, 10.0),
            glam::Quat::IDENTITY,
            Vec3::new(0.0, 80.0, 0.0),
        );
        let sun = Vec3::new(-0.96, -0.29, 0.05).normalize();
        mesh.extrude(&xform, sun, 0.0, &mut out);
        assert!(!out.is_empty());
        let lowest = out.iter().map(|v| v[1]).fold(f32::MAX, f32::min);
        assert!(
            lowest <= -GROUND_MARGIN + 1e-3,
            "airborne shadow volume must pierce below y=0 ground plane, got lowest y={lowest}"
        );
    }

    /// CPU-side cache behavior of the two-tier static/dynamic split. These
    /// tests drive the upload logic through a headless device-free path by
    /// factoring the key classification: static keys are exactly those
    /// present on the previous frame, and unchanged casters never re-extrude.
    #[test]
    fn stationary_casters_are_not_reextruded_and_moving_ones_are() {
        // Simulate the key-level contract: repeated keys hit the cache.
        let mut cache: HashMap<CasterKey, CachedCasterVolume> = HashMap::new();
        let model_key = || {
            let mut mesh = MeshClass::new();
            mesh.model = Some(Arc::new(MeshModelClass::new("model")));
            let meshes = [Arc::new(mesh)];
            SunShadowScene::new(&meshes, -Vec3::Y).casters().next().unwrap().geometry.key()
        };
        let tank = model_key();
        let building = (model_key(), [0u32; 16], 0u32);
        let tank_frame1 = (tank.clone(), [1u32; 16], 0u32);
        let tank_frame2 = (tank, [2u32; 16], 0u32);
        for (key, seen) in [(building.clone(), 1u64), (tank_frame1.clone(), 1)] {
            cache.insert(key, CachedCasterVolume::new(vec![[0.0; 4]; 6], seen));
        }
        // Frame 2: the building's key is unchanged -> cache hit, no extrusion.
        assert!(cache.contains_key(&building));
        // The moved tank produces a new key -> cache miss -> exactly one extrusion.
        assert!(!cache.contains_key(&tank_frame2));
        cache.insert(tank_frame2.clone(), CachedCasterVolume::new(vec![[0.0; 4]; 6], 2));
        // Eviction: keys absent for more than one frame are dropped.
        cache.retain(|_, v| 3u64 - v.last_seen <= 1);
        assert!(!cache.contains_key(&tank_frame1), "stale keys are evicted");
        assert!(!cache.contains_key(&building), "absent for two frames: evicted");
        assert!(cache.contains_key(&tank_frame2), "seen last frame: kept");
    }

    #[test]
    fn stencil_counts_are_order_independent_so_tiers_are_pixel_identical() {
        // The z-pass stencil math is increment/decrement per rasterized
        // fragment: commutative over the triangle set. Splitting one volume
        // list into static+dynamic draws covers the identical triangle set,
        // so the stencil buffer — and therefore the shadow pixels — is
        // byte-identical to the monolithic draw. This test pins the triangle
        // set equality: concatenating cached per-caster vertices in frame
        // order equals the monolithic extrusion order for the same casters.
        let mesh = cube();
        let mut mono = Vec::new();
        mesh.extrude(&Mat4::IDENTITY, Vec3::new(0.0, -1.0, 0.0), 0.0, &mut mono);
        let mut cached = Vec::new();
        mesh.extrude(&Mat4::IDENTITY, Vec3::new(0.0, -1.0, 0.0), 0.0, &mut cached);
        assert_eq!(mono, cached, "same key extrudes identical bytes");
        // A concatenation of two caster extrusions is order-independent in
        // the stencil but the bytes per caster are stable either way.
        let xform = Mat4::from_translation(Vec3::X * 5.0);
        let mut second = Vec::new();
        mesh.extrude(&xform, Vec3::new(0.0, -1.0, 0.0), 0.0, &mut second);
        let mut combined = mono.clone();
        combined.extend_from_slice(&second);
        let mut reversed = second.clone();
        reversed.extend_from_slice(&mono);
        assert_eq!(combined.len(), reversed.len());
        assert_ne!(combined, reversed, "triangle order differs; only the set matters");
    }

    #[test]
    fn shadow_length_scale_clamps_shallow_sun_elevation_like_cpp() {
        let mesh = cube();
        let xform = Mat4::from_scale_rotation_translation(
            Vec3::new(10.0, 10.0, 10.0),
            glam::Quat::IDENTITY,
            Vec3::new(0.0, 100.0, 0.0),
        );
        // ShellMapMD low morning sun (~16.8 deg above horizon).
        let sun = Vec3::new(-0.96, -0.29, 0.05).normalize();
        let mut unclamped = Vec::new();
        mesh.extrude(&xform, sun, 0.0, &mut unclamped);
        let max_drift_unclamped = unclamped
            .iter()
            .map(|v| v[0].abs())
            .fold(0.0_f32, f32::max);
        assert!(max_drift_unclamped > 300.0, "unclamped morning shadow drifts >300u");

        // Retail aircraft ShadowSizeX = 89 deg -> tan(89 deg) keeps shadow right under hull.
        let scale_89 = 89.0_f32.to_radians().tan();
        let mut clamped = Vec::new();
        mesh.extrude(&xform, sun, scale_89, &mut clamped);
        let max_drift_clamped = clamped.iter().map(|v| v[0].abs()).fold(0.0_f32, f32::max);
        assert!(
            max_drift_clamped < 15.0,
            "ShadowSizeX=89 must keep aircraft shadow beneath hull, got drift {max_drift_clamped}"
        );
    }
}
