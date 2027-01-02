//! Drawable class - Visual representation of objects
//!
//! Drawables are the client-side visual representation of game objects.
//! They handle rendering, animation, effects, and visual state management.

#[path = "drawable_components.rs"]
mod drawable_components;
use drawable_components::*;

#[path = "drawable_core.rs"]
mod drawable_core;
#[path = "drawable_deletion.rs"]
mod drawable_deletion;
#[path = "drawable_extensions.rs"]
mod drawable_extensions;
#[path = "drawable_physics_visual.rs"]
mod drawable_physics_visual;
#[path = "drawable_render.rs"]
mod drawable_render;
#[path = "drawable_render_owner.rs"]
mod drawable_render_owner;
#[path = "drawable_snapshot.rs"]
mod drawable_snapshot;
#[path = "drawable_state.rs"]
mod drawable_state;
#[path = "drawable_transform.rs"]
mod drawable_transform;
#[path = "drawable_update.rs"]
mod drawable_update;

pub(crate) use drawable_deletion::retire_object_drawable;
pub(crate) use drawable_extensions::DrawableThingHandle;
pub use drawable_extensions::DrawableArcExt;
pub(crate) use drawable_render_owner::DrawableRenderOwner;

use crate::common::ObjectID;
use crate::common::audio::TimeOfDay;
use crate::common::*;
use generals_presentation::draw::ModelDrawSourceIdentity;
use crate::helpers::{
    DrawableVisualOwner, TheGameClient, TheGlobalData,
};
use crate::object::draw::draw_module::{
    DrawModule, ModelDrawContext,
    ObjectDrawInterface, RGBColor,
};
use crate::object::draw::{
    TerrainDecalType, object_should_animate,
};
use crate::player::ThePlayerList;
use game_engine::common::audio::AudioEventInfo;
use game_engine::common::audio::dynamic_audio_event_info::DynamicAudioEventInfo;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Drawable as ModuleDrawableTrait, Module, ModuleDataHandle, ModuleInterfaceType,
    Object as ModuleObjectTrait, Thing as ModuleThing,
};
use glam::EulerRot;
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, RwLock, Weak};

/// Types of drawable objects
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DrawableType {
    Static,    // Static model (buildings, props)
    Animated,  // Animated model (units, creatures)
    Particle,  // Particle system
    Beam,      // Beam/laser effect
    Decal,     // Ground decal
    Billboard, // Billboard sprite
    Composite, // Composite of multiple drawables
    Effect,    // Special effect
    UI,        // UI element
}

/// Level of detail for rendering optimization
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LevelOfDetail {
    High = 0,     // Full detail
    Medium = 1,   // Reduced detail
    Low = 2,      // Low detail
    Impostor = 3, // Billboard impostor
}

/// Stealth look state, mirroring C++ Drawable::StealthLookType behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StealthLookType {
    None,
    Invisible,
    VisibleFriendly,
    VisibleDetected,
    VisibleFriendlyDetected,
    DisguisedEnemy,
    DisguisedFriendly,
    DisguisedNeutral,
}

// Rendering flags for special visual effects
bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub(crate) struct RenderFlags: u32 {
        const NONE = 0;
        const CAST_SHADOW = 1 << 0;
        const RECEIVE_SHADOW = 1 << 1;
        const TRANSPARENT = 1 << 2;
        const ADDITIVE_BLEND = 1 << 3;
        const ALPHA_TEST = 1 << 4;
        const DEPTH_WRITE = 1 << 5;
        const WIREFRAME = 1 << 6;
        const NO_CULL = 1 << 7;
        const DOUBLE_SIDED = 1 << 8;
        const GLOW = 1 << 9;
        const REFLECTION = 1 << 10;
        const REFRACTION = 1 << 11;
        const ANIMATED_TEXTURE = 1 << 12;
        const ENVIRONMENT_MAP = 1 << 13;
        const BUMP_MAP = 1 << 14;
        const NORMAL_MAP = 1 << 15;
        const SPECULAR_MAP = 1 << 16;
        const EMISSIVE_MAP = 1 << 17;
        const CLIP_PLANE = 1 << 18;
        const OCCLUDE = 1 << 19;
        const DISTORTION = 1 << 20;
        const HEAT_SHIMMER = 1 << 21;
    }
}

/// Tint status bits (mirrors GameClient Drawable tint flags).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TintStatus(u32);

impl TintStatus {
    pub(crate) const NONE: Self = Self(0x00000000);
    pub(crate) const DISABLED: Self = Self(0x00000001);
    pub(crate) const FRENZY: Self = Self(0x00000010);

    pub(crate) fn is_set(&self, flag: Self) -> bool {
        (self.0 & flag.0) != 0
    }

    pub(crate) fn set(&mut self, flag: Self) {
        self.0 |= flag.0;
    }

    pub(crate) fn clear(&mut self, flag: Self) {
        self.0 &= !flag.0;
    }
}

/// Bone data for skeletal animation
#[derive(Debug, Clone)]
pub(crate) struct BoneData {
    pub(crate) name: String,
    pub(crate) parent_index: i32,
    pub(crate) transform: Matrix3D,
    pub(crate) inverse_bind_pose: Matrix3D,
}

/// Animation clip data
#[derive(Debug, Clone)]
pub(crate) struct AnimationClip {
    pub(crate) name: String,
    pub(crate) duration: Real,
    pub(crate) loop_animation: bool,
    pub(crate) keyframes: Vec<AnimationKeyframe>,
    pub(crate) events: Vec<AnimationEvent>,
}

/// Animation keyframe
#[derive(Debug, Clone)]
pub(crate) struct AnimationKeyframe {
    pub(crate) time: Real,
    pub(crate) bone_transforms: Vec<Matrix3D>,
}

/// Animation event (for triggering sound effects, particles, etc.)
#[derive(Debug, Clone)]
pub(crate) struct AnimationEvent {
    pub(crate) time: Real,
    pub(crate) event_type: String,
    pub(crate) parameters: HashMap<String, String>,
}

struct DrawModuleEntry {
    name: AsciiString,
    tag: AsciiString,
    interface_mask: ModuleInterfaceType,
    module_data: ModuleDataHandle,
    module: Mutex<Box<dyn Module>>,
}

impl fmt::Debug for DrawModuleEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DrawModuleEntry")
            .field("name", &self.name)
            .field("tag", &self.tag)
            .field("interface_mask", &self.interface_mask)
            .finish()
    }
}

impl DrawModuleEntry {
    fn new(
        name: AsciiString,
        tag: AsciiString,
        interface_mask: ModuleInterfaceType,
        module_data: ModuleDataHandle,
        module: Box<dyn Module>,
    ) -> Self {
        Self {
            name,
            tag,
            interface_mask,
            module_data,
            module: Mutex::new(module),
        }
    }

    fn name(&self) -> &AsciiString {
        &self.name
    }

    fn tag(&self) -> &AsciiString {
        &self.tag
    }

    fn mask(&self) -> ModuleInterfaceType {
        self.interface_mask
    }

    fn with_module<F, R>(&self, func: F) -> R
    where
        F: FnOnce(&mut dyn Module) -> R,
    {
        let mut guard = crate::lock_or_recover(&self.module);
        func(guard.as_mut())
    }

    fn with_object_draw_interface<R>(
        &self,
        func: impl FnOnce(&mut dyn ObjectDrawInterface) -> R,
    ) -> Option<R> {
        self.with_module(|module| {
            crate::object::draw::as_draw_module_mut(module)?
                .get_object_draw_interface_mut()
                .map(func)
        })
    }
}

#[derive(Debug, Clone)]
struct LegacyTintEnvelope {
    attack_rate: Coord3D,
    decay_rate: Coord3D,
    peak_color: Coord3D,
    current_color: Coord3D,
    sustain_counter: u32,
    affect: bool,
    env_state: i8,
}

impl Default for LegacyTintEnvelope {
    fn default() -> Self {
        Self {
            attack_rate: Coord3D::new(0.0, 0.0, 0.0),
            decay_rate: Coord3D::new(0.0, 0.0, 0.0),
            peak_color: Coord3D::new(0.0, 0.0, 0.0),
            current_color: Coord3D::new(0.0, 0.0, 0.0),
            sustain_counter: 0,
            affect: false,
            env_state: 0,
        }
    }
}

impl LegacyTintEnvelope {
}

/// Original Drawable constructor callbacks execute before Object association.
pub fn create_native_draw_module_unbound(
    module: &mut dyn Module,
    landing_sound: Option<&str>,
    powerslide_sound: Option<&str>,
) {
    if let Some(draw) = crate::object::draw::as_draw_module_mut(module) {
        draw.on_created_with_receiving_sounds(landing_sound, powerslide_sound);
    } else {
        module.on_object_created();
    }
}

/// Refresh receiving Object identity/color without a process object lookup.
pub fn bind_native_draw_module_owner(
    module: &mut dyn Module,
    owner_id: ObjectID,
    indicator_rgb: [u8; 3],
) {
    if let Some(interface) = crate::object::draw::as_draw_module_mut(module)
        .and_then(|draw| draw.get_object_draw_interface_mut())
    {
        interface.bind_native_owner(owner_id, indicator_rgb);
    }
}

/// Count systems owned by the installed native module; this does not clone it.
pub fn native_state_particle_count(module: &mut dyn Module) -> usize {
    crate::object::draw::as_draw_module(module)
        .map_or(0, |draw| draw.native_state_particle_count())
}

/// Synchronize only existing emitters when Drawable visibility skips Draw.
pub fn set_native_particle_visibility(
    module: &mut dyn Module,
    hidden: bool,
    fully_obscured: bool,
    receiver: &mut dyn crate::object::draw::draw_module::ClientParticleStateRuntime,
) {
    if let Some(interface) = crate::object::draw::as_draw_module_mut(module)
        .and_then(|draw| draw.get_object_draw_interface_mut())
    {
        interface.set_native_particle_visibility(hidden, fully_obscured, receiver);
    }
}

/// Mark this installed module's systems for destruction in original tracker order.
pub fn retire_native_state_particles(
    module: &mut dyn Module,
    receiver: &mut dyn crate::object::draw::draw_module::ClientParticleStateRuntime,
) {
    if let Some(draw) = crate::object::draw::as_draw_module_mut(module) {
        draw.retire_native_state_particles(receiver);
    }
}

/// Advance only the installed native model state and its particle runtime.
/// This performs no mesh submission and never creates another model instance.
pub fn prepare_native_state_particles(
    module: &mut dyn Module,
    context: &crate::object::draw::draw_module::NativeStateParticleContext,
    receiver: &mut dyn crate::object::draw::draw_module::ClientParticleStateRuntime,
) -> Option<Result<crate::object::draw::draw_module::NativeStateParticlePreparation, String>> {
    crate::object::draw::as_draw_module_mut(module)
        .and_then(|draw| draw.get_object_draw_interface_mut())
        .map(|interface| interface.prepare_state_particles_with_receiver(context, receiver))
}

/// Dispatch using the existing native class table and ObjectDraw inheritance.
/// The receiving Drawable retains declaration order and stops at the first true.
pub fn update_client_particle_bones(
    module: &mut dyn Module,
    receiver: &mut dyn crate::object::draw::draw_module::ClientParticleBoneRuntime,
) -> bool {
    crate::object::draw::as_draw_module_mut(module)
        .is_some_and(|draw| draw.update_particle_bones_with_receiver(receiver))
}

fn set_decal_on_draw_module(module: &mut dyn Module, decal_type: TerrainDecalType) {
    with_draw_module_mut(module, |draw| {
        draw.set_terrain_decal(decal_type);
    });
}

fn with_draw_module_mut<F>(module: &mut dyn Module, func: F)
where
    F: FnOnce(&mut dyn DrawModule),
{
    if let Some(draw) = crate::object::draw::as_draw_module_mut(module) {
        func(draw);
    }
}

fn with_object_draw_interface_mut<F>(module: &mut dyn Module, func: F)
where
    F: FnOnce(&mut dyn ObjectDrawInterface),
{
    with_draw_module_mut(module, |draw| {
        if let Some(interface) = draw.get_object_draw_interface_mut() {
            func(interface);
        }
    });
}

/// Clone the installed receiving terrain-track binding, if this module owns one.
pub fn native_receiving_track_binding(
    module: &mut dyn Module,
) -> Option<generals_presentation::draw::NativeTerrainTrackBinding> {
    let mut result = None;
    with_object_draw_interface_mut(module, |interface| {
        result = interface.receiving_terrain_track().cloned();
    });
    result
}

/// Bind the receiving terrain track through the interface-erased native module.
pub fn bind_native_receiving_track(
    module: &mut dyn Module,
    mut bind: impl FnMut(&str) -> Option<generals_presentation::draw::NativeTerrainTrackBinding>,
) -> bool {
    let mut bound = false;
    with_object_draw_interface_mut(module, |interface| {
        bound = interface.bind_receiving_terrain_track(&mut bind);
    });
    bound
}

/// Visit the installed receiving track binding with its shroud-obscured state.
pub fn with_native_receiving_track<R>(
    module: &mut dyn Module,
    visit: impl FnOnce(&generals_presentation::draw::NativeTerrainTrackBinding, bool) -> R,
) -> Option<R> {
    let mut result = None;
    with_object_draw_interface_mut(module, |interface| {
        if let Some(binding) = interface.receiving_terrain_track() {
            let obscured = interface.receiving_track_obscured_by_shroud();
            result = Some(visit(binding, obscured));
        }
    });
    result
}

fn with_rope_draw_interface_mut<F>(module: &mut dyn Module, func: F)
where
    F: FnOnce(&mut dyn crate::object::draw::draw_module::RopeDrawInterface),
{
    with_draw_module_mut(module, |draw| {
        if let Some(interface) = draw.get_rope_draw_interface_mut() {
            func(interface);
        }
    });
}

const VERY_TRANSPARENT_MATERIAL_PASS_OPACITY: Real = 0.001;
const MATERIAL_PASS_OPACITY_FADE_SCALAR: Real = 0.8;

#[derive(Debug, Clone)]
pub(crate) struct DrawableModuleHandle {
    entry: Arc<DrawModuleEntry>,
}

impl DrawableModuleHandle {
    fn new(entry: Arc<DrawModuleEntry>) -> Self {
        Self { entry }
    }

    pub(crate) fn with_module<F, R>(&self, func: F) -> R
    where
        F: FnOnce(&mut dyn Module) -> R,
    {
        self.entry.with_module(func)
    }
}

fn normalize_drawable_id(id: DrawableID) -> DrawableID {
    if id == 0 { 1 } else { id }
}

fn next_drawable_id_value(current: DrawableID) -> DrawableID {
    let next = current.wrapping_add(1);
    if next == 0 { 1 } else { next }
}

fn allocate_local_drawable_id(counter: &std::sync::atomic::AtomicU32) -> DrawableID {
    loop {
        let observed = counter.load(Ordering::Relaxed);
        let current = normalize_drawable_id(observed);
        let next = next_drawable_id_value(current);
        if counter
            .compare_exchange(observed, next, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            return current;
        }
    }
}

/// Drawable object data and behavior
///
/// The client registry is the authoritative visual owner, including objectless
/// drawables. Objects, attachments, ropes and garrison effects currently retain
/// shared references. DrawModuleEntry's genuine mutex remains while temporary
/// DrawableModuleHandle callers mutate modules after releasing the owner borrow.
/// Laser rendering resolves its sibling on the driving Drawable; it does not
/// rediscover an owner through those shared references.
#[derive(Debug)]
pub struct Drawable {
    /// Unique drawable identifier (matches C++ Drawable::m_id semantics).
    drawable_id: DrawableID,
    /// Associated game object
    object_id: ObjectID,
    /// Back-reference to the owning object (for script/selection integrations).
    object_ref: Option<Weak<RwLock<crate::object::Object>>>,
    /// Weak because the visual world may retain this Drawable in its map.
    visual_owner: Option<DrawableVisualOwner>,
    pose: DrawablePose,
    visibility: DrawableVisibility,
    geometry: DrawableGeometry,
    animation: DrawableAnimation,
    material: DrawableMaterial,
    tint: DrawableTint,
    drawable_status_bits: u32,
    fade: generals_presentation::fade::DrawableFade,
    expiration_date: u32,
    effects: DrawableEffects,
    selection: DrawableSelection,
    decal: DrawableDecal,
    /// Registered draw modules
    modules: Vec<Arc<DrawModuleEntry>>,
    stealth: DrawableStealth,
    weather: DrawableWeather,
    audio: DrawableAudio,
}

/// Animation blending information
#[derive(Debug, Clone)]
pub(crate) struct AnimationBlend {
    pub(crate) animation_name: String,
    pub(crate) weight: Real,
    pub(crate) fade_time: Real,
    pub(crate) current_fade: Real,
}

/// Bounding box for culling and collision
#[derive(Debug, Clone)]
pub(crate) struct BoundingBox {
    pub(crate) min: Coord3D,
    pub(crate) max: Coord3D,
}

/// Bounding sphere for culling
#[derive(Debug, Clone)]
pub(crate) struct BoundingSphere {
    pub(crate) center: Coord3D,
    pub(crate) radius: Real,
}

/// Particle system attachment
#[derive(Debug, Clone)]
pub(crate) struct ParticleSystem {
    pub(crate) name: String,
    pub(crate) bone_attachment: Option<String>,
    pub(crate) offset: Coord3D,
    pub(crate) is_active: bool,
    pub(crate) parameters: HashMap<String, Real>,
}

/// Attachment for weapons, effects, etc.
#[derive(Debug, Clone)]
pub(crate) struct Attachment {
    pub(crate) drawable: Arc<RwLock<Drawable>>,
    pub(crate) bone_name: String,
    pub(crate) offset: Coord3D,
    pub(crate) rotation: Coord3D,
    pub(crate) scale: Coord3D,
}

/// Selection circle visualization
#[derive(Debug, Clone)]
pub(crate) struct SelectionCircle {
    pub(crate) radius: Real,
    pub(crate) color: Color,
    pub(crate) texture: String,
    pub(crate) animation_speed: Real,
}

/// Visual effect instance
#[derive(Debug, Clone)]
pub(crate) struct VisualEffect {
    pub(crate) effect_type: String,
    pub(crate) bone_attachment: Option<String>,
    pub(crate) offset: Coord3D,
    pub(crate) scale: Real,
    pub(crate) color: Color,
    pub(crate) parameters: HashMap<String, Real>,
}

/// Timed visual effect
#[derive(Debug, Clone)]
pub(crate) struct TimedEffect {
    pub(crate) effect: VisualEffect,
    pub(crate) duration: Real,
    pub(crate) elapsed_time: Real,
    pub(crate) fade_in_time: Real,
    pub(crate) fade_out_time: Real,
}

impl ModuleDrawableTrait for Drawable {
    fn get_drawable_id(&self) -> u32 {
        self.drawable_id
    }
}

impl ModuleThing for Drawable {
    fn as_object(&self) -> Option<&dyn ModuleObjectTrait> {
        None
    }

    fn as_drawable(&self) -> Option<&dyn ModuleDrawableTrait> {
        Some(self)
    }
}

