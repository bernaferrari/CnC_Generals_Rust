//! Authored module data for `BattlePlanUpdate`.

use crate::kind_of::classic::{KindOf, kindof_from_name};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::upgrade::MaxHealthChangeType;
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Authored INI parameters for `BattlePlanUpdate`.
#[derive(Debug, Clone)]
pub struct BattlePlanUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub special_power_template: Option<String>,
    pub bombardment_plan_animation_frames: u32,
    pub hold_the_line_plan_animation_frames: u32,
    pub search_and_destroy_plan_animation_frames: u32,
    pub transition_idle_frames: u32,
    pub battle_plan_paralyze_frames: u32,
    pub hold_the_line_armor_damage_scalar: f32,
    pub search_and_destroy_sight_range_scalar: f32,
    pub strategy_center_search_and_destroy_sight_range_scalar: f32,
    pub strategy_center_search_and_destroy_detects_stealth: bool,
    pub strategy_center_hold_the_line_max_health_scalar: f32,
    pub strategy_center_hold_the_line_max_health_change_type: MaxHealthChangeType,
    pub valid_member_kind_of: u128,
    pub invalid_member_kind_of: u128,
    pub vision_object_name: String,
    pub bombardment_unpack_name: String,
    pub bombardment_pack_name: String,
    pub bombardment_message_label: String,
    pub bombardment_announcement_name: String,
    pub search_and_destroy_unpack_name: String,
    pub search_and_destroy_idle_name: String,
    pub search_and_destroy_pack_name: String,
    pub search_and_destroy_message_label: String,
    pub search_and_destroy_announcement_name: String,
    pub hold_the_line_unpack_name: String,
    pub hold_the_line_pack_name: String,
    pub hold_the_line_message_label: String,
    pub hold_the_line_announcement_name: String,
}

impl Default for BattlePlanUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            special_power_template: None,
            bombardment_plan_animation_frames: 0,
            hold_the_line_plan_animation_frames: 0,
            search_and_destroy_plan_animation_frames: 0,
            transition_idle_frames: 0,
            battle_plan_paralyze_frames: 0,
            hold_the_line_armor_damage_scalar: 1.0,
            search_and_destroy_sight_range_scalar: 1.0,
            strategy_center_search_and_destroy_sight_range_scalar: 1.0,
            strategy_center_search_and_destroy_detects_stealth: true,
            strategy_center_hold_the_line_max_health_scalar: 1.0,
            strategy_center_hold_the_line_max_health_change_type:
                MaxHealthChangeType::PreserveRatio,
            valid_member_kind_of: 0,
            invalid_member_kind_of: 0,
            vision_object_name: String::new(),
            bombardment_unpack_name: String::new(),
            bombardment_pack_name: String::new(),
            bombardment_message_label: String::new(),
            bombardment_announcement_name: String::new(),
            search_and_destroy_unpack_name: String::new(),
            search_and_destroy_idle_name: String::new(),
            search_and_destroy_pack_name: String::new(),
            search_and_destroy_message_label: String::new(),
            search_and_destroy_announcement_name: String::new(),
            hold_the_line_unpack_name: String::new(),
            hold_the_line_pack_name: String::new(),
            hold_the_line_message_label: String::new(),
            hold_the_line_announcement_name: String::new(),
        }
    }
}

impl ModuleData for BattlePlanUpdateModuleData {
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

impl BattlePlanUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, BATTLE_PLAN_UPDATE_FIELDS)
    }
}

#[inline]
fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn kindof_bit(kind: KindOf) -> Option<u128> {
    let mask = kind.cpp_mask();
    if mask == 0 { None } else { Some(mask) }
}

fn parse_kind_of_mask(tokens: &[&str]) -> Result<u128, INIError> {
    let mut mask = 0;
    for token in tokens.iter().copied().filter(|token| *token != "=") {
        for name in token.split(['|', '+', ',']) {
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            let kind = kindof_from_name(name).ok_or(INIError::InvalidData)?;
            mask |= kindof_bit(kind).ok_or(INIError::InvalidData)?;
        }
    }
    Ok(mask)
}

fn parse_max_health_change_type(token: &str) -> Result<MaxHealthChangeType, INIError> {
    match token.to_ascii_uppercase().as_str() {
        "SAME_CURRENTHEALTH" => Ok(MaxHealthChangeType::SameCurrentHealth),
        "PRESERVE_RATIO" => Ok(MaxHealthChangeType::PreserveRatio),
        "ADD_CURRENT_HEALTH_TOO" => Ok(MaxHealthChangeType::AddCurrentHealthToo),
        "FULLY_HEAL" => Ok(MaxHealthChangeType::FullyHeal),
        _ => Err(INIError::InvalidData),
    }
}

fn parse_special_power_template(
    ini: &mut INI,
    data: &mut BattlePlanUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = required_value(tokens)?;
    if let Some(definitions) = ini.receiving_special_power_definitions() {
        data.special_power_template = definitions
            .find_template(value)
            .map(|definition| definition.name.clone());
        return Ok(());
    }
    if value.eq_ignore_ascii_case("none") {
        data.special_power_template = None;
    } else {
        data.special_power_template = Some(value.to_string());
    }
    Ok(())
}

macro_rules! string_field {
    ($token:literal, $field:ident) => {
        FieldParse {
            token: $token,
            parse: |_, data, tokens| {
                data.$field = required_value(tokens)?.to_string();
                Ok(())
            },
        }
    };
}

pub const BATTLE_PLAN_UPDATE_FIELDS: &[FieldParse<BattlePlanUpdateModuleData>] = &[
    FieldParse {
        token: "SpecialPowerTemplate",
        parse: parse_special_power_template,
    },
    FieldParse {
        token: "BombardmentPlanAnimationTime",
        parse: |_, data, tokens| {
            data.bombardment_plan_animation_frames =
                INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "HoldTheLinePlanAnimationTime",
        parse: |_, data, tokens| {
            data.hold_the_line_plan_animation_frames =
                INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SearchAndDestroyPlanAnimationTime",
        parse: |_, data, tokens| {
            data.search_and_destroy_plan_animation_frames =
                INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "TransitionIdleTime",
        parse: |_, data, tokens| {
            data.transition_idle_frames =
                INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    string_field!("BombardmentPlanUnpackSoundName", bombardment_unpack_name),
    string_field!("BombardmentPlanPackSoundName", bombardment_pack_name),
    string_field!("BombardmentMessageLabel", bombardment_message_label),
    string_field!("BombardmentAnnouncementName", bombardment_announcement_name),
    string_field!(
        "SearchAndDestroyPlanUnpackSoundName",
        search_and_destroy_unpack_name
    ),
    string_field!(
        "SearchAndDestroyPlanIdleLoopSoundName",
        search_and_destroy_idle_name
    ),
    string_field!(
        "SearchAndDestroyPlanPackSoundName",
        search_and_destroy_pack_name
    ),
    string_field!(
        "SearchAndDestroyMessageLabel",
        search_and_destroy_message_label
    ),
    string_field!(
        "SearchAndDestroyAnnouncementName",
        search_and_destroy_announcement_name
    ),
    string_field!("HoldTheLinePlanUnpackSoundName", hold_the_line_unpack_name),
    string_field!("HoldTheLinePlanPackSoundName", hold_the_line_pack_name),
    string_field!("HoldTheLineMessageLabel", hold_the_line_message_label),
    string_field!(
        "HoldTheLineAnnouncementName",
        hold_the_line_announcement_name
    ),
    FieldParse {
        token: "ValidMemberKindOf",
        parse: |_, data, tokens| {
            data.valid_member_kind_of = parse_kind_of_mask(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "InvalidMemberKindOf",
        parse: |_, data, tokens| {
            data.invalid_member_kind_of = parse_kind_of_mask(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "BattlePlanChangeParalyzeTime",
        parse: |_, data, tokens| {
            data.battle_plan_paralyze_frames =
                INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "HoldTheLinePlanArmorDamageScalar",
        parse: |_, data, tokens| {
            data.hold_the_line_armor_damage_scalar = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SearchAndDestroyPlanSightRangeScalar",
        parse: |_, data, tokens| {
            data.search_and_destroy_sight_range_scalar = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "StrategyCenterSearchAndDestroySightRangeScalar",
        parse: |_, data, tokens| {
            data.strategy_center_search_and_destroy_sight_range_scalar =
                INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "StrategyCenterSearchAndDestroyDetectsStealth",
        parse: |_, data, tokens| {
            data.strategy_center_search_and_destroy_detects_stealth =
                INI::parse_bool(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "StrategyCenterHoldTheLineMaxHealthScalar",
        parse: |_, data, tokens| {
            data.strategy_center_hold_the_line_max_health_scalar =
                INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "StrategyCenterHoldTheLineMaxHealthChangeType",
        parse: |_, data, tokens| {
            data.strategy_center_hold_the_line_max_health_change_type =
                parse_max_health_change_type(required_value(tokens)?)?;
            Ok(())
        },
    },
    string_field!("VisionObjectName", vision_object_name),
];
