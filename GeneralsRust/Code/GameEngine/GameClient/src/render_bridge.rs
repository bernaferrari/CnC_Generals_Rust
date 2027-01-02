//! Model draws the host queues for its own render pipeline, such as building
//! placement previews.

use generals_presentation::draw::{ModelDrawSourceIdentity, ModelDrawWeaponBoneBindings};
use generals_sim::w3d_ghost::FrozenW3DGhostSnapshot;
use ww3d_assets::AssetManager;
use ww3d_core::animation::AnimationMode;
use ww3d_core::material::BlendMode;
use ww3d_core::{AABox, BoundingSphere};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DrawableId(pub u32);

bitflags::bitflags! {
    /// Rendering-relevant model condition flags.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct RenderConditionFlags: u64 {
        const PRISTINE             = 1 <<  0;
        const DAMAGED              = 1 <<  1;
        const REALLY_DAMAGED       = 1 <<  2;
        const RUBBLE               = 1 <<  3;
        const MOVING               = 1 <<  4;
        const FIRING_PRIMARY       = 1 <<  5;
        const FIRING_SECONDARY     = 1 <<  6;
        const SELECTED             = 1 <<  8;
        const NIGHT                = 1 << 15;
        const SNOW                 = 1 << 16;
        const ACTIVELY_CONSTRUCTED = 1 << 11;
        const PARTIALLY_CONSTRUCTED = 1 << 12;
        const AWAITING_CONSTRUCTION = 1 << 13;
        const CONSTRUCTION_COMPLETE = 1 << 14;
        const DOOR_1_OPENING       = 1 << 20;
        const DOOR_1_CLOSING       = 1 << 22;
        const DOOR_2_OPENING       = 1 << 23;
        const DOOR_2_CLOSING       = 1 << 25;
        const DISGUISED            = 1 << 60;
        const TOPPLED              = 1 << 61;
        const FLOODED              = 1 << 62;
        const AFLAME               = 1 << 52;
        const SMOLDERING           = 1 << 53;
    }
}

/// Per-object render-state overrides that the bridge computes from
/// `RenderConditionFlags` and applies to WWVegas render objects.
#[derive(Debug, Clone)]
pub struct RenderStateOverrides {
    pub opacity: f32,
    pub emissive_tint: [f32; 3],
    pub apply_night_map: bool,
    pub apply_snow_map: bool,
    pub construction_tint: Option<[f32; 3]>,
    pub damage_overlay: f32,
    pub selected: bool,
    pub hidden: bool,
    pub blend_override: Option<BlendMode>,
    pub wireframe: bool,
}

impl Default for RenderStateOverrides {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            emissive_tint: [0.0; 3],
            apply_night_map: false,
            apply_snow_map: false,
            construction_tint: None,
            damage_overlay: 0.0,
            selected: false,
            hidden: false,
            blend_override: None,
            wireframe: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BoneOverride {
    pub bone_index: i32,
    pub bone_name: Option<String>,
    pub transform: glam::Mat4,
}

#[derive(Debug, Clone)]
pub struct MeshUvOverride {
    pub mesh_name_prefix: String,
    pub u_offset: f32,
    pub v_offset: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubObjectVisibility {
    pub sub_object_name: String,
    pub hidden: bool,
}

#[derive(Debug, Clone)]
pub struct DrawSubmission {
    /// Client DrawableID allocated by the GameClient.  It is not a gameplay
    /// ObjectID and must never be cast to one by a renderer.
    pub drawable_id: DrawableId,
    /// Renderer-owned generation assigned when this exact submission is
    /// accepted by `RenderBridge::flush`.  It is intentionally absent while
    /// the DrawModule result is merely pending, so ghost capture cannot use a
    /// stale or guessed frame identity.
    pub capture_window_generation: Option<u64>,
    /// Explicit gameplay ownership for Main/FOW/render-item association.  An
    /// unbound legacy submission is intentionally left as `None` so consumers
    /// can fail closed instead of guessing from independent ID counters.
    pub owner_object_id: Option<u32>,
    /// C++ `DrawableInfo::m_shroudStatusObjectID` for an objectless
    /// drawable. This is a controller lookup only; it is deliberately not
    /// converted into a gameplay owner or a FOW alpha value by the bridge.
    pub shroud_status_object_id: Option<u32>,
    /// C++ draw-module execution identity carried from the logic bridge.
    /// `None` denotes the BasicDrawable template fallback rather than a W3D
    /// DrawModule result.
    pub legacy_model_draw_source: Option<ModelDrawSourceIdentity>,
    /// Selected-state authored weapon bases, kept as names rather than local
    /// W3D pivot indices so a downstream renderer can revalidate topology.
    pub legacy_weapon_bone_bindings: Option<ModelDrawWeaponBoneBindings>,
    /// The transform set on the live W3D render object by the committed
    /// W3DModelDraw path.  This is separate from the presentation transform
    /// used by generic scene submissions; `None` is intentionally fail-closed.
    pub legacy_render_object_transform: Option<glam::Mat4>,
    /// The exact object scale passed to the live W3D render object.
    pub legacy_render_object_scale: Option<f32>,
    /// The exact object ARGB color passed to the live W3D render object.
    pub legacy_render_object_color: Option<u32>,
    pub model_name: String,
    pub world_transform: glam::Mat4,
    pub condition_flags: RenderConditionFlags,
    pub render_state: RenderStateOverrides,
    pub bone_overrides: Vec<BoneOverride>,
    pub mesh_uv_overrides: Vec<MeshUvOverride>,
    pub sub_object_visibility: Vec<SubObjectVisibility>,
    pub animation_name: Option<String>,
    pub animation_mode: Option<AnimationMode>,
    pub animation_time: f32,
    pub bounding_sphere: BoundingSphere,
    pub bounding_box: AABox,
    pub sort_level: i32,
    pub opaque: bool,
    pub transparent: bool,
    pub cast_shadow: bool,
}

impl Default for DrawSubmission {
    fn default() -> Self {
        Self {
            drawable_id: DrawableId(0),
            capture_window_generation: None,
            owner_object_id: None,
            shroud_status_object_id: None,
            legacy_model_draw_source: None,
            legacy_weapon_bone_bindings: None,
            legacy_render_object_transform: None,
            legacy_render_object_scale: None,
            legacy_render_object_color: None,
            model_name: String::new(),
            world_transform: glam::Mat4::IDENTITY,
            condition_flags: RenderConditionFlags::empty(),
            render_state: RenderStateOverrides::default(),
            bone_overrides: Vec::new(),
            mesh_uv_overrides: Vec::new(),
            sub_object_visibility: Vec::new(),
            animation_name: None,
            animation_mode: None,
            animation_time: 0.0,
            bounding_sphere: BoundingSphere::zero(),
            bounding_box: AABox::zero(),
            sort_level: 0,
            opaque: true,
            transparent: false,
            cast_shadow: true,
        }
    }
}

/// Immutable, fully-owned W3D ghost scene at one Main render boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct FrozenGhostSceneFrame {
    pub revision: u64,
    pub snapshots: Vec<FrozenW3DGhostSnapshot>,
    pub hidden_parent_object_ids: Vec<u32>,
}

#[derive(Default)]
pub struct RenderBridge {
    pending: Vec<DrawSubmission>,
    asset_manager: AssetManager,
}

impl RenderBridge {
    pub fn new() -> Self {
        Self::default()
    }

    /// Drop draws queued by a world whose drawables are gone.
    pub fn reset_world_after_drawable_retirement(&mut self) {
        self.pending.clear();
    }

    pub fn submit(&mut self, submission: DrawSubmission) {
        self.pending.push(submission);
    }

    pub fn take_pending(&mut self) -> Vec<DrawSubmission> {
        std::mem::take(&mut self.pending)
    }

    pub fn asset_manager(&self) -> &AssetManager {
        &self.asset_manager
    }

    pub fn asset_manager_mut(&mut self) -> &mut AssetManager {
        &mut self.asset_manager
    }
}
