//! Render Bridge — Connects GameLogic draw modules to the WWVegas W3D renderer.
//!
//! Port of the C++ W3DGameClient rendering pipeline that lives between
//! GameLogic's DrawModule hierarchy and WW3D2's scene/rendering layer.
//!
//! ## Responsibilities
//!
//! 1. **Collect** visible draw-module data each frame (model name, transform,
//!    condition flags, animation state, bone overrides).
//! 2. **Map** GameLogic `ModelConditionFlags` to WWVegas shader / render states
//!    (opacity, emissive tint, night-map blend, damage overlay, etc.).
//! 3. **Sort** collected submissions by render order (opaque front-to-back,
//!    transparent back-to-front) before submitting to the scene.
//! 4. **Submit** draw calls into a `ww3d_core::Scene` so the WWVegas renderer
//!    can pick them up during its own render loop.
//!
//! Reference C++ entry-points:
//!   - `W3DGameClient::update()` / `W3DGameClient::draw()`
//!   - `Drawable::friend_DrawModule()`
//!   - `DrawableManager::render()`

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use crate::drawable::drawable_draw_pipeline::{DrawableDrawPipeline, MeshVertex};
use generals_presentation::draw::{ModelDrawSourceIdentity, ModelDrawState, ModelDrawWeaponBoneBindings};
use gamelogic::object::w3d_ghost_object::W3DGhostSnapshotCaptureSource;
use generals_sim::w3d_ghost::{
    FrozenW3DGhostSceneEvent, FrozenW3DGhostSnapshot, W3DRenderObjectSnapshot,
};
use generals_sim::w3d_ghost::{
    INVALID_DRAWABLE_ID, INVALID_OBJECT_ID, RenderObjectClass, RenderObjectState,
    RenderSubObjectSnapshot, W3DGhostSceneId, W3DGhostSnapshotCapture, W3DGhostSnapshotKey,
};
use ww3d_assets::AssetManager;
use ww3d_assets::assets::RenderObj as _;
use ww3d_assets::prototypes::MeshPrototype;
use ww3d_core::animation::{AnimationController, AnimationMode, Hierarchy, Pivot};
use ww3d_core::lighting::{Light, LightEnvironment, LightType};
use ww3d_core::material::{BlendMode, MaterialInfo, Shader, ShaderType, VertexMaterial};
use ww3d_core::mesh::{Mesh, MeshBuilder, Vertex};
use ww3d_core::texture::{TextureData, TextureManager};
use ww3d_core::{
    AABox, BoundingSphere, Camera, Layer, RenderInfo, RenderObject, Scene, SceneBuilder,
};
use game_engine::common::system::scene_submission::{
    SceneModelDesc, SceneProjectileStreamDesc, SceneSubmission as SceneSubmissionTrait,
};

mod ghost_capture;
mod scene_adapters;
mod scene_flush;
mod submission_types;
#[cfg(test)]
mod tests;

pub use scene_adapters::{
    LiveClientSceneSubmission, apply_render_state_to_material, create_default_game_scene,
    game_logic_to_wwvegas_transform, game_logic_to_wwvegas_vec3, projectile_stream_to_flat_points,
    submit_bridge_scene_line,
};
pub use submission_types::{
    BoneOverride, DrainedDrawSubmission, DrawSubmission, DrawableId, FrozenGhostSceneFrame,
    MeshUvOverride, MeshUvOverrideStateSummary, ModelResolution, ProjectileStreamStateSummary,
    ProjectileStreamSubmission, RenderBridgeStats, RenderConditionFlags, RenderFrameStateSummary,
    RenderObjectStateSummary, RenderStateOverrides, SubObjectVisibility,
    SubObjectVisibilityStateSummary,
};

use ghost_capture::WrapRenderObj;
use scene_adapters::{
    distance_sq_to_camera, game_to_ww_vec3, glam_to_ww_mat4, stable_render_fingerprint,
    ww_to_game_vec3, ww_to_glam_mat4,
};
#[cfg(test)]
use scene_flush::{drawable_mesh_data_from_prototypes, drawable_mesh_keys};

pub struct RenderBridge {
    scene: Scene,
    pending: Vec<DrawSubmission>,
    pending_projectile_streams: Vec<ProjectileStreamSubmission>,
    scene_lines:
        HashMap<game_engine::common::system::scene_submission::SceneLineId, SceneLineEntry>,
    camera: Option<Camera>,
    model_cache: HashMap<String, Arc<dyn RenderObject>>,
    model_resolution: HashMap<String, ModelResolution>,
    asset_manager: AssetManager,
    /// Display selected by the owning GameClient after display initialization.
    drawable_pipeline: Option<Weak<Mutex<DrawableDrawPipeline>>>,
    drawable_mesh_registrations: Vec<DrawableMeshRegistration>,
    asset_search_paths: Vec<PathBuf>,
    stats: RenderBridgeStats,
    last_frame_objects: Vec<RenderObjectStateSummary>,
    render_info: RenderInfo,
    elapsed_time: f32,
    ghost_scene_revision: u64,
    /// Monotonic identity for one renderer-owned flushed W3D handoff.  This
    /// is deliberately independent from Main/GameClient logic frames and from
    /// the ghost scene revision.
    next_capture_window_generation: u64,
    last_flushed_capture_submissions: Vec<DrawSubmission>,
    ghost_snapshots: HashMap<W3DGhostSnapshotKey, FrozenW3DGhostSnapshot>,
    ghost_hidden_parents: HashMap<W3DGhostSceneId, u32>,
}

#[derive(Clone)]
struct DrawableMeshRegistration {
    key: String,
    vertices: Vec<MeshVertex>,
    indices: Vec<u32>,
    texture: Option<String>,
}

struct SceneLineEntry {
    start: glam::Vec3,
    end: glam::Vec3,
    width: f32,
    color: [f32; 4],
    texture_name: String,
    tile_factor: f32,
    scroll_rate: f32,
    visible: bool,
}


impl RenderBridge {
    pub fn new() -> Self {
        let scene = SceneBuilder::new("GameLogic Bridge Scene".to_string()).build();

        Self {
            scene,
            pending: Vec::with_capacity(2048),
            pending_projectile_streams: Vec::with_capacity(64),
            scene_lines: HashMap::new(),
            camera: None,
            model_cache: HashMap::new(),
            model_resolution: HashMap::new(),
            asset_manager: AssetManager::new(),
            drawable_pipeline: None,
            drawable_mesh_registrations: Vec::new(),
            asset_search_paths: Vec::new(),
            stats: RenderBridgeStats::default(),
            last_frame_objects: Vec::new(),
            render_info: RenderInfo::new(),
            elapsed_time: 0.0,
            ghost_scene_revision: 0,
            next_capture_window_generation: 1,
            last_flushed_capture_submissions: Vec::new(),
            ghost_snapshots: HashMap::new(),
            ghost_hidden_parents: HashMap::new(),
        }
    }

    pub fn begin_frame(&mut self, camera: &Camera, delta_time: f32) {
        self.pending.clear();
        self.pending_projectile_streams.clear();
        self.last_frame_objects.clear();
        let mut frame_camera = camera.clone();
        self.elapsed_time += delta_time;

        self.render_info = RenderInfo {
            view_projection: frame_camera.view_projection_matrix(),
            view: frame_camera.view_matrix(),
            projection: frame_camera.projection_matrix(),
            camera_position: frame_camera.position(),
            delta_time,
            elapsed_time: self.elapsed_time,
        };

        self.camera = Some(frame_camera);
    }

    /// Clear only this renderer's retired world after its Drawables are gone.
    /// Asset definitions/search paths and monotonically increasing capture
    /// identities survive, so a saved/late receipt cannot alias a new world.
    pub fn reset_world_after_drawable_retirement(&mut self) {
        self.pending.clear();
        self.pending_projectile_streams.clear();
        self.scene_lines.clear();
        self.scene.clear();
        self.last_frame_objects.clear();
        self.last_flushed_capture_submissions.clear();
        self.ghost_snapshots.clear();
        self.ghost_hidden_parents.clear();
        self.ghost_scene_revision = self.ghost_scene_revision.wrapping_add(1).max(1);
        self.stats = RenderBridgeStats::default();
    }

    pub fn submit(&mut self, submission: DrawSubmission) {
        self.pending.push(submission);
    }

    /// Live host never calls `begin_frame`, so `flush` would drop these.
    /// Main drains them into wgpu via graphics_system instead.
    pub fn take_pending(&mut self) -> Vec<DrawSubmission> {
        std::mem::take(&mut self.pending)
    }

    pub fn submit_projectile_stream(&mut self, submission: ProjectileStreamSubmission) {
        self.pending_projectile_streams.push(submission);
    }

    pub fn drain_projectile_stream_submissions(&mut self) -> Vec<ProjectileStreamSubmission> {
        std::mem::take(&mut self.pending_projectile_streams)
    }

    pub fn render_state_summary(&self) -> RenderFrameStateSummary {
        let objects = self.last_frame_objects.clone();
        let projectile_streams = self
            .pending_projectile_streams
            .iter()
            .map(ProjectileStreamStateSummary::from_submission)
            .collect::<Vec<_>>();

        let fingerprint = stable_render_fingerprint(&self.stats, &objects, &projectile_streams);

        RenderFrameStateSummary {
            stats: self.stats.clone(),
            objects,
            projectile_streams,
            fingerprint,
        }
    }

    pub fn end_frame(&mut self) {
        if !self.pending.is_empty() {
            self.flush();
        }

        if self.camera.is_some() {
            for i in 0..self.scene.layer_count() {
                if let Some(layer) = self.scene.get_layer_mut(i) {
                    let _ = layer.render(&self.render_info);
                }
            }
        }

        self.pending.clear();
        self.pending_projectile_streams.clear();
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }

    pub fn render_info(&self) -> &RenderInfo {
        &self.render_info
    }

    pub fn stats(&self) -> &RenderBridgeStats {
        &self.stats
    }

    pub fn add_asset_search_path<P: Into<PathBuf>>(&mut self, path: P) {
        self.asset_search_paths.push(path.into());
    }

    pub fn asset_manager(&self) -> &AssetManager {
        &self.asset_manager
    }

    pub fn asset_manager_mut(&mut self) -> &mut AssetManager {
        &mut self.asset_manager
    }

    pub fn is_model_loaded(&self, model_name: &str) -> bool {
        self.model_cache.contains_key(&model_name.to_lowercase())
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    pub fn clear_model_cache(&mut self) {
        self.model_cache.clear();
        self.model_resolution.clear();
    }

    /// Get a snapshot of all visible scene lines for rendering.
    ///
    /// Lines persist across frames until explicitly removed via `remove_line`.
    /// Only lines with `visible == true` are returned.
    pub fn visible_scene_lines(
        &self,
    ) -> Vec<(
        game_engine::common::system::scene_submission::SceneLineId,
        &SceneLineEntry,
    )> {
        self.scene_lines
            .iter()
            .filter(|(_, entry)| entry.visible)
            .map(|(id, entry)| (*id, entry))
            .collect()
    }
}

/// Owned scene-line snapshot for presentation freeze / GPU pack.
#[derive(Debug, Clone, PartialEq)]
pub struct FrozenSceneLine {
    pub id: game_engine::common::system::scene_submission::SceneLineId,
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub width: f32,
    pub color: [f32; 4],
    pub texture_name: String,
    pub tile_factor: f32,
    pub scroll_rate: f32,
}

impl RenderBridge {
    /// Freeze this receiving renderer's visible lines at the presentation boundary.
    pub fn snapshot_visible_scene_lines(&self) -> Vec<FrozenSceneLine> {
        self.visible_scene_lines()
            .into_iter()
            .map(|(id, entry)| FrozenSceneLine {
                id,
                start: [entry.start.x, entry.start.y, entry.start.z],
                end: [entry.end.x, entry.end.y, entry.end.z],
                width: entry.width,
                color: entry.color,
                scroll_rate: entry.scroll_rate,
                texture_name: entry.texture_name.clone(),
                tile_factor: entry.tile_factor,
            })
            .collect()
    }
}

impl Default for RenderBridge {
    fn default() -> Self {
        Self::new()
    }
}
