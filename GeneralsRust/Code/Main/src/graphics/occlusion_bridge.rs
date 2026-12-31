//! Behind-building player markers from accepted W3D scene geometry.
use crate::game_logic::{KindOf, ObjectId};
use crate::graphics::render_item::{RenderItem, RenderItemOwner};
use crate::graphics::render_pipeline::{RenderPass, RenderPipeline};
use crate::presentation_frame::{PresentationFrame, RenderableObject};
use game_engine::common::fast_hash::FxHashMap;
use glam::{Mat4, Vec2, Vec3};
use std::{
    collections::VecDeque,
    sync::{Arc, Weak},
};
use wgpu::util::DeviceExt;
use ww3d_renderer_3d::rendering::{
    mesh_system::MeshClass,
    wgpu_main_renderer::{FramePhase, WgpuMainRenderer},
    wgpu_renderer::wgpu_pipeline_manager::{
        OCCLUSION_BUILDING_BIT, OCCLUSION_UNIT_BIT, OcclusionMaskLayer,
    },
};

const OCCLUSION_MASK: u32 = OCCLUSION_BUILDING_BIT | OCCLUSION_UNIT_BIT;
const OCCLUDED_COLOR_ALPHA: f32 = 0.5;
const MAX_CACHED_OCCLUSION_COLORS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Edge {
    Hover,
    Selected,
}

impl Edge {
    fn for_unit(selected: bool, hovered: bool) -> Option<Self> {
        if selected { Some(Self::Selected) } else { hovered.then_some(Self::Hover) }
    }

    fn color(self) -> [f32; 4] {
        match self {
            Self::Hover => [1.0, 0.91, 0.63, 0.46],
            Self::Selected => [1.0, 0.80, 0.12, 0.94],
        }
    }

    fn selection_color(self, count: usize, high_contrast: bool) -> [f32; 4] {
        let mut color = self.color();
        if self == Self::Selected && !high_contrast {
            color[3] = match count {
                0..=8 => color[3],
                9..=24 => 0.80,
                25..=48 => 0.69,
                _ => 0.60,
            };
        }
        color
    }
}

#[test]
fn hover_edge_is_subtle_and_never_overrides_selection() {
    assert_eq!(Edge::for_unit(false, false), None);
    assert_eq!(Edge::for_unit(true, true), Some(Edge::Selected));
    let hover = Edge::for_unit(false, true).unwrap();
    assert!(hover.color()[3] < Edge::Selected.color()[3]);
}

#[test]
fn crowded_selection_edges_fade_without_overtaking_hover_or_changing_rgb() {
    let base = Edge::Selected.color();
    let alphas = [1, 8, 16, 32, 64]
        .map(|count| Edge::Selected.selection_color(count, false));
    for color in alphas {
        assert_eq!(color[..3], base[..3]);
        assert!(color[3] > Edge::Hover.color()[3]);
    }
    assert_eq!(alphas[0][3], base[3]);
    assert_eq!(alphas[1][3], base[3]);
    assert!(alphas.windows(2).all(|pair| pair[0][3] >= pair[1][3]));
    assert_eq!(alphas[2][3], 0.80);
    assert_eq!(alphas[3][3], 0.69);
    assert_eq!(alphas[4][3], 0.60);
    assert_eq!(Edge::Selected.selection_color(64, true), base);
    assert_eq!(Edge::Hover.selection_color(64, false), Edge::Hover.color());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Building,
    Unit { marker: Option<usize>, edge: Option<Edge> },
}

/// Conservative normalized screen coverage for the behind-building stencil.
/// A near-plane crossing or missing pose must keep the original GPU test.
#[derive(Clone, Copy)]
struct Coverage {
    min: Vec3,
    max: Vec3,
}

impl Coverage {
    const FULL: Self = Self {
        min: Vec3::NEG_INFINITY,
        max: Vec3::INFINITY,
    };
    const EMPTY: Self = Self {
        min: Vec3::INFINITY,
        max: Vec3::NEG_INFINITY,
    };

    fn include(&mut self, other: Self) {
        self.min = self.min.min(other.min);
        self.max = self.max.max(other.max);
    }

    fn reversed_depth(self) -> Self {
        Self {
            min: self.min.with_z(-self.max.z),
            max: self.max.with_z(-self.min.z),
        }
    }

    // The scene pass resets its scissor to the whole attachment on each
    // borrow. Map the same clip bounds into the actual tactical viewport.
    fn scissor(self, viewport: (Vec2, Vec2), size: (u32, u32), padding: f32) -> Option<[u32; 4]> {
        let screen = Vec2::new(size.0 as f32, size.1 as f32);
        let origin = viewport.0 * screen;
        let half = ((viewport.1 - viewport.0) * screen).max(Vec2::ONE) * 0.5;
        let lo = origin + (Vec2::ONE + Vec2::new(self.min.x, -self.max.y)) * half;
        let hi = origin + (Vec2::ONE + Vec2::new(self.max.x, -self.min.y)) * half;
        let lo = (lo - padding).floor().clamp(Vec2::ZERO, screen).as_uvec2();
        let hi = (hi + padding).ceil().clamp(Vec2::ZERO, screen).as_uvec2();
        (hi.x > lo.x && hi.y > lo.y).then(|| [lo.x, lo.y, hi.x - lo.x, hi.y - lo.y])
    }

    fn project(clip: Mat4, (center, half): (Vec3, Vec3), bones: &[Mat4]) -> Self {
        let mut lo = center - half;
        let mut hi = center + half;
        // Positive skin weights place each vertex inside the union's convex
        // hull. Enclose the whole palette once, then project one box.
        for bone in bones {
            let c = bone.transform_point3(center);
            let r = bone.x_axis.truncate().abs() * half.x
                + bone.y_axis.truncate().abs() * half.y
                + bone.z_axis.truncate().abs() * half.z;
            if !c.is_finite() || !r.is_finite() {
                return Self::FULL;
            }
            lo = lo.min(c - r);
            hi = hi.max(c + r);
        }
        let c = clip * ((hi + lo) * 0.5).extend(1.);
        let extent = (hi - lo) * 0.5;
        let r = clip.x_axis.abs() * extent.x
            + clip.y_axis.abs() * extent.y
            + clip.z_axis.abs() * extent.z;
        if !c.is_finite() || !r.is_finite() || c.w - r.w <= 0.001 {
            return Self::FULL;
        }
        // Bound the perspective divide independently on each axis. Include
        // guard space for raster rounding and CPU/GPU matrix evaluation.
        let near = (c.w - r.w).recip();
        let far = (c.w + r.w).recip();
        let min = (c - r).truncate().truncate();
        let max = (c + r).truncate().truncate();
        let pad = Vec2::splat(0.002);
        // Use the shared denominator of Z and W. Dividing independent
        // intervals loses nearly all depth precision in perspective views.
        // Bound |z/w - center_depth| over the entire box.
        let z = c.z / c.w;
        let dz = (clip.row(2) - z * clip.row(3)).truncate().abs().dot(extent) * near + 1e-5;
        if !z.is_finite() || !dz.is_finite() {
            return Self::FULL;
        }
        Self {
            min: ((min * near).min(min * far) - pad).extend(z - dz),
            max: ((max * near).max(max * far) + pad).extend(z + dz),
        }
    }
}

/// Fine occupancy and a conservative nearest depth per 8x8 block. A
/// positive answer only submits the mesh for the exact GPU stencil test.
struct DepthMask {
    rows: [u64; 64],
    nearest: [[f32; 8]; 8],
}

impl Default for DepthMask {
    fn default() -> Self {
        Self {
            rows: [0; 64],
            nearest: [[f32::INFINITY; 8]; 8],
        }
    }
}

impl DepthMask {
    fn tiles(rect: Coverage) -> (usize, usize, usize, usize, u64) {
        let tile = |v: f32| ((v + 1.) * 32.).clamp(0., 63.) as usize;
        let (l, r) = (tile(rect.min.x), tile(rect.max.x));
        (
            l,
            r,
            tile(rect.min.y),
            tile(rect.max.y),
            (u64::MAX << l) & (u64::MAX >> (63 - r)),
        )
    }

    fn add(&mut self, rect: Coverage) {
        let (l, r, bottom, top, columns) = Self::tiles(rect);
        for row in &mut self.rows[bottom..=top] {
            *row |= columns;
        }
        for row in &mut self.nearest[bottom / 8..=top / 8] {
            for depth in &mut row[l / 8..=r / 8] {
                *depth = depth.min(rect.min.z);
            }
        }
    }

    fn intersects(&self, rect: Coverage) -> bool {
        let (l, r, bottom, top, columns) = Self::tiles(rect);
        self.rows[bottom..=top].iter().any(|row| row & columns != 0)
            && self.nearest[bottom / 8..=top / 8]
                .iter()
                .any(|row| row[l / 8..=r / 8].iter().any(|&depth| depth <= rect.max.z))
    }
}

struct EdgeGroup {
    coverage: Coverage,
    meshes: Vec<Arc<MeshClass>>,
}

impl Default for EdgeGroup {
    fn default() -> Self {
        Self {
            coverage: Coverage::EMPTY,
            meshes: Vec::new(),
        }
    }
}

struct Unit {
    id: ObjectId,
    distance: f32,
    coverage: Coverage,
    color: [f32; 4],
    meshes: Vec<Arc<MeshClass>>,
}

pub(in crate::graphics) struct OcclusionFrame {
    roles: Arc<FxHashMap<ObjectId, Role>>,
    buildings: Vec<(Arc<MeshClass>, Coverage)>,
    units: Vec<Unit>,
    selection: EdgeGroup,
    selection_color: [f32; 4],
    hover: EdgeGroup,
    gpu: Arc<OcclusionOverlayPipeline>,
}

struct Marker {
    id: ObjectId,
    position: Vec3,
    color: [f32; 4],
}

// Only frozen membership and colors survive a draw. W3DScene::flagOccludedObjects
// uses the current camera, and the receiving meshes can change between ticks.
pub(super) struct OcclusionRoster {
    owner: Weak<PresentationFrame>,
    luminance: Option<u32>,
    outline_units: bool,
    hovered: Option<u32>,
    roles: Arc<FxHashMap<ObjectId, Role>>,
    markers: Vec<Marker>,
    selection_color: [f32; 4],
    active: bool,
}

impl OcclusionRoster {
    fn units(&self, camera: Vec3) -> Vec<Unit> {
        self.markers.iter().map(|marker| Unit {
            id: marker.id,
            distance: camera.distance_squared(marker.position),
            coverage: Coverage::EMPTY,
            color: marker.color,
            meshes: Vec::new(),
        }).collect()
    }
}

fn roster_for_draw<'a>(
    cache: &'a mut Option<OcclusionRoster>,
    frame: &Arc<PresentationFrame>,
    luminance: Option<f32>,
    outline_units: bool,
    hovered: Option<u32>,
) -> &'a OcclusionRoster {
    let hovered = hovered.filter(|_| outline_units);
    if cache.as_ref().is_some_and(|roster| {
        roster.owner.as_ptr() != Arc::as_ptr(frame)
            || roster.luminance != luminance.map(f32::to_bits)
            || roster.outline_units != outline_units
            || roster.hovered != hovered
    }) {
        *cache = None;
    }
    cache.get_or_insert_with(|| collect_roster(frame, luminance, outline_units, hovered))
}

fn collect_roster(
    frame: &Arc<PresentationFrame>,
    luminance: Option<f32>,
    outline_units: bool,
    hovered: Option<u32>,
) -> OcclusionRoster {
    let mut units = Vec::new();
    let mut roles = FxHashMap::default();
    let mut any_edge = false;
    let mut selected_count = 0;
    for object in frame.drawable_objects() {
        if object.destroyed {
            continue;
        }
        if object.is_structure {
            if luminance.is_some() {
                roles.insert(object.id, Role::Building);
            }
            continue;
        }
        let edge = Edge::for_unit(object.selected, hovered == Some(object.id.0))
            .filter(|_| outline_units
            && object.is_unit
            && !object.construction.sold
            && !object.stealth.masked
            && object.occupants.contained_by.is_none()
            && !object.vision.fow_visibility.fully_obscures_drawable()
            && !frame.local_viewer_hides_stealthed(object));
        selected_count += usize::from(edge == Some(Edge::Selected));
        let marker = luminance
            .filter(|_| is_potential_occludee(object, frame.frame.0))
            .map(|luminance| {
                let [r, g, b, _] = object.visual.team_color;
                // W3DScene.cpp scales HSV value, which scales each RGB component.
                let index = units.len();
                units.push(Marker {
                    id: object.id,
                    position: object.position,
                    color: [r * luminance, g * luminance, b * luminance, OCCLUDED_COLOR_ALPHA],
                });
                index
            });
        if edge.is_some() || marker.is_some() {
            any_edge |= edge.is_some();
            roles.insert(object.id, Role::Unit { marker, edge });
        }
    }
    OcclusionRoster {
        owner: Arc::downgrade(frame),
        luminance: luminance.map(f32::to_bits),
        outline_units,
        hovered,
        active: any_edge || (!units.is_empty() && units.len() != roles.len()),
        roles: Arc::new(roles),
        markers: units,
        selection_color: Edge::Selected.selection_color(selected_count, frame.scene.high_contrast),
    }
}

pub(crate) fn stage_occluded_player_color_pass(
    pipeline: &mut RenderPipeline,
    frame: Option<&Arc<PresentationFrame>>,
    camera: Vec3,
    luminance: Option<f32>,
    outline_units: bool,
    hovered: Option<u32>,
) {
    pipeline.forward_pass.pending_occlusion = None;
    let Some(frame) = frame.filter(|_| luminance.is_some() || outline_units) else {
        pipeline.occlusion_roster = None;
        return;
    };
    let roster = roster_for_draw(
        &mut pipeline.occlusion_roster, frame, luminance, outline_units, hovered,
    );
    if !roster.active {
        return;
    }
    let (device, color, depth) = {
        let engine = pipeline.forward_pass.renderer.engine.lock();
        (
            engine.device(),
            engine.color_format(),
            engine.depth_format(),
        )
    };
    let Some(depth) = depth.filter(wgpu::TextureFormat::has_stencil_aspect) else {
        return;
    };
    let gpu = OcclusionOverlayPipeline::get_or_create(
        &mut pipeline.occlusion_overlay_pipeline,
        device,
        color,
        depth,
    );
    pipeline.forward_pass.pending_occlusion = Some(OcclusionFrame {
        roles: Arc::clone(&roster.roles),
        buildings: Vec::new(),
        selection: EdgeGroup::default(),
        selection_color: roster.selection_color,
        hover: EdgeGroup::default(),
        units: roster.units(camera),
        gpu,
    });
}

fn is_potential_occludee(object: &RenderableObject, frame: u32) -> bool {
    object.vision.safe_occlusion_frame <= frame
        && [
            KindOf::Score,
            KindOf::ScoreCreate,
            KindOf::ScoreDestroy,
            KindOf::MpCountForVictory,
        ]
        .iter()
        .any(|kind| object.kind_of.contains(kind))
}

#[derive(Clone, Copy)]
pub(in crate::graphics) struct OcclusionRole(Role);

impl OcclusionRole {
    pub(in crate::graphics) fn accepts(self, mesh: &MeshClass) -> bool {
        mesh.is_not_hidden_at_all() && !mesh.is_disabled_by_debugger && !mesh.is_alpha()
    }
}

impl OcclusionFrame {
    pub(in crate::graphics) fn role(&self, item: &RenderItem) -> Option<OcclusionRole> {
        if item.render_pass != RenderPass::ForwardOpaque
            || !matches!(item.owner, RenderItemOwner::Object(_))
        {
            return None;
        }
        self.roles.get(&item.object_id).copied().map(OcclusionRole)
    }

    pub(in crate::graphics) fn push(
        &mut self, role: OcclusionRole, mesh: Arc<MeshClass>, view_proj: Mat4,
        bounds: Option<(Vec3, Vec3)>,
    ) {
        let coverage = || {
            let Some(bounds) = bounds else { return Coverage::FULL };
            let bones = if mesh.model.as_ref().is_some_and(|m| m.is_skinned()) {
                let Some(palette) = mesh.bone_palette_view() else { return Coverage::FULL };
                palette.matrices
            } else {
                &[][..]
            };
            Coverage::project(view_proj * mesh.transform, bounds, bones)
        };
        match role.0 {
            Role::Building => {
                let bounds = coverage();
                self.buildings.push((mesh, bounds));
            }
            Role::Unit { marker, edge } => {
                let bounds = coverage();
                if let Some(edge) = edge {
                    let group = match edge {
                        Edge::Selected => &mut self.selection,
                        Edge::Hover => &mut self.hover,
                    };
                    group.coverage.include(bounds);
                    group.meshes.push(Arc::clone(&mesh));
                }
                if let Some(index) = marker {
                    self.units[index].coverage.include(bounds);
                    self.units[index].meshes.push(mesh);
                }
            }
        }
    }

    pub(in crate::graphics) fn enqueue(
        mut self,
        renderer: &mut WgpuMainRenderer,
        color_bindings: &mut OcclusionColorBindGroupCache,
        viewport: (Vec2, Vec2),
    ) {
        let groups = [
            (Edge::Hover, std::mem::take(&mut self.hover)),
            (Edge::Selected, std::mem::take(&mut self.selection)),
        ];
        let pipeline = Arc::clone(&self.gpu);
        let selection_color = self.selection_color;
        self.enqueue_markers(renderer, color_bindings, viewport);
        for (edge, EdgeGroup { coverage, meshes }) in groups {
            if meshes.is_empty() {
                continue;
            }
            let gpu = Arc::clone(&pipeline);
            let color = if edge == Edge::Selected { selection_color } else { edge.color() };
            let tint = color_bindings.get_or_create(&gpu.device, &gpu.color_layout, color);
            let handle = renderer.renderer_handle();
            renderer.enqueue_frame_work(FramePhase::OccludedStencil, move |frame| {
                let mut renderer = handle.lock().map_err(|_| {
                    ww3d_renderer_3d::Error::InvalidOperation("mesh owner lock poisoned".into())
                })?;
                // The exterior stroke is displaced by at most 2.5 pixels.
                let Some(rect) = coverage.scissor(viewport, frame.size(), 4.) else {
                    return Ok(());
                };
                gpu.clear(frame.scene_pass(), rect);
                let result = renderer.render_selection_edge(frame, &meshes);
                if result.is_ok() {
                    gpu.fill(frame.scene_pass(), &tint.bind_group, rect);
                }
                gpu.clear(frame.scene_pass(), rect);
                result
            });
        }
    }

    fn enqueue_markers(
        mut self,
        renderer: &mut WgpuMainRenderer,
        color_bindings: &mut OcclusionColorBindGroupCache,
        viewport: (Vec2, Vec2),
    ) {
        if self.buildings.is_empty() || self.units.is_empty() {
            return;
        }
        let mut buildings = DepthMask::default();
        for &(_, bounds) in &self.buildings {
            buildings.add(bounds);
        }
        // W3DScene::flagOccludedObjects. Retain only meshes that can
        // overlap in screen space with a unit behind the structure. Repeat
        // in reverse Z to avoid replaying unrelated building geometry.
        let mut units = DepthMask::default();
        let mut targets = Coverage::EMPTY;
        self.units.retain(|unit| {
            if unit.meshes.is_empty() || !buildings.intersects(unit.coverage) {
                return false;
            }
            units.add(unit.coverage.reversed_depth());
            targets.include(unit.coverage);
            true
        });
        if self.units.is_empty() {
            return;
        }
        let mut walls = Coverage::EMPTY;
        self.buildings.retain(|&(_, bounds)| {
            if !units.intersects(bounds.reversed_depth()) {
                return false;
            }
            walls.include(bounds);
            true
        });
        let overlap = Coverage {
            min: walls.min.max(targets.min),
            max: walls.max.min(targets.max),
        };
        if overlap.min.x > overlap.max.x || overlap.min.y > overlap.max.y {
            return;
        }
        self.units
            .sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.id.0.cmp(&b.id.0)));
        let unit_color_bindings = self
            .units
            .chunk_by(|a, b| a.color == b.color)
            .map(|units| {
                color_bindings.get_or_create(
                    &self.gpu.device,
                    &self.gpu.color_layout,
                    units[0].color,
                )
            })
            .collect::<Vec<_>>();
        let handle = renderer.renderer_handle();
        renderer.enqueue_frame_work(FramePhase::OccludedStencil, move |frame| {
            let mut renderer = handle.lock().map_err(|_| {
                ww3d_renderer_3d::Error::InvalidOperation("mesh owner lock poisoned".into())
            })?;
            // The volume fill has already finished in the receiving scene
            // mesh flush. Reuse only these bits and keep the scene depth.
            let Some(rect) = overlap.scissor(viewport, frame.size(), 1.) else {
                return Ok(());
            };
            self.gpu.clear(frame.scene_pass(), rect);
            let result = (|| {
                renderer.render_occlusion_mask(
                    frame,
                    self.buildings.iter().map(|(mesh, _)| mesh),
                    OcclusionMaskLayer::Building,
                    rect,
                )?;
                // Consecutive units with the same color may mark their union
                // before a single fill. This avoids one full-screen draw and
                // uniform upload per unit when one player owns the visible army.
                for (index, units) in self.units.chunk_by(|a, b| a.color == b.color).enumerate() {
                    renderer.render_occlusion_mask(
                        frame,
                        units.iter().flat_map(|unit| &unit.meshes),
                        OcclusionMaskLayer::Unit,
                        rect,
                    )?;
                    self.gpu
                        .fill(frame.scene_pass(), &unit_color_bindings[index].bind_group, rect);
                }
                Ok(())
            })();
            self.gpu.clear(frame.scene_pass(), rect);
            result
        });
    }
}

const FILL_SHADER: &str = r"
@group(0) @binding(0) var<uniform> player_color: vec4<f32>;

@vertex
fn vs_fill(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = array(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4(p[i], 0.0, 1.0);
}

@fragment
fn fs_fill() -> @location(0) vec4<f32> { return player_color; }

@fragment
fn fs_clear() -> @location(0) vec4<f32> { return vec4(0.0); }
";

pub(in crate::graphics) struct OcclusionOverlayPipeline {
    device: Arc<wgpu::Device>,
    color_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    color_layout: Arc<wgpu::BindGroupLayout>,
    fill: wgpu::RenderPipeline,
    clear: wgpu::RenderPipeline,
}

impl OcclusionOverlayPipeline {
    fn get_or_create(
        cached: &mut Option<Arc<Self>>,
        device: Arc<wgpu::Device>,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Arc<Self> {
        if let Some(gpu) = cached
            && Arc::ptr_eq(&device, &gpu.device)
            && color_format == gpu.color_format
            && depth_format == gpu.depth_format
        {
            return Arc::clone(gpu);
        }
        let gpu = Arc::new(Self::new(device, color_format, depth_format));
        *cached = Some(Arc::clone(&gpu));
        gpu
    }

    fn new(
        device: Arc<wgpu::Device>,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("behind-building player color"),
            source: wgpu::ShaderSource::Wgsl(FILL_SHADER.into()),
        });
        let color_layout = Arc::new(device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("behind-building color layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(16),
                    },
                    count: None,
                }],
            },
        ));
        let make_pipeline = |with_color: bool| {
            let groups: [Option<&wgpu::BindGroupLayout>; 1] = [Some(color_layout.as_ref())];
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("behind-building stencil layout"),
                bind_group_layouts: if with_color { &groups } else { &[] },
                immediate_size: 0,
            });
            let face = wgpu::StencilFaceState {
                compare: if with_color {
                    wgpu::CompareFunction::Equal
                } else {
                    wgpu::CompareFunction::Always
                },
                pass_op: wgpu::StencilOperation::Zero,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(if with_color {
                    "behind-building color fill"
                } else {
                    "behind-building clear bits"
                }),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_fill"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(if with_color { "fs_fill" } else { "fs_clear" }),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend: with_color.then_some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::SrcAlpha,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::SrcAlpha,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: if with_color {
                            wgpu::ColorWrites::ALL
                        } else {
                            wgpu::ColorWrites::empty()
                        },
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState {
                        front: face,
                        back: face,
                        read_mask: OCCLUSION_MASK,
                        write_mask: OCCLUSION_MASK,
                    },
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let fill = make_pipeline(true);
        let clear = make_pipeline(false);
        Self {
            device,
            color_format,
            depth_format,
            color_layout,
            fill,
            clear,
        }
    }

    fn clear(&self, pass: &mut wgpu::RenderPass<'_>, [x, y, w, h]: [u32; 4]) {
        pass.set_scissor_rect(x, y, w, h);
        pass.set_pipeline(&self.clear);
        pass.draw(0..3, 0..1);
        pass.set_stencil_reference(0);
    }

    fn fill(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        group: &wgpu::BindGroup,
        [x, y, w, h]: [u32; 4],
    ) {
        pass.set_scissor_rect(x, y, w, h);
        pass.set_pipeline(&self.fill);
        pass.set_bind_group(0, group, &[]);
        pass.set_stencil_reference(OCCLUSION_MASK);
        pass.draw(0..3, 0..1);
    }
}

struct OcclusionColorBinding {
    _uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// Device-owned color bindings persist across frames without synchronization:
/// the ForwardPass owns this bounded cache and populates it before queuing the
/// frame callback.
#[derive(Default)]
pub(in crate::graphics) struct OcclusionColorBindGroupCache {
    device: Option<Arc<wgpu::Device>>,
    layout: Option<Arc<wgpu::BindGroupLayout>>,
    entries: VecDeque<([u32; 4], Arc<OcclusionColorBinding>)>,
    #[cfg(test)]
    creations: u64,
}

impl OcclusionColorBindGroupCache {
    fn get_or_create(
        &mut self,
        device: &Arc<wgpu::Device>,
        layout: &Arc<wgpu::BindGroupLayout>,
        color: [f32; 4],
    ) -> Arc<OcclusionColorBinding> {
        let device_changed = self
            .device
            .as_ref()
            .is_some_and(|cached| !Arc::ptr_eq(cached, device));
        let layout_changed = self
            .layout
            .as_ref()
            .is_some_and(|cached| !Arc::ptr_eq(cached, layout));
        if device_changed || layout_changed {
            self.entries.clear();
            self.device = Some(Arc::clone(device));
            self.layout = Some(Arc::clone(layout));
        } else {
            self.device.get_or_insert_with(|| Arc::clone(device));
            self.layout.get_or_insert_with(|| Arc::clone(layout));
        }

        let key = color.map(f32::to_bits);
        if let Some((_, binding)) = self.entries.iter().find(|(cached, _)| *cached == key) {
            return Arc::clone(binding);
        }

        if self.entries.len() == MAX_CACHED_OCCLUSION_COLORS {
            self.entries.pop_front();
        }
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("behind-building player color"),
            contents: bytemuck::bytes_of(&color),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("behind-building player color"),
            layout: layout.as_ref(),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let binding = Arc::new(OcclusionColorBinding {
            _uniform: uniform,
            bind_group,
        });
        self.entries.push_back((key, Arc::clone(&binding)));
        #[cfg(test)]
        {
            self.creations += 1;
        }
        binding
    }

    #[cfg(test)]
    fn creation_count(&self) -> u64 {
        self.creations
    }

    #[cfg(test)]
    fn entry_count(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
#[path = "occlusion_receiver_tests.rs"]
mod tests;

#[test]
fn marker_bounds_cover_blended_mirrored_poses_and_reject_separate_units() {
    let projection = Mat4::perspective_rh(1.0, 1.5, 0.1, 500.);
    let clip = projection * Mat4::from_translation(Vec3::new(-8., 0., -30.))
        * Mat4::from_rotation_y(0.7) * Mat4::from_scale(Vec3::new(-1., 1.5, 1.));
    let bounds = (Vec3::Y, Vec3::new(1., 2., 0.5));
    let bones = [
        Mat4::from_rotation_z(0.5),
        Mat4::from_translation(Vec3::new(3., 2., 1.)),
    ];
    let mut mask = DepthMask::default();
    assert!(!mask.intersects(Coverage::FULL));
    mask.add(Coverage::project(clip, bounds, &bones));
    for x in [-1., 1.] {
        for y in [-1., 1.] {
            for z in [-1., 1.] {
                let v = bounds.0 + bounds.1 * Vec3::new(x, y, z);
                for blend in [0., 0.4, 1.] {
                    let p = bones[0].transform_point3(v).lerp(bones[1].transform_point3(v), blend);
                    let ndc = clip.project_point3(p);
                    assert!(mask.intersects(Coverage { min: ndc, max: ndc }));
                }
            }
        }
    }
    let other = projection * Mat4::from_translation(Vec3::new(10., 0., -30.));
    assert!(!mask.intersects(Coverage::project(other, bounds, &[])));
    assert!(mask.intersects(Coverage::project(projection, bounds, &[])));
}
