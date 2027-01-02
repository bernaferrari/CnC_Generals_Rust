//! Upgrade Center — GameLogic access to the canonical C++ `TheUpgradeCenter`.

use std::sync::{Arc, RwLock};


pub(crate) use game_engine::common::system::upgrade::UpgradeCenter;

/// C++ `TheUpgradeCenter`: the active world's center (EngineStores).
pub(crate) fn get_upgrade_center() -> Arc<RwLock<UpgradeCenter>> {
    crate::system::engine_stores::upgrade_center()
}

pub(crate) fn with_upgrade_center<F, R>(f: F) -> R
where
    F: FnOnce(&UpgradeCenter) -> R,
{
    let center = get_upgrade_center();
    let center = crate::read_or_recover(&center);
    f(&center)
}

