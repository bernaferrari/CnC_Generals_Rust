//! Upgrade Center — GameLogic access to the canonical C++ `TheUpgradeCenter`.

use std::sync::{Arc, RwLock};

use super::UpgradeTemplate;
use super::template::UpgradeTemplatePlayerExt;
use crate::common::*;

pub use game_engine::common::system::upgrade::UpgradeCenter;

/// C++ `UpgradeCenter` members that take a `Player*`.
pub trait UpgradeCenterPlayerExt {
    fn can_afford_upgrade(
        &self,
        player: &Player,
        template: &UpgradeTemplate,
        display_reason: bool,
    ) -> bool;
}

impl UpgradeCenterPlayerExt for UpgradeCenter {
    fn can_afford_upgrade(
        &self,
        player: &Player,
        template: &UpgradeTemplate,
        display_reason: bool,
    ) -> bool {
        let cost = template.calc_cost_to_build(player);
        if player.get_money().get_money() < cost {
            if display_reason {
                crate::helpers::TheInGameUI::display_message_from(
                    player.owning_world_services().as_ref(),
                    "GUI:NotEnoughMoneyToUpgrade",
                );
            }
            return false;
        }
        true
    }
}

/// C++ `TheUpgradeCenter`: the active world's center (EngineStores).
pub fn get_upgrade_center() -> Arc<RwLock<UpgradeCenter>> {
    crate::system::engine_stores::upgrade_center()
}

pub fn with_upgrade_center<F, R>(f: F) -> R
where
    F: FnOnce(&UpgradeCenter) -> R,
{
    let center = get_upgrade_center();
    let center = center.read().expect("UpgradeCenter lock poisoned");
    f(&center)
}

pub fn with_upgrade_center_mut<F, R>(f: F) -> R
where
    F: FnOnce(&mut UpgradeCenter) -> R,
{
    let center = get_upgrade_center();
    let mut center = center.write().expect("UpgradeCenter lock poisoned");
    f(&mut center)
}
