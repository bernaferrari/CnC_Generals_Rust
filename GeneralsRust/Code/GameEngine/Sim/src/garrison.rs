//! Authored garrison roster and rules shared by simulation drivers.

use game_engine::common::game_common::Relationship;
use game_engine::common::ini::{INI, INIError};
use serde::{Deserialize, Serialize};

/// Initial roster configuration for garrison
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitialRoster {
    pub template_name: String,
    pub count: i32,
}

impl InitialRoster {
    /// C++ `GarrisonContainModuleData::parseInitialRoster`:
    /// `InitialRoster = TemplateName [count]` (count defaults to 1).
    pub fn parse_from_tokens(tokens: &[&str]) -> Result<Self, INIError> {
        let name = tokens.first().ok_or(INIError::InvalidData)?;
        let count = match tokens.get(1) {
            Some(token) => INI::parse_int(token)?,
            None => 1,
        };
        Ok(Self {
            template_name: (*name).to_string(),
            count,
        })
    }

    #[inline]
    pub fn is_populated(&self) -> bool {
        self.count > 0 && !self.template_name.is_empty()
    }
}

/// C++ `GarrisonContain::healSingleObject` amount for one frame.
///
/// Snap to max after `TimeForFullHeal` frames inside; otherwise sliver
/// `maxHealth / framesForFullHeal`. Zero/negative duration is already complete.
pub fn heal_single_amount(
    max_health: f32,
    contained_frames: u32,
    frames_for_full_heal: f32,
) -> f32 {
    // CPP GarrisonContain::healSingleObject: zero duration takes the
    // completed branch and heals by max health without dividing by zero.
    if (contained_frames as f32) >= frames_for_full_heal {
        max_health
    } else {
        max_health / frames_for_full_heal
    }
}

/// Local ground-plane offsets for a side evacuation (GarrisonContain.cpp:1512–1527).
/// The door's two samples precede the walk sample on the driving logic stream.
pub fn side_evacuation_offsets(
    half_length: f32,
    half_width: f32,
    left: bool,
    mut draw: impl FnMut(f32, f32) -> f32,
) -> (glam::Vec2, glam::Vec2) {
    let sign = if left { 1.0 } else { -1.0 };
    let door = glam::Vec2::new(
        draw(-half_length / 4.0, half_length / 4.0),
        draw(half_width / 2.0, half_width * 2.0) * sign,
    );
    let walk = glam::Vec2::new(draw(-half_length, half_length), half_width * 10.0 * sign);
    (door, walk)
}

/// C++ `GarrisonContain::getApparentControllingPlayer` hide path
/// (`GarrisonContain.cpp:1171-1175`).
///
/// When `m_hideGarrisonedStateFromNonallies` and the current controller is
/// not ALLIES to the observer's default team, non-allies see the original
/// (civilian/tech) team controller instead of the occupant.
#[inline]
pub fn hide_returns_original_controller(
    hide_garrisoned_state_from_non_allies: bool,
    has_original_team: bool,
    has_current_controller: bool,
    has_observing_player: bool,
    current_controller_to_observer_default: Relationship,
) -> bool {
    hide_garrisoned_state_from_non_allies
        && has_original_team
        && has_current_controller
        && has_observing_player
        && current_controller_to_observer_default != Relationship::Allies
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hide_returns_original_for_non_allied_observer() {
        assert!(hide_returns_original_controller(
            true,
            true,
            true,
            true,
            Relationship::Neutral,
        ));
        assert!(hide_returns_original_controller(
            true,
            true,
            true,
            true,
            Relationship::Enemies,
        ));
        assert!(!hide_returns_original_controller(
            true,
            true,
            true,
            true,
            Relationship::Allies,
        ));
        assert!(!hide_returns_original_controller(
            false,
            true,
            true,
            true,
            Relationship::Neutral,
        ));
        assert!(!hide_returns_original_controller(
            true,
            false,
            true,
            true,
            Relationship::Neutral,
        ));
    }

    #[test]
    fn test_initial_roster_default() {
        let roster = InitialRoster::default();
        assert_eq!(roster.template_name, "");
        assert_eq!(roster.count, 0);
        assert!(!roster.is_populated());
    }

    #[test]
    fn initial_roster_parse_from_tokens_defaults_count_to_one() {
        let roster = InitialRoster::parse_from_tokens(&["GLAInfantryRebel"]).expect("roster");
        assert_eq!(roster.template_name, "GLAInfantryRebel");
        assert_eq!(roster.count, 1);
        assert!(roster.is_populated());
    }

    #[test]
    fn initial_roster_parse_from_tokens_reads_count() {
        let roster = InitialRoster::parse_from_tokens(&["GLAInfantryRebel", "3"]).expect("roster");
        assert_eq!(roster.template_name, "GLAInfantryRebel");
        assert_eq!(roster.count, 3);
    }

    #[test]
    fn heal_single_amount_slivers_then_snaps() {
        assert!((heal_single_amount(80.0, 0, 60.0) - (80.0 / 60.0)).abs() < 0.0001);
        assert!((heal_single_amount(80.0, 60, 60.0) - 80.0).abs() < 0.0001);
        // CPP zero duration is already complete, so the amount is max health.
        assert_eq!(heal_single_amount(80.0, 0, 0.0), 80.0);
        assert_eq!(heal_single_amount(80.0, 60, 0.0), 80.0);
    }
}
