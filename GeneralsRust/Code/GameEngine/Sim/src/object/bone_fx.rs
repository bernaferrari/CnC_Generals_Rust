//! Authored BoneFXUpdate slots and damage filters from BoneFXUpdate.cpp.

use crate::damage::{DamageType, DamageTypeFlags};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::body::BodyDamageType;
use generals_game_domain::primitives::{
    FXListId, ObjectCreationListId, ParticleSystemTemplateId,
};
use serde::{Deserialize, Serialize};

pub const BONE_FX_MAX_BONES: usize = 8;
pub const BODY_DAMAGE_TYPE_COUNT: usize = 4;
const STATES: [&str; BODY_DAMAGE_TYPE_COUNT] = ["Pristine", "Damaged", "ReallyDamaged", "Rubble"];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BoneFxSlot {
    pub bone: String,
    pub only_once: bool,
    pub delay_min: f32,
    pub delay_max: f32,
    pub name: String,
}

pub type BoneFxSlots = [[Option<BoneFxSlot>; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoneFxDefinition {
    pub fx: BoneFxSlots,
    pub ocl: BoneFxSlots,
    pub psys: BoneFxSlots,
    #[serde(default = "all_damage_type_bits")]
    pub damage_fx_types: u64,
    #[serde(default = "all_damage_type_bits")]
    pub damage_ocl_types: u64,
    #[serde(default = "all_damage_type_bits")]
    pub damage_particle_types: u64,
}

fn all_damage_type_bits() -> u64 {
    DamageTypeFlags::all_flags().bits()
}

impl Default for BoneFxDefinition {
    fn default() -> Self {
        Self {
            fx: Default::default(),
            ocl: Default::default(),
            psys: Default::default(),
            damage_fx_types: all_damage_type_bits(),
            damage_ocl_types: all_damage_type_bits(),
            damage_particle_types: all_damage_type_bits(),
        }
    }
}

impl BoneFxDefinition {
    pub fn from_attributes<'a>(
        fields: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Option<Self> {
        let mut definition = Self::default();
        for (field, raw) in fields {
            let mask = if field.eq_ignore_ascii_case("DamageFXTypes") {
                &mut definition.damage_fx_types
            } else if field.eq_ignore_ascii_case("DamageOCLTypes") {
                &mut definition.damage_ocl_types
            } else if field.eq_ignore_ascii_case("DamageParticleTypes") {
                &mut definition.damage_particle_types
            } else {
                if let Some((state, slot, kind)) = slot_field(field)
                    && let Ok(value) = parse_slot(raw.split_whitespace(), kind)
                {
                    let slots = match kind {
                        BoneFxKind::FxList => &mut definition.fx,
                        BoneFxKind::ObjectCreation => &mut definition.ocl,
                        BoneFxKind::ParticleSystem => &mut definition.psys,
                    };
                    slots[state][slot] = Some(value);
                }
                continue;
            };
            if let Ok(flags) = parse_damage_filter(raw.split_whitespace()) {
                *mask = flags.bits();
            }
        }
        (!definition.is_empty()).then_some(definition)
    }

    pub fn is_empty(&self) -> bool {
        [&self.fx, &self.ocl, &self.psys]
            .into_iter()
            .flatten()
            .flatten()
            .all(Option::is_none)
    }
}

#[derive(Clone, Copy)]
pub enum BoneFxKind {
    FxList,
    ObjectCreation,
    ParticleSystem,
}

fn slot_field(field: &str) -> Option<(usize, usize, BoneFxKind)> {
    let index = field.as_bytes().last()?.checked_sub(b'1')? as usize;
    if index >= BONE_FX_MAX_BONES {
        return None;
    }
    let field = &field[..field.len() - 1];
    let (state, suffix) = STATES.iter().enumerate().find_map(|(state, prefix)| {
        field
            .split_at_checked(prefix.len())
            .filter(|(head, _)| head.eq_ignore_ascii_case(prefix))
            .map(|(_, suffix)| (state, suffix))
    })?;
    let kind = if suffix.eq_ignore_ascii_case("FXList") {
        BoneFxKind::FxList
    } else if suffix.eq_ignore_ascii_case("OCL") {
        BoneFxKind::ObjectCreation
    } else if suffix.eq_ignore_ascii_case("ParticleSystem") {
        BoneFxKind::ParticleSystem
    } else {
        return None;
    };
    Some((state, index, kind))
}

/// BoneFXUpdate.cpp:142–260. Both delay ranges are authored in milliseconds.
/// The caller uses logic RNG for FX/OCL and the client path for particles.
pub fn parse_slot<'a>(
    tokens: impl IntoIterator<Item = &'a str>,
    kind: BoneFxKind,
) -> Result<BoneFxSlot, INIError> {
    let mut tokens = tokens.into_iter().filter(|&token| token != "=");
    let bone = tagged_value(&mut tokens, "bone")?;
    let only_once = INI::parse_bool(tagged_value(&mut tokens, "onlyonce")?)?;
    let delay_min = INI::parse_duration_real(tokens.next().ok_or(INIError::InvalidData)?)?;
    let delay_max = INI::parse_duration_real(tokens.next().ok_or(INIError::InvalidData)?)?;
    let tag = match kind {
        BoneFxKind::FxList => "fxlist",
        BoneFxKind::ObjectCreation => "ocl",
        BoneFxKind::ParticleSystem => "psys",
    };
    let name = tagged_value(&mut tokens, tag)?;
    Ok(BoneFxSlot {
        bone: bone.to_owned(),
        only_once,
        delay_min,
        delay_max,
        name: if name.eq_ignore_ascii_case("none") {
            String::new()
        } else {
            name.to_owned()
        },
    })
}

fn tagged_value<'a>(
    tokens: &mut impl Iterator<Item = &'a str>,
    tag: &str,
) -> Result<&'a str, INIError> {
    let token = tokens.next().ok_or(INIError::InvalidData)?;
    let (key, value) = token.split_once(':').unwrap_or((token, ""));
    if !key.eq_ignore_ascii_case(tag) {
        return Err(INIError::InvalidData);
    }
    if value.is_empty() {
        tokens.next().ok_or(INIError::InvalidData)
    } else {
        Ok(value)
    }
}

pub fn parse_damage_filter<'a>(
    tokens: impl IntoIterator<Item = &'a str>,
) -> Result<DamageTypeFlags, INIError> {
    let mut entries = tokens
        .into_iter()
        .flat_map(|token| token.split(','))
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .peekable();
    if entries.peek().is_none() {
        return Err(INIError::InvalidData);
    }
    let mut flags = DamageTypeFlags::empty();
    for entry in entries {
        if entry.eq_ignore_ascii_case("ALL") {
            flags = DamageTypeFlags::all_flags();
        } else if entry.eq_ignore_ascii_case("NONE") {
            flags = DamageTypeFlags::empty();
        } else {
            let (add, name) = if let Some(name) = entry.strip_prefix('-') {
                (false, name)
            } else {
                (true, entry.strip_prefix('+').unwrap_or(entry))
            };
            if let Ok(damage) = name.trim().parse::<DamageType>() {
                flags.set(DamageTypeFlags::from_bits_truncate(1 << damage as u64), add);
            }
        }
    }
    Ok(flags)
}

const STATE_PRISTINE: usize = BodyDamageType::Pristine as usize;
const STATE_DAMAGED: usize = BodyDamageType::Damaged as usize;
const STATE_REALLY_DAMAGED: usize = BodyDamageType::ReallyDamaged as usize;
const STATE_RUBBLE: usize = BodyDamageType::Rubble as usize;

/// Core's resolved resources alongside the authored template shared with Main.
#[derive(Debug, Clone, Default)]
pub struct BoneFXUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub authored: BoneFxDefinition,
    pub fx_lists: [[Option<FXListId>; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
    pub object_creation_lists:
        [[Option<ObjectCreationListId>; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
    pub particle_templates:
        [[Option<ParticleSystemTemplateId>; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
}

impl ModuleData for BoneFXUpdateModuleData {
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

impl BoneFXUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, BONE_FX_UPDATE_FIELDS)
    }
}

fn parse_damage_fx_types(
    _ini: &mut INI,
    data: &mut BoneFXUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.authored.damage_fx_types = parse_damage_filter(tokens.iter().copied())?.bits();
    Ok(())
}

fn parse_damage_ocl_types(
    _ini: &mut INI,
    data: &mut BoneFXUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.authored.damage_ocl_types = parse_damage_filter(tokens.iter().copied())?.bits();
    Ok(())
}

fn parse_damage_particle_types(
    _ini: &mut INI,
    data: &mut BoneFXUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.authored.damage_particle_types = parse_damage_filter(tokens.iter().copied())?.bits();
    Ok(())
}

macro_rules! fx_list_parser {
    ($fn_name:ident, $state:expr, $idx:expr) => {
        fn $fn_name(
            _ini: &mut INI,
            data: &mut BoneFXUpdateModuleData,
            tokens: &[&str],
        ) -> Result<(), INIError> {
            let slot = parse_slot(tokens.iter().copied(), BoneFxKind::FxList)?;
            data.fx_lists[$state][$idx] = None;
            data.authored.fx[$state][$idx] = Some(slot);
            Ok(())
        }
    };
}

macro_rules! ocl_parser {
    ($fn_name:ident, $state:expr, $idx:expr) => {
        fn $fn_name(
            _ini: &mut INI,
            data: &mut BoneFXUpdateModuleData,
            tokens: &[&str],
        ) -> Result<(), INIError> {
            let slot = parse_slot(tokens.iter().copied(), BoneFxKind::ObjectCreation)?;
            data.object_creation_lists[$state][$idx] = None;
            data.authored.ocl[$state][$idx] = Some(slot);
            Ok(())
        }
    };
}

macro_rules! particle_parser {
    ($fn_name:ident, $state:expr, $idx:expr) => {
        fn $fn_name(
            _ini: &mut INI,
            data: &mut BoneFXUpdateModuleData,
            tokens: &[&str],
        ) -> Result<(), INIError> {
            let slot = parse_slot(tokens.iter().copied(), BoneFxKind::ParticleSystem)?;
            data.particle_templates[$state][$idx] = (!slot.name.is_empty())
                .then(|| NameKeyGenerator::name_to_key(&slot.name) as ParticleSystemTemplateId);
            data.authored.psys[$state][$idx] = Some(slot);
            Ok(())
        }
    };
}

fx_list_parser!(parse_pristine_fx_list1, STATE_PRISTINE, 0);
fx_list_parser!(parse_pristine_fx_list2, STATE_PRISTINE, 1);
fx_list_parser!(parse_pristine_fx_list3, STATE_PRISTINE, 2);
fx_list_parser!(parse_pristine_fx_list4, STATE_PRISTINE, 3);
fx_list_parser!(parse_pristine_fx_list5, STATE_PRISTINE, 4);
fx_list_parser!(parse_pristine_fx_list6, STATE_PRISTINE, 5);
fx_list_parser!(parse_pristine_fx_list7, STATE_PRISTINE, 6);
fx_list_parser!(parse_pristine_fx_list8, STATE_PRISTINE, 7);

fx_list_parser!(parse_damaged_fx_list1, STATE_DAMAGED, 0);
fx_list_parser!(parse_damaged_fx_list2, STATE_DAMAGED, 1);
fx_list_parser!(parse_damaged_fx_list3, STATE_DAMAGED, 2);
fx_list_parser!(parse_damaged_fx_list4, STATE_DAMAGED, 3);
fx_list_parser!(parse_damaged_fx_list5, STATE_DAMAGED, 4);
fx_list_parser!(parse_damaged_fx_list6, STATE_DAMAGED, 5);
fx_list_parser!(parse_damaged_fx_list7, STATE_DAMAGED, 6);
fx_list_parser!(parse_damaged_fx_list8, STATE_DAMAGED, 7);

fx_list_parser!(parse_really_damaged_fx_list1, STATE_REALLY_DAMAGED, 0);
fx_list_parser!(parse_really_damaged_fx_list2, STATE_REALLY_DAMAGED, 1);
fx_list_parser!(parse_really_damaged_fx_list3, STATE_REALLY_DAMAGED, 2);
fx_list_parser!(parse_really_damaged_fx_list4, STATE_REALLY_DAMAGED, 3);
fx_list_parser!(parse_really_damaged_fx_list5, STATE_REALLY_DAMAGED, 4);
fx_list_parser!(parse_really_damaged_fx_list6, STATE_REALLY_DAMAGED, 5);
fx_list_parser!(parse_really_damaged_fx_list7, STATE_REALLY_DAMAGED, 6);
fx_list_parser!(parse_really_damaged_fx_list8, STATE_REALLY_DAMAGED, 7);

fx_list_parser!(parse_rubble_fx_list1, STATE_RUBBLE, 0);
fx_list_parser!(parse_rubble_fx_list2, STATE_RUBBLE, 1);
fx_list_parser!(parse_rubble_fx_list3, STATE_RUBBLE, 2);
fx_list_parser!(parse_rubble_fx_list4, STATE_RUBBLE, 3);
fx_list_parser!(parse_rubble_fx_list5, STATE_RUBBLE, 4);
fx_list_parser!(parse_rubble_fx_list6, STATE_RUBBLE, 5);
fx_list_parser!(parse_rubble_fx_list7, STATE_RUBBLE, 6);
fx_list_parser!(parse_rubble_fx_list8, STATE_RUBBLE, 7);

ocl_parser!(parse_pristine_ocl1, STATE_PRISTINE, 0);
ocl_parser!(parse_pristine_ocl2, STATE_PRISTINE, 1);
ocl_parser!(parse_pristine_ocl3, STATE_PRISTINE, 2);
ocl_parser!(parse_pristine_ocl4, STATE_PRISTINE, 3);
ocl_parser!(parse_pristine_ocl5, STATE_PRISTINE, 4);
ocl_parser!(parse_pristine_ocl6, STATE_PRISTINE, 5);
ocl_parser!(parse_pristine_ocl7, STATE_PRISTINE, 6);
ocl_parser!(parse_pristine_ocl8, STATE_PRISTINE, 7);

ocl_parser!(parse_damaged_ocl1, STATE_DAMAGED, 0);
ocl_parser!(parse_damaged_ocl2, STATE_DAMAGED, 1);
ocl_parser!(parse_damaged_ocl3, STATE_DAMAGED, 2);
ocl_parser!(parse_damaged_ocl4, STATE_DAMAGED, 3);
ocl_parser!(parse_damaged_ocl5, STATE_DAMAGED, 4);
ocl_parser!(parse_damaged_ocl6, STATE_DAMAGED, 5);
ocl_parser!(parse_damaged_ocl7, STATE_DAMAGED, 6);
ocl_parser!(parse_damaged_ocl8, STATE_DAMAGED, 7);

ocl_parser!(parse_really_damaged_ocl1, STATE_REALLY_DAMAGED, 0);
ocl_parser!(parse_really_damaged_ocl2, STATE_REALLY_DAMAGED, 1);
ocl_parser!(parse_really_damaged_ocl3, STATE_REALLY_DAMAGED, 2);
ocl_parser!(parse_really_damaged_ocl4, STATE_REALLY_DAMAGED, 3);
ocl_parser!(parse_really_damaged_ocl5, STATE_REALLY_DAMAGED, 4);
ocl_parser!(parse_really_damaged_ocl6, STATE_REALLY_DAMAGED, 5);
ocl_parser!(parse_really_damaged_ocl7, STATE_REALLY_DAMAGED, 6);
ocl_parser!(parse_really_damaged_ocl8, STATE_REALLY_DAMAGED, 7);

ocl_parser!(parse_rubble_ocl1, STATE_RUBBLE, 0);
ocl_parser!(parse_rubble_ocl2, STATE_RUBBLE, 1);
ocl_parser!(parse_rubble_ocl3, STATE_RUBBLE, 2);
ocl_parser!(parse_rubble_ocl4, STATE_RUBBLE, 3);
ocl_parser!(parse_rubble_ocl5, STATE_RUBBLE, 4);
ocl_parser!(parse_rubble_ocl6, STATE_RUBBLE, 5);
ocl_parser!(parse_rubble_ocl7, STATE_RUBBLE, 6);
ocl_parser!(parse_rubble_ocl8, STATE_RUBBLE, 7);

particle_parser!(parse_pristine_particle1, STATE_PRISTINE, 0);
particle_parser!(parse_pristine_particle2, STATE_PRISTINE, 1);
particle_parser!(parse_pristine_particle3, STATE_PRISTINE, 2);
particle_parser!(parse_pristine_particle4, STATE_PRISTINE, 3);
particle_parser!(parse_pristine_particle5, STATE_PRISTINE, 4);
particle_parser!(parse_pristine_particle6, STATE_PRISTINE, 5);
particle_parser!(parse_pristine_particle7, STATE_PRISTINE, 6);
particle_parser!(parse_pristine_particle8, STATE_PRISTINE, 7);

particle_parser!(parse_damaged_particle1, STATE_DAMAGED, 0);
particle_parser!(parse_damaged_particle2, STATE_DAMAGED, 1);
particle_parser!(parse_damaged_particle3, STATE_DAMAGED, 2);
particle_parser!(parse_damaged_particle4, STATE_DAMAGED, 3);
particle_parser!(parse_damaged_particle5, STATE_DAMAGED, 4);
particle_parser!(parse_damaged_particle6, STATE_DAMAGED, 5);
particle_parser!(parse_damaged_particle7, STATE_DAMAGED, 6);
particle_parser!(parse_damaged_particle8, STATE_DAMAGED, 7);

particle_parser!(parse_really_damaged_particle1, STATE_REALLY_DAMAGED, 0);
particle_parser!(parse_really_damaged_particle2, STATE_REALLY_DAMAGED, 1);
particle_parser!(parse_really_damaged_particle3, STATE_REALLY_DAMAGED, 2);
particle_parser!(parse_really_damaged_particle4, STATE_REALLY_DAMAGED, 3);
particle_parser!(parse_really_damaged_particle5, STATE_REALLY_DAMAGED, 4);
particle_parser!(parse_really_damaged_particle6, STATE_REALLY_DAMAGED, 5);
particle_parser!(parse_really_damaged_particle7, STATE_REALLY_DAMAGED, 6);
particle_parser!(parse_really_damaged_particle8, STATE_REALLY_DAMAGED, 7);

particle_parser!(parse_rubble_particle1, STATE_RUBBLE, 0);
particle_parser!(parse_rubble_particle2, STATE_RUBBLE, 1);
particle_parser!(parse_rubble_particle3, STATE_RUBBLE, 2);
particle_parser!(parse_rubble_particle4, STATE_RUBBLE, 3);
particle_parser!(parse_rubble_particle5, STATE_RUBBLE, 4);
particle_parser!(parse_rubble_particle6, STATE_RUBBLE, 5);
particle_parser!(parse_rubble_particle7, STATE_RUBBLE, 6);
particle_parser!(parse_rubble_particle8, STATE_RUBBLE, 7);

pub const BONE_FX_UPDATE_FIELDS: &[FieldParse<BoneFXUpdateModuleData>] = &[
    FieldParse {
        token: "DamageFXTypes",
        parse: parse_damage_fx_types,
    },
    FieldParse {
        token: "DamageOCLTypes",
        parse: parse_damage_ocl_types,
    },
    FieldParse {
        token: "DamageParticleTypes",
        parse: parse_damage_particle_types,
    },
    FieldParse {
        token: "PristineFXList1",
        parse: parse_pristine_fx_list1,
    },
    FieldParse {
        token: "PristineFXList2",
        parse: parse_pristine_fx_list2,
    },
    FieldParse {
        token: "PristineFXList3",
        parse: parse_pristine_fx_list3,
    },
    FieldParse {
        token: "PristineFXList4",
        parse: parse_pristine_fx_list4,
    },
    FieldParse {
        token: "PristineFXList5",
        parse: parse_pristine_fx_list5,
    },
    FieldParse {
        token: "PristineFXList6",
        parse: parse_pristine_fx_list6,
    },
    FieldParse {
        token: "PristineFXList7",
        parse: parse_pristine_fx_list7,
    },
    FieldParse {
        token: "PristineFXList8",
        parse: parse_pristine_fx_list8,
    },
    FieldParse {
        token: "DamagedFXList1",
        parse: parse_damaged_fx_list1,
    },
    FieldParse {
        token: "DamagedFXList2",
        parse: parse_damaged_fx_list2,
    },
    FieldParse {
        token: "DamagedFXList3",
        parse: parse_damaged_fx_list3,
    },
    FieldParse {
        token: "DamagedFXList4",
        parse: parse_damaged_fx_list4,
    },
    FieldParse {
        token: "DamagedFXList5",
        parse: parse_damaged_fx_list5,
    },
    FieldParse {
        token: "DamagedFXList6",
        parse: parse_damaged_fx_list6,
    },
    FieldParse {
        token: "DamagedFXList7",
        parse: parse_damaged_fx_list7,
    },
    FieldParse {
        token: "DamagedFXList8",
        parse: parse_damaged_fx_list8,
    },
    FieldParse {
        token: "ReallyDamagedFXList1",
        parse: parse_really_damaged_fx_list1,
    },
    FieldParse {
        token: "ReallyDamagedFXList2",
        parse: parse_really_damaged_fx_list2,
    },
    FieldParse {
        token: "ReallyDamagedFXList3",
        parse: parse_really_damaged_fx_list3,
    },
    FieldParse {
        token: "ReallyDamagedFXList4",
        parse: parse_really_damaged_fx_list4,
    },
    FieldParse {
        token: "ReallyDamagedFXList5",
        parse: parse_really_damaged_fx_list5,
    },
    FieldParse {
        token: "ReallyDamagedFXList6",
        parse: parse_really_damaged_fx_list6,
    },
    FieldParse {
        token: "ReallyDamagedFXList7",
        parse: parse_really_damaged_fx_list7,
    },
    FieldParse {
        token: "ReallyDamagedFXList8",
        parse: parse_really_damaged_fx_list8,
    },
    FieldParse {
        token: "RubbleFXList1",
        parse: parse_rubble_fx_list1,
    },
    FieldParse {
        token: "RubbleFXList2",
        parse: parse_rubble_fx_list2,
    },
    FieldParse {
        token: "RubbleFXList3",
        parse: parse_rubble_fx_list3,
    },
    FieldParse {
        token: "RubbleFXList4",
        parse: parse_rubble_fx_list4,
    },
    FieldParse {
        token: "RubbleFXList5",
        parse: parse_rubble_fx_list5,
    },
    FieldParse {
        token: "RubbleFXList6",
        parse: parse_rubble_fx_list6,
    },
    FieldParse {
        token: "RubbleFXList7",
        parse: parse_rubble_fx_list7,
    },
    FieldParse {
        token: "RubbleFXList8",
        parse: parse_rubble_fx_list8,
    },
    FieldParse {
        token: "PristineOCL1",
        parse: parse_pristine_ocl1,
    },
    FieldParse {
        token: "PristineOCL2",
        parse: parse_pristine_ocl2,
    },
    FieldParse {
        token: "PristineOCL3",
        parse: parse_pristine_ocl3,
    },
    FieldParse {
        token: "PristineOCL4",
        parse: parse_pristine_ocl4,
    },
    FieldParse {
        token: "PristineOCL5",
        parse: parse_pristine_ocl5,
    },
    FieldParse {
        token: "PristineOCL6",
        parse: parse_pristine_ocl6,
    },
    FieldParse {
        token: "PristineOCL7",
        parse: parse_pristine_ocl7,
    },
    FieldParse {
        token: "PristineOCL8",
        parse: parse_pristine_ocl8,
    },
    FieldParse {
        token: "DamagedOCL1",
        parse: parse_damaged_ocl1,
    },
    FieldParse {
        token: "DamagedOCL2",
        parse: parse_damaged_ocl2,
    },
    FieldParse {
        token: "DamagedOCL3",
        parse: parse_damaged_ocl3,
    },
    FieldParse {
        token: "DamagedOCL4",
        parse: parse_damaged_ocl4,
    },
    FieldParse {
        token: "DamagedOCL5",
        parse: parse_damaged_ocl5,
    },
    FieldParse {
        token: "DamagedOCL6",
        parse: parse_damaged_ocl6,
    },
    FieldParse {
        token: "DamagedOCL7",
        parse: parse_damaged_ocl7,
    },
    FieldParse {
        token: "DamagedOCL8",
        parse: parse_damaged_ocl8,
    },
    FieldParse {
        token: "ReallyDamagedOCL1",
        parse: parse_really_damaged_ocl1,
    },
    FieldParse {
        token: "ReallyDamagedOCL2",
        parse: parse_really_damaged_ocl2,
    },
    FieldParse {
        token: "ReallyDamagedOCL3",
        parse: parse_really_damaged_ocl3,
    },
    FieldParse {
        token: "ReallyDamagedOCL4",
        parse: parse_really_damaged_ocl4,
    },
    FieldParse {
        token: "ReallyDamagedOCL5",
        parse: parse_really_damaged_ocl5,
    },
    FieldParse {
        token: "ReallyDamagedOCL6",
        parse: parse_really_damaged_ocl6,
    },
    FieldParse {
        token: "ReallyDamagedOCL7",
        parse: parse_really_damaged_ocl7,
    },
    FieldParse {
        token: "ReallyDamagedOCL8",
        parse: parse_really_damaged_ocl8,
    },
    FieldParse {
        token: "RubbleOCL1",
        parse: parse_rubble_ocl1,
    },
    FieldParse {
        token: "RubbleOCL2",
        parse: parse_rubble_ocl2,
    },
    FieldParse {
        token: "RubbleOCL3",
        parse: parse_rubble_ocl3,
    },
    FieldParse {
        token: "RubbleOCL4",
        parse: parse_rubble_ocl4,
    },
    FieldParse {
        token: "RubbleOCL5",
        parse: parse_rubble_ocl5,
    },
    FieldParse {
        token: "RubbleOCL6",
        parse: parse_rubble_ocl6,
    },
    FieldParse {
        token: "RubbleOCL7",
        parse: parse_rubble_ocl7,
    },
    FieldParse {
        token: "RubbleOCL8",
        parse: parse_rubble_ocl8,
    },
    FieldParse {
        token: "PristineParticleSystem1",
        parse: parse_pristine_particle1,
    },
    FieldParse {
        token: "PristineParticleSystem2",
        parse: parse_pristine_particle2,
    },
    FieldParse {
        token: "PristineParticleSystem3",
        parse: parse_pristine_particle3,
    },
    FieldParse {
        token: "PristineParticleSystem4",
        parse: parse_pristine_particle4,
    },
    FieldParse {
        token: "PristineParticleSystem5",
        parse: parse_pristine_particle5,
    },
    FieldParse {
        token: "PristineParticleSystem6",
        parse: parse_pristine_particle6,
    },
    FieldParse {
        token: "PristineParticleSystem7",
        parse: parse_pristine_particle7,
    },
    FieldParse {
        token: "PristineParticleSystem8",
        parse: parse_pristine_particle8,
    },
    FieldParse {
        token: "DamagedParticleSystem1",
        parse: parse_damaged_particle1,
    },
    FieldParse {
        token: "DamagedParticleSystem2",
        parse: parse_damaged_particle2,
    },
    FieldParse {
        token: "DamagedParticleSystem3",
        parse: parse_damaged_particle3,
    },
    FieldParse {
        token: "DamagedParticleSystem4",
        parse: parse_damaged_particle4,
    },
    FieldParse {
        token: "DamagedParticleSystem5",
        parse: parse_damaged_particle5,
    },
    FieldParse {
        token: "DamagedParticleSystem6",
        parse: parse_damaged_particle6,
    },
    FieldParse {
        token: "DamagedParticleSystem7",
        parse: parse_damaged_particle7,
    },
    FieldParse {
        token: "DamagedParticleSystem8",
        parse: parse_damaged_particle8,
    },
    FieldParse {
        token: "ReallyDamagedParticleSystem1",
        parse: parse_really_damaged_particle1,
    },
    FieldParse {
        token: "ReallyDamagedParticleSystem2",
        parse: parse_really_damaged_particle2,
    },
    FieldParse {
        token: "ReallyDamagedParticleSystem3",
        parse: parse_really_damaged_particle3,
    },
    FieldParse {
        token: "ReallyDamagedParticleSystem4",
        parse: parse_really_damaged_particle4,
    },
    FieldParse {
        token: "ReallyDamagedParticleSystem5",
        parse: parse_really_damaged_particle5,
    },
    FieldParse {
        token: "ReallyDamagedParticleSystem6",
        parse: parse_really_damaged_particle6,
    },
    FieldParse {
        token: "ReallyDamagedParticleSystem7",
        parse: parse_really_damaged_particle7,
    },
    FieldParse {
        token: "ReallyDamagedParticleSystem8",
        parse: parse_really_damaged_particle8,
    },
    FieldParse {
        token: "RubbleParticleSystem1",
        parse: parse_rubble_particle1,
    },
    FieldParse {
        token: "RubbleParticleSystem2",
        parse: parse_rubble_particle2,
    },
    FieldParse {
        token: "RubbleParticleSystem3",
        parse: parse_rubble_particle3,
    },
    FieldParse {
        token: "RubbleParticleSystem4",
        parse: parse_rubble_particle4,
    },
    FieldParse {
        token: "RubbleParticleSystem5",
        parse: parse_rubble_particle5,
    },
    FieldParse {
        token: "RubbleParticleSystem6",
        parse: parse_rubble_particle6,
    },
    FieldParse {
        token: "RubbleParticleSystem7",
        parse: parse_rubble_particle7,
    },
    FieldParse {
        token: "RubbleParticleSystem8",
        parse: parse_rubble_particle8,
    },
];
