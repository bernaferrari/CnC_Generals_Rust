//! Stubbed AIGroup and GuardMode module (signatures preserved for callers).

use crate::common::*;
use crate::object::Object;
use crate::upgrade::UpgradeTemplate;
use crate::weapon::WeaponSetType;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

pub struct AIGroup {
    id: u32,
    member_list: Vec<ObjectID>,
    speed: f32,
}

impl AIGroup {
    pub fn new(id: u32) -> Self {
        Self {
            id,
            member_list: Vec::new(),
            speed: 0.0,
        }
    }

    pub fn get_id(&self) -> u32 {
        self.id
    }

    pub fn get_all_ids_snapshot(&self) -> Vec<ObjectID> {
        Vec::new()
    }

    pub fn get_speed(&mut self) -> f32 {
        self.speed
    }

    pub fn is_member(&self, _obj: &Arc<RwLock<Object>>) -> bool {
        false
    }

    pub fn add_by_id(&mut self, _object_id: ObjectID) -> Result<(), String> {
        Ok(())
    }

    pub fn add(&mut self, _obj: Arc<RwLock<Object>>) -> Result<(), String> {
        Ok(())
    }

    pub fn remove(&mut self, _obj: &Arc<RwLock<Object>>) -> Result<bool, String> {
        Ok(false)
    }

    pub fn get_center(&self) -> Option<Coord3D> {
        None
    }

    pub fn get_count(&self) -> usize {
        0
    }

    pub fn is_empty(&self) -> bool {
        true
    }

    pub fn compute_individual_destination(
        &self,
        _object_id: ObjectID,
        group_dest: &Coord3D,
        _center: &Coord3D,
        _is_formation: bool,
    ) -> Option<Coord3D> {
        Some(*group_dest)
    }

    pub fn recompute_group_speed(&mut self) {}

    pub fn set_weapon_set_flag(&self, _wst: WeaponSetType) {}

    pub fn queue_upgrade(&self, _upgrade: &Arc<UpgradeTemplate>) {}

    pub fn is_idle(&self) -> bool {
        true
    }

    pub fn is_busy(&self) -> bool {
        false
    }

    pub fn set_attitude(&self, _attitude: AttitudeType) {}

    pub fn get_attitude(&self) -> AttitudeType {
        AttitudeType::Normal
    }

    pub fn load_post_process(&mut self) {}
}

/// Guard mode enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "i32", into = "i32")]
pub enum GuardMode {
    Normal,
    GuardWithoutPursuit,
    GuardFlyingUnitsOnly,
    Other(i32),
}

impl From<i32> for GuardMode {
    fn from(value: i32) -> Self {
        GuardMode::from_i32(value)
    }
}

impl From<GuardMode> for i32 {
    fn from(value: GuardMode) -> Self {
        value.as_i32()
    }
}

impl Default for GuardMode {
    fn default() -> Self {
        GuardMode::Normal
    }
}

impl GuardMode {
    pub const fn from_i32(mode: i32) -> Self {
        match mode {
            0 => GuardMode::Normal,
            1 => GuardMode::GuardWithoutPursuit,
            2 => GuardMode::GuardFlyingUnitsOnly,
            other => GuardMode::Other(other),
        }
    }

    pub const fn as_i32(self) -> i32 {
        match self {
            GuardMode::Normal => 0,
            GuardMode::GuardWithoutPursuit => 1,
            GuardMode::GuardFlyingUnitsOnly => 2,
            GuardMode::Other(v) => v,
        }
    }
}

pub use super::AttitudeType;
