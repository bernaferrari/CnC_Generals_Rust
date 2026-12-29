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
    /// C++ `Locomotor::m_donutTimer`.
    donut_timer: u32,
    /// C++ `Locomotor::m_preferredHeight`.
    preferred_height: f32,
    /// C++ `Locomotor::m_preferredHeightDamping`.
    preferred_height_damping: f32,
    /// C++ `Locomotor::m_flags` (`LocoFlag` bit order).
    loco_flags: u16,
    /// Exact tick of the horizontal march. Vertical travel may still be pending.
    horizontal_stepped_frame: Option<u32>,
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
            structure_topple: object.display.collapse.structure_topple_data.as_ref().map(|runtime| {
                StructureToppleSnapshot {
                    matrix: object.get_transform_matrix().to_cols_array(),
                    runtime: (**runtime).clone(),
                }
            }),
            loose: object.motion.loose.as_deref().copied(),
            open_contain_rally: object.transit.passengers.open_contain_rally_point,
            passengers_allowed_to_fire: object.transit.passengers.passengers_allowed_to_fire,
            aiming_weapon: object.status.is_aiming_weapon,
            firing_weapon: object.status.is_firing_weapon,
            target_position: object.targeting.target_location,
            nationalism: object.armament.bonuses.nationalism,
            fanaticism: object.armament.bonuses.fanaticism,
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
            ai_attitude: object.orders.ai_attitude,
            custom_indicator_color: object.display.appearance.custom_indicator_color,
            vision_range: object.sensors.vision.vision_range,
            shroud_clearing_range: object.sensors.vision.shroud_clearing_range,
            shroud_range: object.sensors.vision.shroud_range,
            pre_attack_ready_at: object.armament.firing.pre_attack_ready_at,
            pre_attack_target: object.armament.firing.pre_attack_target.map(|id| id.0),
            consecutive_shot_target: object.armament.firing.consecutive_shot_target.map(|id| id.0),
            max_shots_to_fire: object.armament.firing.max_shots_to_fire,
            turret_angle_deg: object.turrets.turret_ai.turret_angle_deg,
            turret_pitch_deg: object.turrets.turret_ai.turret_pitch_deg,
            turret_idle_scan_next_frame: object.turrets.turret_ai.turret_idle_scan_next_frame,
            turret_idle_scanning: object.turrets.turret_ai.turret_idle_scanning,
            turret_idle_scan_desired_angle_deg: object.turrets.turret_ai.turret_idle_scan_desired_angle_deg,
            turret_idle_scan_index: object.turrets.turret_ai.turret_idle_scan_index,
            turret_holding: object.turrets.turret_ai.turret_holding,
            turret_hold_until_frame: object.turrets.turret_ai.turret_hold_until_frame,
            turret_idle_recentering: object.turrets.turret_ai.turret_idle_recentering,
            turret_mood_target: object.turrets.turret_ai.turret_mood_target,
            turret_target_id: object.turrets.turret_ai.turret_target_id.map(|id| id.0),
            turret_force_attacking: object.turrets.turret_ai.turret_force_attacking,
            turret_enabled: object.turrets.turret_ai.turret_enabled,
            turret_substate: object.turrets.turret_ai.turret_substate.ordinal(),
            turret_rotating: object.turrets.turret_ai.turret_rotating,
            weapon_bonus_solo: object.armament.bonuses.solo,
            which_exit_path: object.transit.passengers.exit_path_cursor.saved(),
            cheer_timer: object.display.appearance.cheer_timer,
            special_cheering: object_has_special_cheering(object),
            weapon_scatter_targets: object.armament.firing.weapon_instances.each_ref()
                .map(|state| state.scatter_targets().cloned()),
            weapon_bonus_horde: object.armament.bonuses.horde,
            weapon_bonus_enthusiastic: object.armament.bonuses.enthusiastic,
            weapon_bonus_subliminal: object.armament.bonuses.subliminal,
            safe_occlusion_frame: object.display.appearance.safe_occlusion_frame,
            health_box_offset: object.display.appearance.health_box_offset,
            last_fire_frame: object.armament.firing.last_fire_frame,
            is_recruitable: object.orders.is_recruitable,
            ignore_collisions_until_frame: object.motion.collision.ignore_collisions_until_frame,
            do_final_position: object.motion.navigation.final_position.is_pending(),
            final_position: object.motion.navigation.final_position.target().to_array(),
            ignored_obstacle_id: object.motion.blocking.ignored_obstacle_id.map(|id| id.0),
            can_path_through_units: object.motion.collision.can_path_through_units,
            last_command_source: object.orders.last_command_source,
            locomotor_upgrade: object.armament.upgrades.locomotor_upgrade,
            cur_locomotor_set: object.motion.locomotor.cur_locomotor_set.clone(),
            is_panicking: object.orders.is_panicking,
            braking: object.motion.locomotor.braking,
            max_lift: object.motion.locomotor.max_lift,
            braking_factor: object.motion.locomotor.braking_factor,
            close_enough_dist: object.motion.navigation.close_enough_dist,
            donut_timer: object.motion.locomotor.donut_timer,
            preferred_height: object.motion.locomotor.loco_preferred_height,
            preferred_height_damping: object.motion.locomotor.loco_preferred_height_damping,
            loco_flags: pack_loco_flags(object),
            horizontal_stepped_frame: object.motion.locomotor.horizontal_stepped_frame,
            maintain_pos: object.motion.locomotor.maintain_pos.map(|p| [p.x, p.y, p.z]),
            wander_angle_offset: object.motion.locomotor.wander_angle_offset,
            wander_offset_increment: object.motion.locomotor.wander_offset_increment,
            cur_locomotor_name: object.motion.locomotor.cur_locomotor_name.clone(),
            valid_locomotor_surfaces: object.motion.locomotor.locomotor_surfaces,
            downhill_only: object.motion.locomotor.downhill_only,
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
        && (!template.destruction.authored_structure_topple
            || template
                .destruction.structure_topple_definition
                .as_ref()
                .is_some_and(Result::is_err))
    {
        return Err(SaveLoadError::Corrupted(
            "invalid saved StructureTopple state or receiving module".into(),
        ));
    }
    if record.open_contain_rally.is_some()
        && template.transport.contain_module.kind == crate::game_logic::ContainModuleKind::None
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
        .is_some_and(|flight| !flight.matches_template(&object.identity.template_name))
    {
        return Err(SaveLoadError::Corrupted(format!(
            "saved object {} does not match its neutron missile template",
            id.0
        )));
    }
    if record.cleanup_stream_flight.is_some()
        && !object
            .identity.template_name
            .eq_ignore_ascii_case(crate::game_logic::host_cleanup_area::HOST_CLEANUP_PROJECTILE)
    {
        return Err(SaveLoadError::Corrupted(format!(
            "saved object {} does not match its cleanup projectile template",
            id.0
        )));
    }
    if record.angry_mob_flight.is_some_and(|flight| {
        !object
            .identity.template_name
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
    if game_logic.rules.combat_rules.locomotor_definitions.is_admitted()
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
        object.targeting.target_location = saved.target_position;
        object.status.is_aiming_weapon = saved.aiming_weapon;
        object.status.is_firing_weapon = saved.firing_weapon;
        object.transit.passengers.passengers_allowed_to_fire = saved.passengers_allowed_to_fire;
        saved.body.apply(object);
        object.transit.passengers.open_contain_rally_point = saved.open_contain_rally;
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
                .display.collapse.structure_topple_data = None;
        }
        game_logic.objects.get_mut(id).expect("validated saved Object owner").motion.loose =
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
    if let Some(object) = game_logic.objects.get_mut(&id) {
        object.core.script_targetable = entry.script_targetable;
        object.status.masked = entry.masked;
        object.armament.bonuses.nationalism = entry.nationalism;
        object.armament.bonuses.fanaticism = entry.fanaticism;
        object.core.selectable = entry.selectable;
        object.core.single_use_command_used = entry.single_use_command_used;
        object.orders.ai_attitude = entry.ai_attitude;
        object.display.appearance.custom_indicator_color = entry.custom_indicator_color;
        object.sensors.vision.vision_range = entry.vision_range;
        object.sensors.vision.shroud_clearing_range = entry.shroud_clearing_range;
        object.sensors.vision.shroud_range = entry.shroud_range;
        object.armament.firing.pre_attack_ready_at = entry.pre_attack_ready_at;
        object.armament.firing.pre_attack_target = entry.pre_attack_target.map(ObjectId);
        object.armament.firing.consecutive_shot_target = entry.consecutive_shot_target.map(ObjectId);
        object.armament.firing.max_shots_to_fire = entry.max_shots_to_fire;
        object.turrets.turret_ai.turret_angle_deg = entry.turret_angle_deg;
        object.turrets.turret_ai.turret_pitch_deg = entry.turret_pitch_deg;
        object.turrets.turret_ai.turret_idle_scan_next_frame = entry.turret_idle_scan_next_frame;
        object.turrets.turret_ai.turret_idle_scanning = entry.turret_idle_scanning;
        object.turrets.turret_ai.turret_idle_scan_desired_angle_deg =
            entry.turret_idle_scan_desired_angle_deg;
        object.turrets.turret_ai.turret_idle_scan_index = entry.turret_idle_scan_index;
        object.turrets.turret_ai.turret_holding = entry.turret_holding;
        object.turrets.turret_ai.turret_hold_until_frame = entry.turret_hold_until_frame;
        object.turrets.turret_ai.turret_idle_recentering = entry.turret_idle_recentering;
        object.turrets.turret_ai.turret_mood_target = entry.turret_mood_target;
        object.turrets.turret_ai.turret_target_id = entry.turret_target_id.map(ObjectId);
        object.turrets.turret_ai.turret_force_attacking = entry.turret_force_attacking;
        object.turrets.turret_ai.turret_enabled = entry.turret_enabled;
        object.turrets.turret_ai.turret_substate = TurretSubState::from_ordinal(entry.turret_substate);
        object.turrets.turret_ai.turret_rotating = entry.turret_rotating;
        object.armament.bonuses.solo = entry.weapon_bonus_solo;
        object.armament.bonuses.is_receiving_difficulty_bonus = entry.weapon_bonus_solo != 0;
        object.transit.passengers.exit_path_cursor =
            generals_sim::containment_exit::ExitPathCursor::from_saved(entry.which_exit_path);
        object.display.appearance.cheer_timer = entry.cheer_timer;
        set_object_special_cheering(object, entry.special_cheering);
        for (state, targets) in object.armament.firing.weapon_instances.iter_mut().zip(&entry.weapon_scatter_targets) {
            state.restore_scatter_targets(targets.clone());
        }
        object.armament.bonuses.horde = entry.weapon_bonus_horde;
        object.armament.bonuses.enthusiastic = entry.weapon_bonus_enthusiastic;
        object.armament.bonuses.subliminal = entry.weapon_bonus_subliminal;
        object.display.appearance.safe_occlusion_frame = entry.safe_occlusion_frame;
        object.display.appearance.health_box_offset = entry.health_box_offset;
        object.armament.firing.last_fire_frame = entry.last_fire_frame;
        object.orders.is_recruitable = entry.is_recruitable;
        object.motion.collision.ignore_collisions_until_frame = entry.ignore_collisions_until_frame;
        object.motion.navigation.final_position = FinalPosition::new(
            glam::Vec3::from_array(entry.final_position),
            entry.do_final_position,
        );
        object.motion.blocking.ignored_obstacle_id = entry.ignored_obstacle_id.map(ObjectId);
        object.motion.collision.can_path_through_units = entry.can_path_through_units;
        object.orders.last_command_source = entry.last_command_source;
        object.motion.locomotor.selected_locomotor_definition = None;
        object
            .motion.locomotor.cur_locomotor_name
            .clone_from(&entry.cur_locomotor_name);
        // Definition facts come from the receiving world; transferred
        // motion, arrival, and pose remain runtime state below.
        if let Some(binding) = selected_locomotor {
            // Guard/panic capsules restored their explicit wander width
            // first; keep it through this definition reconstruction.
            let saved_width = (object.unit_ai_runtime.panic().is_some()
                || object.unit_ai_runtime.guard_phase().is_some())
            .then_some(object.motion.locomotor.wander_width_factor);
            crate::game_logic::locomotor_bootstrap::apply_host_locomotor_template_facts(
                object, &binding,
            );
            if let Some(width) = saved_width {
                object.motion.locomotor.wander_width_factor = width;
            }
        }
        object.restore_saved_locomotor(entry.locomotor_upgrade, entry.cur_locomotor_set.clone());
        object.orders.is_panicking = entry.is_panicking;
        object.motion.locomotor.braking = entry.braking;
        object.motion.locomotor.max_lift = entry.max_lift;
        object.motion.locomotor.braking_factor = entry.braking_factor;
        object.motion.navigation.close_enough_dist = entry.close_enough_dist;
        object.motion.locomotor.donut_timer = entry.donut_timer;
        object.motion.locomotor.loco_preferred_height = entry.preferred_height;
        object.motion.locomotor.loco_preferred_height_damping = entry.preferred_height_damping;
        apply_loco_flags(object, entry.loco_flags);
        object.motion.locomotor.horizontal_stepped_frame = entry.horizontal_stepped_frame;
        object.motion.locomotor.maintain_pos = entry.maintain_pos.map(glam::Vec3::from_array);
        object.motion.locomotor.wander_angle_offset = entry.wander_angle_offset;
        object.motion.locomotor.wander_offset_increment = entry.wander_offset_increment;
        object.motion.locomotor.locomotor_surfaces = entry.valid_locomotor_surfaces;
        object.motion.locomotor.downhill_only = entry.downhill_only;
    }
}

/// Contact and aiming use squared speeds. Reject values that would overflow
/// those calculations before the receiving world releases any objects.
pub(super) fn validate_motion_range(saved: &ObjectSnapshot) -> SaveLoadResult<()> {
    let valid = saved.movement.velocity.length_squared().is_finite()
        && saved.lifecycle.runtime.loose.as_ref().is_none_or(|body| {
            body.velocity == saved.movement.velocity
        })
        && saved.lifecycle.behaviors.crash_skid.as_ref().is_none_or(|skid| skid.valid());
    if !valid {
        return Err(SaveLoadError::Corrupted(format!(
            "invalid world motion for object {}", saved.id.0
        )));
    }
    Ok(())
}

fn pack_loco_flags(object: &Object) -> u16 {
    let mut flags = 0;
    let mut set = |bit: u32, on: bool| {
        if on {
            flags |= 1 << bit;
        }
    };
    // C++ LocoFlag order (Locomotor.h:397-408).
    set(0, object.motion.locomotor.is_braking);
    set(1, object.motion.navigation.allow_invalid_position);
    set(2, object.motion.locomotor.maintain_pos_valid);
    set(3, object.motion.locomotor.precise_z_pos);
    set(4, object.motion.locomotor.no_slow_down_as_approaching_dest);
    set(5, object.motion.surface.over_water);
    set(6, object.motion.locomotor.ultra_accurate);
    set(7, object.motion.locomotor.moving_backwards);
    set(8, object.motion.locomotor.doing_three_point_turn);
    set(9, object.motion.locomotor.is_climbing);
    set(10, object.motion.navigation.close_enough_dist_3d);
    set(11, object.motion.locomotor.wander_offset_increasing);
    flags
}

fn apply_loco_flags(object: &mut Object, flags: u16) {
    let on = |bit: u32| flags & (1 << bit) != 0;
    object.motion.locomotor.is_braking = on(0);
    object.motion.navigation.allow_invalid_position = on(1);
    object.motion.locomotor.maintain_pos_valid = on(2);
    object.motion.locomotor.precise_z_pos = on(3);
    object.motion.locomotor.no_slow_down_as_approaching_dest = on(4);
    object.motion.surface.over_water = on(5);
    object.motion.locomotor.ultra_accurate = on(6);
    object.motion.locomotor.moving_backwards = on(7);
    object.motion.locomotor.doing_three_point_turn = on(8);
    object.motion.locomotor.is_climbing = on(9);
    object.motion.navigation.close_enough_dist_3d = on(10);
    object.motion.locomotor.wander_offset_increasing = on(11);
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
