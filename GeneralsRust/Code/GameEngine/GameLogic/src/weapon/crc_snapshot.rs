//! C++ Weapon::crc / xfer snapshot leftover extracted from weapon/mod.rs.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, RwLock, Weak};

use crate::common::Coord3D;
use crate::common::LOGICFRAMES_PER_SECOND;
use crate::common::Relationship;
use crate::common::{INVALID_ID, ObjectID, Real, UnsignedInt};
use crate::common::{KindOf, PathfindLayerEnum};
use crate::common::{Matrix3D, TurretType};
use crate::damage::{DamageType, DeathType};
use crate::effects::{FXList, ObjectCreationList};
use crate::helpers::{
    TheGameLogic, TheTerrainLogic, TheThingFactory, get_game_logic_random_value,
    get_game_logic_random_value_real,
};
use crate::modules::CountermeasuresBehaviorInterface;
use crate::object::collide::GameObject;
use crate::object::drawable::DrawableArcExt;
use crate::object::update::MissileAIUpdateModuleData;
use crate::system::game_logic::TheObjectFactory;
use crate::weapon::projectile_launch_cast::{
    ProjectileLaunchKindMut, module_projectile_launch_kind,
};
use crate::{GameLogicError, GameLogicResult};
use game_engine::common::ini::ini_particle_sys::ParticleSystemTemplate;

use super::helpers::{
    INVALID_OBJECT_ID, ObjectId, dual_world_registry_unavailable, weapon_slot_from_u32,
    weapon_slot_to_u32, weapon_status_from_u32, weapon_status_to_u32,
};
use super::store::with_weapon_store;
use super::weapon_instance::Weapon;

/// C++ `Weapon::crc` payload (Weapon.cpp). Status is commented out in C++.
#[derive(Debug, Clone)]
pub(crate) struct WeaponCrcSnapshot {
    pub template_name: String,
    pub wslot: i32,
    pub ammo_in_clip: u32,
    pub when_we_can_fire_again: u32,
    pub when_pre_attack_finished: u32,
    pub when_last_reload_started: u32,
    pub last_fire_frame: u32,
    pub projectile_stream_id: ObjectId,
    pub max_shot_count: i32,
    pub cur_barrel: i32,
    pub num_shots_for_cur_barrel: i32,
    pub scatter_targets_unused: Vec<i32>,
    pub pitch_limited: bool,
    pub leech_weapon_range_active: bool,
}

impl Weapon {
    pub(crate) fn crc_snapshot_fields(&self) -> WeaponCrcSnapshot {
        WeaponCrcSnapshot {
            template_name: self.template.get_name().to_string(),
            wslot: self.weapon_slot as i32,
            ammo_in_clip: self.ammo_in_clip,
            when_we_can_fire_again: self.when_we_can_fire_again,
            when_pre_attack_finished: self.when_pre_attack_finished,
            when_last_reload_started: self.when_last_reload_started,
            last_fire_frame: self.last_fire_frame,
            projectile_stream_id: self.projectile_stream_id,
            max_shot_count: self.max_shot_count,
            cur_barrel: self.current_barrel,
            num_shots_for_cur_barrel: self.num_shots_for_current_barrel,
            scatter_targets_unused: self.scatter_targets_unused.remaining().to_vec(),
            pitch_limited: self.pitch_limited,
            leech_weapon_range_active: self.leech_weapon_range_active,
        }
    }
}


impl Weapon {
    /// Resolve the saved stream reference in the driving object store, after admission.
    pub fn load_post_process_with_objects(&mut self, exists: &mut dyn FnMut(ObjectID) -> bool) {
        if self.projectile_stream_id != INVALID_OBJECT_ID && !exists(self.projectile_stream_id) {
            self.projectile_stream_id = INVALID_OBJECT_ID;
        }
    }

}
