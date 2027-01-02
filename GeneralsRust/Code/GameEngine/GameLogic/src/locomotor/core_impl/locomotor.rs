#[derive(Debug, Clone)]
pub(crate) struct ActivePath {
    pub(crate) waypoints: Vec<Coord3D>,
    pub(crate) current_waypoint: usize,
    pub(crate) distance_to_waypoint: Real,
    pub(crate) total_distance: Real,
    pub(crate) distance_traveled: Real,
    pub(crate) start_frame: u32,
}

impl ActivePath {
}

#[derive(Debug, Clone)]
pub(crate) struct Locomotor {
    pub(crate) template: Arc<LocomotorTemplate>,
    max_speed: Real,
    max_lift: Real,
    max_braking: Real,
    pub(crate) preferred_height: Real,
    pub(crate) preferred_height_damping: Real,
    close_enough_dist: Real,
    pub(crate) active_path: Option<ActivePath>,
    flags: u32,
}

const FLAG_MOVING_BACKWARDS: u32 = 1 << 7;

impl Locomotor {

    pub(crate) fn get_max_speed_for_condition(&self, condition: BodyDamageType) -> Real {
        let speed = if loco_is_condition_better(condition, movement_penalty_damage_state()) {
            self.template.max_speed
        } else {
            heal_damaged_stat(self.template.max_speed_damaged, self.template.max_speed)
        };
        speed.min(self.max_speed)
    }

    pub(crate) fn get_legal_surfaces(&self) -> LocomotorSurfaceTypeMask { self.template.surfaces }

    pub(crate) fn is_moving_backwards(&self) -> bool { (self.flags & FLAG_MOVING_BACKWARDS) != 0 }
}
