//! Core Drawable trait and implementations.
//!
//! Live `crate::drawable::drawable` module (C++ Drawable.cpp / Drawable.h).
//! Split by domain from the former `drawable/drawable.rs` god-file. Public
//! names stay identical so `crate::drawable::drawable::*` keeps working.

use std::any::Any;
use std::sync::atomic::AtomicU8;

use crate::drawable::DrawableShroudClearState;
use crate::drawable_info::DrawableInfo;
use game_engine::common::audio::audio_event_rts::AudioEventRts;
use game_engine::common::audio::dynamic_audio_event_info::DynamicAudioEventInfo;
use game_engine::common::bit_flags::{ModelConditionBitFlags, create_model_condition_flags};
use gamelogic::object::registry::OBJECT_REGISTRY;

#[cfg(test)]
mod ambient_load_tests;
mod ambient_services;
mod archive;
mod archive_dispatch;
mod basic_core;
pub use ambient_services::{NativeAmbientAudio, NativeAmbientChange, NativeAmbientUpdate};
pub use archive::{
    BasicDrawableArchive, CustomAmbientArchive, DrawableModuleArchive, DynamicAudioOverrideArchive,
};
pub use archive_dispatch::{capture_drawable_module_state, restore_drawable_module_state};
mod basic_drawable_trait;
mod basic_modules;
mod basic_overlay;
mod basic_visual;
mod condition_apply;
mod draw_module;
mod drawable_trait;
mod hidden_status;
mod icons;
mod leftover;
mod material_pass;
mod native_client_retirement;
mod native_client_update;
mod native_laser;
mod native_state_particles;
mod native_terrain_tracks;
mod selection_flash;
mod tint_envelope;
mod types;

#[cfg(test)]
mod logic_clock_tests;
#[cfg(test)]
mod material_phase_tests;
#[cfg(test)]
mod native_constructor_tests;
#[cfg(test)]
mod terrain_decal_tests;
#[cfg(test)]
mod tests;

pub(crate) use types::{DEFAULT_STEALTH_FRIENDLY_OPACITY, DrawableIconCamera};

pub use types::{
    Color, DARK_GRAY_DISABLED_COLOR, DrawableId, DrawableOverlayData, DrawableStatus,
    DrawableXferVisualSnapshot, FRENZY_COLOR, FRENZY_COLOR_INFANTRY, ICoord2D, INVALID_DRAWABLE_ID,
    IRegion2D, Matrix4, SUBDUAL_DAMAGE_COLOR, StealthLook, TintStatus, Vector3,
    format_under_construction_desc, health_bar_colors,
};

#[cfg(test)]
pub(crate) use icons::DrawableIconContent as DisabledIconContent;
pub use icons::{Anim2DIcon, DrawableIconArchive, Icon, IconInfo, IconType};
pub(crate) use icons::{DrawableIconContent, DrawableIconTemplates};

pub use tint_envelope::{
    DEF_DECAY_FRAMES, DEF_SUSTAIN_FRAMES, DRAWABLE_FRAMES_PER_FLASH, EnvelopeState, FadingMode,
    LocoInfo, MATERIAL_PASS_OPACITY_FADE_SCALAR, SUSTAIN_INDEFINITELY, TintEnvelope,
    VERY_TRANSPARENT_MATERIAL_PASS_OPACITY, WheelInfo,
};

pub use draw_module::{
    BoneData, DrawModule, FXListRef, LogicDrawModuleSnapshotAdapter, TerrainDecalType,
};
pub use drawable_trait::{Drawable, DrawableDowncast, DrawableExt};
pub use leftover::DrawableType;

/// Wave 270: host-only path has no dual-world factory objects.
#[inline]
pub(crate) fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

#[derive(Debug)]
pub(crate) struct DrawablePose {
    position: Vector3,
    /// Receiving Object/Thing orientation (translation lives in position).
    base_transform: Matrix4,
    /// C++ Drawable::m_instance: render-only local transform.
    instance_transform: Matrix4,
    /// Last admitted CPU Draw, keyed to this exact native binding lifetime.
    pub(crate) native_draw_physics_local: Option<(
        crate::core::PresentationDirectDrawableBindingKey,
        glam::Mat4,
    )>,
    instance_scale: f32,
    /// Recoil-only pitch/roll. Not a full locomotor physics xform.
    recoil_visual: Matrix4,
}

impl Default for DrawablePose {
    fn default() -> Self {
        Self {
            position: Vector3::zero(),
            base_transform: Matrix4::identity(),
            instance_transform: Matrix4::identity(),
            native_draw_physics_local: None,
            instance_scale: 1.0,
            recoil_visual: Matrix4::identity(),
        }
    }
}

#[derive(Debug)]
struct DrawableTint {
    status: TintStatus,
    previous_status: TintStatus,
    color: Vector3,
    envelope: Option<TintEnvelope>,
    selection_flash_envelope: Option<TintEnvelope>,
    flash_count: u32,
    flash_color: Vector3,
}

impl Default for DrawableTint {
    fn default() -> Self {
        Self {
            status: TintStatus::NONE,
            previous_status: TintStatus::NONE,
            color: Vector3::zero(),
            envelope: None,
            selection_flash_envelope: None,
            flash_count: 0,
            flash_color: Vector3::zero(),
        }
    }
}

#[derive(Debug)]
struct DrawableVisibility {
    visible: bool,
    hidden: bool,
    hidden_by_stealth: bool,
    selected: bool,
    selectable: bool,
    /// Volatile C++ `Drawable::m_shroudClearFrame`.
    ///
    /// Direct W3D scene dispatch owns writes to this timestamp.  GameClient's
    /// frozen direct-status pass only reads it to choose fully-obscured state.
    /// It is intentionally not part of the Drawable Xfer layout.
    shroud_clear_state: DrawableShroudClearState,
    /// C++ parity: Drawable::m_drawableFullyObscuredByShroud.
    /// When true, the drawable is completely hidden by fog-of-war and should not render.
    fully_obscured_by_shroud: bool,
}

impl Default for DrawableVisibility {
    fn default() -> Self {
        Self {
            visible: true,
            hidden: false,
            hidden_by_stealth: false,
            selected: false,
            selectable: true,
            shroud_clear_state: DrawableShroudClearState::default(),
            fully_obscured_by_shroud: false,
        }
    }
}

#[derive(Debug)]
struct DrawableOpacity {
    second_material_pass_opacity: f32,
    base: f32,
    explicit_opacity: f32,
    stealth_opacity: f32,
    effective_stealth_opacity: f32,
    stealth_look: StealthLook,
}

impl Default for DrawableOpacity {
    fn default() -> Self {
        Self {
            second_material_pass_opacity: 0.0,
            base: 1.0,
            explicit_opacity: 1.0,
            stealth_opacity: 1.0,
            effective_stealth_opacity: 1.0,
            stealth_look: StealthLook::None,
        }
    }
}

#[derive(Debug)]
struct DrawableDecal {
    kind: TerrainDecalType,
    size: Vector3,
    opacity: f32,
    opacity_fade_target: f32,
    opacity_fade_rate: f32,
    handle: Option<crate::radius_decal::ShadowHandle>,
}

impl Default for DrawableDecal {
    fn default() -> Self {
        Self {
            kind: TerrainDecalType::None,
            size: Vector3::zero(),
            opacity: 0.0,
            opacity_fade_target: 0.0,
            opacity_fade_rate: 0.0,
            handle: None,
        }
    }
}

#[derive(Debug)]
struct DrawableAmbient {
    enabled: bool,
    enabled_from_script: bool,
    custom_off: bool,
    base_name: Option<String>,
    dynamic_info: Option<DynamicAudioEventInfo>,
    /// False while a native save's base catalog entry is not yet admitted.
    /// The receiving update retries the rebase when that definition arrives.
    base_resolved: bool,
    /// Live C++ `m_ambientSound` event after startAmbientSound.
    event: Option<AudioEventRts>,
    /// Value-only TOD restamp awaiting the original update-time ambient refresh.
    tod_changed: bool,
    /// Complete owner-local setTimeOfDay transition retained across temporary
    /// receiving audio-service unavailability.
    pending_ambient_tod: Option<PendingAmbientTod>,
}

impl Default for DrawableAmbient {
    fn default() -> Self {
        Self {
            enabled: true,
            enabled_from_script: true,
            custom_off: false,
            base_name: None,
            dynamic_info: None,
            base_resolved: false,
            event: None,
            tod_changed: false,
            pending_ambient_tod: None,
        }
    }
}

#[derive(Debug)]
struct DrawableModel {
    /// C++ `m_isModelDirty` (`DIRTY_CONDITION_FLAGS`).
    is_model_dirty: bool,
    /// Model condition flags for animation state (matches C++ m_conditionState)
    model_condition_flags: ModelConditionBitFlags,
    /// Draw modules attached to this drawable.
    /// C++ parity: `m_modules[MODULETYPE_DRAW - FIRST_DRAWABLE_MODULE_TYPE]`.
    /// Iterated for render dispatch, bone queries, FX, and barrel counts.
    draw_modules: Vec<Box<dyn DrawModule>>,
    /// Bone data for modules without W3D bone systems.
    /// PARITY_NOTE: In C++, this data lives in W3D RenderObjClass → HTreeClass.
    /// Here it's stored inline as a fallback when no W3D draw module is present.
    bone_data: Option<BoneData>,
}

impl Default for DrawableModel {
    fn default() -> Self {
        Self {
            is_model_dirty: true,
            model_condition_flags: create_model_condition_flags(),
            draw_modules: Vec::new(),
            bone_data: None,
        }
    }
}

#[derive(Debug)]
struct ObjectPresentation {
    /// Wave 965: presentation KindOf Debug names (host empty dual-world).
    kind_names: std::sync::Arc<Vec<String>>,
    /// Wave 965: presentation team indicator residual.
    indicator_color: Option<(u8, u8, u8)>,
    /// Wave 965: presentation stealth residual.
    effectively_stealthed: bool,
    /// Wave 1055: host control-group residual (0..9, -1 = none).
    hotkey_group: i8,
    /// Wave 1058: formation id residual (0 = none).
    formation_id: u32,
    /// Wave 965: presentation health fraction 0..1.
    health_pct: f32,
    /// Wave 965: presentation selected residual.
    selected: bool,
    /// Receiving UI hover sampled at the icon-UI draw boundary, never a selector.
    moused_over: bool,
    /// Wave 980: presentation orientation residual (radians).
    orientation: f32,
    /// Wave 970: presentation veterancy residual.
    veterancy_level: u8,
    disabled: bool,
    weapon_bonus_enthusiastic: bool,
    icon_shroud_status: Option<generals_sim::object::ObjectShroudStatus>,
}

impl Default for ObjectPresentation {
    fn default() -> Self {
        Self {
            kind_names: std::sync::Arc::new(Vec::new()),
            indicator_color: None,
            effectively_stealthed: false,
            hotkey_group: -1,
            formation_id: 0,
            health_pct: 0.0,
            selected: false,
            moused_over: false,
            orientation: 0.0,
            veterancy_level: 0,
            disabled: false,
            weapon_bonus_enthusiastic: false,
            icon_shroud_status: None,
        }
    }
}

#[derive(Debug, Default)]
struct HealthPresentation {
    /// Wave 970: presentation construction residual.
    under_construction: bool,
    construction_percent: f32,
    /// Wave 1115: C++ OBJECT_STATUS_SOLD residual for construct-percent fail-closed.
    sold: bool,
    /// Wave 983: host healing icon residual.
    show_healing: bool,
    healing_icon_type: u8,
    /// Frozen C++ health-box width and height lift. None is an offline drawable.
    health_box: Option<(f32, f32)>,
    construction_center_height: f32,
    health_box_position: Option<[f32; 3]>,
}

#[derive(Debug, Default)]
struct PipPresentation {
    /// Wave 972: icon-pip residual.
    ammo_pip_total: u8,
    ammo_pip_full: u8,
    occupant_count: u8,
    max_garrison: u8,
    /// Wave 984: garrisoned unit object ids for host contained-flash residual.
    garrisoned_ids: Vec<u32>,
}

#[derive(Debug, Default)]
struct BombPresentation {
    is_carbomb: bool,
    /// C++ drawBombed sticky type residual: 0 none, 1 timed, 2 remote.
    bomb_type: u8,
    /// C++ StickyBombUpdate countdown residual in whole seconds.
    bomb_timer_seconds: u32,
}

#[derive(Debug, Default)]
struct AnimationTiming {
    /// Animation loop duration in frames setAnimationLoopDuration)
    loop_duration: u32,
    /// Animation completion time in frames (matches C++ setAnimationCompletionTime)
    completion_time: u32,
}

/// Basic drawable implementation
#[derive(Debug)]
pub struct BasicDrawable {
    id: DrawableId,
    native_auxiliary_generation: Option<u64>,
    object_id: Option<u32>,
    /// Runtime-only specialized visuals, owned by this Drawable lifetime.
    pub(crate) presentation_specialized_draw:
        Option<crate::core::game_client::PresentationSpecializedDrawState>,
    /// C++ `m_drawableInfo` — W3D user-data binding (IDs, not raw Drawable*).
    drawable_info: DrawableInfo,
    template_name: Option<String>,
    /// Exact immutable authored definition; Some with absent audio forbids
    /// compatibility lookup by name in a foreign process-wide factory.
    receiving_template: Option<
        std::sync::Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
    >,
    pub(crate) pose: DrawablePose,
    status: DrawableStatus,
    tint: DrawableTint,
    visibility: DrawableVisibility,
    opacity: DrawableOpacity,
    icon_info: Option<Box<IconInfo>>,
    pub(crate) loco_info: Option<LocoInfo>,
    receives_dynamic_lights: bool,
    decal: DrawableDecal,
    fade: generals_presentation::fade::DrawableFade,
    expiration_frame: Option<u32>,
    ambient: DrawableAmbient,
    /// C++ `setTimeOfDay` is invoked via `&self` iterate; applied on next `update()`.
    pending_time_of_day: AtomicU8,
    // Presentation copy of the receiving session policy, never a simulation owner.
    receiving_time_of_day: Option<crate::system::TimeOfDay>,
    current_frame: u32,
    // Icon deadlines use the receiving game clock even when client time differs.
    logic_frame: u32,
    model: DrawableModel,
    presentation: ObjectPresentation,
    health: HealthPresentation,
    pips: PipPresentation,
    bomb: BombPresentation,
    animation: AnimationTiming,
    /// 2D icon overlay data computed each frame (health bar, veterancy, construction, caption).
    /// Replaces C++ direct TheDisplay calls in drawIconUI/drawHealthBar/drawVeterancy/etc.
    pub overlay_data: DrawableOverlayData,
    /// Caption text displayed above the drawable (C++ m_captionDisplayString).
    caption_text: Option<String>,
    /// Team/indicator color propagated to draw modules (C++ setIndicatorColor -> replaceIndicatorColor).
    /// Stored as (r, g, b) where each component is 0-255.
    indicator_color: Option<(u8, u8, u8)>,
    /// Static image initialization flag (C++ s_staticImagesInited).
    static_images_inited: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AmbientTodRestartKind {
    /// Drawable::setTimeOfDay's queued explicit command.
    DrawableCommand,
    /// A changed receiving world TOD projected onto an existing Drawable.
    ReceivingWorldTransition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PendingAmbientTod {
    kind: AmbientTodRestartKind,
    body_state: generals_sim::object::BodyDamageType,
    target: crate::system::TimeOfDay,
}

impl DrawableDowncast for BasicDrawable {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

impl BasicDrawable {
    pub(crate) fn mark_native_auxiliary(&mut self, generation: u64) {
        assert!(self.native_auxiliary_generation.is_none());
        self.native_auxiliary_generation = Some(generation);
    }
    pub(crate) fn native_auxiliary_generation(&self) -> Option<u64> {
        self.native_auxiliary_generation
    }
    pub fn new(id: DrawableId) -> Self {
        Self {
            id,
            native_auxiliary_generation: None,
            object_id: None,
            presentation_specialized_draw: None,
            // C++ Drawable.cpp: m_drawableInfo.m_drawable = this; m_ghostObject = NULL;
            drawable_info: DrawableInfo::for_drawable(id.0),
            template_name: None,
            receiving_template: None,
            pose: DrawablePose::default(),
            // C++ creates with DRAWABLE_STATUS_NONE; first Drawable::draw() then
            // setShadowsEnabled for living non-stealth-detected objects. Seed SHADOWS
            // here so shadow enable is observable after create without requiring a full
            // render pass / GPU shadow mesh (matches GameLogic Drawable residual).
            status: DrawableStatus::SHADOWS,
            tint: DrawableTint::default(),
            visibility: DrawableVisibility::default(),
            opacity: DrawableOpacity::default(),
            icon_info: None,
            loco_info: None,
            receives_dynamic_lights: true,
            decal: DrawableDecal::default(),
            fade: Default::default(),
            expiration_frame: None,
            ambient: DrawableAmbient::default(),
            pending_time_of_day: AtomicU8::new(0),
            receiving_time_of_day: None,
            current_frame: 0,
            logic_frame: 0,
            model: DrawableModel::default(),
            presentation: ObjectPresentation::default(),
            health: HealthPresentation::default(),
            pips: PipPresentation::default(),
            bomb: BombPresentation::default(),
            animation: AnimationTiming::default(),
            overlay_data: DrawableOverlayData::default(),
            caption_text: None,
            indicator_color: None,
            static_images_inited: false,
        }
    }
}
