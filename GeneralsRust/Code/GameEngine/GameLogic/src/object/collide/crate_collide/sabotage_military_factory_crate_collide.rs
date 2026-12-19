//! Sabotage Military Factory Crate Collide Module
//!
//! A crate (actually a saboteur - mobile crate) that temporarily disables military factories.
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

/// Module data for sabotage military factory crate collide behavior
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SabotageMilitaryFactoryCrateCollideModuleData {
    /// Base crate collide module data
    pub base: LegacyCrateCollideModuleData,
    /// Duration of sabotage effect in frames
    pub sabotage_frames: u32,
}

impl Default for SabotageMilitaryFactoryCrateCollideModuleData {
    fn default() -> Self {
        Self {
            base: LegacyCrateCollideModuleData::default(),
            sabotage_frames: 0,
        }
    }
}

impl SabotageMilitaryFactoryCrateCollideModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SABOTAGE_MILITARY_FACTORY_CRATE_COLLIDE_FIELDS)
    }
}

fn parse_sabotage_duration(
    _ini: &mut INI,
    data: &mut SabotageMilitaryFactoryCrateCollideModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.sabotage_frames = INI::parse_duration_unsigned_int(super::crate_first_token(tokens)?)?;
    Ok(())
}

const SABOTAGE_MILITARY_FACTORY_CRATE_COLLIDE_FIELDS: &[IniFieldParse<
    SabotageMilitaryFactoryCrateCollideModuleData,
>] = crate_collide_field_parse!(
    base,
    "SabotageDuration" => parse_sabotage_duration,
);

/// Sabotage Military Factory Crate Collide module
#[derive(Debug)]
pub struct SabotageMilitaryFactoryCrateCollide {
    /// Base crate collide functionality
    pub base: LegacyCrateCollide,
    /// Module-specific data
    module_data: ModuleDataView<SabotageMilitaryFactoryCrateCollideModuleData>,
}

impl SabotageMilitaryFactoryCrateCollide {
    /// Create new sabotage military factory crate collide module
    pub fn new(
        object: &Arc<RwLock<Object>>,
        handle: ModuleDataHandle,
    ) -> Self {
        let module_data = ModuleDataView::new(handle.clone(), |data| {
            &data.as_any().downcast_ref::<CrateCollideDataAdapter<SabotageMilitaryFactoryCrateCollideModuleData>>().expect("sabotage crate data").data
        });
        let base_data = ModuleDataView::new(handle, |data| {
            &data.as_any().downcast_ref::<CrateCollideDataAdapter<SabotageMilitaryFactoryCrateCollideModuleData>>().expect("sabotage crate data").data.base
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

        // Can't sabotage aircraft carriers
        if other_lock.is_kind_of(KindOf::AircraftCarrier) {
            return Ok(false);
        }

        // We can only sabotage military factory buildings
        if !other_lock.is_kind_of(KindOf::FSBarracks)
            && !other_lock.is_kind_of(KindOf::FSWarfactory)
            && !other_lock.is_kind_of(KindOf::FSAirfield)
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

        let disable_frame = TheGameLogic::get_frame() + self.module_data.read().sabotage_frames;

        // C++ feedback calls are void side effects; sabotage still completes if they fail.
        let _ = TheRadar::try_infiltration_event(other.clone());

        let _ = self
            .base
            .do_sabotage_feedback_fx(&other, SabotageVictimType::MilitaryFactory);

        if let Ok(other_lock) = other.read() {
            if other_lock.is_locally_controlled() {
                self.base.play_eva(EvaEvent::BuildingSabotaged);
            }
        }

        if let Ok(mut other_lock) = other.write() {
            other_lock.set_disabled_until(DisabledType::DisabledHacked, disable_frame);
        }

        Ok(true)
    }

    /// Check if this is a sabotage building crate collide
    pub fn is_sabotage_building_crate_collide(&self) -> bool {
        true
    }
}

impl LegacyCollideAdapter for SabotageMilitaryFactoryCrateCollide {
    fn legacy_on_collide(
        &mut self,
        other_id: crate::common::ObjectID,
        loc: &CollideCoord3D,
        normal: &CollideCoord3D,
    ) -> Result<(), GameError> {
        let _ = (loc, normal);

        if SabotageMilitaryFactoryCrateCollide::is_valid_to_execute(self, other_id)? {
            let success =
                SabotageMilitaryFactoryCrateCollide::execute_crate_behavior(self, other_id)?;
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
        SabotageMilitaryFactoryCrateCollide::is_valid_to_execute(self, other_id)
    }

    fn legacy_is_sabotage_building_crate_collide(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sabotage_duration_parse_from_ini_uses_cpp_duration_frames() {
        let mut data = SabotageMilitaryFactoryCrateCollideModuleData::default();
        let mut ini = INI::new();
        ini.with_inline_source(
            "SabotageDuration = 1500ms\n\
             RequiredKindOf = FS_BARRACKS|FS_WARFACTORY|FS_AIRFIELD\n\
             End\n",
            |ini| data.parse_from_ini(ini),
        )
        .expect("sabotage military factory ini parses");

        assert_eq!(data.sabotage_frames, 45);
        assert_ne!(
            data.base.required_kind_of & (KindOf::FSBarracks.cpp_mask()),
            0
        );
        assert_ne!(
            data.base.required_kind_of & (KindOf::FSWarfactory.cpp_mask()),
            0
        );
        assert_ne!(
            data.base.required_kind_of & (KindOf::FSAirfield.cpp_mask()),
            0
        );
    }

    #[test]
    fn sabotage_duration_rejects_missing_value_like_cpp() {
        let mut data = SabotageMilitaryFactoryCrateCollideModuleData::default();
        let mut ini = INI::new();

        let err = parse_sabotage_duration(&mut ini, &mut data, &["="])
            .expect_err("missing duration should fail");

        assert!(matches!(err, INIError::InvalidData));
        assert_eq!(data.sabotage_frames, 0);
    }
}
