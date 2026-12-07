//! AnimationSteeringUpdate's per-object phase and transition deadline.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::UnsignedInt;
use serde::{Deserialize, Serialize};

/// Module data for AnimationSteeringUpdate.
#[derive(Clone, Debug)]
pub struct AnimationSteeringUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub transition_frames: UnsignedInt,
}

impl Default for AnimationSteeringUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            transition_frames: 0,
        }
    }
}

impl ModuleData for AnimationSteeringUpdateModuleData {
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

impl Snapshotable for AnimationSteeringUpdateModuleData {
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

impl AnimationSteeringUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, ANIMATION_STEERING_UPDATE_FIELDS)
    }
}

fn parse_min_transition_time(
    _ini: &mut INI,
    data: &mut AnimationSteeringUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)?;
    data.transition_frames = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

const ANIMATION_STEERING_UPDATE_FIELDS: &[FieldParse<AnimationSteeringUpdateModuleData>] =
    &[FieldParse {
        token: "MinTransitionTime",
        parse: parse_min_transition_time,
    }];

/// C++ PhysicsTurningType residual.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(i8)]
pub enum PhysicsTurningType {
    TurnNegative = -1,
    #[default]
    TurnNone = 0,
    TurnPositive = 1,
}

impl PhysicsTurningType {
    pub fn to_ordinal(self) -> i8 {
        match self {
            PhysicsTurningType::TurnNegative => -1,
            PhysicsTurningType::TurnNone => 0,
            PhysicsTurningType::TurnPositive => 1,
        }
    }
    pub fn from_ordinal(v: i8) -> Self {
        match v {
            -1 => PhysicsTurningType::TurnNegative,
            1 => PhysicsTurningType::TurnPositive,
            _ => PhysicsTurningType::TurnNone,
        }
    }
}

/// Current turn animation residual (C++ ModelConditionFlagType subset).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum SteeringAnimation {
    #[default]
    Invalid,
    CenterToRight,
    CenterToLeft,
    LeftToCenter,
    RightToCenter,
}

impl SteeringAnimation {
    pub fn from_ordinal(value: u8) -> Self {
        match value {
            1 => Self::CenterToRight,
            2 => Self::CenterToLeft,
            3 => Self::LeftToCenter,
            4 => Self::RightToCenter,
            _ => Self::Invalid,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct AnimationSteering {
    pub current_turn_anim: SteeringAnimation,
    pub next_transition_frame: u32,
    pub transition_frames: u32,
}

impl AnimationSteering {
    /// Return the new animation when the state changes. Invalid clears both
    /// recenter conditions after the object resumes moving straight.
    pub fn tick(&mut self, now: u32, turning: PhysicsTurningType) -> Option<SteeringAnimation> {
        use PhysicsTurningType::{TurnNegative, TurnNone, TurnPositive};
        use SteeringAnimation::{
            CenterToLeft, CenterToRight, Invalid, LeftToCenter, RightToCenter,
        };

        if now < self.next_transition_frame {
            return None;
        }
        let next = match (self.current_turn_anim, turning) {
            (Invalid, TurnNegative) => CenterToRight,
            (Invalid, TurnPositive) => CenterToLeft,
            (CenterToRight, TurnNone | TurnPositive) => RightToCenter,
            (CenterToLeft, TurnNone | TurnNegative) => LeftToCenter,
            (LeftToCenter | RightToCenter, TurnNone) => Invalid,
            _ => return None,
        };
        self.current_turn_anim = next;
        self.next_transition_frame = match next {
            Invalid => now,
            _ => now.wrapping_add(self.transition_frames),
        };
        Some(next)
    }
}
