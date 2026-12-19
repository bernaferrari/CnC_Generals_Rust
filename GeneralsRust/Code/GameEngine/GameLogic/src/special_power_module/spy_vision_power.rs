//! Spy Vision Special Power - Reveals area of map

use super::base_power::*;
use super::cooldown::CooldownState;
use super::targeting::TargetingInfo;
use super::types::*;
use crate::common::*;


#[derive(Debug, Clone)]
pub struct SpyVisionSpecialPowerData {
    pub base: SpecialPowerModuleData,
    pub vision_duration: Real,
}

pub struct SpyVisionSpecialPower {
    data: SpyVisionSpecialPowerData,
    cooldown: CooldownState,
    stats: SpecialPowerStats,
    active_vision_end_time: Real,
}

impl SpyVisionSpecialPower {
    fn reveal_area(
        &mut self,
        source_id: ObjectID,
        _targeting: &TargetingInfo,
        current_frame: UnsignedInt,
    ) -> Result<(), String> {
        // Duration is base frames plus a captured-unit bonus, capped at max.
        // That math lives on object/special_powers/spy_vision_special_power.rs.
        // This stub has no those INI fields, so it must not invent a duration
        // from vision_duration or shift the object id into a shroud mask.
        let _ = (source_id, current_frame);
        Ok(())
    }
}

impl SpecialPowerModuleInterface for SpyVisionSpecialPower {
    fn get_data(&self) -> &SpecialPowerModuleData {
        &self.data.base
    }
    fn get_data_mut(&mut self) -> &mut SpecialPowerModuleData {
        &mut self.data.base
    }
    fn get_cooldown_state(&self) -> &CooldownState {
        &self.cooldown
    }
    fn get_cooldown_state_mut(&mut self) -> &mut CooldownState {
        &mut self.cooldown
    }
    fn get_stats(&self) -> &SpecialPowerStats {
        &self.stats
    }
    fn get_stats_mut(&mut self) -> &mut SpecialPowerStats {
        &mut self.stats
    }

    fn try_activate(
        &mut self,
        player_id: ObjectID,
        targeting: Option<&TargetingInfo>,
        current_frame: UnsignedInt,
    ) -> ActivationResult {
        let targeting = match targeting {
            Some(t) => t,
            None => {
                return ActivationResult::InvalidTarget {
                    reason: "Spy vision power requires targeting".to_string(),
                };
            }
        };

        if self.is_on_cooldown() {
            return ActivationResult::OnCooldown {
                remaining: self.cooldown.time_remaining,
            };
        }

        if let Err(reason) = self.reveal_area(player_id, targeting, current_frame) {
            return ActivationResult::Failed { reason };
        }

        self.cooldown.start_cooldown(current_frame);
        self.stats
            .record_activation(current_frame, self.data.base.cost);
        ActivationResult::Success
    }

    fn execute(&mut self, targeting: &TargetingInfo) -> Result<(), String> {
        self.reveal_area(0, targeting, crate::helpers::TheGameLogic::get_frame())
    }
}
