//! Production System Integration (minimal stub; unused externally).

use super::{UpgradeResult, UpgradeTemplate};
use crate::common::*;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct UpgradeProductionItem {
    pub template: Arc<UpgradeTemplate>,
    pub start_frame: u32,
    pub progress: Real,
    pub paused: bool,
}

impl UpgradeProductionItem {
    pub fn new(template: Arc<UpgradeTemplate>, start_frame: u32) -> Self {
        Self { template, start_frame, progress: 0.0, paused: false }
    }

    pub fn update(&mut self, _current_frame: u32, _player: &Player) -> bool { false }
    pub fn pause(&mut self) { self.paused = true; }
    pub fn resume(&mut self, _current_frame: u32) { self.paused = false; }
    pub fn get_progress(&self) -> Real { self.progress }
    pub fn is_complete(&self) -> bool { false }
}

pub struct UpgradeProductionQueue;

impl UpgradeProductionQueue {
    pub fn new(_building_id: ObjectID, _max_queue_size: usize) -> Self { Self }
    pub fn enqueue_upgrade(&mut self, _template: Arc<UpgradeTemplate>, _current_frame: u32) -> UpgradeResult<()> { Ok(()) }
    pub fn cancel_upgrade(&mut self, _index: usize) -> Option<UpgradeProductionItem> { None }
    pub fn update(&mut self, _current_frame: u32, _player: &Player) -> Vec<Arc<UpgradeTemplate>> { Vec::new() }
    pub fn get_current(&self) -> Option<&UpgradeProductionItem> { None }
    pub fn get_queue(&self) -> &[UpgradeProductionItem] { &[] }
    pub fn clear(&mut self) {}
    pub fn len(&self) -> usize { 0 }
    pub fn is_empty(&self) -> bool { true }
}
