#[derive(Debug, Clone)]
pub struct LocomotorTemplate {
    pub name: String,
    pub surfaces: LocomotorSurfaceTypeMask,
    pub max_speed: Real,
    pub max_speed_damaged: Real,
    pub min_speed: Real,
    pub max_turn_rate: Real,
    pub max_turn_rate_damaged: Real,
    pub acceleration: Real,
    pub acceleration_damaged: Real,
    pub lift: Real,
    pub lift_damaged: Real,
    pub braking: Real,
    pub min_turn_speed: Real,
    pub preferred_height: Real,
    pub preferred_height_damping: Real,
    pub circling_radius: Real,
    pub circle_thresh: Real,
    pub speed_limit_z: Real,
    pub extra_2d_friction: Real,
    pub max_thrust_angle: Real,
    pub behavior_z: LocomotorBehaviorZ,
    pub appearance: LocomotorAppearance,
    pub move_priority: LocomotorPriority,
    pub accel_pitch_limit: Real,
    pub decel_pitch_limit: Real,
    pub bounce_kick: Real,
    pub pitch_stiffness: Real,
    pub roll_stiffness: Real,
    pub pitch_damping: Real,
    pub roll_damping: Real,
    pub pitch_by_z_vel_coef: Real,
    pub thrust_roll: Real,
    pub wobble_rate: Real,
    pub min_wobble: Real,
    pub max_wobble: Real,
    pub forward_vel_coef: Real,
    pub lateral_vel_coef: Real,
    pub forward_accel_coef: Real,
    pub lateral_accel_coef: Real,
    pub uniform_axial_damping: Real,
    pub turn_pivot_offset: Real,
    pub airborne_targeting_height: Int,
    pub close_enough_dist: Real,
    pub is_close_enough_dist_3d: Bool,
    pub ultra_accurate_slide_factor: Real,
    pub locomotor_works_when_dead: Bool,
    pub allow_motive_force_while_airborne: Bool,
    pub apply_2d_friction_when_airborne: Bool,
    pub downhill_only: Bool,
    pub stick_to_ground: Bool,
    pub can_move_backward: Bool,
    pub has_suspension: Bool,
    pub maximum_wheel_extension: Real,
    pub maximum_wheel_compression: Real,
    pub wheel_turn_angle: Real,
    pub wander_width_factor: Real,
    pub wander_length_factor: Real,
    pub wander_about_point_radius: Real,
    pub rudder_correction_degree: Real,
    pub rudder_correction_rate: Real,
    pub elevator_correction_degree: Real,
    pub elevator_correction_rate: Real,
}

impl LocomotorTemplate {
    pub fn new(name: String) -> Self {
        Self {
            name,
            surfaces: 0,
            max_speed: 0.0,
            max_speed_damaged: -1.0,
            min_speed: 0.0,
            max_turn_rate: 0.0,
            max_turn_rate_damaged: -1.0,
            acceleration: 0.0,
            acceleration_damaged: -1.0,
            lift: 0.0,
            lift_damaged: -1.0,
            braking: LOCO_BIGNUM,
            min_turn_speed: LOCO_BIGNUM,
            preferred_height: 0.0,
            preferred_height_damping: 1.0,
            circling_radius: 0.0,
            circle_thresh: 0.0,
            speed_limit_z: LOCO_DEFAULT_SPEED_LIMIT_Z,
            extra_2d_friction: 0.0,
            max_thrust_angle: 0.0,
            behavior_z: LocomotorBehaviorZ::NoZMotiveForce,
            appearance: LocomotorAppearance::Other,
            move_priority: LocomotorPriority::Middle,
            accel_pitch_limit: 0.0,
            decel_pitch_limit: 0.0,
            bounce_kick: 0.0,
            pitch_stiffness: 0.1,
            roll_stiffness: 0.1,
            pitch_damping: 0.9,
            roll_damping: 0.9,
            pitch_by_z_vel_coef: 0.0,
            thrust_roll: 0.0,
            wobble_rate: 0.0,
            min_wobble: 0.0,
            max_wobble: 0.0,
            forward_vel_coef: 0.0,
            lateral_vel_coef: 0.0,
            forward_accel_coef: 0.0,
            lateral_accel_coef: 0.0,
            uniform_axial_damping: 1.0,
            turn_pivot_offset: 0.0,
            airborne_targeting_height: i32::MAX,
            close_enough_dist: 1.0,
            is_close_enough_dist_3d: false,
            ultra_accurate_slide_factor: 0.0,
            locomotor_works_when_dead: false,
            allow_motive_force_while_airborne: false,
            apply_2d_friction_when_airborne: false,
            downhill_only: false,
            stick_to_ground: false,
            can_move_backward: false,
            has_suspension: false,
            maximum_wheel_extension: 0.0,
            maximum_wheel_compression: 0.0,
            wheel_turn_angle: 0.0,
            wander_width_factor: 0.0,
            wander_length_factor: 1.0,
            wander_about_point_radius: 0.0,
            rudder_correction_degree: 0.0,
            rudder_correction_rate: 0.0,
            elevator_correction_degree: 0.0,
            elevator_correction_rate: 0.0,
        }
    }

    pub fn new_infantry(name: String) -> Self {
        let mut t = Self::new(name);
        t.appearance = LocomotorAppearance::LegsTwo;
        t.surfaces = SURFACE_GROUND;
        t.max_speed = 8.0;
        t.max_speed_damaged = 4.0;
        t.acceleration = 3.0;
        t.max_turn_rate = 0.15;
        t.braking = 4.0;
        t.stick_to_ground = true;
        t.can_move_backward = true;
        t.close_enough_dist = 3.0;
        t
    }

    pub fn new_wheeled(name: String) -> Self { Self::new(name) }
    pub fn new_tracked(name: String) -> Self { Self::new(name) }
    pub fn new_hover(name: String) -> Self { Self::new(name) }
    pub fn new_thrust(name: String) -> Self { Self::new(name) }

    pub fn validate(&mut self) {
        if self.max_speed_damaged < 0.0 { self.max_speed_damaged = self.max_speed; }
        if self.max_turn_rate_damaged < 0.0 { self.max_turn_rate_damaged = self.max_turn_rate; }
        if self.acceleration_damaged < 0.0 { self.acceleration_damaged = self.acceleration; }
        if self.lift_damaged < 0.0 { self.lift_damaged = self.lift; }
        if self.appearance == LocomotorAppearance::Wings {
            if self.min_speed <= 0.0 { self.min_speed = 0.01; }
            if self.min_turn_speed <= 0.0 { self.min_turn_speed = 0.01; }
        }
        if self.appearance == LocomotorAppearance::Thrust {
            if self.max_speed <= 0.0 { self.max_speed = 0.01; }
            if self.max_speed_damaged <= 0.0 { self.max_speed_damaged = 0.01; }
            if self.min_speed <= 0.0 { self.min_speed = 0.01; }
        }
        if self.wander_length_factor.abs() < 1.0e-6 { self.wander_length_factor = 1.0; }
    }
}
