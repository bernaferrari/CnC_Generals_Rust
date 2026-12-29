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

#[derive(Debug, Clone, Default)]
pub struct ObjectRuntimeSnapshot {
    pub(super) body: ObjectBodySnapshot,
    script_targetable: bool,
    masked: bool,
    structure_topple: Option<Box<StructureToppleSnapshot>>,
    /// A wreck or piece under rigid physics.
    loose: Option<Box<generals_sim::body::loose::Loose>>,
    open_contain_rally: Option<glam::Vec3>,
    passengers_allowed_to_fire: bool,
    aiming_weapon: bool,
    firing_weapon: bool,
    target_position: Option<glam::Vec3>,
    nationalism: bool,
    fanaticism: bool,
    selectable: bool,
    modules: ModuleSnapshot,
    controls: ControlSnapshot,
    firing: FiringSnapshot,
    turret: TurretSnapshot,
    combat: CombatSnapshot,
    navigation: NavigationSnapshot,
    locomotor: LocomotorSnapshot,
}

// Each component occupies one uninterrupted run of the original flat archive.
// Define the component fields and their wire order together. Named saves must
// keep their original keys, so simply nesting the derived records would break them.
macro_rules! runtime_components {
    ($($part:ident: $ty:ident { $($(#[$attr:meta])* $key:ident: $field:ty,)+ })+) => {
        $(
            #[derive(Debug, Clone, Default)]
            struct $ty {
                $($(#[$attr])* $key: $field,)+
            }
        )+
        generals_sim::flat_snapshot! {
            ObjectRuntimeSnapshot, "ObjectRuntimeSnapshot", {
                body: ObjectBodySnapshot => body,
                script_targetable: bool => script_targetable,
                masked: bool => masked,
                structure_topple: Option<Box<StructureToppleSnapshot>> => structure_topple,
                #[serde(default)] loose: Option<Box<generals_sim::body::loose::Loose>> => loose,
                open_contain_rally: Option<glam::Vec3> => open_contain_rally,
                passengers_allowed_to_fire: bool => passengers_allowed_to_fire,
                aiming_weapon: bool => aiming_weapon,
                firing_weapon: bool => firing_weapon,
                target_position: Option<glam::Vec3> => target_position,
                nationalism: bool => nationalism,
                fanaticism: bool => fanaticism,
                selectable: bool => selectable,
                $($($key: $field => $part.$key,)+)+
            } |saved| Self {
                body: saved.body,
                script_targetable: saved.script_targetable,
                masked: saved.masked,
                structure_topple: saved.structure_topple,
                loose: saved.loose,
                open_contain_rally: saved.open_contain_rally,
                passengers_allowed_to_fire: saved.passengers_allowed_to_fire,
                aiming_weapon: saved.aiming_weapon,
                firing_weapon: saved.firing_weapon,
                target_position: saved.target_position,
                nationalism: saved.nationalism,
                fanaticism: saved.fanaticism,
                selectable: saved.selectable,
                $($part: $ty { $($key: saved.$key,)+ },)+
            }
        }
    };
}

runtime_components! {
    modules: ModuleSnapshot {
        pilot_find_vehicle: Option<crate::game_logic::PilotFindVehicleState>,
        cleanup_stream_flight: Option<Box<generals_sim::object::CleanupStreamFlight>>,
        neutron_missile_flight: Option<Box<generals_sim::combat::neutron_missile::NeutronMissileFlight>>,
        angry_mob_flight: Option<Box<generals_sim::angry_mob::AngryMobProjectileFlight>>,
        generated_minefield: Option<Box<generals_sim::object::GeneratedMinefield>>,
    }
    controls: ControlSnapshot {
        single_use_command_used: bool,
        ai_attitude: i8,
        custom_indicator_color: Option<u32>,
        vision_range: f32,
        shroud_clearing_range: f32,
        shroud_range: f32,
    }
    firing: FiringSnapshot {
        pre_attack_ready_at: f32,
        pre_attack_target: Option<ObjectId>,
        consecutive_shot_target: Option<ObjectId>,
        max_shots_to_fire: i32,
    }
    turret: TurretSnapshot {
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
        turret_target_id: Option<ObjectId>,
        turret_force_attacking: bool,
        turret_enabled: bool,
        turret_substate: u8,
        turret_rotating: bool,
    }
    combat: CombatSnapshot {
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
    }
    navigation: NavigationSnapshot {
        is_recruitable: bool,
        ignore_collisions_until_frame: u32,
        do_final_position: bool,
        final_position: glam::Vec3,
        ignored_obstacle_id: Option<ObjectId>,
        can_path_through_units: bool,
        last_command_source: u32,
    }
    locomotor: LocomotorSnapshot {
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
        maintain_pos: Option<glam::Vec3>,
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
}

impl TurretSnapshot {
    fn capture(object: &Object) -> Self {
        let turret = &object.turrets.turret_ai;
        Self {
            turret_angle_deg: turret.turret_angle_deg,
            turret_pitch_deg: turret.turret_pitch_deg,
            turret_idle_scan_next_frame: turret.turret_idle_scan_next_frame,
            turret_idle_scanning: turret.turret_idle_scanning,
            turret_idle_scan_desired_angle_deg: turret.turret_idle_scan_desired_angle_deg,
            turret_idle_scan_index: turret.turret_idle_scan_index,
            turret_holding: turret.turret_holding,
            turret_hold_until_frame: turret.turret_hold_until_frame,
            turret_idle_recentering: turret.turret_idle_recentering,
            turret_mood_target: turret.turret_mood_target,
            turret_target_id: turret.turret_target_id,
            turret_force_attacking: turret.turret_force_attacking,
            turret_enabled: turret.turret_enabled,
            turret_substate: turret.turret_substate.ordinal(),
            turret_rotating: turret.turret_rotating,
        }
    }

    // Restore only pose and AI clocks. Rates and rest angles belong to the receiving template.
    fn apply(&self, object: &mut Object) {
        let turret = &mut object.turrets.turret_ai;
        turret.turret_angle_deg = self.turret_angle_deg;
        turret.turret_pitch_deg = self.turret_pitch_deg;
        turret.turret_idle_scan_next_frame = self.turret_idle_scan_next_frame;
        turret.turret_idle_scanning = self.turret_idle_scanning;
        turret.turret_idle_scan_desired_angle_deg = self.turret_idle_scan_desired_angle_deg;
        turret.turret_idle_scan_index = self.turret_idle_scan_index;
        turret.turret_holding = self.turret_holding;
        turret.turret_hold_until_frame = self.turret_hold_until_frame;
        turret.turret_idle_recentering = self.turret_idle_recentering;
        turret.turret_mood_target = self.turret_mood_target;
        turret.turret_target_id = self.turret_target_id;
        turret.turret_force_attacking = self.turret_force_attacking;
        turret.turret_enabled = self.turret_enabled;
        turret.turret_substate = TurretSubState::from_ordinal(self.turret_substate);
        turret.turret_rotating = self.turret_rotating;
    }
}

impl LocomotorSnapshot {
    fn capture(object: &Object) -> Self {
        let loco = &object.motion.locomotor;
        Self {
            locomotor_upgrade: object.armament.upgrades.locomotor_upgrade,
            cur_locomotor_set: loco.cur_locomotor_set.clone(),
            is_panicking: object.orders.is_panicking,
            braking: loco.braking,
            max_lift: loco.max_lift,
            braking_factor: loco.braking_factor,
            close_enough_dist: object.motion.navigation.close_enough_dist,
            donut_timer: loco.donut_timer,
            preferred_height: loco.loco_preferred_height,
            preferred_height_damping: loco.loco_preferred_height_damping,
            loco_flags: pack_loco_flags(object),
            horizontal_stepped_frame: loco.horizontal_stepped_frame,
            maintain_pos: loco.maintain_pos,
            wander_angle_offset: loco.wander_angle_offset,
            wander_offset_increment: loco.wander_offset_increment,
            cur_locomotor_name: loco.cur_locomotor_name.clone(),
            valid_locomotor_surfaces: loco.locomotor_surfaces,
            downhill_only: loco.downhill_only,
        }
    }

    fn apply(
        &self,
        object: &mut Object,
        selected_locomotor: Option<generals_sim::object::locomotor_definition::LocomotorDefinition>,
    ) {
        object.motion.locomotor.selected_locomotor_definition = None;
        object
            .motion
            .locomotor
            .cur_locomotor_name
            .clone_from(&self.cur_locomotor_name);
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
        object.restore_saved_locomotor(self.locomotor_upgrade, self.cur_locomotor_set.clone());
        object.orders.is_panicking = self.is_panicking;
        let loco = &mut object.motion.locomotor;
        loco.braking = self.braking;
        loco.max_lift = self.max_lift;
        loco.braking_factor = self.braking_factor;
        object.motion.navigation.close_enough_dist = self.close_enough_dist;
        loco.donut_timer = self.donut_timer;
        loco.loco_preferred_height = self.preferred_height;
        loco.loco_preferred_height_damping = self.preferred_height_damping;
        apply_loco_flags(object, self.loco_flags);
        let loco = &mut object.motion.locomotor;
        loco.horizontal_stepped_frame = self.horizontal_stepped_frame;
        loco.maintain_pos = self.maintain_pos;
        loco.wander_angle_offset = self.wander_angle_offset;
        loco.wander_offset_increment = self.wander_offset_increment;
        loco.locomotor_surfaces = self.valid_locomotor_surfaces;
        loco.downhill_only = self.downhill_only;
    }
}

impl ObjectRuntimeSnapshot {
    pub(super) fn capture(game_logic: &GameLogic, object: &Object) -> SaveLoadResult<Self> {
        let id = object.id;
        let roster = game_logic.host_objects();
        let firing = &object.armament.firing;
        let bonuses = &object.armament.bonuses;
        let appearance = &object.display.appearance;
        let motion = &object.motion;
        let saved = Self {
            body: ObjectBodySnapshot::capture(object),
            script_targetable: object.core.script_targetable,
            masked: object.status.masked,
            structure_topple: object.display.collapse.structure_topple_data.as_ref().map(
                |runtime| {
                    Box::new(StructureToppleSnapshot {
                        matrix: object.get_transform_matrix().to_cols_array(),
                        runtime: (**runtime).clone(),
                    })
                },
            ),
            loose: motion.loose.clone(),
            open_contain_rally: object.transit.passengers.open_contain_rally_point,
            passengers_allowed_to_fire: object.transit.passengers.passengers_allowed_to_fire,
            aiming_weapon: object.status.weapon.aiming,
            firing_weapon: object.status.weapon.firing,
            target_position: object.targeting.target_location,
            nationalism: bonuses.nationalism,
            fanaticism: bonuses.fanaticism,
            selectable: object.core.selectable,
            modules: ModuleSnapshot {
                pilot_find_vehicle: roster.pilot_find_vehicle(id),
                cleanup_stream_flight: roster.cleanup_stream_flight(id).map(Box::new),
                neutron_missile_flight: roster.neutron_missile_flight(id).cloned().map(Box::new),
                angry_mob_flight: roster.angry_mob_flight(id).map(Box::new),
                generated_minefield: roster.generated_minefield(id).cloned().map(Box::new),
            },
            controls: ControlSnapshot {
                single_use_command_used: object.core.single_use_command_used,
                ai_attitude: object.orders.ai_attitude,
                custom_indicator_color: appearance.custom_indicator_color,
                vision_range: object.sensors.vision.vision_range,
                shroud_clearing_range: object.sensors.vision.shroud_clearing_range,
                shroud_range: object.sensors.vision.shroud_range,
            },
            firing: FiringSnapshot {
                pre_attack_ready_at: firing.pre_attack_ready_at,
                pre_attack_target: firing.pre_attack_target,
                consecutive_shot_target: firing.consecutive_shot_target,
                max_shots_to_fire: firing.max_shots_to_fire,
            },
            turret: TurretSnapshot::capture(object),
            combat: CombatSnapshot {
                weapon_bonus_solo: bonuses.solo,
                which_exit_path: object.transit.passengers.exit_path_cursor.saved(),
                cheer_timer: appearance.cheer_timer,
                special_cheering: object_has_special_cheering(object),
                weapon_scatter_targets: object
                    .armament
                    .firing
                    .weapon_instances
                    .each_ref()
                    .map(|state| state.scatter_targets().cloned()),
                weapon_bonus_horde: bonuses.horde,
                weapon_bonus_enthusiastic: bonuses.enthusiastic,
                weapon_bonus_subliminal: bonuses.subliminal,
                safe_occlusion_frame: appearance.safe_occlusion_frame,
                health_box_offset: appearance.health_box_offset,
                last_fire_frame: firing.last_fire_frame,
            },
            navigation: NavigationSnapshot {
                is_recruitable: object.orders.is_recruitable,
                ignore_collisions_until_frame: motion.collision.ignore_collisions_until_frame,
                do_final_position: motion.navigation.final_position.is_pending(),
                final_position: motion.navigation.final_position.target(),
                ignored_obstacle_id: motion.blocking.ignored_obstacle_id,
                can_path_through_units: motion.collision.can_path_through_units,
                last_command_source: object.orders.last_command_source,
            },
            locomotor: LocomotorSnapshot::capture(object),
        };
        saved.validate()?;
        Ok(saved)
    }

    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        let controls = &self.controls;
        let turret = &self.turret;
        let motion = &self.locomotor;
        let modules = &self.modules;
        let finite = [
            controls.vision_range,
            controls.shroud_clearing_range,
            controls.shroud_range,
            self.firing.pre_attack_ready_at,
            turret.turret_angle_deg,
            turret.turret_pitch_deg,
            turret.turret_idle_scan_desired_angle_deg,
            self.combat.cheer_timer,
            motion.braking,
            motion.max_lift,
            motion.braking_factor,
            motion.preferred_height,
            motion.preferred_height_damping,
            motion.wander_angle_offset,
            motion.wander_offset_increment,
        ]
        .into_iter()
        .all(f32::is_finite)
            && self
                .combat
                .health_box_offset
                .into_iter()
                .all(f32::is_finite)
            && self.navigation.final_position.is_finite()
            && motion.close_enough_dist.is_none_or(f32::is_finite)
            && motion.maintain_pos.is_none_or(|point| point.is_finite())
            && modules
                .neutron_missile_flight
                .as_ref()
                .is_none_or(|flight| flight.is_valid())
            && modules
                .cleanup_stream_flight
                .as_ref()
                .is_none_or(|flight| flight.is_valid())
            && modules
                .angry_mob_flight
                .as_ref()
                .is_none_or(|flight| flight.from.is_finite() && flight.aim.is_finite())
            && turret.turret_substate <= TurretSubState::Recenter.ordinal();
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
        if let Some(field) = &self.modules.generated_minefield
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

impl ModuleSnapshot {
    fn validate_owner(
        &self,
        id: ObjectId,
        object: &Object,
        receiving_pilot: bool,
    ) -> SaveLoadResult<()> {
        if self.pilot_find_vehicle.is_some() != receiving_pilot {
            return Err(SaveLoadError::Corrupted(format!(
                "saved object {} does not match the receiving PilotFindVehicleUpdate module",
                id.0
            )));
        }
        if self
            .neutron_missile_flight
            .as_ref()
            .is_some_and(|flight| !flight.matches_template(&object.identity.template_name))
        {
            return Err(SaveLoadError::Corrupted(format!(
                "saved object {} does not match its neutron missile template",
                id.0
            )));
        }
        if self.cleanup_stream_flight.is_some()
            && !object
                .identity
                .template_name
                .eq_ignore_ascii_case(crate::game_logic::host_cleanup_area::HOST_CLEANUP_PROJECTILE)
        {
            return Err(SaveLoadError::Corrupted(format!(
                "saved object {} does not match its cleanup projectile template",
                id.0
            )));
        }
        if self.angry_mob_flight.as_deref().is_some_and(|flight| {
            !object
                .identity
                .template_name
                .eq_ignore_ascii_case(flight.kind.projectile_name())
        }) {
            return Err(SaveLoadError::Corrupted(format!(
                "saved object {} does not match its Angry Mob projectile template",
                id.0
            )));
        }
        if self.generated_minefield.is_some() && !object.is_kind_of(KindOf::Structure) {
            return Err(SaveLoadError::Corrupted(format!(
                "saved object {} cannot own a generated minefield",
                id.0
            )));
        }
        Ok(())
    }
}

fn validate_receiving(
    game_logic: &GameLogic,
    id: ObjectId,
    saved: &ObjectSnapshot,
) -> SaveLoadResult<()> {
    if id != saved.id {
        return Err(SaveLoadError::Corrupted(
            "saved Object runtime owner identity mismatch".into(),
        ));
    }
    let record = &saved.lifecycle.runtime;
    let object = game_logic
        .host_object(id)
        .ok_or_else(|| SaveLoadError::Corrupted("saved Object runtime owner is absent".into()))?;
    let template = &object.thing().template;
    if record.structure_topple.is_some()
        && (!template.destruction.authored_structure_topple
            || template
                .destruction
                .structure_topple_definition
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
    record.modules.validate_owner(id, object, receiving_pilot)?;
    if game_logic
        .rules
        .combat_rules
        .locomotor_definitions
        .is_admitted()
        && let Some(name) = record.locomotor.cur_locomotor_name.as_deref()
        && game_logic.resolve_receiving_locomotor(name).is_none()
    {
        return Err(SaveLoadError::Corrupted(format!(
            "saved object {} references an unavailable receiving locomotor {name}",
            id.0
        )));
    }
    Ok(())
}

fn receiving_object(game_logic: &mut GameLogic, id: ObjectId) -> SaveLoadResult<&mut Object> {
    game_logic.objects.get_mut(&id).ok_or_else(|| {
        SaveLoadError::Corrupted(format!("missing runtime owner for object {}", id.0))
    })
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
    // Keep the original three passes in registration order, but resolve
    // each BTreeMap entry just once for all three.
    let records: Vec<_> = game_logic
        .host_objects()
        .registered_keys()
        .map(|id| {
            snapshot.objects.get(id).ok_or_else(|| {
                SaveLoadError::Corrupted(format!("missing runtime record for object {}", id.0))
            })
        })
        .collect::<SaveLoadResult<_>>()?;
    for record in &records {
        let saved = &record.lifecycle.runtime;
        let object = receiving_object(game_logic, record.id)?;
        object.active_body_ledger.next_damage_fx_time = saved.body.next_fx_time;
        object.active_body_ledger.last_damage_fx_done = saved.body.last_fx;
        object.targeting.target_location = saved.target_position;
        object.status.weapon.aiming = saved.aiming_weapon;
        object.status.weapon.firing = saved.firing_weapon;
        object.transit.passengers.passengers_allowed_to_fire = saved.passengers_allowed_to_fire;
        saved.body.apply(object);
        object.transit.passengers.open_contain_rally_point = saved.open_contain_rally;
    }
    for record in &records {
        let saved = &record.lifecycle.runtime;
        let object = receiving_object(game_logic, record.id)?;
        if let Some(topple) = &saved.structure_topple {
            object.restore_owned_structure_topple(
                topple.runtime.clone(),
                glam::Mat4::from_cols_array(&topple.matrix),
            );
        } else {
            object.display.collapse.structure_topple_data = None;
        }
        object.motion.loose.clone_from(&saved.loose);
    }
    for record in records {
        apply_clocks(game_logic, record.id, &record.lifecycle.runtime)?;
    }
    Ok(())
}

fn apply_clocks(
    game_logic: &mut GameLogic,
    id: ObjectId,
    entry: &ObjectRuntimeSnapshot,
) -> SaveLoadResult<()> {
    let selected_locomotor = entry
        .locomotor
        .cur_locomotor_name
        .as_deref()
        .and_then(|name| game_logic.resolve_receiving_locomotor(name));
    game_logic
        .objects
        .replace_cleanup_stream_flight(id, entry.modules.cleanup_stream_flight.as_deref().copied());
    game_logic.objects.replace_neutron_missile_flight(
        id,
        entry.modules.neutron_missile_flight.as_deref().cloned(),
    );
    game_logic
        .objects
        .replace_angry_mob_flight(id, entry.modules.angry_mob_flight.as_deref().copied());
    game_logic
        .objects
        .replace_generated_minefield(id, entry.modules.generated_minefield.as_deref().cloned());
    if let Some(saved) = entry.modules.pilot_find_vehicle {
        *game_logic
            .objects
            .pilot_find_vehicle_mut(id)
            .ok_or_else(|| {
                SaveLoadError::Corrupted(format!("missing pilot module for object {}", id.0))
            })? = saved;
    }
    let object = receiving_object(game_logic, id)?;
    object.core.script_targetable = entry.script_targetable;
    object.status.masked = entry.masked;
    object.armament.bonuses.nationalism = entry.nationalism;
    object.armament.bonuses.fanaticism = entry.fanaticism;
    object.core.selectable = entry.selectable;
    object.core.single_use_command_used = entry.controls.single_use_command_used;
    object.orders.ai_attitude = entry.controls.ai_attitude;
    object.display.appearance.custom_indicator_color = entry.controls.custom_indicator_color;
    object.sensors.vision.vision_range = entry.controls.vision_range;
    object.sensors.vision.shroud_clearing_range = entry.controls.shroud_clearing_range;
    object.sensors.vision.shroud_range = entry.controls.shroud_range;
    object.armament.firing.pre_attack_ready_at = entry.firing.pre_attack_ready_at;
    object.armament.firing.pre_attack_target = entry.firing.pre_attack_target;
    object.armament.firing.consecutive_shot_target = entry.firing.consecutive_shot_target;
    object.armament.firing.max_shots_to_fire = entry.firing.max_shots_to_fire;
    entry.turret.apply(object);
    object.armament.bonuses.solo = entry.combat.weapon_bonus_solo;
    object.armament.bonuses.is_receiving_difficulty_bonus = entry.combat.weapon_bonus_solo != 0;
    object.transit.passengers.exit_path_cursor =
        generals_sim::containment_exit::ExitPathCursor::from_saved(entry.combat.which_exit_path);
    object.display.appearance.cheer_timer = entry.combat.cheer_timer;
    set_object_special_cheering(object, entry.combat.special_cheering);
    for (state, targets) in object
        .armament
        .firing
        .weapon_instances
        .iter_mut()
        .zip(&entry.combat.weapon_scatter_targets)
    {
        state.restore_scatter_targets(targets.clone());
    }
    object.armament.bonuses.horde = entry.combat.weapon_bonus_horde;
    object.armament.bonuses.enthusiastic = entry.combat.weapon_bonus_enthusiastic;
    object.armament.bonuses.subliminal = entry.combat.weapon_bonus_subliminal;
    object.display.appearance.safe_occlusion_frame = entry.combat.safe_occlusion_frame;
    object.display.appearance.health_box_offset = entry.combat.health_box_offset;
    object.armament.firing.last_fire_frame = entry.combat.last_fire_frame;
    object.orders.is_recruitable = entry.navigation.is_recruitable;
    object.motion.collision.ignore_collisions_until_frame =
        entry.navigation.ignore_collisions_until_frame;
    object.motion.navigation.final_position = FinalPosition::new(
        entry.navigation.final_position,
        entry.navigation.do_final_position,
    );
    object.motion.blocking.ignored_obstacle_id = entry.navigation.ignored_obstacle_id;
    object.motion.collision.can_path_through_units = entry.navigation.can_path_through_units;
    object.orders.last_command_source = entry.navigation.last_command_source;
    entry.locomotor.apply(object, selected_locomotor);
    Ok(())
}

/// Contact and aiming use squared speeds. Reject values that would overflow
/// those calculations before the receiving world releases any objects.
pub(super) fn validate_motion_range(saved: &ObjectSnapshot) -> SaveLoadResult<()> {
    let valid = saved.movement.velocity.length_squared().is_finite()
        && saved
            .lifecycle
            .runtime
            .loose
            .as_ref()
            .is_none_or(|body| body.velocity == saved.movement.velocity)
        && saved
            .lifecycle
            .behaviors
            .crash_skid
            .as_ref()
            .is_none_or(|skid| skid.valid());
    if !valid {
        return Err(SaveLoadError::Corrupted(format!(
            "invalid world motion for object {}",
            saved.id.0
        )));
    }
    Ok(())
}

// Locomotor.h:397-408. One table fixes the bit order in both directions.
macro_rules! locomotor_flags {
    ($($bit:literal => $part:ident.$flag:ident,)+) => {
        fn pack_loco_flags(object: &Object) -> u16 {
            $((u16::from(object.motion.$part.$flag) << $bit))|+
        }

        fn apply_loco_flags(object: &mut Object, flags: u16) {
            $(object.motion.$part.$flag = flags & (1 << $bit) != 0;)+
        }
    };
}

locomotor_flags! {
    0 => locomotor.is_braking,
    1 => navigation.allow_invalid_position,
    2 => locomotor.maintain_pos_valid,
    3 => locomotor.precise_z_pos,
    4 => locomotor.no_slow_down_as_approaching_dest,
    5 => surface.over_water,
    6 => locomotor.ultra_accurate,
    7 => locomotor.moving_backwards,
    8 => locomotor.doing_three_point_turn,
    9 => locomotor.is_climbing,
    10 => navigation.close_enough_dist_3d,
    11 => locomotor.wander_offset_increasing,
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
