//! Player Upgrade Manager (minimal surface for `Player` and `player/list.rs`).

use std::collections::HashSet;

use super::UpgradeMask;
use crate::common::*;

#[derive(Debug, Clone)]
pub(crate) struct PlayerUpgradeManager {
}

impl PlayerUpgradeManager {
    pub(crate) fn new(_player_id: u32) -> Self {
        Self {
        }
    }
}
