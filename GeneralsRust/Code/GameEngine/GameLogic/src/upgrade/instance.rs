//! Upgrade Instance System (minimal surface; `player/list.rs` uses `new`, `set_status`, `get_template`).

use super::UpgradeTemplate;
use crate::common::*;
use std::sync::Arc;

pub use generals_game_domain::primitives::UpgradeStatus;

#[derive(Debug, Clone)]
pub struct Upgrade {
    template: Arc<UpgradeTemplate>,
    status: UpgradeStatus,
    progress: Real,
}

impl Upgrade {
    pub fn new(template: Arc<UpgradeTemplate>) -> Self {
        Self {
            template,
            status: UpgradeStatus::Invalid,
            progress: 0.0,
        }
    }

    pub fn get_template(&self) -> &UpgradeTemplate { &self.template }
    pub fn get_status(&self) -> UpgradeStatus { self.status }
    pub fn set_status(&mut self, status: UpgradeStatus) { self.status = status; }
    pub fn get_progress(&self) -> Real { self.progress }
    pub fn set_progress(&mut self, progress: Real) { self.progress = progress.clamp(0.0, 1.0); }
    pub fn is_complete(&self) -> bool { self.status == UpgradeStatus::Complete }
    pub fn is_in_production(&self) -> bool { self.status == UpgradeStatus::InProduction }
    pub fn update(&mut self, _current_frame: u32, _player: &Player) -> bool { false }
    pub fn begin_production(&mut self, _current_frame: u32) {
        self.status = UpgradeStatus::InProduction;
        self.progress = 0.0;
    }
    pub fn cancel_production(&mut self) {
        self.status = UpgradeStatus::Invalid;
        self.progress = 0.0;
    }
    pub fn force_complete(&mut self) {
        self.status = UpgradeStatus::Complete;
        self.progress = 1.0;
    }
}
