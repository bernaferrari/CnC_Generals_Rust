//! Authored power plant sabotage and its receiving pickup policy.

use super::{
    CrateCollideDataAdapter, CrateCollideModuleData, first_token, parse_building_pickup,
    parse_execute_animation, parse_execute_animation_fades, parse_execute_animation_time,
    parse_execute_animation_z_rise, parse_execute_fx, parse_forbid_owner_player, parse_human_only,
    parse_pickup_science,
};
use crate::kind_of::classic::kindof_from_name;
use game_engine::common::ini::{FieldParse as IniFieldParse, INI, INIError};
use game_engine::common::rts::science::{SCIENCE_INVALID, ScienceNameFacts};
use game_engine::common::system::kind_of::KindOfMask;
use game_engine::common::thing::thing_template::AdmittedReceivingTemplate;
use serde::{Deserialize, Serialize};

/// Module data for sabotage power plant crate collide behavior
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SabotagePowerPlantCrateCollideModuleData {
    /// Base crate collide module data
    pub base: CrateCollideModuleData,
    /// Duration of power sabotage effect in frames
    pub power_sabotage_frames: u32,
}

/// Immutable fields used by CrateCollide eligibility and power-plant sabotage.
#[derive(Debug, Clone)]
pub struct PowerPlantSabotageRule {
    pub duration_frames: u32,
    pub required_kind_of: KindOfMask,
    pub forbidden_kind_of: KindOfMask,
    pub building_pickup: bool,
    pub forbid_owner: bool,
    pub human_only: bool,
    pub pickup_science: Option<String>,
}

/// Victim and source facts used by the C++ CrateCollide pickup checks.
#[derive(Debug, Clone, Copy)]
pub struct PowerPlantSabotagePickup {
    pub target_kinds: KindOfMask,
    pub target_has_ai: bool,
    pub source_above_terrain: bool,
    pub same_owner: bool,
    pub target_owner_is_human: Option<bool>,
}

impl PowerPlantSabotageRule {
    /// The owner and science checks refer to the victim receiving the crate.
    pub fn allows_pickup(
        &self,
        pickup: PowerPlantSabotagePickup,
        target_has_science: impl FnOnce(&str) -> bool,
    ) -> bool {
        let building_pickup =
            self.building_pickup && pickup.target_kinds.contains(KindOfMask::STRUCTURE);
        (building_pickup || (pickup.target_has_ai && !pickup.source_above_terrain))
            && pickup.target_kinds.contains(self.required_kind_of)
            && !pickup.target_kinds.intersects(self.forbidden_kind_of)
            && (!self.forbid_owner || !pickup.same_owner)
            && pickup.target_owner_is_human.is_none_or(|human| {
                (!self.human_only || human)
                    && self
                        .pickup_science
                        .as_deref()
                        .is_none_or(target_has_science)
            })
    }

    /// Copy the typed rules in behavior order, resolving science IDs in the
    /// catalog that parsed the template. No module borrow escapes admission.
    pub fn from_admitted_template(
        template: &AdmittedReceivingTemplate,
        sciences: &ScienceNameFacts,
    ) -> Result<Box<[Self]>, String> {
        template
            .behavior_modules()
            .iter()
            .filter(|entry| entry.name.as_str().eq_ignore_ascii_case("SabotagePowerPlantCrateCollide"))
            .map(|entry| {
                let guard = entry.data.read();
                let data = &guard
                    .downcast_ref::<CrateCollideDataAdapter<SabotagePowerPlantCrateCollideModuleData>>()
                    .ok_or_else(|| format!("Invalid power sabotage module data on '{}'", template.name()))?
                    .data;
                let base = &data.base;
                let pickup_science = if base.pickup_science == SCIENCE_INVALID {
                    None
                } else {
                    Some(sciences.name(base.pickup_science)
                        .ok_or_else(|| format!("Unknown power sabotage pickup science on '{}'", template.name()))?
                        .to_owned())
                };
                Ok(Self {
                    duration_frames: data.power_sabotage_frames,
                    required_kind_of: KindOfMask::from_bits_retain(base.required_kind_of),
                    forbidden_kind_of: KindOfMask::from_bits_retain(base.forbidden_kind_of),
                    building_pickup: base.is_building_pickup,
                    forbid_owner: base.is_forbid_owner_player,
                    human_only: base.is_human_only_pickup,
                    pickup_science,
                })
            })
            .collect()
    }
}

/// The C++ countdown is an unsigned logic-frame sum.
pub fn power_sabotage_deadline(frame: u32, duration_frames: u32) -> u32 {
    frame.wrapping_add(duration_frames)
}

impl SabotagePowerPlantCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SABOTAGE_POWER_PLANT_CRATE_COLLIDE_FIELDS)
    }
}

fn parse_kind_of_mask(existing: u128, tokens: &[&str]) -> Result<u128, INIError> {
    let value = tokens
        .iter()
        .copied()
        .filter(|token| *token != "=")
        .collect::<Vec<_>>()
        .join(" ");
    if value.is_empty() {
        return Err(INIError::InvalidData);
    }
    KindOfMask::parse_ini(KindOfMask::from_bits_retain(existing), &value)
        .map(|mask| mask.bits())
        .or_else(|_| {
            // Keep accepting old Rust enum spellings such as COMMAND_CENTER.
            value
                .split_whitespace()
                .flat_map(|token| token.split('|'))
                .filter(|token| !token.is_empty())
                .try_fold(0, |mask, token| {
                    kindof_from_name(token)
                        .map(|kind| mask | kind.cpp_mask())
                        .ok_or(INIError::InvalidData)
                })
        })
}

fn parse_required_kind_of(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.required_kind_of = parse_kind_of_mask(data.required_kind_of, tokens)?;
    Ok(())
}

fn parse_forbidden_kind_of(
    _ini: &mut INI,
    data: &mut CrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.forbidden_kind_of = parse_kind_of_mask(data.forbidden_kind_of, tokens)?;
    Ok(())
}

fn parse_sabotage_power_duration(
    _ini: &mut INI,
    data: &mut SabotagePowerPlantCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.power_sabotage_frames = INI::parse_duration_unsigned_int(first_token(tokens)?)?;
    Ok(())
}

const SABOTAGE_POWER_PLANT_CRATE_COLLIDE_FIELDS: &[IniFieldParse<
    SabotagePowerPlantCrateCollideModuleData,
>] = crate_fields![
    kind_of = (parse_required_kind_of, parse_forbidden_kind_of);
    "SabotagePowerDuration" => parse_sabotage_power_duration,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sabotage_power_duration_parse_from_ini_uses_cpp_duration_frames() {
        let mut data = SabotagePowerPlantCrateCollideModuleData::default();
        let mut ini = INI::new();
        ini.with_inline_source(
            "SabotagePowerDuration = 1500ms\n\
             RequiredKindOf = FS_POWER\n\
             End\n",
            |ini| data.parse_from_ini(ini),
        )
        .expect("sabotage power plant ini parses");

        assert_eq!(data.power_sabotage_frames, 45);
        assert_ne!(
            data.base.required_kind_of & (crate::kind_of::classic::KindOf::FSPower.cpp_mask()),
            0
        );
    }

    #[test]
    fn power_sabotage_pickup_preserves_building_override_and_victim_restrictions() {
        let rule = PowerPlantSabotageRule {
            duration_frames: 30,
            required_kind_of: KindOfMask::FS_POWER,
            forbidden_kind_of: KindOfMask::AIRCRAFT,
            building_pickup: true,
            forbid_owner: true,
            human_only: true,
            pickup_science: Some("SCIENCE_TargetLicense".into()),
        };
        let mut pickup = PowerPlantSabotagePickup {
            target_kinds: KindOfMask::STRUCTURE | KindOfMask::FS_POWER,
            target_has_ai: false,
            source_above_terrain: true,
            same_owner: false,
            target_owner_is_human: Some(true),
        };
        assert!(!rule.allows_pickup(pickup, |_| false));
        assert!(rule.allows_pickup(pickup, |science| science == "SCIENCE_TargetLicense"));
        pickup.target_owner_is_human = Some(false);
        assert!(!rule.allows_pickup(pickup, |_| true));
        pickup.target_owner_is_human = None;
        assert!(rule.allows_pickup(pickup, |_| false));
        pickup.same_owner = true;
        assert!(!rule.allows_pickup(pickup, |_| true));
        pickup.same_owner = false;
        pickup.target_kinds |= KindOfMask::AIRCRAFT;
        assert!(!rule.allows_pickup(pickup, |_| true));
    }

    #[test]
    fn sabotage_power_duration_rejects_missing_value_like_cpp() {
        let mut data = SabotagePowerPlantCrateCollideModuleData::default();
        let mut ini = INI::new();

        let err = parse_sabotage_power_duration(&mut ini, &mut data, &["="])
            .expect_err("missing duration should fail");

        assert!(matches!(err, INIError::InvalidData));
        assert_eq!(data.power_sabotage_frames, 0);
    }
}
