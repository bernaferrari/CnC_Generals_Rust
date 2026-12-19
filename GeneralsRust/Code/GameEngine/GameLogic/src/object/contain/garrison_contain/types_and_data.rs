/// Configuration data for GarrisonContain module
#[derive(Debug, Clone)]
pub struct GarrisonContainModuleData {
    /// Configuration from parent OpenContain
    pub base: super::OpenContainModuleData,
    /// Whether to heal contained objects
    pub do_heal_objects: bool,
    /// Number of frames for full heal
    pub frames_for_full_heal: f32,
    /// Whether this is a mobile garrison
    pub mobile_garrison: bool,
    /// Whether immune to clear building attacks (toxins/fire)
    pub immune_to_clear_building_attacks: bool,
    /// Whether this is an enclosing container
    pub is_enclosing_container: bool,
    /// Initial roster of units
    pub initial_roster: InitialRoster,
}

impl Default for GarrisonContainModuleData {
    fn default() -> Self {
        let mut base = super::OpenContainModuleData::default();
        base.allow_inside_kind_of = KindOf::Infantry.cpp_mask();

        Self {
            base,
            do_heal_objects: false,
            frames_for_full_heal: 1.0,
            mobile_garrison: false,
            immune_to_clear_building_attacks: false,
            is_enclosing_container: true, // Sensible default for garrison containers
            initial_roster: Default::default(),
        }
    }
}

impl GarrisonContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            super::open_contain::OPEN_CONTAIN_FIELDS,
            GARRISON_CONTAIN_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        super::parse_with_fields_allow_unknown(config, self, GARRISON_CONTAIN_FIELDS)
    }
}

impl ContainerIniParse for GarrisonContainModuleData {
    fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        GarrisonContainModuleData::parse_from_config(self, config)
    }
}

fn parse_mobile_garrison(
    _ini: &mut INI,
    data: &mut GarrisonContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.mobile_garrison = INI::parse_bool(token)?;
    Ok(())
}

fn parse_heal_objects(
    _ini: &mut INI,
    data: &mut GarrisonContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.do_heal_objects = INI::parse_bool(token)?;
    Ok(())
}

fn parse_time_for_full_heal(
    _ini: &mut INI,
    data: &mut GarrisonContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.frames_for_full_heal = super::parse_duration_frames_real(token)?;
    Ok(())
}

fn parse_initial_roster(
    _ini: &mut INI,
    data: &mut GarrisonContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.initial_roster = InitialRoster::parse_from_tokens(tokens)?;
    Ok(())
}

fn parse_immune_to_clear_building_attacks(
    _ini: &mut INI,
    data: &mut GarrisonContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.immune_to_clear_building_attacks = INI::parse_bool(token)?;
    Ok(())
}

fn parse_is_enclosing_container(
    _ini: &mut INI,
    data: &mut GarrisonContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.is_enclosing_container = INI::parse_bool(token)?;
    Ok(())
}

const GARRISON_CONTAIN_FIELDS: &[FieldParse<GarrisonContainModuleData>] = &[
    FieldParse {
        token: "MobileGarrison",
        parse: parse_mobile_garrison,
    },
    FieldParse {
        token: "HealObjects",
        parse: parse_heal_objects,
    },
    FieldParse {
        token: "TimeForFullHeal",
        parse: parse_time_for_full_heal,
    },
    FieldParse {
        token: "InitialRoster",
        parse: parse_initial_roster,
    },
    FieldParse {
        token: "ImmuneToClearBuildingAttacks",
        parse: parse_immune_to_clear_building_attacks,
    },
    FieldParse {
        token: "IsEnclosingContainer",
        parse: parse_is_enclosing_container,
    },
];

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
