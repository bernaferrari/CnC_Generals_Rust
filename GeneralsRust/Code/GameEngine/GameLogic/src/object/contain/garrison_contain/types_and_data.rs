pub use generals_sim::object::contain_data::GarrisonContainModuleData;

impl ContainerIniParse for GarrisonContainModuleData {
    fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        GarrisonContainModuleData::parse_from_config(self, config)
    }
}

/// Garrison point condition types
#[derive(Debug, Clone, Copy)]
pub enum GarrisonPointCondition {
    Pristine = 0,
    Damaged = 1,
    ReallyDamaged = 2,
}

/// Garrison point data for tracking occupants
#[derive(Debug)]
pub struct GarrisonPointData {
    /// Occupant object id (INVALID_ID if empty).
    pub object_id: ObjectID,
    /// Current target id (INVALID_ID if none).
    pub target_id: ObjectID,
    /// Frame when placed at this garrison point
    pub place_frame: u32,
    /// Last frame effects were fired
    pub last_effect_frame: u32,
    /// Effect drawable for gun barrels and muzzle flash
    pub effect: Option<Arc<RwLock<Drawable>>>,
    /// Drawable ID for save/load post-process
    pub effect_id: Option<u32>,
}

impl Default for GarrisonPointData {
    fn default() -> Self {
        Self {
            object_id: INVALID_ID,
            target_id: INVALID_ID,
            place_frame: 0,
            last_effect_frame: 0,
            effect: None,
            effect_id: None,
        }
    }
}

/// Station point data for pre-assigned positions
#[derive(Debug, Clone)]
pub struct StationPointData {
    pub occupant_id: Option<ObjectId>,
    pub position: Coord3D,
}

/// Evacuation disposition types
#[derive(Debug, Clone, Copy)]
pub enum EvacDisposition {
    Invalid,
    ToLeft,
    ToRight,
    BurstFromCenter,
}

/// Live-host bridge for `NAMED_SET_EVAC_LEFT_OR_RIGHT`. Leftover contain is
/// never the player path; campaign scripts write this map so host evac can
/// honor EVAC_TO_LEFT / EVAC_TO_RIGHT.
/// C++ ScriptActions SET_EVAC_LEFT_OR_RIGHT store on the driving world's
/// map (`owner` comes from that world, never from the published one).
pub fn record_named_evac_disposition(
    owner: &std::sync::Mutex<std::collections::HashMap<String, u32>>,
    name: &str,
    disposition: u32,
) {
    if let Ok(mut map) = owner.lock() {
        map.insert(name.to_ascii_lowercase(), disposition);
    }
}

pub fn named_evac_disposition(
    owner: &std::sync::Mutex<std::collections::HashMap<String, u32>>,
    name: &str,
) -> Option<u32> {
    owner
        .lock()
        .ok()?
        .get(&name.to_ascii_lowercase())
        .copied()
}

/// Garrison contain module - handles garrisoned unit containment
#[derive(Debug)]
pub struct GarrisonContain {
    /// Base functionality from OpenContain
    pub base: OpenContain,
    module_data: ModuleDataView<GarrisonContainModuleData>,
    /// Original team before garrison
    original_team: Option<Weak<RwLock<Team>>>,
    /// Garrison point data array
    garrison_point_data: [GarrisonPointData; MAX_GARRISON_POINTS],
    /// Number of garrison points currently in use
    garrison_points_in_use: usize,
    /// Garrison point positions for different damage states
    garrison_points: [[Coord3D; MAX_GARRISON_POINTS]; MAX_GARRISON_POINT_CONDITIONS],
    /// Exit rally point
    exit_rally_point: Coord3D,
    /// Station point list for pre-assigned positions
    station_point_list: Vec<StationPointData>,
    /// Whether station garrison points are initialized
    station_garrison_points_initialized: bool,
    /// Whether garrison points are initialized
    garrison_points_initialized: bool,
    /// Whether to hide garrisoned state from non-allies
    hide_garrisoned_state_from_non_allies: bool,
    /// Whether rally point is valid
    rally_valid: bool,
    /// Evacuation disposition
    evac_disposition: EvacDisposition,
    /// Reference to the owning object
    object_id: ObjectID,
}
