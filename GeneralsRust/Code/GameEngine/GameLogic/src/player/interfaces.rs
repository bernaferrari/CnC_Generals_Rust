use super::*;

/// Frame counter type for synchronization
pub(in crate::player) type FrameCount = UnsignedInt;

/// Special power identifier type
pub(in crate::player) type SpecialPowerID = UnsignedInt;

/// Player interface for special power cooldown management
/// Matches C++ Player class special power methods
pub(in crate::player) trait PlayerInterface: Send + Sync {
    /// Get or start special power ready frame for SharedNSync powers
    /// Matches C++ player->getOrStartSpecialPowerReadyFrame(template)
    fn get_or_start_special_power_ready_frame(
        &mut self,
        power_id: SpecialPowerID,
        current_frame: FrameCount,
    ) -> FrameCount;

    /// Express special power ready frame (set to specific frame)
    /// Matches C++ player->expressSpecialPowerReadyFrame(template, frame)
    fn express_special_power_ready_frame(&mut self, power_id: SpecialPowerID, frame: FrameCount);

    /// Reset or start special power ready frame
    /// Matches C++ player->resetOrStartSpecialPowerReadyFrame(template)
    fn reset_or_start_special_power_ready_frame(
        &mut self,
        power_id: SpecialPowerID,
        current_frame: FrameCount,
        reload_time: FrameCount,
    );

    /// Check if player has specific science
    /// Matches C++ player->hasScience(science_type)
    fn has_science(&self, science_name: &str) -> bool;

    /// Get player index
    fn get_player_index(&self) -> UnsignedInt;

    /// Whether the player builds instantly (debug/free build).
    fn builds_instantly(&self) -> bool;

    /// Access to player's money interface.
    fn get_money(&self) -> &dyn MoneyInterface;

    /// Build time modifier (handicap + power).
    fn get_build_time_modifier(&self) -> f32;

    /// Cost modifier (handicap + cheats).
    fn get_cost_modifier(&self) -> f32;
}

impl PlayerInterface for Player {
    fn get_or_start_special_power_ready_frame(
        &mut self,
        power_id: SpecialPowerID,
        current_frame: FrameCount,
    ) -> FrameCount {
        for timer in &self.special_power_ready_timers {
            if timer.template_id == power_id {
                return timer.ready_frame;
            }
        }

        let mut timer = SpecialPowerReadyTimer::new();
        timer.template_id = power_id;
        timer.ready_frame = current_frame;
        self.special_power_ready_timers.push(timer);
        current_frame
    }

    fn express_special_power_ready_frame(&mut self, power_id: SpecialPowerID, frame: FrameCount) {
        for timer in &mut self.special_power_ready_timers {
            if timer.template_id == power_id {
                timer.ready_frame = frame;
                return;
            }
        }

        let mut timer = SpecialPowerReadyTimer::new();
        timer.template_id = power_id;
        timer.ready_frame = frame;
        self.special_power_ready_timers.push(timer);
    }

    fn reset_or_start_special_power_ready_frame(
        &mut self,
        power_id: SpecialPowerID,
        current_frame: FrameCount,
        reload_time: FrameCount,
    ) {
        let ready_frame = current_frame.saturating_add(reload_time);
        for timer in &mut self.special_power_ready_timers {
            if timer.template_id == power_id {
                timer.ready_frame = ready_frame;
                return;
            }
        }

        let mut timer = SpecialPowerReadyTimer::new();
        timer.template_id = power_id;
        timer.ready_frame = ready_frame;
        self.special_power_ready_timers.push(timer);
    }

    fn has_science(&self, science_name: &str) -> bool {
        let Some(store) = get_science_store() else {
            return false;
        };
        let science = store.get_science_from_internal_name(science_name);
        ScienceAccess::has_science(self, science)
    }

    fn get_player_index(&self) -> UnsignedInt {
        self.player_index as UnsignedInt
    }

    #[cfg(any(debug_assertions, feature = "allow_debug_cheats"))]
    fn builds_instantly(&self) -> bool {
        self.builds_instantly()
    }

    #[cfg(not(any(debug_assertions, feature = "allow_debug_cheats")))]
    fn builds_instantly(&self) -> bool {
        false
    }

    fn get_money(&self) -> &dyn MoneyInterface {
        &self.money
    }

    fn get_build_time_modifier(&self) -> f32 {
        let mut modifier = self.handicap.get_build_time_multiplier();
        let energy_ratio = self.energy.supply_ratio();

        let (low_energy_penalty_modifier, min_speed, max_speed) =
            if let Some(data) = game_engine::common::ini::get_global_data() {
                let guard = data.read();
                (
                    guard.economy.low_energy_penalty_modifier,
                    guard.economy.min_low_energy_production_speed,
                    guard.economy.max_low_energy_production_speed,
                )
            } else {
                (0.5_f32, 0.5_f32, 1.0_f32)
            };

        let energy_percent = energy_ratio.min(1.0);
        let energy_short = (1.0 - energy_percent) * low_energy_penalty_modifier;
        let mut penalty_rate = 1.0 - energy_short;
        penalty_rate = penalty_rate.max(min_speed);
        if energy_percent < 1.0 {
            penalty_rate = penalty_rate.min(max_speed);
        }
        let penalty_rate = if penalty_rate <= 0.0 {
            0.01
        } else {
            penalty_rate
        };

        modifier /= penalty_rate;
        modifier
    }

    fn get_cost_modifier(&self) -> f32 {
        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            if self.builds_for_free() {
                return 0.0;
            }
        }

        self.handicap.get_cost_multiplier()
    }
}

impl game_engine::common::thing::module::Thing for Player {
    fn get_production_cost_change_percent(&self, template_name: &str) -> f32 {
        self.get_production_cost_change_percent(template_name)
    }

    fn get_production_time_change_percent(&self, template_name: &str) -> f32 {
        self.get_production_time_change_percent(template_name)
    }

    fn get_production_cost_change_based_on_kind_of(&self, kind_of: u64) -> f32 {
        self.get_production_cost_change_based_on_kind_of(kind_of as KindOfMaskType)
    }

    fn get_build_cost_handicap(&self, template: &game_engine::common::thing::ThingTemplate) -> f32 {
        if template
            .is_kind_of(game_engine::common::system::kind_of::KindOfMask::STRUCTURE.bits() as u64)
        {
            self.handicap.build_cost_buildings
        } else {
            self.handicap.build_cost_generic
        }
    }

    fn get_build_time_handicap(&self, template: &game_engine::common::thing::ThingTemplate) -> f32 {
        if template
            .is_kind_of(game_engine::common::system::kind_of::KindOfMask::STRUCTURE.bits() as u64)
        {
            self.handicap.build_time_buildings
        } else {
            self.handicap.build_time_generic
        }
    }

    fn get_energy_supply_ratio(&self) -> f32 {
        self.energy.supply_ratio()
    }

    fn builds_instantly_for_debug(&self) -> bool {
        #[cfg(any(debug_assertions, feature = "allow_debug_cheats"))]
        {
            return self.builds_instantly();
        }

        #[cfg(not(any(debug_assertions, feature = "allow_debug_cheats")))]
        {
            false
        }
    }
}

impl Default for Player {
    fn default() -> Self {
        Player::new(0)
    }
}

impl ScienceAccess for Player {
    fn has_science(&self, science: ScienceType) -> bool {
        science != SCIENCE_INVALID && self.sciences.contains(&science)
    }
}
