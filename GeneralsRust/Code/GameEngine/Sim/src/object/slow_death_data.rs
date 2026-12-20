//! Shared authored module data for `SlowDeathBehavior` and its four derived
//! slow-death module-data types moved from
//! `GameLogic/src/object/behavior/{slow_death_behavior,battle_bus_slow_death_behavior,jet_slow_death_behavior,helicopter_slow_death_behavior,neutron_missile_slow_death_update}.rs`.

use crate::damage::flag_parsing::{
    parse_death_type_flags_tokens, parse_veterancy_level_flags_tokens,
};
use crate::object::die_module_data::{DieMuxData, parse_object_status_mask_tokens};
use game_engine::common::ini::ini_fx_list::get_fx_list_store;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{BaseModuleData, ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Byte, Coord3D, Int, Real, UnsignedInt};
use std::any::Any;

// =================================================================================================
// SlowDeathBehaviorModuleData
// =================================================================================================

/// Slow death phase types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlowDeathPhaseType {
    Initial = 0,
    Midpoint,
    Final,
}

impl SlowDeathPhaseType {
    pub const COUNT: usize = 3;

    pub fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(SlowDeathPhaseType::Initial),
            1 => Some(SlowDeathPhaseType::Midpoint),
            2 => Some(SlowDeathPhaseType::Final),
            _ => None,
        }
    }

    pub fn to_index(self) -> usize {
        self as usize
    }
}

/// Module data for `SlowDeathBehavior`.
#[derive(Debug, Clone)]
pub struct SlowDeathBehaviorModuleData {
    // The one inherited Behavior metadata owner, shared by SlowDeath subclasses.
    pub base: BaseModuleData,
    pub die_mux_data: DieMuxData,
    pub sink_rate: Real,
    pub probability_modifier: Int,
    pub modifier_bonus_per_overkill_percent: Real,
    pub sink_delay: UnsignedInt,
    pub sink_delay_variance: UnsignedInt,
    pub destruction_altitude: Real,
    pub destruction_delay: UnsignedInt,
    pub destruction_delay_variance: UnsignedInt,
    pub fx: [Vec<Option<String>>; SlowDeathPhaseType::COUNT],
    pub ocls: [Vec<Option<String>>; SlowDeathPhaseType::COUNT],
    pub weapons: [Vec<Option<String>>; SlowDeathPhaseType::COUNT],
    pub fling_force: Real,
    pub fling_force_variance: Real,
    pub fling_pitch: Real,
    pub fling_pitch_variance: Real,
    pub mask_of_loaded_effects: Byte,
}

impl ModuleData for SlowDeathBehaviorModuleData {
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Default for SlowDeathBehaviorModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl SlowDeathBehaviorModuleData {
    // Effect mask flags.
    pub const HAS_FX: u8 = 1;
    pub const HAS_OCL: u8 = 2;
    pub const HAS_WEAPON: u8 = 4;
    pub const HAS_NON_LOD_EFFECTS: u8 = Self::HAS_OCL | Self::HAS_WEAPON;

    pub fn new() -> Self {
        Self {
            base: BaseModuleData::new(),
            die_mux_data: DieMuxData::default(),
            sink_rate: 0.0,
            probability_modifier: 10,
            modifier_bonus_per_overkill_percent: 0.0,
            sink_delay: 0,
            sink_delay_variance: 0,
            destruction_delay: 0,
            destruction_delay_variance: 0,
            destruction_altitude: -10.0,
            fx: Default::default(),
            ocls: Default::default(),
            weapons: Default::default(),
            fling_force: 0.0,
            fling_force_variance: 0.0,
            fling_pitch: 0.0,
            fling_pitch_variance: 0.0,
            mask_of_loaded_effects: 0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SLOW_DEATH_BEHAVIOR_FIELDS)
    }

    pub fn has_non_lod_effects(&self) -> bool {
        (self.mask_of_loaded_effects & Self::HAS_NON_LOD_EFFECTS) != 0
    }
}

pub fn parse_duration_frames(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(token)
}

fn parse_slow_death_phase(token: &str) -> Option<SlowDeathPhaseType> {
    match token.to_ascii_uppercase().as_str() {
        "INITIAL" => Some(SlowDeathPhaseType::Initial),
        "MIDPOINT" => Some(SlowDeathPhaseType::Midpoint),
        "FINAL" => Some(SlowDeathPhaseType::Final),
        _ => None,
    }
}

fn optional_effect_name(name: &str) -> Option<String> {
    (!name.eq_ignore_ascii_case("None")).then(|| name.to_string())
}

pub fn parse_fx(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    // C++ SlowDeathBehavior.cpp:62-72 parseFX — push every token, including null
    // finds, so empty slots still occupy the random distribution.
    let phase_token = tokens.first().ok_or(INIError::InvalidData)?;
    let Some(phase) = parse_slow_death_phase(phase_token) else {
        return Err(INIError::InvalidData);
    };
    for token in tokens.iter().skip(1) {
        let name = token.trim();
        if name.is_empty() {
            continue;
        }
        let fx = if name.eq_ignore_ascii_case("None") {
            None
        } else {
            get_fx_list_store()
                .find_fx_list(name)
                .map(|definition| definition.name.as_str().to_string())
        };
        if fx.is_some() {
            data.mask_of_loaded_effects |= SlowDeathBehaviorModuleData::HAS_FX;
        }
        data.fx[phase.to_index()].push(fx);
    }
    Ok(())
}

pub fn parse_ocl(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    // C++ SlowDeathBehavior.cpp:76-86 parseOCL — null finds still occupy a slot.
    let phase_token = tokens.first().ok_or(INIError::InvalidData)?;
    let Some(phase) = parse_slow_death_phase(phase_token) else {
        return Err(INIError::InvalidData);
    };
    for token in tokens.iter().skip(1) {
        let name = token.trim();
        if name.is_empty() {
            continue;
        }
        let ocl = optional_effect_name(name);
        if ocl.is_some() {
            data.mask_of_loaded_effects |= SlowDeathBehaviorModuleData::HAS_OCL;
        }
        data.ocls[phase.to_index()].push(ocl);
    }
    Ok(())
}

pub fn parse_weapon(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    // C++ SlowDeathBehavior.cpp:90-100 parseWeapon — null finds still occupy a slot.
    let phase_token = tokens.first().ok_or(INIError::InvalidData)?;
    let Some(phase) = parse_slow_death_phase(phase_token) else {
        return Err(INIError::InvalidData);
    };
    for token in tokens.iter().skip(1) {
        let name = token.trim();
        if name.is_empty() {
            continue;
        }
        let weapon = optional_effect_name(name);
        if weapon.is_some() {
            data.mask_of_loaded_effects |= SlowDeathBehaviorModuleData::HAS_WEAPON;
        }
        data.weapons[phase.to_index()].push(weapon);
    }
    Ok(())
}

pub fn parse_sink_rate(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    // C++ SlowDeathBehavior.cpp:110 uses parseVelocityReal (units/second).
    data.sink_rate = INI::parse_velocity_real(token)?;
    Ok(())
}

pub fn parse_probability_modifier(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.probability_modifier = INI::parse_int(token)?;
    Ok(())
}

pub fn parse_modifier_bonus_per_overkill_percent(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.modifier_bonus_per_overkill_percent = INI::parse_percent_to_real(token)?;
    Ok(())
}

pub fn parse_sink_delay(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.sink_delay = parse_duration_frames(tokens)?;
    Ok(())
}

pub fn parse_sink_delay_variance(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.sink_delay_variance = parse_duration_frames(tokens)?;
    Ok(())
}

pub fn parse_destruction_delay(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.destruction_delay = parse_duration_frames(tokens)?;
    Ok(())
}

pub fn parse_destruction_delay_variance(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.destruction_delay_variance = parse_duration_frames(tokens)?;
    Ok(())
}

pub fn parse_destruction_altitude(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.destruction_altitude = INI::parse_real(token)?;
    Ok(())
}

pub fn parse_fling_force(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.fling_force = INI::parse_real(token)?;
    Ok(())
}

pub fn parse_fling_force_variance(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.fling_force_variance = INI::parse_real(token)?;
    Ok(())
}

pub fn parse_fling_pitch(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.fling_pitch = INI::parse_angle_real(token)?;
    Ok(())
}

pub fn parse_fling_pitch_variance(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.fling_pitch_variance = INI::parse_angle_real(token)?;
    Ok(())
}

pub fn parse_death_types(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.die_mux_data.death_types = parse_death_type_flags_tokens(tokens)?;
    Ok(())
}

pub fn parse_veterancy_levels(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.die_mux_data.veterancy_levels = parse_veterancy_level_flags_tokens(tokens)?;
    Ok(())
}

pub fn parse_exempt_status(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.die_mux_data.exempt_status = parse_object_status_mask_tokens(tokens)?;
    Ok(())
}

pub fn parse_required_status(
    _ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.die_mux_data.required_status = parse_object_status_mask_tokens(tokens)?;
    Ok(())
}

pub const SLOW_DEATH_BEHAVIOR_FIELDS: &[FieldParse<SlowDeathBehaviorModuleData>] = &[
    FieldParse {
        token: "SinkRate",
        parse: parse_sink_rate,
    },
    FieldParse {
        token: "ProbabilityModifier",
        parse: parse_probability_modifier,
    },
    FieldParse {
        token: "ModifierBonusPerOverkillPercent",
        parse: parse_modifier_bonus_per_overkill_percent,
    },
    FieldParse {
        token: "SinkDelay",
        parse: parse_sink_delay,
    },
    FieldParse {
        token: "SinkDelayVariance",
        parse: parse_sink_delay_variance,
    },
    FieldParse {
        token: "DestructionDelay",
        parse: parse_destruction_delay,
    },
    FieldParse {
        token: "DestructionDelayVariance",
        parse: parse_destruction_delay_variance,
    },
    FieldParse {
        token: "DestructionAltitude",
        parse: parse_destruction_altitude,
    },
    FieldParse {
        token: "FX",
        parse: parse_fx,
    },
    FieldParse {
        token: "OCL",
        parse: parse_ocl,
    },
    FieldParse {
        token: "Weapon",
        parse: parse_weapon,
    },
    FieldParse {
        token: "FlingForce",
        parse: parse_fling_force,
    },
    FieldParse {
        token: "FlingForceVariance",
        parse: parse_fling_force_variance,
    },
    FieldParse {
        token: "FlingPitch",
        parse: parse_fling_pitch,
    },
    FieldParse {
        token: "FlingPitchVariance",
        parse: parse_fling_pitch_variance,
    },
    FieldParse {
        token: "DeathTypes",
        parse: parse_death_types,
    },
    FieldParse {
        token: "VeterancyLevels",
        parse: parse_veterancy_levels,
    },
    FieldParse {
        token: "ExemptStatus",
        parse: parse_exempt_status,
    },
    FieldParse {
        token: "RequiredStatus",
        parse: parse_required_status,
    },
];

// =================================================================================================
// BattleBusSlowDeathBehaviorModuleData
// =================================================================================================

#[inline]
fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

pub fn parse_battle_bus_fx_ref(
    _ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
    assign: impl Fn(&mut BattleBusSlowDeathBehaviorModuleData, Option<String>),
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    if value.eq_ignore_ascii_case("NONE") {
        assign(data, None);
    } else {
        let fx = get_fx_list_store()
            .find_fx_list(value)
            .map(|definition| definition.name.as_str().to_string());
        if fx.is_none() {
            log::warn!("BattleBusSlowDeathBehavior: unresolved FXList '{}'", value);
        }
        assign(data, fx);
    }
    Ok(())
}

fn parse_battle_bus_ocl_ref(
    _ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
    assign: impl Fn(&mut BattleBusSlowDeathBehaviorModuleData, Option<String>),
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    assign(data, optional_effect_name(value));
    Ok(())
}

fn parse_fx_start_undeath_field(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_battle_bus_fx_ref(ini, data, tokens, |d, fx| d.fx_start_undeath = fx)
}

fn parse_ocl_start_undeath_field(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_battle_bus_ocl_ref(ini, data, tokens, |d, ocl| d.ocl_start_undeath = ocl)
}

fn parse_battle_bus_fx_hit_ground_field(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_battle_bus_fx_ref(ini, data, tokens, |d, fx| d.fx_hit_ground = fx)
}

fn parse_battle_bus_ocl_hit_ground_field(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_battle_bus_ocl_ref(ini, data, tokens, |d, ocl| d.ocl_hit_ground = ocl)
}

fn parse_throw_force_field(
    _ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.throw_force = INI::parse_real(value)?;
    Ok(())
}

fn parse_percent_damage_field(
    _ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.percent_damage_to_passengers = INI::parse_percent_to_real(value)?;
    Ok(())
}

fn parse_empty_hulk_delay_field(
    _ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.empty_hulk_destruction_delay = INI::parse_duration_unsigned_int(value)?;
    Ok(())
}

fn with_battle_bus_base_mut<F>(
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    f: F,
) -> Result<(), INIError>
where
    F: FnOnce(&mut SlowDeathBehaviorModuleData) -> Result<(), INIError>,
{
    f(&mut data.base)
}

fn parse_battle_bus_base_sink_rate(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_sink_rate(ini, base, tokens))
}

pub fn parse_battle_bus_base_probability_modifier(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_probability_modifier(ini, base, tokens))
}

fn parse_battle_bus_base_modifier_bonus_per_overkill_percent(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| {
        parse_modifier_bonus_per_overkill_percent(ini, base, tokens)
    })
}

fn parse_battle_bus_base_sink_delay(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_sink_delay(ini, base, tokens))
}

fn parse_battle_bus_base_sink_delay_variance(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_sink_delay_variance(ini, base, tokens))
}

fn parse_battle_bus_base_destruction_delay(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_destruction_delay(ini, base, tokens))
}

fn parse_battle_bus_base_destruction_delay_variance(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| {
        parse_destruction_delay_variance(ini, base, tokens)
    })
}

fn parse_battle_bus_base_destruction_altitude(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_destruction_altitude(ini, base, tokens))
}

fn parse_battle_bus_base_fx(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_fx(ini, base, tokens))
}

fn parse_battle_bus_base_ocl(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_ocl(ini, base, tokens))
}

fn parse_battle_bus_base_weapon(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_weapon(ini, base, tokens))
}

fn parse_battle_bus_base_fling_force(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_fling_force(ini, base, tokens))
}

fn parse_battle_bus_base_fling_force_variance(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_fling_force_variance(ini, base, tokens))
}

fn parse_battle_bus_base_fling_pitch(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_fling_pitch(ini, base, tokens))
}

fn parse_battle_bus_base_fling_pitch_variance(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_fling_pitch_variance(ini, base, tokens))
}

fn parse_battle_bus_base_death_types(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_death_types(ini, base, tokens))
}

fn parse_battle_bus_base_veterancy_levels(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_veterancy_levels(ini, base, tokens))
}

fn parse_battle_bus_base_exempt_status(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_exempt_status(ini, base, tokens))
}

fn parse_battle_bus_base_required_status(
    ini: &mut INI,
    data: &mut BattleBusSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    with_battle_bus_base_mut(data, |base| parse_required_status(ini, base, tokens))
}

const BATTLE_BUS_SLOW_DEATH_FIELDS: &[FieldParse<BattleBusSlowDeathBehaviorModuleData>] = &[
    FieldParse {
        token: "SinkRate",
        parse: parse_battle_bus_base_sink_rate,
    },
    FieldParse {
        token: "ProbabilityModifier",
        parse: parse_battle_bus_base_probability_modifier,
    },
    FieldParse {
        token: "ModifierBonusPerOverkillPercent",
        parse: parse_battle_bus_base_modifier_bonus_per_overkill_percent,
    },
    FieldParse {
        token: "SinkDelay",
        parse: parse_battle_bus_base_sink_delay,
    },
    FieldParse {
        token: "SinkDelayVariance",
        parse: parse_battle_bus_base_sink_delay_variance,
    },
    FieldParse {
        token: "DestructionDelay",
        parse: parse_battle_bus_base_destruction_delay,
    },
    FieldParse {
        token: "DestructionDelayVariance",
        parse: parse_battle_bus_base_destruction_delay_variance,
    },
    FieldParse {
        token: "DestructionAltitude",
        parse: parse_battle_bus_base_destruction_altitude,
    },
    FieldParse {
        token: "FX",
        parse: parse_battle_bus_base_fx,
    },
    FieldParse {
        token: "OCL",
        parse: parse_battle_bus_base_ocl,
    },
    FieldParse {
        token: "Weapon",
        parse: parse_battle_bus_base_weapon,
    },
    FieldParse {
        token: "FlingForce",
        parse: parse_battle_bus_base_fling_force,
    },
    FieldParse {
        token: "FlingForceVariance",
        parse: parse_battle_bus_base_fling_force_variance,
    },
    FieldParse {
        token: "FlingPitch",
        parse: parse_battle_bus_base_fling_pitch,
    },
    FieldParse {
        token: "FlingPitchVariance",
        parse: parse_battle_bus_base_fling_pitch_variance,
    },
    FieldParse {
        token: "DeathTypes",
        parse: parse_battle_bus_base_death_types,
    },
    FieldParse {
        token: "VeterancyLevels",
        parse: parse_battle_bus_base_veterancy_levels,
    },
    FieldParse {
        token: "ExemptStatus",
        parse: parse_battle_bus_base_exempt_status,
    },
    FieldParse {
        token: "RequiredStatus",
        parse: parse_battle_bus_base_required_status,
    },
    FieldParse {
        token: "FXStartUndeath",
        parse: parse_fx_start_undeath_field,
    },
    FieldParse {
        token: "OCLStartUndeath",
        parse: parse_ocl_start_undeath_field,
    },
    FieldParse {
        token: "FXHitGround",
        parse: parse_battle_bus_fx_hit_ground_field,
    },
    FieldParse {
        token: "OCLHitGround",
        parse: parse_battle_bus_ocl_hit_ground_field,
    },
    FieldParse {
        token: "ThrowForce",
        parse: parse_throw_force_field,
    },
    FieldParse {
        token: "PercentDamageToPassengers",
        parse: parse_percent_damage_field,
    },
    FieldParse {
        token: "EmptyHulkDestructionDelay",
        parse: parse_empty_hulk_delay_field,
    },
];

#[derive(Debug, Clone)]
pub struct BattleBusSlowDeathBehaviorModuleData {
    module_tag_name_key: NameKeyType,
    pub base: SlowDeathBehaviorModuleData,
    pub fx_start_undeath: Option<String>,
    pub ocl_start_undeath: Option<String>,
    pub fx_hit_ground: Option<String>,
    pub ocl_hit_ground: Option<String>,
    pub throw_force: Real,
    pub percent_damage_to_passengers: Real,
    pub empty_hulk_destruction_delay: UnsignedInt,
}

impl BattleBusSlowDeathBehaviorModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            base: SlowDeathBehaviorModuleData::new(),
            fx_start_undeath: None,
            ocl_start_undeath: None,
            fx_hit_ground: None,
            ocl_hit_ground: None,
            throw_force: 1.0,
            percent_damage_to_passengers: 0.0,
            empty_hulk_destruction_delay: 0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, BATTLE_BUS_SLOW_DEATH_FIELDS)
    }
}

impl Default for BattleBusSlowDeathBehaviorModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for BattleBusSlowDeathBehaviorModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

// =================================================================================================
// JetSlowDeathBehaviorModuleData
// =================================================================================================

fn token<'a>(tokens: &'a [&str]) -> Result<&'a str, INIError> {
    tokens.first().copied().ok_or(INIError::InvalidData)
}

fn parse_optional_name_slot(target: &mut Option<String>, tokens: &[&str]) -> Result<(), INIError> {
    *target = optional_effect_name(token(tokens)?);
    Ok(())
}

#[derive(Clone, Debug)]
pub struct JetSlowDeathBehaviorModuleData {
    // C++ JetSlowDeathBehaviorModuleData derives from SlowDeathBehaviorModuleData.
    pub base: SlowDeathBehaviorModuleData,
    pub fx_on_ground_death: Option<String>,
    pub ocl_on_ground_death: Option<String>,
    pub fx_initial_death: Option<String>,
    pub ocl_initial_death: Option<String>,
    pub delay_secondary_from_initial_death: UnsignedInt,
    pub fx_secondary: Option<String>,
    pub ocl_secondary: Option<String>,
    pub fx_hit_ground: Option<String>,
    pub ocl_hit_ground: Option<String>,
    pub delay_final_blow_up_from_hit_ground: UnsignedInt,
    pub fx_final_blow_up: Option<String>,
    pub ocl_final_blow_up: Option<String>,
    pub death_loop_sound: String,
    pub roll_rate: Real,
    pub roll_rate_delta: Real,
    pub pitch_rate: Real,
    pub fall_how_fast: Real,
}

impl Default for JetSlowDeathBehaviorModuleData {
    fn default() -> Self {
        Self {
            base: SlowDeathBehaviorModuleData::new(),
            fx_on_ground_death: None,
            ocl_on_ground_death: None,
            fx_initial_death: None,
            ocl_initial_death: None,
            delay_secondary_from_initial_death: 0,
            fx_secondary: None,
            ocl_secondary: None,
            fx_hit_ground: None,
            ocl_hit_ground: None,
            delay_final_blow_up_from_hit_ground: 0,
            fx_final_blow_up: None,
            ocl_final_blow_up: None,
            death_loop_sound: String::new(),
            roll_rate: 0.0,
            roll_rate_delta: 1.0,
            pitch_rate: 0.0,
            fall_how_fast: 0.0,
        }
    }
}

impl ModuleData for JetSlowDeathBehaviorModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        ModuleData::set_module_tag_name_key(&mut self.base, key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        ModuleData::get_module_tag_name_key(&self.base)
    }
}

impl JetSlowDeathBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        // C++ JetSlowDeathBehavior.cpp:63-108 adds the complete SlowDeath
        // table before Jet's fields, including the inherited DieMuxData fields.
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            SLOW_DEATH_BEHAVIOR_FIELDS,
            JET_SLOW_DEATH_FIELDS,
        )
    }
}

fn parse_jet_fx_on_ground_death(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.fx_on_ground_death, tokens)
}

fn parse_jet_ocl_on_ground_death(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.ocl_on_ground_death, tokens)
}

fn parse_jet_fx_initial_death(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.fx_initial_death, tokens)
}

fn parse_jet_ocl_initial_death(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.ocl_initial_death, tokens)
}

fn parse_jet_delay_secondary(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.delay_secondary_from_initial_death = INI::parse_duration_unsigned_int(token(tokens)?)?;
    Ok(())
}

fn parse_jet_fx_secondary(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.fx_secondary, tokens)
}

fn parse_jet_ocl_secondary(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.ocl_secondary, tokens)
}

fn parse_jet_fx_hit_ground(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.fx_hit_ground, tokens)
}

fn parse_jet_ocl_hit_ground(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.ocl_hit_ground, tokens)
}

fn parse_jet_delay_final(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.delay_final_blow_up_from_hit_ground = INI::parse_duration_unsigned_int(token(tokens)?)?;
    Ok(())
}

fn parse_jet_fx_final_blow_up(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.fx_final_blow_up, tokens)
}

fn parse_jet_ocl_final_blow_up(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.ocl_final_blow_up, tokens)
}

fn parse_jet_death_loop_sound(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.death_loop_sound = token(tokens)?.to_string();
    Ok(())
}

fn parse_jet_roll_rate(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.roll_rate = INI::parse_real(token(tokens)?)?;
    Ok(())
}

fn parse_jet_roll_rate_delta(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.roll_rate_delta = INI::parse_percent_to_real(token(tokens)?)?;
    Ok(())
}

fn parse_jet_pitch_rate(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.pitch_rate = INI::parse_real(token(tokens)?)?;
    Ok(())
}

fn parse_jet_fall_how_fast(
    _ini: &mut INI,
    data: &mut JetSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.fall_how_fast = INI::parse_percent_to_real(token(tokens)?)?;
    Ok(())
}

const JET_SLOW_DEATH_FIELDS: &[FieldParse<JetSlowDeathBehaviorModuleData>] = &[
    FieldParse {
        token: "FXOnGroundDeath",
        parse: parse_jet_fx_on_ground_death,
    },
    FieldParse {
        token: "OCLOnGroundDeath",
        parse: parse_jet_ocl_on_ground_death,
    },
    FieldParse {
        token: "FXInitialDeath",
        parse: parse_jet_fx_initial_death,
    },
    FieldParse {
        token: "OCLInitialDeath",
        parse: parse_jet_ocl_initial_death,
    },
    FieldParse {
        token: "DelaySecondaryFromInitialDeath",
        parse: parse_jet_delay_secondary,
    },
    FieldParse {
        token: "FXSecondary",
        parse: parse_jet_fx_secondary,
    },
    FieldParse {
        token: "OCLSecondary",
        parse: parse_jet_ocl_secondary,
    },
    FieldParse {
        token: "FXHitGround",
        parse: parse_jet_fx_hit_ground,
    },
    FieldParse {
        token: "OCLHitGround",
        parse: parse_jet_ocl_hit_ground,
    },
    FieldParse {
        token: "DelayFinalBlowUpFromHitGround",
        parse: parse_jet_delay_final,
    },
    FieldParse {
        token: "FXFinalBlowUp",
        parse: parse_jet_fx_final_blow_up,
    },
    FieldParse {
        token: "OCLFinalBlowUp",
        parse: parse_jet_ocl_final_blow_up,
    },
    FieldParse {
        token: "DeathLoopSound",
        parse: parse_jet_death_loop_sound,
    },
    FieldParse {
        token: "RollRate",
        parse: parse_jet_roll_rate,
    },
    FieldParse {
        token: "RollRateDelta",
        parse: parse_jet_roll_rate_delta,
    },
    FieldParse {
        token: "PitchRate",
        parse: parse_jet_pitch_rate,
    },
    FieldParse {
        token: "FallHowFast",
        parse: parse_jet_fall_how_fast,
    },
];

// =================================================================================================
// HelicopterSlowDeathBehaviorModuleData
// =================================================================================================

#[derive(Clone, Debug)]
pub struct HelicopterSlowDeathBehaviorModuleData {
    pub base: SlowDeathBehaviorModuleData,
    pub spiral_orbit_turn_rate: Real,
    pub spiral_orbit_forward_speed: Real,
    pub spiral_orbit_forward_speed_damping: Real,
    pub min_self_spin: Real,
    pub max_self_spin: Real,
    pub self_spin_update_delay: Real,
    pub self_spin_update_amount: Real,
    pub fall_how_fast: Real,
    pub min_blade_fly_off_delay: Real,
    pub max_blade_fly_off_delay: Real,
    pub attach_particle_system: Option<String>,
    pub attach_particle_bone: String,
    pub attach_particle_loc: Coord3D,
    pub blade_object_name: String,
    pub blade_bone: String,
    pub ocl_eject_pilot: Option<String>,
    pub fx_blade: Option<String>,
    pub ocl_blade: Option<String>,
    pub fx_hit_ground: Option<String>,
    pub ocl_hit_ground: Option<String>,
    pub fx_final_blow_up: Option<String>,
    pub ocl_final_blow_up: Option<String>,
    pub delay_from_ground_to_final_death: Real,
    pub final_rubble_object: String,
    pub max_braking: Real,
    pub death_sound: String,
}

impl Default for HelicopterSlowDeathBehaviorModuleData {
    fn default() -> Self {
        Self {
            base: SlowDeathBehaviorModuleData::new(),
            spiral_orbit_turn_rate: 0.0,
            spiral_orbit_forward_speed: 0.0,
            spiral_orbit_forward_speed_damping: 1.0,
            min_self_spin: 0.0,
            max_self_spin: 0.0,
            self_spin_update_delay: 0.0,
            self_spin_update_amount: 0.0,
            fall_how_fast: 0.0,
            min_blade_fly_off_delay: 0.0,
            max_blade_fly_off_delay: 0.0,
            attach_particle_system: None,
            attach_particle_bone: String::new(),
            attach_particle_loc: Coord3D {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            blade_object_name: String::new(),
            blade_bone: String::new(),
            ocl_eject_pilot: None,
            fx_blade: None,
            ocl_blade: None,
            fx_hit_ground: None,
            ocl_hit_ground: None,
            fx_final_blow_up: None,
            ocl_final_blow_up: None,
            delay_from_ground_to_final_death: 0.0,
            final_rubble_object: String::new(),
            max_braking: 99999.0,
            death_sound: String::new(),
        }
    }
}

impl ModuleData for HelicopterSlowDeathBehaviorModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        ModuleData::set_module_tag_name_key(&mut self.base, key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        ModuleData::get_module_tag_name_key(&self.base)
    }
}

impl HelicopterSlowDeathBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, HELICOPTER_SLOW_DEATH_FIELDS)
    }
}

macro_rules! inherited_slow_death_field {
    ($name:ident, $parser:path) => {
        fn $name(
            ini: &mut INI,
            data: &mut HelicopterSlowDeathBehaviorModuleData,
            tokens: &[&str],
        ) -> Result<(), INIError> {
            $parser(ini, &mut data.base, tokens)
        }
    };
}

inherited_slow_death_field!(parse_heli_base_sink_rate, parse_sink_rate);
inherited_slow_death_field!(parse_heli_base_probability_modifier, parse_probability_modifier);
inherited_slow_death_field!(
    parse_heli_base_modifier_bonus_per_overkill_percent,
    parse_modifier_bonus_per_overkill_percent
);
inherited_slow_death_field!(parse_heli_base_sink_delay, parse_sink_delay);
inherited_slow_death_field!(parse_heli_base_sink_delay_variance, parse_sink_delay_variance);
inherited_slow_death_field!(parse_heli_base_destruction_delay, parse_destruction_delay);
inherited_slow_death_field!(
    parse_heli_base_destruction_delay_variance,
    parse_destruction_delay_variance
);
inherited_slow_death_field!(
    parse_heli_base_destruction_altitude,
    parse_destruction_altitude
);
inherited_slow_death_field!(parse_heli_base_fx, parse_fx);
inherited_slow_death_field!(parse_heli_base_ocl, parse_ocl);
inherited_slow_death_field!(parse_heli_base_weapon, parse_weapon);
inherited_slow_death_field!(parse_heli_base_fling_force, parse_fling_force);
inherited_slow_death_field!(
    parse_heli_base_fling_force_variance,
    parse_fling_force_variance
);
inherited_slow_death_field!(parse_heli_base_fling_pitch, parse_fling_pitch);
inherited_slow_death_field!(
    parse_heli_base_fling_pitch_variance,
    parse_fling_pitch_variance
);
inherited_slow_death_field!(parse_heli_base_death_types, parse_death_types);
inherited_slow_death_field!(parse_heli_base_veterancy_levels, parse_veterancy_levels);
inherited_slow_death_field!(parse_heli_base_exempt_status, parse_exempt_status);
inherited_slow_death_field!(parse_heli_base_required_status, parse_required_status);

fn parse_spiral_orbit_turn_rate(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.spiral_orbit_turn_rate = INI::parse_angular_velocity_real(token(tokens)?)?;
    Ok(())
}

fn parse_spiral_orbit_forward_speed(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.spiral_orbit_forward_speed = INI::parse_velocity_real(token(tokens)?)?;
    Ok(())
}

fn parse_spiral_orbit_forward_speed_damping(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.spiral_orbit_forward_speed_damping = INI::parse_real(token(tokens)?)?;
    Ok(())
}

fn parse_min_self_spin(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_self_spin = INI::parse_angular_velocity_real(token(tokens)?)?;
    Ok(())
}

fn parse_max_self_spin(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_self_spin = INI::parse_angular_velocity_real(token(tokens)?)?;
    Ok(())
}

fn parse_self_spin_update_delay(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.self_spin_update_delay = INI::parse_duration_real(token(tokens)?)?;
    Ok(())
}

fn parse_self_spin_update_amount(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.self_spin_update_amount = INI::parse_angle_real(token(tokens)?)?;
    Ok(())
}

fn parse_heli_fall_how_fast(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.fall_how_fast = INI::parse_percent_to_real(token(tokens)?)?;
    Ok(())
}

fn parse_min_blade_fly_off_delay(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_blade_fly_off_delay = INI::parse_duration_real(token(tokens)?)?;
    Ok(())
}

fn parse_max_blade_fly_off_delay(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_blade_fly_off_delay = INI::parse_duration_real(token(tokens)?)?;
    Ok(())
}

fn parse_attach_particle(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.attach_particle_system = Some(token(tokens)?.to_string());
    Ok(())
}

fn parse_attach_particle_bone(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.attach_particle_bone = token(tokens)?.to_string();
    Ok(())
}

fn parse_attach_particle_loc(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let (x, y, z) = INI::parse_coord_3d(tokens)?;
    data.attach_particle_loc = Coord3D { x, y, z };
    Ok(())
}

fn parse_blade_object_name(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.blade_object_name = token(tokens)?.to_string();
    Ok(())
}

fn parse_blade_bone_name(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.blade_bone = token(tokens)?.to_string();
    Ok(())
}

fn parse_ocl_eject_pilot(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.ocl_eject_pilot, tokens)
}

fn parse_fx_blade(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.fx_blade, tokens)
}

fn parse_ocl_blade(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.ocl_blade, tokens)
}

fn parse_heli_fx_hit_ground(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.fx_hit_ground, tokens)
}

fn parse_heli_ocl_hit_ground(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.ocl_hit_ground, tokens)
}

fn parse_heli_fx_final_blow_up(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.fx_final_blow_up, tokens)
}

fn parse_heli_ocl_final_blow_up(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_optional_name_slot(&mut data.ocl_final_blow_up, tokens)
}

fn parse_delay_from_ground_to_final_death(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.delay_from_ground_to_final_death = INI::parse_duration_real(token(tokens)?)?;
    Ok(())
}

fn parse_final_rubble_object(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.final_rubble_object = token(tokens)?.to_string();
    Ok(())
}

fn parse_sound_death_loop(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.death_sound = token(tokens)?.to_string();
    Ok(())
}

fn parse_max_braking(
    _ini: &mut INI,
    data: &mut HelicopterSlowDeathBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_braking = INI::parse_real(token(tokens)?)?;
    Ok(())
}

const HELICOPTER_SLOW_DEATH_FIELDS: &[FieldParse<HelicopterSlowDeathBehaviorModuleData>] = &[
    FieldParse {
        token: "SinkRate",
        parse: parse_heli_base_sink_rate,
    },
    FieldParse {
        token: "ProbabilityModifier",
        parse: parse_heli_base_probability_modifier,
    },
    FieldParse {
        token: "ModifierBonusPerOverkillPercent",
        parse: parse_heli_base_modifier_bonus_per_overkill_percent,
    },
    FieldParse {
        token: "SinkDelay",
        parse: parse_heli_base_sink_delay,
    },
    FieldParse {
        token: "SinkDelayVariance",
        parse: parse_heli_base_sink_delay_variance,
    },
    FieldParse {
        token: "DestructionDelay",
        parse: parse_heli_base_destruction_delay,
    },
    FieldParse {
        token: "DestructionDelayVariance",
        parse: parse_heli_base_destruction_delay_variance,
    },
    FieldParse {
        token: "DestructionAltitude",
        parse: parse_heli_base_destruction_altitude,
    },
    FieldParse {
        token: "FX",
        parse: parse_heli_base_fx,
    },
    FieldParse {
        token: "OCL",
        parse: parse_heli_base_ocl,
    },
    FieldParse {
        token: "Weapon",
        parse: parse_heli_base_weapon,
    },
    FieldParse {
        token: "FlingForce",
        parse: parse_heli_base_fling_force,
    },
    FieldParse {
        token: "FlingForceVariance",
        parse: parse_heli_base_fling_force_variance,
    },
    FieldParse {
        token: "FlingPitch",
        parse: parse_heli_base_fling_pitch,
    },
    FieldParse {
        token: "FlingPitchVariance",
        parse: parse_heli_base_fling_pitch_variance,
    },
    FieldParse {
        token: "DeathTypes",
        parse: parse_heli_base_death_types,
    },
    FieldParse {
        token: "VeterancyLevels",
        parse: parse_heli_base_veterancy_levels,
    },
    FieldParse {
        token: "ExemptStatus",
        parse: parse_heli_base_exempt_status,
    },
    FieldParse {
        token: "RequiredStatus",
        parse: parse_heli_base_required_status,
    },
    FieldParse {
        token: "SpiralOrbitTurnRate",
        parse: parse_spiral_orbit_turn_rate,
    },
    FieldParse {
        token: "SpiralOrbitForwardSpeed",
        parse: parse_spiral_orbit_forward_speed,
    },
    FieldParse {
        token: "SpiralOrbitForwardSpeedDamping",
        parse: parse_spiral_orbit_forward_speed_damping,
    },
    FieldParse {
        token: "MinSelfSpin",
        parse: parse_min_self_spin,
    },
    FieldParse {
        token: "MaxSelfSpin",
        parse: parse_max_self_spin,
    },
    FieldParse {
        token: "SelfSpinUpdateDelay",
        parse: parse_self_spin_update_delay,
    },
    FieldParse {
        token: "SelfSpinUpdateAmount",
        parse: parse_self_spin_update_amount,
    },
    FieldParse {
        token: "FallHowFast",
        parse: parse_heli_fall_how_fast,
    },
    FieldParse {
        token: "MinBladeFlyOffDelay",
        parse: parse_min_blade_fly_off_delay,
    },
    FieldParse {
        token: "MaxBladeFlyOffDelay",
        parse: parse_max_blade_fly_off_delay,
    },
    FieldParse {
        token: "AttachParticle",
        parse: parse_attach_particle,
    },
    FieldParse {
        token: "AttachParticleBone",
        parse: parse_attach_particle_bone,
    },
    FieldParse {
        token: "AttachParticleLoc",
        parse: parse_attach_particle_loc,
    },
    FieldParse {
        token: "BladeObjectName",
        parse: parse_blade_object_name,
    },
    FieldParse {
        token: "BladeBoneName",
        parse: parse_blade_bone_name,
    },
    FieldParse {
        token: "OCLEjectPilot",
        parse: parse_ocl_eject_pilot,
    },
    FieldParse {
        token: "FXBlade",
        parse: parse_fx_blade,
    },
    FieldParse {
        token: "OCLBlade",
        parse: parse_ocl_blade,
    },
    FieldParse {
        token: "FXHitGround",
        parse: parse_heli_fx_hit_ground,
    },
    FieldParse {
        token: "OCLHitGround",
        parse: parse_heli_ocl_hit_ground,
    },
    FieldParse {
        token: "FXFinalBlowUp",
        parse: parse_heli_fx_final_blow_up,
    },
    FieldParse {
        token: "OCLFinalBlowUp",
        parse: parse_heli_ocl_final_blow_up,
    },
    FieldParse {
        token: "DelayFromGroundToFinalDeath",
        parse: parse_delay_from_ground_to_final_death,
    },
    FieldParse {
        token: "FinalRubbleObject",
        parse: parse_final_rubble_object,
    },
    FieldParse {
        token: "SoundDeathLoop",
        parse: parse_sound_death_loop,
    },
    FieldParse {
        token: "MaxBraking",
        parse: parse_max_braking,
    },
];

// =================================================================================================
// NeutronMissileSlowDeathUpdateModuleData
// =================================================================================================

pub const MAX_NEUTRON_BLASTS: usize = 9;

#[derive(Clone, Copy, Debug)]
pub struct BlastInfo {
    pub enabled: Bool,
    pub delay: Real,
    pub scorch_delay: Real,
    pub inner_radius: Real,
    pub outer_radius: Real,
    pub max_damage: Real,
    pub min_damage: Real,
    pub topple_speed: Real,
    pub push_force_mag: Real,
}

impl Default for BlastInfo {
    fn default() -> Self {
        Self {
            enabled: false,
            delay: 0.0,
            scorch_delay: 0.0,
            inner_radius: 0.0,
            outer_radius: 0.0,
            max_damage: 0.0,
            min_damage: 0.0,
            topple_speed: 0.0,
            push_force_mag: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct NeutronMissileSlowDeathUpdateModuleData {
    pub base: SlowDeathBehaviorModuleData,
    pub scorch_size: Real,
    pub fx_list: Option<String>,
    pub blast_info: [BlastInfo; MAX_NEUTRON_BLASTS],
}

impl Default for NeutronMissileSlowDeathUpdateModuleData {
    fn default() -> Self {
        Self {
            base: SlowDeathBehaviorModuleData::new(),
            scorch_size: 0.0,
            fx_list: None,
            blast_info: std::array::from_fn(|_| BlastInfo::default()),
        }
    }
}

impl ModuleData for NeutronMissileSlowDeathUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        ModuleData::set_module_tag_name_key(&mut self.base, key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        ModuleData::get_module_tag_name_key(&self.base)
    }
}

impl NeutronMissileSlowDeathUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            SLOW_DEATH_BEHAVIOR_FIELDS,
            NEUTRON_MISSILE_SLOW_DEATH_FIELDS,
        )
    }
}

fn parse_real_token(tokens: &[&str]) -> Result<Real, INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    INI::parse_real(token)
}

fn parse_duration_real_token(tokens: &[&str]) -> Result<Real, INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    INI::parse_duration_real(token)
}

fn parse_neutron_fx_list(
    _ini: &mut INI,
    data: &mut NeutronMissileSlowDeathUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    if token.eq_ignore_ascii_case("NONE") {
        data.fx_list = None;
    } else {
        data.fx_list = get_fx_list_store()
            .find_fx_list(token)
            .map(|definition| definition.name.as_str().to_string());
    }
    Ok(())
}

fn parse_blast_field(
    data: &mut NeutronMissileSlowDeathUpdateModuleData,
    index: usize,
    tokens: &[&str],
    setter: impl FnOnce(&mut BlastInfo, &[&str]) -> Result<(), INIError>,
) -> Result<(), INIError> {
    let blast = data
        .blast_info
        .get_mut(index)
        .ok_or(INIError::InvalidData)?;
    setter(blast, tokens)
}

macro_rules! blast_field {
    ($index:expr, $token:literal, enabled) => {
        FieldParse {
            token: $token,
            parse: |_, data, tokens| {
                parse_blast_field(data, $index, tokens, |blast, tokens| {
                    let token = tokens.first().ok_or(INIError::InvalidData)?;
                    blast.enabled = INI::parse_bool(token)?;
                    Ok(())
                })
            },
        }
    };
    ($index:expr, $token:literal, delay) => {
        FieldParse {
            token: $token,
            parse: |_, data, tokens| {
                parse_blast_field(data, $index, tokens, |blast, tokens| {
                    blast.delay = parse_duration_real_token(tokens)?;
                    Ok(())
                })
            },
        }
    };
    ($index:expr, $token:literal, scorch_delay) => {
        FieldParse {
            token: $token,
            parse: |_, data, tokens| {
                parse_blast_field(data, $index, tokens, |blast, tokens| {
                    blast.scorch_delay = parse_duration_real_token(tokens)?;
                    Ok(())
                })
            },
        }
    };
    ($index:expr, $token:literal, inner_radius) => {
        FieldParse {
            token: $token,
            parse: |_, data, tokens| {
                parse_blast_field(data, $index, tokens, |blast, tokens| {
                    blast.inner_radius = parse_real_token(tokens)?;
                    Ok(())
                })
            },
        }
    };
    ($index:expr, $token:literal, outer_radius) => {
        FieldParse {
            token: $token,
            parse: |_, data, tokens| {
                parse_blast_field(data, $index, tokens, |blast, tokens| {
                    blast.outer_radius = parse_real_token(tokens)?;
                    Ok(())
                })
            },
        }
    };
    ($index:expr, $token:literal, max_damage) => {
        FieldParse {
            token: $token,
            parse: |_, data, tokens| {
                parse_blast_field(data, $index, tokens, |blast, tokens| {
                    blast.max_damage = parse_real_token(tokens)?;
                    Ok(())
                })
            },
        }
    };
    ($index:expr, $token:literal, min_damage) => {
        FieldParse {
            token: $token,
            parse: |_, data, tokens| {
                parse_blast_field(data, $index, tokens, |blast, tokens| {
                    blast.min_damage = parse_real_token(tokens)?;
                    Ok(())
                })
            },
        }
    };
    ($index:expr, $token:literal, topple_speed) => {
        FieldParse {
            token: $token,
            parse: |_, data, tokens| {
                parse_blast_field(data, $index, tokens, |blast, tokens| {
                    blast.topple_speed = parse_real_token(tokens)?;
                    Ok(())
                })
            },
        }
    };
    ($index:expr, $token:literal, push_force) => {
        FieldParse {
            token: $token,
            parse: |_, data, tokens| {
                parse_blast_field(data, $index, tokens, |blast, tokens| {
                    blast.push_force_mag = parse_real_token(tokens)?;
                    Ok(())
                })
            },
        }
    };
}

const NEUTRON_MISSILE_SLOW_DEATH_FIELDS: &[FieldParse<NeutronMissileSlowDeathUpdateModuleData>] = &[
    FieldParse {
        token: "ScorchMarkSize",
        parse: |_, data, tokens| {
            data.scorch_size = parse_real_token(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "FXList",
        parse: parse_neutron_fx_list,
    },
    blast_field!(0, "Blast1Enabled", enabled),
    blast_field!(0, "Blast1Delay", delay),
    blast_field!(0, "Blast1ScorchDelay", scorch_delay),
    blast_field!(0, "Blast1InnerRadius", inner_radius),
    blast_field!(0, "Blast1OuterRadius", outer_radius),
    blast_field!(0, "Blast1MaxDamage", max_damage),
    blast_field!(0, "Blast1MinDamage", min_damage),
    blast_field!(0, "Blast1ToppleSpeed", topple_speed),
    blast_field!(0, "Blast1PushForce", push_force),
    blast_field!(1, "Blast2Enabled", enabled),
    blast_field!(1, "Blast2Delay", delay),
    blast_field!(1, "Blast2ScorchDelay", scorch_delay),
    blast_field!(1, "Blast2InnerRadius", inner_radius),
    blast_field!(1, "Blast2OuterRadius", outer_radius),
    blast_field!(1, "Blast2MaxDamage", max_damage),
    blast_field!(1, "Blast2MinDamage", min_damage),
    blast_field!(1, "Blast2ToppleSpeed", topple_speed),
    blast_field!(1, "Blast2PushForce", push_force),
    blast_field!(2, "Blast3Enabled", enabled),
    blast_field!(2, "Blast3Delay", delay),
    blast_field!(2, "Blast3ScorchDelay", scorch_delay),
    blast_field!(2, "Blast3InnerRadius", inner_radius),
    blast_field!(2, "Blast3OuterRadius", outer_radius),
    blast_field!(2, "Blast3MaxDamage", max_damage),
    blast_field!(2, "Blast3MinDamage", min_damage),
    blast_field!(2, "Blast3ToppleSpeed", topple_speed),
    blast_field!(2, "Blast3PushForce", push_force),
    blast_field!(3, "Blast4Enabled", enabled),
    blast_field!(3, "Blast4Delay", delay),
    blast_field!(3, "Blast4ScorchDelay", scorch_delay),
    blast_field!(3, "Blast4InnerRadius", inner_radius),
    blast_field!(3, "Blast4OuterRadius", outer_radius),
    blast_field!(3, "Blast4MaxDamage", max_damage),
    blast_field!(3, "Blast4MinDamage", min_damage),
    blast_field!(3, "Blast4ToppleSpeed", topple_speed),
    blast_field!(3, "Blast4PushForce", push_force),
    blast_field!(4, "Blast5Enabled", enabled),
    blast_field!(4, "Blast5Delay", delay),
    blast_field!(4, "Blast5ScorchDelay", scorch_delay),
    blast_field!(4, "Blast5InnerRadius", inner_radius),
    blast_field!(4, "Blast5OuterRadius", outer_radius),
    blast_field!(4, "Blast5MaxDamage", max_damage),
    blast_field!(4, "Blast5MinDamage", min_damage),
    blast_field!(4, "Blast5ToppleSpeed", topple_speed),
    blast_field!(4, "Blast5PushForce", push_force),
    blast_field!(5, "Blast6Enabled", enabled),
    blast_field!(5, "Blast6Delay", delay),
    blast_field!(5, "Blast6ScorchDelay", scorch_delay),
    blast_field!(5, "Blast6InnerRadius", inner_radius),
    blast_field!(5, "Blast6OuterRadius", outer_radius),
    blast_field!(5, "Blast6MaxDamage", max_damage),
    blast_field!(5, "Blast6MinDamage", min_damage),
    blast_field!(5, "Blast6ToppleSpeed", topple_speed),
    blast_field!(5, "Blast6PushForce", push_force),
    blast_field!(6, "Blast7Enabled", enabled),
    blast_field!(6, "Blast7Delay", delay),
    blast_field!(6, "Blast7ScorchDelay", scorch_delay),
    blast_field!(6, "Blast7InnerRadius", inner_radius),
    blast_field!(6, "Blast7OuterRadius", outer_radius),
    blast_field!(6, "Blast7MaxDamage", max_damage),
    blast_field!(6, "Blast7MinDamage", min_damage),
    blast_field!(6, "Blast7ToppleSpeed", topple_speed),
    blast_field!(6, "Blast7PushForce", push_force),
    blast_field!(7, "Blast8Enabled", enabled),
    blast_field!(7, "Blast8Delay", delay),
    blast_field!(7, "Blast8ScorchDelay", scorch_delay),
    blast_field!(7, "Blast8InnerRadius", inner_radius),
    blast_field!(7, "Blast8OuterRadius", outer_radius),
    blast_field!(7, "Blast8MaxDamage", max_damage),
    blast_field!(7, "Blast8MinDamage", min_damage),
    blast_field!(7, "Blast8ToppleSpeed", topple_speed),
    blast_field!(7, "Blast8PushForce", push_force),
    blast_field!(8, "Blast9Enabled", enabled),
    blast_field!(8, "Blast9Delay", delay),
    blast_field!(8, "Blast9ScorchDelay", scorch_delay),
    blast_field!(8, "Blast9InnerRadius", inner_radius),
    blast_field!(8, "Blast9OuterRadius", outer_radius),
    blast_field!(8, "Blast9MaxDamage", max_damage),
    blast_field!(8, "Blast9MinDamage", min_damage),
    blast_field!(8, "Blast9ToppleSpeed", topple_speed),
    blast_field!(8, "Blast9PushForce", push_force),
];
