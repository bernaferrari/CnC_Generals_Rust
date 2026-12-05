//! Receiving Object state for the authored AnimationSteeringUpdate behavior.

use crate::game_logic::ThingTemplate;
use gamelogic::object::behavior::AnimationSteeringUpdateModuleData;
use generals_sim::object::animation_steering::{AnimationSteering, SteeringAnimation};
use serde::{Deserialize, Serialize};

#[cfg(test)]
pub const BATTLE_BUS_MIN_TRANSITION_MS: u32 = 300;
#[cfg(test)]
pub const BATTLE_BUS_MIN_TRANSITION_FRAMES: u32 = 9;

pub(crate) fn authored_animation_steering(template: &ThingTemplate) -> Option<AnimationSteering> {
    let data = template
        .authored_module_data::<AnimationSteeringUpdateModuleData>("AnimationSteeringUpdate")?;
    Some(AnimationSteering {
        transition_frames: data.transition_frames,
        ..AnimationSteering::default()
    })
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostAnimationSteeringRegistry {
    pub installed: u32,
    pub transitions: u32,
    pub left_turns: u32,
    pub right_turns: u32,
}

impl HostAnimationSteeringRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn record_install(&mut self) {
        self.installed = self.installed.saturating_add(1);
    }
    pub(crate) fn record_transition(&mut self, transition: SteeringAnimation) {
        use SteeringAnimation::{
            CenterToLeft, CenterToRight, Invalid, LeftToCenter, RightToCenter,
        };
        match transition {
            CenterToLeft | LeftToCenter => self.left_turns = self.left_turns.saturating_add(1),
            CenterToRight | RightToCenter => {
                self.right_turns = self.right_turns.saturating_add(1);
            }
            Invalid => return,
        }
        self.transitions = self.transitions.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::object::animation_steering::PhysicsTurningType;

    fn battle_bus_timing() -> AnimationSteering {
        AnimationSteering {
            transition_frames: BATTLE_BUS_MIN_TRANSITION_FRAMES,
            ..Default::default()
        }
    }

    #[test]
    fn transition_deadline_wraps_like_the_original_frame_counter() {
        let mut data = AnimationSteering {
            transition_frames: 2,
            ..Default::default()
        };
        assert_eq!(
            data.tick(u32::MAX, PhysicsTurningType::TurnNegative),
            Some(SteeringAnimation::CenterToRight)
        );
        assert_eq!(data.next_transition_frame, 1);
        assert!(data.tick(0, PhysicsTurningType::TurnNone).is_none());
        assert_eq!(
            data.tick(1, PhysicsTurningType::TurnNone),
            Some(SteeringAnimation::RightToCenter)
        );
    }

    #[test]
    fn turn_right_then_recenter() {
        let mut d = battle_bus_timing();
        let c = d.tick(0, PhysicsTurningType::TurnNegative);
        assert_eq!(c, Some(SteeringAnimation::CenterToRight));
        // During transition, ignore.
        assert!(d.tick(1, PhysicsTurningType::TurnNone).is_none());
        // After transition frames, recenter path.
        let c = d.tick(
            BATTLE_BUS_MIN_TRANSITION_FRAMES,
            PhysicsTurningType::TurnNone,
        );
        assert_eq!(c, Some(SteeringAnimation::RightToCenter));
        let c = d.tick(
            BATTLE_BUS_MIN_TRANSITION_FRAMES * 2,
            PhysicsTurningType::TurnNone,
        );
        assert_eq!(c, Some(SteeringAnimation::Invalid));
        assert_eq!(d.current_turn_anim, SteeringAnimation::Invalid);
    }

    #[test]
    fn turn_left() {
        let mut d = battle_bus_timing();
        assert_eq!(
            d.tick(0, PhysicsTurningType::TurnPositive),
            Some(SteeringAnimation::CenterToLeft)
        );
    }
}
