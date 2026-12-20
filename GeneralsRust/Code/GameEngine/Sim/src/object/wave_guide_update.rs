//! Authored module data for `WaveGuideUpdate`.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::Real;

/// Module data for WaveGuideUpdate.
#[derive(Clone, Debug, Default)]
pub struct WaveGuideUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub wave_delay: Real,
    pub y_size: Real,
    pub linear_wave_spacing: Real,
    pub wave_bend_magnitude: Real,
    pub water_velocity: Real,
    pub preferred_height: Real,
    pub shoreline_effect_distance: Real,
    pub damage_radius: Real,
    pub damage_amount: Real,
    pub topple_force: Real,
    pub random_splash_sound: String,
    pub random_splash_sound_frequency: i32,
    pub bridge_particle: Option<AsciiString>,
    pub bridge_particle_angle_fudge: Real,
    pub looping_sound: String,
}

impl ModuleData for WaveGuideUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl WaveGuideUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, WAVE_GUIDE_UPDATE_FIELDS)
    }
}

pub fn parse_duration_real(tokens: &[&str]) -> Result<Real, INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    INI::parse_duration_real(tokens[0])
}

fn parse_real(tokens: &[&str]) -> Result<Real, INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    INI::parse_real(tokens[0])
}

fn parse_int(tokens: &[&str]) -> Result<i32, INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    tokens[0].parse().map_err(|_| INIError::InvalidData)
}

fn parse_wave_delay(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.wave_delay = parse_duration_real(tokens)?;
    Ok(())
}

fn parse_y_size(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.y_size = parse_real(tokens)?;
    Ok(())
}

fn parse_linear_wave_spacing(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.linear_wave_spacing = parse_real(tokens)?;
    Ok(())
}

fn parse_wave_bend_magnitude(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.wave_bend_magnitude = parse_real(tokens)?;
    Ok(())
}

fn parse_water_velocity(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_real(tokens)?;
    data.water_velocity = INI::convert_velocity_secs_to_frames(value);
    Ok(())
}

fn parse_preferred_height(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.preferred_height = parse_real(tokens)?;
    Ok(())
}

fn parse_shoreline_effect_distance(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.shoreline_effect_distance = parse_real(tokens)?;
    Ok(())
}

fn parse_damage_radius(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.damage_radius = parse_real(tokens)?;
    Ok(())
}

fn parse_damage_amount(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.damage_amount = parse_real(tokens)?;
    Ok(())
}

fn parse_topple_force(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.topple_force = parse_real(tokens)?;
    Ok(())
}

fn parse_random_splash_sound(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    if tokens[0].eq_ignore_ascii_case("NONE") {
        data.random_splash_sound.clear();
    } else {
        data.random_splash_sound = tokens[0].to_string();
    }
    Ok(())
}

fn parse_random_splash_sound_frequency(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.random_splash_sound_frequency = parse_int(tokens)?;
    Ok(())
}

fn parse_bridge_particle(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    if tokens[0].eq_ignore_ascii_case("NONE") {
        data.bridge_particle = None;
    } else {
        data.bridge_particle = Some(AsciiString::from(tokens[0]));
    }
    Ok(())
}

fn parse_bridge_particle_angle_fudge(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    data.bridge_particle_angle_fudge = INI::parse_angle_real(tokens[0])?;
    Ok(())
}

fn parse_looping_sound(
    _ini: &mut INI,
    data: &mut WaveGuideUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    if tokens[0].eq_ignore_ascii_case("NONE") {
        data.looping_sound.clear();
    } else {
        data.looping_sound = tokens[0].to_string();
    }
    Ok(())
}

const WAVE_GUIDE_UPDATE_FIELDS: &[FieldParse<WaveGuideUpdateModuleData>] = &[
    FieldParse {
        token: "WaveDelay",
        parse: parse_wave_delay,
    },
    FieldParse {
        token: "YSize",
        parse: parse_y_size,
    },
    FieldParse {
        token: "LinearWaveSpacing",
        parse: parse_linear_wave_spacing,
    },
    FieldParse {
        token: "WaveBendMagnitude",
        parse: parse_wave_bend_magnitude,
    },
    FieldParse {
        token: "WaterVelocity",
        parse: parse_water_velocity,
    },
    FieldParse {
        token: "PreferredHeight",
        parse: parse_preferred_height,
    },
    FieldParse {
        token: "ShorelineEffectDistance",
        parse: parse_shoreline_effect_distance,
    },
    FieldParse {
        token: "DamageRadius",
        parse: parse_damage_radius,
    },
    FieldParse {
        token: "DamageAmount",
        parse: parse_damage_amount,
    },
    FieldParse {
        token: "ToppleForce",
        parse: parse_topple_force,
    },
    FieldParse {
        token: "RandomSplashSound",
        parse: parse_random_splash_sound,
    },
    FieldParse {
        token: "RandomSplashSoundFrequency",
        parse: parse_random_splash_sound_frequency,
    },
    FieldParse {
        token: "BridgeParticle",
        parse: parse_bridge_particle,
    },
    FieldParse {
        token: "BridgeParticleAngleFudge",
        parse: parse_bridge_particle_angle_fudge,
    },
    FieldParse {
        token: "LoopingSound",
        parse: parse_looping_sound,
    },
];
