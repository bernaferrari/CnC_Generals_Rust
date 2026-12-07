//! Request-assistance arithmetic shared by weapon owners.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{BaseModuleData, ModuleData, NameKeyType};
use generals_game_domain::weapon::WeaponSlotType;
use glam::Vec3;

/// Authored clip budget and slot for AssistedTargetingUpdate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AssistedTargeting {
    /// The signed C++ Int is stored as its bit pattern.
    pub clip_size: u32,
    pub weapon_slot: u8,
}

impl Default for AssistedTargeting {
    fn default() -> Self {
        Self {
            clip_size: 1,
            weapon_slot: 0,
        }
    }
}

/// The immutable AssistedTargetingUpdate INI fields admitted by both factories.
#[derive(Clone, Debug)]
pub struct AssistedTargetingUpdateModuleData {
    pub base: BaseModuleData,
    pub targeting: AssistedTargeting,
    pub laser_from_assisted_name: AsciiString,
    pub laser_to_target_name: AsciiString,
}

impl Default for AssistedTargetingUpdateModuleData {
    fn default() -> Self {
        Self {
            base: BaseModuleData::new(),
            targeting: AssistedTargeting::default(),
            laser_from_assisted_name: AsciiString::default(),
            laser_to_target_name: AsciiString::default(),
        }
    }
}

impl ModuleData for AssistedTargetingUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl Snapshotable for AssistedTargetingUpdateModuleData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

impl AssistedTargetingUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, ASSISTED_TARGETING_UPDATE_FIELDS)
    }
}

fn parse_clip_size(
    _ini: &mut INI,
    data: &mut AssistedTargetingUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    data.targeting.clip_size = tokens[0]
        .parse::<i32>()
        .map_err(|_| INIError::InvalidData)? as u32;
    Ok(())
}

fn parse_weapon_slot(
    _ini: &mut INI,
    data: &mut AssistedTargetingUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    // C++ INI::parseLookupList uses exactly the names in
    // TheWeaponSlotTypeNamesLookupList (WeaponSet.h:42-48):
    // PRIMARY/SECONDARY/TERTIARY. The *_WEAPON spellings are enum identifiers,
    // not authored INI tokens, and are invalid data.
    let slot = match tokens[0].to_ascii_uppercase().as_str() {
        "PRIMARY" => WeaponSlotType::Primary,
        "SECONDARY" => WeaponSlotType::Secondary,
        "TERTIARY" => WeaponSlotType::Tertiary,
        _ => return Err(INIError::InvalidData),
    };
    data.targeting.weapon_slot = slot as u8;
    Ok(())
}

fn parse_laser_from_assisted(
    _ini: &mut INI,
    data: &mut AssistedTargetingUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    data.laser_from_assisted_name = AsciiString::from(tokens[0]);
    Ok(())
}

fn parse_laser_to_target(
    _ini: &mut INI,
    data: &mut AssistedTargetingUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    data.laser_to_target_name = AsciiString::from(tokens[0]);
    Ok(())
}

const ASSISTED_TARGETING_UPDATE_FIELDS: &[FieldParse<AssistedTargetingUpdateModuleData>] = &[
    FieldParse {
        token: "AssistingClipSize",
        parse: parse_clip_size,
    },
    FieldParse {
        token: "AssistingWeaponSlot",
        parse: parse_weapon_slot,
    },
    FieldParse {
        token: "LaserFromAssisted",
        parse: parse_laser_from_assisted,
    },
    FieldParse {
        token: "LaserToTarget",
        parse: parse_laser_to_target,
    },
];

/// C++ `Weapon::shouldRequestAssist` truth gate (Weapon.cpp:2477-2478):
/// floating-point nonzero range plus a victim. Signed ranges are not clamped.
pub fn requests_assistance(request_assist_range: f32, victim_exists: bool) -> bool {
    request_assist_range != 0.0 && victim_exists
}

/// C++ `Weapon::processRequestAssistance` center-distance test
/// (Weapon.cpp:2907-2909).
///
/// The original squares the raw authored range, so even a signed negative
/// nonzero range retains a positive radius. It also uses an early-out `>`
/// comparison: NaN distances do not enter that branch and therefore do not
/// reject the candidate. This helper intentionally preserves that comparison
/// polarity instead of rewriting it as `<=`.
pub fn within_request_assist_range(
    requester_center: Vec3,
    assistant_center: Vec3,
    request_assist_range: f32,
) -> bool {
    let dx = assistant_center.x - requester_center.x;
    let dz = assistant_center.z - requester_center.z;
    let dist_sq = dx * dx + dz * dz;
    let request_distance_squared = request_assist_range * request_assist_range;
    if dist_sq > request_distance_squared {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assisting_weapon_slot_parse_accepts_exact_ini_names_only() {
        let mut ini = INI::new();
        let mut data = AssistedTargetingUpdateModuleData::default();
        parse_weapon_slot(&mut ini, &mut data, &["secondary"]).unwrap();
        assert_eq!(data.targeting.weapon_slot, WeaponSlotType::Secondary as u8);
        parse_weapon_slot(&mut ini, &mut data, &["TERTIARY"]).unwrap();
        assert_eq!(data.targeting.weapon_slot, WeaponSlotType::Tertiary as u8);
        assert!(
            parse_weapon_slot(&mut ini, &mut data, &["SECONDARY_WEAPON"]).is_err(),
            "C++ parseLookupList recognizes only PRIMARY/SECONDARY/TERTIARY"
        );
    }

    #[test]
    fn authored_assist_preserves_signed_clip_and_distinct_laser_names() {
        let mut ini = INI::new();
        let mut data = AssistedTargetingUpdateModuleData::default();
        assert_eq!(data.targeting.clip_size, 1);
        assert_eq!(data.targeting.weapon_slot, WeaponSlotType::Primary as u8);
        parse_clip_size(&mut ini, &mut data, &["-1"]).unwrap();
        parse_laser_from_assisted(&mut ini, &mut data, &["SourceBeam"]).unwrap();
        parse_laser_to_target(&mut ini, &mut data, &["TargetBeam"]).unwrap();
        assert_eq!(data.targeting.clip_size as i32, -1);
        assert_eq!(data.laser_from_assisted_name.as_str(), "SourceBeam");
        assert_eq!(data.laser_to_target_name.as_str(), "TargetBeam");
    }

    #[test]
    fn signed_nonzero_range_squares_like_cpp() {
        let requester = Vec3::ZERO;
        assert!(within_request_assist_range(
            requester,
            Vec3::new(4.0, 0.0, 3.0),
            -5.0
        ));
        assert!(!within_request_assist_range(
            requester,
            Vec3::new(4.0, 0.0, 3.1),
            -5.0
        ));
        assert!(requests_assistance(-5.0, true));
        assert!(!requests_assistance(0.0, true));
        assert!(!requests_assistance(-5.0, false));
    }

    #[test]
    fn comparison_polarity_preserves_cpp_nan_early_out() {
        assert!(within_request_assist_range(
            Vec3::ZERO,
            Vec3::splat(f32::NAN),
            5.0
        ));
    }
}
