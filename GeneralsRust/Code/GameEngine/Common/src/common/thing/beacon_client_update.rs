//! Authored BeaconClientUpdate module data and pure smoke-template selection.
//!
//! The behavior module is GameClient-owned; these data/helper pieces stay in
//! Common because host beacon presentation can exist without a GameClient.

use crate::common::{
    ini::{FieldParse, INI, INIError},
    system::{Snapshotable, Xfer},
    thing::module::{BeaconClientUpdateConfig, ModuleData, NameKeyType},
};
use generals_game_domain::primitives::Color;
use std::any::Any;

#[derive(Debug, Clone)]
pub struct BeaconClientUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub frames_between_radar_pulses: u32,
    pub radar_pulse_duration: u32,
}

impl Default for BeaconClientUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            frames_between_radar_pulses: 30,
            radar_pulse_duration: 15,
        }
    }
}

impl BeaconClientUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, BEACON_CLIENT_UPDATE_FIELDS)
    }
}

impl Snapshotable for BeaconClientUpdateModuleData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.frames_between_radar_pulses)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.radar_pulse_duration)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl ModuleData for BeaconClientUpdateModuleData {
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn get_beacon_client_update_config(&self) -> Option<BeaconClientUpdateConfig> {
        Some(BeaconClientUpdateConfig {
            frames_between_radar_pulses: self.frames_between_radar_pulses,
            radar_pulse_duration: self.radar_pulse_duration,
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn parse_radar_pulse_frequency(
    _ini: &mut INI,
    data: &mut BeaconClientUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    data.frames_between_radar_pulses = INI::parse_duration_unsigned_int(value)?;
    Ok(())
}

fn parse_radar_pulse_duration(
    _ini: &mut INI,
    data: &mut BeaconClientUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    data.radar_pulse_duration = INI::parse_duration_unsigned_int(value)?;
    Ok(())
}

const BEACON_CLIENT_UPDATE_FIELDS: &[FieldParse<BeaconClientUpdateModuleData>] = &[
    FieldParse {
        token: "RadarPulseFrequency",
        parse: parse_radar_pulse_frequency,
    },
    FieldParse {
        token: "RadarPulseDuration",
        parse: parse_radar_pulse_duration,
    },
];

/// C++ BeaconClientUpdate smoke-template selection: exact house-color template
/// when present, otherwise the white template plus an explicit tint.
pub fn resolve_beacon_smoke_template_with_lookup(
    color: Color,
    mut template_exists: impl FnMut(&str) -> bool,
) -> Option<(String, Option<Color>)> {
    let rgb = ((color.r as u32) << 16) | ((color.g as u32) << 8) | color.b as u32;
    let exact = format!("BeaconSmoke{rgb:06X}");
    if template_exists(&exact) {
        return Some((exact, None));
    }

    let fallback = "BeaconSmokeFFFFFF";
    template_exists(fallback).then(|| (fallback.to_string(), Some(color)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_radar_pulse_fields_accept_duration_suffixes() {
        let mut ini = INI::new();
        let mut data = BeaconClientUpdateModuleData::default();
        parse_radar_pulse_frequency(&mut ini, &mut data, &["1.5s"]).expect("frequency");
        parse_radar_pulse_duration(&mut ini, &mut data, &["500ms"]).expect("duration");
        assert_eq!(data.frames_between_radar_pulses, 45);
        assert_eq!(data.radar_pulse_duration, 15);
    }
}
