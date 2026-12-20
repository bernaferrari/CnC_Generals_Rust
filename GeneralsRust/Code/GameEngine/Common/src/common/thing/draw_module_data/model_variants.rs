//! The 10 `W3D*DrawModuleData` structs embedding `W3DModelDrawModuleData`.

use super::model_draw::W3DModelDrawModuleData;
use super::parse::{model_draw_line_tokens, parse_required_value};
use crate::common::ascii_string::AsciiString;
use crate::common::ini::{INI, INIError};
use crate::common::rts::{SCIENCE_INVALID, ScienceType, get_science_store};
use crate::common::thing::module::{DrawModuleData, ModuleData, NameKeyType, StaticGameLodLevel};
use generals_game_domain::primitives::Real;
use std::any::Any;

#[derive(Debug, Clone)]
pub struct W3DDependencyModelDrawModuleData {
    pub base: W3DModelDrawModuleData,
    pub attach_to_drawable_bone_in_container: AsciiString,
}

impl W3DDependencyModelDrawModuleData {
    pub fn new() -> Self {
        Self {
            base: W3DModelDrawModuleData::new(),
            attach_to_drawable_bone_in_container: AsciiString::new(),
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        loop {
            ini.read_line()?;
            if ini.is_eof() {
                return Err(INIError::EndOfFile);
            }
            let tokens = model_draw_line_tokens(ini);
            let Some(key) = tokens.first().cloned() else {
                continue;
            };
            if key.eq_ignore_ascii_case("End") {
                break;
            }
            let values = tokens
                .iter()
                .map(String::as_str)
                .skip(1)
                .filter(|t| *t != "=")
                .collect::<Vec<_>>();
            match key.to_ascii_uppercase().as_str() {
                "ATTACHTOBONEINCONTAINER" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.attach_to_drawable_bone_in_container = AsciiString::from(parsed.as_str())
                }
                _ => {
                    if !self.base.parse_ini_field(ini, key.as_str(), &values)? {
                        return Err(INIError::UnknownToken);
                    }
                }
            }
        }
        Ok(())
    }
}

impl Default for W3DDependencyModelDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DDependencyModelDrawModuleData {
    fn get_minimum_required_game_lod(&self) -> StaticGameLodLevel {
        self.base.get_minimum_required_game_lod()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl DrawModuleData for W3DDependencyModelDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone)]
pub struct W3DTruckDrawModuleData {
    pub base: W3DModelDrawModuleData,
    pub dust_effect_name: AsciiString,
    pub dirt_effect_name: AsciiString,
    pub powerslide_effect_name: AsciiString,
    pub front_left_tire_bone_name: AsciiString,
    pub front_right_tire_bone_name: AsciiString,
    pub rear_left_tire_bone_name: AsciiString,
    pub rear_right_tire_bone_name: AsciiString,
    pub mid_front_left_tire_bone_name: AsciiString,
    pub mid_front_right_tire_bone_name: AsciiString,
    pub mid_rear_left_tire_bone_name: AsciiString,
    pub mid_rear_right_tire_bone_name: AsciiString,
    pub mid_mid_left_tire_bone_name: AsciiString,
    pub mid_mid_right_tire_bone_name: AsciiString,
    pub cab_bone_name: AsciiString,
    pub trailer_bone_name: AsciiString,
    pub cab_rotation_factor: Real,
    pub trailer_rotation_factor: Real,
    pub rotation_damping_factor: Real,
    pub rotation_speed_multiplier: Real,
    pub powerslide_rotation_addition: Real,
}

impl W3DTruckDrawModuleData {
    pub fn new() -> Self {
        Self {
            base: W3DModelDrawModuleData::new(),
            dust_effect_name: AsciiString::new(),
            dirt_effect_name: AsciiString::new(),
            powerslide_effect_name: AsciiString::new(),
            front_left_tire_bone_name: AsciiString::new(),
            front_right_tire_bone_name: AsciiString::new(),
            rear_left_tire_bone_name: AsciiString::new(),
            rear_right_tire_bone_name: AsciiString::new(),
            mid_front_left_tire_bone_name: AsciiString::new(),
            mid_front_right_tire_bone_name: AsciiString::new(),
            mid_rear_left_tire_bone_name: AsciiString::new(),
            mid_rear_right_tire_bone_name: AsciiString::new(),
            mid_mid_left_tire_bone_name: AsciiString::new(),
            mid_mid_right_tire_bone_name: AsciiString::new(),
            cab_bone_name: AsciiString::new(),
            trailer_bone_name: AsciiString::new(),
            cab_rotation_factor: 0.0,
            trailer_rotation_factor: 0.0,
            rotation_damping_factor: 1.0,
            rotation_speed_multiplier: 0.0,
            powerslide_rotation_addition: 0.0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        loop {
            ini.read_line()?;
            if ini.is_eof() {
                return Err(INIError::EndOfFile);
            }
            let tokens = model_draw_line_tokens(ini);
            let Some(key) = tokens.first().cloned() else {
                continue;
            };
            if key.eq_ignore_ascii_case("End") {
                break;
            }
            let values = tokens
                .iter()
                .map(String::as_str)
                .skip(1)
                .filter(|t| *t != "=")
                .collect::<Vec<_>>();
            let handled = match key.to_ascii_uppercase().as_str() {
                "DUST" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.dust_effect_name = AsciiString::from(parsed.as_str());
                    true
                }
                "DIRTSPRAY" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.dirt_effect_name = AsciiString::from(parsed.as_str());
                    true
                }
                "POWERSLIDESPRAY" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.powerslide_effect_name = AsciiString::from(parsed.as_str());
                    true
                }
                "LEFTFRONTTIREBONE" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.front_left_tire_bone_name = AsciiString::from(parsed.as_str());
                    true
                }
                "RIGHTFRONTTIREBONE" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.front_right_tire_bone_name = AsciiString::from(parsed.as_str());
                    true
                }
                "LEFTREARTIREBONE" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.rear_left_tire_bone_name = AsciiString::from(parsed.as_str());
                    true
                }
                "RIGHTREARTIREBONE" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.rear_right_tire_bone_name = AsciiString::from(parsed.as_str());
                    true
                }
                "MIDLEFTFRONTTIREBONE" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.mid_front_left_tire_bone_name = AsciiString::from(parsed.as_str());
                    true
                }
                "MIDRIGHTFRONTTIREBONE" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.mid_front_right_tire_bone_name = AsciiString::from(parsed.as_str());
                    true
                }
                "MIDLEFTREARTIREBONE" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.mid_rear_left_tire_bone_name = AsciiString::from(parsed.as_str());
                    true
                }
                "MIDRIGHTREARTIREBONE" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.mid_rear_right_tire_bone_name = AsciiString::from(parsed.as_str());
                    true
                }
                "MIDLEFTMIDTIREBONE" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.mid_mid_left_tire_bone_name = AsciiString::from(parsed.as_str());
                    true
                }
                "MIDRIGHTMIDTIREBONE" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.mid_mid_right_tire_bone_name = AsciiString::from(parsed.as_str());
                    true
                }
                "TIREROTATIONMULTIPLIER" => {
                    self.rotation_speed_multiplier =
                        INI::parse_real(parse_required_value(&values)?)?;
                    true
                }
                "POWERSLIDEROTATIONADDITION" => {
                    self.powerslide_rotation_addition =
                        INI::parse_real(parse_required_value(&values)?)?;
                    true
                }
                "CABBONE" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.cab_bone_name = AsciiString::from(parsed.as_str());
                    true
                }
                "TRAILERBONE" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&values)?)?;
                    self.trailer_bone_name = AsciiString::from(parsed.as_str());
                    true
                }
                "CABROTATIONMULTIPLIER" => {
                    self.cab_rotation_factor = INI::parse_real(parse_required_value(&values)?)?;
                    true
                }
                "TRAILERROTATIONMULTIPLIER" => {
                    self.trailer_rotation_factor = INI::parse_real(parse_required_value(&values)?)?;
                    true
                }
                "ROTATIONDAMPING" => {
                    self.rotation_damping_factor = INI::parse_real(parse_required_value(&values)?)?;
                    true
                }
                _ => false,
            };
            if !handled && !self.base.parse_ini_field(ini, key.as_str(), &values)? {
                return Err(INIError::UnknownToken);
            }
        }
        Ok(())
    }
}

impl Default for W3DTruckDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DTruckDrawModuleData {
    fn get_minimum_required_game_lod(&self) -> StaticGameLodLevel {
        self.base.get_minimum_required_game_lod()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl DrawModuleData for W3DTruckDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone, Default)]
pub struct W3DOverlordTruckDrawModuleData {
    pub base: W3DTruckDrawModuleData,
}

impl W3DOverlordTruckDrawModuleData {
    pub fn new() -> Self {
        Self {
            base: W3DTruckDrawModuleData::new(),
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        self.base.parse_from_ini(ini)
    }
}

impl ModuleData for W3DOverlordTruckDrawModuleData {
    fn get_minimum_required_game_lod(&self) -> StaticGameLodLevel {
        self.base.get_minimum_required_game_lod()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl DrawModuleData for W3DOverlordTruckDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone, Default)]
pub struct W3DPoliceCarDrawModuleData {
    pub base: W3DTruckDrawModuleData,
}

impl W3DPoliceCarDrawModuleData {
    pub fn new() -> Self {
        Self {
            base: W3DTruckDrawModuleData::new(),
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        self.base.parse_from_ini(ini)
    }
}

impl ModuleData for W3DPoliceCarDrawModuleData {
    fn get_minimum_required_game_lod(&self) -> StaticGameLodLevel {
        self.base.get_minimum_required_game_lod()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl DrawModuleData for W3DPoliceCarDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone)]
pub struct W3DTankTruckDrawModuleData {
    pub base: W3DTruckDrawModuleData,
    pub tread_debris_name_left: AsciiString,
    pub tread_debris_name_right: AsciiString,
    pub tread_animation_rate: Real,
    pub tread_pivot_speed_fraction: Real,
    pub tread_drive_speed_fraction: Real,
}

impl W3DTankTruckDrawModuleData {
    pub fn new() -> Self {
        Self {
            base: W3DTruckDrawModuleData::new(),
            tread_debris_name_left: AsciiString::from("TrackDebrisDirtLeft"),
            tread_debris_name_right: AsciiString::from("TrackDebrisDirtRight"),
            tread_animation_rate: 0.0,
            tread_pivot_speed_fraction: 0.6,
            tread_drive_speed_fraction: 0.3,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        loop {
            ini.read_line()?;
            if ini.is_eof() {
                return Err(INIError::EndOfFile);
            }
            let tokens = ini
                .get_line_tokens()
                .into_iter()
                .map(|t| t.to_string())
                .collect::<Vec<_>>();
            let Some(key) = tokens.first().cloned() else {
                continue;
            };
            if key.eq_ignore_ascii_case("End") {
                break;
            }
            let values = tokens
                .iter()
                .map(String::as_str)
                .skip(1)
                .filter(|t| *t != "=")
                .collect::<Vec<_>>();
            let handled = match key.to_ascii_uppercase().as_str() {
                "DUST" => {
                    self.base.dust_effect_name = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "DIRTSPRAY" => {
                    self.base.dirt_effect_name = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "POWERSLIDESPRAY" => {
                    self.base.powerslide_effect_name = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "LEFTFRONTTIREBONE" => {
                    self.base.front_left_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "RIGHTFRONTTIREBONE" => {
                    self.base.front_right_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "LEFTREARTIREBONE" => {
                    self.base.rear_left_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "RIGHTREARTIREBONE" => {
                    self.base.rear_right_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "MIDLEFTFRONTTIREBONE" => {
                    self.base.mid_front_left_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "MIDRIGHTFRONTTIREBONE" => {
                    self.base.mid_front_right_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "MIDLEFTREARTIREBONE" => {
                    self.base.mid_rear_left_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "MIDRIGHTREARTIREBONE" => {
                    self.base.mid_rear_right_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "TIREROTATIONMULTIPLIER" => {
                    self.base.rotation_speed_multiplier =
                        INI::parse_real(parse_required_value(&values)?)?;
                    true
                }
                "POWERSLIDEROTATIONADDITION" => {
                    self.base.powerslide_rotation_addition =
                        INI::parse_real(parse_required_value(&values)?)?;
                    true
                }
                "TREADDEBRISLEFT" => {
                    self.tread_debris_name_left = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "TREADDEBRISRIGHT" => {
                    self.tread_debris_name_right = AsciiString::from(
                        INI::parse_ascii_string(parse_required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "TREADANIMATIONRATE" => {
                    self.tread_animation_rate =
                        INI::parse_velocity_real(parse_required_value(&values)?)?;
                    true
                }
                "TREADPIVOTSPEEDFRACTION" => {
                    self.tread_pivot_speed_fraction =
                        INI::parse_real(parse_required_value(&values)?)?;
                    true
                }
                "TREADDRIVESPEEDFRACTION" => {
                    self.tread_drive_speed_fraction =
                        INI::parse_real(parse_required_value(&values)?)?;
                    true
                }
                _ => false,
            };
            if !handled && !self.base.base.parse_ini_field(ini, key.as_str(), &values)? {
                return Err(INIError::UnknownToken);
            }
        }
        Ok(())
    }
}

impl Default for W3DTankTruckDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DTankTruckDrawModuleData {
    fn get_minimum_required_game_lod(&self) -> StaticGameLodLevel {
        self.base.get_minimum_required_game_lod()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl DrawModuleData for W3DTankTruckDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone, Default)]
pub struct W3DOverlordAircraftDrawModuleData {
    pub base: W3DModelDrawModuleData,
}

impl W3DOverlordAircraftDrawModuleData {
    pub fn new() -> Self {
        Self {
            base: W3DModelDrawModuleData::new(),
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        self.base.parse_from_ini(ini)
    }
}

impl ModuleData for W3DOverlordAircraftDrawModuleData {
    fn get_minimum_required_game_lod(&self) -> StaticGameLodLevel {
        self.base.get_minimum_required_game_lod()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl DrawModuleData for W3DOverlordAircraftDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// W3DTankDraw module data
///
/// Reference: W3DTankDrawModuleData in W3DTankDraw.h
#[derive(Debug, Clone)]
pub struct W3DTankDrawModuleData {
    /// Module tag name key
    pub module_tag_name_key: NameKeyType,

    /// Base model draw data
    pub base: W3DModelDrawModuleData,

    /// Particle system name for left tread debris
    pub tread_debris_name_left: AsciiString,

    /// Particle system name for right tread debris
    pub tread_debris_name_right: AsciiString,

    /// Tread animation rate (texture scroll per second, 1.0 = full width)
    pub tread_animation_rate: Real,

    /// Speed fraction below which pivoting is allowed
    pub tread_pivot_speed_fraction: Real,

    /// Speed fraction below which treads stop animating
    pub tread_drive_speed_fraction: Real,
}

impl W3DTankDrawModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            base: W3DModelDrawModuleData::new(),
            tread_debris_name_left: AsciiString::from("TrackDebrisDirtLeft"),
            tread_debris_name_right: AsciiString::from("TrackDebrisDirtRight"),
            tread_animation_rate: 0.0,
            tread_pivot_speed_fraction: 0.6,
            tread_drive_speed_fraction: 0.3,
        }
    }

    /// Parse module data from an INI block (base W3DModelDraw + tank-specific fields).
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        loop {
            ini.read_line()?;
            if ini.is_eof() {
                return Err(INIError::EndOfFile);
            }

            let tokens = model_draw_line_tokens(ini);
            let Some(key) = tokens.first().cloned() else {
                continue;
            };
            if key.eq_ignore_ascii_case("End") {
                break;
            }

            let value_tokens = tokens
                .iter()
                .map(String::as_str)
                .skip(1)
                .filter(|token| *token != "=")
                .collect::<Vec<_>>();

            if self.parse_ini_field(key.as_str(), &value_tokens)? {
                continue;
            }
            if self
                .base
                .parse_ini_field(ini, key.as_str(), &value_tokens)?
            {
                continue;
            }
            return Err(INIError::UnknownToken);
        }
        Ok(())
    }

    fn parse_ini_field(&mut self, key: &str, tokens: &[&str]) -> Result<bool, INIError> {
        match key.to_ascii_uppercase().as_str() {
            "TREADDEBRISLEFT" => {
                let value = INI::parse_ascii_string(parse_required_value(tokens)?)?;
                self.tread_debris_name_left = AsciiString::from(value.as_str());
                Ok(true)
            }
            "TREADDEBRISRIGHT" => {
                let value = INI::parse_ascii_string(parse_required_value(tokens)?)?;
                self.tread_debris_name_right = AsciiString::from(value.as_str());
                Ok(true)
            }
            "TREADANIMATIONRATE" => {
                self.tread_animation_rate =
                    INI::parse_velocity_real(parse_required_value(tokens)?)?;
                Ok(true)
            }
            "TREADPIVOTSPEEDFRACTION" => {
                self.tread_pivot_speed_fraction = INI::parse_real(parse_required_value(tokens)?)?;
                Ok(true)
            }
            "TREADDRIVESPEEDFRACTION" => {
                self.tread_drive_speed_fraction = INI::parse_real(parse_required_value(tokens)?)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

impl Default for W3DTankDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DTankDrawModuleData {
    fn get_minimum_required_game_lod(&self) -> StaticGameLodLevel {
        self.base.get_minimum_required_game_lod()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl DrawModuleData for W3DTankDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone)]
pub struct W3DOverlordTankDrawModuleData {
    pub base: W3DTankDrawModuleData,
}

impl W3DOverlordTankDrawModuleData {
    pub fn new() -> Self {
        Self {
            base: W3DTankDrawModuleData::new(),
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        self.base.parse_from_ini(ini)
    }
}

impl Default for W3DOverlordTankDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DOverlordTankDrawModuleData {
    fn get_minimum_required_game_lod(&self) -> StaticGameLodLevel {
        self.base.get_minimum_required_game_lod()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl DrawModuleData for W3DOverlordTankDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone)]
pub struct W3DSupplyDrawModuleData {
    pub base: W3DModelDrawModuleData,
    pub supply_bone_prefix: AsciiString,
}

impl W3DSupplyDrawModuleData {
    pub fn new() -> Self {
        Self {
            base: W3DModelDrawModuleData::new(),
            supply_bone_prefix: AsciiString::new(),
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        loop {
            ini.read_line()?;
            if ini.is_eof() {
                return Err(INIError::EndOfFile);
            }
            let tokens = ini
                .get_line_tokens()
                .into_iter()
                .map(|t| t.to_string())
                .collect::<Vec<_>>();
            let Some(key) = tokens.first().cloned() else {
                continue;
            };
            if key.eq_ignore_ascii_case("End") {
                break;
            }
            let value_tokens = tokens
                .iter()
                .map(String::as_str)
                .skip(1)
                .filter(|t| *t != "=")
                .collect::<Vec<_>>();
            match key.to_ascii_uppercase().as_str() {
                "SUPPLYBONEPREFIX" => {
                    let parsed = INI::parse_ascii_string(parse_required_value(&value_tokens)?)?;
                    self.supply_bone_prefix = AsciiString::from(parsed.as_str())
                }
                _ => {
                    if !self
                        .base
                        .parse_ini_field(ini, key.as_str(), &value_tokens)?
                    {
                        return Err(INIError::UnknownToken);
                    }
                }
            }
        }
        Ok(())
    }
}

impl Default for W3DSupplyDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DSupplyDrawModuleData {
    fn get_minimum_required_game_lod(&self) -> StaticGameLodLevel {
        self.base.get_minimum_required_game_lod()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl DrawModuleData for W3DSupplyDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone)]
pub struct W3DScienceModelDrawModuleData {
    pub base: W3DModelDrawModuleData,
    pub required_science: ScienceType,
}

impl W3DScienceModelDrawModuleData {
    pub fn new() -> Self {
        Self {
            base: W3DModelDrawModuleData::new(),
            required_science: SCIENCE_INVALID,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        loop {
            ini.read_line()?;
            if ini.is_eof() {
                return Err(INIError::EndOfFile);
            }
            let tokens = model_draw_line_tokens(ini);
            let Some(key) = tokens.first().cloned() else {
                continue;
            };
            if key.eq_ignore_ascii_case("End") {
                break;
            }
            let value_tokens = tokens
                .iter()
                .map(String::as_str)
                .skip(1)
                .filter(|t| *t != "=")
                .collect::<Vec<_>>();
            match key.to_ascii_uppercase().as_str() {
                "REQUIREDSCIENCE" => {
                    let name = parse_required_value(&value_tokens)?;
                    self.required_science = if let Some(facts) = ini.receiving_science_names() {
                        facts.science(name).ok_or(INIError::InvalidData)?
                    } else {
                        // Explicit standalone parser retains application compatibility.
                        let store = get_science_store().ok_or(INIError::InvalidData)?;
                        store.get_science_from_internal_name(name)
                    };
                }
                _ => {
                    if !self
                        .base
                        .parse_ini_field(ini, key.as_str(), &value_tokens)?
                    {
                        return Err(INIError::UnknownToken);
                    }
                }
            }
        }
        Ok(())
    }
}

impl Default for W3DScienceModelDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DScienceModelDrawModuleData {
    fn get_minimum_required_game_lod(&self) -> StaticGameLodLevel {
        self.base.get_minimum_required_game_lod()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl DrawModuleData for W3DScienceModelDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}
