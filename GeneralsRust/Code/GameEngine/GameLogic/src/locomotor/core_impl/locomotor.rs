#[derive(Debug, Clone)]
pub struct ActivePath {
    pub waypoints: Vec<Coord3D>,
    pub current_waypoint: usize,
    pub distance_to_waypoint: Real,
    pub total_distance: Real,
    pub distance_traveled: Real,
    pub start_frame: u32,
}

impl ActivePath {
    pub fn new(waypoints: Vec<Coord3D>, start_frame: u32) -> Self {
        Self {
            waypoints,
            current_waypoint: 0,
            distance_to_waypoint: 0.0,
            total_distance: 0.0,
            distance_traveled: 0.0,
            start_frame,
        }
    }
    pub fn current_target(&self) -> Option<Coord3D> { self.waypoints.get(self.current_waypoint).copied() }
    pub fn advance_waypoint(&mut self) -> bool { false }
    pub fn distance_remaining(&self) -> Real { 0.0 }
    pub fn set_last_waypoint(&mut self, _waypoint: Coord3D) {}
}

#[derive(Debug, Clone)]
pub struct Locomotor {
    pub template: Arc<LocomotorTemplate>,
    max_speed: Real,
    max_turn_rate: Real,
    max_accel: Real,
    max_lift: Real,
    max_braking: Real,
    pub preferred_height: Real,
    pub preferred_height_damping: Real,
    close_enough_dist: Real,
    pub active_path: Option<ActivePath>,
    flags: u32,
}

const FLAG_IS_BRAKING: u32 = 1 << 0;
const FLAG_ALLOW_INVALID_POS: u32 = 1 << 1;
const FLAG_PRECISE_Z_POS: u32 = 1 << 3;
const FLAG_NO_SLOW_DOWN: u32 = 1 << 4;
const FLAG_ULTRA_ACCURATE: u32 = 1 << 6;
const FLAG_MOVING_BACKWARDS: u32 = 1 << 7;
const FLAG_CLIMBING: u32 = 1 << 9;
const FLAG_CLOSE_ENOUGH_3D: u32 = 1 << 10;
const FLAG_OFFSET_INCREASING: u32 = 1 << 11;

impl Locomotor {
    pub fn new(template: Arc<LocomotorTemplate>) -> Self {
        Self {
            max_speed: template.max_speed,
            max_turn_rate: template.max_turn_rate,
            max_accel: template.acceleration,
            max_lift: template.lift,
            max_braking: LOCO_BIGNUM,
            preferred_height: template.preferred_height,
            preferred_height_damping: template.preferred_height_damping,
            close_enough_dist: template.close_enough_dist,
            active_path: None,
            flags: if template.is_close_enough_dist_3d { FLAG_CLOSE_ENOUGH_3D } else { 0 },
            template,
        }
    }

    pub fn get_max_speed_for_condition(&self, condition: BodyDamageType) -> Real {
        let speed = if loco_is_condition_better(condition, movement_penalty_damage_state()) {
            self.template.max_speed
        } else {
            heal_damaged_stat(self.template.max_speed_damaged, self.template.max_speed)
        };
        speed.min(self.max_speed)
    }

    pub fn get_max_turn_rate(&self, condition: BodyDamageType) -> Real {
        let turn = if loco_is_condition_better(condition, movement_penalty_damage_state()) {
            self.template.max_turn_rate
        } else {
            heal_damaged_stat(self.template.max_turn_rate_damaged, self.template.max_turn_rate)
        };
        turn.min(self.max_turn_rate)
    }

    pub fn get_max_acceleration(&self, condition: BodyDamageType) -> Real {
        let accel = if loco_is_condition_better(condition, movement_penalty_damage_state()) {
            self.template.acceleration
        } else {
            heal_damaged_stat(self.template.acceleration_damaged, self.template.acceleration)
        };
        accel.min(self.max_accel)
    }

    pub fn get_max_lift(&self, condition: BodyDamageType) -> Real {
        let lift = if loco_is_condition_better(condition, movement_penalty_damage_state()) {
            self.template.lift
        } else {
            heal_damaged_stat(self.template.lift_damaged, self.template.lift)
        };
        lift.min(self.max_lift)
    }

    pub fn get_braking(&self) -> Real {
        if self.template.braking > self.max_braking { self.max_braking } else { self.template.braking }
    }

    pub fn get_appearance(&self) -> LocomotorAppearance { self.template.appearance }
    pub fn is_close_enough_dist_3d(&self) -> Bool { (self.flags & FLAG_CLOSE_ENOUGH_3D) != 0 }
    pub fn get_legal_surfaces(&self) -> LocomotorSurfaceTypeMask { self.template.surfaces }
    pub fn get_template_name(&self) -> &str { &self.template.name }
    pub fn start_move(&mut self) {}
    pub fn clear_path(&mut self) { self.active_path = None; }

    fn set_flag(&mut self, flag: u32, enable: bool) {
        if enable { self.flags |= flag; } else { self.flags &= !flag; }
    }
    pub fn is_braking(&self) -> bool { (self.flags & FLAG_IS_BRAKING) != 0 }
    pub fn is_moving_backwards(&self) -> bool { (self.flags & FLAG_MOVING_BACKWARDS) != 0 }
    pub fn is_climbing(&self) -> bool { (self.flags & FLAG_CLIMBING) != 0 }
    pub fn is_offset_increasing(&self) -> bool { (self.flags & FLAG_OFFSET_INCREASING) != 0 }
    pub fn set_max_speed(&mut self, speed: Real) { self.max_speed = speed; }
    pub fn set_max_turn_rate(&mut self, rate: Real) { self.max_turn_rate = rate; }
    pub fn set_max_acceleration(&mut self, accel: Real) { self.max_accel = accel; }
    pub fn set_max_lift(&mut self, lift: Real) { self.max_lift = lift; }
    pub fn set_preferred_height(&mut self, height: Real) { self.preferred_height = height; }
    pub fn set_close_enough_dist(&mut self, dist: Real) { self.close_enough_dist = dist; }
    pub fn get_close_enough_dist(&self) -> Real { self.close_enough_dist }
    pub fn set_precise_z_pos(&mut self, enable: bool) { self.set_flag(FLAG_PRECISE_Z_POS, enable); }
    pub fn set_no_slow_down(&mut self, enable: bool) { self.set_flag(FLAG_NO_SLOW_DOWN, enable); }
    pub fn set_allow_invalid_position(&mut self, enable: bool) { self.set_flag(FLAG_ALLOW_INVALID_POS, enable); }
    pub fn is_allowing_invalid_positions(&self) -> bool { (self.flags & FLAG_ALLOW_INVALID_POS) != 0 }
    pub fn set_ultra_accurate(&mut self, enable: bool) { self.set_flag(FLAG_ULTRA_ACCURATE, enable); }
    pub fn uses_precise_z_pos(&self) -> bool { (self.flags & FLAG_PRECISE_Z_POS) != 0 }
    pub fn no_slow_down_approaching_dest(&self) -> bool { (self.flags & FLAG_NO_SLOW_DOWN) != 0 }
    pub fn allows_invalid_position(&self) -> bool { (self.flags & FLAG_ALLOW_INVALID_POS) != 0 }
    pub fn is_ultra_accurate(&self) -> bool { (self.flags & FLAG_ULTRA_ACCURATE) != 0 }
}
