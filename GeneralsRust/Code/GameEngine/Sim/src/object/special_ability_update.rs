//! Authored module data for `SpecialAbilityUpdate`.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Real, UnsignedInt};

pub const SPECIAL_ABILITY_HUGE_DISTANCE: Real = 10000000.0;

/// Module data for `SpecialAbilityUpdate`.
#[derive(Debug, Clone)]
pub struct SpecialAbilityUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub special_object_name: AsciiString,
    pub special_object_attach_to_bone_name: AsciiString,
    pub special_power_template: Option<String>,
    pub start_ability_range: Real,
    pub ability_abort_range: Real,
    pub pack_unpack_variation_factor: Real,
    pub flee_range_after_completion: Real,
    pub effect_value: i32,
    pub award_xp_for_triggering: i32,
    pub skill_points_for_triggering: i32,
    pub preparation_frames: u32,
    pub persistent_prep_frames: u32,
    pub effect_duration: u32,
    pub max_special_objects: u32,
    pub pack_time: u32,
    pub unpack_time: u32,
    pub pre_trigger_unstealth_frames: u32,
    pub skip_packing_with_no_target: bool,
    pub special_objects_persistent: bool,
    pub unique_special_object_targets: bool,
    pub special_objects_persist_when_owner_dies: bool,
    pub flip_object_after_packing: bool,
    pub flip_object_after_unpacking: bool,
    pub always_validate_special_objects: bool,
    pub do_capture_fx: bool,
    pub lose_stealth_on_trigger: bool,
    pub approach_requires_los: bool,
    pub need_to_face_target: bool,
    pub persistence_requires_recharge: bool,
    pub pack_sound: Option<String>,
    pub unpack_sound: Option<String>,
    pub prep_sound_loop: Option<String>,
    pub trigger_sound: Option<String>,
    pub disable_fx_particle_system: Option<String>,
}

impl ModuleData for SpecialAbilityUpdateModuleData {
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

impl Default for SpecialAbilityUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            special_object_name: AsciiString::new(),
            special_object_attach_to_bone_name: AsciiString::new(),
            special_power_template: None,
            start_ability_range: SPECIAL_ABILITY_HUGE_DISTANCE,
            ability_abort_range: SPECIAL_ABILITY_HUGE_DISTANCE,
            pack_unpack_variation_factor: 0.0,
            flee_range_after_completion: 0.0,
            effect_value: 1,
            award_xp_for_triggering: 0,
            skill_points_for_triggering: -1,
            preparation_frames: 0,
            persistent_prep_frames: 0,
            effect_duration: 0,
            max_special_objects: 1,
            pack_time: 0,
            unpack_time: 0,
            pre_trigger_unstealth_frames: 0,
            skip_packing_with_no_target: false,
            special_objects_persistent: false,
            unique_special_object_targets: false,
            special_objects_persist_when_owner_dies: false,
            flip_object_after_packing: false,
            flip_object_after_unpacking: false,
            always_validate_special_objects: false,
            do_capture_fx: false,
            lose_stealth_on_trigger: false,
            approach_requires_los: true,
            need_to_face_target: true,
            persistence_requires_recharge: false,
            pack_sound: None,
            unpack_sound: None,
            prep_sound_loop: None,
            trigger_sound: None,
            disable_fx_particle_system: None,
        }
    }
}

impl SpecialAbilityUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SPECIAL_ABILITY_UPDATE_FIELDS)
    }
}

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens
        .iter()
        .skip_while(|t| **t == "=")
        .find(|t| !t.is_empty())
        .copied()
}

fn parse_special_power_template(
    ini: &mut INI,
    data: &mut SpecialAbilityUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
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

fn parse_real_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_real(value)?);
    Ok(())
}

fn parse_int_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(i32),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_int(value)?);
    Ok(())
}

fn parse_duration_field(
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

fn parse_bool_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(bool),
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    setter(INI::parse_bool(value)?);
    Ok(())
}

fn parse_ascii_string_field(
    _ini: &mut INI,
    target: &mut AsciiString,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    *target = AsciiString::from(value);
    Ok(())
}

fn parse_optional_name_field(
    _ini: &mut INI,
    target: &mut Option<String>,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = first_value_token(tokens).ok_or(INIError::InvalidData)?;
    if value.eq_ignore_ascii_case("none") {
        *target = None;
    } else {
        *target = Some(value.to_string());
    }
    Ok(())
}

const SPECIAL_ABILITY_UPDATE_FIELDS: &[FieldParse<SpecialAbilityUpdateModuleData>] = &[
    FieldParse {
        token: "SpecialPowerTemplate",
        parse: parse_special_power_template,
    },
    FieldParse {
        token: "StartAbilityRange",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.start_ability_range = v, tokens)
        },
    },
    FieldParse {
        token: "AbilityAbortRange",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.ability_abort_range = v, tokens)
        },
    },
    FieldParse {
        token: "PreparationTime",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.preparation_frames = v, tokens)
        },
    },
    FieldParse {
        token: "PersistentPrepTime",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.persistent_prep_frames = v, tokens)
        },
    },
    FieldParse {
        token: "PackTime",
        parse: |ini, data, tokens| parse_duration_field(ini, &mut |v| data.pack_time = v, tokens),
    },
    FieldParse {
        token: "UnpackTime",
        parse: |ini, data, tokens| parse_duration_field(ini, &mut |v| data.unpack_time = v, tokens),
    },
    FieldParse {
        token: "PreTriggerUnstealthTime",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.pre_trigger_unstealth_frames = v, tokens)
        },
    },
    FieldParse {
        token: "SkipPackingWithNoTarget",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.skip_packing_with_no_target = v, tokens)
        },
    },
    FieldParse {
        token: "PackUnpackVariationFactor",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.pack_unpack_variation_factor = v, tokens)
        },
    },
    FieldParse {
        token: "SpecialObject",
        parse: |ini, data, tokens| {
            parse_ascii_string_field(ini, &mut data.special_object_name, tokens)
        },
    },
    FieldParse {
        token: "SpecialObjectAttachToBone",
        parse: |ini, data, tokens| {
            parse_ascii_string_field(ini, &mut data.special_object_attach_to_bone_name, tokens)
        },
    },
    FieldParse {
        token: "MaxSpecialObjects",
        parse: |ini, data, tokens| {
            parse_unsigned_field(ini, &mut |v| data.max_special_objects = v, tokens)
        },
    },
    FieldParse {
        token: "SpecialObjectsPersistent",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.special_objects_persistent = v, tokens)
        },
    },
    FieldParse {
        token: "EffectDuration",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.effect_duration = v, tokens)
        },
    },
    FieldParse {
        token: "EffectValue",
        parse: |ini, data, tokens| parse_int_field(ini, &mut |v| data.effect_value = v, tokens),
    },
    FieldParse {
        token: "UniqueSpecialObjectTargets",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.unique_special_object_targets = v, tokens)
        },
    },
    FieldParse {
        token: "SpecialObjectsPersistWhenOwnerDies",
        parse: |ini, data, tokens| {
            parse_bool_field(
                ini,
                &mut |v| data.special_objects_persist_when_owner_dies = v,
                tokens,
            )
        },
    },
    FieldParse {
        token: "AlwaysValidateSpecialObjects",
        parse: |ini, data, tokens| {
            parse_bool_field(
                ini,
                &mut |v| data.always_validate_special_objects = v,
                tokens,
            )
        },
    },
    FieldParse {
        token: "FlipOwnerAfterPacking",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.flip_object_after_packing = v, tokens)
        },
    },
    FieldParse {
        token: "FlipOwnerAfterUnpacking",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.flip_object_after_unpacking = v, tokens)
        },
    },
    FieldParse {
        token: "FleeRangeAfterCompletion",
        parse: |ini, data, tokens| {
            parse_real_field(ini, &mut |v| data.flee_range_after_completion = v, tokens)
        },
    },
    FieldParse {
        token: "DisableFXParticleSystem",
        parse: |ini, data, tokens| {
            parse_optional_name_field(ini, &mut data.disable_fx_particle_system, tokens)
        },
    },
    FieldParse {
        token: "DoCaptureFX",
        parse: |ini, data, tokens| parse_bool_field(ini, &mut |v| data.do_capture_fx = v, tokens),
    },
    FieldParse {
        token: "PackSound",
        parse: |ini, data, tokens| parse_optional_name_field(ini, &mut data.pack_sound, tokens),
    },
    FieldParse {
        token: "UnpackSound",
        parse: |ini, data, tokens| parse_optional_name_field(ini, &mut data.unpack_sound, tokens),
    },
    FieldParse {
        token: "PrepSoundLoop",
        parse: |ini, data, tokens| {
            parse_optional_name_field(ini, &mut data.prep_sound_loop, tokens)
        },
    },
    FieldParse {
        token: "TriggerSound",
        parse: |ini, data, tokens| parse_optional_name_field(ini, &mut data.trigger_sound, tokens),
    },
    FieldParse {
        token: "LoseStealthOnTrigger",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.lose_stealth_on_trigger = v, tokens)
        },
    },
    FieldParse {
        token: "AwardXPForTriggering",
        parse: |ini, data, tokens| {
            parse_int_field(ini, &mut |v| data.award_xp_for_triggering = v, tokens)
        },
    },
    FieldParse {
        token: "SkillPointsForTriggering",
        parse: |ini, data, tokens| {
            parse_int_field(ini, &mut |v| data.skill_points_for_triggering = v, tokens)
        },
    },
    FieldParse {
        token: "ApproachRequiresLOS",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.approach_requires_los = v, tokens)
        },
    },
    FieldParse {
        token: "NeedToFaceTarget",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.need_to_face_target = v, tokens)
        },
    },
    FieldParse {
        token: "PersistenceRequiresRecharge",
        parse: |ini, data, tokens| {
            parse_bool_field(ini, &mut |v| data.persistence_requires_recharge = v, tokens)
        },
    },
];
