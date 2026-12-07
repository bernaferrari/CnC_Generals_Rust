//! ProneUpdate.cpp damage-to-frames conversion and countdown.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::Real;
use serde::{Deserialize, Serialize};

/// Module data for ProneUpdate.
#[derive(Clone, Debug)]
pub struct ProneUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Conversion from damage dealt to number of frames we cower
    pub damage_to_frames_ratio: Real,
}

impl Default for ProneUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            damage_to_frames_ratio: 1.0,
        }
    }
}

impl ModuleData for ProneUpdateModuleData {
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

impl Snapshotable for ProneUpdateModuleData {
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

impl ProneUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, PRONE_UPDATE_FIELDS)
    }
}

fn parse_damage_to_frames_ratio(
    _ini: &mut INI,
    data: &mut ProneUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.damage_to_frames_ratio = INI::parse_real(token)?;
    Ok(())
}

const PRONE_UPDATE_FIELDS: &[FieldParse<ProneUpdateModuleData>] = &[FieldParse {
    token: "DamageToFramesRatio",
    parse: parse_damage_to_frames_ratio,
}];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProneUpdateState {
    pub prone_frames: i32,
    pub damage_to_frames_ratio: f32,
    pub model_prone: bool,
    pub no_attack: bool,
}

impl ProneUpdateState {
    pub fn new(damage_to_frames_ratio: f32) -> Self {
        Self {
            prone_frames: 0,
            damage_to_frames_ratio,
            model_prone: false,
            no_attack: false,
        }
    }

    pub fn is_prone(&self) -> bool {
        self.prone_frames > 0
    }

    /// Returns true when the prone effects start.
    pub fn go_prone_damage(&mut self, actual_damage: f32) -> bool {
        let was_prone = self.is_prone();
        self.prone_frames = frames_after_damage(
            self.prone_frames,
            actual_damage as i32,
            self.damage_to_frames_ratio,
        );
        let started = !was_prone && self.is_prone();
        if started {
            self.model_prone = true;
            self.no_attack = true;
        }
        started
    }

    /// Returns true on the recovery frame.
    pub fn tick(&mut self) -> bool {
        let recovered = tick_frames(&mut self.prone_frames);
        if recovered {
            self.model_prone = false;
            self.no_attack = false;
        }
        recovered
    }
}

pub fn frames_after_damage(frames: i32, actual_damage: i32, ratio: f32) -> i32 {
    (frames as f32 + actual_damage as f32 * ratio) as i32
}

pub fn tick_frames(frames: &mut i32) -> bool {
    if *frames <= 0 {
        return false;
    }
    *frames -= 1;
    *frames == 0
}
