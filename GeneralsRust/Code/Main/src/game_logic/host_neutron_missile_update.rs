//! Host NeutronMissileUpdate residual (superweapon loft → intermediate → dive).
//!
//! C++: `NeutronMissileUpdate` states PRELAUNCH / LAUNCH / ATTACK / DEAD.
//! Retail peel (`NeutronMissile` in WeaponObjects.ini):
//! - DistanceToTravelBeforeTurning **300**
//! - MaxTurnRate **7200** (deg/sec residual honesty)
//! - ForwardDamping **0.1**, RelativeSpeed **2.0** (`doAttack` speed = RelativeSpeed)
//! - TargetFromDirectlyAbove **500**
//! - SpecialSpeedTime **1500**ms → **45**f, SpecialSpeedHeight **160**
//! - SpecialAccelFactor **1.0** → `z = heightAtLaunch + timeFrac² * 160`
//! - SpecialJitterDistance **0.4** (drawable instance matrix only)
//! - STRAIGHT_DOWN_SLOW_FACTOR **0.5**
//!
//! Closed retail flight chain:
//! - LAUNCH uses the launcher projectile-bone world transform, C++ `Rotate_X(pi/2)`,
//!   inherited launcher velocity, LaunchFX + IgnitionFX, then enters ATTACK armed.
//! - No-turn guidance reads the object matrix X axis; after the holdout,
//!   `calcTransform` axis-angle math turns toward the destination. Retail's
//!   7200 deg/sec cap is 240 deg/frame, so retail turns exactly in one frame.
//! - The special-speed window follows the unsigned frame boundary exactly:
//!   outer clear through elapsed **45**, quadratic loft and two logic-RNG jitter
//!   draws only for elapsed **0..=44**.
//! - The intermediate sphere snap still runs same-frame ATTACK movement.
//! - Terrain `!isAboveTerrain` and armed object hits detonate without snapping
//!   impact overshoot back to the terrain plane. Object hits use the authored
//!   GeometryInfo narrow phase at the post-move pose and still skip the launcher.
//!
//! Remaining bounded residual: retail superweapon constants are host peels rather
//! than per-template INI module data, contact generation is host tick-local rather
//! than the partition-cell contact list, and projectile exhaust/experience-sink
//! behavior belongs to adjoining weapon/presentation systems.

use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};

pub const NEUTRON_NO_TURN_DIST: f32 = 300.0;
pub const NEUTRON_TARGET_FROM_ABOVE: f32 = 500.0;
pub const NEUTRON_SPECIAL_SPEED_TIME_MS: u32 = 1500;
pub const NEUTRON_SPECIAL_SPEED_TIME_FRAMES: u32 = 45; // 1500/1000*30
pub const NEUTRON_SPECIAL_SPEED_HEIGHT: f32 = 160.0;
/// Retail SpecialAccelFactor residual.
pub const NEUTRON_SPECIAL_ACCEL_FACTOR: f32 = 1.0;
pub const NEUTRON_RELATIVE_SPEED: f32 = 2.0;
pub const NEUTRON_FORWARD_DAMPING: f32 = 0.1;
pub const NEUTRON_STRAIGHT_DOWN_SLOW: f32 = 0.5;
pub const NEUTRON_MAX_TURN_RATE_DEG: f32 = 7200.0;
/// INI `parseAngularVelocityReal`: deg/sec → rad/logic-frame at 30 fps.
pub const NEUTRON_MAX_TURN_RATE_RAD_FRAME: f32 =
    NEUTRON_MAX_TURN_RATE_DEG * std::f32::consts::PI / 180.0 / 30.0;
pub const NEUTRON_GROUND_EPSILON: f32 = 2.0;
/// Retail DeliveryDecalRadius residual.
pub const NEUTRON_DELIVERY_DECAL_RADIUS: f32 = 210.0;
pub const NEUTRON_LAUNCH_FX: &str = "FX_NeutronMissileLaunch";
pub const NEUTRON_IGNITION_FX: &str = "FX_NeutronMissileIgnition";
/// Retail SpecialJitterDistance residual.
pub const NEUTRON_SPECIAL_JITTER_DISTANCE: f32 = 0.4;
/// C++ `doAttack` terminal lag is `RelativeSpeed / ForwardDamping` = **20** u/f.
/// There is no extra per-frame base multiplier.
/// Retail NeutronMissile geometry is CYLINDER radius 7 height 60; C++
/// GeometryInfo's bounding sphere for a cylinder is max(height/2, radius) = 30.
pub const NEUTRON_DEFAULT_BOUNDING_SPHERE: f32 = 30.0;

/// C++ `doAttack` special-speed loft: `height + (sqr(accel*t)/accel) * specialHeight`.
#[inline]
pub fn special_loft_world_y(
    height_at_launch: f32,
    elapsed_frames: u32,
    special_time: u32,
    accel_factor: f32,
    special_height: f32,
) -> f32 {
    if special_time == 0 {
        return height_at_launch;
    }
    if elapsed_frames >= special_time {
        return height_at_launch + special_height;
    }
    let time_frac = elapsed_frames as f32 / special_time as f32;
    let accel = accel_factor.max(0.01);
    height_at_launch + ((accel * time_frac).powi(2) / accel) * special_height
}

/// Optional world queries for one missile tick (terrain + mid-air collide).
#[derive(Debug, Clone, Copy, Default)]
pub struct NeutronMissileWorld {
    /// Terrain height at the missile XY (host Y-up). `None` → dest.y.max(0).
    pub terrain_height_y: Option<f32>,
    /// Override bounding-sphere radius for the intermediate 3D test.
    pub bounding_sphere_radius: Option<f32>,
    /// Other object id currently overlapping the missile (C++ onCollide).
    pub colliding_other: Option<u32>,
    /// Current object transform. C++ guidance reads the matrix X axis directly.
    pub current_transform: Option<Mat4>,
    /// Launcher projectile-bone world transform for the one LAUNCH frame.
    pub launch_transform: Option<Mat4>,
    /// C++ destroys the missile without death modules when the launcher is gone.
    pub launcher_missing: bool,
    /// Production samples terrain after movement (like C++ `isAboveTerrain`).
    /// Fixture/unit callers may instead supply a fixed height and leave false.
    pub defer_terrain_check: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NeutronMissileFlightPhase {
    Prelaunch,
    Launch,
    AttackClimb,
    AttackDive,
    Dead,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostNeutronMissileUpdateData {
    pub phase: NeutronMissileFlightPhase,
    pub launcher_id: Option<u32>,
    pub target: Vec3,
    pub intermediate: Vec3,
    pub launch_pos: Vec3,
    pub no_turn_dist_left: f32,
    pub reached_intermediate: bool,
    pub launch_frame: u32,
    pub special_frames_left: u32,
    pub is_cruise: bool,
    pub launch_fx_played: bool,
    pub ignition_fx_played: bool,
    #[serde(default)]
    pub height_at_launch: f32,
    #[serde(default)]
    pub is_armed: bool,
    #[serde(default = "default_bounding_sphere")]
    pub bounding_sphere_radius: f32,
    #[serde(default = "default_special_accel")]
    pub special_accel_factor: f32,
    #[serde(default)]
    pub vel: Vec3,
}

fn default_bounding_sphere() -> f32 {
    NEUTRON_DEFAULT_BOUNDING_SPHERE
}

fn default_special_accel() -> f32 {
    NEUTRON_SPECIAL_ACCEL_FACTOR
}


#[inline]
fn swap_vertical_vec3(v: Vec3) -> Vec3 {
    // Host Y-up `(x, height, z_ground)` ↔ C++/leftover Z-up `(x, y_ground, height)`.
    Vec3::new(v.x, v.z, v.y)
}

fn fallback_forward_transform(pos: Vec3, dest: Vec3) -> Mat4 {
    let dir = (dest - pos).normalize_or(Vec3::X);
    generals_sim::combat::projectile_flight::projectile_forward_transform(pos, dir)
}

/// C++ `Matrix3D::Rotate_X` post-multiplication, expressed on a host Y-up matrix.
fn post_rotate_leftover_x(host: Mat4, angle: f32) -> Mat4 {
    let cpp = crate::game_logic::host_fx_list_dispatch::host_to_leftover_mat4(host);
    let rotated = cpp * Mat4::from_rotation_x(angle);
    crate::game_logic::host_fx_list_dispatch::host_to_leftover_mat4(rotated)
}

/// C++ `calcTransform` (`NeutronMissileUpdate.cpp:255-304`) in host coordinates.
/// Returns the orientation transform at the pre-move object position and the
/// signed magnitude of the turn actually applied. Retail's 240°/frame cap is
/// wider than the maximum 180° separation, so the retail path points exactly
/// at the destination whenever turning is enabled.
fn calc_transform_host(
    obj_pos_host: Vec3,
    current_host: Mat4,
    dest_host: Vec3,
    max_turn_rate: f32,
) -> (Mat4, f32) {
    let obj_pos = swap_vertical_vec3(obj_pos_host);
    let other_pos = swap_vertical_vec3(dest_host);
    let obj_dir = swap_vertical_vec3(current_host.x_axis.truncate());
    let other_dir = (other_pos - obj_pos).normalize_or(Vec3::X);

    let c = obj_dir.dot(other_dir).clamp(-1.0, 1.0);
    let mut angle = c.acos();
    let new_dir = if angle.abs() < max_turn_rate {
        other_dir
    } else {
        angle = max_turn_rate;
        let axis = obj_dir.cross(other_dir).normalize_or(Vec3::Z);
        glam::Mat3::from_axis_angle(axis, angle) * obj_dir
    };

    let new_dir_host = swap_vertical_vec3(new_dir).normalize_or(Vec3::X);
    (
        generals_sim::combat::projectile_flight::projectile_forward_transform(
            obj_pos_host,
            new_dir_host,
        ),
        angle,
    )
}

impl HostNeutronMissileUpdateData {
    /// Arm missile at launch toward world target (host Y-up).
    pub fn launch_at(
        launch_pos: Vec3,
        target: Vec3,
        launcher_id: Option<u32>,
        now: u32,
        is_cruise: bool,
    ) -> Self {
        let above = NEUTRON_TARGET_FROM_ABOVE;
        let intermediate = Vec3::new(target.x, target.y.max(0.0) + above, target.z);
        Self {
            phase: NeutronMissileFlightPhase::Launch,
            launcher_id,
            target,
            intermediate,
            launch_pos,
            no_turn_dist_left: NEUTRON_NO_TURN_DIST,
            reached_intermediate: false,
            launch_frame: now,
            special_frames_left: NEUTRON_SPECIAL_SPEED_TIME_FRAMES,
            is_cruise,
            launch_fx_played: false,
            ignition_fx_played: false,
            height_at_launch: launch_pos.y,
            is_armed: false,
            bounding_sphere_radius: NEUTRON_DEFAULT_BOUNDING_SPHERE,
            special_accel_factor: NEUTRON_SPECIAL_ACCEL_FACTOR,
            vel: Vec3::ZERO,
        }
    }

    pub fn for_template(
        template_name: &str,
        launch_pos: Vec3,
        target: Vec3,
        launcher_id: Option<u32>,
        now: u32,
    ) -> Option<Self> {
        if !is_neutron_missile_flight_template(template_name) {
            return None;
        }
        let is_cruise = template_name.to_ascii_lowercase().contains("cruise");
        Some(Self::launch_at(
            launch_pos,
            target,
            launcher_id,
            now,
            is_cruise,
        ))
    }

    /// C++ `projectileHandleCollision`: ignore if unarmed or `other` is launcher.
    /// Otherwise detonate. Returns true (collision consumed).
    pub fn projectile_handle_collision(&mut self, other: Option<u32>) -> bool {
        if !self.is_armed || matches!(self.phase, NeutronMissileFlightPhase::Dead) {
            return true;
        }
        if let Some(other_id) = other {
            if self.launcher_id == Some(other_id) {
                return true;
            }
        }
        self.phase = NeutronMissileFlightPhase::Dead;
        true
    }

    /// One logic frame. Returns new position + velocity; `grounded` on detonate.
    pub fn tick(&mut self, pos: Vec3, now: u32) -> NeutronMissileTick {
        self.tick_world(pos, now, NeutronMissileWorld::default())
    }

    /// C++ `NeutronMissileUpdate::update` with terrain / object collide inputs.
    pub fn tick_world(
        &mut self,
        pos: Vec3,
        now: u32,
        world: NeutronMissileWorld,
    ) -> NeutronMissileTick {
        self.tick_world_with_rng(pos, now, world, &mut || 0.0)
    }

    /// C++ `NeutronMissileUpdate::update` with the driving game-logic RNG stream.
    ///
    /// `signed_unit_rng` must be exactly `GameLogicRandomValueReal(-1, 1)`:
    /// two draws are consumed per ATTACK frame while `elapsed < SpecialSpeedTime`
    /// and `SpecialJitterDistance > 0`, first for local/C++ Y and then local/C++ Z.
    pub fn tick_world_with_rng(
        &mut self,
        pos: Vec3,
        now: u32,
        world: NeutronMissileWorld,
        signed_unit_rng: &mut dyn FnMut() -> f32,
    ) -> NeutronMissileTick {
        if matches!(
            self.phase,
            NeutronMissileFlightPhase::Dead | NeutronMissileFlightPhase::Prelaunch
        ) {
            return NeutronMissileTick::frame(pos, Vec3::ZERO, false, self.phase);
        }

        let sphere = world
            .bounding_sphere_radius
            .unwrap_or(self.bounding_sphere_radius)
            .max(0.0);
        let terrain_y = world
            .terrain_height_y
            .unwrap_or_else(|| self.target.y.max(0.0));

        // C++ update: the 3D intermediate sphere test runs before the state
        // switch, but reaching it does not skip that frame's ATTACK movement.
        let mut frame_pos = pos;
        if !self.reached_intermediate {
            let dist_sqr = (frame_pos - self.intermediate).length_squared();
            if dist_sqr <= sphere * sphere {
                self.reached_intermediate = true;
                frame_pos = self.intermediate;
                let vlen = self.vel.length();
                self.vel = Vec3::new(0.0, -vlen * NEUTRON_STRAIGHT_DOWN_SLOW, 0.0);
                self.phase = NeutronMissileFlightPhase::AttackDive;
            }
        }

        let old_pos_valid = matches!(
            self.phase,
            NeutronMissileFlightPhase::AttackClimb | NeutronMissileFlightPhase::AttackDive
        );
        let no_turn_origin = frame_pos;
        let mut tick = match self.phase {
            NeutronMissileFlightPhase::Launch => self.do_launch(frame_pos, now, world),
            NeutronMissileFlightPhase::AttackClimb | NeutronMissileFlightPhase::AttackDive => {
                self.do_attack(frame_pos, now, world, signed_unit_rng)
            }
            _ => NeutronMissileTick::frame(frame_pos, self.vel, false, self.phase),
        };

        // C++ subtracts the distance moved during the state update after the
        // switch (and after any pre-switch snap has already become oldPos).
        if self.no_turn_dist_left > 0.0 && old_pos_valid {
            self.no_turn_dist_left -= (tick.pos - no_turn_origin).length();
        }

        // C++ update performs the terrain collision after the state update for
        // LAUNCH and ATTACK alike. `projectileHandleCollision(NULL)` detonates
        // only when armed; retail does not snap impact overshoot back to terrain.
        if !world.defer_terrain_check
            && !tick.destroyed_missing_launcher
            && matches!(
                self.phase,
                NeutronMissileFlightPhase::Launch
                    | NeutronMissileFlightPhase::AttackClimb
                    | NeutronMissileFlightPhase::AttackDive
            )
            && self.is_armed
            && tick.pos.y <= terrain_y
        {
            self.phase = NeutronMissileFlightPhase::Dead;
            tick.phase = self.phase;
            tick.vel = Vec3::ZERO;
            tick.grounded = true;
        }
        tick
    }

    fn do_launch(&mut self, pos: Vec3, now: u32, world: NeutronMissileWorld) -> NeutronMissileTick {
        if world.launcher_missing {
            let mut tick = NeutronMissileTick::frame(pos, Vec3::ZERO, false, self.phase);
            tick.destroyed_missing_launcher = true;
            return tick;
        }

        let current = world
            .current_transform
            .unwrap_or_else(|| fallback_forward_transform(pos, self.intermediate));
        let mut launch_matrix = current;
        let mut launch_origin = pos;
        let mut launch_fx = false;
        let mut ignition_fx = false;
        if !self.launch_fx_played {
            let bone = world.launch_transform.unwrap_or(current);
            launch_matrix = post_rotate_leftover_x(bone, std::f32::consts::PI / 2.0);
            launch_origin = launch_matrix.w_axis.truncate();
            self.launch_pos = launch_origin;
            self.height_at_launch = launch_origin.y;
            self.launch_frame = now;
            if NEUTRON_TARGET_FROM_ABOVE != 0.0 {
                self.reached_intermediate = false;
            }
            self.launch_fx_played = true;
            launch_fx = true;
        }
        if !self.ignition_fx_played {
            self.ignition_fx_played = true;
            ignition_fx = true;
        }

        // C++ LAUNCH drifts by the velocity inherited at projectileLaunch.
        let new_pos = launch_origin + self.vel;
        self.is_armed = true;
        self.phase = NeutronMissileFlightPhase::AttackClimb;
        let mut tick = NeutronMissileTick::frame(
            new_pos,
            self.vel,
            false,
            self.phase,
        );
        tick.launch_fx = launch_fx;
        tick.ignition_fx = ignition_fx;
        tick.transform = Some(launch_matrix);
        tick
    }

    fn do_attack(
        &mut self,
        pos: Vec3,
        now: u32,
        world: NeutronMissileWorld,
        signed_unit_rng: &mut dyn FnMut() -> f32,
    ) -> NeutronMissileTick {
        let dest = if self.reached_intermediate {
            self.target
        } else {
            self.intermediate
        };

        // C++ NeutronMissileUpdate::doAttack: `speed = m_relativeSpeed` (not a 12 u/f base).
        // Lag: vel' = (1-damp)*vel + speed*dir → terminal = RelativeSpeed/ForwardDamping = 20.
        let mut speed = NEUTRON_RELATIVE_SPEED;
        if NEUTRON_TARGET_FROM_ABOVE != 0.0 && self.reached_intermediate {
            speed *= NEUTRON_STRAIGHT_DOWN_SLOW;
        }

        let current = world
            .current_transform
            .unwrap_or_else(|| fallback_forward_transform(pos, dest));
        let (mx, _rel_angle) = if self.no_turn_dist_left > 0.0 {
            (current, 0.0)
        } else {
            calc_transform_host(pos, current, dest, NEUTRON_MAX_TURN_RATE_RAD_FRAME)
        };

        // C++: accel = speed * trueDir - damping * vel; vel += accel.
        let true_dir = mx.x_axis.truncate().normalize_or(Vec3::X);
        let accel = true_dir * speed - self.vel * NEUTRON_FORWARD_DAMPING;
        self.vel += accel;

        let mut instance_jitter = None;
        let mut clear_instance_jitter = false;
        if NEUTRON_SPECIAL_SPEED_TIME_FRAMES > 0
            && now <= self
                .launch_frame
                .saturating_add(NEUTRON_SPECIAL_SPEED_TIME_FRAMES)
        {
            // Even the final boundary frame clears the prior instance matrix;
            // it just does not loft or draw jitter because elapsed == time.
            clear_instance_jitter = true;
            let elapsed = now.wrapping_sub(self.launch_frame);
            if elapsed < NEUTRON_SPECIAL_SPEED_TIME_FRAMES {
                let time_frac = elapsed as f32 / NEUTRON_SPECIAL_SPEED_TIME_FRAMES as f32;
                let accel_factor = self.special_accel_factor.max(0.01);
                let mut special_pos = pos;
                special_pos.y = self.height_at_launch
                    + ((accel_factor * time_frac).powi(2) / accel_factor)
                        * NEUTRON_SPECIAL_SPEED_HEIGHT;

                self.vel = special_pos - pos;
                self.special_frames_left =
                    NEUTRON_SPECIAL_SPEED_TIME_FRAMES.saturating_sub(elapsed + 1);

                if NEUTRON_SPECIAL_JITTER_DISTANCE > 0.0 {
                    let amplitude = (1.0 - time_frac) * NEUTRON_SPECIAL_JITTER_DISTANCE;
                    // Consumption order is retail-local Y then Z. In host axes
                    // those components are ground-Z then vertical-Y respectively.
                    let draw_cpp_y = signed_unit_rng();
                    let draw_cpp_z = signed_unit_rng();
                    let local_host = Vec3::new(
                        0.0,
                        draw_cpp_z * amplitude,
                        draw_cpp_y * amplitude,
                    );
                    instance_jitter = Some(mx.transform_vector3(local_host));
                }
            }
        }

        let new_pos = pos + self.vel;
        self.finish_attack_frame(
            new_pos,
            world.colliding_other,
            Some(mx),
            instance_jitter,
            clear_instance_jitter,
        )
    }

    fn finish_attack_frame(
        &mut self,
        new_pos: Vec3,
        colliding_other: Option<u32>,
        transform: Option<Mat4>,
        instance_jitter: Option<Vec3>,
        clear_instance_jitter: bool,
    ) -> NeutronMissileTick {
        // C++ projectileHandleCollision on armed mid-air hits (skip launcher).
        if colliding_other.is_some() {
            let _ = self.projectile_handle_collision(colliding_other);
        }

        if matches!(self.phase, NeutronMissileFlightPhase::Dead) {
            let mut tick = NeutronMissileTick::frame(new_pos, Vec3::ZERO, true, self.phase);
            tick.transform = transform;
            tick.instance_jitter = instance_jitter;
            tick.clear_instance_jitter = clear_instance_jitter;
            return tick;
        }

        let mut tick = NeutronMissileTick::frame(new_pos, self.vel, false, self.phase);
        tick.transform = transform;
        tick.instance_jitter = instance_jitter;
        tick.clear_instance_jitter = clear_instance_jitter;
        tick
    }

}

#[derive(Debug, Clone)]
pub struct NeutronMissileTick {
    pub pos: Vec3,
    pub vel: Vec3,
    pub grounded: bool,
    pub phase: NeutronMissileFlightPhase,
    /// Play LaunchFX this frame.
    pub launch_fx: bool,
    /// Play IgnitionFX this frame (C++ doLaunch fires both in one frame).
    pub ignition_fx: bool,
    /// Object transform installed before `pos` (C++ setTransformMatrix then setPosition).
    pub transform: Option<Mat4>,
    /// Drawable instance translation after rotation by the missile matrix.
    /// `Some` sets the instance matrix; `None` alone means leave it unchanged.
    pub instance_jitter: Option<Vec3>,
    /// C++ explicitly clears the instance matrix on every frame of the outer
    /// special-speed window, including the boundary frame that draws no jitter.
    pub clear_instance_jitter: bool,
    /// C++ LAUNCH destroys the projectile directly when its launcher is gone.
    pub destroyed_missing_launcher: bool,
}

impl NeutronMissileTick {
    fn frame(
        pos: Vec3,
        vel: Vec3,
        grounded: bool,
        phase: NeutronMissileFlightPhase,
    ) -> Self {
        Self {
            pos,
            vel,
            grounded,
            phase,
            launch_fx: false,
            ignition_fx: false,
            transform: None,
            instance_jitter: None,
            clear_instance_jitter: false,
            destroyed_missing_launcher: false,
        }
    }
}

pub fn is_neutron_missile_flight_template(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("neutronmissile")
        || n.contains("nuclearmissile")
        || (n.contains("cruise") && n.contains("missile") && !n.contains("weapon"))
        || n == "cruisemissile"
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostNeutronMissileUpdateRegistry {
    pub launched: u32,
    pub intermediate_reached: u32,
    pub grounded: u32,
}

impl HostNeutronMissileUpdateRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn record_launch(&mut self) {
        self.launched = self.launched.saturating_add(1);
    }
    pub fn record_intermediate(&mut self) {
        self.intermediate_reached = self.intermediate_reached.saturating_add(1);
    }
    pub fn record_ground(&mut self) {
        self.grounded = self.grounded.saturating_add(1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutron_template_detection_matches_retail_names() {
        assert!(is_neutron_missile_flight_template("NeutronMissile"));
        assert!(is_neutron_missile_flight_template("CruiseMissile"));
        assert!(!is_neutron_missile_flight_template("AmericaTankCrusader"));
    }

    #[test]
    fn attack_acceleration_approaches_terminal_speed() {
        let mut vel = 0.0_f32;
        for _ in 0..200 {
            vel += NEUTRON_RELATIVE_SPEED - NEUTRON_FORWARD_DAMPING * vel;
        }
        let expected = NEUTRON_RELATIVE_SPEED / NEUTRON_FORWARD_DAMPING;
        assert!((vel - expected).abs() < 0.05);
        assert!((expected - 20.0).abs() < 1e-5);
    }

    #[test]
    fn loft_then_dive_to_ground() {
        let mut d = HostNeutronMissileUpdateData::launch_at(
            Vec3::new(0.0, 20.0, 0.0),
            Vec3::new(100.0, 0.0, 0.0),
            None,
            0,
            false,
        );
        let mut pos = Vec3::new(0.0, 20.0, 0.0);
        let mut saw_dive = false;
        let mut grounded = false;
        let mut loft_y_at_22 = None;
        let world = NeutronMissileWorld {
            terrain_height_y: Some(0.0),
            // Keep the launch forward direction instead of inventing a fresh
            // face-at-destination matrix every frame.
            current_transform: Some(Mat4::from_translation(pos)),
            ..Default::default()
        };
        for f in 0..1000 {
            let t = d.tick_world(pos, f, world);
            pos = t.pos;
            if f == 22 {
                loft_y_at_22 = Some(pos.y);
            }
            if matches!(t.phase, NeutronMissileFlightPhase::AttackDive) {
                saw_dive = true;
            }
            if t.grounded {
                grounded = true;
                break;
            }
        }
        assert!(saw_dive);
        assert!(grounded);
        let expected_y22 = special_loft_world_y(20.0, 22, 45, 1.0, 160.0);
        assert!((loft_y_at_22.unwrap() - expected_y22).abs() < 0.001);
        assert!(expected_y22 < 20.0 + 160.0 * 22.0 / 45.0);
        assert!(pos.y <= NEUTRON_GROUND_EPSILON + 0.1);
    }

    #[test]
    fn loft_is_quadratic_not_linear() {
        let linear_mid = 160.0 * 22.0 / 45.0;
        let quad_mid = special_loft_world_y(10.0, 22, 45, 1.0, 160.0);
        assert!((quad_mid - (10.0 + 160.0 * (22.0_f32 / 45.0).powi(2))).abs() < 1e-4);
        assert!(quad_mid < linear_mid);
    }

    #[test]
    fn launch_touching_terrain_detonates_after_launch_state_update() {
        // C++ update() checks !isAboveTerrain after doLaunch, not just after
        // later ATTACK frames. A zero-height fallback bone is therefore fatal.
        let mut d = HostNeutronMissileUpdateData::launch_at(
            Vec3::ZERO,
            Vec3::new(100.0, 0.0, 0.0),
            Some(7),
            0,
            false,
        );
        let tick = d.tick_world(
            Vec3::ZERO,
            0,
            NeutronMissileWorld {
                terrain_height_y: Some(0.0),
                current_transform: Some(Mat4::IDENTITY),
                launch_transform: Some(Mat4::IDENTITY),
                ..Default::default()
            },
        );
        assert!(tick.launch_fx);
        assert!(tick.grounded);
        assert_eq!(tick.phase, NeutronMissileFlightPhase::Dead);
    }

    #[test]
    fn dive_uses_3d_sphere_not_altitude() {
        let mut d = HostNeutronMissileUpdateData::launch_at(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(400.0, 0.0, 0.0),
            None,
            0,
            false,
        );
        // High up but far from intermediate XY — must not start the dive.
        d.phase = NeutronMissileFlightPhase::AttackClimb;
        d.is_armed = true;
        d.height_at_launch = 0.0;
        d.launch_frame = 0;
        d.special_frames_left = 0;
        d.no_turn_dist_left = 0.0;
        let high_far = Vec3::new(0.0, 500.0, 0.0);
        let t = d.tick_world(
            high_far,
            50,
            NeutronMissileWorld {
                bounding_sphere_radius: Some(10.0),
                ..Default::default()
            },
        );
        assert!(!d.reached_intermediate);
        assert!(!matches!(t.phase, NeutronMissileFlightPhase::AttackDive));
        // On the sphere: snap and dive.
        let on_sphere = d.intermediate + Vec3::new(5.0, 0.0, 0.0);
        let t = d.tick_world(
            on_sphere,
            51,
            NeutronMissileWorld {
                bounding_sphere_radius: Some(10.0),
                ..Default::default()
            },
        );
        assert!(d.reached_intermediate);
        assert!(matches!(
            t.phase,
            NeutronMissileFlightPhase::AttackDive | NeutronMissileFlightPhase::Dead
        ));
        // C++ does not return after the snap: ATTACK movement still runs on
        // that same frame, so the output has already left the intermediate point.
        assert!(t.pos.y < d.intermediate.y || t.grounded);
    }

    #[test]
    fn terrain_and_object_collision_detonate() {
        let mut d = HostNeutronMissileUpdateData::launch_at(
            Vec3::new(0.0, 50.0, 0.0),
            Vec3::new(0.0, 0.0, 0.0),
            Some(7),
            0,
            false,
        );
        d.phase = NeutronMissileFlightPhase::AttackDive;
        d.is_armed = true;
        d.reached_intermediate = true;
        d.no_turn_dist_left = 0.0;
        d.vel = Vec3::new(0.0, -5.0, 0.0);
        let t = d.tick_world(
            Vec3::new(0.0, 1.0, 0.0),
            50,
            NeutronMissileWorld {
                terrain_height_y: Some(5.0),
                ..Default::default()
            },
        );
        assert!(t.grounded);
        assert_eq!(t.phase, NeutronMissileFlightPhase::Dead);

        let mut d = HostNeutronMissileUpdateData::launch_at(
            Vec3::new(0.0, 80.0, 0.0),
            Vec3::new(0.0, 0.0, 0.0),
            Some(7),
            0,
            false,
        );
        d.phase = NeutronMissileFlightPhase::AttackClimb;
        d.is_armed = true;
        assert!(d.projectile_handle_collision(Some(7)));
        assert_ne!(d.phase, NeutronMissileFlightPhase::Dead);
        assert!(d.projectile_handle_collision(Some(99)));
        assert_eq!(d.phase, NeutronMissileFlightPhase::Dead);
        d.phase = NeutronMissileFlightPhase::AttackClimb;
        d.is_armed = false;
        assert!(d.projectile_handle_collision(Some(99)));
        assert_ne!(d.phase, NeutronMissileFlightPhase::Dead);
    }

    fn attack_fixture(target: Vec3) -> HostNeutronMissileUpdateData {
        let mut d = HostNeutronMissileUpdateData::launch_at(
            Vec3::new(0.0, 0.0, 0.0),
            target,
            Some(7),
            0,
            false,
        );
        d.phase = NeutronMissileFlightPhase::AttackClimb;
        d.is_armed = true;
        d
    }

    #[test]
    fn launch_uses_bone_world_transform_rotate_x_and_inherited_drift() {
        let mut d = HostNeutronMissileUpdateData::launch_at(
            Vec3::ZERO,
            Vec3::new(100.0, 0.0, 0.0),
            Some(7),
            0,
            false,
        );
        d.vel = Vec3::new(1.0, 2.0, 3.0);
        let bone = Mat4::from_translation(Vec3::new(10.0, 20.0, 30.0));
        let tick = d.tick_world(
            Vec3::ZERO,
            7,
            NeutronMissileWorld {
                terrain_height_y: Some(-100.0),
                current_transform: Some(Mat4::IDENTITY),
                launch_transform: Some(bone),
                ..Default::default()
            },
        );
        assert!(tick.launch_fx);
        assert!(tick.ignition_fx);
        assert!((tick.pos - Vec3::new(11.0, 22.0, 33.0)).length() < 1e-4);
        assert!((d.height_at_launch - 20.0).abs() < 1e-4);
        assert_eq!(d.launch_frame, 7);
        let mx = tick.transform.expect("launch matrix");
        assert!((mx.w_axis.truncate() - Vec3::new(10.0, 20.0, 30.0)).length() < 1e-4);
        // C++ identity bone post-multiplied by Rotate_X(+pi/2) in Z-up axes
        // converts to host Rotate_X(-pi/2): host +Y basis points to ground -Z.
        assert!((mx.x_axis.truncate() - Vec3::X).length() < 1e-4);
        assert!((mx.y_axis.truncate() - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-4);
        assert!((mx.z_axis.truncate() - Vec3::Y).length() < 1e-4);
    }

    #[test]
    fn missing_launcher_is_direct_destroy_not_detonation() {
        let mut d = HostNeutronMissileUpdateData::launch_at(
            Vec3::ZERO,
            Vec3::new(100.0, 0.0, 0.0),
            Some(7),
            0,
            false,
        );
        let tick = d.tick_world(
            Vec3::ZERO,
            0,
            NeutronMissileWorld {
                launcher_missing: true,
                ..Default::default()
            },
        );
        assert!(tick.destroyed_missing_launcher);
        assert!(!tick.grounded);
        assert!(!d.is_armed);
    }

    #[test]
    fn special_loft_matches_hand_computed_retail_sequence() {
        let mut d = attack_fixture(Vec3::new(500.0, 0.0, 0.0));
        d.launch_frame = 10;
        d.height_at_launch = 50.0;
        let mut pos = Vec3::new(0.0, 50.0, 0.0);
        let world = NeutronMissileWorld {
            terrain_height_y: Some(-100.0),
            current_transform: Some(Mat4::IDENTITY),
            ..Default::default()
        };
        let first = d.tick_world(pos, 11, world);
        let expected_first = 50.0 + 160.0 / 2025.0;
        assert!((first.pos.y - expected_first).abs() < 1e-4);
        assert!(first.pos.x.abs() < 1e-4 && first.pos.z.abs() < 1e-4);
        assert!((first.vel.y - (expected_first - 50.0)).abs() < 1e-4);
        pos = first.pos;
        let second = d.tick_world(pos, 12, world);
        let expected_second = 50.0 + 160.0 * 4.0 / 2025.0;
        assert!((second.pos.y - expected_second).abs() < 1e-4);
        assert!((second.vel.y - (expected_second - expected_first)).abs() < 1e-4);
    }

    #[test]
    fn jitter_consumes_exactly_two_signed_logic_draws_y_then_z() {
        let mut d = attack_fixture(Vec3::new(500.0, 0.0, 0.0));
        d.launch_frame = 10;
        d.height_at_launch = 50.0;
        let mut stream = game_engine::common::random_value::RandomState::default();
        stream.seed_random(0x85);
        let mut expected_stream = stream.clone();
        let draw_cpp_y = expected_stream.next_real(-1.0, 1.0);
        let draw_cpp_z = expected_stream.next_real(-1.0, 1.0);
        let mut draws = 0;
        let tick = d.tick_world_with_rng(
            Vec3::new(0.0, 50.0, 0.0),
            10,
            NeutronMissileWorld {
                terrain_height_y: Some(-100.0),
                current_transform: Some(Mat4::IDENTITY),
                ..Default::default()
            },
            &mut || {
                draws += 1;
                stream.next_real(-1.0, 1.0)
            },
        );
        assert_eq!(draws, 2);
        assert_eq!(stream, expected_stream);
        let amplitude = NEUTRON_SPECIAL_JITTER_DISTANCE;
        let expected = Vec3::new(0.0, draw_cpp_z * amplitude, draw_cpp_y * amplitude);
        let actual = tick.instance_jitter.expect("jitter");
        assert!((actual - expected).length() < 1e-5, "{actual:?} != {expected:?}");
    }

    #[test]
    fn jitter_window_boundary_clears_without_rng_then_stops_touching_instance() {
        let mut d = attack_fixture(Vec3::new(500.0, 0.0, 0.0));
        d.launch_frame = 10;
        d.height_at_launch = 100.0;
        let world = NeutronMissileWorld {
            terrain_height_y: Some(-100.0),
            current_transform: Some(Mat4::IDENTITY),
            ..Default::default()
        };
        let mut draws = 0;
        let boundary = d.tick_world_with_rng(
            Vec3::new(0.0, 100.0, 0.0),
            55,
            world,
            &mut || {
                draws += 1;
                0.0
            },
        );
        assert_eq!(draws, 0, "elapsed == 45 is outside the inner loft");
        assert!(boundary.clear_instance_jitter);
        assert!(boundary.instance_jitter.is_none());
        let after = d.tick_world_with_rng(
            boundary.pos,
            56,
            world,
            &mut || {
                draws += 1;
                0.0
            },
        );
        assert_eq!(draws, 0);
        assert!(!after.clear_instance_jitter);
        assert!(after.instance_jitter.is_none());
    }

    #[test]
    fn no_turn_uses_transform_x_axis_not_velocity_or_invented_vertical() {
        let mut d = attack_fixture(Vec3::new(500.0, 0.0, 0.0));
        d.launch_frame = 0;
        d.height_at_launch = 100.0;
        d.no_turn_dist_left = 300.0;
        let tick = d.tick_world(
            Vec3::new(0.0, 100.0, 0.0),
            50,
            NeutronMissileWorld {
                terrain_height_y: Some(-100.0),
                current_transform: Some(Mat4::IDENTITY),
                ..Default::default()
            },
        );
        assert!((tick.vel - Vec3::new(2.0, 0.0, 0.0)).length() < 1e-4);
    }

    #[test]
    fn retail_turn_cap_points_exactly_at_destination_after_no_turn() {
        let mut d = attack_fixture(Vec3::new(500.0, 0.0, 0.0));
        d.launch_frame = 0;
        d.height_at_launch = 100.0;
        d.no_turn_dist_left = 0.0;
        d.intermediate = Vec3::new(0.0, 100.0, 100.0);
        let pos = Vec3::new(0.0, 100.0, 0.0);
        let tick = d.tick_world(
            pos,
            50,
            NeutronMissileWorld {
                terrain_height_y: Some(-100.0),
                current_transform: Some(Mat4::IDENTITY),
                ..Default::default()
            },
        );
        assert!((tick.vel - Vec3::new(0.0, 0.0, 2.0)).length() < 1e-4);
        let x_axis = tick.transform.expect("attack matrix").x_axis.truncate();
        assert!((x_axis - Vec3::Z).length() < 1e-4);
    }

    #[test]
    fn intermediate_snap_still_runs_attack_movement_on_same_frame() {
        let mut d = attack_fixture(Vec3::new(0.0, 0.0, 0.0));
        d.launch_frame = 0;
        d.height_at_launch = 100.0;
        d.no_turn_dist_left = 0.0;
        d.intermediate = Vec3::new(0.0, 100.0, 0.0);
        let tick = d.tick_world(
            Vec3::new(0.0, 105.0, 0.0),
            50,
            NeutronMissileWorld {
                terrain_height_y: Some(-100.0),
                bounding_sphere_radius: Some(10.0),
                current_transform: Some(Mat4::IDENTITY),
                ..Default::default()
            },
        );
        assert!(d.reached_intermediate);
        // Speed is slowed to 1.0 for the straight-down dive and the same frame
        // integrates one accelerated step rather than returning at the snap.
        assert!((tick.vel - Vec3::new(0.0, -1.0, 0.0)).length() < 1e-4);
        assert!((tick.pos - Vec3::new(0.0, 99.0, 0.0)).length() < 1e-4);
    }

    #[test]
    fn terrain_detonation_preserves_retail_overshoot_position() {
        let mut d = attack_fixture(Vec3::new(0.0, 0.0, 0.0));
        d.phase = NeutronMissileFlightPhase::AttackDive;
        d.reached_intermediate = true;
        d.launch_frame = 0;
        d.no_turn_dist_left = 0.0;
        d.vel = Vec3::new(0.0, -5.0, 0.0);
        let tick = d.tick_world(
            Vec3::new(0.0, 1.0, 0.0),
            50,
            NeutronMissileWorld {
                terrain_height_y: Some(0.0),
                current_transform: Some(Mat4::IDENTITY),
                ..Default::default()
            },
        );
        assert!(tick.grounded);
        assert!((tick.pos.y + 4.5).abs() < 1e-4, "{:?}", tick.pos);
    }

}
