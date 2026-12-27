use super::*;
use crate::game_logic::object::WeaponFireStatus;
use generals_sim::object::animation_steering::SteeringAnimation;
use generals_sim::weapon::WeaponSlotType;

#[cfg(feature = "game_client")]
#[path = "physics_visual_host_inputs.rs"]
pub(crate) mod physics_visual_host_inputs;

#[cfg(all(test, feature = "game_client"))]
#[path = "host_draw_schedule.rs"]
pub(crate) mod host_draw_schedule;

#[cfg(feature = "game_client")]
#[path = "physics_visual_host.rs"]
pub(crate) mod physics_visual_host;

#[cfg(feature = "game_client")]
#[path = "physics_visual_enhanced.rs"]
pub(crate) mod physics_visual_enhanced;

#[path = "relief_grounding.rs"]
pub(crate) mod relief_grounding;

#[cfg(feature = "game_client")]
pub use physics_visual_host::HostPhysicsVisualFacts;

#[cfg(feature = "game_client")]
#[path = "flight_attitude_host.rs"]
pub(crate) mod flight_attitude_host;

#[cfg(all(test, feature = "game_client"))]
#[path = "physics_visual_host_tests.rs"]
mod physics_visual_host_tests;

#[cfg(all(test, feature = "game_client"))]
#[path = "host_draw_schedule_tests.rs"]
mod host_draw_schedule_tests;

#[cfg(test)]
#[path = "float_sway_ownership_tests.rs"]
mod float_sway_ownership_tests;

/// Build the dynamic part of one selected Draw module's C++ projectile-bone
/// visibility vector.  The caller appends it after static state directives so
/// the existing exact-HLOD resolver preserves C++ last-write behavior.
fn authored_projectile_clip_subobject_visibility(
    draw_model: &crate::assets::AuthoredDrawModel,
    statuses: &[Option<PresentationProjectileClipStatus>; 3],
) -> Vec<crate::assets::AuthoredDrawSubobjectVisibility> {
    let feedback = &draw_model.projectile_bone_feedback;
    let bindings = &draw_model.weapon_bone_bindings;
    if !feedback.source_fields_valid || !bindings.source_fields_valid {
        return Vec::new();
    }

    let mut directives = Vec::new();
    for slot in [0u8, 1, 2] {
        if !feedback.is_enabled_for_slot(slot) {
            continue;
        }
        let Some(status) = statuses.get(usize::from(slot)).copied().flatten() else {
            continue;
        };
        // C++ debug-crashes then returns when `maxCount < showCount`.
        if status.max_shots == 0 || status.max_shots < status.shots_remaining {
            continue;
        }
        let Some(binding) = bindings.slot(slot) else {
            continue;
        };
        let hide_count = status.max_shots - status.shots_remaining;
        if let Some(name) = binding.projectile_hide_show_bone.as_deref() {
            if !name.trim().is_empty() {
                directives.push(crate::assets::AuthoredDrawSubobjectVisibility {
                    name: name.to_string(),
                    hidden: hide_count > 0,
                });
            }
            continue;
        }
        // C++ formats an absent/empty `WeaponLaunchBone` as `01`, `02`, …;
        // retain that exact result instead of adding a Rust-only source gate.
        // The HLOD resolver still applies it only to an exact retained child.
        let launch_bone_base = binding.launch_bone_base.as_deref().unwrap_or_default();
        for projectile_index in 0..status.max_shots {
            let ordinal = projectile_index + 1;
            directives.push(crate::assets::AuthoredDrawSubobjectVisibility {
                name: format!("{launch_bone_base}{ordinal:02}"),
                hidden: ordinal <= hide_count,
            });
        }
    }
    directives
}

/// Drawable.cpp:4278 reads the Object's full transform. Keep the reason
/// for using a matrix so only a structure topple can alter collapse flags.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FrozenObjectPose {
    Topple(glam::Mat4),
    Tumble(glam::Mat4),
    Wreck(glam::Mat4),
    Projectile(glam::Mat4),
}

impl FrozenObjectPose {
    pub(crate) fn matrix(self) -> glam::Mat4 {
        match self {
            Self::Topple(matrix) | Self::Tumble(matrix) | Self::Wreck(matrix) | Self::Projectile(matrix) => matrix,
        }
    }
}

/// Snapshot-owned unit mesh/position/selection/FOW input for the main unit render pass.
///
/// Built only from `PresentationFrame` — no live `GameLogic` or shroud borrow.
/// W3D asset resolve uses `assets::mesh_asset_resolve` from `model_key`
/// (see OWNERSHIP residual notes — fail-closed vs full material/animation parity).
#[derive(Debug, Clone, PartialEq)]
pub struct UnitRenderInput {
    pub(crate) receiving_draw_models:
        Option<std::sync::Arc<crate::game_logic::thing::ReceivingDrawModels>>,
    pub id: ObjectId,
    pub template_name: String,
    /// Primary model retained for backwards-compatible callers. The WGPU mesh
    /// pass renders every entry in `draw_models`, not just this first key.
    pub model_key: String,
    /// Shared selected models in source order, retaining distinct module IDs
    /// even when modules use the same basename.
    pub draw_models: std::sync::Arc<[crate::assets::AuthoredDrawModel]>,
    /// Send-safe object/world identity frozen from the source host Drawable.
    /// Mutable transition playback belongs to the receiving RenderPipeline.
    pub(crate) draw_playback_identity: Option<crate::assets::LiveDrawPlaybackIdentity>,
    #[cfg(feature = "game_client")]
    pub(crate) native_emp_update: bool,
    pub(crate) draw_animation_completion_targets:
        Vec<crate::assets::LiveDrawAnimationCompletionTarget>,
    /// Local transform completed once by the driving visual owner. Matrix
    /// reads never advance locomotor state or consume client randomness.
    pub physics_visual_local: Option<glam::Mat4>,
    pub(crate) object_pose: Option<FrozenObjectPose>,
    #[cfg(feature = "game_client")]
    pub specialized_draw:
        Option<std::sync::Arc<game_client::core::PresentationSpecializedDrawSnapshot>>,
    /// Frozen C++ `Drawable::updateDrawableClipStatus` payloads.  They retain
    /// concrete WeaponSet slot identity rather than collapsing to the active
    /// weapon, because C++ broadcasts every slot to every Draw module.
    pub projectile_clip_statuses: [Option<PresentationProjectileClipStatus>; 3],
    /// Mesh scale residual frozen from presentation (default 1.0).
    pub mesh_scale: f32,
    pub team: Team,
    pub team_color: [f32; 4],
    pub position: Vec3,
    pub orientation: f32,
    /// C++ FloatUpdate yaw/pitch instance-matrix rotations, frozen with the
    /// object pose. The renderer never looks up another world or frame.
    pub float_yaw: f32,
    pub float_pitch: f32,
    /// FloatUpdate is enabled: Enhanced rendering floats the hull on the swell.
    pub float_enabled: bool,
    /// Rests on the logic ground (not a structure, aircraft, rider, bridge
    /// deck or hover height): Enhanced draws it down into crater relief.
    pub rests_on_ground: bool,
    /// Enhanced sinking clock: slow-death start and scheduled removal frames.
    pub float_sink_since: Option<u32>,
    pub float_sink_until: Option<u32>,
    /// C++ ToppleUpdate lean residual for mesh tilt.
    pub topple_lean_radians: f32,
    /// Share of a tree turned to ash that has blown away.
    pub ash: f32,
    /// C++ `m_toppleDirection.x` (host X).
    pub topple_dir_x: f32,
    /// C++ `m_toppleDirection.y` (host Z).
    pub topple_dir_y: f32,
    /// Local collapse or impact tilt in radians.
    pub local_lean: [f32; 2],
    /// C++ `Drawable::setShadowsEnabled` (false while toppling).
    pub shadows_enabled: bool,
    /// Template `Shadow` bits (C++ `ObjectShadowType`).
    pub shadow_type_bits: u32,
    /// Template `ShadowSizeX` (elevation clamp degrees for `SHADOW_VOLUME`).
    pub shadow_size_x: f32,
    /// Receiver beneath this snapshot, also for airborne objects.
    pub shadow_ground_y: f32,
    /// Resolved alongside the visible model, before any render pass runs.
    pub(crate) shadow: UnitShadow,
    /// C++ `Drawable::m_terrainDecalType`.
    pub terrain_decal_type: u8,
    /// C++ `Drawable::setTerrainDecalSize` (major axis).
    pub terrain_decal_size: f32,
    /// C++ `Drawable::m_decalOpacity` after fade LERP.
    pub terrain_decal_opacity: f32,
    /// Frozen host primary-turret yaw (degrees). The active collector applies
    /// it only to an exact source-authored HLOD `Turret` pivot; this field
    /// must never alter the hull world matrix.
    pub turret_angle_deg: f32,
    /// Frozen host primary-turret pitch (degrees), consumed only by an exact
    /// source-authored HLOD `TurretPitch` pivot.
    pub turret_pitch_deg: f32,
    /// Frozen host TURRET_ALT yaw/pitch (degrees) for exact `AltTurret` /
    /// `AltTurretPitch` pivots; 0 when the object has no alt TurretAI.
    pub alt_turret_angle_deg: f32,
    pub alt_turret_pitch_deg: f32,
    pub selected: bool,
    pub selection_radius: f32,
    /// C++ Drawable selection flash envelope residual frames remaining.
    pub selection_flash_remaining: u32,
    /// C++ `flashAsSelected(&color)` envelope RGB. `None` is white default.
    pub selection_flash_color: Option<[f32; 3]>,

    /// Frozen ModelConditionFlags residual for mesh subobject selection.
    pub model_condition_bits: u128,
    /// Production door residual phase.
    pub production_door_phase: u8,
    pub is_structure: bool,
    pub is_unit: bool,
    /// Frozen combat motion flags for mesh model-condition stamping.
    pub moving: bool,
    pub attacking: bool,
    pub is_firing_weapon: bool,
    pub is_aiming_weapon: bool,
    /// Active weapon slot (0=A,1=B,2=C).
    pub active_weapon_slot: u8,
    /// WeaponFireStatus ordinal.
    pub weapon_fire_status: u8,
    /// Panicking residual.
    pub is_panicking: bool,
    /// moving_backwards residual.
    pub moving_backwards: bool,
    /// weapon_set_player_upgrade residual.
    pub weapon_set_player_upgrade: bool,
    /// Weapon crate upgrade level 0/1/2.
    pub weapon_crate_upgrade: u8,
    /// Armor crate upgrade level 0/1/2.
    pub armor_crate_upgrade: u8,
    /// Enemy-near model.
    pub enemy_near: bool,
    /// ARMED model.
    pub armed: bool,
    /// Shockwave airborne.
    pub shock_was_airborne: bool,
    /// Shock allow bounce.
    pub shock_allow_bounce: bool,
    /// Shock grounded-once.
    pub shock_grounded_once: bool,
    /// Shock stun frames remaining.
    pub shock_stun_frames: u32,
    /// Power plant rods extended.
    pub power_plant_rods_extended: bool,
    /// Power plant rods done frame.
    pub power_plant_rods_done_frame: u32,
    /// Jet slow-death active.
    pub jet_slow_death_active: bool,
    /// Animation steering turn anim ordinal.
    pub anim_steer_turn: u8,
    /// Body damage ordinal for mesh variant resolve (0..3).
    pub body_damage_state: u8,
    /// C++ TINT_STATUS_POISONED.
    pub poison_tinted: bool,
    /// C++ DefectionHelper flash.
    pub defector_flash: bool,
    /// C++ OBJECT_STATUS_DEPLOYED.
    pub is_deployed: bool,
    /// Structure radar dish active.
    pub radar_active: bool,
    /// Radar extend animation complete.
    pub radar_extend_complete: bool,
    /// C++ effectively stealthed (stealthed && !detected && !disguised).
    pub effectively_stealthed: bool,
    /// Structure under construction.
    pub under_construction: bool,
    /// Construction progress 0..1.
    pub construction_percent: f32,
    /// C++ `GeometryInfo::getMaxHeightAbovePosition` frozen for construction sink.
    pub max_height_above_position: f32,

    /// Disguised residual (mesh/template swap for non-allied viewers).
    pub disguised: bool,
    /// Disguise template name for mesh key swap.
    pub disguise_as_template: Option<String>,
    /// Structure occupant count (garrisoned model bit).
    pub occupant_count: u16,
    /// Host AI state ordinal (Docked=12, Docking=18, ...).
    pub ai_state_ordinal: u8,
    /// Combat cycle rider slot (1-based).
    pub combat_cycle_rider: u8,
    /// Container id when this unit is inside another object.
    pub contained_by: Option<ObjectId>,
    /// Parachuting residual for mesh model-condition.
    pub parachuting: bool,
    /// using_ability residual (special power pose).
    pub using_ability: bool,
    /// airborne_target residual (air unit identity).
    pub airborne_target: bool,
    /// Presentation object type for jet exhaust.
    pub object_type: PresentationObjectType,
    /// Velocity residual for jet exhaust when moving.
    pub velocity: Vec3,
    pub(crate) enhanced_models: bool,
    /// Presentation veterancy residual for weaponset model bits.
    pub veterancy: PresentationVeterancy,
    /// Over-water residual for mesh model-condition.
    pub over_water: bool,
    /// Terrain cell cliff.
    pub cell_is_cliff: bool,
    /// Terrain cell underwater.
    pub cell_is_underwater: bool,
    /// Any host disable residual that blocks acting (stun pose).
    pub disabled: bool,
    /// Second-life residual.
    pub second_life: bool,
    /// Front crushed.
    pub front_crushed: bool,
    /// Back crushed.
    pub back_crushed: bool,
    /// USER_1 model.
    pub user_1: bool,
    /// USER_2 model.
    pub user_2: bool,
    /// Parachute open (with parachuting => freefall when false).
    pub parachute_open: bool,
    /// World snow residual stamped into mesh model-condition.
    pub world_is_snow: bool,
    /// C++ `TheKey_objectWeather`: 0 follow `world_is_snow`, 1 force clear, 2 force set.
    pub object_weather: i32,
    /// C++ `TheKey_objectTime`: 0 follow `world_is_night`, 1 force clear, 2 force set.
    pub object_time: i32,

    /// World night residual stamped into mesh model-condition.
    pub world_is_night: bool,
    /// Captured residual for CAPTURED model-condition.
    pub captured: bool,
    /// Power plant overcharge.
    pub overcharge_enabled: bool,
    /// Death type name residual for burned/aflame pose.
    pub death_type_name: String,
    /// Continuous-fire level (0 slow / 1 mean / 2 fast).
    pub continuous_fire_level: u8,
    /// Prone residual.
    pub prone: bool,
    /// Weapons jammed.
    pub jammed: bool,
    /// destroyed/dying residual.
    pub destroyed: bool,
    /// Continuous-fire coast-until frame for reload.
    pub continuous_fire_coast_until_frame: u32,
    /// Presentation logic frame for coast comparison.
    pub logic_frame: u32,
    /// Surrendered residual (RAISING_FLAG mesh bit).
    pub is_surrendered: bool,
    /// Skip main mesh pass when RenderBridge owns this drawable.
    pub engine_bridged: bool,
    /// Local-player FOW from the presentation snapshot (not a live shroud query).
    pub fow_visibility: ObjectVisibility,
    /// Frozen Drawable StealthLook opacity.  This is deliberately independent
    /// from FOW alpha: C++ friendly stealth uses alpha blending while FOW
    /// remains fully visible for the allied viewer.
    pub presentation_opacity: f32,
    /// C++ `Drawable::m_secondMaterialPassOpacity` heat-vision overlay.
    pub second_material_pass_opacity: f32,
    /// Frozen C++ Drawable tint-status RGB (signed additive; 0 = none).
    pub status_tint: [f32; 3],
    /// Frozen stored supply boxes/cash used to stamp MODELCONDITION_CARRYING.
    pub stored_supplies: u32,
    /// Frozen warehouse crate-box count for W3DSupplyDraw hide.
    pub drawable_supply_boxes: i32,
    /// Frozen warehouse startingBoxes for W3DSupplyDraw hide.
    pub drawable_supply_max_boxes: i32,
    /// Frozen dock kind so crate hide only runs on warehouses.
    pub dock_kind: crate::game_logic::DockKind,
    /// Frozen direct-object C++ shroud facts.  Renderer code receives this
    /// owned input and must not derive an ordinal status from FOW alpha.
    pub drawable_shroud: PresentationDrawableShroudFacts,
    /// C++ SubObjectsUpgrade show/hide (Bombload / BombWing).
    /// Applied after INI ConditionState so disguise-reveal restore wins last.
    pub sub_object_visibility: crate::game_logic::host_sub_objects_upgrade::HostSubObjectVisibility,
}

impl UnitRenderInput {
    /// A dead machine, given to the shared body physics.
    pub(crate) fn is_wreck(&self) -> bool { matches!(self.object_pose, Some(FrozenObjectPose::Wreck(_))) }
}

/// Frozen transform before per-draw instance and physics adjustments.
pub(super) struct MeshPose {
    position: glam::Vec3,
    orientation: f32,
    topple_lean_radians: f32,
    topple_dir_x: f32,
    topple_dir_y: f32,
    local_lean: [f32; 2],
    object_pose: Option<FrozenObjectPose>,
}

impl MeshPose {
    /// Chassis in world coordinates, independent of the retained drawable's
    /// mesh scale and local attachments. Both publications use the same pose.
    #[cfg(feature = "game_client")]
    pub(super) fn step_delta(
        logic: &crate::game_logic::GameLogic,
        obj: &crate::game_logic::Object,
        old: &RenderableObject,
        old_pose: Option<FrozenObjectPose>,
    ) -> glam::Mat4 {
        let enhanced = logic.motion_rules.enhanced();
        let infantry = obj.is_kind_of(crate::game_logic::KindOf::Infantry);
        let (orientation, local_lean) = super::build::actor_attitude(
            logic,
            obj,
            enhanced,
            infantry,
            obj.is_alive(),
            logic.frame,
        );
        let object_pose = super::build::object_pose(obj, enhanced, infantry);
        let mut position = obj.get_position();
        position.y += obj.presentation_collapse_height_offset();
        if !enhanced || !infantry {
            position.y += obj.presentation_slow_death_sink_offset();
        }
        let (sx, sz) = obj.presentation_collapse_shudder();
        position.x += sx;
        position.z += sz;
        let topple_lean_radians = obj.presentation_topple_lean_radians();
        if old_pose.is_none()
            && object_pose.is_none()
            && orientation == old.orientation
            && local_lean == old.local_lean
            && topple_lean_radians == 0.
            && old.topple_lean_radians == 0.
        {
            return glam::Mat4::from_translation(position - old.position);
        }
        let (topple_dir_x, topple_dir_y) = obj.presentation_topple_dir();
        let now = Self {
            position,
            orientation,
            local_lean,
            object_pose,
            topple_lean_radians,
            topple_dir_x,
            topple_dir_y,
        };
        let anchor = Self {
            position: old.position,
            orientation: old.orientation,
            local_lean: old.local_lean,
            object_pose: old_pose,
            topple_lean_radians: old.topple_lean_radians,
            topple_dir_x: old.topple_dir_x,
            topple_dir_y: old.topple_dir_y,
        };
        now.matrix(1., None, None) * anchor.matrix(1., None, None).inverse()
    }

    pub(super) fn root(
        object: &RenderableObject,
        object_pose: Option<FrozenObjectPose>,
        direct: Option<&PresentationDirectHostDrawable>,
    ) -> glam::Mat4 {
        let scale = direct
            .map(|row| row.visual_mesh_scale)
            .filter(|value| value.is_finite())
            .unwrap_or(object.mesh_scale);
        Self {
            position: object.position,
            orientation: object.orientation,
            topple_lean_radians: object.topple_lean_radians,
            topple_dir_x: object.topple_dir_x,
            topple_dir_y: object.topple_dir_y,
            local_lean: object.local_lean,
            object_pose,
        }
        .matrix(scale, None, None)
    }

    fn matrix(
        &self,
        mesh_scale: f32,
        instance: Option<glam::Mat4>,
        physics_visual_local: Option<glam::Mat4>,
    ) -> glam::Mat4 {
        let scale = if mesh_scale.is_finite() {
            mesh_scale
        } else {
            1.0
        };
        let lean = if self.topple_lean_radians.is_finite() {
            self.topple_lean_radians
        } else {
            0.0
        };
        // C++ applies turret yaw/pitch through ModelConditionInfo's exact
        // HTree bones after it has positioned the Drawable. Do not fold those
        // gameplay residuals into this hull matrix: a missing/unsupported
        // HLOD binding must keep the chassis orientation intact.
        // C++ ToppleUpdate::update In_Place_Pre_Rotate_X(-vel * dir.y) +
        // In_Place_Pre_Rotate_Y(vel * dir.x). Host Y-up: C++ Y → host Z.
        let mut dx = if self.topple_dir_x.is_finite() {
            self.topple_dir_x
        } else {
            0.0
        };
        let mut dy = if self.topple_dir_y.is_finite() {
            self.topple_dir_y
        } else {
            0.0
        };
        let dir_len = (dx * dx + dy * dy).sqrt();
        if dir_len > 1e-6 {
            dx /= dir_len;
            dy /= dir_len;
        } else {
            dx = 1.0;
            dy = 0.0;
        }
        let [cx, cz] = self.local_lean;
        let fall = if lean.abs() > 1e-8 {
            glam::Mat4::from_rotation_x(-lean * dy) * glam::Mat4::from_rotation_z(lean * dx)
        } else if cx.is_finite() && cz.is_finite() && cx * cx + cz * cz > 1e-12 {
            // Local tilt keeps the feet or foundation anchored under the model.
            glam::Mat4::from_rotation_x(-cz) * glam::Mat4::from_rotation_z(cx)
        } else {
            glam::Mat4::IDENTITY
        };
        // Source local Float/Parachute matrices come from the receiving Drawable;
        // frozen diagnostic sine fields never reconstruct another writable instance.
        let mut base = glam::Mat4::from_translation(self.position)
            * glam::Mat4::from_rotation_y(self.orientation)
            * fall;
        if let Some(pose) = self.object_pose {
            // The authoritative original incremental transform already carries
            // the fall. Do not rotate the aggregate lean a second time.
            base = pose.matrix();
            base.w_axis = self.position.extend(1.0);
        }
        // Drawable.cpp2639-2647 and1380: Object * instance * Physics.
        // W3DModelDraw.cpp2022 scales afterward; asset drawScale is already baked.
        if let Some(instance) = instance {
            base *= instance;
        }
        if let Some(physics) = physics_visual_local {
            base *= physics;
        }
        base *= glam::Mat4::from_scale(glam::Vec3::splat(scale));
        base
    }
}

impl UnitRenderInput {
    /// C++ DebrisDrawInterface selects an instance mesh after the receiving
    /// template's Draw modules and condition state have been admitted.
    pub(crate) fn apply_debris_model_override(&mut self, model_name: Option<&str>) {
        let Some(model_name) = model_name.filter(|name| !name.trim().is_empty()) else {
            return;
        };
        let Some(receiving) = self.receiving_draw_models.as_deref() else {
            return;
        };
        let debris_modules = receiving
            .module_class_names()
            .iter()
            .enumerate()
            .filter_map(|(index, class)| {
                class.eq_ignore_ascii_case("W3DDebrisDraw").then_some(index as u32)
            })
            .collect::<Vec<_>>();
        if debris_modules.is_empty() {
            return;
        }

        // C++ DebrisDrawInterface::setModelName applies to each admitted
        // W3DDebrisDraw module. Preserve its module identity and every other
        // Draw module; an empty selected state may still receive this authored
        // instance model because the DebrisDraw interface itself is present.
        let mut draw_models = self.draw_models.to_vec();
        for module_index in debris_modules {
            if let Some(draw) = draw_models
                .iter_mut()
                .find(|draw| draw.module_index == module_index)
            {
                draw.model_key = model_name.to_owned();
            } else {
                draw_models.push(crate::assets::AuthoredDrawModel {
                    module_index,
                    model_key: model_name.to_owned(),
                    ..Default::default()
                });
            }
        }
        draw_models.sort_by_key(|draw| draw.module_index);
        self.draw_models = draw_models.into();
        if let Some(first) = self.draw_models.first() {
            self.model_key = first.model_key.clone();
        }
    }

    pub fn from_renderable(ro: &RenderableObject) -> Self {
        // `None` is an intentional fail-closed result from the retained
        // Object INI ConditionState table (for example `Model = None` or an
        // unsupported source token). Do not turn it back into a bare template
        // name here; that would render a pristine proxy instead. Older saved
        // presentation frames only carry `model_key`, so synthesize one module
        // for that back-compatible representation.
        let draw_models = match ro.model_key.as_deref() {
            Some(model_key) if ro.draw_models.is_empty() && !model_key.trim().is_empty() => {
                std::sync::Arc::from([crate::assets::AuthoredDrawModel {
                    module_index: 0,
                    model_key: model_key.to_owned(),
                    ..Default::default()
                }])
            }
            _ => std::sync::Arc::clone(&ro.draw_models),
        };
        Self::with_draw_models(ro, draw_models)
    }

    fn with_draw_models(
        ro: &RenderableObject,
        draw_models: std::sync::Arc<[crate::assets::AuthoredDrawModel]>,
    ) -> Self {
        let model_key = draw_models
            .first()
            .map(|model| model.model_key.clone())
            .unwrap_or_default();
        Self {
            receiving_draw_models: ro.receiving_draw_models.clone(),
            id: ro.id,
            template_name: ro.template_name.clone(),
            model_key,
            draw_models,
            draw_playback_identity: ro.draw_playback_identity.clone(),
            #[cfg(feature = "game_client")]
            native_emp_update: ro.native_emp_update,
            draw_animation_completion_targets: Vec::new(),
            physics_visual_local: None,
            object_pose: None,
            #[cfg(feature = "game_client")]
            specialized_draw: None,
            projectile_clip_statuses: ro.projectile_clip_statuses,
            mesh_scale: if ro.mesh_scale.is_finite() {
                ro.mesh_scale
            } else {
                1.0
            },
            team: ro.team,
            team_color: ro.team_color,
            position: ro.position,
            orientation: ro.orientation,
            float_yaw: ro.float_yaw,
            float_pitch: ro.float_pitch,
            float_enabled: ro.float_enabled,
            rests_on_ground: relief_grounding::rests_on_ground(
                ro.ground_height_from_terrain.then_some(ro.ground_height),
                ro.position.y,
                ro.is_structure || ro.airborne_target || ro.parachuting || ro.contained_by.is_some(),
            ),
            float_sink_since: ro.float_sink_since,
            float_sink_until: ro.float_sink_until,
            topple_lean_radians: ro.topple_lean_radians,
            ash: ro.ash,
            topple_dir_x: ro.topple_dir_x,
            topple_dir_y: ro.topple_dir_y,
            local_lean: ro.local_lean,
            shadows_enabled: ro.shadows_enabled,
            shadow_type_bits: ro.shadow_type_bits,
            shadow_size_x: ro.shadow_size_x,
            shadow_ground_y: ro.shadow_receiver.layer_height.unwrap_or(ro.ground_height),
            shadow: UnitShadow::default(),
            terrain_decal_type: ro.terrain_decal_type,
            terrain_decal_size: ro.terrain_decal_size,
            terrain_decal_opacity: ro.terrain_decal_opacity,
            turret_angle_deg: ro.turret_angle_deg,
            turret_pitch_deg: ro.turret_pitch_deg,
            alt_turret_angle_deg: ro.alt_turret_angle_deg,
            alt_turret_pitch_deg: ro.alt_turret_pitch_deg,
            selection_flash_color: ro.selection_flash_color,

            selected: ro.selected,
            selection_radius: ro.selection_radius.max(5.0),
            selection_flash_remaining: ro.selection_flash_remaining,
            model_condition_bits: ro.model_condition_bits,
            production_door_phase: ro.production_door_phase,
            is_structure: ro.is_structure,
            is_unit: ro.is_unit,
            moving: ro.moving,
            attacking: ro.attacking,
            is_firing_weapon: ro.is_firing_weapon,
            is_aiming_weapon: ro.is_aiming_weapon,
            active_weapon_slot: ro.active_weapon_slot,
            weapon_fire_status: ro.weapon_fire_status,
            is_panicking: ro.is_panicking,
            moving_backwards: ro.moving_backwards,
            weapon_set_player_upgrade: ro.weapon_set_player_upgrade,
            weapon_crate_upgrade: ro.weapon_crate_upgrade,
            armor_crate_upgrade: ro.armor_crate_upgrade,
            enemy_near: ro.enemy_near,
            armed: ro.armed,
            body_damage_state: ro.body_damage_state,
            shock_was_airborne: ro.shock_was_airborne,
            shock_allow_bounce: ro.shock_allow_bounce,
            shock_grounded_once: ro.shock_grounded_once,
            shock_stun_frames: ro.shock_stun_frames,
            power_plant_rods_extended: ro.power_plant_rods_extended,
            power_plant_rods_done_frame: ro.power_plant_rods_done_frame,
            jet_slow_death_active: ro.jet_slow_death_active,
            anim_steer_turn: ro.anim_steer_turn,
            poison_tinted: ro.poison_tinted,
            defector_flash: ro.defector_flash,
            is_deployed: ro.is_deployed,
            radar_active: ro.radar_active,
            radar_extend_complete: ro.radar_extend_complete,
            effectively_stealthed: ro.effectively_stealthed,
            under_construction: ro.under_construction,
            construction_percent: ro.construction_percent,
            max_height_above_position: ro.max_height_above_position,

            disguised: ro.disguised,
            disguise_as_template: ro.disguise_as_template.clone(),
            occupant_count: ro.occupant_count,
            ai_state_ordinal: ro.ai_state_ordinal,
            combat_cycle_rider: ro.combat_cycle_rider,
            contained_by: ro.contained_by,
            parachuting: ro.parachuting,
            using_ability: ro.using_ability,
            airborne_target: ro.airborne_target,
            object_type: ro.object_type,
            velocity: ro.velocity,
            enhanced_models: ro.stride_from_speed,
            veterancy: ro.veterancy,
            over_water: ro.over_water,
            cell_is_cliff: ro.cell_is_cliff,
            cell_is_underwater: ro.cell_is_underwater,
            disabled: ro.disabled,
            second_life: ro.second_life,
            front_crushed: ro.front_crushed,
            back_crushed: ro.back_crushed,
            user_1: ro.user_1,
            user_2: ro.user_2,
            parachute_open: ro.parachute_open,
            world_is_snow: false,
            object_weather: ro.object_weather,
            object_time: ro.object_time,
            world_is_night: false,

            captured: ro.captured,
            overcharge_enabled: ro.overcharge_enabled,
            death_type_name: ro.death_type_name.clone(),
            continuous_fire_level: ro.continuous_fire_level,
            prone: ro.prone,
            jammed: ro.weapons_jammed,
            destroyed: ro.destroyed,
            continuous_fire_coast_until_frame: ro.continuous_fire_coast_until_frame,
            logic_frame: 0,
            is_surrendered: ro.is_surrendered,
            engine_bridged: ro.engine_bridged,
            fow_visibility: ro.fow_visibility,
            presentation_opacity: 1.0,
            second_material_pass_opacity: 0.0,
            status_tint: ro.status_tint,
            stored_supplies: ro.authored_carried_boxes
                .map_or(ro.stored_supplies, |boxes| boxes.max(0) as u32),
            drawable_supply_boxes: if ro.dock_kind == crate::game_logic::DockKind::SupplyWarehouse {
                ro.drawable_supply_boxes
            } else {
                0
            },
            drawable_supply_max_boxes: if ro.dock_kind
                == crate::game_logic::DockKind::SupplyWarehouse
            {
                ro.drawable_supply_max_boxes
            } else {
                0
            },
            dock_kind: ro.dock_kind,
            drawable_shroud: ro.drawable_shroud,
            sub_object_visibility: ro.sub_object_visibility.clone(),
        }
    }

    /// Construct the main mesh-pass input after the frame-level environment
    /// channels have been frozen.  Keeping selection inside this constructor
    /// makes selected Draw models opaque to presentation queries; they only
    /// replace them for an actual disguise.
    pub fn from_renderable_with_environment(
        asset_manager: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
        ro: &RenderableObject,
        world_is_snow: bool,
        world_is_night: bool,
        logic_frame: u32,
    ) -> Self {
        let mut input = if ro.receiving_draw_models.is_some() {
            // The authored selector fills the final models after stamping
            // the environment. No prior Draw selection needs to be copied.
            Self::with_draw_models(ro, Default::default())
        } else {
            Self::from_renderable(ro)
        };
        input.world_is_snow = world_is_snow;
        input.world_is_night = world_is_night;
        input.logic_frame = logic_frame;
        input.resolve_draw_models_for_frozen_conditions(asset_manager);
        input
    }

    /// Apply the retained Object INI Draw-state selector after every frozen
    /// presentation condition has been stamped. This is deliberately before
    /// the query-layer disguise override: an actual disguise owns its Object
    /// identity, while ordinary inputs keep opaque exact W3D module keys for
    /// the renderer.
    /// Exact source first ObjectDrawInterface, even if selected Model=None.
    /// Missing receiving source metadata is an unresolved producer seam; do not
    /// infer an interface from first visible model or global template lookup.
    #[cfg(test)]
    pub(crate) fn first_object_draw(
        &self,
    ) -> std::result::Result<Option<crate::assets::AuthoredDrawModel>, ()> {
        self.receiving_draw_models
            .as_deref()
            .ok_or(())?
            .first_object_draw(self.model_condition_bits_with_combat_flags())
    }

    pub(crate) fn resolve_draw_models_for_frozen_conditions(
        &mut self,
        asset_manager: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
    ) {
        let bits = self.model_condition_bits_with_combat_flags();
        let dest = match self.receiving_draw_models.as_deref() {
            Some(models) => models.select(bits),
            None => crate::assets::resolve_presentation_draw_models_for_conditions(
                asset_manager,
                &self.template_name,
                &self.draw_models,
                bits,
            )
            .into(),
        };
        self.draw_models = dest;
        self.model_key = self
            .draw_models
            .first()
            .map(|model| model.model_key.clone())
            .unwrap_or_default();
    }

    pub(crate) fn resolve_draw_models_for_template(
        &mut self,
        asset_manager: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
        template_name: &str,
        fallback_draw_models: &[crate::assets::AuthoredDrawModel],
    ) {
        let dest = crate::assets::resolve_presentation_draw_models_for_conditions(
            asset_manager,
            template_name,
            fallback_draw_models,
            self.model_condition_bits_with_combat_flags(),
        );
        // This explicit different visual identity is not the original
        // Object's table. Its receiving catalogue is a separate migration.
        self.receiving_draw_models = None;
        self.template_name = template_name.to_owned();
        self.draw_models = dest.into();
        self.model_key = self
            .draw_models
            .first()
            .map(|model| model.model_key.clone())
            .unwrap_or_default();
    }

    pub(crate) fn apply_live_draw_transition_playback(
        &mut self,
        asset_manager: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
        playback_by_module: &mut std::collections::HashMap<
            crate::assets::LiveDrawPlaybackKey,
            crate::assets::LiveDrawPlayback,
        >,
    ) {
        self.draw_animation_completion_targets.clear();
        if let Some(identity) = self.draw_playback_identity.as_ref() {
            self.draw_models = if let Some(receiving) = &self.receiving_draw_models {
                receiving
                    .apply_live_draw_transition_playback(
                        self.model_condition_bits_with_combat_flags(),
                        identity,
                        playback_by_module,
                    )
                    .unwrap_or_default()
            } else {
                let mut models = crate::assets::apply_live_draw_transition_playback_for_object(
                    asset_manager,
                    playback_by_module,
                    identity,
                    &self.template_name,
                    self.draw_models.to_vec(),
                );
                models.retain(|model| !model.model_key.is_empty());
                models.into()
            };
            self.draw_animation_completion_targets = self
                .draw_models
                .iter()
                .filter(|model| model.is_transition)
                .map(|model| identity.completion_target(model.module_index))
                .collect();
        }
        self.model_key = self
            .draw_models
            .first()
            .map(|model| model.model_key.clone())
            .unwrap_or_default();
    }

    pub(crate) fn draw_animation_completion_target(
        &self,
        module_index: u32,
    ) -> Option<&crate::assets::LiveDrawAnimationCompletionTarget> {
        self.draw_animation_completion_targets
            .iter()
            .find(|target| target.module_index() == module_index)
    }

    /// Resolve C++ W3DModelDraw child visibility for exactly one selected
    /// Draw module.
    ///
    /// `Drawable::setModelConditionState` applies the selected state's static
    /// Show/Hide vector, then `Object::adjustModelConditionForWeaponStatus`
    /// broadcasts clip status in PRIMARY/SECONDARY/TERTIARY order.  Appending
    /// the dynamic directives after the static vector preserves that actual
    /// invocation order for the existing exact-HLOD last-write resolver.
    #[cfg(any(test, not(feature = "game_client")))]
    pub(crate) fn authored_subobject_visibility_for_draw_model(
        &self,
        draw_model: &crate::assets::AuthoredDrawModel,
    ) -> Vec<crate::assets::AuthoredDrawSubobjectVisibility> {
        self.authored_subobject_visibility_with_installed_children(draw_model, None)
    }

    pub(crate) fn authored_subobject_visibility_with_installed_children(
        &self,
        draw_model: &crate::assets::AuthoredDrawModel,
        installed: Option<&[crate::assets::AuthoredDrawSubobjectVisibility]>,
    ) -> Vec<crate::assets::AuthoredDrawSubobjectVisibility> {
        let mut directives = installed.unwrap_or(&draw_model.subobject_visibility).to_vec();
        directives.extend(authored_projectile_clip_subobject_visibility(
            draw_model,
            &self.projectile_clip_statuses,
        ));
        // C++ SubObjectsUpgrade::upgradeImplementation / forceRefresh runs
        // after ConditionState hide/show. Skip while disguised: the live
        // visual is the replacement template, which has no Bombload children.
        if !self.disguised {
            directives.extend(self.sub_object_visibility.directives().map(|(name, hidden)| {
                crate::assets::AuthoredDrawSubobjectVisibility {
                    name: name.to_owned(),
                    hidden,
                }
            }));
        }
        directives
    }

    /// World matrix for the unit mesh pass (translation + Y rotation + mesh scale).
    /// Scale is presentation-frozen from the template residual (default 1.0).
    pub fn world_matrix(&self) -> glam::Mat4 {
        self.world_matrix_with_mesh_scale(self.mesh_scale)
    }

    /// Native assets bake the absolute scale into geometry. Keep all source
    /// post-scale translation (construction/physics included) while factoring
    /// only the linear geometry scale, without taking a reciprocal of zero.
    #[cfg(test)]
    pub(crate) fn world_matrix_without_geometry_scale(&self) -> glam::Mat4 {
        let mut parent = self.world_matrix_with_mesh_scale(1.0);
        parent.w_axis = self.world_matrix().w_axis;
        parent
    }

    /// Same pose kernel with an explicit geometry factor; native ghost capture
    /// bakes absolute scale into its prototype, including a legitimate zero.
    pub(crate) fn world_matrix_with_mesh_scale(&self, mesh_scale: f32) -> glam::Mat4 {
        self.world_matrix_with_mesh_scale_and_instance(mesh_scale, None)
    }
    /// Enhanced surface detail floats an enabled FloatUpdate hull on the
    /// swell (pitch, roll and heave from bow, stern, port and starboard,
    /// plus wake churn) instead of the authored sine sway. Classic, and
    /// anything not snapped to water, keeps the receiving instance.
    #[cfg(feature = "game_client")]
    pub(crate) fn enhanced_float_instance(
        &self,
        instance: Option<glam::Mat4>,
        terrain: Option<&game_client::terrain::terrain_visual::TerrainVisualImpl>,
        ground: Option<&generals_sim::environment::EnvironmentField>,
    ) -> Option<glam::Mat4> {
        if !self.float_enabled {
            return instance;
        }
        let Some(terrain) = terrain else {
            return instance;
        };
        let at = glam::Vec2::new(self.position.x, self.position.z);
        let stir = ground.filter(|g| !g.is_empty()).map_or(0.0, |g| g.sample(at).disturbance);
        let Some(pose) =
            terrain.float_pose(self.position, self.orientation, self.selection_radius, stir)
        else {
            return instance;
        };
        Some(pose.instance(game_client::terrain::water_buoyancy::kept_instance_yaw(instance)))
    }

    pub(crate) fn world_matrix_with_drawable_instance(
        &self,
        instance: Option<glam::Mat4>,
    ) -> glam::Mat4 {
        self.world_matrix_with_mesh_scale_and_instance(self.mesh_scale, instance)
    }
    pub(crate) fn world_matrix_without_geometry_scale_and_instance(
        &self,
        instance: Option<glam::Mat4>,
    ) -> glam::Mat4 {
        let mut parent = self.world_matrix_with_mesh_scale_and_instance(1., instance);
        parent.w_axis = self.world_matrix_with_drawable_instance(instance).w_axis;
        parent
    }
    fn world_matrix_with_mesh_scale_and_instance(
        &self,
        mesh_scale: f32,
        instance: Option<glam::Mat4>,
    ) -> glam::Mat4 {
        MeshPose {
            position: self.position,
            orientation: self.orientation,
            topple_lean_radians: self.topple_lean_radians,
            topple_dir_x: self.topple_dir_x,
            topple_dir_y: self.topple_dir_y,
            local_lean: self.local_lean,
            object_pose: self.object_pose,
        }
        .matrix(mesh_scale, instance, self.physics_visual_local)
    }

    /// Ensure combat motion flags are present in model-condition bits.
    /// Also stamp production-door phase bits for structure mesh.
    /// Stamp deployed + radar dish model-condition residual bits.
    /// Stamp construction scaffold model-condition residual bits.
    /// Stamp GARRISONED model-condition residual when occupied.
    /// Stamp parachuting / jetexhaust / using-weapon residual bits.
    /// Stamp weaponset veterancy residual bits.
    /// Stamp OVER_WATER residual bit; RIDER1..8 pass through per cnc-7nw.
    /// Stamp body-damage / DISGUISED / STUNNED residual bits.
    /// Stamp TOPPLED / FREEFALL / NIGHT / SNOW residual bits.
    /// Stamp CAPTURED / LOADED / POWER_PLANT_UPGRADED residual bits.
    /// Stamp BURNED / AFLAME / SPECIAL_CHEERING / CARRYING residual bits.
    /// Stamp CONTINUOUS_FIRE_* / PRONE / PREATTACK_A / TURRET_ROTATE residual bits.
    /// Stamp JAMMED / DYING / RELOADING_A / PACKING / UNPACKING residual bits.
    /// Stamp RAISING_FLAG from is_surrendered.
    pub fn model_condition_bits_with_combat_flags(&self) -> u128 {
        super::draw_conditions::DrawConditionFacts {
            active_weapon_slot: WeaponSlotType::from_u32(u32::from(self.active_weapon_slot))
                .unwrap_or(WeaponSlotType::Primary),
            ai_state: crate::game_logic::AIState::from_ordinal(
                self.ai_state_ordinal,
            ),
            airborne_target: self.airborne_target,
            anim_steer_turn: SteeringAnimation::from_ordinal(self.anim_steer_turn),
            armed: self.armed,
            armor_crate_upgrade: self.armor_crate_upgrade,
            attacking: self.attacking,
            back_crushed: self.back_crushed,
            body_damage_state: self.body_damage_state,
            captured: self.captured,
            cell_is_cliff: self.cell_is_cliff,
            cell_is_underwater: self.cell_is_underwater,
            combat_cycle_rider: self.combat_cycle_rider,
            construction_percent: self.construction_percent,
            continuous_fire_coast_until_frame: self.continuous_fire_coast_until_frame,
            continuous_fire_level: self.continuous_fire_level,
            destroyed: self.destroyed,
            disguised: self.disguised,
            dock_kind: self.dock_kind,
            enemy_near: self.enemy_near,
            front_crushed: self.front_crushed,
            is_deployed: self.is_deployed,
            is_firing_weapon: self.is_firing_weapon,
            is_aiming_weapon: self.is_aiming_weapon,
            is_panicking: self.is_panicking,
            is_structure: self.is_structure,
            is_surrendered: self.is_surrendered,
            is_unit: self.is_unit,
            jammed: self.jammed,
            jet_slow_death_active: self.jet_slow_death_active,
            logic_frame: self.logic_frame,
            model_condition_bits: self.model_condition_bits,
            moving: self.moving,
            moving_backwards: self.moving_backwards,
            object_type: self.object_type,
            object_weather: self.object_weather,
            object_time: self.object_time,
            occupant_count: self.occupant_count,
            over_water: self.over_water,
            parachute_open: self.parachute_open,
            parachuting: self.parachuting,
            production_door_phase: self.production_door_phase,
            prone: self.prone,
            radar_active: self.radar_active,
            radar_extend_complete: self.radar_extend_complete,
            second_life: self.second_life,
            shock_grounded_once: self.shock_grounded_once,
            shock_stun_frames: self.shock_stun_frames,
            stored_supplies: self.stored_supplies,
            topple_lean_radians: self.topple_lean_radians,
            under_construction: self.under_construction,
            user_1: self.user_1,
            user_2: self.user_2,
            using_ability: self.using_ability,
            whole: self.enhanced_models && self.is_structure && !self.destroyed,
            weapon_fire_status: WeaponFireStatus::from_ordinal(self.weapon_fire_status),
            world_is_night: self.world_is_night,
            world_is_snow: self.world_is_snow,
        }
        .bits()
    }

    /// Never-explored skip for the main mesh pass (snapshot FOW only).
    #[inline]
    pub fn fow_should_render(&self) -> bool {
        self.fow_visibility.should_render()
    }

    /// C++ TintEnvelope residual intensity (linear fade over decay frames).
    pub fn selection_flash_intensity(&self) -> f32 {
        let base = crate::game_logic::host_saboteur::selection_flash_intensity(
            self.selection_flash_remaining,
        );
        // Defector cover flash forces full white selection flash.
        if self.defector_flash {
            base.max(1.0)
        } else {
            base
        }
    }

    /// C++ `flashAsSelected(&color)` RGB, or white when unspecified.
    #[inline]
    pub fn selection_flash_color_rgba(&self) -> [f32; 4] {
        match self.selection_flash_color {
            Some(c) => [c[0], c[1], c[2], 1.0],
            None => [1.0, 1.0, 1.0, 1.0],
        }
    }
}

impl PresentationFrame {
    pub(super) fn freeze_drawable_status_tints_from_logic(&mut self, logic: &mut GameLogic) {
        let objects = &logic.objects;
        let owner = &mut logic.drawable_tint_envelopes;
        owner.retain(|id| id & 0x8000_0000 == 0 && objects.lookup(&ObjectId(id)).is_some());
        self.freeze_drawable_status_tints(owner);
    }

    /// Sample client tint once after all object/authority overlays are complete.
    fn freeze_drawable_status_tints(&mut self, owner: &mut crate::game_logic::DrawableTintEnvelopes) {
        for ro in &mut self.objects {
            // A fallen soldier keeps his colours. He is no scorched machine.
            if ro.destroyed && ro.stride_from_speed && matches!(ro.object_type, PresentationObjectType::Infantry) {
                ro.status_tint = [0.; 3];
                continue;
            }
            ro.status_tint = owner.sample(
                ro.id.0,
                self.frame.0,
                crate::game_logic::drawable_disabled_dark_tint(
                    ro.disabled_emp,
                    ro.disabled_hacked,
                    ro.disabled_paralyzed,
                    ro.disabled_underpowered,
                    ro.disabled_freefall,
                    ro.disabled_subdued,
                    ro.disabled_default,
                    ro.disabled_script_underpowered,
                ),
                ro.gaining_subdual,
                ro.weapon_bonus_frenzy,
                matches!(ro.object_type, PresentationObjectType::Infantry),
            );
            if !self.object_poses.is_empty()
                && matches!(self.object_poses.get(&ro.id), Some(FrozenObjectPose::Wreck(_)))
            {
                for (tint, soot) in ro.status_tint.iter_mut().zip([0.20, 0.215, 0.225]) {
                    *tint -= soot;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod drawable_instance_order_tests;
