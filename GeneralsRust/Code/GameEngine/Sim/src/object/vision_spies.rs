//! Per-object reference counts for players using this object's vision.

use generals_game_domain::primitives::MAX_PLAYER_COUNT;
use serde::{Deserialize, Serialize};

/// C++ Object::m_visionSpiedBy. The looker mask is a projection of the counts.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct VisionSpies([i32; MAX_PLAYER_COUNT]);

impl VisionSpies {
    pub fn from_counts(counts: [i32; MAX_PLAYER_COUNT]) -> Self {
        Self(counts)
    }

    pub fn counts(&self) -> &[i32; MAX_PLAYER_COUNT] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|&count| count == 0)
    }

    pub fn contains(&self, player: usize) -> bool {
        self.0.get(player).is_some_and(|&count| count > 0)
    }

    pub fn mask(&self) -> u32 {
        self.0.iter().enumerate().fold(0, |mask, (player, &count)| {
            mask | (u32::from(count > 0) << player)
        })
    }

    /// Return whether Object.cpp:5222 requests partition maintenance.
    pub fn update(&mut self, player: usize, on: bool) -> bool {
        let Some(count) = self.0.get_mut(player) else {
            return false;
        };
        if on {
            *count = count.wrapping_add(1);
            *count == 1
        } else {
            *count = count.wrapping_sub(1);
            *count == 0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vision_spies_refresh_on_retail_edges_across_all_player_slots() {
        let mut spies = VisionSpies::default();
        let last_slot = MAX_PLAYER_COUNT - 1;

        assert!(!spies.update(0, false));
        assert_eq!(spies.counts()[0], -1);
        assert!(!spies.is_empty());
        assert_eq!(spies.mask(), 0);
        assert!(!spies.update(0, true));
        assert!(spies.is_empty());

        assert!(spies.update(0, true));
        assert!(spies.update(last_slot, true));
        assert!(!spies.update(last_slot, true));
        assert_eq!(spies.mask(), 0x8001);
        assert!(!spies.update(last_slot, false));
        assert!(spies.update(last_slot, false));
        assert_eq!(spies.mask(), 1);
    }
}
