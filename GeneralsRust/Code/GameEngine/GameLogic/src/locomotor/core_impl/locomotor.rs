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

impl Locomotor {
}
