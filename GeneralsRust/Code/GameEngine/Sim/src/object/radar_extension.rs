//! The installed RadarUpdate module's per-object animation continuation.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType, RadarUpdateConfig};
use serde::{Deserialize, Serialize};

/// Authored module data for RadarUpdate (`RadarExtendTime`).
#[derive(Clone, Debug, Default)]
pub struct RadarUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub radar_extend_time: f32,
}

impl ModuleData for RadarUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn get_radar_update_config(&self) -> Option<RadarUpdateConfig> {
        Some(self.to_config())
    }
}

impl RadarUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, RADAR_UPDATE_FIELDS)
    }

    pub fn to_config(&self) -> RadarUpdateConfig {
        RadarUpdateConfig {
            radar_extend_time: self.radar_extend_time,
        }
    }

    pub fn from_config(config: RadarUpdateConfig, module_tag_name_key: NameKeyType) -> Self {
        Self {
            module_tag_name_key,
            radar_extend_time: config.radar_extend_time,
        }
    }
}

pub const RADAR_UPDATE_FIELDS: &[FieldParse<RadarUpdateModuleData>] = &[FieldParse {
    token: "RadarExtendTime",
    parse: |_ini, data, tokens| {
        let token = tokens
            .iter()
            .copied()
            .find(|t| *t != "=")
            .ok_or(INIError::InvalidData)?;
        data.radar_extend_time = INI::parse_duration_real(token)?;
        Ok(())
    },
}];

/// C++ RadarUpdate.cpp serializes these three values in this order. The
/// active flag enables radar immediately, independently of the completion latch.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RadarExtension {
    deadline: u32,
    complete: bool,
    active: bool,
}

impl RadarExtension {
    /// Zero is the original scheduler sentinel, including on frame wrap.
    pub fn deadline(&self) -> u32 {
        self.deadline
    }

    pub fn is_complete(&self) -> bool {
        self.complete
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The completion latch survives later requests (RadarUpdate.cpp:50–67).
    pub fn schedule(&mut self, deadline: u32) {
        self.deadline = deadline;
        self.active = true;
    }

    /// Publish completion before the caller updates its Drawable.
    pub fn finish_if_due(&mut self, frame: u32) -> bool {
        if self.deadline == 0 || self.complete || frame <= self.deadline {
            return false;
        }
        self.complete = true;
        self.deadline = 0;
        true
    }
}
