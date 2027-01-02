//! Upgrade Instance System (minimal surface; `player/list.rs` uses `new`, `set_status`, `get_template`).

use super::UpgradeTemplate;
use crate::common::*;
use std::sync::Arc;

pub(crate) use generals_game_domain::primitives::UpgradeStatus;

#[derive(Debug, Clone)]
pub(crate) struct Upgrade {
    template: Arc<UpgradeTemplate>,
    status: UpgradeStatus,
    progress: Real,
}

impl Upgrade {
}
