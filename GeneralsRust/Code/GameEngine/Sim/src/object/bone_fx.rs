//! Authored BoneFXUpdate slots and damage filters from BoneFXUpdate.cpp.

use crate::damage::{DamageType, DamageTypeFlags};
use game_engine::common::ini::{INI, INIError};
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
