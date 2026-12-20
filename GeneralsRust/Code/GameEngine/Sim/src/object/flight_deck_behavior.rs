//! Authored module data for FlightDeckBehavior.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::ai_update_data::{AI_UPDATE_FIELDS, AIUpdateModuleData};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use std::any::Any;

/// Maximum number of runways supported.
pub const MAX_RUNWAYS: usize = 2;

/// Runway definition structure.
#[derive(Debug, Clone)]
pub struct RunwayDefinition {
    /// Bone names for parking spaces
    pub spaces_bone_names: Vec<String>,
    /// Bone names for taxi areas
    pub taxi_bone_names: Vec<String>,
    /// Bone names for creation points
    pub creation_bone_names: Vec<String>,
    /// Takeoff bone names (start and end)
    pub takeoff_bone_names: [String; 2],
    /// Landing bone names (start and end)
    pub landing_bone_names: [String; 2],
    /// Catapult particle system template
    pub catapult_particle_system: Option<String>,
}

impl Default for RunwayDefinition {
    fn default() -> Self {
        Self {
            spaces_bone_names: Vec::new(),
            taxi_bone_names: Vec::new(),
            creation_bone_names: Vec::new(),
            takeoff_bone_names: [String::new(), String::new()],
            landing_bone_names: [String::new(), String::new()],
            catapult_particle_system: None,
        }
    }
}

/// Configuration data for flight deck behavior.
#[derive(Debug, Clone)]
pub struct FlightDeckBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Fields inherited from AIUpdateModuleData by the original flight deck.
    pub ai_base: AIUpdateModuleData,
    /// Runway definitions
    pub runway_info: [RunwayDefinition; MAX_RUNWAYS],
    /// Thing template name for creating aircraft
    pub thing_template_name: String,
    /// Amount of healing provided per frame
    pub heal_amount: f32,
    /// Approach height for landing aircraft
    pub approach_height: f32,
    /// Landing deck height offset
    pub landing_deck_height_offset: f32,
    /// Number of rows (spaces per runway)
    pub num_rows: i32,
    /// Number of columns (runways)
    pub num_cols: i32,
    /// Frames for cleanup operations
    pub cleanup_frames: u32,
    /// Frames for human follow operations
    pub human_follow_frames: u32,
    /// Frames for replacement operations
    pub replacement_frames: u32,
    /// Frames for docking animation
    pub dock_animation_frames: u32,
    /// Frames between launch waves
    pub launch_wave_frames: u32,
    /// Frames for launch ramp operations
    pub launch_ramp_frames: u32,
    /// Frames for lowering ramp
    pub lower_ramp_frames: u32,
    /// Frames for catapult firing
    pub catapult_fire_frames: u32,
}

impl Default for FlightDeckBehaviorModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            ai_base: AIUpdateModuleData::default(),
            runway_info: [RunwayDefinition::default(), RunwayDefinition::default()],
            thing_template_name: String::new(),
            heal_amount: 0.0,
            approach_height: 0.0,
            landing_deck_height_offset: 0.0,
            num_rows: 0,
            num_cols: 0,
            cleanup_frames: 0,
            human_follow_frames: 0,
            replacement_frames: 0,
            dock_animation_frames: 0,
            launch_wave_frames: 0,
            launch_ramp_frames: 0,
            lower_ramp_frames: 0,
            catapult_fire_frames: 0,
        }
    }
}

impl ModuleData for FlightDeckBehaviorModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn ai_update_data(&self) -> Option<&AIUpdateModuleData> {
        Some(&self.ai_base)
    }
}

impl FlightDeckBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.ai_base,
            AI_UPDATE_FIELDS,
            FLIGHT_DECK_BEHAVIOR_FIELDS,
        )
    }
}

fn parse_int_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(i32),
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    setter(INI::parse_int(token)?);
    Ok(())
}

fn parse_real_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(f32),
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    setter(INI::parse_real(token)?);
    Ok(())
}

fn parse_duration_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(u32),
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    setter(INI::parse_duration_unsigned_int(token)?);
    Ok(())
}

fn parse_string_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(String),
    tokens: &[&str],
) -> Result<(), INIError> {
    let joined = tokens.join(" ");
    setter(INI::parse_ascii_string(&joined)?);
    Ok(())
}

fn parse_string_vector_field(
    _ini: &mut INI,
    target: &mut Vec<String>,
    tokens: &[&str],
) -> Result<(), INIError> {
    target.clear();
    for token in tokens {
        target.push(INI::parse_ascii_string(token)?);
    }
    Ok(())
}

fn parse_runway_strip_field(
    _ini: &mut INI,
    target: &mut [String; 2],
    tokens: &[&str],
) -> Result<(), INIError> {
    let start = tokens.first().ok_or(INIError::InvalidData)?;
    let end = tokens.get(1).ok_or(INIError::InvalidData)?;
    target[0] = INI::parse_ascii_string(start)?;
    target[1] = INI::parse_ascii_string(end)?;
    Ok(())
}

fn parse_runway_spaces_1(
    ini: &mut INI,
    data: &mut FlightDeckBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_string_vector_field(ini, &mut data.runway_info[0].spaces_bone_names, tokens)
}

fn parse_runway_taxi_1(
    ini: &mut INI,
    data: &mut FlightDeckBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_string_vector_field(ini, &mut data.runway_info[0].taxi_bone_names, tokens)
}

fn parse_runway_creation_1(
    ini: &mut INI,
    data: &mut FlightDeckBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_string_vector_field(ini, &mut data.runway_info[0].creation_bone_names, tokens)
}

fn parse_runway_takeoff_1(
    ini: &mut INI,
    data: &mut FlightDeckBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_runway_strip_field(ini, &mut data.runway_info[0].takeoff_bone_names, tokens)
}

fn parse_runway_landing_1(
    ini: &mut INI,
    data: &mut FlightDeckBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_runway_strip_field(ini, &mut data.runway_info[0].landing_bone_names, tokens)
}

fn parse_runway_catapult_1(
    _ini: &mut INI,
    data: &mut FlightDeckBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let joined = tokens.join(" ");
    let name = INI::parse_ascii_string(&joined)?;
    data.runway_info[0].catapult_particle_system = Some(name);
    Ok(())
}

fn parse_runway_spaces_2(
    ini: &mut INI,
    data: &mut FlightDeckBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_string_vector_field(ini, &mut data.runway_info[1].spaces_bone_names, tokens)
}

fn parse_runway_taxi_2(
    ini: &mut INI,
    data: &mut FlightDeckBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_string_vector_field(ini, &mut data.runway_info[1].taxi_bone_names, tokens)
}

fn parse_runway_creation_2(
    ini: &mut INI,
    data: &mut FlightDeckBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_string_vector_field(ini, &mut data.runway_info[1].creation_bone_names, tokens)
}

fn parse_runway_takeoff_2(
    ini: &mut INI,
    data: &mut FlightDeckBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_runway_strip_field(ini, &mut data.runway_info[1].takeoff_bone_names, tokens)
}

fn parse_runway_landing_2(
    ini: &mut INI,
    data: &mut FlightDeckBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_runway_strip_field(ini, &mut data.runway_info[1].landing_bone_names, tokens)
}

fn parse_runway_catapult_2(
    _ini: &mut INI,
    data: &mut FlightDeckBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let joined = tokens.join(" ");
    let name = INI::parse_ascii_string(&joined)?;
    data.runway_info[1].catapult_particle_system = Some(name);
    Ok(())
}

const FLIGHT_DECK_BEHAVIOR_FIELDS: &[FieldParse<FlightDeckBehaviorModuleData>] = &[
    FieldParse {
        token: "NumRunways",
        parse: |ini, data, tokens| parse_int_field(ini, &mut |v| data.num_cols = v, tokens),
    },
    FieldParse {
        token: "NumSpacesPerRunway",
        parse: |ini, data, tokens| parse_int_field(ini, &mut |v| data.num_rows = v, tokens),
    },
    FieldParse {
        token: "Runway1Spaces",
        parse: parse_runway_spaces_1,
    },
    FieldParse {
        token: "Runway1Takeoff",
        parse: parse_runway_takeoff_1,
    },
    FieldParse {
        token: "Runway1Landing",
        parse: parse_runway_landing_1,
    },
    FieldParse {
        token: "Runway1Taxi",
        parse: parse_runway_taxi_1,
    },
    FieldParse {
        token: "Runway1Creation",
        parse: parse_runway_creation_1,
    },
    FieldParse {
        token: "Runway1CatapultSystem",
        parse: parse_runway_catapult_1,
    },
    FieldParse {
        token: "Runway2Spaces",
        parse: parse_runway_spaces_2,
    },
    FieldParse {
        token: "Runway2Takeoff",
        parse: parse_runway_takeoff_2,
    },
    FieldParse {
        token: "Runway2Landing",
        parse: parse_runway_landing_2,
    },
    FieldParse {
        token: "Runway2Taxi",
        parse: parse_runway_taxi_2,
    },
    FieldParse {
        token: "Runway2Creation",
        parse: parse_runway_creation_2,
    },
    FieldParse {
        token: "Runway2CatapultSystem",
        parse: parse_runway_catapult_2,
    },
    FieldParse {
        token: "ApproachHeight",
        parse: |ini, data, tokens| parse_real_field(ini, &mut |v| data.approach_height = v, tokens),
    },
    FieldParse {
        token: "LandingDeckHeightOffset",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.landing_deck_height_offset = v, tokens)
        },
    },
    FieldParse {
        token: "HealAmountPerSecond",
        parse: |ini, data, tokens| parse_real_field(ini, &mut |v| data.heal_amount = v, tokens),
    },
    FieldParse {
        token: "ParkingCleanupPeriod",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.cleanup_frames = v, tokens)
        },
    },
    FieldParse {
        token: "HumanFollowPeriod",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.human_follow_frames = v, tokens)
        },
    },
    FieldParse {
        token: "PayloadTemplate",
        parse: |ini, data, tokens| {
            parse_string_field(ini, &mut |v| data.thing_template_name = v, tokens)
        },
    },
    FieldParse {
        token: "ReplacementDelay",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.replacement_frames = v, tokens)
        },
    },
    FieldParse {
        token: "DockAnimationDelay",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.dock_animation_frames = v, tokens)
        },
    },
    FieldParse {
        token: "LaunchWaveDelay",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.launch_wave_frames = v, tokens)
        },
    },
    FieldParse {
        token: "LaunchRampDelay",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.launch_ramp_frames = v, tokens)
        },
    },
    FieldParse {
        token: "LowerRampDelay",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.lower_ramp_frames = v, tokens)
        },
    },
    FieldParse {
        token: "CatapultFireDelay",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.catapult_fire_frames = v, tokens)
        },
    },
];
