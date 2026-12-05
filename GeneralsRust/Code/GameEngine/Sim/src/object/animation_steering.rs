//! AnimationSteeringUpdate's per-object phase and transition deadline.

use serde::{Deserialize, Serialize};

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
