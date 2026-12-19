//! Sabotage Command Center Crate Collide Module
//!
//! A crate (actually a saboteur - mobile crate) that resets all command center
//! special powers on the target command center. Mirrors the C++ behavior where
//! infiltrating an enemy command center forces its powers back to recharge.
//! Author: Kris Morness, June 2003 (original C++), converted to Rust
use crate::contain_module_overrides::collide_crates::CrateCollideDataAdapter;
use game_engine::common::thing::module::{ModuleDataHandle, ModuleDataView};

use crate::common::ObjectID;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

use crate::common::*;
use crate::object::collide::Coord3D as CollideCoord3D;
use crate::object::collide::LegacyCollideAdapter;
use crate::object::collide::crate_collide::crate_collide::{
    CrateCollide as LegacyCrateCollide, CrateCollideModuleData as LegacyCrateCollideModuleData,
};
use crate::object::collide::crate_collide::*;
use crate::object::*;
use game_engine::common::ini::{FieldParse as IniFieldParse, INI, INIError};

/// Module data for sabotage command center crate collide behavior
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SabotageCommandCenterCrateCollideModuleData {
    /// Base crate collide module data
    pub base: LegacyCrateCollideModuleData,
}

impl Default for SabotageCommandCenterCrateCollideModuleData {
    fn default() -> Self {
        Self {
            base: LegacyCrateCollideModuleData::default(),
        }
    }
}

impl SabotageCommandCenterCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SABOTAGE_COMMAND_CENTER_CRATE_COLLIDE_FIELDS)
    }
}

const SABOTAGE_COMMAND_CENTER_CRATE_COLLIDE_FIELDS: &[IniFieldParse<
    SabotageCommandCenterCrateCollideModuleData,
>] = crate_collide_field_parse!(base);

/// Sabotage Command Center Crate Collide module
#[derive(Debug)]
pub struct SabotageCommandCenterCrateCollide {
    /// Base crate collide functionality
    pub base: LegacyCrateCollide,
}

impl SabotageCommandCenterCrateCollide {
    /// Create new sabotage command center crate collide module
    pub fn new(
        object: &Arc<RwLock<Object>>,
        handle: ModuleDataHandle,
    ) -> Self {
        let base_data = ModuleDataView::new(handle, |data| {
            &data.as_any().downcast_ref::<CrateCollideDataAdapter<SabotageCommandCenterCrateCollideModuleData>>().expect("sabotage crate data").data.base
        });
        Self {
            base: LegacyCrateCollide::from_object_handle(&object, base_data),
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

        // We can only sabotage command centers
        if !other_lock.is_kind_of(KindOf::CommandCenter) {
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
        let other_id = other.read().map_err(|_| GameError::LockError)?.get_id();

        if let Some(ai) = object_lock.get_ai_update_interface() {
            let goal_id = ai.lock().ok().map(|ai_guard| ai_guard.get_goal_object_id());
            if goal_id != Some(other_id) {
                return Ok(false);
            }
        }
        drop(object_lock);

        // C++ feedback calls are void side effects; sabotage still completes if they fail.
        let _ = TheRadar::try_infiltration_event(other.clone());

        let _ = self
            .base
            .do_sabotage_feedback_fx(&other, SabotageVictimType::CommandCenter);

        {
            if let Ok(other_lock) = other.read() {
                if other_lock.is_locally_controlled() {
                    self.base.play_eva(EvaEvent::BuildingSabotaged);
                }
            }
        }

        if let Ok(other_lock) = other.read() {
            let behavior_modules = other_lock.get_behavior_modules();
            for mut module in behavior_modules {
                if let Ok(mut module_guard) = module.access() {
                    if let Some(special_power) = module_guard.get_special_power() {
                        let _ = special_power.start_power_recharge();
                    }
                }
            }
        }

        Ok(true)
    }

    /// Check if this is a sabotage building crate collide
    pub fn is_sabotage_building_crate_collide(&self) -> bool {
        true
    }
}

impl LegacyCollideAdapter for SabotageCommandCenterCrateCollide {
    fn legacy_on_collide(
        &mut self,
        other_id: crate::common::ObjectID,
        loc: &CollideCoord3D,
        normal: &CollideCoord3D,
    ) -> Result<(), GameError> {
        let _ = (loc, normal);

        if SabotageCommandCenterCrateCollide::is_valid_to_execute(self, other_id)? {
            let success =
                SabotageCommandCenterCrateCollide::execute_crate_behavior(self, other_id)?;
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
        SabotageCommandCenterCrateCollide::is_valid_to_execute(self, other_id)
    }

    fn legacy_is_sabotage_building_crate_collide(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_center_sabotage_parse_from_ini_preserves_cpp_base_fields() {
        let mut data = SabotageCommandCenterCrateCollideModuleData::default();
        let mut ini = INI::new();
        ini.with_inline_source(
            "RequiredKindOf = COMMAND_CENTER\n\
             ForbiddenKindOf = DRONE\n\
             ExecuteAnimationTime = 1.5\n\
             ExecuteAnimationFades = No\n\
             End\n",
            |ini| data.parse_from_ini(ini),
        )
        .expect("command center sabotage ini parses");

        assert_ne!(
            data.base.required_kind_of & (KindOf::CommandCenter.cpp_mask()),
            0
        );
        assert_ne!(data.base.forbidden_kind_of & (KindOf::Drone.cpp_mask()), 0);
        assert!((data.base.execute_animation_display_time_seconds - 1.5).abs() < f32::EPSILON);
        assert!(!data.base.execute_animation_fades);
    }

    #[test]
    fn command_center_sabotage_rejects_missing_cpp_base_field_value() {
        let mut data = SabotageCommandCenterCrateCollideModuleData::default();
        let mut ini = INI::new();

        let err = ini
            .with_inline_source("RequiredKindOf =\nEnd\n", |ini| data.parse_from_ini(ini))
            .expect_err("missing kindof value should fail");

        assert!(matches!(err, INIError::InvalidData));
        assert_eq!(data.base.required_kind_of, 0);
    }
}

