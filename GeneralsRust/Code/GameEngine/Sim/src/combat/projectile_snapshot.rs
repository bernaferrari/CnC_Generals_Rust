//! Bit-exact save representation of a simulation flight. The arena, flight rules
//! and path state are converted by field, independently of their Rust layout.
use super::missile_motion::{MissileMotion, MissileMotionSnapshot};
use super::projectile::{Projectile, ProjectileStreamBinding};
use super::projectile_arena::LiveProjectileArenaSnapshot;
use super::projectile_flight::{
    DumbProjectileFlight, MissileFlight, MissilePhase, ProjectileFlight, ProjectileFlightState,
};
use super::projectile_lifecycle::ProjectileLifecycle;
use crate::damage::{CombatDamage, DeathOutcome};
use crate::kind_of::KindOf;
use crate::object::{GeometryShape, GeometryType, ObjectStatusTypes, VeterancyLevel};
use generals_game_domain::{ObjectId, Team};
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveProjectileArenaRecordSnapshot {
    pub next_projectile_id: ObjectId,
    pub projectiles: Vec<ProjectileSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectileSnapshot {
    pub id: ObjectId,
    pub position_bits: [u32; 3],
    pub velocity_bits: [u32; 3],
    pub target_position_bits: [u32; 3],
    pub damage_bits: u32,
    pub damage_type: CombatDamage,
    pub shooter_id: ObjectId,
    pub target_id: Option<ObjectId>,
    pub speed_bits: u32,
    pub lifetime_bits: u32,
    pub projectile_lifecycle: Option<ProjectileLifecycle>,
    pub missile_kill_self_started_frame: Option<u32>,
    pub max_lifetime_bits: u32,
    pub is_homing: bool,
    pub explosion_radius_bits: u32,
    pub death_type: DeathOutcome,
    pub projectile_object_name: String,
    pub detonation_fx_name: String,
    pub detonation_ocl_name: String,
    pub exhaust_name: String,
    pub source_team: Team,
    pub source_owner_player_id: Option<u32>,
    pub source_team_instance_name: String,
    pub source_veterancy: VeterancyLevel,
    pub secondary_damage_bits: u32,
    pub secondary_damage_radius_bits: u32,
    pub shock_wave_amount_bits: u32,
    pub shock_wave_radius_bits: u32,
    pub shock_wave_taper_off_bits: u32,
    pub radius_damage_affects: u32,
    pub radius_damage_angle_bits: u32,
    pub damage_at_self: bool,
    pub projectile_collides: u32,
    pub historic_weapon_key: String,
    pub historic_bonus_time_frames: u32,
    pub historic_bonus_count: i32,
    pub historic_bonus_radius_bits: u32,
    pub historic_bonus_weapon: String,
    pub die_on_detonate: bool,
    pub flight: Option<ProjectileFlightSnapshot>,
    pub flight_runtime: ProjectileFlightStateSnapshot,
    pub frames_till_decoyed: u32,
    pub no_damage: bool,
    pub cm_reported: bool,
    pub is_small_missile: bool,
    pub leftover_exhaust_id: u32,
    pub launcher_bonus_mask: u64,
    pub projectile_bonus_mask: u64,
    pub projectile_upgrades_initialized: bool,
    pub computed_bonus_mask: Option<u64>,
    pub collision_geometry: Option<ProjectileGeometrySnapshot>,
    pub source_projectile_team_id: Option<u32>,
    pub damage_status: Option<u32>,
    pub stream_binding: Option<ProjectileStreamBinding>,
    pub missile_motion: Option<MissileMotionSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectileFlightSnapshot {
    Dumb(DumbProjectileFlightSnapshot),
    Missile(MissileFlightSnapshot),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DumbProjectileFlightSnapshot {
    pub first_height_bits: u32,
    pub second_height_bits: u32,
    pub first_percent_indent_bits: u32,
    pub second_percent_indent_bits: u32,
    pub orient_to_flight_path: bool,
    pub tumble_randomly: bool,
    pub flight_path_adjust_per_frame_bits: u32,
    pub garrison_hit_kill_count: i32,
    pub garrison_required: Vec<KindOf>,
    pub garrison_forbidden: Vec<KindOf>,
    pub garrison_hit_kill_fx: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissileFlightSnapshot {
    pub ignition_delay_frames: u32,
    pub lock_distance_bits: u32,
    pub garrison_hit_kill_count: i32,
    pub garrison_required: Vec<KindOf>,
    pub garrison_forbidden: Vec<KindOf>,
    pub garrison_hit_kill_fx: String,
    pub ignition_fx: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectileFlightStateSnapshot {
    pub path_bits: Vec<[u32; 3]>,
    pub step: usize,
    pub path_start_bits: [u32; 3],
    pub path_end_bits: [u32; 3],
    pub path_speed_per_frame_bits: u32,
    pub path_segments: usize,
    pub layer: u8,
    pub missile_armed: bool,
    pub missile_phase: MissilePhase,
    pub original_target_pos_bits: [u32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectileGeometrySnapshot {
    pub geom_type: GeometryType,
    pub is_small: bool,
    pub height_bits: u32,
    pub major_radius_bits: u32,
    pub minor_radius_bits: u32,
    pub authored: bool,
}

impl LiveProjectileArenaRecordSnapshot {
    /// DumbProjectileBehavior::xfer keeps the path parameters. The receiving
    /// module regenerates the points and starts with fresh launcher bonuses.
    pub fn capture_world(mut arena: LiveProjectileArenaSnapshot) -> Self {
        for shot in arena
            .projectiles
            .iter_mut()
            .filter(|shot| shot.is_dumb_flight())
        {
            shot.flight_runtime.path.clear();
            shot.flight_runtime.step = 0;
            shot.launcher_bonus_mask = 0;
            shot.computed_bonus_mask = None;
        }
        arena.into()
    }

    pub fn validate_world(&self) -> Result<(), &'static str> {
        for shot in &self.projectiles {
            if !f32::from_bits(shot.radius_damage_angle_bits).is_finite() {
                return Err("invalid flight radius damage angle");
            }
            if shot
                .damage_status
                .is_some_and(|status| ObjectStatusTypes::from_u32(status) as u32 != status)
            {
                return Err("invalid flight damage status");
            }
            if matches!(shot.flight, Some(ProjectileFlightSnapshot::Dumb(_)))
                && (!shot.flight_runtime.path_bits.is_empty()
                    || shot.flight_runtime.step != 0
                    || shot.launcher_bonus_mask != 0
                    || shot.computed_bonus_mask.is_some())
            {
                return Err("DumbProjectile records must rebuild generated flight state");
            }
        }
        Ok(())
    }
}

impl From<LiveProjectileArenaSnapshot> for LiveProjectileArenaRecordSnapshot {
    fn from(value: LiveProjectileArenaSnapshot) -> Self {
        Self {
            next_projectile_id: value.next_projectile_id,
            projectiles: value.projectiles.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<LiveProjectileArenaRecordSnapshot> for LiveProjectileArenaSnapshot {
    fn from(value: LiveProjectileArenaRecordSnapshot) -> Self {
        Self {
            next_projectile_id: value.next_projectile_id,
            projectiles: value.projectiles.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<Projectile> for ProjectileSnapshot {
    fn from(value: Projectile) -> Self {
        Self {
            id: value.id,
            position_bits: value.position.to_array().map(f32::to_bits),
            velocity_bits: value.velocity.to_array().map(f32::to_bits),
            target_position_bits: value.target_position.to_array().map(f32::to_bits),
            damage_bits: value.damage.to_bits(),
            damage_type: value.damage_type,
            shooter_id: value.shooter_id,
            target_id: value.target_id,
            speed_bits: value.speed.to_bits(),
            lifetime_bits: value.lifetime.to_bits(),
            projectile_lifecycle: value.projectile_lifecycle,
            missile_kill_self_started_frame: value.missile_kill_self_started_frame,
            max_lifetime_bits: value.max_lifetime.to_bits(),
            is_homing: value.is_homing,
            explosion_radius_bits: value.explosion_radius.to_bits(),
            death_type: value.death_type,
            projectile_object_name: value.projectile_object_name,
            detonation_fx_name: value.detonation_fx_name,
            detonation_ocl_name: value.detonation_ocl_name,
            exhaust_name: value.exhaust_name,
            source_team: value.source_team,
            source_owner_player_id: value.source_owner_player_id,
            source_team_instance_name: value.source_team_instance_name,
            source_veterancy: value.source_veterancy,
            secondary_damage_bits: value.secondary_damage.to_bits(),
            secondary_damage_radius_bits: value.secondary_damage_radius.to_bits(),
            shock_wave_amount_bits: value.shock_wave_amount.to_bits(),
            shock_wave_radius_bits: value.shock_wave_radius.to_bits(),
            shock_wave_taper_off_bits: value.shock_wave_taper_off.to_bits(),
            radius_damage_affects: value.radius_damage_affects,
            radius_damage_angle_bits: value.radius_damage_angle.to_bits(),
            damage_at_self: value.damage_at_self,
            projectile_collides: value.projectile_collides,
            historic_weapon_key: value.historic_weapon_key,
            historic_bonus_time_frames: value.historic_bonus_time_frames,
            historic_bonus_count: value.historic_bonus_count,
            historic_bonus_radius_bits: value.historic_bonus_radius.to_bits(),
            historic_bonus_weapon: value.historic_bonus_weapon,
            die_on_detonate: value.die_on_detonate,
            flight: value.flight.map(Into::into),
            flight_runtime: value.flight_runtime.into(),
            frames_till_decoyed: value.frames_till_decoyed,
            no_damage: value.no_damage,
            cm_reported: value.cm_reported,
            is_small_missile: value.is_small_missile,
            leftover_exhaust_id: value.leftover_exhaust_id,
            launcher_bonus_mask: value.launcher_bonus_mask,
            projectile_bonus_mask: value.projectile_bonus_mask,
            projectile_upgrades_initialized: value.projectile_upgrades_initialized,
            computed_bonus_mask: value.computed_bonus_mask,
            collision_geometry: value.collision_geometry.map(|geometry| {
                ProjectileGeometrySnapshot {
                    geom_type: geometry.geom_type,
                    is_small: geometry.is_small,
                    height_bits: geometry.height.to_bits(),
                    major_radius_bits: geometry.major_radius.to_bits(),
                    minor_radius_bits: geometry.minor_radius.to_bits(),
                    authored: geometry.authored,
                }
            }),
            source_projectile_team_id: value.source_projectile_team_id,
            damage_status: value.damage_status_type.map(|status| status as u32),
            stream_binding: value.stream_binding,
            missile_motion: value
                .missile_motion
                .as_ref()
                .map(MissileMotionSnapshot::from),
        }
    }
}

impl From<ProjectileSnapshot> for Projectile {
    fn from(value: ProjectileSnapshot) -> Self {
        let position = Vec3::from_array(value.position_bits.map(f32::from_bits));
        Self {
            id: value.id,
            position,
            previous_position: Some(position),
            velocity: Vec3::from_array(value.velocity_bits.map(f32::from_bits)),
            target_position: Vec3::from_array(value.target_position_bits.map(f32::from_bits)),
            damage: f32::from_bits(value.damage_bits),
            damage_type: value.damage_type,
            shooter_id: value.shooter_id,
            target_id: value.target_id,
            speed: f32::from_bits(value.speed_bits),
            lifetime: f32::from_bits(value.lifetime_bits),
            projectile_lifecycle: value.projectile_lifecycle,
            missile_kill_self_started_frame: value.missile_kill_self_started_frame,
            max_lifetime: f32::from_bits(value.max_lifetime_bits),
            is_homing: value.is_homing,
            explosion_radius: f32::from_bits(value.explosion_radius_bits),
            death_type: value.death_type,
            projectile_object_name: value.projectile_object_name,
            detonation_fx_name: value.detonation_fx_name,
            detonation_ocl_name: value.detonation_ocl_name,
            exhaust_name: value.exhaust_name,
            source_team: value.source_team,
            source_owner_player_id: value.source_owner_player_id,
            source_team_instance_name: value.source_team_instance_name,
            source_veterancy: value.source_veterancy,
            secondary_damage: f32::from_bits(value.secondary_damage_bits),
            secondary_damage_radius: f32::from_bits(value.secondary_damage_radius_bits),
            shock_wave_amount: f32::from_bits(value.shock_wave_amount_bits),
            shock_wave_radius: f32::from_bits(value.shock_wave_radius_bits),
            shock_wave_taper_off: f32::from_bits(value.shock_wave_taper_off_bits),
            radius_damage_affects: value.radius_damage_affects,
            radius_damage_angle: f32::from_bits(value.radius_damage_angle_bits),
            damage_at_self: value.damage_at_self,
            projectile_collides: value.projectile_collides,
            historic_weapon_key: value.historic_weapon_key,
            historic_bonus_time_frames: value.historic_bonus_time_frames,
            historic_bonus_count: value.historic_bonus_count,
            historic_bonus_radius: f32::from_bits(value.historic_bonus_radius_bits),
            historic_bonus_weapon: value.historic_bonus_weapon,
            die_on_detonate: value.die_on_detonate,
            flight: value.flight.map(Into::into),
            flight_runtime: value.flight_runtime.into(),
            frames_till_decoyed: value.frames_till_decoyed,
            no_damage: value.no_damage,
            cm_reported: value.cm_reported,
            is_small_missile: value.is_small_missile,
            leftover_exhaust_id: value.leftover_exhaust_id,
            launcher_bonus_mask: value.launcher_bonus_mask,
            projectile_bonus_mask: value.projectile_bonus_mask,
            projectile_upgrades_initialized: value.projectile_upgrades_initialized,
            computed_bonus_mask: value.computed_bonus_mask,
            collision_geometry: value.collision_geometry.map(|geometry| GeometryShape {
                geom_type: geometry.geom_type,
                is_small: geometry.is_small,
                height: f32::from_bits(geometry.height_bits),
                major_radius: f32::from_bits(geometry.major_radius_bits),
                minor_radius: f32::from_bits(geometry.minor_radius_bits),
                authored: geometry.authored,
            }),
            source_projectile_team_id: value.source_projectile_team_id,
            damage_status_type: value.damage_status.map(ObjectStatusTypes::from_u32),
            stream_binding: value.stream_binding,
            missile_motion: value.missile_motion.map(MissileMotion::from),
            projectile_actor_birth: None,
        }
    }
}

impl From<DumbProjectileFlight> for DumbProjectileFlightSnapshot {
    fn from(value: DumbProjectileFlight) -> Self {
        Self {
            first_height_bits: value.first_height.to_bits(),
            second_height_bits: value.second_height.to_bits(),
            first_percent_indent_bits: value.first_percent_indent.to_bits(),
            second_percent_indent_bits: value.second_percent_indent.to_bits(),
            orient_to_flight_path: value.orient_to_flight_path,
            tumble_randomly: value.tumble_randomly,
            flight_path_adjust_per_frame_bits: value.flight_path_adjust_per_frame.to_bits(),
            garrison_hit_kill_count: value.garrison_hit_kill_count,
            garrison_required: value.garrison_required,
            garrison_forbidden: value.garrison_forbidden,
            garrison_hit_kill_fx: value.garrison_hit_kill_fx,
        }
    }
}

impl From<DumbProjectileFlightSnapshot> for DumbProjectileFlight {
    fn from(value: DumbProjectileFlightSnapshot) -> Self {
        Self {
            first_height: f32::from_bits(value.first_height_bits),
            second_height: f32::from_bits(value.second_height_bits),
            first_percent_indent: f32::from_bits(value.first_percent_indent_bits),
            second_percent_indent: f32::from_bits(value.second_percent_indent_bits),
            orient_to_flight_path: value.orient_to_flight_path,
            tumble_randomly: value.tumble_randomly,
            flight_path_adjust_per_frame: f32::from_bits(value.flight_path_adjust_per_frame_bits),
            garrison_hit_kill_count: value.garrison_hit_kill_count,
            garrison_required: value.garrison_required,
            garrison_forbidden: value.garrison_forbidden,
            garrison_hit_kill_fx: value.garrison_hit_kill_fx,
        }
    }
}

impl From<MissileFlight> for MissileFlightSnapshot {
    fn from(value: MissileFlight) -> Self {
        Self {
            ignition_delay_frames: value.ignition_delay_frames,
            lock_distance_bits: value.lock_distance.to_bits(),
            garrison_hit_kill_count: value.garrison_hit_kill_count,
            garrison_required: value.garrison_required,
            garrison_forbidden: value.garrison_forbidden,
            garrison_hit_kill_fx: value.garrison_hit_kill_fx,
            ignition_fx: value.ignition_fx,
        }
    }
}

impl From<MissileFlightSnapshot> for MissileFlight {
    fn from(value: MissileFlightSnapshot) -> Self {
        Self {
            ignition_delay_frames: value.ignition_delay_frames,
            lock_distance: f32::from_bits(value.lock_distance_bits),
            garrison_hit_kill_count: value.garrison_hit_kill_count,
            garrison_required: value.garrison_required,
            garrison_forbidden: value.garrison_forbidden,
            garrison_hit_kill_fx: value.garrison_hit_kill_fx,
            ignition_fx: value.ignition_fx,
        }
    }
}

impl From<ProjectileFlightState> for ProjectileFlightStateSnapshot {
    fn from(value: ProjectileFlightState) -> Self {
        Self {
            path_bits: value
                .path
                .into_iter()
                .map(|point| point.to_array().map(f32::to_bits))
                .collect(),
            step: value.step,
            path_start_bits: value.path_start.to_array().map(f32::to_bits),
            path_end_bits: value.path_end.to_array().map(f32::to_bits),
            path_speed_per_frame_bits: value.path_speed_per_frame.to_bits(),
            path_segments: value.path_segments,
            layer: value.layer,
            missile_armed: value.missile_armed,
            missile_phase: value.missile_phase,
            original_target_pos_bits: value.original_target_pos.to_array().map(f32::to_bits),
        }
    }
}

impl From<ProjectileFlightStateSnapshot> for ProjectileFlightState {
    fn from(value: ProjectileFlightStateSnapshot) -> Self {
        Self {
            path: value
                .path_bits
                .into_iter()
                .map(|point| Vec3::from_array(point.map(f32::from_bits)))
                .collect(),
            step: value.step,
            path_start: Vec3::from_array(value.path_start_bits.map(f32::from_bits)),
            path_end: Vec3::from_array(value.path_end_bits.map(f32::from_bits)),
            path_speed_per_frame: f32::from_bits(value.path_speed_per_frame_bits),
            path_segments: value.path_segments,
            layer: value.layer,
            missile_armed: value.missile_armed,
            missile_phase: value.missile_phase,
            original_target_pos: Vec3::from_array(
                value.original_target_pos_bits.map(f32::from_bits),
            ),
        }
    }
}

impl From<ProjectileFlightSnapshot> for ProjectileFlight {
    fn from(value: ProjectileFlightSnapshot) -> Self {
        match value {
            ProjectileFlightSnapshot::Missile(flight) => Self::Missile(flight.into()),
            ProjectileFlightSnapshot::Dumb(flight) => Self::Dumb(flight.into()),
        }
    }
}

impl From<ProjectileFlight> for ProjectileFlightSnapshot {
    fn from(value: ProjectileFlight) -> Self {
        match value {
            ProjectileFlight::Missile(flight) => Self::Missile(flight.into()),
            ProjectileFlight::Dumb(flight) => Self::Dumb(flight.into()),
        }
    }
}
