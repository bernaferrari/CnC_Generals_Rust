//! Draw-layer client contracts: terrain decal/track bindings, particle bone
//! runtime, and frozen draw records shared with the logic draw modules.
//!
//! Moved verbatim from `gamelogic::object::draw` under hq-z1ahpj.1. The
//! registration fns and live draw modules remain in gamelogic.

use generals_game_domain::primitives::{
    Coord3D, Int, Matrix3D, ObjectID, Real, SCIENCE_INVALID, ScienceType, UnsignedInt, WEAPONSLOT_COUNT,
};
use std::sync::Arc;

/// The full local player's science membership frozen by the receiving world.
/// Shared immutable frame data; actual modules retain only their resulting bool.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReceivingSciencePlayer {
    active: bool,
    sciences: Box<[ScienceType]>,
}
impl ReceivingSciencePlayer {
    pub fn new(active: bool, sciences: impl IntoIterator<Item = ScienceType>) -> Self {
        let mut sciences = sciences.into_iter().collect::<Vec<_>>();
        sciences.sort_unstable();
        sciences.dedup();
        Self {
            active,
            sciences: sciences.into_boxed_slice(),
        }
    }
    /// Exact receiving-session identities frozen with this presentation frame.
    pub fn science_ids(&self) -> &[ScienceType] {
        &self.sciences
    }
    /// C++ W3DScienceModelDraw::doDrawModule uses the receiving local viewer.
    pub fn should_hide(&self, required: ScienceType) -> bool {
        science_model_is_hidden(required, self.active, || {
            self.sciences.binary_search(&required).is_ok()
        })
    }
}

/// C++ W3DScienceModelDraw.cpp rejects invalid science before checking ownership.
pub fn science_model_is_hidden(
    required: ScienceType,
    active_player: bool,
    owns_science: impl FnOnce() -> bool,
) -> bool {
    required == SCIENCE_INVALID || (active_player && !owns_science())
}

/// C++ Drawable::updateHiddenStatus uses the same effective visibility for
/// Draw modules and selection.
pub fn drawable_is_hidden(hidden: bool, hidden_by_stealth: bool) -> bool {
    hidden || hidden_by_stealth
}

/// The object flags consumed by C++ Drawable::getShouldAnimate.
#[derive(Clone, Copy, Debug, Default)]
pub struct DrawAnimationStatus {
    pub script_underpowered: bool,
    pub disabled: bool,
    pub produced_at_helipad: bool,
    /// Hacked, paralyzed, EMP, subdued, or unmanned.
    pub control_disabled: bool,
    pub underpowered: bool,
}

impl DrawAnimationStatus {
    pub fn should_animate(self, consider_power: bool) -> bool {
        !(consider_power && self.script_underpowered
            || self.disabled
                && (self.control_disabled && !self.produced_at_helipad
                    || consider_power && self.underpowered))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TerrainPropAddRequest {
    /// Drawable id passed to `TheTerrainRenderObject->addProp`.
    pub drawable_id: ObjectID,
    /// Current drawable position.
    pub location: Coord3D,
    /// Current drawable orientation.
    pub orientation: Real,
    /// Current drawable scale.
    pub scale: Real,
    /// W3D model name from module data.
    pub model_name: String,
}

/// C++ `W3DTreeDrawModuleData` subset consumed by `W3DTreeBuffer`.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeModuleData {
    pub model_name: String,
    pub texture_name: String,
    pub topple_fx: Option<String>,
    pub bounce_fx: Option<String>,
    pub frames_to_move_outward: u32,
    pub frames_to_move_inward: u32,
    pub max_outward_movement: f32,
    pub darkening: f32,
    pub initial_velocity_percent: f32,
    pub initial_accel_percent: f32,
    pub bounce_velocity_percent: f32,
    pub minimum_topple_speed: f32,
    pub kill_when_toppled: bool,
    pub do_topple: bool,
    pub sink_frames: u32,
    pub sink_distance: f32,
    pub do_shadow: bool,
}

impl Default for TreeModuleData {
    fn default() -> Self {
        Self {
            model_name: String::new(),
            texture_name: String::new(),
            topple_fx: None,
            bounce_fx: None,
            frames_to_move_outward: 1,
            frames_to_move_inward: 1,
            max_outward_movement: 1.0,
            darkening: 0.0,
            initial_velocity_percent: 0.2,
            initial_accel_percent: 0.01,
            bounce_velocity_percent: 0.3,
            minimum_topple_speed: 0.5,
            kill_when_toppled: true,
            do_topple: false,
            sink_frames: 10 * 30,
            sink_distance: 20.0,
            do_shadow: false,
        }
    }
}

/// One C++ `addTree` request for the Drawable's receiving terrain.
#[derive(Debug, Clone)]
pub struct TerrainTreeAddRequest {
    pub drawable_id: u32,
    /// Original coordinates with X and Y on the ground plane.
    pub position: Coord3D,
    pub angle: Real,
    pub scale: Real,
    pub parameters: TreeModuleData,
}

/// C++ SparseMatchFinder maximizes matching bits, then minimizes extra bits,
/// retaining the first authored state when the scores tie.
pub fn best_draw_condition_state(
    query: u128,
    rows: impl IntoIterator<Item = (usize, u128)>,
) -> Option<usize> {
    rows.into_iter()
        .min_by_key(|&(_, mask)| (
            std::cmp::Reverse((query & mask).count_ones()),
            (mask & !query).count_ones(),
        ))
        .map(|(index, _)| index)
}

/// Description of a terrain decal to create or replace (C++ `Shadow::ShadowTypeInfo`).
#[derive(Clone, Debug)]
pub struct TerrainDecalDesc {
    pub object_id: ObjectID,
    pub texture_name: String,
    pub size_x: Real,
    pub size_y: Real,
    pub opacity: Real,
    /// Template `ShadowOffsetX/Y`. Scaled to UV in `addDecal`, not a world move.
    pub offset_x: Real,
    pub offset_y: Real,
    pub position: Coord3D,
    pub angle: Real,
    pub hidden: bool,
    pub shrouded: bool,
    pub shadow_enabled: bool,
    /// C++ `allocateShadows` / `addShadow` blob, not `setTerrainDecal` addDecal.
    pub is_unit_blob: bool,
    /// Template `getShadowType()` for `addShadow` only. Terrain decals stay alpha.
    pub shadow_type: u32,
    /// C++ `W3DProjectedShadow.cpp:819-822`: `BRIDGE_OFFSET_FACTOR + getLayerHeight(...)`
    /// when the owning object is not on `LAYER_GROUND`; `None` on ground.
    pub layer_height: Option<Real>,
}

/// GameClient implementation of projected terrain decals.
pub trait TerrainDecalClient: Send + Sync {
    fn set_decal(&self, desc: &TerrainDecalDesc);
    fn set_size(&self, object_id: ObjectID, x: Real, y: Real);
    fn set_opacity(&self, object_id: ObjectID, opacity: Real);
    fn set_pose(&self, object_id: ObjectID, position: Coord3D, angle: Real);
    fn set_layer_height(&self, _object_id: ObjectID, _layer_height: Option<Real>) {}
    fn set_shrouded(&self, object_id: ObjectID, shrouded: bool);
    fn set_shadow_enabled(&self, object_id: ObjectID, enabled: bool);
    fn release(&self, object_id: ObjectID);
    /// C++ `allocateShadows` → `addShadow`. Separate from `m_terrainDecal`.
    fn add_unit_shadow(&self, _desc: &TerrainDecalDesc) {}
    fn release_unit_shadow(&self, _object_id: ObjectID) {}
    /// C++ `m_shadow->enableShadowRender`. Does not touch `m_terrainDecal`.
    fn set_blob_render(&self, _object_id: ObjectID, _enabled: bool) {}
}

/// GameClient implementation of `TheTerrainTracksRenderObjClassSystem`.
pub trait TerrainTrackClient: Send + Sync {
    fn bind_track(&self, object_id: ObjectID, width: Real, texture: &str) -> Option<u32>;
    fn unbind_track(&self, handle: u32);
    fn add_edge(&self, handle: u32, x: Real, y: Real, sync_time: u32);
    fn add_cap(&self, handle: u32, x: Real, y: Real, sync_time: u32);
    fn set_airborne(&self, handle: u32);
}

/// One binding of a Draw module to a receiving terrain track slot. Equal
/// slot numbers can be reused after fade or belong to different terrains.
#[derive(Clone, Debug)]
pub struct NativeTerrainTrackBinding {
    slot: usize,
    identity: Arc<()>,
}

impl NativeTerrainTrackBinding {
    pub fn new(slot: usize) -> Self {
        Self { slot, identity: Arc::new(()) }
    }

    pub fn slot(&self) -> usize {
        self.slot
    }

    pub fn matches(&self, other: &Self) -> bool {
        self.slot == other.slot && Arc::ptr_eq(&self.identity, &other.identity)
    }
}

/// Keeps particle existence, bone queries, and writes in their original order.
/// Implementations borrow the receiving manager and Drawable pose; they must
/// not select a global object, particle manager, or another active session.
pub trait ClientParticleBoneRuntime {
    fn particle_system_exists(&mut self, id: u32) -> bool;
    fn bone_transform(&mut self, model: &str, bone_index: i32, name: &str) -> Option<Matrix3D>;
    /// Apply position, local Z rotation, world transform, then skip-parent=true.
    fn set_particle_bone_transform(
        &mut self,
        id: u32,
        position: &Coord3D,
        z_rotation: f32,
        transform: &Matrix3D,
    );
}

/// Preparation is separate from malformed factory/admission errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeStateParticlePreparation {
    Prepared(bool),
    /// This valid ObjectDraw interface has no native preparation implementation.
    UnsupportedModule,
    /// Authored behavior requires receiving services that are not supplied yet.
    Unsupported {
        animation_pose: bool,
        terrain_tracks: bool,
    },
}

/// One authored row from the installed RenderObj's current Draw state.
#[derive(Debug, Clone)]
pub struct InstalledStateParticleRow {
    pub template: String,
    pub bone_name: String,
    /// An absent name has the source Get_Bone_Index zero result.
    pub bone: Option<(i32, Matrix3D)>,
    /// The same installed bone in the receiving RenderObj's world space.
    pub world_bone: Option<Matrix3D>,
}

/// RGB color (no alpha)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RGBColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RGBColor {
    pub fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn white() -> Self {
        Self::new(255, 255, 255)
    }

    pub fn black() -> Self {
        Self::new(0, 0, 0)
    }
}

/// Positions and width captured at one laser DRAW ordinal.
///
/// This is temporary render input, never a second owner of LaserUpdate state.
/// The capture boundary clears the C++ dirty flag before constructing it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaserDrawInput {
    pub start_pos: Coord3D,
    pub end_pos: Coord3D,
    pub width_scale: Real,
}

impl LaserDrawInput {
    pub fn new(start_pos: Coord3D, end_pos: Coord3D, width_scale: Real) -> Self {
        Self {
            start_pos,
            end_pos,
            width_scale,
        }
    }

    pub fn from_update_parts(start: [f32; 3], end: [f32; 3], width_scale: Real) -> Self {
        Self::new(
            Coord3D::new(start[0], start[1], start[2]),
            Coord3D::new(end[0], end[1], end[2]),
            width_scale,
        )
    }
}

/// Visual and lifetime inputs supplied to one authored W3D tracer draw module.
///
/// C++ passes these values through `setTracerParms` plus the Drawable/module
/// expiration date. Keeping them in one renderer-owned snapshot prevents the
/// render adapter from depending on mutable module state to reconstruct inputs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TracerVisualInput {
    pub speed_in_dist_per_frame: Real,
    pub length: Real,
    pub width: Real,
    pub color: RGBColor,
    pub initial_opacity: Real,
    pub expiration_date: UnsignedInt,
}

impl TracerVisualInput {
    pub fn new(
        speed_in_dist_per_frame: Real,
        length: Real,
        width: Real,
        color: RGBColor,
        initial_opacity: Real,
        expiration_date: UnsignedInt,
    ) -> Self {
        Self {
            speed_in_dist_per_frame,
            length,
            width,
            color,
            initial_opacity,
            expiration_date,
        }
    }
}

/// Authored W3DLaserDraw fields consumed by the FXList ray renderer.
///
/// This is an immutable template observation captured before ray creation;
/// it does not expose or mutate the live LaserUpdate/Draw module objects.
#[derive(Debug, Clone, PartialEq)]
pub struct RayEffectTemplateVisuals {
    pub outer_beam_width: Real,
    pub color: [f32; 4],
    pub texture_name: String,
    pub max_intensity_frames: u32,
    pub fade_frames: u32,
}

// --- helpers::game_client / camera_time / idle_workers records (hq-z1ahpj.1) ---

/// Immutable camera/script observations for one receiving engine operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraTimeObservation {
    pub time_frozen: bool,
    pub movement_finished: bool,
}
impl CameraTimeObservation {
    pub const fn freezes_time(self) -> bool {
        self.time_frozen && !self.movement_finished
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawTimeObservation {
    pub camera: Option<CameraTimeObservation>,
    pub script_debug_frozen: bool,
    pub script_frozen: bool,
    pub show_client_physics: bool,
    /// Logic frame captured once by the driving renderer owner for this draw.
    /// `new` preserves the zero-frame compatibility harness default; production
    /// draw passes bind their world frame with `with_logic_frame`.
    pub logic_frame: UnsignedInt,
}
impl DrawTimeObservation {
    pub const fn new(
        camera: Option<CameraTimeObservation>,
        script_debug_frozen: bool,
        script_frozen: bool,
        show_client_physics: bool,
    ) -> Self {
        Self {
            camera,
            script_debug_frozen,
            script_frozen,
            show_client_physics,
            logic_frame: 0,
        }
    }
    pub const fn with_logic_frame(mut self, logic_frame: UnsignedInt) -> Self {
        self.logic_frame = logic_frame;
        self
    }
    pub const fn logic_frame(self) -> UnsignedInt {
        self.logic_frame
    }
    pub fn is_frozen(self) -> bool {
        self.camera.is_some_and(CameraTimeObservation::freezes_time)
            || self.script_debug_frozen
            || self.script_frozen
    }
    pub fn client_physics_active(self) -> bool {
        self.show_client_physics && !self.is_frozen()
    }
}

/// Session-owned idle-worker presentation events, retaining callback order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleWorkerEvent {
    Add { object: ObjectID, player: Int },
    Remove { object: ObjectID, player: Int },
}

#[derive(Debug, Default)]
pub struct IdleWorkerEvents {
    events: Vec<IdleWorkerEvent>,
}

impl IdleWorkerEvents {
    pub fn add(&mut self, object: ObjectID, player: Int) {
        self.events.push(IdleWorkerEvent::Add { object, player });
    }
    pub fn remove(&mut self, object: ObjectID, player: Int) {
        self.events.push(IdleWorkerEvent::Remove { object, player });
    }
    pub fn take(&mut self) -> Vec<IdleWorkerEvent> {
        std::mem::take(&mut self.events)
    }
}

/// Bone transform override for animated models (turret rotations, recoil shifts).
/// Consumed by the render bridge to produce `render_bridge::BoneOverride`.
#[derive(Clone, Debug)]
pub struct BoneOverrideState {
    pub bone_index: i32,
    pub transform: Matrix3D,
}

/// Per-frame mesh UV override for render sub-objects selected by mesh-name prefix.
#[derive(Clone, Debug)]
pub struct MeshUvOverrideState {
    pub mesh_name_prefix: String,
    pub u_offset: Real,
    pub v_offset: Real,
}

/// Per-frame sub-object visibility override.
///
/// Mirrors W3DModelDraw's C++ `HideShowSubObjInfo` list after normalization.
/// `hidden == true` corresponds to C++ `showSubObject(name, FALSE)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubObjectVisibilityState {
    pub sub_object_name: String,
    pub hidden: bool,
}

/// The four authored W3D weapon-bone bases selected by this draw module's
/// current model-condition state.  They are transported as names, never as
/// renderer-local bone indices, so a later presentation layer can validate
/// them against a freshly loaded W3D hierarchy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelDrawWeaponBoneBindings {
    pub fire_fx: [String; WEAPONSLOT_COUNT],
    pub recoil: [String; WEAPONSLOT_COUNT],
    pub muzzle_flash: [String; WEAPONSLOT_COUNT],
    pub launch: [String; WEAPONSLOT_COUNT],
}

/// Stable identity for one actual DrawModule invocation in a logic drawable
/// frame.  This deliberately uses the runtime draw-module ordinal instead of
/// Rust's internal `ActiveModelState` index: C++ `Drawable::draw()` dispatches
/// its compacted `DrawModule**` list in that order, while a condition/transition
/// vector index is an implementation detail and is not a portable draw-state
/// identity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelDrawSourceIdentity {
    pub runtime_draw_ordinal: u32,
    pub module_name: String,
    pub module_tag: String,
    pub module_tag_name_key: u32,
}

/// Per-frame model draw data written by W3DModelDraw::do_draw_module().
/// Read by the GameClient device layer to produce `render_bridge::DrawSubmission`.
#[derive(Clone, Debug)]
pub struct ModelDrawState {
    /// Filled only when the enclosing `Drawable::draw()` commits this active
    /// module result.  A module cannot mutate a result committed by a previous
    /// draw module in the same frame.
    pub source: ModelDrawSourceIdentity,
    /// The GameLogic drawable ID is diagnostic only.  It is intentionally not
    /// used as an object association key by the GameClient or Main renderer.
    pub logic_drawable_id: u32,
    pub model_name: String,
    pub world_transform: Matrix3D,
    /// Exact `RenderObjClass::Set_ObjectScale` input captured at the
    /// W3DModelDraw commit boundary.  `None` means the owning Drawable was not
    /// available; consumers must not substitute the usual scale of `1.0`.
    pub render_object_scale: Option<Real>,
    /// Exact `RenderObjClass::Set_ObjectColor` value captured at the
    /// W3DModelDraw commit boundary.  This is optional so source records made
    /// by non-W3D producers cannot accidentally acquire a guessed color.
    pub render_object_color: Option<u32>,
    /// Raw ModelConditionFlags bits (u128); client maps to RenderConditionFlags.
    pub condition_flags_bits: u128,
    pub bone_overrides: Vec<BoneOverrideState>,
    pub animation_name: Option<String>,
    /// 0.0–1.0 fraction through the current animation cycle.
    pub animation_time: f32,
    /// Matches AnimMode discriminant (0=Manual … 5=OnceBackwards).
    pub animation_mode: i32,
    pub mesh_uv_overrides: Vec<MeshUvOverrideState>,
    pub sub_object_visibility: Vec<SubObjectVisibilityState>,
    pub weapon_bone_bindings: ModelDrawWeaponBoneBindings,
}

/// C++ `TWheelInfo` subset used by W3DTruckDraw bone placement.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrawWheelInfo {
    pub front_left_height_offset: Real,
    pub front_right_height_offset: Real,
    pub rear_left_height_offset: Real,
    pub rear_right_height_offset: Real,
    pub wheel_angle: Real,
    /// C++ `TWheelInfo::m_framesAirborne`.
    pub frames_airborne: i32,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_receiving_observations_preserve_camera_debug_script_and_physics_terms() {
        for camera_frozen in [false, true] {
            for movement_finished in [false, true] {
                for debug in [false, true] {
                    for script in [false, true] {
                        for show in [false, true] {
                            let input = DrawTimeObservation::new(
                                Some(CameraTimeObservation {
                                    time_frozen: camera_frozen,
                                    movement_finished,
                                }),
                                debug,
                                script,
                                show,
                            );
                            let expected = (camera_frozen && !movement_finished) || debug || script;
                            assert_eq!(input.is_frozen(), expected);
                            assert_eq!(input.client_physics_active(), show && !expected);
                        }
                    }
                }
            }
        }
        assert!(!DrawTimeObservation::new(None, false, false, true).is_frozen());
        let peer = DrawTimeObservation::new(
            Some(CameraTimeObservation {
                time_frozen: true,
                movement_finished: false,
            }),
            false,
            false,
            true,
        );
        let running = DrawTimeObservation::new(
            Some(CameraTimeObservation {
                time_frozen: true,
                movement_finished: true,
            }),
            false,
            false,
            true,
        );
        assert!(peer.is_frozen());
        assert!(!running.is_frozen());
        assert!(peer.is_frozen());
    }

    #[test]
    fn opposite_callbacks_keep_exact_order_and_drain_once_without_peer_events() {
        let mut first = IdleWorkerEvents::default();
        let mut peer = IdleWorkerEvents::default();
        first.remove(17, 2);
        first.add(17, 2);
        peer.add(17, 7);
        assert_eq!(
            first.take(),
            vec![
                IdleWorkerEvent::Remove {
                    object: 17,
                    player: 2
                },
                IdleWorkerEvent::Add {
                    object: 17,
                    player: 2
                }
            ]
        );
        assert!(first.take().is_empty());
        assert_eq!(
            peer.take(),
            vec![IdleWorkerEvent::Add {
                object: 17,
                player: 7
            }]
        );
        first.add(17, 2);
        first.remove(17, 2);
        assert_eq!(
            first.take(),
            vec![
                IdleWorkerEvent::Add {
                    object: 17,
                    player: 2
                },
                IdleWorkerEvent::Remove {
                    object: 17,
                    player: 2
                }
            ]
        );
    }
}
