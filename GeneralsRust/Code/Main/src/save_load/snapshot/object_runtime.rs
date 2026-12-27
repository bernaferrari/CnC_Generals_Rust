//! Object-owned Weapon, TurretAI, OpenContain, AIUpdate and private runtime continuation.
//! Apply at the original post-roster restore phase, without replaying commands.

use super::body_damage_history_persist::ObjectBodySnapshot;
use super::{ObjectSnapshot, WorldSnapshot};
use crate::game_logic::object::TurretSubState;
use crate::game_logic::{GameLogic, KindOf, Object, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::object::locomotor::FinalPosition;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StructureToppleSnapshot {
    matrix: [f32; 16],
    runtime: crate::game_logic::host_structure_topple::HostStructureToppleData,
}

impl StructureToppleSnapshot {
    fn validate(&self) -> SaveLoadResult<()> {
        let data = &self.runtime;
        let values = [
            data.dir_x,
            data.dir_y,
            data.topple_velocity,
            data.accumulated_angle,
            data.structural_integrity,
            data.structural_decay,
            data.lean_radians,
            data.last_crushed_location,
            data.building_height,
            data.facing_width,
            data.crush_damage,
            data.crush_radius,
            data.major_radius,
            data.minor_radius,
            data.orientation,
            data.building_x,
            data.building_y,
            data.building_z,
            data.delay_burst_x,
            data.delay_burst_y,
            data.delay_burst_z,
            data.last_polled_angle,
        ];
        if !self.matrix.iter().all(|value| value.is_finite())
            || !values.iter().all(|value| value.is_finite())
            || !data.angle_fx.iter().all(|(angle, _)| angle.is_finite())
            || !data.pending_fx.iter().all(|effect| {
                [effect.x, effect.y, effect.z]
                    .iter()
                    .all(|value| value.is_finite())
            })
        {
            return Err(SaveLoadError::Corrupted(
                "invalid saved StructureTopple state or receiving module".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObjectRuntimeSnapshot {
    pub(super) body: ObjectBodySnapshot,
    script_targetable: bool,
    masked: bool,
    structure_topple: Option<StructureToppleSnapshot>,
    /// A wreck or piece under rigid physics.
    #[serde(default)]
    loose: Option<generals_sim::body::loose::Loose>,
    open_contain_rally: Option<glam::Vec3>,
    passengers_allowed_to_fire: bool,
    aiming_weapon: bool,
    firing_weapon: bool,
    target_position: Option<glam::Vec3>,
    nationalism: bool,
    fanaticism: bool,
    selectable: bool,
    pilot_find_vehicle: Option<crate::game_logic::PilotFindVehicleState>,
    cleanup_stream_flight: Option<generals_sim::object::CleanupStreamFlight>,
    neutron_missile_flight: Option<generals_sim::combat::neutron_missile::NeutronMissileFlight>,
    angry_mob_flight: Option<generals_sim::angry_mob::AngryMobProjectileFlight>,
    generated_minefield: Option<generals_sim::object::GeneratedMinefield>,
    single_use_command_used: bool,
    ai_attitude: i8,
    custom_indicator_color: Option<u32>,
    vision_range: f32,
    shroud_clearing_range: f32,
    shroud_range: f32,
    pre_attack_ready_at: f32,
    pre_attack_target: Option<u32>,
    consecutive_shot_target: Option<u32>,
    max_shots_to_fire: i32,
    turret_angle_deg: f32,
    turret_pitch_deg: f32,
    turret_idle_scan_next_frame: u32,
    turret_idle_scanning: bool,
    turret_idle_scan_desired_angle_deg: f32,
    turret_idle_scan_index: u32,
    turret_holding: bool,
    turret_hold_until_frame: u32,
    turret_idle_recentering: bool,
    turret_mood_target: bool,
    turret_target_id: Option<u32>,
    turret_force_attacking: bool,
    turret_enabled: bool,
    turret_substate: u8,
    turret_rotating: bool,
    weapon_bonus_solo: u8,
    which_exit_path: i32,
    cheer_timer: f32,
    special_cheering: bool,
    weapon_scatter_targets: [Option<generals_sim::weapon::ScatterTargets>; 3],
    weapon_bonus_horde: bool,
    weapon_bonus_enthusiastic: bool,
    weapon_bonus_subliminal: bool,
    safe_occlusion_frame: u32,
    health_box_offset: [f32; 3],
    last_fire_frame: u32,
    is_recruitable: bool,
    ignore_collisions_until_frame: u32,
    do_final_position: bool,
    final_position: [f32; 3],
    ignored_obstacle_id: Option<u32>,
    can_path_through_units: bool,
    last_command_source: u32,
    /// C++ `m_upgradedLocomotors`.
    locomotor_upgrade: bool,
    /// C++ `m_curLocomotorSet` token (`SET_NORMAL`, `SET_TAXIING`, ...).
    cur_locomotor_set: Option<String>,
    /// C++ Drawable::xfer `m_conditionState` MODELCONDITION_PANICKING
    /// (Drawable.cpp:4927), set by AIPanicState/chooseLocomotorSet(PANIC).
    is_panicking: bool,
    /// Main's effective braking in host sec²; preserve explicit saved values.
    braking: f32,
    /// C++ `Locomotor::m_maxLift`.
    max_lift: f32,
    /// C++ `Locomotor::m_brakingFactor`.
    braking_factor: f32,
    /// C++ `Locomotor::m_closeEnoughDist` (None = leave the create-time value).
    close_enough_dist: Option<f32>,
    /// C++ close-enough-is-3D flag.
    close_enough_dist_3d: bool,
    /// C++ `Locomotor::m_donutTimer`.
    donut_timer: u32,
    /// C++ `Locomotor::m_preferredHeight`.
    preferred_height: f32,
    /// C++ `Locomotor::m_preferredHeightDamping`.
    preferred_height_damping: f32,
    /// C++ `Locomotor::m_flags` (`LocoFlag` bit order).
    loco_flags: u32,
    /// C++ `Locomotor::m_maintainPos` (None = invalid / unset).
    maintain_pos: Option<[f32; 3]>,
    /// C++ `Locomotor::m_angleOffset`.
    wander_angle_offset: f32,
    /// C++ `Locomotor::m_offsetIncrement`.
    wander_offset_increment: f32,
    /// C++ `Locomotor::getTemplateName`, reloaded by `LocomotorSet::xfer`.
    cur_locomotor_name: Option<String>,
    /// C++ `LocomotorSet::m_validLocomotorSurfaces`.
    valid_locomotor_surfaces: u32,
    /// C++ `LocomotorSet::m_downhillOnly`.
    downhill_only: bool,
}

impl ObjectRuntimeSnapshot {
    pub(super) fn capture(game_logic: &GameLogic, object: &Object) -> SaveLoadResult<Self> {
        let id = object.id;
        let saved = Self {
            body: ObjectBodySnapshot::capture(object),
            script_targetable: object.core.script_targetable,
            masked: object.status.masked,
            structure_topple: object.structure_topple_data.as_ref().map(|runtime| {
                StructureToppleSnapshot {
                    matrix: object.get_transform_matrix().to_cols_array(),
                    runtime: (**runtime).clone(),
                }
            }),
            loose: object.loose.as_deref().copied(),
            open_contain_rally: object.open_contain_rally_point,
            passengers_allowed_to_fire: object.passengers_allowed_to_fire,
            aiming_weapon: object.status.is_aiming_weapon,
            firing_weapon: object.status.is_firing_weapon,
            target_position: object.target_location,
            nationalism: object.weapon_bonus_nationalism,
            fanaticism: object.weapon_bonus_fanaticism,
            selectable: object.core.selectable,
            pilot_find_vehicle: game_logic.host_objects().pilot_find_vehicle(id),
            cleanup_stream_flight: game_logic.host_objects().cleanup_stream_flight(id),
            neutron_missile_flight: game_logic
                .host_objects()
                .neutron_missile_flight(id)
                .cloned(),
            angry_mob_flight: game_logic.host_objects().angry_mob_flight(id),
            generated_minefield: game_logic.host_objects().generated_minefield(id).cloned(),
            single_use_command_used: object.core.single_use_command_used,
            ai_attitude: object.ai_attitude,
            custom_indicator_color: object.custom_indicator_color,
            vision_range: object.vision_range,
            shroud_clearing_range: object.shroud_clearing_range,
            shroud_range: object.shroud_range,
            pre_attack_ready_at: object.pre_attack_ready_at,
            pre_attack_target: object.pre_attack_target.map(|id| id.0),
            consecutive_shot_target: object.consecutive_shot_target.map(|id| id.0),
            max_shots_to_fire: object.max_shots_to_fire,
            turret_angle_deg: object.turret_ai.turret_angle_deg,
            turret_pitch_deg: object.turret_ai.turret_pitch_deg,
            turret_idle_scan_next_frame: object.turret_ai.turret_idle_scan_next_frame,
            turret_idle_scanning: object.turret_ai.turret_idle_scanning,
            turret_idle_scan_desired_angle_deg: object.turret_ai.turret_idle_scan_desired_angle_deg,
            turret_idle_scan_index: object.turret_ai.turret_idle_scan_index,
            turret_holding: object.turret_ai.turret_holding,
            turret_hold_until_frame: object.turret_ai.turret_hold_until_frame,
            turret_idle_recentering: object.turret_ai.turret_idle_recentering,
            turret_mood_target: object.turret_ai.turret_mood_target,
            turret_target_id: object.turret_ai.turret_target_id.map(|id| id.0),
            turret_force_attacking: object.turret_ai.turret_force_attacking,
            turret_enabled: object.turret_ai.turret_enabled,
            turret_substate: object.turret_ai.turret_substate.ordinal(),
            turret_rotating: object.turret_ai.turret_rotating,
            weapon_bonus_solo: object.weapon_bonus_solo,
            which_exit_path: object.exit_path_cursor.saved(),
            cheer_timer: object.cheer_timer,
            special_cheering: object_has_special_cheering(object),
            weapon_scatter_targets: object.weapon_instances.each_ref()
                .map(|state| state.scatter_targets().cloned()),
            weapon_bonus_horde: object.weapon_bonus_horde,
            weapon_bonus_enthusiastic: object.weapon_bonus_enthusiastic,
            weapon_bonus_subliminal: object.weapon_bonus_subliminal,
            safe_occlusion_frame: object.safe_occlusion_frame,
            health_box_offset: object.health_box_offset,
            last_fire_frame: object.last_fire_frame,
            is_recruitable: object.is_recruitable,
            ignore_collisions_until_frame: object.ignore_collisions_until_frame,
            do_final_position: object.final_position.is_pending(),
            final_position: object.final_position.target().to_array(),
            ignored_obstacle_id: object.ignored_obstacle_id.map(|id| id.0),
            can_path_through_units: object.can_path_through_units,
            last_command_source: object.last_command_source,
            locomotor_upgrade: object.locomotor_upgrade,
            cur_locomotor_set: object.cur_locomotor_set.clone(),
            is_panicking: object.is_panicking,
            braking: object.braking,
            max_lift: object.max_lift,
            braking_factor: object.braking_factor,
            close_enough_dist: object.close_enough_dist,
            close_enough_dist_3d: object.close_enough_dist_3d,
            donut_timer: object.donut_timer,
            preferred_height: object.loco_preferred_height,
            preferred_height_damping: object.loco_preferred_height_damping,
            loco_flags: pack_loco_flags(object, game_logic.frame),
            maintain_pos: object.maintain_pos.map(|p| [p.x, p.y, p.z]),
            wander_angle_offset: object.wander_angle_offset,
            wander_offset_increment: object.wander_offset_increment,
            cur_locomotor_name: object.cur_locomotor_name.clone(),
            valid_locomotor_surfaces: object.locomotor_surfaces,
            downhill_only: object.downhill_only,
        };
        saved.validate()?;
        Ok(saved)
    }

    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        let finite = [
            self.vision_range,
            self.shroud_clearing_range,
            self.shroud_range,
            self.pre_attack_ready_at,
            self.turret_angle_deg,
            self.turret_pitch_deg,
            self.turret_idle_scan_desired_angle_deg,
            self.cheer_timer,
            self.braking,
            self.max_lift,
            self.braking_factor,
            self.preferred_height,
            self.preferred_height_damping,
            self.wander_angle_offset,
            self.wander_offset_increment,
        ]
        .into_iter()
        .all(f32::is_finite)
            && self.health_box_offset.iter().all(|value| value.is_finite())
            && self.final_position.iter().all(|value| value.is_finite())
            && self.close_enough_dist.is_none_or(|value| value.is_finite())
            && self
                .maintain_pos
                .is_none_or(|value| value.iter().all(|value| value.is_finite()))
            && self
                .neutron_missile_flight
                .as_ref()
                .is_none_or(|flight| flight.is_valid())
            && self
                .cleanup_stream_flight
                .is_none_or(generals_sim::object::CleanupStreamFlight::is_valid)
            && self
                .angry_mob_flight
                .is_none_or(|flight| flight.from.is_finite() && flight.aim.is_finite())
            && self.turret_substate <= TurretSubState::Recenter.ordinal();
        if !finite {
            return Err(SaveLoadError::Corrupted(
                "non-finite runtime scalar in Object record".into(),
            ));
        }
        if self
            .target_position
            .is_some_and(|position| !position.is_finite())
            || self
                .open_contain_rally
                .is_some_and(|point| !point.is_finite())
        {
            return Err(SaveLoadError::Corrupted(
                "invalid Object target or OpenContain rally position".into(),
            ));
        }
        self.body.validate()?;
        if self.loose.as_ref().is_some_and(|body| !body.valid()) {
            return Err(SaveLoadError::Corrupted("invalid saved rigid body".into()));
        }
        if let Some(topple) = &self.structure_topple {
            topple.validate()?;
        }
        Ok(())
    }

    pub(super) fn validate_mine_owners(
        &self,
        owner: ObjectId,
        mines: &mut HashSet<ObjectId>,
    ) -> SaveLoadResult<()> {
        if let Some(field) = &self.generated_minefield
            && field
                .mines
                .iter()
                .any(|mine| *mine == owner || !mines.insert(*mine))
        {
            return Err(SaveLoadError::Corrupted(
                "invalid generated minefield ownership".into(),
            ));
        }
        Ok(())
    }
}

fn validate_receiving(
    game_logic: &GameLogic,
    id: ObjectId,
    saved: &ObjectSnapshot,
) -> SaveLoadResult<()> {
    let record = &saved.lifecycle.runtime;
    let object = game_logic
        .host_object(id)
        .ok_or_else(|| SaveLoadError::Corrupted("saved Object runtime owner is absent".into()))?;
    let template = &object.thing().template;
    if record.structure_topple.is_some()
        && (!template.authored_structure_topple
            || template
                .structure_topple_definition
                .as_ref()
                .is_some_and(Result::is_err))
    {
        return Err(SaveLoadError::Corrupted(
            "invalid saved StructureTopple state or receiving module".into(),
        ));
    }
    if record.open_contain_rally.is_some()
        && template.contain_module.kind == crate::game_logic::ContainModuleKind::None
    {
        return Err(SaveLoadError::Corrupted(
            "saved OpenContain rally owner has no receiving contain module".into(),
        ));
    }
    let receiving_pilot = game_logic.host_objects().pilot_find_vehicle(id).is_some();
    if record.pilot_find_vehicle.is_some() != receiving_pilot {
        return Err(SaveLoadError::Corrupted(format!(
            "saved object {} does not match the receiving PilotFindVehicleUpdate module",
            id.0
        )));
    }
    if record
        .neutron_missile_flight
        .as_ref()
        .is_some_and(|flight| !flight.matches_template(&object.template_name))
    {
        return Err(SaveLoadError::Corrupted(format!(
            "saved object {} does not match its neutron missile template",
            id.0
        )));
    }
    if record.cleanup_stream_flight.is_some()
        && !object
            .template_name
            .eq_ignore_ascii_case(crate::game_logic::host_cleanup_area::HOST_CLEANUP_PROJECTILE)
    {
        return Err(SaveLoadError::Corrupted(format!(
            "saved object {} does not match its cleanup projectile template",
            id.0
        )));
    }
    if record.angry_mob_flight.is_some_and(|flight| {
        !object
            .template_name
            .eq_ignore_ascii_case(flight.kind.projectile_name())
    }) {
        return Err(SaveLoadError::Corrupted(format!(
            "saved object {} does not match its Angry Mob projectile template",
            id.0
        )));
    }
    if record.generated_minefield.is_some() && !object.is_kind_of(KindOf::Structure) {
        return Err(SaveLoadError::Corrupted(format!(
            "saved object {} cannot own a generated minefield",
            id.0
        )));
    }
    if game_logic.locomotor_definitions.is_admitted()
        && let Some(name) = record.cur_locomotor_name.as_deref()
        && game_logic.resolve_receiving_locomotor(name).is_none()
    {
        return Err(SaveLoadError::Corrupted(format!(
            "saved object {} references an unavailable receiving locomotor {name}",
            id.0
        )));
    }
    Ok(())
}

pub(super) fn apply(snapshot: &WorldSnapshot, game_logic: &mut GameLogic) -> SaveLoadResult<()> {
    if snapshot.objects.len() != game_logic.host_objects().registered_len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete receiving Object runtime roster".into(),
        ));
    }
    for (&id, saved) in &snapshot.objects {
        validate_receiving(game_logic, id, saved)?;
    }
    let ids: Vec<_> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    for id in &ids {
        let saved = &snapshot.objects[id].lifecycle.runtime;
        let object = game_logic
            .objects
            .get_mut(id)
            .expect("validated saved Object owner");
        object.active_body_ledger.next_damage_fx_time = saved.body.next_fx_time;
        object.active_body_ledger.last_damage_fx_done = saved.body.last_fx;
        object.target_location = saved.target_position;
        object.status.is_aiming_weapon = saved.aiming_weapon;
        object.status.is_firing_weapon = saved.firing_weapon;
        object.passengers_allowed_to_fire = saved.passengers_allowed_to_fire;
        saved.body.apply(object);
        object.open_contain_rally_point = saved.open_contain_rally;
    }
    for id in &ids {
        let saved = &snapshot.objects[id].lifecycle.runtime;
        if let Some(topple) = &saved.structure_topple {
            game_logic
                .objects
                .get_mut(id)
                .expect("validated saved Object owner")
                .restore_owned_structure_topple(
                    topple.runtime.clone(),
                    glam::Mat4::from_cols_array(&topple.matrix),
                );
        } else {
            game_logic
                .objects
                .get_mut(id)
                .expect("validated saved Object owner")
                .structure_topple_data = None;
        }
        game_logic.objects.get_mut(id).expect("validated saved Object owner").loose =
            saved.loose.map(Box::new);
    }
    for id in ids {
        apply_clocks(game_logic, id, &snapshot.objects[&id].lifecycle.runtime);
    }
    Ok(())
}

fn apply_clocks(game_logic: &mut GameLogic, id: ObjectId, entry: &ObjectRuntimeSnapshot) {
    let selected_locomotor = entry
        .cur_locomotor_name
        .as_deref()
        .and_then(|name| game_logic.resolve_receiving_locomotor(name));
    game_logic
        .objects
        .replace_cleanup_stream_flight(id, entry.cleanup_stream_flight);
    game_logic
        .objects
        .replace_neutron_missile_flight(id, entry.neutron_missile_flight.clone());
    game_logic
        .objects
        .replace_angry_mob_flight(id, entry.angry_mob_flight);
    game_logic
        .objects
        .replace_generated_minefield(id, entry.generated_minefield.clone());
    if let Some(saved) = entry.pilot_find_vehicle {
        *game_logic
            .objects
            .pilot_find_vehicle_mut(id)
            .expect("validated receiving pilot module") = saved;
    }
    let frame = game_logic.frame;
    if let Some(object) = game_logic.objects.get_mut(&id) {
        object.core.script_targetable = entry.script_targetable;
        object.status.masked = entry.masked;
        object.weapon_bonus_nationalism = entry.nationalism;
        object.weapon_bonus_fanaticism = entry.fanaticism;
        object.core.selectable = entry.selectable;
        object.core.single_use_command_used = entry.single_use_command_used;
        object.ai_attitude = entry.ai_attitude;
        object.custom_indicator_color = entry.custom_indicator_color;
        object.vision_range = entry.vision_range;
        object.shroud_clearing_range = entry.shroud_clearing_range;
        object.shroud_range = entry.shroud_range;
        object.pre_attack_ready_at = entry.pre_attack_ready_at;
        object.pre_attack_target = entry.pre_attack_target.map(ObjectId);
        object.consecutive_shot_target = entry.consecutive_shot_target.map(ObjectId);
        object.max_shots_to_fire = entry.max_shots_to_fire;
        object.turret_ai.turret_angle_deg = entry.turret_angle_deg;
        object.turret_ai.turret_pitch_deg = entry.turret_pitch_deg;
        object.turret_ai.turret_idle_scan_next_frame = entry.turret_idle_scan_next_frame;
        object.turret_ai.turret_idle_scanning = entry.turret_idle_scanning;
        object.turret_ai.turret_idle_scan_desired_angle_deg =
            entry.turret_idle_scan_desired_angle_deg;
        object.turret_ai.turret_idle_scan_index = entry.turret_idle_scan_index;
        object.turret_ai.turret_holding = entry.turret_holding;
        object.turret_ai.turret_hold_until_frame = entry.turret_hold_until_frame;
        object.turret_ai.turret_idle_recentering = entry.turret_idle_recentering;
        object.turret_ai.turret_mood_target = entry.turret_mood_target;
        object.turret_ai.turret_target_id = entry.turret_target_id.map(ObjectId);
        object.turret_ai.turret_force_attacking = entry.turret_force_attacking;
        object.turret_ai.turret_enabled = entry.turret_enabled;
        object.turret_ai.turret_substate = TurretSubState::from_ordinal(entry.turret_substate);
        object.turret_ai.turret_rotating = entry.turret_rotating;
        object.weapon_bonus_solo = entry.weapon_bonus_solo;
        object.is_receiving_difficulty_bonus = entry.weapon_bonus_solo != 0;
        object.exit_path_cursor =
            generals_sim::containment_exit::ExitPathCursor::from_saved(entry.which_exit_path);
        object.cheer_timer = entry.cheer_timer;
        set_object_special_cheering(object, entry.special_cheering);
        for (state, targets) in object.weapon_instances.iter_mut().zip(&entry.weapon_scatter_targets) {
            state.restore_scatter_targets(targets.clone());
        }
        object.weapon_bonus_horde = entry.weapon_bonus_horde;
        object.weapon_bonus_enthusiastic = entry.weapon_bonus_enthusiastic;
        object.weapon_bonus_subliminal = entry.weapon_bonus_subliminal;
        object.safe_occlusion_frame = entry.safe_occlusion_frame;
        object.health_box_offset = entry.health_box_offset;
        object.last_fire_frame = entry.last_fire_frame;
        object.is_recruitable = entry.is_recruitable;
        object.ignore_collisions_until_frame = entry.ignore_collisions_until_frame;
        object.final_position = FinalPosition::new(
            glam::Vec3::from_array(entry.final_position),
            entry.do_final_position,
        );
        object.ignored_obstacle_id = entry.ignored_obstacle_id.map(ObjectId);
        object.can_path_through_units = entry.can_path_through_units;
        object.last_command_source = entry.last_command_source;
        object.selected_locomotor_definition = None;
        object
            .cur_locomotor_name
            .clone_from(&entry.cur_locomotor_name);
        // Definition facts come from the receiving world; transferred
        // motion, arrival, and pose remain runtime state below.
        if let Some(binding) = selected_locomotor {
            // Guard/panic capsules restored their explicit wander width
            // first; keep it through this definition reconstruction.
            let saved_width = (object.unit_ai_runtime.panic().is_some()
                || object.unit_ai_runtime.guard_phase().is_some())
            .then_some(object.wander_width_factor);
            crate::game_logic::locomotor_bootstrap::apply_host_locomotor_template_facts(
                object, &binding,
            );
            if let Some(width) = saved_width {
                object.wander_width_factor = width;
            }
        }
        object.restore_saved_locomotor(entry.locomotor_upgrade, entry.cur_locomotor_set.clone());
        object.is_panicking = entry.is_panicking;
        object.braking = entry.braking;
        object.max_lift = entry.max_lift;
        object.braking_factor = entry.braking_factor;
        object.close_enough_dist = entry.close_enough_dist;
        object.close_enough_dist_3d = entry.close_enough_dist_3d;
        object.donut_timer = entry.donut_timer;
        object.loco_preferred_height = entry.preferred_height;
        object.loco_preferred_height_damping = entry.preferred_height_damping;
        apply_loco_flags(object, entry.loco_flags, frame);
        object.maintain_pos = entry.maintain_pos.map(glam::Vec3::from_array);
        object.wander_angle_offset = entry.wander_angle_offset;
        object.wander_offset_increment = entry.wander_offset_increment;
        object.locomotor_surfaces = entry.valid_locomotor_surfaces;
        object.downhill_only = entry.downhill_only;
        if entry.loco_flags & WORLD_VELOCITY == 0 {
            upgrade_legacy_motion(object, entry);
        }
    }
}

/// Check speed ranges before retiring the receiving world's objects.
/// Controller selection happens later, so allow for the largest conversion
/// on every axis. Contact and aiming also need finite squared speeds.
pub(super) fn validate_motion_range(saved: &ObjectSnapshot) -> SaveLoadResult<()> {
    use generals_sim::time::LOGIC_FRAMES_PER_SECOND as HZ;
    use glam::Vec3;

    let runtime = &saved.lifecycle.runtime;
    let legacy = runtime.loco_flags & WORLD_VELOCITY == 0;
    let scale = if legacy { HZ } else { 1. };
    let fits = |value: Vec3| (value * scale).length_squared().is_finite();
    // A legacy rigid body's host copy was stale. Only its solver velocity
    // survives conversion. New records must have a usable host copy too.
    let valid_speed = match &runtime.loose {
        Some(body) => body.velocity.length_squared().is_finite()
            && (legacy || fits(saved.movement.velocity)),
        None => fits(saved.movement.velocity),
    };
    let valid_impulses = saved.lifecycle.components.physics.as_ref().is_none_or(|state| {
        fits(state.accel) && fits(state.previous_accel)
    });
    let valid_skid = saved.lifecycle.behaviors.crash_skid.as_ref().is_none_or(|skid| {
        fits(Vec3::new(skid.velocity[0], skid.velocity[1], 0.))
            && fits(Vec3::X * skid.impact_speed)
    });
    if !valid_speed || !valid_impulses || !valid_skid {
        let units = if legacy { "legacy" } else { "world" };
        return Err(SaveLoadError::Corrupted(format!(
            "invalid physics lifecycle for object {} ({units} motion out of range)", saved.id.0
        )));
    }
    Ok(())
}

/// Decode mixed-unit saves once, after both the locomotor and the physics
/// continuation have been restored. New saves never infer units from state.
fn upgrade_legacy_motion(object: &mut Object, entry: &ObjectRuntimeSnapshot) {
    use generals_sim::time::LOGIC_FRAMES_PER_SECOND as HZ;
    use glam::Vec3;

    let payload = &object.payload;
    let scripted = object.cargo_delivery.is_some()
        || object.a10_strike_transport.is_some()
        || object.spectre_gunship_update.is_some()
        || object.scud_storm_missile_flight.is_some()
        || entry.neutron_missile_flight.is_some()
        || entry.cleanup_stream_flight.is_some()
        || payload.carpet_bomb_payload
        || payload.artillery_barrage_shell
        || payload.a10_strike_missile
        || payload.leaflet_transport_target.is_some()
        || payload.leaflet_container
        || payload.paradrop_transport_target.is_some()
        || payload.paradrop_parachute
        || payload.daisy_cutter_bomb
        || payload.anthrax_bomb_payload
        || payload.cluster_mines_bomb
        || payload.emp_pulse_bomb
        || payload.spectre_howitzer_shell
        || payload.helix_napalm_bomb_projectile
        || payload.aurora_bomb_projectile;
    let scale = if scripted || object.loose.is_some() {
        Vec3::splat(HZ)
    } else if payload.countermeasure_flare || object.is_rappelling()
        || object.artillery_barrage_transport.as_ref().is_some_and(|flight| !flight.uses_wing_physics())
        || (object.loco_appearance == crate::game_logic::LocomotorAppearance::Thrust
            && object.crash_skid.is_none() && object.slow_death.is_none() && object.debris_draw.is_none())
    {
        Vec3::ONE
    } else if object.horizontal_stepped_frame.is_some() {
        Vec3::new(1., HZ, 1.)
    } else {
        Vec3::splat(HZ)
    };
    if let Some(skid) = &mut object.crash_skid {
        skid.velocity = skid.velocity.map(|axis| axis * HZ);
        skid.impact_speed *= HZ;
    }
    // Rigid momentum was always in world units, even when its mirror was stale.
    object.movement.velocity = object.loose.as_ref()
        .map_or(object.movement.velocity * scale, |rigid| rigid.velocity);
    object.pending_velocity_change *= scale;
    object.last_velocity_change *= scale;
    object.invalidate_velocity_magnitude();
}

// Bits 0-11 mirror C++ LocoFlag. Bit 12 tags all three velocity axes and
// both impulse accumulators. Bit 31 records a horizontal step whose age is
// stored in bits 16-30, saturating.
const WORLD_VELOCITY: u32 = 1 << 12;
const STEPPED_PRESENT: u32 = 1 << 31;
const STEPPED_AGE_SHIFT: u32 = 16;
const STEPPED_AGE_MAX: u32 = 0x7fff;

fn pack_loco_flags(object: &crate::game_logic::Object, frame: u32) -> u32 {
    let mut flags = WORLD_VELOCITY;
    let mut set = |bit: u32, on: bool| {
        if on {
            flags |= 1 << bit;
        }
    };
    // C++ LocoFlag order (Locomotor.h:397-408).
    set(0, object.is_braking);
    set(1, object.allow_invalid_position);
    set(2, object.maintain_pos_valid);
    set(3, object.precise_z_pos);
    set(4, object.no_slow_down_as_approaching_dest);
    set(5, object.over_water);
    set(6, object.ultra_accurate);
    set(7, object.moving_backwards);
    set(8, object.doing_three_point_turn);
    set(9, object.is_climbing);
    set(10, object.close_enough_dist_3d);
    set(11, object.wander_offset_increasing);
    if let Some(stepped) = object.horizontal_stepped_frame {
        let age = frame.saturating_sub(stepped).min(STEPPED_AGE_MAX);
        flags |= STEPPED_PRESENT | (age << STEPPED_AGE_SHIFT);
    }
    flags
}

fn apply_loco_flags(object: &mut crate::game_logic::Object, flags: u32, frame: u32) {
    let on = |bit: u32| flags & (1 << bit) != 0;
    object.is_braking = on(0);
    object.allow_invalid_position = on(1);
    object.maintain_pos_valid = on(2);
    object.precise_z_pos = on(3);
    object.no_slow_down_as_approaching_dest = on(4);
    object.over_water = on(5);
    object.ultra_accurate = on(6);
    object.moving_backwards = on(7);
    object.doing_three_point_turn = on(8);
    object.is_climbing = on(9);
    object.close_enough_dist_3d = on(10);
    object.wander_offset_increasing = on(11);
    object.horizontal_stepped_frame = (flags & STEPPED_PRESENT != 0)
        .then(|| frame.saturating_sub((flags >> STEPPED_AGE_SHIFT) & STEPPED_AGE_MAX));
}

fn special_cheering_mask() -> u128 {
    1u128 << crate::game_logic::host_enum_table_residual::special_cheering_model_bit()
}

fn object_has_special_cheering(object: &crate::game_logic::Object) -> bool {
    object.model_condition_bits & special_cheering_mask() != 0
}

fn set_object_special_cheering(object: &mut crate::game_logic::Object, on: bool) {
    let mask = special_cheering_mask();
    if on {
        object.model_condition_bits |= mask;
    } else {
        object.model_condition_bits &= !mask;
    }
}

#[cfg(test)]
#[path = "locomotor_restore_tests.rs"]
mod locomotor_restore_tests;

#[cfg(test)]
#[path = "object_runtime_tests.rs"]
mod tests;
