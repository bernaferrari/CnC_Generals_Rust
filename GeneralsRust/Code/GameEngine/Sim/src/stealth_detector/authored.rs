//! Authored detection settings for StealthDetectorUpdate.

use crate::kind_of::classic::parse_kind_of_mask;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Real, UnsignedInt};

/// Module data for StealthDetectorUpdate
#[derive(Clone, Debug)]
pub struct StealthDetectorUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub update_rate: UnsignedInt,
    pub detection_range: Real,
    pub initially_disabled: Bool,
    pub ping_sound: Option<String>,
    pub loud_ping_sound: Option<String>,
    pub ir_beacon_particle_sys: Option<String>,
    pub ir_particle_sys: Option<String>,
    pub ir_bright_particle_sys: Option<String>,
    pub ir_grid_particle_sys: Option<String>,
    pub ir_particle_sys_bone: String,
    pub extra_detect_kindof: u128,
    pub extra_detect_kindof_not: u128,
    pub can_detect_while_garrisoned: Bool,
    pub can_detect_while_transported: Bool,
}

impl Default for StealthDetectorUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            update_rate: 1,
            detection_range: 0.0,
            initially_disabled: false,
            ping_sound: None,
            loud_ping_sound: None,
            ir_beacon_particle_sys: None,
            ir_particle_sys: None,
            ir_bright_particle_sys: None,
            ir_grid_particle_sys: None,
            ir_particle_sys_bone: String::new(),
            extra_detect_kindof: 0,
            extra_detect_kindof_not: 0,
            can_detect_while_garrisoned: false,
            can_detect_while_transported: false,
        }
    }
}

impl ModuleData for StealthDetectorUpdateModuleData {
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

// C++ transfers the UpdateModule and its enabled flag. The receiving
// content admits these authored template settings from INI.
impl Snapshotable for StealthDetectorUpdateModuleData {
    fn crc(&self, _xfer: &mut dyn Xfer) -> Result<(), String> {
        Ok(())
    }

    fn xfer(&mut self, _xfer: &mut dyn Xfer) -> Result<(), String> {
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl StealthDetectorUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, STEALTH_DETECTOR_UPDATE_FIELDS)
    }
}

fn first_value<'a>(tokens: &[&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn optional_name(tokens: &[&str]) -> Result<Option<String>, INIError> {
    let token = first_value(tokens)?;
    Ok((!token.eq_ignore_ascii_case("NONE")).then(|| token.to_owned()))
}

// Field order follows StealthDetectorUpdate.cpp:43–57.
const STEALTH_DETECTOR_UPDATE_FIELDS: &[FieldParse<StealthDetectorUpdateModuleData>] = &[
    FieldParse {
        token: "DetectionRate",
        parse: |_, data, tokens| {
            data.update_rate = INI::parse_duration_unsigned_int(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DetectionRange",
        parse: |_, data, tokens| {
            data.detection_range = INI::parse_real(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "InitiallyDisabled",
        parse: |_, data, tokens| {
            data.initially_disabled = INI::parse_bool(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "PingSound",
        parse: |_, data, tokens| {
            data.ping_sound = optional_name(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "LoudPingSound",
        parse: |_, data, tokens| {
            data.loud_ping_sound = optional_name(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "IRBeaconParticleSysName",
        parse: |_, data, tokens| {
            data.ir_beacon_particle_sys = optional_name(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "IRParticleSysName",
        parse: |_, data, tokens| {
            data.ir_particle_sys = optional_name(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "IRBrightParticleSysName",
        parse: |_, data, tokens| {
            data.ir_bright_particle_sys = optional_name(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "IRGridParticleSysName",
        parse: |_, data, tokens| {
            data.ir_grid_particle_sys = optional_name(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "IRParticleSysBone",
        parse: |_, data, tokens| {
            data.ir_particle_sys_bone = first_value(tokens)?.to_owned();
            Ok(())
        },
    },
    FieldParse {
        token: "ExtraRequiredKindOf",
        parse: |_, data, tokens| {
            data.extra_detect_kindof = parse_kind_of_mask(tokens);
            Ok(())
        },
    },
    FieldParse {
        token: "ExtraForbiddenKindOf",
        parse: |_, data, tokens| {
            data.extra_detect_kindof_not = parse_kind_of_mask(tokens);
            Ok(())
        },
    },
    FieldParse {
        token: "CanDetectWhileGarrisoned",
        parse: |_, data, tokens| {
            data.can_detect_while_garrisoned = INI::parse_bool(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "CanDetectWhileContained",
        parse: |_, data, tokens| {
            data.can_detect_while_transported = INI::parse_bool(first_value(tokens)?)?;
            Ok(())
        },
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_detector_defaults_match_cpp_module_data() {
        let data = StealthDetectorUpdateModuleData::default();
        assert_eq!(data.update_rate, 1);
        assert_eq!(data.detection_range, 0.0);
        assert!(!data.initially_disabled);
        assert!(data.ping_sound.is_none() && data.loud_ping_sound.is_none());
        assert!(data.ir_beacon_particle_sys.is_none() && data.ir_particle_sys.is_none());
        assert!(data.ir_bright_particle_sys.is_none() && data.ir_grid_particle_sys.is_none());
        assert!(data.ir_particle_sys_bone.is_empty());
        assert_eq!(
            (data.extra_detect_kindof, data.extra_detect_kindof_not),
            (0, 0)
        );
        assert!(!data.can_detect_while_garrisoned && !data.can_detect_while_transported);
    }

    fn parse_field(data: &mut StealthDetectorUpdateModuleData, token: &str, values: &[&str]) {
        let field = STEALTH_DETECTOR_UPDATE_FIELDS
            .iter()
            .find(|field| field.token == token)
            .expect("authored detector INI field");
        (field.parse)(&mut INI::new(), data, values).unwrap();
    }

    #[test]
    fn canonical_detector_ini_uses_logic_frames_and_authored_fields() {
        let mut data = StealthDetectorUpdateModuleData::default();
        parse_field(&mut data, "DetectionRate", &["=", "1000"]);
        parse_field(&mut data, "DetectionRange", &["=", "123.5"]);
        parse_field(&mut data, "InitiallyDisabled", &["=", "Yes"]);
        parse_field(&mut data, "PingSound", &["=", "DetectorPing"]);
        parse_field(&mut data, "LoudPingSound", &["=", "NONE"]);
        parse_field(&mut data, "IRParticleSysName", &["=", "DetectorPulse"]);
        parse_field(&mut data, "IRParticleSysBone", &["=", "RadarBone"]);
        parse_field(
            &mut data,
            "ExtraRequiredKindOf",
            &["=", "INFANTRY", "VEHICLE"],
        );
        parse_field(&mut data, "ExtraForbiddenKindOf", &["=", "AIRCRAFT"]);
        parse_field(&mut data, "CanDetectWhileGarrisoned", &["=", "Yes"]);
        parse_field(&mut data, "CanDetectWhileContained", &["=", "Yes"]);
        assert_eq!(data.update_rate, 30);
        assert_eq!(data.detection_range, 123.5);
        assert!(data.initially_disabled);
        assert_eq!(data.ping_sound.as_deref(), Some("DetectorPing"));
        assert!(data.loud_ping_sound.is_none());
        assert_eq!(data.ir_particle_sys.as_deref(), Some("DetectorPulse"));
        assert_eq!(data.ir_particle_sys_bone, "RadarBone");
        assert!(data.can_detect_while_garrisoned && data.can_detect_while_transported);
        use game_engine::common::system::kind_of::KindOfMask;
        assert_eq!(
            data.extra_detect_kindof,
            (KindOfMask::INFANTRY | KindOfMask::VEHICLE).bits()
        );
        assert_eq!(data.extra_detect_kindof_not, KindOfMask::AIRCRAFT.bits());
    }
}
