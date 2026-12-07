//! Sabotage Power Plant Crate Collide Module
//!
//! A crate (actually a saboteur - mobile crate) that makes the target power plant lose power.
//! Author: Kris Morness, June 2003 (original C++), converted to Rust

use crate::common::ObjectID;
use crate::contain_module_overrides::collide_crates::CrateCollideDataAdapter;
use generals_sim::crate_pickup::power_plant_sabotage::{
    SabotagePowerPlantCrateCollideModuleData, power_sabotage_deadline,
};
use game_engine::common::thing::module::{ModuleDataHandle, ModuleDataView};
use std::sync::{Arc, RwLock};

// Import types that would be defined in other modules
use crate::ai::*;
use crate::common::*;
use crate::object::collide::Coord3D as CollideCoord3D;
use crate::object::collide::LegacyCollideAdapter;
use crate::object::collide::crate_collide::crate_collide::CrateCollide as LegacyCrateCollide;
use crate::object::collide::crate_collide::*;
use crate::object::*;

/// Sabotage Power Plant Crate Collide module
#[derive(Debug)]
pub struct SabotagePowerPlantCrateCollide {
    /// Base crate collide functionality
    pub base: LegacyCrateCollide,
    /// Module-specific data
    module_data: ModuleDataView<SabotagePowerPlantCrateCollideModuleData>,
}

impl SabotagePowerPlantCrateCollide {
    /// Create new sabotage power plant crate collide module
    pub fn new(
        object: &Arc<RwLock<Object>>,
        handle: ModuleDataHandle,
    ) -> Self {
        let module_data = ModuleDataView::new(handle.clone(), |data| {
            &data.as_any().downcast_ref::<CrateCollideDataAdapter<SabotagePowerPlantCrateCollideModuleData>>().expect("sabotage crate data").data
        });
        let base_data = ModuleDataView::new(handle, |data| {
            &data.as_any().downcast_ref::<CrateCollideDataAdapter<SabotagePowerPlantCrateCollideModuleData>>().expect("sabotage crate data").data.base
        });
        Self {
            base: LegacyCrateCollide::from_object_handle(&object, base_data),
            module_data,
        }
    }

    /// Check if this is a valid target for execution
    fn is_valid_to_execute(&self, other_id: ObjectID) -> Result<bool, GameError> {
        let Some(other) = self.base.resolve_owned_object(other_id) else {
            return Ok(false);
        };

        // First check base validation
        if !self.base.is_valid_to_execute(&other) {
            return Ok(false);
        }

        let other_lock = other.read().map_err(|_| GameError::LockError)?;

        // Can't sabotage dead structures
        if other_lock.is_effectively_dead() {
            return Ok(false);
        }

        // We can only sabotage power plants
        if !other_lock.is_kind_of(KindOf::FSPower) {
            return Ok(false);
        }

        // Can only sabotage enemy buildings
        let relationship = self
            .base
            .get_object()
            .map_err(GameError::from)?
            .read()
            .map_err(|_| GameError::LockError)?
            .relationship_to(&other_lock);

        if relationship != Relationship::Enemies {
            return Ok(false);
        }

        Ok(true)
    }

    /// Execute the crate behavior
    fn execute_crate_behavior(&mut self, other_id: ObjectID) -> Result<bool, GameError> {
        let Some(other) = self.base.resolve_owned_object(other_id) else {
            return Ok(false);
        };

        // Check to make sure that the other object is also the goal object in the AIUpdateInterface
        // in order to prevent an unintentional conversion simply by having the terrorist walk too close
        let object = self.base.get_object().map_err(GameError::from)?;
        let object_lock = object.read().map_err(|_| GameError::LockError)?;
        let _target_id = other.read().map_err(|_| GameError::LockError)?.get_id();

        // Check to make sure that the other object is also the goal object in the AIUpdateInterface
        // in order to prevent an unintentional conversion simply by having the terrorist walk too close
        if let Some(ai_update) = object_lock.get_ai_update_interface() {
            let goal_id = ai_update
                .lock()
                .ok()
                .map(|ai_guard| ai_guard.get_goal_object_id());
            if goal_id != Some(_target_id) {
                return Ok(false);
            }
        }

        drop(object_lock);

        let sabotage_frame = power_sabotage_deadline(
            TheGameLogic::get_frame(),
            self.module_data.read().power_sabotage_frames,
        );

        let player = other
            .read()
            .ok()
            .and_then(|other_lock| other_lock.get_controlling_player());

        // C++ feedback calls are void side effects; sabotage still completes if they fail.
        let _ = TheRadar::try_infiltration_event(other.clone());

        let _ = self
            .base
            .do_sabotage_feedback_fx(&other, SabotageVictimType::PowerPlant);

        if let Ok(other_lock) = other.read() {
            if other_lock.is_locally_controlled() {
                self.base.play_eva(EvaEvent::BuildingSabotaged);
            }
        }

        if let Some(player) = player {
            if let Ok(mut player_guard) = player.write() {
                player_guard.set_power_sabotaged_till_frame(sabotage_frame);
                let _ = player_guard.on_power_brown_out_change(true);
            }
        }
        // Note: Player::update() will check to turn it back on again once the timer expires
        Ok(true)
    }

    /// Check if this is a sabotage building crate collide
    pub fn is_sabotage_building_crate_collide(&self) -> bool {
        true
    }
}

impl LegacyCollideAdapter for SabotagePowerPlantCrateCollide {
    fn legacy_on_collide(
        &mut self,
        other_id: crate::common::ObjectID,
        loc: &CollideCoord3D,
        normal: &CollideCoord3D,
    ) -> Result<(), GameError> {
        let _ = (loc, normal);

        if SabotagePowerPlantCrateCollide::is_valid_to_execute(self, other_id)? {
            let success = SabotagePowerPlantCrateCollide::execute_crate_behavior(self, other_id)?;
            if let Some(other) = crate::object::registry::OBJECT_REGISTRY.get_object(other_id) {
                self.base
                    .finish_execution_attempt(&other, success)
                    .map_err(GameError::from)?;
            }
        }

        Ok(())
    }

    fn legacy_would_like_to_collide_with(
        &self,
        other_id: crate::common::ObjectID,
    ) -> Result<bool, GameError> {
        SabotagePowerPlantCrateCollide::is_valid_to_execute(self, other_id)
    }

    fn legacy_is_sabotage_building_crate_collide(&self) -> bool {
        true
    }
}

impl CrateCollideModule for SabotagePowerPlantCrateCollide {
    fn is_valid_to_execute(&self, other_id: ObjectID) -> Result<bool, GameError> {
        let Some(other) = self.base.resolve_owned_object(other_id) else {
            return Ok(false);
        };

        SabotagePowerPlantCrateCollide::is_valid_to_execute(self, other_id)
    }

    fn execute_crate_behavior(&mut self, other_id: ObjectID) -> Result<bool, GameError> {
        let Some(other) = self.base.resolve_owned_object(other_id) else {
            return Ok(false);
        };

        SabotagePowerPlantCrateCollide::execute_crate_behavior(self, other_id)
    }

    fn is_sabotage_building_crate_collide(&self) -> bool {
        true
    }
}

impl game_engine::common::system::Snapshotable for SabotagePowerPlantCrateCollide {
    fn crc(&self, xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        // C++ parity: versioned xfer entry point (current version 1).
        let mut version: u8 = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|err| err.to_string())?;
        self.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}
