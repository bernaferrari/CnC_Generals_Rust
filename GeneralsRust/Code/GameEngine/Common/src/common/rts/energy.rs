//! Energy management system for RTS game
//!
//! This module manages energy production and consumption for players.
//! Energy is used to power buildings and various systems.
//!
//! # C++ Reference
//! Based on `/GeneralsMD/Code/GameEngine/Source/Common/RTS/Energy.cpp`
//! and `/GeneralsMD/Code/GameEngine/Include/Common/Energy.h`

use crate::common::time;

use super::handles::{FrameNumber, ObjectHandle, PlayerHandle};
use std::sync::Arc;

/// Energy management system
///
/// This class encapsulates the Player's energy use and production.
/// For consistent nomenclature, energy units are measured in "kilowatts"
/// (though that may have no bearing on reality).
///
/// # C++ Reference
/// Matches C++ class `Energy` from Energy.h lines 32-92
#[derive(Debug, Clone)]
pub struct Energy {
    /// Level of energy production, in kw
    /// C++ Reference: Energy.h line 88
    energy_production: i32,

    /// Level of energy consumption, in kw
    /// C++ Reference: Energy.h line 89
    energy_consumption: i32,

    /// If power is sabotaged, the frame will be greater than now
    /// C++ Reference: Energy.h line 90 - GLA power sabotage ability
    power_sabotaged_till_frame: FrameNumber,

    /// Handle to the owning player
    /// C++ Reference: Energy.h line 91
    owner: PlayerHandle,
}

impl Energy {
    /// Create a new Energy system
    ///
    /// # C++ Reference
    /// Energy.cpp lines 31-37
    pub fn new() -> Self {
        Self {
            energy_production: 0,
            energy_consumption: 0,
            power_sabotaged_till_frame: 0,
            owner: PlayerHandle::INVALID,
        }
    }

    /// Reset energy information to base values
    ///
    /// # C++ Reference
    /// Energy.h lines 40-45 (inline init method)
    pub fn init(&mut self, owner: PlayerHandle) {
        self.energy_production = 0;
        self.energy_consumption = 0;
        self.owner = owner;
    }

    /// Return current energy production in kilowatts
    /// Takes sabotage into account
    ///
    /// # C++ Reference
    /// Energy.cpp lines 40-48
    pub fn get_production(&self) -> i32 {
        let current_frame = time::frame();

        // C++ Energy.cpp line 42-45: Check for power sabotage
        if current_frame < self.power_sabotaged_till_frame {
            // Power sabotaged, therefore no power
            0
        } else {
            self.energy_production
        }
    }

    /// Return current energy consumption in kilowatts
    ///
    /// # C++ Reference
    /// Energy.h line 51 (inline getter)
    pub fn get_consumption(&self) -> i32 {
        self.energy_consumption
    }

    /// Check if we have sufficient power
    ///
    /// # C++ Reference
    /// Energy.cpp lines 68-76
    pub fn has_sufficient_power(&self) -> bool {
        let current_frame = time::frame();

        // C++ Energy.cpp line 70-73: Check for power sabotage
        if current_frame < self.power_sabotaged_till_frame {
            // Power sabotaged, therefore no power
            false
        } else {
            // C++ Energy.cpp line 75
            self.energy_production >= self.energy_consumption
        }
    }

    /// Return the percentage of energy needed that we actually produce, as a 0.0 ... 1.0+ fraction
    ///
    /// # C++ Reference
    /// Energy.cpp lines 51-65
    pub fn get_energy_supply_ratio(&self) -> f32 {
        // C++ Energy.cpp line 53: Debug assertion
        debug_assert!(
            self.energy_production >= 0 && self.energy_consumption >= 0,
            "neg Energy numbers"
        );

        let current_frame = time::frame();

        // C++ Energy.cpp lines 55-59: Check for power sabotage
        if current_frame < self.power_sabotaged_till_frame {
            // Power sabotaged, therefore no power, no ratio
            return 0.0;
        }

        // C++ Energy.cpp lines 61-62: Handle zero consumption
        if self.energy_consumption == 0 {
            return self.energy_production as f32;
        }

        // C++ Energy.cpp line 64: Calculate ratio
        self.energy_production as f32 / self.energy_consumption as f32
    }

    /// Adjust power by a delta amount
    /// If adding is false, we're supposed to be removing this
    ///
    /// # C++ Reference
    /// Energy.cpp lines 79-99
    pub fn adjust_power(&mut self, power_delta: i32, adding: bool) {
        // C++ Energy.cpp lines 81-83: Early exit for zero delta
        if power_delta == 0 {
            return;
        }

        // C++ Energy.cpp lines 85-98: Handle positive/negative deltas
        if power_delta > 0 {
            if adding {
                self.add_production(power_delta);
            } else {
                self.add_production(-power_delta);
            }
        } else {
            // C++ Energy.cpp line 92: Consumption is reversed - negative power is positive consumption
            if adding {
                self.add_consumption(-power_delta);
            } else {
                self.add_consumption(power_delta);
            }
        }
    }

    /// Set the frame until which power is sabotaged (GLA power sabotage special ability)
    ///
    /// # C++ Reference
    /// Energy.h line 68
    pub fn set_power_sabotaged_till_frame(&mut self, frame: FrameNumber) {
        self.power_sabotaged_till_frame = frame;
    }

    /// Get the frame until which power is sabotaged
    ///
    /// # C++ Reference
    /// Energy.h line 69
    pub fn get_power_sabotaged_till_frame(&self) -> FrameNumber {
        self.power_sabotaged_till_frame
    }

    // Private helper methods

    /// Add to production and notify owner of power change
    ///
    /// # C++ Reference
    /// Energy.cpp lines 196-206
    fn add_production(&mut self, amt: i32) {
        // C++ Energy.cpp line 198
        self.energy_production += amt;

        // C++ Energy.cpp lines 200-201
        if !self.owner.is_valid() {
            return;
        }

        // C++ Energy.cpp lines 203-205: Notify player of brownout state change.
        // A repeated brownout signal is safe; the player-side handler can refresh disables.
        notify_player_brownout_change(self.owner, !self.has_sufficient_power());
    }

    /// Add to consumption and notify owner of power change
    ///
    /// # C++ Reference
    /// Energy.cpp lines 209-217
    fn add_consumption(&mut self, amt: i32) {
        // C++ Energy.cpp line 211
        self.energy_consumption += amt;

        // C++ Energy.cpp lines 213-214
        if !self.owner.is_valid() {
            return;
        }

        // C++ Energy.cpp line 216: Notify player of brownout state change.
        notify_player_brownout_change(self.owner, !self.has_sufficient_power());
    }
}

impl Default for Energy {
    fn default() -> Self {
        Self::new()
    }
}

// ================================================================================================
// Serialization Support
// ================================================================================================

// ================================================================================================
// Object Template Registry Integration
// ================================================================================================

/// Provides energy-related template data for `ObjectHandle` lookups.
///
/// The original C++ code accesses `obj->getTemplate()` directly. In Rust, this is provided by
/// a pluggable integration point so the Common RTS layer can stay decoupled from whichever
/// object/template registry the runtime uses.
pub trait EnergyObjectLookup: Send + Sync {
    fn energy_production(&self, obj: ObjectHandle) -> i32;
    fn energy_bonus(&self, obj: ObjectHandle) -> i32;
}

// ================================================================================================
// Power Brownout Notification System
// ================================================================================================

/// Receives power brownout notifications for a `PlayerHandle`.
pub trait EnergyOwnerCallbacks: Send + Sync {
    fn on_power_brown_out_change(&self, player: PlayerHandle, brown_out: bool);
}

/// Notify player of power brownout state change
///
/// # C++ Reference
/// Energy.cpp lines 205, 216: `m_owner->onPowerBrownOutChange(brownOut)`
/// Player.cpp lines 3232-3241: Implementation of Player::onPowerBrownOutChange
///
/// When called, this function should:
/// 1. If brownOut is true: disable radar
/// 2. If brownOut is false: enable radar (removes restriction, doesn't force on)
/// 3. Iterate all player objects and call doPowerDisable on each
///
/// This is commented out because it requires the Player callback system to be
/// fully integrated into the Rust architecture.
#[allow(dead_code)] // C++ parity: awaiting Player callback system integration
fn notify_player_brownout_change(_player: PlayerHandle, _brown_out: bool) {
    let services = crate::common::common_services::common_services();
    let slot = services.energy_owner_callbacks.lock();
    if let Some(callbacks) = slot.as_ref() {
        callbacks.on_power_brown_out_change(_player, _brown_out);
    }
}

// ================================================================================================
// Tests
// ================================================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_energy_creation() {
        let energy = Energy::new();
        assert_eq!(energy.get_production(), 0);
        assert_eq!(energy.get_consumption(), 0);
        assert!(energy.has_sufficient_power());
    }

    #[test]
    fn test_energy_init() {
        let mut energy = Energy::new();
        let player = PlayerHandle::new(1);
        energy.init(player);
        assert_eq!(energy.get_production(), 0);
        assert_eq!(energy.get_consumption(), 0);
    }

    #[test]
    fn test_sufficient_power() {
        let mut energy = Energy::new();
        energy.adjust_power(100, true); // Add 100 production
        energy.adjust_power(-50, true); // Add 50 consumption
        assert!(energy.has_sufficient_power());
        assert_eq!(energy.get_production(), 100);
        assert_eq!(energy.get_consumption(), 50);
    }

    #[test]
    fn test_insufficient_power() {
        let mut energy = Energy::new();
        energy.adjust_power(50, true); // Add 50 production
        energy.adjust_power(-100, true); // Add 100 consumption
        assert!(!energy.has_sufficient_power());
    }

    #[test]
    fn test_energy_supply_ratio() {
        let mut energy = Energy::new();
        energy.adjust_power(100, true);
        energy.adjust_power(-50, true);
        assert_eq!(energy.get_energy_supply_ratio(), 2.0); // 100 / 50 = 2.0
    }

    #[test]
    fn test_zero_consumption_ratio() {
        let mut energy = Energy::new();
        energy.adjust_power(100, true);
        assert_eq!(energy.get_energy_supply_ratio(), 100.0);
    }

    #[test]
    fn test_power_sabotage() {
        let mut energy = Energy::new();
        energy.adjust_power(100, true);

        // Sabotage power until frame 1000
        energy.set_power_sabotaged_till_frame(1000);

        // Production should be 0 while sabotaged (assuming current frame < 1000)
        assert_eq!(energy.get_production(), 0);
        assert!(!energy.has_sufficient_power());
        assert_eq!(energy.get_energy_supply_ratio(), 0.0);
    }

    #[test]
    fn test_adjust_power_positive() {
        let mut energy = Energy::new();
        energy.adjust_power(50, true);
        assert_eq!(energy.get_production(), 50);

        energy.adjust_power(50, false);
        assert_eq!(energy.get_production(), 0);
    }

    #[test]
    fn test_adjust_power_negative() {
        let mut energy = Energy::new();
        energy.adjust_power(-50, true);
        assert_eq!(energy.get_consumption(), 50);

        energy.adjust_power(-50, false);
        assert_eq!(energy.get_consumption(), 0);
    }
}
