//! Authored module data for `DumbProjectileBehavior` moved from
//! `GameLogic/src/object/behavior/dumb_projectile_behavior.rs`.

use crate::kind_of::classic::KindOf;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::game_common::{LOGICFRAMES_PER_SECOND, SECONDS_PER_LOGICFRAME_REAL};
use game_engine::common::ini::ini_fx_list::get_fx_list_store;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Int, Real, UnsignedInt};
use log::warn;
use std::any::Any;

type KindOfMaskType = u128;
const KIND_OF_MASK_ALL: KindOfMaskType = u128::MAX;
const KIND_OF_MASK_NONE: KindOfMaskType = 0;

/// Authored configuration data for `DumbProjectileBehavior`.
#[derive(Clone, Debug)]
pub struct DumbProjectileBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub first_height: Real,
    pub second_height: Real,
    pub first_percent_indent: Real,
    pub second_percent_indent: Real,
    pub max_lifespan: UnsignedInt,
    pub tumble_randomly: Bool,
    pub orient_to_flight_path: Bool,
    pub detonate_calls_kill: Bool,
    pub garrison_hit_kill_count: Int,
    pub garrison_hit_kill_kindof: KindOfMaskType,
    pub garrison_hit_kill_kindof_not: KindOfMaskType,
    pub garrison_hit_kill_fx: Option<AsciiString>,
    pub flight_path_adjust_dist_per_frame: Real,
}

impl DumbProjectileBehaviorModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            first_height: 0.0,
            second_height: 0.0,
            first_percent_indent: 0.0,
            second_percent_indent: 0.0,
            max_lifespan: (10 * LOGICFRAMES_PER_SECOND) as UnsignedInt,
            tumble_randomly: false,
            orient_to_flight_path: true,
            detonate_calls_kill: false,
            garrison_hit_kill_count: 0,
            garrison_hit_kill_kindof: KIND_OF_MASK_NONE,
            garrison_hit_kill_kindof_not: KIND_OF_MASK_NONE,
            garrison_hit_kill_fx: None,
            flight_path_adjust_dist_per_frame: 0.0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        if let Err(err) = ini.init_from_ini_with_fields(self, DUMB_PROJECTILE_FIELDS) {
            warn!(
                "DumbProjectileBehavior failed to parse module data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
        Ok(())
    }
}

impl Default for DumbProjectileBehaviorModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for DumbProjectileBehaviorModuleData {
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

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

fn parse_real(value: &str) -> Result<Real, INIError> {
    INI::parse_real(value)
}

fn parse_percent(value: &str) -> Result<Real, INIError> {
    INI::parse_percent_to_real(value)
}

fn parse_bool(value: &str) -> Result<Bool, INIError> {
    INI::parse_bool(value)
}

pub fn parse_duration_frames(value: &str) -> Result<UnsignedInt, INIError> {
    INI::parse_duration_unsigned_int(value)
}

fn parse_velocity_per_frame(value: &str) -> Result<Real, INIError> {
    let per_second = INI::parse_real(value)?;
    Ok(per_second * SECONDS_PER_LOGICFRAME_REAL)
}

fn parse_bool_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Bool),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(parse_bool(value)?);
    Ok(())
}

fn parse_real_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(parse_real(value)?);
    Ok(())
}

fn parse_percent_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(parse_percent(value)?);
    Ok(())
}

fn parse_velocity_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(parse_velocity_per_frame(value)?);
    Ok(())
}

pub fn parse_fx_field(
    _ini: &mut INI,
    data: &mut DumbProjectileBehaviorModuleData,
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
            warn!("DumbProjectileBehavior: unresolved FXList '{}'", value);
        }
    }
    Ok(())
}

fn parse_kind_of_mask(label: &str, _tokens: &[&str]) -> KindOfMaskType {
    fn parse_kind_of(token: &str) -> Option<KindOf> {
        let token = token.trim().trim_matches(',').trim();
        let token = token.strip_prefix("KINDOF_").unwrap_or(token);
        let token = token.strip_prefix("KINDOF").unwrap_or(token);
        let upper = token.to_ascii_uppercase();

        match upper.as_str() {
            "SELECTABLE" => Some(KindOf::Selectable),
            "UNIT" => Some(KindOf::Unit),
            "BUILDING" => Some(KindOf::Building),
            "VEHICLE" => Some(KindOf::Vehicle),
            "INFANTRY" => Some(KindOf::Infantry),
            "AIRCRAFT" => Some(KindOf::Aircraft),
            "DRONE" => Some(KindOf::Drone),
            "CLIFFJUMPER" | "CLIFF_JUMPER" => Some(KindOf::CliffJumper),
            "STRUCTURE" => Some(KindOf::Structure),
            "WEAPON" => Some(KindOf::Weapon),
            "PROJECTILE" => Some(KindOf::Projectile),
            "CANSEETHROUGH" | "CAN_SEE_THROUGH" => Some(KindOf::CanSeeThrough),
            "ALWAYSSELECTABLE" | "ALWAYS_SELECTABLE" => Some(KindOf::AlwaysSelectable),
            "CRATE" => Some(KindOf::Crate),
            "RESOURCENODE" | "RESOURCE_NODE" => Some(KindOf::ResourceNode),
            "DISGUISER" => Some(KindOf::Disguiser),
            "PORTABLE_STRUCTURE" | "PORTABLESTRUCTURE" => Some(KindOf::PortableStructure),
            "TECHBUILDING" | "TECH_BUILDING" => Some(KindOf::TechBuilding),
            "BRIDGE" => Some(KindOf::Bridge),
            "BARRIER" => Some(KindOf::Barrier),
            "CIVILIAN" => Some(KindOf::Civilian),
            "DESTRUCTIBLE" => Some(KindOf::Destructible),
            "CANCROSSBRIDGES" | "CAN_CROSS_BRIDGES" => Some(KindOf::CanCrossBridges),
            "AMPHIBIOUS" => Some(KindOf::Amphibious),
            "AMPHIBIOUSTRANSPORT" | "AMPHIBIOUS_TRANSPORT" => Some(KindOf::AmphibiousTransport),
            "CAPTURE" | "CAN_CAPTURE" => Some(KindOf::CanCapture),
            "SABOTEUR" => Some(KindOf::Saboteur),
            "HACKER" => Some(KindOf::Hacker),
            "HERO" => Some(KindOf::Hero),
            "KEYSTRUCTURE" | "KEY_STRUCTURE" => Some(KindOf::KeyStructure),
            "COMMANDCENTER" | "COMMAND_CENTER" => Some(KindOf::CommandCenter),
            "POWERPLANT" | "POWER_PLANT" => Some(KindOf::PowerPlant),
            "REFINERY" => Some(KindOf::Refinery),
            "FACTORY" => Some(KindOf::Factory),
            "DEFENSE" => Some(KindOf::Defense),
            "SHRUBBERY" => Some(KindOf::Shrubbery),
            "DOZER" => Some(KindOf::Dozer),
            "HULK" => Some(KindOf::Hulk),
            "SALVAGER" => Some(KindOf::Salvager),
            "WEAPONSALVAGER" | "WEAPON_SALVAGER" => Some(KindOf::WeaponSalvager),
            "ARMORSALVAGER" | "ARMOR_SALVAGER" => Some(KindOf::ArmorSalvager),
            "AIRCRAFTCARRIER" | "AIRCRAFT_CARRIER" => Some(KindOf::AircraftCarrier),
            "FSBARRACKS" | "FS_BARRACKS" => Some(KindOf::FSBarracks),
            "FSWARFACTORY" | "FS_WARFACTORY" => Some(KindOf::FSWarfactory),
            "FSAIRFIELD" | "FS_AIRFIELD" => Some(KindOf::FSAirfield),
            "FSINTERNETCENTER" | "FS_INTERNET_CENTER" => Some(KindOf::FSInternetCenter),
            "FSPOWER" | "FS_POWER" => Some(KindOf::FSPower),
            "FSSUPPLYDROPZONE" | "FS_SUPPLY_DROPZONE" => Some(KindOf::FSSupplyDropzone),
            "FSSUPPLYCENTER" | "FS_SUPPLY_CENTER" => Some(KindOf::FSSupplyCenter),
            "FSSUPERWEAPON" | "FS_SUPERWEAPON" => Some(KindOf::FSSuperweapon),
            "FSSTRATEGYCENTER" | "FS_STRATEGY_CENTER" => Some(KindOf::FSStrategyCenter),
            "COUNTSFORVICTORY" | "COUNTS_FOR_VICTORY" => Some(KindOf::CountsForVictory),
            "MINE" => Some(KindOf::Mine),
            "CAN_BE_REPULSED" | "CANBEREPULSED" => Some(KindOf::CanBeRepulsed),
            "EMP_HARDENED" | "EMPHARDENED" => Some(KindOf::EmpHardened),
            "SPAWNS_ARE_THE_WEAPONS" | "SPAWNSARETHEWEAPONS" => Some(KindOf::SpawnsAreTheWeapons),
            "IGNORE_DOCKING_BONES" | "IGNOREDOCKINGBONES" => Some(KindOf::IgnoreDockingBones),
            _ => None,
        }
    }

    let mut mask: KindOfMaskType = 0;
    for token in _tokens.iter().copied().filter(|t| *t != "=") {
        if token == label {
            continue;
        }
        if token.eq_ignore_ascii_case("ALL") {
            return KIND_OF_MASK_ALL;
        }
        if token.eq_ignore_ascii_case("NONE") {
            continue;
        }
        if let Some(kind) = parse_kind_of(token) {
            mask |= kind.cpp_mask();
        } else {
            warn!(
                "DumbProjectileBehavior.{} unknown KindOf token '{}'",
                label, token
            );
        }
    }

    if mask == 0 { KIND_OF_MASK_NONE } else { mask }
}

pub const DUMB_PROJECTILE_FIELDS: &[FieldParse<DumbProjectileBehaviorModuleData>] = &[
    FieldParse {
        token: "MaxLifespan",
        parse: |_, data, tokens| {
            let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
            data.max_lifespan = parse_duration_frames(value)?;
            Ok(())
        },
    },
    FieldParse {
        token: "TumbleRandomly",
        parse: |ini, data, tokens| parse_bool_field(ini, &mut |v| data.tumble_randomly = v, tokens),
    },
    FieldParse {
        token: "DetonateCallsKill",
        parse: |_ini, data, tokens| {
            parse_bool_field(_ini, &mut |v| data.detonate_calls_kill = v, tokens)
        },
    },
    FieldParse {
        token: "OrientToFlightPath",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.orient_to_flight_path = v, tokens)
        },
    },
    FieldParse {
        token: "FirstHeight",
        parse: |ini, data, tokens| parse_real_field(ini, &mut |v| data.first_height = v, tokens),
    },
    FieldParse {
        token: "SecondHeight",
        parse: |ini, data, tokens| parse_real_field(ini, &mut |v| data.second_height = v, tokens),
    },
    FieldParse {
        token: "FirstPercentIndent",
        parse: |ini, data, tokens| {
            parse_percent_field(ini, &mut |v| data.first_percent_indent = v, tokens)
        },
    },
    FieldParse {
        token: "SecondPercentIndent",
        parse: |ini, data, tokens| {
            parse_percent_field(ini, &mut |v| data.second_percent_indent = v, tokens)
        },
    },
    FieldParse {
        token: "GarrisonHitKillCount",
        parse: |_ini, data, tokens| {
            let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
            data.garrison_hit_kill_count =
                value.parse::<Int>().map_err(|_| INIError::InvalidData)?;
            Ok(())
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
        token: "GarrisonHitKillFX",
        parse: parse_fx_field,
    },
    FieldParse {
        token: "FlightPathAdjustDistPerSecond",
        parse: |ini, data, tokens| {
            parse_velocity_field(
                ini,
                &mut |v| data.flight_path_adjust_dist_per_frame = v,
                tokens,
            )
        },
    },
];
