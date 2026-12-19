//! Sabotage Superweapon Crate Collide Module
//!
//! A crate (actually a saboteur - mobile crate) that resets the timer on the target superweapon.
//! Author: Kris Morness, June 2003 (original C++), converted to Rust

use crate::common::ObjectID;
use crate::contain_module_overrides::collide_crates::CrateCollideDataAdapter;
use game_engine::common::thing::module::{ModuleDataHandle, ModuleDataView};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

// Import types that would be defined in other modules
use crate::common::*;
use crate::object::collide::Coord3D as CollideCoord3D;
use crate::object::collide::LegacyCollideAdapter;
use crate::object::collide::crate_collide::crate_collide::{
    CrateCollide as LegacyCrateCollide, CrateCollideModuleData as LegacyCrateCollideModuleData,
};
use crate::object::collide::crate_collide::*;
use crate::object::*;
use game_engine::common::ini::{FieldParse as IniFieldParse, INI, INIError};

/// Module data for sabotage superweapon crate collide behavior
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SabotageSuperweaponCrateCollideModuleData {
    /// Base crate collide module data
    pub base: LegacyCrateCollideModuleData,
}

impl Default for SabotageSuperweaponCrateCollideModuleData {
    fn default() -> Self {
        Self {
            base: LegacyCrateCollideModuleData::default(),
        }
    }
}

impl SabotageSuperweaponCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SABOTAGE_SUPERWEAPON_CRATE_COLLIDE_FIELDS)
    }
}

const SABOTAGE_SUPERWEAPON_CRATE_COLLIDE_FIELDS: &[IniFieldParse<
    SabotageSuperweaponCrateCollideModuleData,
>] = crate_collide_field_parse!(base);

/// Sabotage Superweapon Crate Collide module
#[derive(Debug)]
pub struct SabotageSuperweaponCrateCollide {
    /// Base crate collide functionality
    pub base: LegacyCrateCollide,
}

impl SabotageSuperweaponCrateCollide {
    /// Create new sabotage superweapon crate collide module
    pub fn new(
        object: &Arc<RwLock<Object>>,
        handle: ModuleDataHandle,
    ) -> Self {
        let base_data = ModuleDataView::new(handle, |data| {
            &data.as_any().downcast_ref::<CrateCollideDataAdapter<SabotageSuperweaponCrateCollideModuleData>>().expect("sabotage crate data").data.base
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

        // We can only sabotage superweapon structures
        if !other_lock.is_kind_of(KindOf::FSSuperweapon)
            && !other_lock.is_kind_of(KindOf::FSStrategyCenter)
        {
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
            .do_sabotage_feedback_fx(&other, SabotageVictimType::Superweapon);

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
impl LegacyCollideAdapter for SabotageSuperweaponCrateCollide {
    fn legacy_on_collide(
        &mut self,
        other_id: crate::common::ObjectID,
        loc: &CollideCoord3D,
        normal: &CollideCoord3D,
    ) -> Result<(), GameError> {
        let _ = (loc, normal);

        if SabotageSuperweaponCrateCollide::is_valid_to_execute(self, other_id)? {
            let success = SabotageSuperweaponCrateCollide::execute_crate_behavior(self, other_id)?;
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
        SabotageSuperweaponCrateCollide::is_valid_to_execute(self, other_id)
    }

    fn legacy_is_sabotage_building_crate_collide(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn superweapon_sabotage_parse_from_ini_preserves_cpp_base_fields() {
        let mut data = SabotageSuperweaponCrateCollideModuleData::default();
        let mut ini = INI::new();
        ini.with_inline_source(
            "RequiredKindOf = FS_SUPERWEAPON\n\
             ForbiddenKindOf = FS_STRATEGY_CENTER\n\
             BuildingPickup = Yes\n\
             ExecuteAnimationTime = 2.75\n\
             End\n",
            |ini| data.parse_from_ini(ini),
        )
        .expect("superweapon sabotage ini parses");

        assert_ne!(
            data.base.required_kind_of & (KindOf::FSSuperweapon.cpp_mask()),
            0
        );
        assert_ne!(
            data.base.forbidden_kind_of & (KindOf::FSStrategyCenter.cpp_mask()),
            0
        );
        assert!(data.base.is_building_pickup);
        assert!((data.base.execute_animation_display_time_seconds - 2.75).abs() < f32::EPSILON);
    }

    #[test]
    fn superweapon_sabotage_rejects_missing_cpp_base_field_value() {
        let mut data = SabotageSuperweaponCrateCollideModuleData::default();
        let mut ini = INI::new();

        let err = ini
            .with_inline_source("RequiredKindOf =\nEnd\n", |ini| data.parse_from_ini(ini))
            .expect_err("missing kindof value should fail");

        assert!(matches!(err, INIError::InvalidData));
        assert_eq!(data.base.required_kind_of, 0);
    }
}

