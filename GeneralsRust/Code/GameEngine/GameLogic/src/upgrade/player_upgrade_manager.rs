//! Player Upgrade Manager (minimal surface for `Player` and `player/list.rs`).

use std::collections::HashSet;
use std::sync::Arc;

use super::{UpgradeMask, UpgradeResult, UpgradeTemplate};
use crate::common::*;

#[derive(Debug, Clone)]
pub struct PlayerUpgradeManager {
    active_upgrades: UpgradeMask,
    completed_upgrades: HashSet<NameKeyType>,
}

impl PlayerUpgradeManager {
    pub fn new(_player_id: u32) -> Self {
        Self {
            active_upgrades: UpgradeMask::none(),
            completed_upgrades: HashSet::new(),
        }
    }

    pub fn get_active_upgrades(&self) -> UpgradeMask {
        self.active_upgrades
    }

    pub fn has_upgrade(&self, upgrade_key: NameKeyType) -> bool {
        self.completed_upgrades.contains(&upgrade_key)
    }

    pub fn has_upgrade_by_key(&self, upgrade_key: NameKeyType) -> bool {
        self.has_upgrade(upgrade_key)
    }

    pub fn has_upgrade_mask(&self, mask: UpgradeMask) -> bool {
        self.active_upgrades.test_for_all(mask)
    }

    pub fn is_upgrade_in_progress(&self, _upgrade_key: NameKeyType) -> bool {
        false
    }

    pub fn begin_upgrade(
        &mut self,
        _template: Arc<UpgradeTemplate>,
        _player: &mut Player,
        _current_frame: u32,
    ) -> UpgradeResult<()> {
        Ok(())
    }

    pub fn cancel_upgrade(
        &mut self,
        _upgrade_key: NameKeyType,
        _player: &mut Player,
        _refund_percentage: Real,
    ) -> UpgradeResult<()> {
        Ok(())
    }

    pub fn update(&mut self, _current_frame: u32, _player: &mut Player) -> Vec<Arc<UpgradeTemplate>> {
        Vec::new()
    }

    pub fn remove_upgrade(&mut self, upgrade_key: NameKeyType, _player: &mut Player) {
        self.completed_upgrades.remove(&upgrade_key);
    }

    pub fn grant_upgrade(&mut self, template: Arc<UpgradeTemplate>, _player: &mut Player) {
        self.add_completed_upgrade(template.get_name_key(), template.get_mask());
    }

    pub fn add_completed_upgrade(&mut self, upgrade_key: NameKeyType, upgrade_mask: UpgradeMask) {
        self.completed_upgrades.insert(upgrade_key);
        self.active_upgrades |= upgrade_mask;
    }

    pub fn get_total_upgrade_cost(&self) -> Int {
        0
    }

    pub fn reset(&mut self) {
        self.active_upgrades = UpgradeMask::none();
        self.completed_upgrades.clear();
    }
}
