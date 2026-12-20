//! Authored module data types for `SpecialPowerModule` and all 10 subclasses.
//!
//! Moved verbatim from `GameLogic/src/object/special_power_module.rs` and
//! `GameLogic/src/object/special_powers/*.rs`. `initiate_sound` stores the
//! event name as `String`; `SpecialPowerTemplate` lookup stays in `GameLogic`
//! via `special_power_template_from_ini` so `Arc<SpecialPowerTemplate>` pointer
//! identity (`Arc::ptr_eq`) is preserved across modules and upgrades.

use std::sync::Arc;

use crate::object::ini_parse::{
    first_non_eq_token, parse_bool_non_eq, parse_duration_frames_non_eq, parse_real_non_eq,
};
use crate::special_power_template::SpecialPowerTemplate;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::rts::{SCIENCE_INVALID, get_science_store};
use game_engine::common::thing::module::BaseModuleData;
use generals_game_domain::primitives::{Int, Real, ScienceType, UnsignedInt};

/// Module data for special power modules.
#[derive(Debug, Clone)]
pub struct SpecialPowerModuleData {
    pub base: BaseModuleData,
    /// Pointer to the special power template
    pub special_power_template: Option<Arc<SpecialPowerTemplate>>,

    /// Initiate sound event name
    pub initiate_sound: String,

    /// Update module determines when the special power actually starts
    pub update_module_starts_attack: bool,

    /// Paused on creation, someone else will unpause (upgrade module or script)
    pub starts_paused: bool,

    /// Can only be fired via scripts
    pub scripted_special_power_only: bool,
}

impl Default for SpecialPowerModuleData {
    fn default() -> Self {
        Self {
            base: BaseModuleData::default(),
            special_power_template: None,
            initiate_sound: String::new(),
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
        }
    }
}

impl_module_data!(SpecialPowerModuleData, base: base);

fn parse_bool_first_field(
    setter: &mut dyn FnMut(bool),
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    setter(INI::parse_bool(token)?);
    Ok(())
}

pub fn parse_update_module_starts_attack(
    _ini: &mut INI,
    data: &mut SpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_bool_first_field(&mut |v| data.update_module_starts_attack = v, tokens)
}

pub fn parse_starts_paused(
    _ini: &mut INI,
    data: &mut SpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_bool_first_field(&mut |v| data.starts_paused = v, tokens)
}

pub fn parse_initiate_sound(
    _ini: &mut INI,
    data: &mut SpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.initiate_sound = (*token).to_string();
    Ok(())
}

pub fn parse_scripted_special_power_only(
    _ini: &mut INI,
    data: &mut SpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_bool_first_field(&mut |v| data.scripted_special_power_only = v, tokens)
}

/// Base `FieldParse` entries excluding `SpecialPowerTemplate`, which is bound
/// by `GameLogic` to preserve canonical `Arc<SpecialPowerTemplate>` identity.
pub const SPECIAL_POWER_MODULE_FIELDS: &[FieldParse<SpecialPowerModuleData>] = &[
    FieldParse {
        token: "UpdateModuleStartsAttack",
        parse: parse_update_module_starts_attack,
    },
    FieldParse {
        token: "StartsPaused",
        parse: parse_starts_paused,
    },
    FieldParse {
        token: "InitiateSound",
        parse: parse_initiate_sound,
    },
    FieldParse {
        token: "ScriptedSpecialPowerOnly",
        parse: parse_scripted_special_power_only,
    },
];

/// Parses `SpecialPowerModuleData` using a caller-supplied template loader.
pub fn parse_special_power_module_with_loader(
    data: &mut SpecialPowerModuleData,
    ini: &mut INI,
    mut load_template: impl FnMut(&INI, &AsciiString) -> Option<Arc<SpecialPowerTemplate>>,
) -> Result<(), INIError> {
    ini.init_from_ini_with_fields_intercept(
        data,
        SPECIAL_POWER_MODULE_FIELDS,
        |ini, data, key, tokens| {
            if key.eq_ignore_ascii_case("SpecialPowerTemplate") {
                let token = tokens.first().ok_or(INIError::InvalidData)?;
                let name = AsciiString::from(*token);
                data.special_power_template = load_template(ini, &name);
                Ok(true)
            } else {
                Ok(false)
            }
        },
    )
}

fn parse_science_token(ini: &INI, science_name: &str) -> ScienceType {
    if science_name.is_empty() {
        SCIENCE_INVALID
    } else if let Some(facts) = ini.receiving_science_names() {
        facts.science(science_name).unwrap_or(SCIENCE_INVALID)
    } else {
        get_science_store()
            .map(|store| store.get_science_from_internal_name(science_name))
            .unwrap_or(SCIENCE_INVALID)
    }
}

// --- BaikonurLaunchPower ---

#[derive(Debug, Clone)]
pub struct BaikonurLaunchPowerModuleData {
    pub base: SpecialPowerModuleData,
    pub detonation_object: AsciiString,
}

impl Default for BaikonurLaunchPowerModuleData {
    fn default() -> Self {
        Self {
            base: SpecialPowerModuleData::default(),
            detonation_object: AsciiString::default(),
        }
    }
}

impl_module_data!(BaikonurLaunchPowerModuleData, base: base);

fn parse_detonation_object(
    _ini: &mut INI,
    data: &mut BaikonurLaunchPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.detonation_object = AsciiString::from(*token);
    Ok(())
}

pub const BAIKONUR_LAUNCH_POWER_FIELDS: &[FieldParse<BaikonurLaunchPowerModuleData>] =
    &[FieldParse {
        token: "DetonationObject",
        parse: parse_detonation_object,
    }];

// --- CashBountyPower ---

/// Module data for CashBountyPower.
/// Matches C++ CashBountyPowerModuleData.
#[derive(Debug, Clone)]
pub struct CashBountyPowerModuleData {
    pub base: SpecialPowerModuleData,
    /// Cash bounty percentage (parsed via INI::parsePercentToReal, 0.0 - 1.0)
    pub default_bounty: Real,
}

impl Default for CashBountyPowerModuleData {
    fn default() -> Self {
        Self {
            base: SpecialPowerModuleData::default(),
            default_bounty: 0.0,
        }
    }
}

impl_module_data!(CashBountyPowerModuleData, base: base);

fn parse_bounty(
    _ini: &mut INI,
    data: &mut CashBountyPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = first_non_eq_token(tokens)?;
    // C++ uses INI::parsePercentToReal which converts percentage (e.g., "20%") to real (0.2)
    data.default_bounty = INI::parse_percent_to_real(token)?;
    Ok(())
}

pub const CASH_BOUNTY_POWER_FIELDS: &[FieldParse<CashBountyPowerModuleData>] = &[FieldParse {
    token: "Bounty",
    parse: parse_bounty,
}];

// --- CashHackSpecialPower ---

/// Cash hack upgrade pair: a science prerequisite maps to a different steal amount.
/// Matches C++ CashHackSpecialPowerModuleData::Upgrades.
#[derive(Debug, Clone)]
pub struct CashHackUpgrade {
    /// Science that unlocks this steal amount
    pub science: ScienceType,
    /// Amount to steal when this science is active
    pub amount_to_steal: Int,
}

impl Default for CashHackUpgrade {
    fn default() -> Self {
        Self {
            science: SCIENCE_INVALID,
            amount_to_steal: 0,
        }
    }
}

/// Module data for CashHackSpecialPower.
/// Matches C++ CashHackSpecialPowerModuleData.
#[derive(Debug, Clone)]
pub struct CashHackSpecialPowerModuleData {
    pub base: SpecialPowerModuleData,
    /// Upgrade pairs: science -> amount to steal.
    /// Matches C++ m_upgrades.
    pub upgrades: Vec<CashHackUpgrade>,
    /// Default amount to steal. Matches C++ m_defaultAmountToSteal.
    pub default_amount_to_steal: Int,
}

impl Default for CashHackSpecialPowerModuleData {
    fn default() -> Self {
        Self {
            base: SpecialPowerModuleData::default(),
            upgrades: Vec::new(),
            default_amount_to_steal: 0,
        }
    }
}

impl_module_data!(CashHackSpecialPowerModuleData, base: base);

fn parse_money_amount(
    _ini: &mut INI,
    data: &mut CashHackSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = first_non_eq_token(tokens)?;
    data.default_amount_to_steal = INI::parse_int(token)?;
    Ok(())
}

pub fn parse_upgrade_money_amount(
    ini: &mut INI,
    data: &mut CashHackSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    // C++ parseCashHackUpgradePair (CashHackSpecialPower.cpp:28-37):
    // first token is Science via INI::parseScience (ScienceStore), second is Int amount.
    let non_eq: Vec<&str> = tokens.iter().copied().filter(|t| *t != "=").collect();
    if non_eq.len() < 2 {
        return Err(INIError::InvalidData);
    }

    let science = parse_science_token(ini, non_eq[0]);
    let amount = INI::parse_int(non_eq[1])?;

    data.upgrades.push(CashHackUpgrade {
        science,
        amount_to_steal: amount,
    });
    Ok(())
}

pub const CASH_HACK_SPECIAL_POWER_FIELDS: &[FieldParse<CashHackSpecialPowerModuleData>] = &[
    FieldParse {
        token: "MoneyAmount",
        parse: parse_money_amount,
    },
    FieldParse {
        token: "UpgradeMoneyAmount",
        parse: parse_upgrade_money_amount,
    },
];

// --- CleanupAreaPower ---

/// Module data for CleanupAreaPower.
/// Matches C++ CleanupAreaPowerModuleData.
#[derive(Debug, Clone)]
pub struct CleanupAreaPowerModuleData {
    pub base: SpecialPowerModuleData,
    /// Maximum move distance from the cleanup location.
    /// Matches C++ m_cleanupMoveRange.
    pub cleanup_move_range: Real,
}

impl Default for CleanupAreaPowerModuleData {
    fn default() -> Self {
        Self {
            base: SpecialPowerModuleData::default(),
            cleanup_move_range: 0.0,
        }
    }
}

impl_module_data!(CleanupAreaPowerModuleData, base: base);

fn parse_max_move_distance_from_location(
    _ini: &mut INI,
    data: &mut CleanupAreaPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.cleanup_move_range = parse_real_non_eq(tokens)?;
    Ok(())
}

pub const CLEANUP_AREA_POWER_FIELDS: &[FieldParse<CleanupAreaPowerModuleData>] = &[FieldParse {
    token: "MaxMoveDistanceFromLocation",
    parse: parse_max_move_distance_from_location,
}];

// --- DefectorSpecialPower ---

/// Module data for DefectorSpecialPower.
/// Matches C++ DefectorSpecialPowerModuleData.
#[derive(Debug, Clone)]
pub struct DefectorSpecialPowerModuleData {
    pub base: SpecialPowerModuleData,
    /// The radius around the target for cursor display.
    /// Matches C++ m_fatCursorRadius.
    pub fat_cursor_radius: Real,
}

impl Default for DefectorSpecialPowerModuleData {
    fn default() -> Self {
        Self {
            base: SpecialPowerModuleData::default(),
            fat_cursor_radius: 0.0,
        }
    }
}

impl_module_data!(DefectorSpecialPowerModuleData, base: base);

fn parse_fat_cursor_radius(
    _ini: &mut INI,
    data: &mut DefectorSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.fat_cursor_radius = parse_real_non_eq(tokens)?;
    Ok(())
}

pub const DEFECTOR_SPECIAL_POWER_FIELDS: &[FieldParse<DefectorSpecialPowerModuleData>] =
    &[FieldParse {
        token: "FatCursorRadius",
        parse: parse_fat_cursor_radius,
    }];

// --- DemoralizeSpecialPower ---

/// Module data for DemoralizeSpecialPower.
/// Matches C++ DemoralizeSpecialPowerModuleData.
#[derive(Debug, Clone)]
pub struct DemoralizeSpecialPowerModuleData {
    pub base: SpecialPowerModuleData,
    /// Base range for this special power. Matches C++ m_baseRange.
    pub base_range: Real,
    /// Additional range per captured unit. Matches C++ m_bonusRangePerCaptured.
    pub bonus_range_per_captured: Real,
    /// Maximum range regardless of captured count. Matches C++ m_maxRange.
    pub max_range: Real,
    /// Base duration of demoralization in frames. Matches C++ m_baseDurationInFrames.
    pub base_duration_in_frames: UnsignedInt,
    /// Additional duration per captured unit in frames. Matches C++ m_bonusDurationPerCapturedInFrames.
    pub bonus_duration_per_captured_in_frames: UnsignedInt,
    /// Maximum duration in frames. Matches C++ m_maxDurationInFrames.
    pub max_duration_in_frames: UnsignedInt,
    /// FX list name to play. Matches C++ m_fxList.
    pub fx_list_name: String,
}

impl Default for DemoralizeSpecialPowerModuleData {
    fn default() -> Self {
        Self {
            base: SpecialPowerModuleData::default(),
            base_range: 0.0,
            bonus_range_per_captured: 0.0,
            max_range: 0.0,
            base_duration_in_frames: 0,
            bonus_duration_per_captured_in_frames: 0,
            max_duration_in_frames: 0,
            fx_list_name: String::new(),
        }
    }
}

impl_module_data!(DemoralizeSpecialPowerModuleData, base: base);

fn parse_base_range(
    _ini: &mut INI,
    data: &mut DemoralizeSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.base_range = parse_real_non_eq(tokens)?;
    Ok(())
}

fn parse_bonus_range_per_captured(
    _ini: &mut INI,
    data: &mut DemoralizeSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.bonus_range_per_captured = parse_real_non_eq(tokens)?;
    Ok(())
}

fn parse_max_range(
    _ini: &mut INI,
    data: &mut DemoralizeSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_range = parse_real_non_eq(tokens)?;
    Ok(())
}

fn parse_base_duration(
    _ini: &mut INI,
    data: &mut DemoralizeSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    // C++ uses INI::parseDurationUnsignedInt which converts seconds*30 to frames
    data.base_duration_in_frames = parse_duration_frames_non_eq(tokens)?;
    Ok(())
}

fn parse_bonus_duration_per_captured(
    _ini: &mut INI,
    data: &mut DemoralizeSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.bonus_duration_per_captured_in_frames = parse_duration_frames_non_eq(tokens)?;
    Ok(())
}

fn parse_max_duration(
    _ini: &mut INI,
    data: &mut DemoralizeSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_duration_in_frames = parse_duration_frames_non_eq(tokens)?;
    Ok(())
}

fn parse_fx_list(
    _ini: &mut INI,
    data: &mut DemoralizeSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.fx_list_name = first_non_eq_token(tokens)?.to_string();
    Ok(())
}

pub const DEMORALIZE_SPECIAL_POWER_FIELDS: &[FieldParse<DemoralizeSpecialPowerModuleData>] = &[
    FieldParse {
        token: "BaseRange",
        parse: parse_base_range,
    },
    FieldParse {
        token: "BonusRangePerCaptured",
        parse: parse_bonus_range_per_captured,
    },
    FieldParse {
        token: "MaxRange",
        parse: parse_max_range,
    },
    FieldParse {
        token: "BaseDuration",
        parse: parse_base_duration,
    },
    FieldParse {
        token: "BonusDurationPerCaptured",
        parse: parse_bonus_duration_per_captured,
    },
    FieldParse {
        token: "MaxDuration",
        parse: parse_max_duration,
    },
    FieldParse {
        token: "FXList",
        parse: parse_fx_list,
    },
];

// --- FireWeaponPower ---

/// Module data for FireWeaponPower.
/// Matches C++ FireWeaponPowerModuleData.
#[derive(Debug, Clone)]
pub struct FireWeaponPowerModuleData {
    pub base: SpecialPowerModuleData,
    /// Maximum number of shots to fire when power is activated.
    /// Matches C++ m_maxShotsToFire (default 1).
    pub max_shots_to_fire: UnsignedInt,
}

impl Default for FireWeaponPowerModuleData {
    fn default() -> Self {
        Self {
            base: SpecialPowerModuleData::default(),
            max_shots_to_fire: 1, // Matches C++ constructor default
        }
    }
}

impl_module_data!(FireWeaponPowerModuleData, base: base);

fn parse_max_shots_to_fire(
    _ini: &mut INI,
    data: &mut FireWeaponPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = first_non_eq_token(tokens)?;
    data.max_shots_to_fire = INI::parse_unsigned_int(token)?;
    Ok(())
}

pub const FIRE_WEAPON_POWER_FIELDS: &[FieldParse<FireWeaponPowerModuleData>] = &[FieldParse {
    token: "MaxShotsToFire",
    parse: parse_max_shots_to_fire,
}];

// --- OCLSpecialPower ---

/// OCL create location type. Matches C++ OCLCreateLocType enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum OCLCreateLocType {
    /// CREATE_AT_EDGE_NEAR_SOURCE
    CreateAtEdgeNearSource = 0,
    /// CREATE_AT_EDGE_NEAR_TARGET
    CreateAtEdgeNearTarget = 1,
    /// CREATE_AT_LOCATION
    CreateAtLocation = 2,
    /// USE_OWNER_OBJECT
    UseOwnerObject = 3,
    /// CREATE_ABOVE_LOCATION
    CreateAboveLocation = 4,
    /// CREATE_AT_EDGE_FARTHEST_FROM_TARGET
    CreateAtEdgeFarthestFromTarget = 5,
}

impl Default for OCLCreateLocType {
    fn default() -> Self {
        OCLCreateLocType::CreateAtEdgeNearSource
    }
}

/// OCL upgrade pair: a science prerequisite maps to a different OCL.
/// Matches C++ OCLSpecialPowerModuleData::Upgrades.
#[derive(Debug, Clone)]
pub struct OCLUpgrade {
    /// Science that unlocks this OCL variant
    pub science: ScienceType,
    /// Name of the object creation list
    pub ocl_name: AsciiString,
}

impl Default for OCLUpgrade {
    fn default() -> Self {
        Self {
            science: SCIENCE_INVALID,
            ocl_name: AsciiString::default(),
        }
    }
}

/// Module data for OCLSpecialPower.
/// Matches C++ OCLSpecialPowerModuleData.
#[derive(Debug, Clone)]
pub struct OclSpecialPowerModuleData {
    pub base: SpecialPowerModuleData,
    /// Default OCL name (used when no upgrade science is met)
    pub default_ocl: AsciiString,
    /// Upgrade OCL pairs: if player has science, use that OCL instead
    pub upgrade_ocl: Vec<OCLUpgrade>,
    /// Where created objects originate from
    pub create_loc: OCLCreateLocType,
    /// Whether to adjust target position to nearest passable cell
    pub ocl_adjust_position_to_passable: bool,
    /// Reference thing template name (for construction site placement)
    pub reference_thing_name: AsciiString,
}

impl Default for OclSpecialPowerModuleData {
    fn default() -> Self {
        Self {
            base: SpecialPowerModuleData::default(),
            default_ocl: AsciiString::default(),
            upgrade_ocl: Vec::new(),
            create_loc: OCLCreateLocType::default(),
            ocl_adjust_position_to_passable: false,
            reference_thing_name: AsciiString::default(),
        }
    }
}

impl_module_data!(OclSpecialPowerModuleData, base: base);

fn parse_ocl_field(
    _ini: &mut INI,
    data: &mut OclSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.default_ocl = AsciiString::from(first_non_eq_token(tokens)?);
    Ok(())
}

fn parse_create_location(
    _ini: &mut INI,
    data: &mut OclSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = first_non_eq_token(tokens)?;
    data.create_loc = match token {
        "CREATE_AT_EDGE_NEAR_SOURCE" => OCLCreateLocType::CreateAtEdgeNearSource,
        "CREATE_AT_EDGE_NEAR_TARGET" => OCLCreateLocType::CreateAtEdgeNearTarget,
        "CREATE_AT_LOCATION" => OCLCreateLocType::CreateAtLocation,
        "USE_OWNER_OBJECT" => OCLCreateLocType::UseOwnerObject,
        "CREATE_ABOVE_LOCATION" => OCLCreateLocType::CreateAboveLocation,
        "CREATE_AT_EDGE_FARTHEST_FROM_TARGET" => OCLCreateLocType::CreateAtEdgeFarthestFromTarget,
        _ => match token.parse::<u8>() {
            Ok(0) => OCLCreateLocType::CreateAtEdgeNearSource,
            Ok(1) => OCLCreateLocType::CreateAtEdgeNearTarget,
            Ok(2) => OCLCreateLocType::CreateAtLocation,
            Ok(3) => OCLCreateLocType::UseOwnerObject,
            Ok(4) => OCLCreateLocType::CreateAboveLocation,
            Ok(5) => OCLCreateLocType::CreateAtEdgeFarthestFromTarget,
            _ => OCLCreateLocType::default(),
        },
    };
    Ok(())
}

fn parse_reference_object(
    _ini: &mut INI,
    data: &mut OclSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.reference_thing_name = AsciiString::from(first_non_eq_token(tokens)?);
    Ok(())
}

fn parse_ocl_adjust_position(
    _ini: &mut INI,
    data: &mut OclSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.ocl_adjust_position_to_passable = parse_bool_non_eq(tokens)?;
    Ok(())
}

pub fn parse_upgrade_ocl(
    ini: &mut INI,
    data: &mut OclSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    // C++ parseOCLUpgradePair: first token is science (INI::parseScience), second is OCL name
    let non_eq: Vec<&str> = tokens.iter().copied().filter(|t| *t != "=").collect();
    if non_eq.len() < 2 {
        return Err(INIError::InvalidData);
    }

    let science = parse_science_token(ini, non_eq[0]);
    let ocl_name = AsciiString::from(non_eq[1]);

    data.upgrade_ocl.push(OCLUpgrade { science, ocl_name });
    Ok(())
}

pub const OCL_SPECIAL_POWER_FIELDS: &[FieldParse<OclSpecialPowerModuleData>] = &[
    FieldParse {
        token: "OCL",
        parse: parse_ocl_field,
    },
    FieldParse {
        token: "CreateLocation",
        parse: parse_create_location,
    },
    FieldParse {
        token: "ReferenceObject",
        parse: parse_reference_object,
    },
    FieldParse {
        token: "OCLAdjustPositionToPassable",
        parse: parse_ocl_adjust_position,
    },
    FieldParse {
        token: "UpgradeOCL",
        parse: parse_upgrade_ocl,
    },
];

// --- SpecialAbility ---

#[derive(Debug, Clone, Default)]
pub struct SpecialAbilityModuleData {
    pub base: SpecialPowerModuleData,
}

impl_module_data!(SpecialAbilityModuleData, base: base);

// --- SpyVisionSpecialPower ---

/// Module data for SpyVisionSpecialPower.
/// Matches C++ SpyVisionSpecialPowerModuleData.
#[derive(Debug, Clone)]
pub struct SpyVisionSpecialPowerModuleData {
    pub base: SpecialPowerModuleData,
    /// Base duration in frames. Matches C++ m_baseDurationInFrames.
    pub base_duration_in_frames: UnsignedInt,
    /// Additional duration per captured unit in frames.
    /// Matches C++ m_bonusDurationPerCapturedInFrames.
    pub bonus_duration_per_captured_in_frames: UnsignedInt,
    /// Maximum duration in frames regardless of captured count.
    /// Matches C++ m_maxDurationInFrames.
    pub max_duration_in_frames: UnsignedInt,
}

impl Default for SpyVisionSpecialPowerModuleData {
    fn default() -> Self {
        Self {
            base: SpecialPowerModuleData::default(),
            base_duration_in_frames: 0,
            bonus_duration_per_captured_in_frames: 0,
            max_duration_in_frames: 0,
        }
    }
}

impl_module_data!(SpyVisionSpecialPowerModuleData, base: base);

fn parse_spy_base_duration(
    _ini: &mut INI,
    data: &mut SpyVisionSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    // C++ uses INI::parseDurationUnsignedInt which converts ms/seconds to frames.
    data.base_duration_in_frames = parse_duration_frames_non_eq(tokens)?;
    Ok(())
}

fn parse_spy_bonus_duration_per_captured(
    _ini: &mut INI,
    data: &mut SpyVisionSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.bonus_duration_per_captured_in_frames = parse_duration_frames_non_eq(tokens)?;
    Ok(())
}

fn parse_spy_max_duration(
    _ini: &mut INI,
    data: &mut SpyVisionSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_duration_in_frames = parse_duration_frames_non_eq(tokens)?;
    Ok(())
}

pub const SPY_VISION_SPECIAL_POWER_FIELDS: &[FieldParse<SpyVisionSpecialPowerModuleData>] = &[
    FieldParse {
        token: "BaseDuration",
        parse: parse_spy_base_duration,
    },
    FieldParse {
        token: "BonusDurationPerCaptured",
        parse: parse_spy_bonus_duration_per_captured,
    },
    FieldParse {
        token: "MaxDuration",
        parse: parse_spy_max_duration,
    },
];
