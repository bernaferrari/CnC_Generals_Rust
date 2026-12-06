//! AI production pacing and retail defaults from C++ AIData.ini.

use crate::time::LOGIC_HZ;

/// C++ `AIPlayer::doBaseBuilding` recheck: `m_buildDelay = 2*LOGICFRAMES_PER_SECOND`.
pub const BUILD_DELAY_RECHECK_FRAMES: u32 = 2 * LOGIC_HZ;

/// C++ `AIPlayer::doTeamBuilding` recheck: `m_teamDelay = 5*LOGICFRAMES_PER_SECOND`.
pub const TEAM_DELAY_RECHECK_FRAMES: u32 = 5 * LOGIC_HZ;

/// Default delay between team production in seconds.
/// Retail `Default/AIData.ini` TeamSeconds = 10 (C++ AIPlayer ctor uses AIData).
pub const DEFAULT_TEAM_SECONDS: f32 = 10.0;

/// Default delay between structure production in seconds.
/// Retail `Default/AIData.ini` StructureSeconds = 0 (try every ready tick).
pub const DEFAULT_STRUCTURE_SECONDS: f32 = 0.0;

/// Resource threshold for "poor" AI (retail AIData Poor = 2000).
pub const RESOURCES_POOR: i32 = 2000;

/// Resource threshold for "wealthy" AI (retail AIData Wealthy = 7000).
pub const RESOURCES_WEALTHY: i32 = 7000;

/// Build speed modifier when poor (retail AIData StructuresPoorRate = 0.6).
/// C++ divides the timer by this rate: 0.6 → slower when poor.
pub const STRUCTURES_POOR_MODIFIER: f32 = 0.6;

/// Build speed modifier when wealthy (retail AIData StructuresWealthyRate = 2.0).
pub const STRUCTURES_WEALTHY_MODIFIER: f32 = 2.0;

/// Team build speed modifier when poor (retail AIData TeamsPoorRate = 0.6).
pub const TEAMS_POOR_MODIFIER: f32 = 0.6;

/// Team build speed modifier when wealthy (retail AIData TeamsWealthyRate = 2.0).
pub const TEAMS_WEALTHY_MODIFIER: f32 = 2.0;

/// Delay before rebuilding destroyed structure in seconds.
/// Retail `Default/AIData.ini` RebuildDelayTimeSeconds = 30.
pub const REBUILD_DELAY_SECONDS: u32 = 30;

/// Team resource multiplier for affordability check (C++ m_teamResourcesToBuild)
pub const TEAM_RESOURCES_TO_BUILD: f32 = 0.5;

/// Skirmish base defense extra distance.
/// Retail `Default/AIData.ini` SkirmishBaseDefenseExtraDistance = 150.0.
pub const SKIRMISH_BASE_DEFENSE_EXTRA_DISTANCE: f32 = 150.0;

/// Per-player production rate thresholds after resolving authored AIData.
#[derive(Debug, Clone, Copy)]
pub struct WealthRates {
    poor: i32,
    wealthy: i32,
    poor_rate: f32,
    wealthy_rate: f32,
}

pub const STRUCTURE_WEALTH_RATES: WealthRates = WealthRates {
    poor: RESOURCES_POOR,
    wealthy: RESOURCES_WEALTHY,
    poor_rate: STRUCTURES_POOR_MODIFIER,
    wealthy_rate: STRUCTURES_WEALTHY_MODIFIER,
};

pub const TEAM_WEALTH_RATES: WealthRates = WealthRates {
    poor: RESOURCES_POOR,
    wealthy: RESOURCES_WEALTHY,
    poor_rate: TEAMS_POOR_MODIFIER,
    wealthy_rate: TEAMS_WEALTHY_MODIFIER,
};

impl WealthRates {
    /// Missing and non-positive AIData fields use the retail defaults.
    pub fn with_overrides(
        self,
        poor: i32,
        wealthy: i32,
        poor_rate: f32,
        wealthy_rate: f32,
    ) -> Self {
        Self {
            poor: if poor > 0 { poor } else { self.poor },
            wealthy: if wealthy > 0 { wealthy } else { self.wealthy },
            poor_rate: if poor_rate > 0.0 {
                poor_rate
            } else {
                self.poor_rate
            },
            wealthy_rate: if wealthy_rate > 0.0 {
                wealthy_rate
            } else {
                self.wealthy_rate
            },
        }
    }

    /// AIPlayer uses strict wealth boundaries and truncates after division.
    pub fn scale_timer_frames(self, frames: u32, money: i32) -> u32 {
        if money < self.poor {
            (frames as f32 / self.poor_rate) as u32
        } else if money > self.wealthy {
            (frames as f32 / self.wealthy_rate) as u32
        } else {
            frames
        }
    }
}
