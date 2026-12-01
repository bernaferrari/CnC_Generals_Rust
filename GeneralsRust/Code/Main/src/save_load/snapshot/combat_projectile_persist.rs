//! Receiving live projectile arena continuation. The frame sits immediately
//! after the structural lifecycle prefix, never inside a positional save record.
use super::lifecycle_records::LifecycleRecordPayload;
use crate::game_logic::GameLogic;
use crate::game_logic::combat::{
    LiveProjectileArenaSnapshot, MissileMotion, ProjectileStreamBinding, ValidatedLiveProjectileArena,
};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::combat::projectile_flight::MissilePhase;
use generals_sim::combat::projectile_lifecycle::ProjectileLifecycle;
use generals_sim::damage::{CombatDamage, DeathOutcome};
use generals_sim::kind_of::KindOf;
use generals_sim::object::{GeometryType, VeterancyLevel};
use generals_game_domain::Team;
use serde::{Deserialize, Serialize};

const TAG: &[u8; 4] = b"CPRJ";
// Version 10 records the parent MoveTo arrival state of live missiles.
const VERSION: u32 = 10;

/// The nested arena includes each flight's captured and live bonus conditions.
/// Stream and Team bindings, geometry, and missile motion are kept in the outer frame.

#[derive(Serialize, Deserialize)]
struct ArenaWithStreamsV3 {
    arena: Vec<u8>,
    bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
    projectile_team_ids: Vec<(crate::game_logic::ObjectId, u32)>,
}

#[derive(Serialize, Deserialize)]
struct ArenaWithGeometry {
    arena: Vec<u8>,
    bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
    projectile_team_ids: Vec<(crate::game_logic::ObjectId, u32)>,
    geometries: Vec<(crate::game_logic::ObjectId, crate::game_logic::HostGeometryInfo)>,
}

#[derive(Serialize, Deserialize)]
struct ArenaWithMotion {
    arena: Vec<u8>,
    bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
    projectile_team_ids: Vec<(crate::game_logic::ObjectId, u32)>,
    geometries: Vec<(crate::game_logic::ObjectId, crate::game_logic::HostGeometryInfo)>,
    // An entry for every flight distinguishes missing state from an absent motion.
    // JSON encodes only flight metadata; the world snapshot owns the Object.
    motions: Vec<(crate::game_logic::ObjectId, Option<Vec<u8>>)>,
}

#[derive(Serialize, Deserialize)]
struct ArenaWithActorIdentity {
    motion: ArenaWithMotion,
    // Captured from the birth-validated factory Object, not the presentation
    // projectile name or a receiving-world actor with the same numeric ID.
    actor_templates: Vec<(crate::game_logic::ObjectId, String)>,
}


/// Schema-98 typed combat projectile continuation. The nested arena is fully
/// semantic: positions, velocities, warhead amounts, flight paths, geometry,
/// and missile motion retain exact IEEE bits rather than opaque bincode or
/// JSON byte strings. Outer `Option` fields preserve which legacy versions
/// physically contained geometry/motion/actor-identity tables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatProjectileRecordSnapshot {
    pub arena: LiveProjectileArenaRecordSnapshot,
    pub bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
    pub projectile_team_ids: Vec<(crate::game_logic::ObjectId, u32)>,
    pub geometries: Option<Vec<(crate::game_logic::ObjectId, GeometryShapeSnapshot)>>,
    pub motions: Option<Vec<(crate::game_logic::ObjectId, Option<MissileMotionSnapshot>)>>,
    pub actor_templates: Option<Vec<(crate::game_logic::ObjectId, String)>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveProjectileArenaRecordSnapshot {
    pub next_projectile_id: crate::game_logic::ObjectId,
    pub projectiles: Vec<ProjectileSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectileSnapshot {
    pub id: crate::game_logic::ObjectId,
    pub position_bits: [u32; 3],
    pub velocity_bits: [u32; 3],
    pub target_position_bits: [u32; 3],
    pub damage_bits: u32,
    pub damage_type: CombatDamage,
    pub shooter_id: crate::game_logic::ObjectId,
    pub target_id: Option<crate::game_logic::ObjectId>,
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
pub struct GeometryShapeSnapshot {
    pub geom_type: GeometryType,
    pub is_small: bool,
    pub height_bits: u32,
    pub major_radius_bits: u32,
    pub minor_radius_bits: u32,
    pub authored: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissileMotionSnapshot {
    pub gravity_bits: u32,
    pub no_turn_distance_bits: u32,
    pub previous_position_bits: [u32; 3],
    pub dive_distance_bits: u32,
    pub attack_turn_enabled: bool,
    pub physics_initialized: bool,
    pub last_controls: Option<(bool, bool, bool, bool)>,
    pub idle_position_bits: Option<[u32; 3]>,
}

// Wire mirrors have the same field order and binary scalar widths as the
// serialized live types. This makes legacy re-encoding exact while keeping
// the durable typed representation Eq-comparable and bit-preserving.
#[derive(Serialize, Deserialize)]
struct LiveProjectileArenaWire {
    next_projectile_id: crate::game_logic::ObjectId,
    projectiles: Vec<ProjectileWire>,
}

#[derive(Serialize, Deserialize)]
struct ProjectileWire {
    id: crate::game_logic::ObjectId,
    position: [u32; 3],
    velocity: [u32; 3],
    target_position: [u32; 3],
    damage: u32,
    damage_type: CombatDamage,
    shooter_id: crate::game_logic::ObjectId,
    target_id: Option<crate::game_logic::ObjectId>,
    speed: u32,
    lifetime: u32,
    projectile_lifecycle: Option<ProjectileLifecycle>,
    missile_kill_self_started_frame: Option<u32>,
    max_lifetime: u32,
    is_homing: bool,
    explosion_radius: u32,
    death_type: DeathOutcome,
    projectile_object_name: String,
    detonation_fx_name: String,
    detonation_ocl_name: String,
    exhaust_name: String,
    source_team: Team,
    source_owner_player_id: Option<u32>,
    source_team_instance_name: String,
    source_veterancy: VeterancyLevel,
    secondary_damage: u32,
    secondary_damage_radius: u32,
    shock_wave_amount: u32,
    shock_wave_radius: u32,
    shock_wave_taper_off: u32,
    radius_damage_affects: u32,
    projectile_collides: u32,
    historic_weapon_key: String,
    historic_bonus_time_frames: u32,
    historic_bonus_count: i32,
    historic_bonus_radius: u32,
    historic_bonus_weapon: String,
    die_on_detonate: bool,
    flight: Option<ProjectileFlightWire>,
    flight_runtime: ProjectileFlightStateWire,
    frames_till_decoyed: u32,
    no_damage: bool,
    cm_reported: bool,
    is_small_missile: bool,
    leftover_exhaust_id: u32,
    launcher_bonus_mask: u64,
    projectile_bonus_mask: u64,
    projectile_upgrades_initialized: bool,
    computed_bonus_mask: Option<u64>,
}

#[derive(Serialize, Deserialize)]
enum ProjectileFlightWire {
    Dumb(DumbProjectileFlightWire),
    Missile(MissileFlightWire),
}

#[derive(Serialize, Deserialize)]
struct DumbProjectileFlightWire {
    first_height: u32,
    second_height: u32,
    first_percent_indent: u32,
    second_percent_indent: u32,
    orient_to_flight_path: bool,
    tumble_randomly: bool,
    flight_path_adjust_per_frame: u32,
    garrison_hit_kill_count: i32,
    garrison_required: Vec<KindOf>,
    garrison_forbidden: Vec<KindOf>,
    garrison_hit_kill_fx: String,
}

#[derive(Serialize, Deserialize)]
struct MissileFlightWire {
    ignition_delay_frames: u32,
    lock_distance: u32,
    garrison_hit_kill_count: i32,
    garrison_required: Vec<KindOf>,
    garrison_forbidden: Vec<KindOf>,
    garrison_hit_kill_fx: String,
    ignition_fx: String,
}

#[derive(Serialize, Deserialize)]
struct ProjectileFlightStateWire {
    path: Vec<[u32; 3]>,
    step: usize,
    path_start: [u32; 3],
    path_end: [u32; 3],
    path_speed_per_frame: u32,
    path_segments: usize,
    layer: u8,
    missile_armed: bool,
    missile_phase: MissilePhase,
    original_target_pos: [u32; 3],
}

#[derive(Serialize, Deserialize)]
struct MissileMotionJsonWire {
    gravity: f32,
    no_turn_distance: f32,
    previous_position: glam::Vec3,
    dive_distance: f32,
    attack_turn_enabled: bool,
    physics_initialized: bool,
    last_controls: Option<(bool, bool, bool, bool)>,
    idle_position: Option<glam::Vec3>,
}

fn vec3_bits(position: glam::Vec3) -> [u32; 3] {
    [position.x.to_bits(), position.y.to_bits(), position.z.to_bits()]
}

fn vec3_from_bits(bits: [u32; 3]) -> glam::Vec3 {
    glam::Vec3::new(f32::from_bits(bits[0]), f32::from_bits(bits[1]), f32::from_bits(bits[2]))
}

fn geometry_to_typed(geometry: crate::game_logic::HostGeometryInfo) -> GeometryShapeSnapshot {
    GeometryShapeSnapshot {
        geom_type: geometry.geom_type,
        is_small: geometry.is_small,
        height_bits: geometry.height.to_bits(),
        major_radius_bits: geometry.major_radius.to_bits(),
        minor_radius_bits: geometry.minor_radius.to_bits(),
        authored: geometry.authored,
    }
}

fn geometry_from_typed(geometry: GeometryShapeSnapshot) -> crate::game_logic::HostGeometryInfo {
    crate::game_logic::HostGeometryInfo {
        geom_type: geometry.geom_type,
        is_small: geometry.is_small,
        height: f32::from_bits(geometry.height_bits),
        major_radius: f32::from_bits(geometry.major_radius_bits),
        minor_radius: f32::from_bits(geometry.minor_radius_bits),
        authored: geometry.authored,
    }
}

fn motion_to_json_wire(motion: MissileMotionSnapshot) -> MissileMotionJsonWire {
    MissileMotionJsonWire {
        gravity: f32::from_bits(motion.gravity_bits),
        no_turn_distance: f32::from_bits(motion.no_turn_distance_bits),
        previous_position: vec3_from_bits(motion.previous_position_bits),
        dive_distance: f32::from_bits(motion.dive_distance_bits),
        attack_turn_enabled: motion.attack_turn_enabled,
        physics_initialized: motion.physics_initialized,
        last_controls: motion.last_controls,
        idle_position: motion.idle_position_bits.map(vec3_from_bits),
    }
}

fn motion_from_json_wire(motion: MissileMotionJsonWire) -> MissileMotionSnapshot {
    MissileMotionSnapshot {
        gravity_bits: motion.gravity.to_bits(),
        no_turn_distance_bits: motion.no_turn_distance.to_bits(),
        previous_position_bits: vec3_bits(motion.previous_position),
        dive_distance_bits: motion.dive_distance.to_bits(),
        attack_turn_enabled: motion.attack_turn_enabled,
        physics_initialized: motion.physics_initialized,
        last_controls: motion.last_controls,
        idle_position_bits: motion.idle_position.map(vec3_bits),
    }
}

fn arena_wire_from_typed(arena: &LiveProjectileArenaRecordSnapshot) -> LiveProjectileArenaWire {
    LiveProjectileArenaWire {
        next_projectile_id: arena.next_projectile_id,
        projectiles: arena.projectiles.iter().map(projectile_wire_from_typed).collect(),
    }
}

fn arena_wire_to_typed(arena: LiveProjectileArenaWire) -> LiveProjectileArenaRecordSnapshot {
    LiveProjectileArenaRecordSnapshot {
        next_projectile_id: arena.next_projectile_id,
        projectiles: arena.projectiles.into_iter().map(projectile_wire_to_typed).collect(),
    }
}

fn projectile_wire_from_typed(projectile: &ProjectileSnapshot) -> ProjectileWire {
    ProjectileWire {
        id: projectile.id,
        position: projectile.position_bits,
        velocity: projectile.velocity_bits,
        target_position: projectile.target_position_bits,
        damage: projectile.damage_bits,
        damage_type: projectile.damage_type,
        shooter_id: projectile.shooter_id,
        target_id: projectile.target_id,
        speed: projectile.speed_bits,
        lifetime: projectile.lifetime_bits,
        projectile_lifecycle: projectile.projectile_lifecycle,
        missile_kill_self_started_frame: projectile.missile_kill_self_started_frame,
        max_lifetime: projectile.max_lifetime_bits,
        is_homing: projectile.is_homing,
        explosion_radius: projectile.explosion_radius_bits,
        death_type: projectile.death_type,
        projectile_object_name: projectile.projectile_object_name.clone(),
        detonation_fx_name: projectile.detonation_fx_name.clone(),
        detonation_ocl_name: projectile.detonation_ocl_name.clone(),
        exhaust_name: projectile.exhaust_name.clone(),
        source_team: projectile.source_team,
        source_owner_player_id: projectile.source_owner_player_id,
        source_team_instance_name: projectile.source_team_instance_name.clone(),
        source_veterancy: projectile.source_veterancy,
        secondary_damage: projectile.secondary_damage_bits,
        secondary_damage_radius: projectile.secondary_damage_radius_bits,
        shock_wave_amount: projectile.shock_wave_amount_bits,
        shock_wave_radius: projectile.shock_wave_radius_bits,
        shock_wave_taper_off: projectile.shock_wave_taper_off_bits,
        radius_damage_affects: projectile.radius_damage_affects,
        projectile_collides: projectile.projectile_collides,
        historic_weapon_key: projectile.historic_weapon_key.clone(),
        historic_bonus_time_frames: projectile.historic_bonus_time_frames,
        historic_bonus_count: projectile.historic_bonus_count,
        historic_bonus_radius: projectile.historic_bonus_radius_bits,
        historic_bonus_weapon: projectile.historic_bonus_weapon.clone(),
        die_on_detonate: projectile.die_on_detonate,
        flight: projectile.flight.as_ref().map(flight_wire_from_typed),
        flight_runtime: flight_state_wire_from_typed(&projectile.flight_runtime),
        frames_till_decoyed: projectile.frames_till_decoyed,
        no_damage: projectile.no_damage,
        cm_reported: projectile.cm_reported,
        is_small_missile: projectile.is_small_missile,
        leftover_exhaust_id: projectile.leftover_exhaust_id,
        launcher_bonus_mask: projectile.launcher_bonus_mask,
        projectile_bonus_mask: projectile.projectile_bonus_mask,
        projectile_upgrades_initialized: projectile.projectile_upgrades_initialized,
        computed_bonus_mask: projectile.computed_bonus_mask,
    }
}

fn projectile_wire_to_typed(projectile: ProjectileWire) -> ProjectileSnapshot {
    ProjectileSnapshot {
        id: projectile.id,
        position_bits: projectile.position,
        velocity_bits: projectile.velocity,
        target_position_bits: projectile.target_position,
        damage_bits: projectile.damage,
        damage_type: projectile.damage_type,
        shooter_id: projectile.shooter_id,
        target_id: projectile.target_id,
        speed_bits: projectile.speed,
        lifetime_bits: projectile.lifetime,
        projectile_lifecycle: projectile.projectile_lifecycle,
        missile_kill_self_started_frame: projectile.missile_kill_self_started_frame,
        max_lifetime_bits: projectile.max_lifetime,
        is_homing: projectile.is_homing,
        explosion_radius_bits: projectile.explosion_radius,
        death_type: projectile.death_type,
        projectile_object_name: projectile.projectile_object_name,
        detonation_fx_name: projectile.detonation_fx_name,
        detonation_ocl_name: projectile.detonation_ocl_name,
        exhaust_name: projectile.exhaust_name,
        source_team: projectile.source_team,
        source_owner_player_id: projectile.source_owner_player_id,
        source_team_instance_name: projectile.source_team_instance_name,
        source_veterancy: projectile.source_veterancy,
        secondary_damage_bits: projectile.secondary_damage,
        secondary_damage_radius_bits: projectile.secondary_damage_radius,
        shock_wave_amount_bits: projectile.shock_wave_amount,
        shock_wave_radius_bits: projectile.shock_wave_radius,
        shock_wave_taper_off_bits: projectile.shock_wave_taper_off,
        radius_damage_affects: projectile.radius_damage_affects,
        projectile_collides: projectile.projectile_collides,
        historic_weapon_key: projectile.historic_weapon_key,
        historic_bonus_time_frames: projectile.historic_bonus_time_frames,
        historic_bonus_count: projectile.historic_bonus_count,
        historic_bonus_radius_bits: projectile.historic_bonus_radius,
        historic_bonus_weapon: projectile.historic_bonus_weapon,
        die_on_detonate: projectile.die_on_detonate,
        flight: projectile.flight.as_ref().map(flight_wire_to_typed),
        flight_runtime: flight_state_wire_to_typed(projectile.flight_runtime),
        frames_till_decoyed: projectile.frames_till_decoyed,
        no_damage: projectile.no_damage,
        cm_reported: projectile.cm_reported,
        is_small_missile: projectile.is_small_missile,
        leftover_exhaust_id: projectile.leftover_exhaust_id,
        launcher_bonus_mask: projectile.launcher_bonus_mask,
        projectile_bonus_mask: projectile.projectile_bonus_mask,
        projectile_upgrades_initialized: projectile.projectile_upgrades_initialized,
        computed_bonus_mask: projectile.computed_bonus_mask,
    }
}

fn flight_wire_from_typed(flight: &ProjectileFlightSnapshot) -> ProjectileFlightWire {
    match flight {
        ProjectileFlightSnapshot::Dumb(d) => ProjectileFlightWire::Dumb(DumbProjectileFlightWire {
            first_height: d.first_height_bits,
            second_height: d.second_height_bits,
            first_percent_indent: d.first_percent_indent_bits,
            second_percent_indent: d.second_percent_indent_bits,
            orient_to_flight_path: d.orient_to_flight_path,
            tumble_randomly: d.tumble_randomly,
            flight_path_adjust_per_frame: d.flight_path_adjust_per_frame_bits,
            garrison_hit_kill_count: d.garrison_hit_kill_count,
            garrison_required: d.garrison_required.clone(),
            garrison_forbidden: d.garrison_forbidden.clone(),
            garrison_hit_kill_fx: d.garrison_hit_kill_fx.clone(),
        }),
        ProjectileFlightSnapshot::Missile(m) => ProjectileFlightWire::Missile(MissileFlightWire {
            ignition_delay_frames: m.ignition_delay_frames,
            lock_distance: m.lock_distance_bits,
            garrison_hit_kill_count: m.garrison_hit_kill_count,
            garrison_required: m.garrison_required.clone(),
            garrison_forbidden: m.garrison_forbidden.clone(),
            garrison_hit_kill_fx: m.garrison_hit_kill_fx.clone(),
            ignition_fx: m.ignition_fx.clone(),
        }),
    }
}

fn flight_wire_to_typed(flight: &ProjectileFlightWire) -> ProjectileFlightSnapshot {
    match flight {
        ProjectileFlightWire::Dumb(d) => ProjectileFlightSnapshot::Dumb(DumbProjectileFlightSnapshot {
            first_height_bits: d.first_height,
            second_height_bits: d.second_height,
            first_percent_indent_bits: d.first_percent_indent,
            second_percent_indent_bits: d.second_percent_indent,
            orient_to_flight_path: d.orient_to_flight_path,
            tumble_randomly: d.tumble_randomly,
            flight_path_adjust_per_frame_bits: d.flight_path_adjust_per_frame,
            garrison_hit_kill_count: d.garrison_hit_kill_count,
            garrison_required: d.garrison_required.clone(),
            garrison_forbidden: d.garrison_forbidden.clone(),
            garrison_hit_kill_fx: d.garrison_hit_kill_fx.clone(),
        }),
        ProjectileFlightWire::Missile(m) => ProjectileFlightSnapshot::Missile(MissileFlightSnapshot {
            ignition_delay_frames: m.ignition_delay_frames,
            lock_distance_bits: m.lock_distance,
            garrison_hit_kill_count: m.garrison_hit_kill_count,
            garrison_required: m.garrison_required.clone(),
            garrison_forbidden: m.garrison_forbidden.clone(),
            garrison_hit_kill_fx: m.garrison_hit_kill_fx.clone(),
            ignition_fx: m.ignition_fx.clone(),
        }),
    }
}

fn flight_state_wire_from_typed(state: &ProjectileFlightStateSnapshot) -> ProjectileFlightStateWire {
    ProjectileFlightStateWire {
        path: state.path_bits.clone(),
        step: state.step,
        path_start: state.path_start_bits,
        path_end: state.path_end_bits,
        path_speed_per_frame: state.path_speed_per_frame_bits,
        path_segments: state.path_segments,
        layer: state.layer,
        missile_armed: state.missile_armed,
        missile_phase: state.missile_phase,
        original_target_pos: state.original_target_pos_bits,
    }
}

fn flight_state_wire_to_typed(state: ProjectileFlightStateWire) -> ProjectileFlightStateSnapshot {
    ProjectileFlightStateSnapshot {
        path_bits: state.path,
        step: state.step,
        path_start_bits: state.path_start,
        path_end_bits: state.path_end,
        path_speed_per_frame_bits: state.path_speed_per_frame,
        path_segments: state.path_segments,
        layer: state.layer,
        missile_armed: state.missile_armed,
        missile_phase: state.missile_phase,
        original_target_pos_bits: state.original_target_pos,
    }
}


pub(crate) fn validate_typed_payload(
    version: u32,
    row: &CombatProjectileRecordSnapshot,
) -> SaveLoadResult<()> {
    if !matches!(version, 4 | 5 | 6 | 7 | VERSION) {
        return Err(corrupted("invalid projectile arena version or length"));
    }
    let shape_ok = match version {
        4 => row.geometries.is_none() && row.motions.is_none() && row.actor_templates.is_none(),
        5 => row.geometries.is_some() && row.motions.is_none() && row.actor_templates.is_none(),
        6 | 7 => row.geometries.is_some() && row.motions.is_some() && row.actor_templates.is_none(),
        VERSION => row.geometries.is_some() && row.motions.is_some() && row.actor_templates.is_some(),
        _ => unreachable!("version checked above"),
    };
    if !shape_ok {
        return Err(corrupted("invalid projectile record field shape for version"));
    }
    if matches!(version, 6 | 7)
        && row.motions.as_ref().is_some_and(|motions| motions.iter().any(|(_, motion)| motion.is_some()))
    {
        return Err(corrupted("legacy missile motion lacks factory Object identity"));
    }
    let raw = raw_arena_from_typed(row)?;
    validate_actor_templates_typed(&raw, row)?;
    raw.validate().map_err(|error| corrupted(error.to_string()))?;
    Ok(())
}

pub(crate) fn encode_typed_payload(
    version: u32,
    row: &CombatProjectileRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(version, row)?;
    let arena = bincode_legacy::serialize(&arena_wire_from_typed(&row.arena))
        .map_err(|error| corrupted(format!("encoding projectile arena: {error}")))?;
    let bindings = row.bindings.clone();
    let projectile_team_ids = row.projectile_team_ids.clone();
    let geometries = row.geometries.clone().unwrap_or_default().into_iter()
        .map(|(id, geometry)| (id, geometry_from_typed(geometry)))
        .collect::<Vec<_>>();
    let motions = row.motions.clone().unwrap_or_default().into_iter()
        .map(|(id, motion)| {
            let bytes = motion.map(|motion| {
                serde_json::to_vec(&motion_to_json_wire(motion))
                    .map_err(|error| corrupted(format!("encoding projectile missile motion: {error}")))
            }).transpose()?;
            Ok((id, bytes))
        })
        .collect::<SaveLoadResult<Vec<_>>>()?;
    match version {
        4 => bincode_legacy::serialize(&ArenaWithStreamsV3 {
            arena,
            bindings,
            projectile_team_ids,
        }).map_err(|error| corrupted(format!("encoding projectile record: {error}"))),
        5 => bincode_legacy::serialize(&ArenaWithGeometry {
            arena,
            bindings,
            projectile_team_ids,
            geometries,
        }).map_err(|error| corrupted(format!("encoding projectile record: {error}"))),
        6 | 7 => bincode_legacy::serialize(&ArenaWithMotion {
            arena,
            bindings,
            projectile_team_ids,
            geometries,
            motions,
        }).map_err(|error| corrupted(format!("encoding projectile record: {error}"))),
        VERSION => bincode_legacy::serialize(&ArenaWithActorIdentity {
            motion: ArenaWithMotion {
                arena,
                bindings,
                projectile_team_ids,
                geometries,
                motions,
            },
            actor_templates: row.actor_templates.clone().expect("validated v10 identities"),
        }).map_err(|error| corrupted(format!("encoding projectile record: {error}"))),
        _ => unreachable!("validated above"),
    }
}

pub(crate) fn decode_legacy_payload(
    version: u32,
    payload: &[u8],
) -> SaveLoadResult<CombatProjectileRecordSnapshot> {
    if !matches!(version, 4 | 5 | 6 | 7 | VERSION) {
        return Err(corrupted("invalid projectile arena version or length"));
    }
    let row = match version {
        4 => {
            let frame: ArenaWithStreamsV3 = decode_exact(payload)?;
            typed_from_parts(frame.arena, frame.bindings, frame.projectile_team_ids, None, None, None)?
        }
        5 => {
            let frame: ArenaWithGeometry = decode_exact(payload)?;
            typed_from_parts(frame.arena, frame.bindings, frame.projectile_team_ids, Some(frame.geometries), None, None)?
        }
        6 | 7 => {
            let frame: ArenaWithMotion = decode_exact(payload)?;
            typed_from_parts(frame.arena, frame.bindings, frame.projectile_team_ids, Some(frame.geometries), Some(frame.motions), None)?
        }
        VERSION => {
            let frame: ArenaWithActorIdentity = decode_exact(payload)?;
            typed_from_parts(frame.motion.arena, frame.motion.bindings, frame.motion.projectile_team_ids, Some(frame.motion.geometries), Some(frame.motion.motions), Some(frame.actor_templates))?
        }
        _ => unreachable!("version checked above"),
    };
    validate_typed_payload(version, &row)?;
    Ok(row)
}

fn typed_from_parts(
    arena_bytes: Vec<u8>,
    bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
    projectile_team_ids: Vec<(crate::game_logic::ObjectId, u32)>,
    geometries: Option<Vec<(crate::game_logic::ObjectId, crate::game_logic::HostGeometryInfo)>>,
    motions: Option<Vec<(crate::game_logic::ObjectId, Option<Vec<u8>>)>>,
    actor_templates: Option<Vec<(crate::game_logic::ObjectId, String)>>,
) -> SaveLoadResult<CombatProjectileRecordSnapshot> {
    let arena: LiveProjectileArenaWire = decode_exact(&arena_bytes)?;
    let motions = motions.map(|motions| {
        motions.into_iter().map(|(id, motion)| {
            let motion = motion.map(|bytes| {
                let wire: MissileMotionJsonWire = serde_json::from_slice(&bytes)
                    .map_err(|error| corrupted(format!("invalid projectile missile motion: {error}")))?;
                Ok::<MissileMotionSnapshot, SaveLoadError>(motion_from_json_wire(wire))
            }).transpose()?;
            Ok((id, motion))
        }).collect::<SaveLoadResult<Vec<_>>>()
    }).transpose()?;
    Ok(CombatProjectileRecordSnapshot {
        arena: arena_wire_to_typed(arena),
        bindings,
        projectile_team_ids,
        geometries: geometries.map(|rows| rows.into_iter().map(|(id, geometry)| (id, geometry_to_typed(geometry))).collect()),
        motions,
        actor_templates,
    })
}

pub(super) fn decoded_from_typed(
    version: u32,
    row: &CombatProjectileRecordSnapshot,
) -> SaveLoadResult<Decoded> {
    validate_typed_payload(version, row)?;
    let raw = raw_arena_from_typed(row)?;
    let mut identities = std::collections::HashMap::new();
    for (id, template) in row.actor_templates.clone().unwrap_or_default() {
        if template.is_empty() || identities.insert(id, template).is_some() {
            return Err(corrupted("invalid or duplicate projectile Object identity"));
        }
    }
    let mut projectile_objects = Vec::new();
    for projectile in raw.projectiles.iter().filter(|projectile| projectile.owns_receiving_actor()) {
        let template = identities.remove(&projectile.id)
            .ok_or_else(|| corrupted("projectile flight missing factory Object identity"))?;
        if !template.eq_ignore_ascii_case(&projectile.projectile_object_name) {
            return Err(corrupted("projectile template differs from its factory Object"));
        }
        projectile_objects.push((projectile.id, template));
    }
    if !identities.is_empty() {
        return Err(corrupted("projectile Object identity references unknown flight"));
    }
    Ok(Decoded {
        arena: raw.validate().map_err(|error| corrupted(error.to_string()))?,
        projectile_objects,
    })
}

fn validate_actor_templates_typed(
    raw: &LiveProjectileArenaSnapshot,
    row: &CombatProjectileRecordSnapshot,
) -> SaveLoadResult<()> {
    let mut identities = std::collections::HashMap::new();
    for (id, template) in row.actor_templates.clone().unwrap_or_default() {
        if template.is_empty() || identities.insert(id, template).is_some() {
            return Err(corrupted("invalid or duplicate projectile Object identity"));
        }
    }
    for projectile in raw.projectiles.iter().filter(|projectile| projectile.owns_receiving_actor()) {
        let template = identities.remove(&projectile.id)
            .ok_or_else(|| corrupted("projectile flight missing factory Object identity"))?;
        if !template.eq_ignore_ascii_case(&projectile.projectile_object_name) {
            return Err(corrupted("projectile template differs from its factory Object"));
        }
    }
    if !identities.is_empty() {
        return Err(corrupted("projectile Object identity references unknown flight"));
    }
    Ok(())
}

fn raw_arena_from_typed(row: &CombatProjectileRecordSnapshot) -> SaveLoadResult<LiveProjectileArenaSnapshot> {
    let arena_bytes = bincode_legacy::serialize(&arena_wire_from_typed(&row.arena))
        .map_err(|error| corrupted(format!("encoding projectile arena: {error}")))?;
    let mut arena: LiveProjectileArenaSnapshot = decode_exact(&arena_bytes)?;
    apply_bindings(&mut arena, row.bindings.clone())?;
    let mut seen = std::collections::HashSet::new();
    for (id, team_id) in row.projectile_team_ids.iter().copied() {
        if !seen.insert(id) {
            return Err(corrupted("duplicate projectile Team identity"));
        }
        let projectile = arena.projectiles.iter_mut()
            .find(|projectile| projectile.id == id)
            .ok_or_else(|| corrupted("projectile Team identity references unknown flight"))?;
        projectile.source_projectile_team_id = Some(team_id);
    }
    if let Some(geometries) = &row.geometries {
        let mut seen_geometry = std::collections::HashSet::new();
        for (id, geometry) in geometries.iter().copied() {
            if !seen_geometry.insert(id)
                || !f32::from_bits(geometry.height_bits).is_finite()
                || !f32::from_bits(geometry.major_radius_bits).is_finite()
                || !f32::from_bits(geometry.minor_radius_bits).is_finite()
            {
                return Err(corrupted("invalid or duplicate projectile geometry"));
            }
            let projectile = arena.projectiles.iter_mut()
                .find(|projectile| projectile.id == id)
                .ok_or_else(|| corrupted("projectile geometry references unknown flight"))?;
            projectile.collision_geometry = Some(geometry_from_typed(geometry));
        }
    }
    if let Some(motions) = &row.motions {
        let motions = motions.iter().map(|(id, motion)| {
            let bytes = motion.as_ref().map(|motion| {
                if !f32::from_bits(motion.gravity_bits).is_finite()
                    || !f32::from_bits(motion.no_turn_distance_bits).is_finite()
                    || !f32::from_bits(motion.dive_distance_bits).is_finite()
                    || motion.previous_position_bits.iter().any(|bits| !f32::from_bits(*bits).is_finite())
                    || motion.idle_position_bits.is_some_and(|bits| bits.iter().any(|bits| !f32::from_bits(*bits).is_finite()))
                {
                    return Err(corrupted("invalid projectile missile motion"));
                }
                serde_json::to_vec(&motion_to_json_wire(*motion))
                    .map_err(|error| corrupted(format!("encoding projectile missile motion: {error}")))
            }).transpose()?;
            Ok((*id, bytes))
        }).collect::<SaveLoadResult<Vec<_>>>()?;
        apply_motions(&mut arena, motions)?;
    }
    Ok(arena)
}

pub(super) struct Decoded {
    pub arena: ValidatedLiveProjectileArena,
    projectile_objects: Vec<(crate::game_logic::ObjectId, String)>,
}

pub(super) fn empty_record() -> super::LifecycleRecordSnapshot {
    super::LifecycleRecordSnapshot::combat_projectiles(VERSION, CombatProjectileRecordSnapshot {
        arena: LiveProjectileArenaRecordSnapshot {
            next_projectile_id: LiveProjectileArenaSnapshot::default().next_projectile_id,
            projectiles: Vec::new(),
        },
        bindings: Vec::new(),
        projectile_team_ids: Vec::new(),
        geometries: Some(Vec::new()),
        motions: Some(Vec::new()),
        actor_templates: Some(Vec::new()),
    })
}

#[cfg(test)]
pub(super) fn empty_lifecycle_tail() -> Vec<u8> {
    // The structural lifecycle prefix is a typed WorldSnapshot field now, so
    // an empty capsule begins directly with the CPRJ arena record.
    let mut bytes = Vec::new();
    // This concrete record contains only an integer and empty collections;
    // serialization cannot invoke a custom fallible serializer.
    append_record(&mut bytes, &LiveProjectileArenaSnapshot::default())
        .expect("empty projectile arena is serializable");
    bytes
}

pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
    world.validate_projectile_actor_births().map_err(corrupted)?;
    let record = world.combat_system.live_projectile_arena_snapshot();
    let actor_templates = record.projectiles.iter()
        .filter(|projectile| projectile.owns_receiving_actor())
        .map(|projectile| {
            let object = world.host_object(projectile.id)
                .ok_or_else(|| corrupted("projectile flight references missing world Object"))?;
            if !object.template_name.eq_ignore_ascii_case(&projectile.projectile_object_name) {
                return Err(corrupted("projectile template differs from its factory Object"));
            }
            Ok((projectile.id, object.template_name.clone()))
        })
        .collect::<SaveLoadResult<Vec<_>>>()?;
    append_record_with_identities(bytes, &record, actor_templates)
}

pub(super) fn append_record(
    bytes: &mut Vec<u8>,
    record: &LiveProjectileArenaSnapshot,
) -> SaveLoadResult<()> {
    append_record_with_identities(bytes, record, Vec::new())
}

fn append_record_with_identities(
    bytes: &mut Vec<u8>,
    record: &LiveProjectileArenaSnapshot,
    actor_templates: Vec<(crate::game_logic::ObjectId, String)>,
) -> SaveLoadResult<()> {
    let arena = bincode_legacy::serialize(record)
        .map_err(|error| corrupted(format!("encoding projectile arena: {error}")))?;
    let bindings = record
        .projectiles
        .iter()
        .filter_map(|projectile| {
            projectile
                .stream_binding
                .clone()
                .map(|binding| (projectile.id, binding))
        })
        .collect();
    let projectile_team_ids = record
        .projectiles
        .iter()
        .filter_map(|projectile| {
            projectile
                .source_projectile_team_id
                .map(|team_id| (projectile.id, team_id))
        })
        .collect();
    let geometries = record.projectiles.iter().filter_map(|projectile| {
        projectile.collision_geometry.map(|geometry| (projectile.id, geometry))
    }).collect();
    let motions = record.projectiles.iter().map(|projectile| {
        let motion = projectile.missile_motion.as_ref().map(|motion| {
            if !motion.validate() {
                return Err(corrupted("invalid projectile missile motion"));
            }
            serde_json::to_vec(motion)
                .map_err(|error| corrupted(format!("encoding projectile missile motion: {error}")))
        }).transpose()?;
        Ok((projectile.id, motion))
    }).collect::<SaveLoadResult<Vec<_>>>()?;
    let payload = bincode_legacy::serialize(&ArenaWithActorIdentity {
        motion: ArenaWithMotion {
            arena,
            bindings,
            projectile_team_ids,
            geometries,
            motions,
        },
        actor_templates,
    })
    .map_err(|error| corrupted(format!("encoding projectile stream bindings: {error}")))?;
    let length = u32::try_from(payload.len())
        .map_err(|_| corrupted("projectile arena exceeds u32 framing"))?;
    bytes.extend_from_slice(TAG);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(())
}

impl Decoded {
    pub(super) fn validate_world_objects(
        &self,
        objects: &std::collections::BTreeMap<crate::game_logic::ObjectId, super::ObjectSnapshot>,
    ) -> SaveLoadResult<()> {
        for (id, template_name) in &self.projectile_objects {
            let object = objects.get(id)
                .ok_or_else(|| corrupted("projectile flight references missing world Object"))?;
            if object.id != *id || !object.template_name.eq_ignore_ascii_case(template_name) {
                return Err(corrupted("projectile flight references mismatched world Object identity"));
            }
        }
        Ok(())
    }
}

pub(super) fn decode(
    records: &super::lifecycle_records::LifecycleRecords,
    required_new: bool,
) -> SaveLoadResult<Decoded> {
    let Some(record) = records.get(TAG) else {
        if required_new {
            return Err(corrupted(
                "required projectile arena frame missing or corrupt",
            ));
        }
        return Ok(Decoded {
            arena: LiveProjectileArenaSnapshot::default()
                .validate()
                .map_err(|error| corrupted(error.to_string()))?,
            projectile_objects: Vec::new(),
        });
    };
    let version = record.version();
    if !matches!(version, 4 | 5 | 6 | 7 | VERSION) {
        return Err(corrupted("invalid projectile arena version or length"));
    }
    if let Some(typed) = record.typed_payload() {
        return match typed {
            LifecycleRecordPayload::CombatProjectiles(row) => decoded_from_typed(version, row),
            _ => Err(corrupted("invalid typed projectile representation")),
        };
    }
    let payload = record.payload();
    let (record, actor_templates): (LiveProjectileArenaSnapshot, Vec<_>) = match version {
        4 | 5 | 6 | 7 | VERSION => {
            let (framed, geometries, motions, actor_templates) = match version {
                4 => (decode_exact::<ArenaWithStreamsV3>(payload)?, Vec::new(), None, Vec::new()),
                5 => {
                    let frame: ArenaWithGeometry = decode_exact(payload)?;
                    (ArenaWithStreamsV3 {
                        arena: frame.arena,
                        bindings: frame.bindings,
                        projectile_team_ids: frame.projectile_team_ids,
                    }, frame.geometries, None, Vec::new())
                }
                6 | 7 | VERSION => {
                    let (frame, identities) = if version == VERSION {
                        let frame: ArenaWithActorIdentity = decode_exact(payload)?;
                        (frame.motion, frame.actor_templates)
                    } else {
                        (decode_exact::<ArenaWithMotion>(payload)?, Vec::new())
                    };
                    // v6 held synthetic actors; v7 did not record the actual
                    // factory Object template. Neither can bind live missiles.
                    if version != VERSION && frame.motions.iter().any(|(_, motion)| motion.is_some()) {
                        return Err(corrupted("legacy missile motion lacks factory Object identity"));
                    }
                    (ArenaWithStreamsV3 {
                        arena: frame.arena,
                        bindings: frame.bindings,
                        projectile_team_ids: frame.projectile_team_ids,
                    }, frame.geometries, Some(frame.motions), identities)
                }
                _ => unreachable!("version checked above"),
            };
            let mut arena: LiveProjectileArenaSnapshot = decode_exact(&framed.arena)?;
            apply_bindings(&mut arena, framed.bindings)?;
            let mut seen = std::collections::HashSet::new();
            for (id, team_id) in framed.projectile_team_ids {
                if !seen.insert(id) {
                    return Err(corrupted("duplicate projectile Team identity"));
                }
                let projectile = arena
                    .projectiles
                    .iter_mut()
                    .find(|projectile| projectile.id == id)
                    .ok_or_else(|| {
                        corrupted("projectile Team identity references unknown flight")
                    })?;
                projectile.source_projectile_team_id = Some(team_id);
            }
            let mut seen_geometry = std::collections::HashSet::new();
            for (id, geometry) in geometries {
                if !seen_geometry.insert(id)
                    || !geometry.height.is_finite()
                    || !geometry.major_radius.is_finite()
                    || !geometry.minor_radius.is_finite()
                {
                    return Err(corrupted("invalid or duplicate projectile geometry"));
                }
                let projectile = arena.projectiles.iter_mut()
                    .find(|projectile| projectile.id == id)
                    .ok_or_else(|| corrupted("projectile geometry references unknown flight"))?;
                projectile.collision_geometry = Some(geometry);
            }
            if let Some(motions) = motions {
                apply_motions(&mut arena, motions)?;
            }
            (arena, actor_templates)
        }
        _ => unreachable!("version checked above"),
    };
    let mut identities = std::collections::HashMap::new();
    for (id, template) in actor_templates {
        if template.is_empty() || identities.insert(id, template).is_some() {
            return Err(corrupted("invalid or duplicate projectile Object identity"));
        }
    }
    let mut projectile_objects = Vec::new();
    for projectile in record.projectiles.iter().filter(|projectile| projectile.owns_receiving_actor()) {
        let template = identities.remove(&projectile.id)
            .ok_or_else(|| corrupted("projectile flight missing factory Object identity"))?;
        if !template.eq_ignore_ascii_case(&projectile.projectile_object_name) {
            return Err(corrupted("projectile template differs from its factory Object"));
        }
        projectile_objects.push((projectile.id, template));
    }
    if !identities.is_empty() {
        return Err(corrupted("projectile Object identity references unknown flight"));
    }
    let arena = record.validate().map_err(|error| corrupted(error.to_string()))?;
    Ok(Decoded {
        arena,
        projectile_objects,
    })
}

fn apply_bindings(
    arena: &mut LiveProjectileArenaSnapshot,
    bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::new();
    for (id, binding) in bindings {
        if binding.slot > 2 || !seen.insert(id) {
            return Err(corrupted("invalid or duplicate projectile stream binding"));
        }
        let projectile = arena
            .projectiles
            .iter_mut()
            .find(|projectile| projectile.id == id)
            .ok_or_else(|| corrupted("projectile stream binding references unknown flight"))?;
        projectile.stream_binding = Some(binding);
    }
    Ok(())
}

fn apply_motions(
    arena: &mut LiveProjectileArenaSnapshot,
    motions: Vec<(crate::game_logic::ObjectId, Option<Vec<u8>>)>,
) -> SaveLoadResult<()> {
    let mut by_id = std::collections::HashMap::with_capacity(motions.len());
    for (id, motion) in motions {
        if by_id.insert(id, motion).is_some() {
            return Err(corrupted("duplicate projectile missile motion identity"));
        }
    }
    for projectile in &mut arena.projectiles {
        let motion = by_id.remove(&projectile.id)
            .ok_or_else(|| corrupted("missing projectile missile motion identity"))?;
        projectile.missile_motion = motion.map(|bytes| {
            let motion: MissileMotion = serde_json::from_slice(&bytes)
                .map_err(|error| corrupted(format!("invalid projectile missile motion: {error}")))?;
            if !motion.validate() {
                return Err(corrupted("invalid projectile missile motion"));
            }
            Ok(motion)
        }).transpose()?;
    }
    if !by_id.is_empty() {
        return Err(corrupted("projectile missile motion references unknown flight"));
    }
    Ok(())
}

fn decode_exact<T: serde::de::DeserializeOwned>(payload: &[u8]) -> SaveLoadResult<T> {
    let (value, consumed) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy())
            .map_err(|error| corrupted(format!("invalid projectile arena: {error}")))?;
    if consumed != payload.len() {
        return Err(corrupted("projectile arena contains trailing bytes"));
    }
    Ok(value)
}

// The blob begins at the records region; the structural prefix and the CAMC
// camera continuation are typed WorldSnapshot fields now.
pub(super) fn prefix_len(_bytes: &[u8]) -> SaveLoadResult<usize> {
    Ok(0)
}

fn corrupted(message: impl Into<String>) -> SaveLoadError {
    SaveLoadError::Corrupted(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(record: &LiveProjectileArenaSnapshot) -> Vec<u8> {
        let mut bytes = Vec::new();
        append_record(&mut bytes, record).unwrap();
        bytes
    }

    fn decode_bytes(bytes: &[u8], required_new: bool) -> SaveLoadResult<Decoded> {
        let records = super::super::lifecycle_records::LifecycleRecords::parse(bytes)?;
        decode(&records, required_new)
    }

    #[test]
    fn empty_arena_cursor_is_framed_and_removed_from_legacy_readers() {
        let record = LiveProjectileArenaSnapshot {
            next_projectile_id: crate::game_logic::ObjectId(100123),
            projectiles: Vec::new(),
        };
        let mut bytes = frame(&record);
        // A following record owner must remain readable beside the arena.
        let world = GameLogic::new();
        super::super::object_layer_persist::append(&mut bytes, &world).unwrap();
        let records = super::super::lifecycle_records::LifecycleRecords::parse(&bytes).unwrap();
        let decoded = decode(&records, true).unwrap();
        assert!(records.get(b"OLYR").is_some());
        let mut world = GameLogic::new();
        world
            .combat_system
            .restore_live_projectile_arena(decoded.arena);
        assert_eq!(
            world
                .combat_system
                .live_projectile_arena_snapshot()
                .next_projectile_id
                .0,
            100123
        );
    }

    #[test]
    fn malformed_present_frame_never_becomes_an_empty_arena() {
        let bytes = frame(&Default::default());
        assert!(decode_bytes(&bytes[..bytes.len() - 1], true).is_err());
        let mut bad_tag = bytes.clone();
        bad_tag[0] = b'X';
        assert!(decode_bytes(&bad_tag, true).is_err());
        let mut version = bytes.clone();
        version[4..8].copy_from_slice(&99_u32.to_le_bytes());
        assert!(decode_bytes(&version, true).is_err());
        let mut duplicate = bytes.clone();
        duplicate.extend_from_slice(&bytes);
        assert!(decode_bytes(&duplicate, true).is_err());
    }

    fn one_bound_flight() -> LiveProjectileArenaSnapshot {
        let mut projectile = crate::game_logic::combat::Projectile::new(
            crate::game_logic::ObjectId(100000),
            glam::Vec3::ZERO,
            glam::Vec3::X,
            7.0,
            crate::game_logic::combat::DamageType::Bullet,
            crate::game_logic::ObjectId(1),
            Some(crate::game_logic::ObjectId(2)),
        );
        projectile.position = glam::Vec3::new(-0.0, f32::MIN_POSITIVE, 4.0);
        projectile.source_projectile_team_id = Some(42);
        projectile.launcher_bonus_mask = 1 << 5;
        projectile.projectile_bonus_mask = 1 << 8;
        projectile.projectile_upgrades_initialized = true;
        projectile.computed_bonus_mask = Some((1 << 5) | (1 << 8));
        projectile.collision_geometry = Some(crate::game_logic::HostGeometryInfo {
            geom_type: crate::game_logic::HostGeometryType::Sphere,
            major_radius: 3.0,
            ..Default::default()
        });
        projectile.stream_binding = Some(ProjectileStreamBinding {
            slot: 2,
            name: String::new(),
        });
        LiveProjectileArenaSnapshot {
            next_projectile_id: crate::game_logic::ObjectId(100001),
            projectiles: vec![projectile],
        }
    }

    #[test]
    fn current_frame_preserves_projectile_geometry_team_and_binding() {
        let record = one_bound_flight();
        let current = frame(&record);
        let decoded = decode_bytes(&current, true).unwrap();
        let mut world = GameLogic::new();
        world
            .combat_system
            .restore_live_projectile_arena(decoded.arena);
        assert_eq!(
            world.combat_system.projectiles_snapshot()[0].stream_binding,
            record.projectiles[0].stream_binding
        );
        assert_eq!(
            world.combat_system.projectiles_snapshot()[0].source_projectile_team_id,
            Some(42)
        );
        assert_eq!(
            world.combat_system.projectiles_snapshot()[0].collision_geometry,
            record.projectiles[0].collision_geometry
        );
        let restored = world.combat_system.projectiles_snapshot();
        assert_eq!(restored[0].launcher_bonus_mask, 1 << 5);
        assert_eq!(restored[0].projectile_bonus_mask, 1 << 8);
        assert!(restored[0].projectile_upgrades_initialized);
        assert_eq!(restored[0].computed_bonus_mask, Some((1 << 5) | (1 << 8)));
        assert!(restored[0].missile_motion.is_none());
    }

    #[test]
    fn version_four_flights_keep_legacy_collision_behavior() {
        let record = one_bound_flight();
        let projectile = &record.projectiles[0];
        let payload = bincode_legacy::serialize(&ArenaWithStreamsV3 {
            arena: bincode_legacy::serialize(&record).unwrap(),
            bindings: vec![(projectile.id, projectile.stream_binding.clone().unwrap())],
            projectile_team_ids: vec![(projectile.id, 42)],
        }).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(TAG);
        bytes.extend_from_slice(&4_u32.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&payload);
        let mut world = GameLogic::new();
        world.combat_system.restore_live_projectile_arena(decode_bytes(&bytes, true).unwrap().arena);
        let restored = world.combat_system.projectiles_snapshot();
        assert_eq!(restored[0].collision_geometry, None);
        assert_eq!(restored[0].source_projectile_team_id, Some(42));
        assert_eq!(restored[0].stream_binding, projectile.stream_binding);
        assert!(restored[0].missile_motion.is_none());
    }

    #[test]
    fn version_five_flights_remain_readable() {
        let record = one_bound_flight();
        let projectile = &record.projectiles[0];
        let payload = bincode_legacy::serialize(&ArenaWithGeometry {
            arena: bincode_legacy::serialize(&record).unwrap(),
            bindings: vec![(projectile.id, projectile.stream_binding.clone().unwrap())],
            projectile_team_ids: vec![(projectile.id, 42)],
            geometries: vec![(projectile.id, projectile.collision_geometry.unwrap())],
        }).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(TAG);
        bytes.extend_from_slice(&5_u32.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&payload);
        let mut world = GameLogic::new();
        world.combat_system.restore_live_projectile_arena(decode_bytes(&bytes, true).unwrap().arena);
        let restored = world.combat_system.projectiles_snapshot();
        assert_eq!(restored[0].collision_geometry, projectile.collision_geometry);
        assert_eq!(restored[0].source_projectile_team_id, Some(42));
        assert_eq!(restored[0].stream_binding, projectile.stream_binding);
        assert!(restored[0].missile_motion.is_none());
    }

    #[test]
    fn current_frame_rejects_duplicate_missing_unknown_and_malformed_motion_entries() {
        let record = one_bound_flight();
        let id = record.projectiles[0].id;
        for motions in [
            vec![(id, None), (id, None)],
            vec![],
            vec![(crate::game_logic::ObjectId(9), None)],
            vec![(id, None), (crate::game_logic::ObjectId(9), None)],
            vec![(id, Some(b"not json".to_vec()))],
        ] {
            let framed = ArenaWithMotion {
                arena: bincode_legacy::serialize(&record).unwrap(),
                bindings: Vec::new(),
                projectile_team_ids: Vec::new(),
                geometries: Vec::new(),
                motions,
            };
            let payload = bincode_legacy::serialize(&ArenaWithActorIdentity {
                motion: framed,
                actor_templates: Vec::new(),
            }).unwrap();
            let mut bytes = Vec::new();
            bytes.extend_from_slice(TAG);
            bytes.extend_from_slice(&VERSION.to_le_bytes());
            bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&payload);
            assert!(decode_bytes(&bytes, true).is_err());
        }
    }

    #[test]
    fn current_frame_rejects_unbound_and_duplicate_actor_identities() {
        let record = one_bound_flight();
        let id = record.projectiles[0].id;
        for actor_templates in [
            vec![(id, String::new())],
            vec![(id, "SameMissile".into())],
            vec![(id, "SameMissile".into()), (id, "SameMissile".into())],
        ] {
            let framed = ArenaWithActorIdentity {
                motion: ArenaWithMotion {
                    arena: bincode_legacy::serialize(&record).unwrap(),
                    bindings: Vec::new(),
                    projectile_team_ids: Vec::new(),
                    geometries: Vec::new(),
                    motions: vec![(id, None)],
                },
                actor_templates,
            };
            let payload = bincode_legacy::serialize(&framed).unwrap();
            let mut bytes = Vec::new();
            bytes.extend_from_slice(TAG);
            bytes.extend_from_slice(&VERSION.to_le_bytes());
            bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&payload);
            assert!(decode_bytes(&bytes, true).is_err());
        }
    }

    #[test]
    fn legacy_frames_reject_missile_motion_but_accept_absent_motion() {
        let record = one_bound_flight();
        let id = record.projectiles[0].id;
        for version in [6_u32, 7] {
            for (motion, accepted) in [(None, true), (Some(br#"{"actor":{}}"#.to_vec()), false)] {
                let framed = ArenaWithMotion {
                    arena: bincode_legacy::serialize(&record).unwrap(),
                    bindings: Vec::new(),
                    projectile_team_ids: Vec::new(),
                    geometries: Vec::new(),
                    motions: vec![(id, motion)],
                };
                let payload = bincode_legacy::serialize(&framed).unwrap();
                let mut bytes = Vec::new();
                bytes.extend_from_slice(TAG);
                bytes.extend_from_slice(&version.to_le_bytes());
                bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                bytes.extend_from_slice(&payload);
                assert_eq!(decode_bytes(&bytes, true).is_ok(), accepted);
            }
        }
    }

    #[test]
    fn stream_v2_rejects_duplicate_unknown_and_invalid_slot_before_commit() {
        let record = one_bound_flight();
        let id = record.projectiles[0].id;
        let valid = record.projectiles[0].stream_binding.clone().unwrap();
        for bindings in [
            vec![(id, valid.clone()), (id, valid.clone())],
            vec![(crate::game_logic::ObjectId(9), valid.clone())],
            vec![(
                id,
                ProjectileStreamBinding {
                    slot: 3,
                    name: "Bad".into(),
                },
            )],
        ] {
            let framed = ArenaWithStreamsV3 {
                arena: bincode_legacy::serialize(&record).unwrap(),
                bindings,
                projectile_team_ids: Vec::new(),
            };
            let payload = bincode_legacy::serialize(&framed).unwrap();
            let mut bytes =
                Vec::new();
            bytes.extend_from_slice(TAG);
            bytes.extend_from_slice(&4_u32.to_le_bytes());
            bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&payload);
            assert!(decode_bytes(&bytes, true).is_err());
        }
    }

    #[test]
    fn historical_envelope_only_tail_remains_readable() {
        assert!(decode_bytes(&[0, 0, 0, 0], true).is_err());
        assert!(decode_bytes(&empty_lifecycle_tail(), true).is_ok());
        let decoded = decode_bytes(&[0, 0, 0, 0], false).unwrap();
        assert!(decoded.projectile_objects.is_empty());
        let mut world = GameLogic::new();
        world
            .combat_system
            .restore_live_projectile_arena(decoded.arena);
        assert_eq!(
            world
                .combat_system
                .live_projectile_arena_snapshot()
                .next_projectile_id,
            LiveProjectileArenaSnapshot::default().next_projectile_id
        );
    }

    #[test]
    fn typed_legacy_payload_round_trips_exact_ieee_bits_and_rejects_malformed_rows() {
        let record = one_bound_flight();
        let bytes = frame(&record);
        let records = super::super::lifecycle_records::LifecycleRecords::parse(&bytes).unwrap();
        let legacy = records.get(TAG).unwrap();
        let typed = decode_legacy_payload(legacy.version(), legacy.payload()).unwrap();
        assert_eq!(encode_typed_payload(legacy.version(), &typed).unwrap(), legacy.payload());
        let mut trailing = legacy.payload().to_vec();
        trailing.push(0);
        assert!(decode_legacy_payload(legacy.version(), &trailing).is_err());

        let mut duplicate = typed.clone();
        duplicate.bindings.push(duplicate.bindings[0].clone());
        assert!(validate_typed_payload(legacy.version(), &duplicate).is_err());
        let mut unknown_motion = typed.clone();
        unknown_motion.motions.as_mut().unwrap().push((crate::game_logic::ObjectId(999), None));
        assert!(validate_typed_payload(legacy.version(), &unknown_motion).is_err());
        let mut nonfinite = typed.clone();
        nonfinite.geometries.as_mut().unwrap()[0].1.major_radius_bits = f32::NAN.to_bits();
        assert!(validate_typed_payload(legacy.version(), &nonfinite).is_err());
        let mut wrong_shape = typed.clone();
        wrong_shape.actor_templates = None;
        assert!(validate_typed_payload(legacy.version(), &wrong_shape).is_err());

        // Detached historical outer versions retain their original field
        // shape and version instead of being normalized to v10.
        let mut v4 = typed.clone();
        v4.geometries = None;
        v4.motions = None;
        v4.actor_templates = None;
        let v4_bytes = encode_typed_payload(4, &v4).unwrap();
        assert_eq!(decode_legacy_payload(4, &v4_bytes).unwrap(), v4);
        let mut v5 = typed.clone();
        v5.motions = None;
        v5.actor_templates = None;
        let v5_bytes = encode_typed_payload(5, &v5).unwrap();
        assert_eq!(decode_legacy_payload(5, &v5_bytes).unwrap(), v5);
        for version in [6, 7] {
            let mut old = typed.clone();
            old.actor_templates = None;
            for (_, motion) in old.motions.as_mut().unwrap() {
                *motion = None;
            }
            let bytes = encode_typed_payload(version, &old).unwrap();
            assert_eq!(decode_legacy_payload(version, &bytes).unwrap(), old);
        }
    }

    #[test]
    fn typed_spawn_roster_round_trips_through_lifecycle_field() {
        let mut tail = super::super::lifecycle_tail::LifecycleTail::default();
        tail.spawn_behavior_rosters =
            Some(vec![super::super::lifecycle_tail::SpawnBehaviorRoster {
                producer_id: 7,
                replacement_times: vec![12, 48],
                legacy_without_deadlines: false,
                door_state: Some((7, vec![Some(9), None])),
                runtime: Some((true, true, 2, 0, 0)),
                children: vec![super::super::lifecycle_tail::SpawnBehaviorRosterChild {
                    child_id: u32::from_le_bytes(*b"WSFL"),
                    tombstone: true,
                    slot: Some(2),
                }],
            }]);
        let framed = bincode_legacy::serialize(&tail).unwrap();
        let decoded: super::super::lifecycle_tail::LifecycleTail =
            bincode_legacy::deserialize(&framed).unwrap();
        assert_eq!(decoded, tail);
    }
}
