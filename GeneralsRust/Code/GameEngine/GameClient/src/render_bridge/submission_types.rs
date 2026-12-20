use super::*;

// ---------------------------------------------------------------------------
// Re-exports from GameLogic that the bridge needs to inspect
// ---------------------------------------------------------------------------

/// Newtype wrapper for a drawable identifier coming from GameLogic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DrawableId(pub u32);

/// Bitflags that the bridge receives from GameLogic draw modules.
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

// ---------------------------------------------------------------------------
// Render-state overrides derived from condition flags
// ---------------------------------------------------------------------------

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

impl RenderStateOverrides {
    pub fn from_condition_flags(flags: RenderConditionFlags) -> Self {
        let mut s = Self::default();

        if flags.contains(RenderConditionFlags::AWAITING_CONSTRUCTION) {
            s.hidden = true;
            return s;
        }

        if flags.contains(RenderConditionFlags::REALLY_DAMAGED) {
            s.damage_overlay = 1.0;
        } else if flags.contains(RenderConditionFlags::DAMAGED) {
            s.damage_overlay = 0.5;
        } else if flags.contains(RenderConditionFlags::RUBBLE) {
            s.damage_overlay = 1.0;
            s.opacity = 0.8;
        }

        if flags.contains(RenderConditionFlags::ACTIVELY_CONSTRUCTED) {
            s.construction_tint = Some([0.6, 0.6, 0.6]);
            s.opacity = 1.0;
        } else if flags.contains(RenderConditionFlags::PARTIALLY_CONSTRUCTED) {
            s.construction_tint = Some([0.5, 0.5, 0.5]);
            s.opacity = 0.7;
        }

        s.apply_night_map = flags.contains(RenderConditionFlags::NIGHT);
        s.apply_snow_map = flags.contains(RenderConditionFlags::SNOW);

        if flags.contains(RenderConditionFlags::AFLAME) {
            s.emissive_tint = [1.0, 0.4, 0.05];
        } else if flags.contains(RenderConditionFlags::SMOLDERING) {
            s.emissive_tint = [0.3, 0.15, 0.05];
        }

        s.selected = flags.contains(RenderConditionFlags::SELECTED);

        if flags.contains(RenderConditionFlags::DISGUISED) {
            s.emissive_tint = [
                s.emissive_tint[0] + 0.05,
                s.emissive_tint[1] + 0.05,
                s.emissive_tint[2] + 0.05,
            ];
        }

        if flags.contains(RenderConditionFlags::TOPPLED)
            || flags.contains(RenderConditionFlags::FLOODED)
        {
            s.opacity = 0.6;
        }

        s
    }
}

// ---------------------------------------------------------------------------
// Bone override data for animated models
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// Per-frame draw submission
// ---------------------------------------------------------------------------

/// Per-frame projectile stream submission.
///
/// Carries segmented polyline data written by GameLogic's
/// `W3DProjectileStreamDraw::do_draw_module()` through DRAWABLE_STATE, ready
/// for the Device renderer to consume.
#[derive(Debug, Clone)]
pub struct ProjectileStreamSubmission {
    /// Drawable (object) ID that owns this stream.
    pub drawable_id: u32,
    /// Segmented polylines — each inner Vec is one continuous line segment.
    pub lines: Vec<Vec<glam::Vec3>>,
    /// Texture name for the stream visual.
    pub texture_name: String,
    /// Stream width in world units.
    pub width: f32,
    /// UV tile repeat factor along the stream.
    pub tile_factor: f32,
    /// UV scroll speed along the stream axis.
    pub scroll_rate: f32,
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

// ---------------------------------------------------------------------------
// Main Render Bridge
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct RenderBridgeStats {
    pub submissions_received: usize,
    pub culled: usize,
    pub rendered: usize,
    pub opaque_draws: usize,
    pub transparent_draws: usize,
    pub hidden: usize,
    pub bridge_time_s: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshUvOverrideStateSummary {
    pub mesh_name_prefix: String,
    pub u_offset_bits: u32,
    pub v_offset_bits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubObjectVisibilityStateSummary {
    pub sub_object_name: String,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderObjectStateSummary {
    pub drawable_id: u32,
    pub model_name: String,
    pub layer_name: String,
    pub transparent: bool,
    pub sort_level: i32,
    pub condition_bits: u64,
    pub opacity_bits: u32,
    pub damage_overlay_bits: u32,
    pub selected: bool,
    pub night: bool,
    pub snow: bool,
    pub hidden: bool,
    pub mesh_uv_override_count: usize,
    pub mesh_uv_overrides: Vec<MeshUvOverrideStateSummary>,
    pub sub_object_visibility_count: usize,
    pub sub_object_visibility: Vec<SubObjectVisibilityStateSummary>,
    pub bone_override_count: usize,
    pub animation_name: Option<String>,
    pub world_translation_bits: [u32; 3],
    pub bounding_radius_bits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectileStreamStateSummary {
    pub drawable_id: u32,
    pub line_count: usize,
    pub point_count: usize,
    pub texture_name: String,
    pub width_bits: u32,
    pub tile_factor_bits: u32,
    pub scroll_rate_bits: u32,
}

#[derive(Debug, Clone)]
pub struct RenderFrameStateSummary {
    pub stats: RenderBridgeStats,
    pub objects: Vec<RenderObjectStateSummary>,
    pub projectile_streams: Vec<ProjectileStreamStateSummary>,
    pub fingerprint: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelResolution {
    Asset,
}

#[derive(Debug, Clone)]
pub struct DrainedDrawSubmission {
    pub submission: DrawSubmission,
    pub is_transparent: bool,
    pub model_resolution: Option<ModelResolution>,
}

/// Immutable, fully-owned W3D ghost scene at one Main render boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct FrozenGhostSceneFrame {
    pub revision: u64,
    pub snapshots: Vec<FrozenW3DGhostSnapshot>,
    pub hidden_parent_object_ids: Vec<u32>,
}

impl RenderObjectStateSummary {
    pub(super) fn from_submission(
        submission: &DrawSubmission,
        layer_name: &str,
        transparent_layer: bool,
    ) -> Self {
        let translation = submission
            .world_transform
            .transform_point3(glam::Vec3::ZERO);
        Self {
            drawable_id: submission.drawable_id.0,
            model_name: submission.model_name.clone(),
            layer_name: layer_name.to_string(),
            transparent: transparent_layer || submission.transparent,
            sort_level: submission.sort_level,
            condition_bits: submission.condition_flags.bits(),
            opacity_bits: submission.render_state.opacity.to_bits(),
            damage_overlay_bits: submission.render_state.damage_overlay.to_bits(),
            selected: submission.render_state.selected,
            night: submission.render_state.apply_night_map,
            snow: submission.render_state.apply_snow_map,
            hidden: submission.render_state.hidden,
            mesh_uv_override_count: submission.mesh_uv_overrides.len(),
            mesh_uv_overrides: submission
                .mesh_uv_overrides
                .iter()
                .map(MeshUvOverrideStateSummary::from_override)
                .collect(),
            sub_object_visibility_count: submission.sub_object_visibility.len(),
            sub_object_visibility: submission
                .sub_object_visibility
                .iter()
                .map(SubObjectVisibilityStateSummary::from_visibility)
                .collect(),
            bone_override_count: submission.bone_overrides.len(),
            animation_name: submission.animation_name.clone(),
            world_translation_bits: [
                translation.x.to_bits(),
                translation.y.to_bits(),
                translation.z.to_bits(),
            ],
            bounding_radius_bits: submission.bounding_sphere.radius.to_bits(),
        }
    }
}

impl MeshUvOverrideStateSummary {
    fn from_override(uv_override: &MeshUvOverride) -> Self {
        Self {
            mesh_name_prefix: uv_override.mesh_name_prefix.clone(),
            u_offset_bits: uv_override.u_offset.to_bits(),
            v_offset_bits: uv_override.v_offset.to_bits(),
        }
    }
}

impl SubObjectVisibilityStateSummary {
    fn from_visibility(visibility: &SubObjectVisibility) -> Self {
        Self {
            sub_object_name: visibility.sub_object_name.clone(),
            hidden: visibility.hidden,
        }
    }
}

impl ProjectileStreamStateSummary {
    pub(super) fn from_submission(submission: &ProjectileStreamSubmission) -> Self {
        Self {
            drawable_id: submission.drawable_id,
            line_count: submission.lines.len(),
            point_count: submission.lines.iter().map(Vec::len).sum(),
            texture_name: submission.texture_name.clone(),
            width_bits: submission.width.to_bits(),
            tile_factor_bits: submission.tile_factor.to_bits(),
            scroll_rate_bits: submission.scroll_rate.to_bits(),
        }
    }
}
