//! Authored module data for miscellaneous update modules moved from `GameLogic`.

use crate::kind_of::classic::KindOf;
use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::upgrade::UpgradeMuxData;
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use game_engine::common::thing::update_module::DisabledMask;
use generals_game_domain::primitives::{Bool, Real, UnsignedInt};
use std::any::Any;

type KindOfMaskType = u128;

fn first_value_token<'a>(tokens: &'a [&str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

pub fn parse_duration_frames(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(value)
}

fn parse_real(tokens: &[&str]) -> Result<Real, INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    value.parse::<Real>().map_err(|_| INIError::InvalidData)
}

/// Module data for `CommandButtonHuntUpdate`.
#[derive(Debug, Clone)]
pub struct CommandButtonHuntUpdateModuleData {
    module_tag_name_key: NameKeyType,
    pub scan_frames: UnsignedInt,
    pub scan_range: Real,
}

impl Default for CommandButtonHuntUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            scan_frames: LOGICFRAMES_PER_SECOND,
            scan_range: 9999.0,
        }
    }
}

impl CommandButtonHuntUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, COMMAND_BUTTON_HUNT_UPDATE_FIELDS)
    }
}

impl ModuleData for CommandButtonHuntUpdateModuleData {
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

const COMMAND_BUTTON_HUNT_UPDATE_FIELDS: &[FieldParse<CommandButtonHuntUpdateModuleData>] = &[
    FieldParse {
        token: "ScanRate",
        parse: |_, data, tokens| {
            data.scan_frames = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ScanRange",
        parse: |_, data, tokens| {
            data.scan_range = parse_real(tokens)?;
            Ok(())
        },
    },
];

/// Module data for `SpyVisionUpdate`.
#[derive(Debug, Clone)]
pub struct SpyVisionUpdateModuleData {
    module_tag_name_key: NameKeyType,
    pub spy_on_kind_of: KindOfMaskType,
    pub self_powered: Bool,
    pub self_powered_duration: UnsignedInt,
    pub self_powered_interval: UnsignedInt,
    pub needs_upgrade: Bool,
    pub upgrade_mux_data: UpgradeMuxData,
}

impl Default for SpyVisionUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            spy_on_kind_of: !0u128,
            self_powered: false,
            self_powered_duration: 0,
            self_powered_interval: 0,
            needs_upgrade: false,
            upgrade_mux_data: UpgradeMuxData::default(),
        }
    }
}

impl SpyVisionUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SPY_VISION_UPDATE_FIELDS)
    }
}

impl ModuleData for SpyVisionUpdateModuleData {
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

fn parse_spy_on_kind_of(
    _ini: &mut INI,
    data: &mut SpyVisionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    fn parse_kind(token: &str) -> Option<KindOf> {
        let token = token.trim().trim_matches(',');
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
            "PORTABLE_STRUCTURE" | "PORTABLESTRUCTURE" => Some(KindOf::PortableStructure),
            _ => None,
        }
    }

    let mut mask: KindOfMaskType = 0;
    for token in tokens.iter().copied().filter(|t| *t != "=") {
        if token.eq_ignore_ascii_case("SpyOnKindof") {
            continue;
        }
        if token.eq_ignore_ascii_case("ALL") {
            mask = !0u128;
            break;
        }
        if token.eq_ignore_ascii_case("NONE") {
            mask = 0;
            continue;
        }
        if let Some(kind) = parse_kind(token) {
            mask |= kind.cpp_mask();
        }
    }

    data.spy_on_kind_of = mask;
    Ok(())
}

fn parse_self_powered(
    _ini: &mut INI,
    data: &mut SpyVisionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.self_powered = INI::parse_bool(value)?;
    Ok(())
}

fn parse_self_powered_duration(
    _ini: &mut INI,
    data: &mut SpyVisionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.self_powered_duration = INI::parse_duration_unsigned_int(value)?;
    Ok(())
}

fn parse_self_powered_interval(
    _ini: &mut INI,
    data: &mut SpyVisionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.self_powered_interval = INI::parse_duration_unsigned_int(value)?;
    Ok(())
}

fn parse_needs_upgrade(
    _ini: &mut INI,
    data: &mut SpyVisionUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    data.needs_upgrade = INI::parse_bool(value)?;
    Ok(())
}

const SPY_VISION_UPDATE_FIELDS: &[FieldParse<SpyVisionUpdateModuleData>] = &[
    FieldParse {
        token: "SpyOnKindof",
        parse: parse_spy_on_kind_of,
    },
    FieldParse {
        token: "SelfPowered",
        parse: parse_self_powered,
    },
    FieldParse {
        token: "SelfPoweredDuration",
        parse: parse_self_powered_duration,
    },
    FieldParse {
        token: "SelfPoweredInterval",
        parse: parse_self_powered_interval,
    },
    FieldParse {
        token: "NeedsUpgrade",
        parse: parse_needs_upgrade,
    },
    FieldParse {
        token: "TriggeredBy",
        parse: |_ini, data, tokens| {
            data.upgrade_mux_data
                .definition
                .parse_triggered_by_tokens(tokens)
        },
    },
    FieldParse {
        token: "ConflictsWith",
        parse: |_ini, data, tokens| {
            data.upgrade_mux_data
                .definition
                .parse_conflicts_with_tokens(tokens)
        },
    },
    FieldParse {
        token: "RemovesUpgrades",
        parse: |_ini, data, tokens| {
            data.upgrade_mux_data
                .definition
                .parse_removes_upgrades_tokens(tokens)
        },
    },
    FieldParse {
        token: "RequiresAllTriggers",
        parse: |_ini, data, tokens| {
            data.upgrade_mux_data
                .definition
                .parse_requires_all_triggers_tokens(tokens)
        },
    },
];

/// Quantity override entry for `object::update::production_update::ProductionUpdateModuleData`.
#[derive(Debug, Clone)]
pub struct QuantityModifier {
    pub quantity: i32,
    pub template_name: String,
}

/// Module data for `object::update::production_update::ProductionUpdate`.
#[derive(Debug, Clone)]
pub struct ProductionUpdateModuleData {
    pub num_door_animations: i32,
    pub door_opening_time: u32,
    pub door_wait_open_time: u32,
    pub door_closing_time: u32,
    pub construction_complete_duration: u32,
    pub quantity_modifiers: Vec<QuantityModifier>,
    pub max_queue_entries: i32,
    pub disabled_types_to_process: DisabledMask,
}

impl Default for ProductionUpdateModuleData {
    fn default() -> Self {
        Self {
            num_door_animations: 0,
            door_opening_time: 0,
            door_wait_open_time: 0,
            door_closing_time: 0,
            construction_complete_duration: 0,
            quantity_modifiers: Vec::new(),
            max_queue_entries: 9,
            disabled_types_to_process: DisabledMask::HELD,
        }
    }
}

/// Module data for `HelicopterSlowDeathUpdate`.
#[derive(Debug, Clone)]
pub struct HelicopterSlowDeathUpdateModuleData {
    pub min_flight_time: u32,
    pub max_flight_time: u32,
    pub explosion_delay: u32,
    pub max_thrust_angle: f32,
    pub min_thrust: f32,
    pub max_thrust: f32,
    pub forward_velocity_pitch_factor: f32,
    pub lateral_velocity_roll_factor: f32,
}

impl Default for HelicopterSlowDeathUpdateModuleData {
    fn default() -> Self {
        Self {
            min_flight_time: 0,
            max_flight_time: 0,
            explosion_delay: 0,
            max_thrust_angle: 0.5,
            min_thrust: 0.0,
            max_thrust: 100.0,
            forward_velocity_pitch_factor: 0.001,
            lateral_velocity_roll_factor: 0.002,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_duration_frames_matches_cpp_scan_unsigned_int() {
        assert_eq!(parse_duration_frames(&["1500ms"]).expect("duration"), 45);
        // C++ INI::parseDurationUnsignedInt (INI.cpp:1693-1697) uses scanUnsignedInt ("%u"):
        // "1.5s" scans 1 ms -> ceil(1 * 30 / 1000) == 1 frame.
        assert_eq!(parse_duration_frames(&["1.5s"]).expect("duration"), 1);
    }

    #[test]
    fn parse_duration_frames_ignores_equals_token() {
        // C++ INI::parseDurationUnsignedInt (INI.cpp:1693-1697) uses scanUnsignedInt ("%u"):
        // "1.5s" scans 1 ms -> ceil(1 * 30 / 1000) == 1 frame.
        assert_eq!(parse_duration_frames(&["=", "1.5s"]).expect("duration"), 1);
    }
}
