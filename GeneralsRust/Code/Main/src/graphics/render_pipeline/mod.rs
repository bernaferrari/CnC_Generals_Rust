//! Compiled RenderPipeline module.
#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unused_mut,
    unused_assignments,
    clippy::all
)]

use crate::assets::NativeDrawOwnerId;
use crate::fow_rendering::ObjectVisibility;
use crate::game_logic::ObjectId as ObjectID;
use crate::platform::MonotonicInstant as Instant;
use crate::ui::UiTextureId;
use anyhow::Result;
use glam::{Mat4, Vec2, Vec3, Vec4};
use log::{debug, error, info, trace, warn};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use crate::lock_or_recover;
use std::time::Duration;

use super::graphics_system::GraphicsSystem;
use super::minimap_renderer::{MinimapCoordinates, MinimapDimensions, MinimapTextureRenderer};
use super::render_item::{
    DrawableSceneLightTint, FrozenDirectSceneShroudRenderState,
    FrozenObjectlessDrawableShroudRenderState, GhostLightingRoute, RenderItem,
    RenderItemBonePaletteSource, RenderItemOwner, house_color_from_argb,
};
use crate::assets::textures::RawTexture;
use crate::assets::{W3DMaterial, W3DModel};
use ww3d_renderer_3d::RendererResult;
use ww3d_renderer_3d::material_system::{MaterialPassClass, VertexMaterialClass};
use ww3d_renderer_3d::rendering::mesh_system::MeshPassTextureProvider;
use ww3d_renderer_3d::rendering::texture_system::dds_loader::{
    DdsCompression, decode_dxt1, decode_dxt3, decode_dxt5,
};
use ww3d_renderer_3d::rendering::{
    camera_system::CameraClass,
    lighting_system::{LightClass, LightEnvironmentClass},
    mesh_system::{MeshClass, MeshModelClass},
    shader_system::shader::{ShaderClass, TexturingType},
    wgpu_main_renderer::{WgpuMainRenderer, WgpuMainRendererConfig},
};
use ww3d_renderer_3d::texture_system::{TextureClass, TextureFormat};
use ww3d_renderer_3d::w3d_format::{
    W3dMaterialInfoStruct, W3dRGBAStruct, W3dTexCoordStruct, W3dTriangleStruct, W3dVectorStruct,
    W3dVertexMaterialStruct,
};

#[cfg(feature = "game_client")]
use game_client::system::SubsystemInterface;
#[cfg(feature = "game_client")]
use game_client::terrain::TerrainVisual;

pub(super) fn terrain_to_main_axis_matrix() -> Mat4 {
    Mat4::from_cols(
        Vec4::new(1.0, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0, 0.0),
        Vec4::new(0.0, 1.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 0.0, 1.0),
    )
}

pub(crate) fn gameplay_to_render_axis_matrix() -> Mat4 {
    terrain_to_main_axis_matrix()
}

pub(crate) fn gameplay_to_render_transform(matrix: Mat4) -> Mat4 {
    // Main gameplay objects are already stored in the active world basis
    // (X/Z ground, Y-up). Only imported mesh vertex payloads still need axis
    // conversion at build time.
    matrix
}

/// Take the caller's guard so neither a GPU upload nor a wait for a shared
/// upload can hold the asset manager. The caller decides how to handle poison.
fn resolve_primed_texture_view(
    mut manager: std::sync::MutexGuard<'_, crate::assets::AssetManager>,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    name: &str,
) -> anyhow::Result<wgpu::TextureView> {
    let upload = manager.prepare_texture_upload(device, queue, name)?;
    drop(manager);
    Ok(upload.resolve()?.view.clone())
}

/// Resolve an archive texture while retaining authored DDS blocks and mips.
fn resolve_archive_pass_texture(
    asset_manager: &Mutex<crate::assets::AssetManager>,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    name: &str,
) -> Option<TextureClass> {
    let requested = name.trim();
    if requested.is_empty() || requested.eq_ignore_ascii_case("none") {
        return None;
    }
    let mut manager = lock_or_recover(asset_manager);
    manager.prime_texture_raw_blocking(requested);
    let raw = manager.get_raw_texture_shared(requested)?;
    if raw.dds_compression.is_some() {
        let view = resolve_primed_texture_view(manager, device, queue, requested).ok()?;
        return TextureClass::from_gpu_texture(requested, view).ok();
    }
    drop(manager);
    let mut texture =
        TextureClass::with_format(requested, raw.width, raw.height, TextureFormat::Rgba8Unorm);
    texture.replace_pixels(raw.data.clone()).ok()?;
    Some(texture)
}

/// Resolve a W3D texture name into decoded RGBA8 pixels for CPU consumers.
pub(crate) fn decode_archive_texture_rgba8(
    asset_manager: &Mutex<crate::assets::AssetManager>,
    name: &str,
) -> Option<(Vec<u8>, u32, u32)> {
    archive_texture_rgba8(asset_manager, name)
}

fn archive_texture_rgba8(
    asset_manager: &Mutex<crate::assets::AssetManager>,
    name: &str,
) -> Option<(Vec<u8>, u32, u32)> {
    let requested = name.trim();
    if requested.is_empty() || requested.eq_ignore_ascii_case("none") {
        return None;
    }
    let mut manager = lock_or_recover(asset_manager);
    manager.prime_texture_raw_blocking(requested);
    let raw = manager.get_raw_texture_shared(requested)?;

    drop(manager);
    let decoded = match raw.dds_compression {
        Some(DdsCompression::Dxt1) => decode_dxt1(&raw.data, raw.width, raw.height),
        Some(DdsCompression::Dxt3) => decode_dxt3(&raw.data, raw.width, raw.height),
        Some(DdsCompression::Dxt5) => decode_dxt5(&raw.data, raw.width, raw.height),
        None => Ok(raw.data.clone()),
    };
    match decoded {
        Ok(data) => Some((data, raw.width, raw.height)),
        Err(err) => {
            warn!("Pass texture '{}' decode failed: {err}", requested);
            None
        }
    }
}

/// Build the archive-backed resolver for a specific GameClient drawable
/// pipeline. The pipeline owns this callback; no active-thread provider slot
/// is needed.
#[cfg(feature = "game_client")]
pub(crate) fn drawable_pipeline_texture_provider(
    asset_manager: Arc<Mutex<crate::assets::AssetManager>>,
) -> game_client::drawable::drawable_draw_pipeline::DrawableTextureProvider {
    Arc::new(move |name| {
        let (rgba, width, height) = archive_texture_rgba8(&asset_manager, name)?;
        Some(
            game_client::drawable::drawable_draw_pipeline::DecodedTexturePixels {
                rgba,
                width,
                height,
            },
        )
    })
}

/// Install the archive-backed pass-texture resolver on the ww3d scene
/// renderer. Called once from pipeline lifecycle after the forward pass (and
/// its renderer) exists; the mesh manager consults it lazily per texture name
/// and caches the upload, so this adds no per-frame cost.
pub(crate) fn install_archive_pass_texture_provider(
    renderer: &WgpuMainRenderer,
    asset_manager: Arc<Mutex<crate::assets::AssetManager>>,
) {
    let device = renderer.device().as_ref().clone();
    let queue = renderer.queue().as_ref().clone();
    let provider: MeshPassTextureProvider =
        Box::new(move |name| resolve_archive_pass_texture(&asset_manager, &device, &queue, name));
    if let Err(err) = renderer.set_pass_texture_provider(provider) {
        warn!("Failed to install ww3d pass-texture provider: {err:?}");
    }
}

pub(super) fn transform_has_finite_components(transform: Mat4) -> bool {
    transform
        .to_cols_array()
        .into_iter()
        .all(|value| value.is_finite())
}

pub(super) fn transform_is_reasonable_for_mesh(transform: Mat4) -> bool {
    if !transform_has_finite_components(transform) {
        return false;
    }
    let x = transform.x_axis.truncate().length();
    let y = transform.y_axis.truncate().length();
    let z = transform.z_axis.truncate().length();
    let translation = transform.w_axis.truncate();

    let scales_ok = [x, y, z]
        .into_iter()
        .all(|len| len.is_finite() && len > 1.0e-4 && len < 1.0e4);
    let translation_ok = translation.is_finite() && translation.length() < 2.0e5;
    scales_ok && translation_ok
}

#[derive(Clone, Copy)]
pub(super) struct CullingPlane {
    normal: Vec3,
    distance: f32,
}

pub(super) fn normalized_plane(plane: Vec4) -> CullingPlane {
    let normal = plane.truncate();
    let len = normal.length();
    if !len.is_finite() || len <= f32::EPSILON {
        return CullingPlane {
            normal: Vec3::Y,
            distance: f32::MAX,
        };
    }
    CullingPlane {
        normal: normal / len,
        distance: plane.w / len,
    }
}

pub(super) fn extract_frustum_planes(view_proj: &Mat4) -> [CullingPlane; 6] {
    // Plane extraction uses row-major equations over glam's column-major storage.
    let row0 = Vec4::new(
        view_proj.x_axis.x,
        view_proj.y_axis.x,
        view_proj.z_axis.x,
        view_proj.w_axis.x,
    );
    let row1 = Vec4::new(
        view_proj.x_axis.y,
        view_proj.y_axis.y,
        view_proj.z_axis.y,
        view_proj.w_axis.y,
    );
    let row2 = Vec4::new(
        view_proj.x_axis.z,
        view_proj.y_axis.z,
        view_proj.z_axis.z,
        view_proj.w_axis.z,
    );
    let row3 = Vec4::new(
        view_proj.x_axis.w,
        view_proj.y_axis.w,
        view_proj.z_axis.w,
        view_proj.w_axis.w,
    );

    [
        normalized_plane(row3 + row0), // left
        normalized_plane(row3 - row0), // right
        normalized_plane(row3 + row1), // bottom
        normalized_plane(row3 - row1), // top
        normalized_plane(row3 + row2), // near
        normalized_plane(row3 - row2), // far
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SceneVisibility {
    Main,
    MirrorOnly,
    Culled,
}

fn scene_visibility(
    planes: &[CullingPlane; 6],
    center: Vec3,
    radius: f32,
    camera: Vec3,
    sea_level: Option<f32>,
) -> SceneVisibility {
    if world_sphere_in_expanded_frustum(planes, center, radius, camera) {
        return SceneVisibility::Main;
    }
    // W3DWater.cpp renders the scene again with the reflected camera. Reflect
    // the sphere instead, reusing the same planes, radius and near-camera pad.
    // The target's clip-space vertical flip only exchanges top and bottom.
    if let Some(level) = sea_level {
        let reflected = Vec3::new(center.x, 2.0 * level - center.y, center.z);
        if world_sphere_in_expanded_frustum(planes, reflected, radius, camera) {
            return SceneVisibility::MirrorOnly;
        }
    }
    SceneVisibility::Culled
}

pub(super) fn world_sphere_in_expanded_frustum(
    planes: &[CullingPlane; 6],
    world_position: Vec3,
    world_radius: f32,
    camera_position: Vec3,
) -> bool {
    // Conservative sphere culling to mirror C++ `Cull_Sphere` behavior.
    // Slightly larger pad than C++ so first-frame building spheres (fallback
    // radius) survive a zoomed RTS camera without disabling the test.
    const PLANE_MARGIN: f32 = 28.0;
    const NEAR_BYPASS_DISTANCE: f32 = 250.0;

    let radius = world_radius.max(1.0);
    let near_bypass_sq = (NEAR_BYPASS_DISTANCE + radius).powi(2);
    for plane in planes {
        let signed_distance = plane.normal.dot(world_position) + plane.distance;
        if signed_distance < -(radius + PLANE_MARGIN) {
            return world_position.distance_squared(camera_position) <= near_bypass_sq;
        }
    }
    true
}

#[derive(Debug, Clone, Default)]
pub struct CachedLighting {
    #[cfg(feature = "game_client")]
    pub dynamic_lights: Vec<game_client::fx_list::DisplayDynamicLight>,
    pub sun_direction: Option<[f32; 3]>,
    pub sun_color: Option<[f32; 3]>,
    pub ambient_color: Option<[f32; 3]>,
    pub fog_color: Option<[f32; 3]>,
    pub fog_range: Option<(f32, f32)>,
    /// Frozen C++ `fog_alpha / clear_alpha` used by the always-fogged ghost
    /// light environment. `None` means the caller has no presentation frame.
    pub fogged_light_fraction: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TexturePrewarmStats {
    pub requested: usize,
    pub cache_hits: usize,
    pub resolved: usize,
    pub missing: usize,
    pub queued_remaining: usize,
}

pub(super) fn material_stage_texture(material: &W3DMaterial, stage: usize) -> Option<&str> {
    match stage {
        0 => material.stage0_mapping.texture_name.as_deref(),
        1 => material
            .stage1_mapping
            .as_ref()
            .and_then(|mapping| mapping.texture_name.as_deref()),
        2 => material
            .stage2_mapping
            .as_ref()
            .and_then(|mapping| mapping.texture_name.as_deref()),
        3 => material
            .stage3_mapping
            .as_ref()
            .and_then(|mapping| mapping.texture_name.as_deref()),
        _ => None,
    }
}

pub(super) const PROFILE_STEP_LOG_THRESHOLD: Duration = Duration::from_millis(20);

/// Render pipeline stages - equivalent to C++ SAGE RenderPass enum
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderPass {
    ShadowPass,         // Shadow map generation
    ForwardOpaque,      // Opaque geometry forward rendering
    ForwardTransparent, // Transparent geometry forward rendering
    /// C++ `RTS3DScene::renderOneObject` fogged/ghost branch: always-fogged
    /// light environment, no projected shroud pass, frustum cull only.
    Ghost,
    WaterPass, // Water surface rendering
    UIPass,    // 2D UI overlay rendering
}

/// One direct-host Drawable shroud result frozen at Main's render boundary.
///
/// This is intentionally only the already-evaluated GameClient scene-cull
/// state for a current object-to-drawable association. It is not a raw
/// `ObjectShroudStatus`, does not own a clear-frame timer, and must never be
/// used to make a W3D scene-pass/material decision. The collector uses it
/// solely for the C++ `Visibility_Check`-equivalent early cull after frustum
/// acceptance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrozenDirectDrawableShroudState {
    /// Host world identity.  This is transient and is advanced only after a
    /// successful world replacement, so a raw ObjectID cannot cross worlds.
    pub host_epoch: u64,
    pub object_id: ObjectID,
    /// Runtime GameClient Drawable identity at capture time.
    pub drawable_id: u32,
    /// Monotonic runtime identity for this particular object→Drawable binding.
    pub binding_generation: u64,
    /// Exact C++ `Drawable::isDrawableEffectivelyHidden` predicate. This is
    /// deliberately not Rust's broader presentation `visible` flag.
    pub scene_effectively_hidden: bool,
    pub fully_obscured: bool,
}

/// Exact C++ objectless `W3DScene::renderOneObject` shroud rule.
///
/// An objectless Drawable starts at Clear. Its optional
/// `m_shroudStatusObjectID` only forces Shrouded when the controller is
/// Fogged or worse; PartialClear, Clear, Invalid, and a missing controller all
/// remain Clear. This is intentionally independent of FOW alpha.
#[inline]
pub(super) const fn objectless_drawable_scene_status(
    controller_status: Option<generals_sim::object::ObjectShroudStatus>,
) -> generals_sim::object::ObjectShroudStatus {
    match controller_status {
        Some(status)
            if (status as u8) >= (generals_sim::object::ObjectShroudStatus::Fogged as u8) =>
        {
            generals_sim::object::ObjectShroudStatus::Shrouded
        }
        _ => generals_sim::object::ObjectShroudStatus::Clear,
    }
}

/// One direct Drawable selected by Main's frozen W3D collection for the C++
/// `RTS3DScene::renderOneObject`-equivalent scene dispatch.
///
/// This carries no GameClient handle and does not make a material decision.
/// Its raw status is copied from the same presentation input which reached a
/// real render item; Main owns the synchronous callback that resolves this
/// guarded binding key against GameClient immediately before forward render.
/// One record represents a full Drawable binding, not one source Draw module
/// or mesh, so collection de-duplicates it by the four identity fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrozenDirectDrawableSceneCandidate {
    /// Transient host visual-world identity.
    pub host_epoch: u64,
    pub object_id: ObjectID,
    /// Runtime GameClient Drawable identity captured at the presentation boundary.
    pub drawable_id: u32,
    /// Monotonic identity of this object-to-Drawable association.
    pub binding_generation: u64,
    /// Exact frozen C++ ordinal, never inferred from FOW alpha.
    pub raw_status: generals_sim::object::ObjectShroudStatus,
    /// Frozen direct-host death fact used by the Drawable-owned grace window.
    pub effectively_dead: bool,
}

/// Main-owned result of resolving one [`FrozenDirectDrawableSceneCandidate`]
/// against GameClient at the direct W3D scene boundary.
///
/// This deliberately mirrors only the two direct-drawable outcomes that can
/// be produced for a full object-to-Drawable binding.  It contains no
/// GameClient handle or type so the renderer can retain the outcome without
/// extending GameClient ownership into WGPU.  Input converts GameClient's
/// validated result to this type before returning from the execute callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrozenDirectDrawableSceneOutcome {
    /// C++ `Drawable::isDrawableEffectivelyHidden()` exited before the W3D
    /// render branch.  Main drops the matching object-owned render items.
    HiddenDirectDrawable,
    /// A direct Drawable reached the normal W3D branch.
    RenderDrawable {
        /// Exact post-clear-grace C++ `ObjectShroudStatus`.
        final_status: generals_sim::object::ObjectShroudStatus,
        /// Exact C++ `ss > OBJECTSHROUD_CLEAR` material-pass eligibility.
        pushes_projected_shroud_pass: bool,
    },
}

/// Full-keyed, GameClient-free direct scene result returned to Main.
///
/// Every identity field must match both the candidate that produced real W3D
/// geometry and the current frozen sidecar.  Main deliberately ignores stale,
/// malformed, or ambiguous records rather than letting an ObjectID alone
/// alter a replacement Drawable's render state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrozenDirectDrawableSceneDecision {
    pub host_epoch: u64,
    pub object_id: ObjectID,
    pub drawable_id: u32,
    pub binding_generation: u64,
    pub outcome: FrozenDirectDrawableSceneOutcome,
}

/// Return whether a frozen direct-host candidate is currently fully obscured.
///
/// The input's direct-host lifetime and the sidecar's same-object identity
/// must both match. Missing or objectless entries deliberately fail open here:
/// their C++ W3D branches have distinct shroud behavior and cannot inherit a
/// direct host Drawable's result.
#[cfg(test)]
#[inline]
pub(super) fn frozen_direct_candidate_is_fully_obscured(
    sidecar: &HashMap<ObjectID, FrozenDirectDrawableShroudState>,
    host_epoch: Option<u64>,
    object_id: ObjectID,
    drawable_shroud: crate::presentation_frame::PresentationDrawableShroudFacts,
) -> bool {
    drawable_shroud.lifetime.is_direct_host_object()
        && sidecar.get(&object_id).is_some_and(|state| {
            Some(state.host_epoch) == host_epoch
                && state.object_id == object_id
                && state.drawable_id != 0
                && state.binding_generation != 0
                && state.fully_obscured
        })
}

/// Return whether C++ `RTS3DScene::Visibility_Check` rejects a current direct
/// Drawable before model load.
///
/// Source checks `isDrawableEffectivelyHidden()` (only `m_hidden ||
/// m_hiddenByStealth`) and `getFullyObscuredByShroud()` after frustum
/// acceptance. Both facts come from the same guarded frozen sidecar; missing
/// or objectless entries fail open for their separate C++ branches.
#[inline]
pub(super) fn frozen_direct_candidate_is_scene_culled(
    sidecar: &HashMap<ObjectID, FrozenDirectDrawableShroudState>,
    host_epoch: Option<u64>,
    object_id: ObjectID,
    drawable_shroud: crate::presentation_frame::PresentationDrawableShroudFacts,
) -> bool {
    drawable_shroud.lifetime.is_direct_host_object()
        && sidecar.get(&object_id).is_some_and(|state| {
            Some(state.host_epoch) == host_epoch
                && state.object_id == object_id
                && state.drawable_id != 0
                && state.binding_generation != 0
                && (state.scene_effectively_hidden || state.fully_obscured)
        })
}

/// Reconstruct the scene-dispatch payload for one direct candidate after its
/// immutable Visibility_Check culls have accepted it.
///
/// The raw status/death facts belong to the presentation input, while the
/// binding identity comes only from Main's guarded sidecar. A malformed,
/// stale, or fully-obscured sidecar entry cannot become a scene callback.
#[inline]
pub(super) fn frozen_direct_scene_candidate(
    sidecar: &HashMap<ObjectID, FrozenDirectDrawableShroudState>,
    host_epoch: Option<u64>,
    object_id: ObjectID,
    drawable_shroud: crate::presentation_frame::PresentationDrawableShroudFacts,
) -> Option<FrozenDirectDrawableSceneCandidate> {
    let (raw_status, effectively_dead) = drawable_shroud.direct_game_client_status()?;
    let state = sidecar.get(&object_id)?;
    if Some(state.host_epoch) != host_epoch
        || state.object_id != object_id
        || state.drawable_id == 0
        || state.binding_generation == 0
        || state.scene_effectively_hidden
        || state.fully_obscured
    {
        return None;
    }

    Some(FrozenDirectDrawableSceneCandidate {
        host_epoch: state.host_epoch,
        object_id,
        drawable_id: state.drawable_id,
        binding_generation: state.binding_generation,
        raw_status,
        effectively_dead,
    })
}

/// Admit the exact identity once per collected candidate. At most one
/// binding per ObjectID can match the current world's sidecar.
#[inline]
fn current_direct_candidate(
    sidecar: &HashMap<ObjectID, FrozenDirectDrawableShroudState>,
    host_epoch: Option<u64>,
    candidate: &FrozenDirectDrawableSceneCandidate,
) -> bool {
    Some(candidate.host_epoch) == host_epoch
        && candidate.host_epoch != 0
        && candidate.object_id.0 != 0
        && candidate.drawable_id != 0
        && candidate.binding_generation != 0
        && sidecar.get(&candidate.object_id).is_some_and(|state| {
            state.host_epoch == candidate.host_epoch
                && state.object_id == candidate.object_id
                && state.drawable_id == candidate.drawable_id
                && state.binding_generation == candidate.binding_generation
                && !state.scene_effectively_hidden
                && !state.fully_obscured
        })
}

/// Check the direct scene result's self-contained C++ projected-pass rule.
///
/// This uses the frozen final `ObjectShroudStatus` ordinal, never `ObjectVisibility`
/// or FOW alpha.  A callback result that violates the rule is malformed and
/// cannot be retained on a render item.
#[inline]
pub(super) const fn frozen_direct_scene_outcome_has_valid_pass_eligibility(
    outcome: FrozenDirectDrawableSceneOutcome,
) -> bool {
    match outcome {
        FrozenDirectDrawableSceneOutcome::HiddenDirectDrawable => true,
        FrozenDirectDrawableSceneOutcome::RenderDrawable {
            final_status,
            pushes_projected_shroud_pass,
        } => {
            pushes_projected_shroud_pass
                == ((final_status as u8) > (generals_sim::object::ObjectShroudStatus::Clear as u8))
        }
    }
}

/// Apply the current direct-scene decisions to the render items produced by
/// this frozen collection.
///
/// Only an exact full binding that appears in both the candidate ledger and
/// current sidecar can affect object-owned items.  Conflicting duplicate
/// records fail closed.  Hidden direct Drawables disappear before sort/forward;
/// rendered Drawables retain their exact final status/pass eligibility for the
/// later projected-shroud material pass.
pub(super) fn apply_frozen_direct_scene_decisions_to_render_items(
    render_items: &mut Vec<RenderItem>,
    sidecar: &HashMap<ObjectID, FrozenDirectDrawableShroudState>,
    host_epoch: Option<u64>,
    candidates: &[FrozenDirectDrawableSceneCandidate],
    decisions: impl IntoIterator<Item = FrozenDirectDrawableSceneDecision>,
) {
    if candidates.is_empty() {
        return;
    }
    enum Verdict {
        Waiting,
        Accepted(FrozenDirectDrawableSceneOutcome),
        Conflict,
    }
    let mut ledger = game_engine::common::fast_hash::FxHashMap::with_capacity_and_hasher(
        candidates.len(),
        Default::default(),
    );
    for candidate in candidates {
        if current_direct_candidate(sidecar, host_epoch, candidate) {
            ledger.insert(candidate.object_id, (candidate, Verdict::Waiting));
        }
    }
    for decision in decisions {
        let Some((candidate, verdict)) = ledger.get_mut(&decision.object_id) else { continue };
        if candidate.host_epoch != decision.host_epoch
            || candidate.drawable_id != decision.drawable_id
            || candidate.binding_generation != decision.binding_generation
            || !frozen_direct_scene_outcome_has_valid_pass_eligibility(decision.outcome)
        {
            continue;
        }
        match verdict {
            Verdict::Waiting => *verdict = Verdict::Accepted(decision.outcome),
            Verdict::Accepted(previous) if *previous != decision.outcome => {
                *verdict = Verdict::Conflict;
            }
            _ => {}
        }
    }

    render_items.retain_mut(|item| {
        let RenderItemOwner::Object(id) = item.owner else { return true };
        let Some((_, Verdict::Accepted(outcome))) = ledger.get(&id) else { return true };
        match *outcome {
            FrozenDirectDrawableSceneOutcome::HiddenDirectDrawable => false,
            FrozenDirectDrawableSceneOutcome::RenderDrawable {
                final_status,
                pushes_projected_shroud_pass,
            } => {
                item.set_frozen_direct_scene_shroud(FrozenDirectSceneShroudRenderState {
                    final_status,
                    pushes_projected_shroud_pass,
                });
                true
            }
        }
    });
}

mod frame_input;
pub use frame_input::*;

mod filter_scene;
#[cfg(feature = "game_client")]
mod native_terrain_admission;
mod native_terrain_owner;
#[cfg(feature = "game_client")]
mod native_tree_mesh;
#[cfg(feature = "game_client")]
pub use native_terrain_owner::append_terrain_prop_model_items;
#[cfg(feature = "game_client")]
mod native_projected_shadows;
#[cfg(feature = "game_client")]
mod native_terrain_pass;
#[cfg(feature = "game_client")]
mod native_waypoint_overlay;

/// Scene decisions retained with the exact mesh collection. A worker redraw
/// cannot consult the live Drawable owner or the next draw's transient sidecar.
struct CollectedScene {
    publication: Arc<crate::presentation_frame::ScenePublication>,
    camera_lock: Option<FrozenDirectDrawableSceneCandidate>,
}

/// Main render pipeline - equivalent to C++ SAGE RenderPipeline
pub struct RenderPipeline {
    /// Map-native mutable presentation state belongs to this receiving pipeline.
    #[cfg(feature = "game_client")]
    native_terrain: Option<game_client::terrain::terrain_visual::TerrainVisualImpl>,
    #[cfg(feature = "game_client")]
    shadow_anchors: native_projected_shadows::ShadowAnchors,

    // WW3D renderer bridge
    pub(crate) forward_pass: ForwardPass,
    #[cfg(feature = "game_client")]
    view_filter_resources: game_client::display::shader_filter::ShaderFilterResources,
    #[cfg(feature = "game_client")]
    camera_fade_resources: game_client::display::status_circle::CameraFadeResources,
    /// GPU selection shaders/pipelines live with this render pipeline's device.
    /// Frame callbacks clone the Arc so in-flight draws retain their resources.
    selection_renderer_cache: crate::graphics::selection_renderer::SelectionRendererCache,

    pub(super) occlusion_roster: Option<crate::graphics::occlusion_bridge::OcclusionRoster>,
    pub(super) occlusion_overlay_pipeline:
        Option<Arc<crate::graphics::occlusion_bridge::OcclusionOverlayPipeline>>,

    // Minimap FOW renderer
    minimap_renderer: Option<MinimapTextureRenderer>,
    minimap_base_needs_refresh: bool,
    heightmap_path_hint: Option<String>,
    pending_heightmap_hint_load: bool,
    skybox_textures_hint: Option<[String; 5]>,
    skybox_enabled: bool,
    heightmap_world_size: Option<(f32, f32)>,
    #[cfg(feature = "game_client")]
    radar_terrain_colors: Option<game_client::terrain::terrain_visual::FrozenRadarTerrainColors>,
    /// Bumped when `radar_terrain_colors` is replaced so the host can re-admit once.
    #[cfg(feature = "game_client")]
    radar_terrain_colors_generation: u64,
    #[cfg(feature = "game_client")]
    pub(crate) radar_terrain_colors_admitted_generation: u64,
    /// Object/forward lighting selected at map activation.
    cached_lighting: Option<CachedLighting>,
    /// Terrain uses its own GameData `TerrainLighting*` record. Keeping this
    /// separate prevents object-scene lighting from being reused for terrain
    /// when the authored arrays differ.
    cached_terrain_lighting: Option<CachedLighting>,
    model_warmup: pipeline_prewarm::ModelWarmup,
    /// Exact external HLOD aggregate identities already attempted by the
    /// bounded prewarm path. Collection itself must remain cache-only, and a
    /// missing source token must not cause archive I/O every rendered frame.
    hlod_aggregate_prewarm_attempts: HashSet<String>,

    // Render items for current frame
    render_items: Vec<RenderItem>,

    /// Opt-in `-interpolate` root-blend state; disabled leaves collect untouched.
    interpolation: render_interpolation::RenderInterpolation,
    wheels: wheel_motion::Wheels,
    soldiers: soldier::Soldiers,
    ruins: ruins::Ruins,
    remains: ruins::remains::Remains,

    /// Immutable native W3D observations from the completed model collection.
    committed_host_ghost_draws:
        Vec<crate::game_logic::game_logic::world_objects::fog_ghosts::CommittedHostGhostDraw>,

    // Rendering state
    frame_number: u64,
    current_pass: Option<RenderPass>,

    // FOW state
    current_player_id: u32, // Which player is viewing (for FOW queries)
    missing_ini_objects: HashSet<String>,
    /// Cached INI primary-texture fallback per object template name so untextured
    /// meshes avoid locking `application_assets` and scanning INI every frame.
    template_fallback_texture_cache: HashMap<String, Option<String>>,
    /// Failed asset resolutions are local to this renderer; no global lock or
    /// cross-pipeline suppression of retries. Fresh instances start empty.
    failed_model_resolutions: pipeline_collect::FailedModelResolutions,
    /// Publication whose world meshes were successfully collected and drawn.
    /// A new snapshot may be installed several host wakes before its first draw.
    collected_scene: Option<CollectedScene>,
    /// When `true`, `execute` reuses the last
    /// collected `render_items` without touching `native_draw_world` or `graphics_system`
    /// (used while `SimWorker` owns the scene for a 30 Hz tick).
    reuse_collected_items: bool,
    /// Enhanced sinking-wreck clocks and air sites owned by this renderer.
    sinking_hulls: crate::presentation_frame::SinkingHulls,
    /// Every building site, until the last of it is gone.
    sites: building_sites::Sites,
    debug_last_alive_objects: usize,
    pub(crate) debug_last_terrain_chunks: usize,
    pub(crate) debug_last_terrain_visible_chunks: usize,
    pub(crate) debug_last_terrain_total_chunks: usize,
    pub(crate) debug_last_selection_indicators: usize,
    pub(crate) debug_last_ui_draw_items: usize,
    /// Live GameLogic object identity reads in unit mesh pass (0 when presentation owns pass).
    debug_last_live_unit_identity_reads: usize,
    /// Live GameLogic dual-reads while a presentation frame is installed (must stay 0).
    debug_last_presentation_live_fallback_reads: usize,
    debug_last_fow_filtered: usize,
    debug_last_frustum_culled: usize,
    /// Last execute wall ms (present path).
    debug_last_present_ms: f32,
    debug_last_collect_ms: f32,
    debug_last_terrain_ms: f32,
    debug_last_forward_ms: f32,
    debug_last_model_missing: usize,
    debug_last_deferred_model_loads: usize,
    debug_last_deferred_model_load_budget: usize,
    debug_last_model_budget_skips: usize,
    debug_last_zero_mesh_models: usize,
    debug_last_missing_model_samples: Vec<String>,
    debug_warned_bad_mesh_transforms: HashSet<String>,
    model_cull_bounds_cache: HashMap<String, (Vec3, f32)>,
    /// Canonical per-session Draw state; device/cache services stay on the pipeline.
    #[cfg(feature = "game_client")]
    native_draw_world: game_client::core::scene_access::SceneOwner<NativeDrawWorld>,
    #[cfg(not(feature = "game_client"))]
    native_draw_world: NativeDrawWorld,
    frame_poses: installed_draw_pose::FramePoses,
    /// Exact active W3D ghost scene frozen at the latest GameClient bridge
    /// boundary. It is not a normal Drawable/FOW-alpha stream.
    #[cfg(feature = "game_client")]
    frozen_ghost_scene: Option<game_client::render_bridge::FrozenGhostSceneFrame>,
    /// Last actual WW3D Sync admitted by NativeDisplay; not a refresh clock.
    animation_sync_ms: u32,
    /// When set, collect_render_items prefers presentation-owned transforms/model keys.
    presentation_frame: Option<Arc<crate::presentation_frame::PresentationFrame>>,
    unit_preparation: crate::presentation_frame::render_worker::UnitPreparation,
    /// Frozen specialized module values bound to this exact immutable frame.
    #[cfg(feature = "game_client")]
    frozen_specialized_draw: Option<specialized_draw_inputs::FrozenSpecializedDrawFrame>,
    #[cfg(feature = "game_client")]
    frozen_material_draw: Option<material_draw_inputs::FrozenMaterialDrawFrame>,
    /// Immutable direct-host shroud visibility captured from GameClient for
    /// this presentation frame. It is replaced, never merged, at every Main
    /// render boundary so object IDs cannot carry across frame/world changes.
    presentation_direct_shroud_states: HashMap<ObjectID, FrozenDirectDrawableShroudState>,
    /// The only host epoch accepted by the direct shroud sidecar currently
    /// installed for this presentation handoff.  The ObjectID map is merely a
    /// short-lived lookup index; each value retains its complete binding key.
    presentation_direct_shroud_host_epoch: Option<u64>,
    /// C++ W3DView viewport height / display height (Default bar = 0.80).
    tactical_viewport: crate::presentation_frame::camera::viewport::TacticalViewport,
}

pub(super) const DEFAULT_SKYBOX_TEXTURES: [&str; 5] = [
    "TSMorningN.tga",
    "TSMorningE.tga",
    "TSMorningS.tga",
    "TSMorningW.tga",
    "TSMorningT.tga",
];

#[derive(Debug, Clone, PartialEq)]
pub(super) struct ObjectAnimationState {
    /// Exact selected W3D animation from the frozen source Draw state. `None`
    /// deliberately means bind pose; it must not silently become W3D clip 0.
    animation_binding_key: Option<crate::assets::W3dAnimationBindingKey>,
    /// Full frozen `Hierarchy.Animation` identity.  The process-local binding
    /// key alone cannot be saved: local index zero on one model says nothing
    /// about a different model after a load.
    animation_identity: String,
    current_frame: f32,
    frame_rate: f32,
    num_frames: u32,
    mode: crate::assets::AuthoredDrawAnimationMode,
    last_sync_ms: u32,
    previous_frame: f32,
    frame_rate_multiplier: f32,
    direction: f32,
    playback_mode: crate::assets::AuthoredDrawAnimationMode,
}

/// Stable selected Draw identity for renderer-local state.  This deliberately
/// mirrors the identity carried by `ClientDrawableStateSnapshot`, but remains
/// a private render-time record rather than a second save representation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FrozenVisualDrawIdentity {
    pub source_template_name: String,
    pub model_key: String,
    pub selected_condition_state_index: u32,
    pub animation: Option<FrozenVisualAnimationIdentity>,
}

/// The serializable portion of a frozen HAnim selection, excluding its moving
/// current frame.  Keeping this separate lets a Draw identity remain `Eq` and
/// prevents a saved frame number from becoming source-selection authority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FrozenVisualAnimationIdentity {
    pub hierarchy_animation: String,
    pub mode: crate::save_load::snapshot::ClientDrawableAnimationMode,
}

pub(super) use generals_presentation::drawable_state::BarrelRecoil as ObjectWeaponRecoilState;

use installed_draw_pose::ObjectVisualState;

/// Clear renderer-local state whose keys are meaningful only within one live
/// game world.  Keep this separate from asset caches: a model or texture can
/// safely serve another map, whereas an `(ObjectId, Draw-module)` timeline
/// cannot because object IDs are reused after `GameLogic::reset`.
///
/// `T` keeps the pure state transition independently testable without making
/// a WGPU-backed [`RenderPipeline`] fixture just to exercise this lifecycle.
fn clear_visual_world_state_components<T>(
    drawable_visual_states: &mut native_draw_world::DrawableVisualStates,
    render_items: &mut Vec<T>,
    current_pass: &mut Option<RenderPass>,
) {
    drawable_visual_states.clear();
    render_items.clear();
    *current_pass = None;
}

/// Log budgets and probe cadence belong to one renderer, including when
/// several renderers execute on the same host thread.
#[derive(Default)]
struct ForwardDiagnostics {
    frames: usize,
    low_vertex_color_warnings: u8,
    explicit_vertex_color_debugs: u8,
    disabled_color_mask_warnings: u8,
}

/// Forward rendering pass powered by the WW3D renderer backend.
pub struct ForwardPass {
    diagnostics: ForwardDiagnostics,
    pub(crate) renderer: WgpuMainRenderer,
    application_assets: Option<Arc<Mutex<crate::assets::AssetManager>>>,
    mesh_cache: HashMap<String, Arc<forward_render::CachedMesh>>,
    mesh_cache_key: String,
    field_models: field_model::Library,
    begin_frame_ms: f32,
    finish_frame_ms: f32,
    texture_cache: HashMap<String, Arc<TextureClass>>,
    /// Host-shared retail content (texture payloads/classes across engines).
    shared_retail: Option<crate::assets::ww3d_asset_manager::SharedRetailContent>,
    texture_dirs: crate::assets::archive::TextureDirectories,
    pending_texture_stream: VecDeque<String>,
    queued_texture_stream: HashSet<String>,
    fallback_texture: Option<Arc<TextureClass>>,
    camera: CameraClass,
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    /// GPU lifetime for Main's immutable projected terrain-shroud snapshot.
    projected_shroud_uploader: crate::graphics::ProjectedShroudGpuUploader,
    /// Per-frame C++ ghost light environment. Ghost meshes are always fogged
    /// and must not inherit the ordinary object/FOW light environment.
    ghost_lighting_environment: Option<Arc<LightEnvironmentClass>>,
    object_scene_lights: [Option<crate::presentation_frame::PresentationPrimaryGlobalLight>;
        game_engine::common::ini::ini_game_data::MAX_GLOBAL_LIGHTS],
    /// Immutable native UI input for this render handoff; never a camera owner.
    native_radar_frame: Option<crate::graphics::ui_radar::NativeRadarFrame>,
    pub(super) pending_occlusion: Option<crate::graphics::occlusion_bridge::OcclusionFrame>,
    pub(super) occlusion_color_bindings:
        crate::graphics::occlusion_bridge::OcclusionColorBindGroupCache,
    tactical_viewport: crate::presentation_frame::camera::viewport::TacticalViewport,
    scene_effects: ww3d_renderer_3d::rendering::post_process::SceneEffects,
    temporal_sample: u32,
    temporal_camera: Option<Mat4>,
    temporal_phase: u32,
    /// Live SegLine vertex buffer (created on first laser upload).
    laser_vertex_buffer: Option<Arc<wgpu::Buffer>>,
    laser_vertex_capacity: usize,
    laser_vertices_uploaded: u32,
    laser_draw_gpu: Option<crate::graphics::laser_draw::LaserDrawGpu>,
    #[cfg(feature = "game_client")]
    pending_waypoint_overlay: Vec<crate::presentation_frame::waypoint_overlay::WaypointOverlayPath>,
    #[cfg(feature = "game_client")]
    waypoint_ribbon_gpu: Option<native_waypoint_overlay::WaypointRibbonGpu>,
    /// The active Main WGPU frame owns particle presentation.  Keeping this
    /// renderer with the ForwardPass avoids GameClient::Display creating or
    /// presenting a second surface.
    #[cfg(feature = "game_client")]
    particle_renderer: Option<game_client::effects::ParticleRenderer>,
    #[cfg(feature = "game_client")]
    pending_client_effects: std::collections::VecDeque<NativeClientEffectFrame>,
    /// Experimental toggleable 2D sprite-stacking renderer (`GENERALS_SPRITE_STACK=1`).
    /// `None` when disabled (zero overhead on the standard 3D renderer).
    sprite_stack: Option<crate::graphics::sprite_stack::SpriteStackRenderer>,
}

pub(super) enum RenderModelLoadResult {
    Ready(Arc<W3DModel>),
    Deferred,
    SkippedByBudget,
    Failed,
}

mod installed_draw_pose;
#[cfg(feature = "game_client")]
mod native_auxiliary_draw;
#[cfg(feature = "game_client")]
mod native_draw_admission;
#[cfg(feature = "game_client")]
mod native_draw_source;
#[cfg(feature = "game_client")]
pub(crate) use native_draw_source::NativeDrawSource;
pub(crate) mod native_draw_world;
pub(crate) use native_draw_world::NativeDrawWorld;
pub(crate) use pipeline_collect::FailedModelResolutions;
pub(crate) mod native_pose_loan;
pub(crate) use installed_draw_pose::NativeCameraPoseUnavailable;
mod building_sites;
mod field_model;
pub(super) use field_model::Replacement;
mod forward_materials;
mod forward_render;
mod hlod_aggregate_render;
#[cfg(feature = "game_client")]
mod material_draw_inputs;
#[cfg(feature = "game_client")]
mod particle_camera;
#[cfg(feature = "game_client")]
pub use particle_camera::NativeParticleFrame;
mod pipeline_collect;
mod pipeline_debug;
mod pipeline_drawable_state;
mod stride_fallback;
mod pipeline_execute;
mod pipeline_lifecycle;
mod pipeline_minimap;
mod pipeline_prewarm;
mod render_interpolation;
pub(in crate::graphics) mod ruins;
pub(in crate::graphics) mod soldier;
mod wheel_motion;
pub(super) mod wheel_mesh;

#[cfg(feature = "game_client")]
mod specialized_draw_inputs;

#[cfg(test)]
mod tests;

/// The native renderer commits this packed house color before ghost cloning.
/// It is derived from the same authored host color used by ordinary geometry.
fn native_ghost_color(color: [f32; 4]) -> Option<u32> {
    if !color.iter().all(|component| component.is_finite()) {
        return None;
    }
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    Some(
        (channel(color[3]) << 24)
            | (channel(color[0]) << 16)
            | (channel(color[1]) << 8)
            | channel(color[2]),
    )
}

impl RenderPipeline {
    pub(crate) fn sprite_stack_pick_hit(
        &self,
        id: crate::game_logic::ObjectId,
        start: glam::Vec3,
        delta: glam::Vec3,
    ) -> Option<Option<f32>> {
        self.forward_pass.sprite_stack_pick_hit(id, start, delta)
    }

    pub(crate) fn sprite_stack_overlaps_screen_rect(
        &self,
        id: crate::game_logic::ObjectId,
        inv_view_proj: glam::Mat4,
        lo: glam::Vec2,
        hi: glam::Vec2,
        viewport: glam::Vec2,
    ) -> Option<bool> {
        self.forward_pass
            .sprite_stack_overlaps_screen_rect(id, inv_view_proj, lo, hi, viewport)
    }

    pub(crate) fn take_committed_host_ghost_draws(
        &mut self,
    ) -> Vec<crate::game_logic::game_logic::world_objects::fog_ghosts::CommittedHostGhostDraw> {
        std::mem::take(&mut self.committed_host_ghost_draws)
    }
}

#[cfg(all(test, feature = "game_client", not(target_arch = "wasm32")))]
mod view_filter_phase_tests;

#[cfg(all(test, feature = "game_client"))]
pub(crate) mod locked_filter_gpu_tests;

#[path = "animation_sync.rs"]
mod animation_sync;

#[cfg(all(test, feature = "game_client"))]
mod native_draw_receiver_tests;

#[cfg(feature = "game_client")]
struct NativeClientEffectFrame {
    uniforms: game_client::effects::particle_renderer::ParticleUniforms,
    radius_items: Vec<game_client::effects::decals::DecalRenderItem>,
    particles: Option<NativeParticleFrame>,
}

#[cfg(feature = "game_client")]
mod native_frame_receiver;
#[cfg(all(feature = "game_client", feature = "integration-tests"))]
pub use native_frame_receiver::{NativeDrawableMeshObservation, NativeFrameRenderReceiver};
#[cfg(all(feature = "game_client", not(feature = "integration-tests")))]
pub(crate) use native_frame_receiver::{NativeDrawableMeshObservation, NativeFrameRenderReceiver};
#[cfg(feature = "game_client")]
mod supply_draw;
#[cfg(feature = "integration-tests")]
pub use native_pose_loan::NativeInstalledPoseLoan;
