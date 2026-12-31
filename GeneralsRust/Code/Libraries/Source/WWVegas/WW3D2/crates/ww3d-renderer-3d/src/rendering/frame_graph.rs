//! Frame graph submission node for orchestrating per-pass queues.
//!
//! This module promotes the temporary frame queues that previously lived inside the renderer
//! into a persistent data structure that tracks per-pass submission data, queue topology, and
//! per-frame context (camera matrices, jitter, and pass classification). The goal is to make
//! render submissions reusable across multiple passes (main, shadows, reflections) and to mirror
//! the behaviour of the original WW3D renderer where composite sort keys governed transparent
//! ordering.

pub(crate) mod scene;

use crate::render_object_system::{RenderInfoClass, RenderObjClass};
use crate::rendering::mesh_system::{MeshClass, MeshModelClass, StaticSortManager};
use crate::rendering::shader_system::shader::{DepthMaskType, MaterialBlendMode, ShaderClass};
use bitflags::bitflags;
use glam::{Mat4, Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

/// Identifier for a frame-graph pass node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameGraphPass {
    Main,
    Shadow(u32),
    Reflection,
    Custom(u32),
}

/// Queue classifications owned by a frame-graph node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameGraphQueue {
    Opaque,
    Alpha,
    Additive,
    Decal,
    ShadowCaster,
}

bitflags! {
    /// Submission mask describing the passes a mesh participates in.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct FrameGraphPassMask: u8 {
        const OPAQUE        = 0b0000_0001;
        const ALPHA         = 0b0000_0010;
        const ADDITIVE      = 0b0000_0100;
        const DECAL         = 0b0000_1000;
        const SHADOW_CASTER = 0b0001_0000;
    }
}

/// Hint used by downstream passes to fast-path pipeline lookups.
#[derive(Debug, Clone, Copy, Default)]
pub struct PipelineHint {
    pub shader_signature: u32,
    pub pass_count: u8,
    pub is_skinned: bool,
}

/// Context captured for a given pass node so subsequent passes (shadows/reflections) can reuse
/// the same submission list with different view-projection data if required.
#[derive(Debug, Clone)]
pub struct FrameGraphPassContext {
    pub pass: FrameGraphPass,
    pub view: Mat4,
    pub projection: Mat4,
    pub view_projection: Mat4,
    pub jitter: Vec2,
}

impl FrameGraphPassContext {
    pub fn new(pass: FrameGraphPass, view: Mat4, projection: Mat4, jitter: Vec2) -> Self {
        let view_projection = projection * view;
        Self {
            pass,
            view,
            projection,
            view_projection,
            jitter,
        }
    }

    pub fn from_render_info(pass: FrameGraphPass, info: &RenderInfoClass) -> Self {
        let camera = &info.camera;
        let view = camera.get_cached_view_matrix();
        let projection = camera.get_cached_projection_matrix();
        let jitter = Vec2::new(0.0, 0.0);
        Self::new(pass, view, projection, jitter)
    }
}

/// One prepared frame worth of queue data.
#[derive(Debug, Default)]
pub struct FrameGraphPreparedQueues {
    pub opaque: Vec<Arc<MeshClass>>,
    pub alpha: Vec<Arc<MeshClass>>,
    pub additive: Vec<Arc<MeshClass>>,
    pub decals: Vec<Arc<MeshClass>>,
    pub shadow_casters: Vec<Arc<MeshClass>>,
    /// C++ static sort bins: descending authored level, FIFO within each bin,
    /// independent of material blend, depth state, and camera distance.
    pub static_sorted: Vec<Arc<MeshClass>>,
}

impl FrameGraphPreparedQueues {
    /// Borrow the same rigid occluders and sun as the classic stencil pass.
    /// Inspect before consuming the queues, with this draw's lighting.
    pub fn sun_shadows(&self, info: &RenderInfoClass) -> super::mesh_system::sun_shadow::SunShadowScene<'_> {
        super::mesh_system::sun_shadow::SunShadowScene::from_queue(&self.shadow_casters, info)
    }

    /// Transfer the live blended draw list without cloning each mesh handle.
    /// Only the main node ingests authored static bins. They remain last.
    pub(crate) fn take_blended(&mut self) -> Vec<Arc<MeshClass>> {
        let mut draws = std::mem::take(&mut self.alpha);
        draws.reserve(self.additive.len() + self.decals.len() + self.static_sorted.len());
        draws.append(&mut self.additive);
        draws.append(&mut self.decals);
        draws.append(&mut self.static_sorted);
        draws
    }

    pub fn combined_translucent(&self) -> Vec<Arc<MeshClass>> {
        let mut combined = Vec::with_capacity(self.alpha.len() + self.additive.len());
        combined.extend(self.alpha.iter().cloned());
        combined.extend(self.additive.iter().cloned());
        combined
    }
}

/// Only authored properties of one immutable model allocation. Instance
/// opacity, decal status, transform and draw order stay outside registration.
#[derive(Clone, Copy)]
pub(crate) struct ModelSubmission {
    traits: SubmissionMaterialTraits,
    alpha: bool,
    opaque_geometry: bool,
}

impl ModelSubmission {
    pub(crate) fn analyse(model: Option<&MeshModelClass>) -> Self {
        Self {
            traits: SubmissionMaterialTraits::analyse(model),
            alpha: model.is_some_and(MeshModelClass::has_alpha_material),
            opaque_geometry: model.is_some_and(MeshModelClass::has_opaque_shadow_geometry),
        }
    }

    pub(crate) fn color_queue(self, mesh: &MeshClass) -> FrameGraphQueue {
        if self.alpha || mesh.is_faded() {
            FrameGraphQueue::Alpha
        } else {
            FrameGraphQueue::Opaque
        }
    }

    pub(crate) fn casts_shadow(self, mesh: &MeshClass) -> bool {
        self.opaque_geometry && mesh.permits_volume_shadow()
    }
}

#[derive(Debug, Clone, Copy)]
struct SubmissionMaterialTraits {
    dominant_blend: MaterialBlendMode,
    stage_hint: u16,
    z_write: bool,
    pass_mask: FrameGraphPassMask,
    shader_signature: u32,
    pass_count: u8,
    is_skinned: bool,
}

impl SubmissionMaterialTraits {
    fn analyse(model: Option<&MeshModelClass>) -> Self {
        let mut dominant_blend = MaterialBlendMode::Opaque;
        let mut stage_hint: u16 = 0;
        let mut z_write = false;
        let mut pass_mask = FrameGraphPassMask::empty();
        let mut shader_signature: u32 = 0;
        let mut pass_count: u8 = 0;
        let mut is_skinned = false;

        if let Some(model) = model {
            is_skinned = model.is_skinned();

            for (index, pass) in model.material_passes.iter().enumerate() {
                let shader: &ShaderClass = &pass.shader;
                z_write |= shader.get_depth_mask() == DepthMaskType::Enable;

                let blend = shader.blend_mode();
                dominant_blend = select_dominant_blend(dominant_blend, blend);
                pass_mask |= pass_mask_for_blend(blend);

                stage_hint = stage_hint.max(index as u16);
                shader_signature = shader_signature.wrapping_add(shader.id());
                pass_count = pass_count.saturating_add(1);
            }
        }

        SubmissionMaterialTraits {
            dominant_blend,
            stage_hint,
            z_write,
            pass_mask,
            shader_signature,
            pass_count,
            is_skinned,
        }
    }
}

fn select_dominant_blend(
    current: MaterialBlendMode,
    candidate: MaterialBlendMode,
) -> MaterialBlendMode {
    if blend_rank(candidate) > blend_rank(current) {
        candidate
    } else {
        current
    }
}

fn pass_mask_for_blend(blend: MaterialBlendMode) -> FrameGraphPassMask {
    match blend {
        MaterialBlendMode::Opaque => FrameGraphPassMask::OPAQUE,
        MaterialBlendMode::Alpha => FrameGraphPassMask::ALPHA,
        MaterialBlendMode::Additive => FrameGraphPassMask::ADDITIVE,
        MaterialBlendMode::Decal => FrameGraphPassMask::DECAL,
        MaterialBlendMode::Multiply => FrameGraphPassMask::OPAQUE, // Darken blend
        MaterialBlendMode::Screen => FrameGraphPassMask::ADDITIVE, // Lighten blend
    }
}

fn blend_rank(blend: MaterialBlendMode) -> u8 {
    match blend {
        MaterialBlendMode::Opaque => 0,
        MaterialBlendMode::Decal => 1,
        MaterialBlendMode::Multiply => 1, // Darken blend (same priority as decal)
        MaterialBlendMode::Alpha => 2,
        MaterialBlendMode::Screen => 3, // Lighten blend (same priority as additive)
        MaterialBlendMode::Additive => 3,
    }
}

#[derive(Debug, Clone)]
struct FrameGraphSubmission {
    mesh: Arc<MeshClass>,
    sort_level: u32,
    #[allow(dead_code)] // C++ parity
    pass_mask: FrameGraphPassMask,
    #[allow(dead_code)] // C++ parity
    pipeline_hint: PipelineHint,
    sort_key: u64,
    blend_mode: MaterialBlendMode,
    stage_hint: u16,
    z_write: bool,
    tie_breaker: usize,
    bounds_center: Vec3,
    #[allow(dead_code)] // C++ parity
    bounds_radius: f32,
}

impl FrameGraphSubmission {
    /// `order` is the submission index: equal-state meshes keep submission
    /// order (C++ renders category lists in insertion order). The mesh
    /// address used here before made draw order depend on the allocator.
    fn new(
        mesh: Arc<MeshClass>,
        traits: SubmissionMaterialTraits,
        sort_level: u32,
        order: usize,
    ) -> Self {
        let tie_breaker = order;
        let sphere = mesh.get_bounding_sphere();
        let sort_key = compose_sort_key(
            traits.z_write,
            traits.dominant_blend,
            traits.stage_hint,
            sort_level,
            tie_breaker,
        );

        FrameGraphSubmission {
            mesh,
            sort_level,
            pass_mask: traits.pass_mask,
            pipeline_hint: PipelineHint {
                shader_signature: traits.shader_signature,
                pass_count: traits.pass_count,
                is_skinned: traits.is_skinned,
            },
            sort_key,
            blend_mode: traits.dominant_blend,
            stage_hint: traits.stage_hint,
            z_write: traits.z_write,
            tie_breaker,
            bounds_center: sphere.center,
            bounds_radius: sphere.radius,
        }
    }

    fn mesh(&self) -> Arc<MeshClass> {
        Arc::clone(&self.mesh)
    }

    fn distance_sq(&self, camera_pos: Vec3) -> f32 {
        (self.bounds_center - camera_pos).length_squared()
    }
}

fn compose_sort_key(
    z_write: bool,
    blend: MaterialBlendMode,
    stage_hint: u16,
    sort_level: u32,
    tie_breaker: usize,
) -> u64 {
    let z_bucket = if z_write { 0u64 } else { 1u64 };
    let blend_bucket = blend_rank(blend) as u64;
    let stage_bucket = stage_hint as u64;

    (z_bucket << 63)
        | ((blend_bucket & 0x7) << 60)
        | ((stage_bucket & 0x0FFF) << 48)
        | ((sort_level as u64) << 16)
        | ((tie_breaker as u64) & 0xFFFF)
}

fn queue_from_blend(blend: MaterialBlendMode) -> FrameGraphQueue {
    match blend {
        MaterialBlendMode::Opaque => FrameGraphQueue::Opaque,
        MaterialBlendMode::Alpha => FrameGraphQueue::Alpha,
        MaterialBlendMode::Additive => FrameGraphQueue::Additive,
        MaterialBlendMode::Decal => FrameGraphQueue::Decal,
        MaterialBlendMode::Multiply => FrameGraphQueue::Opaque, // Darken blend
        MaterialBlendMode::Screen => FrameGraphQueue::Additive, // Lighten blend
    }
}

fn resolve_queue(hint: FrameGraphQueue, blend: MaterialBlendMode) -> FrameGraphQueue {
    match hint {
        FrameGraphQueue::Decal | FrameGraphQueue::ShadowCaster => hint,
        _ => {
            let blend_queue = queue_from_blend(blend);
            if matches!(blend_queue, FrameGraphQueue::Opaque) {
                hint
            } else {
                blend_queue
            }
        }
    }
}

#[derive(Default)]
struct NodeQueues {
    opaque: Vec<usize>,
    alpha: Vec<usize>,
    additive: Vec<usize>,
    decals: Vec<usize>,
    shadow: Vec<usize>,
    static_sorted: Vec<usize>,
}

impl NodeQueues {
    fn clear(&mut self) {
        self.opaque.clear();
        self.alpha.clear();
        self.additive.clear();
        self.decals.clear();
        self.shadow.clear();
        self.static_sorted.clear();
    }
}

/// Frame-graph node that owns submissions for a single pass.
pub struct FrameGraphNode {
    #[allow(dead_code)] // C++ parity
    pass: FrameGraphPass,
    context: Option<FrameGraphPassContext>,
    submissions: Vec<FrameGraphSubmission>,
    queues: NodeQueues,
    renderer_3d: Option<std::sync::Arc<crate::process_state::Renderer3dState>>,
}

impl FrameGraphNode {
    pub fn new(pass: FrameGraphPass) -> Self {
        Self {
            pass,
            context: None,
            submissions: Vec::new(),
            queues: NodeQueues::default(),
                    renderer_3d: None,
        }
    }

    pub fn reset(&mut self) {
        self.submissions.clear();
        self.queues.clear();
    }

    pub fn set_context(&mut self, context: FrameGraphPassContext) {
        self.context = Some(context);
    }

    pub fn context(&self) -> Option<&FrameGraphPassContext> {
        self.context.as_ref()
    }

    /// The input slice keeps model identities alive for the entire batch.
    /// Only immutable material properties are shared. Preserve instance order,
    /// alpha overrides, decal classification, transforms and animation.
    pub(crate) fn submit_scene_batch<E>(
        &mut self,
        meshes: &[Arc<MeshClass>],
        mut register: impl FnMut(&Arc<MeshModelClass>) -> Result<ModelSubmission, E>,
    ) -> Result<(), E> {
        use std::collections::hash_map::Entry;

        self.submissions.reserve(meshes.len());
        let mut materials: HashMap<_, ModelSubmission> = HashMap::new();
        for mesh in meshes {
            if !mesh.permits_scene_draw() {
                continue;
            }
            let submission = match &mesh.model {
                Some(model) => match materials.entry(Arc::as_ptr(model)) {
                    Entry::Occupied(entry) => *entry.get(),
                    Entry::Vacant(entry) => *entry.insert(register(model)?),
                },
                None => ModelSubmission::analyse(None),
            };
            let queue = if mesh.is_decal_instance {
                FrameGraphQueue::Decal
            } else {
                submission.color_queue(mesh)
            };
            self.submit_registered(Arc::clone(mesh), submission, queue);
        }
        Ok(())
    }

    pub(crate) fn submit_registered(
        &mut self,
        mesh: Arc<MeshClass>,
        submission: ModelSubmission,
        queue: FrameGraphQueue,
    ) {
        self.submit_mesh_with_traits(mesh, submission.traits, Some(queue), None, false);
    }

    pub fn submit_mesh(
        &mut self,
        mesh: Arc<MeshClass>,
        queue_hint: Option<FrameGraphQueue>,
        sort_level_override: Option<u32>,
    ) {
        let traits = SubmissionMaterialTraits::analyse(mesh.model.as_deref());
        self.submit_mesh_with_traits(mesh, traits, queue_hint, sort_level_override, false);
    }

    fn submit_mesh_with_traits(
        &mut self,
        mesh: Arc<MeshClass>,
        traits: SubmissionMaterialTraits,
        queue_hint: Option<FrameGraphQueue>,
        sort_level_override: Option<u32>,
        static_sorted: bool,
    ) {
        // Direct submissions, static entries and recursive decals all join here.
        if !mesh.permits_scene_draw() {
            return;
        }
        let is_decal = mesh.is_decal_instance;
        let resolved_queue = match queue_hint {
            Some(hint) => resolve_queue(hint, traits.dominant_blend),
            None => queue_from_blend(traits.dominant_blend),
        };
        let sort_level = sort_level_override.unwrap_or_else(|| mesh.get_sort_level());
        let index = self.submissions.len();
        let submission = FrameGraphSubmission::new(Arc::clone(&mesh), traits, sort_level, index);
        self.submissions.push(submission);
        if static_sorted {
            self.queues.static_sorted.push(index);
        } else {
            self.enqueue(index, resolved_queue);
        }

        if !is_decal && resolved_queue != FrameGraphQueue::ShadowCaster && self.renderer_3d.as_ref().map(|r| StaticSortManager::are_decals_enabled(r)).unwrap_or(true) && !mesh.decal_meshes.is_empty() {
            for decal in &mesh.decal_meshes {
                if decal.model.is_none() {
                    continue;
                }
                let decal_traits = SubmissionMaterialTraits::analyse(decal.model.as_deref());
                self.submit_mesh_with_traits(
                    Arc::clone(decal),
                    decal_traits,
                    Some(FrameGraphQueue::Decal),
                    Some(sort_level),
                    static_sorted,
                );
            }
        }
    }

    fn enqueue(&mut self, submission_index: usize, queue: FrameGraphQueue) {
        match queue {
            FrameGraphQueue::Opaque => self.queues.opaque.push(submission_index),
            FrameGraphQueue::Alpha => self.queues.alpha.push(submission_index),
            FrameGraphQueue::Additive => self.queues.additive.push(submission_index),
            FrameGraphQueue::Decal => self.queues.decals.push(submission_index),
            FrameGraphQueue::ShadowCaster => self.queues.shadow.push(submission_index),
        }
    }

    pub fn prepare(&mut self, camera_pos: Vec3) -> FrameGraphPreparedQueues {
        let mut prepared = FrameGraphPreparedQueues::default();
        let submissions = &self.submissions;

        self.queues
            .opaque
            .sort_by(|a, b| compare_opaque(submissions, *a, *b));
        group_opaque_skins(&mut self.queues.opaque, submissions);
        prepared.opaque = collect_meshes(&self.queues.opaque, submissions);

        self.queues
            .alpha
            .sort_by(|a, b| compare_transparent(submissions, *a, *b, camera_pos));
        prepared.alpha = collect_meshes(&self.queues.alpha, submissions);

        self.queues
            .additive
            .sort_by(|a, b| compare_transparent(submissions, *a, *b, camera_pos));
        prepared.additive = collect_meshes(&self.queues.additive, submissions);

        self.queues
            .decals
            .sort_by(|a, b| compare_decals(submissions, *a, *b));
        prepared.decals = collect_meshes(&self.queues.decals, submissions);

        self.queues
            .shadow
            .sort_by(|a, b| compare_shadow(submissions, *a, *b));
        prepared.shadow_casters = collect_meshes(&self.queues.shadow, submissions);

        self.queues.static_sorted.sort_by(|&a, &b| {
            submissions[b].sort_level.cmp(&submissions[a].sort_level)
                .then_with(|| submissions[a].tie_breaker.cmp(&submissions[b].tie_breaker))
        });
        prepared.static_sorted = collect_meshes(&self.queues.static_sorted, submissions);

        prepared
    }

    pub fn ingest_static_sort_entries(&mut self) -> Vec<Arc<dyn RenderObjClass>> {
        let mut fallback: Vec<Arc<dyn RenderObjClass>> = Vec::new();

        if let Some(runtime) = &self.renderer_3d {
            let entries = StaticSortManager::take_static_sort_list(runtime);
            for (entry, sort_level) in entries {
                if let Some(mesh_arc) = entry.mesh_arc() {
                    let traits = SubmissionMaterialTraits::analyse(mesh_arc.model.as_deref());
                    self.submit_mesh_with_traits(mesh_arc, traits, None, Some(sort_level), true);
                } else {
                    fallback.push(entry.render_object());
                }
            }
        }

        fallback
    }
}

fn collect_meshes(indices: &[usize], submissions: &[FrameGraphSubmission]) -> Vec<Arc<MeshClass>> {
    indices
        .iter()
        .map(|&index| submissions[index].mesh())
        .collect()
}

// Gather interleaved formations only inside an equivalent depth-writing
// bin. Preserve first-seen model order and FIFO within a model. Decals,
// authored sort levels, fading bodies and multi-pass draws are barriers.
fn group_opaque_skins(indices: &mut [usize], submissions: &[FrameGraphSubmission]) {
    let eligible = |i: usize| {
        let s = &submissions[i];
        s.pipeline_hint.is_skinned && s.pipeline_hint.pass_count == 1
            && s.sort_level == 0 && s.z_write && s.blend_mode == MaterialBlendMode::Opaque
            && s.mesh.presentation_opacity() == 1.0 && s.mesh.construction_front.is_none()
            && !s.mesh.is_decal_instance
    };
    let mut groups = HashMap::new();
    for run in indices.chunk_by_mut(|&a, &b| eligible(a) && eligible(b)) {
        if run.len() < 3 { continue; }
        groups.clear();
        run.sort_by_cached_key(|&i| {
            let model = submissions[i].mesh.model.as_ref().map(Arc::as_ptr);
            let order = groups.len();
            *groups.entry(model).or_insert(order)
        });
    }
}

fn compare_opaque(submissions: &[FrameGraphSubmission], a: usize, b: usize) -> Ordering {
    let left = &submissions[a];
    let right = &submissions[b];
    left.sort_key
        .cmp(&right.sort_key)
        .then_with(|| left.tie_breaker.cmp(&right.tie_breaker))
}

fn compare_decals(submissions: &[FrameGraphSubmission], a: usize, b: usize) -> Ordering {
    let left = &submissions[a];
    let right = &submissions[b];
    left.sort_level
        .cmp(&right.sort_level)
        .then_with(|| left.tie_breaker.cmp(&right.tie_breaker))
}

fn compare_shadow(submissions: &[FrameGraphSubmission], a: usize, b: usize) -> Ordering {
    let left = &submissions[a];
    let right = &submissions[b];
    left.sort_level
        .cmp(&right.sort_level)
        .then_with(|| left.tie_breaker.cmp(&right.tie_breaker))
}

fn compare_transparent(
    submissions: &[FrameGraphSubmission],
    a: usize,
    b: usize,
    camera_pos: Vec3,
) -> Ordering {
    let left = &submissions[a];
    let right = &submissions[b];

    let z_cmp = right.z_write.cmp(&left.z_write);
    let blend_cmp = blend_rank(left.blend_mode).cmp(&blend_rank(right.blend_mode));
    let stage_cmp = left.stage_hint.cmp(&right.stage_hint);
    let sort_level_cmp = right.sort_level.cmp(&left.sort_level);

    let dist_a = left.distance_sq(camera_pos);
    let dist_b = right.distance_sq(camera_pos);
    let distance_cmp = dist_b.partial_cmp(&dist_a).unwrap_or(Ordering::Equal);

    z_cmp
        .then(blend_cmp)
        .then(stage_cmp)
        .then(sort_level_cmp)
        .then(distance_cmp)
        .then_with(|| left.tie_breaker.cmp(&right.tie_breaker))
}

/// One drain of the main node. The indirect plan indexes this exact opaque
/// order, including the authored static entries admitted during the drain.
pub(crate) struct MainFlush {
    pub info: RenderInfoClass,
    pub queues: FrameGraphPreparedQueues,
    pub non_mesh_static: Vec<Arc<dyn RenderObjClass>>,
}

/// Culling and drawing share one view. After opaque consumes the queues,
/// stencil replays and sorted draws still need the same camera and lights.
#[derive(Default)]
enum MainScene {
    #[default]
    Collecting,
    Planned(MainFlush),
    Recorded(RenderInfoClass),
}

/// Per-renderer submissions and the main scene for this frame.
#[derive(Default)]
pub struct FrameGraph {
    nodes: HashMap<FrameGraphPass, FrameGraphNode>,
    main: MainScene,
    pub renderer_3d: Option<std::sync::Arc<crate::process_state::Renderer3dState>>,
}

impl FrameGraph {
    pub fn new() -> Self {
        let mut graph = FrameGraph {
            nodes: HashMap::new(),
            main: MainScene::Collecting,
            renderer_3d: None,
        };
        graph.ensure_node(FrameGraphPass::Main);
        graph
    }

    pub(crate) fn drain_main(&mut self, info: RenderInfoClass) -> MainFlush {
        let node = self.node_mut(FrameGraphPass::Main);
        node.set_context(FrameGraphPassContext::from_render_info(FrameGraphPass::Main, &info));
        let non_mesh_static = node.ingest_static_sort_entries();
        let queues = node.prepare(info.camera.get_position());
        node.reset();
        MainFlush { info, queues, non_mesh_static }
    }

    pub(crate) fn stage_main(&mut self, plan: MainFlush) {
        self.main = MainScene::Planned(plan);
    }

    /// Before opaque, waypoint draws and the sea reflection derive their
    /// cameras from the plan. Post-filter batches use the host's new camera.
    pub(crate) fn planned_view(&self) -> Option<&RenderInfoClass> {
        match &self.main {
            MainScene::Planned(plan) => Some(&plan.info),
            _ => None,
        }
    }

    pub(crate) fn take_planned(&mut self) -> Option<MainFlush> {
        match std::mem::take(&mut self.main) {
            MainScene::Planned(plan) => Some(plan),
            _ => None,
        }
    }

    pub(crate) fn finish_main(&mut self, info: RenderInfoClass) {
        self.main = MainScene::Recorded(info);
    }

    pub(crate) fn recorded_view(&self) -> Option<&RenderInfoClass> {
        match &self.main {
            MainScene::Recorded(info) => Some(info),
            _ => None,
        }
    }

    pub fn begin_frame(&mut self) {
        self.discard_submissions();
    }

    pub(crate) fn discard_submissions(&mut self) {
        self.main = MainScene::Collecting;
        for node in self.nodes.values_mut() {
            node.reset();
        }
    }

    pub fn ensure_node(&mut self, pass: FrameGraphPass) {
        self.nodes
            .entry(pass)
            .or_insert_with(|| FrameGraphNode::new(pass));
    }

    pub fn node_mut(&mut self, pass: FrameGraphPass) -> &mut FrameGraphNode {
        self.ensure_node(pass);
        let r3d = self.renderer_3d.clone();
        let node = self.nodes.get_mut(&pass).expect("frame graph node");
        node.renderer_3d = r3d;
        node
    }

    pub fn node(&self, pass: FrameGraphPass) -> Option<&FrameGraphNode> {
        self.nodes.get(&pass)
    }
}

#[cfg(test)]
mod static_order_tests {
    use super::*;
    use crate::material_system::MaterialPassClass;
    use crate::rendering::mesh_system::MeshModelClass;

    #[test]
    fn interleaved_opaque_skins_group_by_first_use_and_stop_at_rigid_draws() {
        use crate::rendering::mesh_system::MeshGeometryClass;
        use ww3d_core::w3d_format::{W3dVectorStruct, W3dVertInfStruct};
        let model = |skin| {
            let mut m = MeshModelClass::new("formation");
            let mut pass = MaterialPassClass::new();
            pass.shader.set_depth_mask(DepthMaskType::Enable);
            m.material_passes.push(pass);
            m.set_flag(MeshGeometryClass::SKIN, skin);
            m.vertices.push(W3dVectorStruct { x: 0., y: 0., z: 0. });
            m.vertex_influences.push(W3dVertInfStruct { bone_idx: 0, pad: [0; 6] });
            Arc::new(m)
        };
        let models = [model(true), model(true), model(false)];
        let mut node = FrameGraphNode::new(FrameGraphPass::Main);
        for (i, key) in [1, 0, 1, 2, 0, 1, 0].into_iter().enumerate() {
            let mut mesh = MeshClass::new();
            mesh.model = Some(Arc::clone(&models[key]));
            mesh.transform = Mat4::from_translation(Vec3::X * i as f32);
            node.submit_mesh(Arc::new(mesh), None, None);
        }
        let order: Vec<_> = node.prepare(Vec3::ZERO).opaque.iter()
            .map(|m| m.transform.w_axis.x as usize).collect();
        assert_eq!(order, [0, 2, 1, 3, 4, 6, 5]);
    }

    #[test]
    fn opaque_consumes_the_planned_order_once_even_with_late_submissions() {
        use crate::rendering::camera_system::CameraClass;
        let info = RenderInfoClass::new(Arc::new(CameraClass::new()));
        let mut graph = FrameGraph::new();
        let submit = |graph: &mut FrameGraph, mesh| {
            graph.node_mut(FrameGraphPass::Main).submit_mesh(
                mesh,
                Some(FrameGraphQueue::Opaque),
                None,
            );
        };
        for _ in 0..3 {
            submit(&mut graph, Arc::new(MeshClass::new()));
        }
        let plan = graph.drain_main(info.clone());
        let planned = plan.queues.opaque.clone();
        graph.stage_main(plan);
        assert_eq!(planned.len(), 3);
        let late = Arc::new(MeshClass::new());
        submit(&mut graph, late.clone());
        let first = graph.take_planned().unwrap().queues.opaque;
        assert_eq!(first.len(), planned.len());
        assert!(first.iter().zip(&planned).all(|(a, b)| Arc::ptr_eq(a, b)));
        let second = graph.drain_main(info.clone()).queues.opaque;
        assert_eq!(second.len(), 1);
        assert!(Arc::ptr_eq(&second[0], &late));
        assert!(graph.drain_main(info.clone()).queues.opaque.is_empty());

        submit(&mut graph, late);
        let plan = graph.drain_main(info.clone());
        assert_eq!(plan.queues.opaque.len(), 1);
        graph.stage_main(plan);
        graph.begin_frame();
        assert!(graph.take_planned().is_none());
        assert!(graph.drain_main(info.clone()).queues.opaque.is_empty());
    }

    #[test]
    fn blended_draws_transfer_handles_in_classic_order() {
        let meshes = std::array::from_fn::<_, 6, _>(|_| Arc::new(MeshClass::new()));
        let mut queues = FrameGraphPreparedQueues {
            opaque: vec![meshes[0].clone()],
            alpha: vec![meshes[1].clone()],
            additive: vec![meshes[2].clone()],
            decals: vec![meshes[3].clone()],
            static_sorted: vec![meshes[4].clone()],
            shadow_casters: vec![meshes[5].clone()],
        };
        let draws = queues.take_blended();
        assert_eq!(draws.len(), 4);
        for (draw, expected) in draws.iter().zip(&meshes[1..5]) {
            assert!(Arc::ptr_eq(draw, expected));
            assert_eq!(Arc::strong_count(draw), 2);
        }
        assert!(queues.take_blended().is_empty());
        assert!(Arc::ptr_eq(&queues.opaque[0], &meshes[0]));
        assert!(Arc::ptr_eq(&queues.shadow_casters[0], &meshes[5]));
    }

    #[test]
    fn shared_models_register_once_without_merging_distinct_instances() {
        let models = [Arc::new(MeshModelClass::new("same")), Arc::new(MeshModelClass::new("same"))];
        let meshes: Vec<_> = (0..1024).map(|i| {
            let mut mesh = MeshClass::new();
            mesh.model = Some(Arc::clone(&models[i % 2]));
            mesh.transform = Mat4::from_translation(Vec3::X * i as f32);
            mesh.is_decal_instance = i == 7;
            Arc::new(mesh)
        }).collect();
        let mut node = FrameGraphNode::new(FrameGraphPass::Main);
        let mut registrations = 0;
        node.submit_scene_batch(&meshes, |model| {
            registrations += 1;
            Ok::<_, ()>(ModelSubmission::analyse(Some(model)))
        }).unwrap();
        assert_eq!(registrations, 2);
        let queues = node.prepare(Vec3::ZERO);
        assert_eq!(queues.opaque.len(), 1023);
        assert_eq!(queues.decals.len(), 1);
        assert!(Arc::ptr_eq(&queues.decals[0], &meshes[7]));
    }

    #[test]
    fn authored_bins_override_blend_depth_distance_and_keep_fifo() {
        let runtime = Arc::new(crate::process_state::Renderer3dState::new());
        let mut graph = FrameGraph::new();
        graph.renderer_3d = Some(Arc::clone(&runtime));
        let make_mesh = |name, level, shader, distance| {
            let mut model = MeshModelClass::new(name);
            model.sort_level = level;
            let mut pass = MaterialPassClass::new();
            pass.shader = shader;
            model.material_passes.push(pass);
            let mut mesh = MeshClass::new();
            mesh.model = Some(Arc::new(model));
            mesh.transform = Mat4::from_translation(Vec3::Z * distance);
            Arc::new(mesh)
        };
        let low = make_mesh("opaque-low", 1, ShaderClass::new(), 100.0);
        let high_first = make_mesh("alpha-high", 30, ShaderClass::get_alpha_shader(), 1.0);
        let high_second = make_mesh("additive-high", 30, ShaderClass::get_additive_shader(), 500.0);
        for mesh in [&low, &high_first, &high_second] {
            assert!(StaticSortManager::try_add_mesh(&runtime, mesh));
        }
        let _guard = StaticSortManager::begin_flush(Arc::clone(&runtime));
        let node = graph.node_mut(FrameGraphPass::Main);
        assert!(node.ingest_static_sort_entries().is_empty());
        assert!(node.ingest_static_sort_entries().is_empty());
        let prepared = node.prepare(Vec3::ZERO);
        assert!(prepared.opaque.is_empty());
        assert!(prepared.combined_translucent().is_empty());
        assert_eq!(prepared.static_sorted.len(), 3);
        for (actual, expected) in prepared.static_sorted.iter().zip([&high_first, &high_second, &low]) {
            assert!(Arc::ptr_eq(actual, expected));
        }
    }
}

#[cfg(test)]
mod visibility_tests {
    use super::*;

    fn mesh(name: &str) -> MeshClass {
        let mut mesh = MeshClass::new();
        mesh.model = Some(Arc::new(MeshModelClass::new(name)));
        mesh
    }

    #[test]
    fn auxiliary_batches_reject_hidden_models_before_registration() {
        let mut hidden = mesh("hidden");
        hidden.is_hidden = true;
        let mut animated = mesh("animated");
        animated.is_animation_hidden = true;
        let mut disabled = mesh("disabled");
        disabled.is_disabled_by_debugger = true;
        let rejected = [Arc::new(hidden), Arc::new(animated), Arc::new(disabled)];
        for pass in [FrameGraphPass::Custom(0), FrameGraphPass::Reflection] {
            let mut node = FrameGraphNode::new(pass);
            node.submit_scene_batch(&rejected, |_| -> Result<_, ()> {
                panic!("hidden mesh reached GPU registration")
            }).unwrap();
            let queues = node.prepare(Vec3::ZERO);
            assert!(queues.opaque.is_empty() && queues.combined_translucent().is_empty());
        }
    }

    #[test]
    fn hidden_decal_and_direct_submissions_never_reach_a_draw_queue() {
        let mut node = FrameGraphNode::new(FrameGraphPass::Main);
        let mut hidden = mesh("hidden");
        hidden.is_animation_hidden = true;
        node.submit_mesh(Arc::new(hidden), Some(FrameGraphQueue::ShadowCaster), None);
        let mut decal = mesh("decal");
        decal.is_decal_instance = true;
        decal.is_hidden = true;
        let mut parent = mesh("parent");
        parent.decal_meshes.push(Arc::new(decal));
        node.submit_mesh(Arc::new(parent), None, None);
        let queues = node.prepare(Vec3::ZERO);
        assert_eq!(queues.opaque.len(), 1);
        assert!(queues.decals.is_empty());
        assert!(queues.shadow_casters.is_empty());
    }
}
