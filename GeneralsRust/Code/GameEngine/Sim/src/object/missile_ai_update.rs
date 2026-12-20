//! Authored module data and INI field table for `MissileAIUpdate`.
//!
//! Moved from `GameLogic/src/object/update/missile_ai_update.rs`.
//! `ignition_fx` and `garrison_hit_kill_fx` store the resolved authored
//! `FXList` name (`Option<AsciiString>`); runtime `GameLogic` playback builds
//! `FXList::new(name.as_str())`.

use std::any::Any;

use crate::kind_of::classic::kindof_from_name;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL;
use game_engine::common::ini::ini_fx_list::get_fx_list_store;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::ai_update_data::{AI_UPDATE_FIELDS, AIUpdateModuleData};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Real, UnsignedInt};

type KindOfMaskType = u128;
const KIND_OF_MASK_ALL: KindOfMaskType = u128::MAX;
const KIND_OF_MASK_NONE: KindOfMaskType = 0;

/// Missile AI Update module data (from INI)
/// Matches C++ MissileAIUpdateModuleData from MissileAIUpdate.cpp lines 42-59
#[derive(Debug, Clone)]
pub struct MissileAIUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Fields inherited from AIUpdateModuleData by the original missile update.
    pub ai_base: AIUpdateModuleData,
    /// Whether missile attempts to follow moving targets
    pub try_to_follow_target: bool,

    /// Fuel lifetime in frames (0 = unlimited)
    pub fuel_lifetime: UnsignedInt,

    /// Delay before ignition in frames
    pub ignition_delay: UnsignedInt,

    /// Initial velocity when fired
    pub initial_velocity: Real,

    /// Distance to travel before turning is allowed
    pub initial_distance: Real,

    /// Distance to target before diving/final approach
    pub dive_distance: Real,

    /// Distance to target for lock-on behavior change
    pub lock_distance: Real,

    /// Scatter distance when jammed by ECM
    pub distance_scatter_when_jammed: Real,

    /// Particle effects on ignition (authored FXList name)
    pub ignition_fx: Option<AsciiString>,

    /// Use weapon speed instead of initial velocity
    pub use_weapon_speed: bool,

    /// Detonate when fuel runs out
    pub detonate_on_no_fuel: bool,

    /// Kill garrison count for special warheads
    pub garrison_hit_kill_count: UnsignedInt,

    /// Required KindOf mask for garrison occupants killed by this missile
    pub garrison_hit_kill_kindof: KindOfMaskType,

    /// Forbidden KindOf mask for garrison occupants killed by this missile
    pub garrison_hit_kill_kindof_not: KindOfMaskType,

    /// FX for garrison kills (authored FXList name)
    pub garrison_hit_kill_fx: Option<AsciiString>,

    /// Whether detonation calls kill() instead of destroy()
    pub detonate_calls_kill: bool,

    /// Frames to delay before self-destruction after detonation
    pub kill_self_delay: UnsignedInt,
}

impl Default for MissileAIUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            ai_base: AIUpdateModuleData::default(),
            try_to_follow_target: true,
            fuel_lifetime: 0,
            ignition_delay: 0,
            initial_velocity: 0.0,
            initial_distance: 0.0,
            dive_distance: 0.0,
            lock_distance: 75.0,
            distance_scatter_when_jammed: 75.0,
            ignition_fx: None,
            use_weapon_speed: false,
            detonate_on_no_fuel: false,
            garrison_hit_kill_count: 0,
            garrison_hit_kill_kindof: KIND_OF_MASK_NONE,
            garrison_hit_kill_kindof_not: KIND_OF_MASK_NONE,
            garrison_hit_kill_fx: None,
            detonate_calls_kill: false,
            kill_self_delay: 3, // Long enough for contrail to catch up
        }
    }
}

impl ModuleData for MissileAIUpdateModuleData {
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

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

pub fn parse_bool_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Bool),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_bool(value)?);
    Ok(())
}

fn parse_real_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_real(value)?);
    Ok(())
}

pub fn parse_velocity_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_real(value)? * SECONDS_PER_LOGICFRAME_REAL);
    Ok(())
}

pub fn parse_duration_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(UnsignedInt),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_duration_unsigned_int(value)?);
    Ok(())
}

fn parse_unsigned_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(UnsignedInt),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_unsigned_int(value)?);
    Ok(())
}

pub fn parse_kind_of_mask(label: &str, tokens: &[&str]) -> KindOfMaskType {
    let mut mask = KIND_OF_MASK_NONE;
    for token in tokens.iter().copied().filter(|token| *token != "=") {
        if token == label || token.eq_ignore_ascii_case("NONE") {
            continue;
        }
        if token.eq_ignore_ascii_case("ALL") {
            return KIND_OF_MASK_ALL;
        }

        let normalized = token
            .trim()
            .trim_matches(',')
            .strip_prefix("KINDOF_")
            .or_else(|| token.trim().trim_matches(',').strip_prefix("KINDOF"))
            .unwrap_or_else(|| token.trim().trim_matches(','));
        if let Some(kind) = kindof_from_name(normalized) {
            mask |= kind.cpp_mask();
        } else {
            log::warn!("MissileAIUpdate.{} unknown KindOf token '{}'", label, token);
        }
    }
    mask
}

fn parse_garrison_hit_kill_fx(
    _ini: &mut INI,
    data: &mut MissileAIUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    if value.eq_ignore_ascii_case("NONE") {
        data.garrison_hit_kill_fx = None;
    } else {
        data.garrison_hit_kill_fx = get_fx_list_store()
            .find_fx_list(value)
            .map(|definition| definition.name.clone());
        if data.garrison_hit_kill_fx.is_none() {
            log::warn!("MissileAIUpdate: unresolved GarrisonHitKillFX '{}'", value);
        }
    }
    Ok(())
}

fn parse_ignition_fx(
    _ini: &mut INI,
    data: &mut MissileAIUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    if value.eq_ignore_ascii_case("NONE") {
        data.ignition_fx = None;
    } else {
        data.ignition_fx = get_fx_list_store()
            .find_fx_list(value)
            .map(|definition| definition.name.clone());
        if data.ignition_fx.is_none() {
            log::warn!("MissileAIUpdate: unresolved IgnitionFX '{}'", value);
        }
    }
    Ok(())
}

const MISSILE_AI_UPDATE_FIELDS: &[FieldParse<MissileAIUpdateModuleData>] = &[
    FieldParse {
        token: "TryToFollowTarget",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.try_to_follow_target = v, tokens)
        },
    },
    FieldParse {
        token: "FuelLifetime",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.fuel_lifetime = v, tokens)
        },
    },
    FieldParse {
        token: "IgnitionDelay",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.ignition_delay = v, tokens)
        },
    },
    FieldParse {
        token: "InitialVelocity",
        parse: |ini, data, tokens| {
            parse_velocity_field(ini, &mut |v| data.initial_velocity = v, tokens)
        },
    },
    FieldParse {
        token: "DistanceToTravelBeforeTurning",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.initial_distance = v, tokens)
        },
    },
    FieldParse {
        token: "DistanceToTargetBeforeDiving",
        parse: |ini, data, tokens| parse_real_field(ini, &mut |v| data.dive_distance = v, tokens),
    },
    FieldParse {
        token: "DistanceToTargetForLock",
        parse: |ini, data, tokens| parse_real_field(ini, &mut |v| data.lock_distance = v, tokens),
    },
    FieldParse {
        token: "IgnitionFX",
        parse: parse_ignition_fx,
    },
    FieldParse {
        token: "UseWeaponSpeed",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.use_weapon_speed = v, tokens)
        },
    },
    FieldParse {
        token: "DetonateOnNoFuel",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.detonate_on_no_fuel = v, tokens)
        },
    },
    FieldParse {
        token: "DistanceScatterWhenJammed",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.distance_scatter_when_jammed = v, tokens)
        },
    },
    FieldParse {
        token: "GarrisonHitKillRequiredKindOf",
        parse: |_ini, data, tokens| {
            data.garrison_hit_kill_kindof =
                parse_kind_of_mask("GarrisonHitKillRequiredKindOf", tokens);
            Ok(())
        },
    },
    FieldParse {
        token: "GarrisonHitKillForbiddenKindOf",
        parse: |_ini, data, tokens| {
            data.garrison_hit_kill_kindof_not =
                parse_kind_of_mask("GarrisonHitKillForbiddenKindOf", tokens);
            Ok(())
        },
    },
    FieldParse {
        token: "GarrisonHitKillCount",
        parse: |ini, data, tokens| {
            parse_unsigned_field(ini, &mut |v| data.garrison_hit_kill_count = v, tokens)
        },
    },
    FieldParse {
        token: "GarrisonHitKillFX",
        parse: parse_garrison_hit_kill_fx,
    },
    FieldParse {
        token: "DetonateCallsKill",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.detonate_calls_kill = v, tokens)
        },
    },
    FieldParse {
        token: "KillSelfDelay",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.kill_self_delay = v, tokens)
        },
    },
];

impl MissileAIUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.ai_base,
            AI_UPDATE_FIELDS,
            MISSILE_AI_UPDATE_FIELDS,
        )
    }
}
