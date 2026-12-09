//! OCLSpecialPower
//!
//! Port of OCLSpecialPower.h and OCLSpecialPower.cpp
//! Author: Colin Day, April 2002 (C++), Rust Port
//!
//! Special powers that are driven by object creation lists (OCL).
//! Creates objects (units, effects, projectiles) at a target location.
//! Used by many other special powers: airdrops, missile strikes, etc.
//!
//! C++ enum OCLCreateLocType determines WHERE created objects originate:
//!   CREATE_AT_EDGE_NEAR_SOURCE (0)  - edge of map near the source object
//!   CREATE_AT_EDGE_NEAR_TARGET (1)  - edge of map near the target location
//!   CREATE_AT_LOCATION (2)          - directly at the target location
//!   USE_OWNER_OBJECT (3)            - at the target location, same team as owner
//!   CREATE_ABOVE_LOCATION (4)       - above the target location (+300 height)
//!   CREATE_AT_EDGE_FARTHEST_FROM_TARGET (5) - farthest map edge from target

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::Snapshotable;
use game_engine::common::thing::module::{Module, ModuleData, ModuleDataHandle, NameKeyType};

use crate::common::science::ScienceType;
use crate::common::{AsciiString, Coord3D, ObjectID, Real};
use crate::helpers::{TheGameLogic, TheObjectCreationListStore, TheTerrainLogic};
use crate::modules::BehaviorModuleInterface;
use crate::object::special_power_module::SpecialPowerModuleData;

/// Wave 406: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

/// Matches C++ CREATE_ABOVE_LOCATION_HEIGHT = 300
const CREATE_ABOVE_LOCATION_HEIGHT: Real = 300.0;

/// Matches C++ MAX_ADJUST_RADIUS = 500
const MAX_ADJUST_RADIUS: Real = 500.0;

/// OCL create location type. Matches C++ OCLCreateLocType enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum OCLCreateLocType {
    /// CREATE_AT_EDGE_NEAR_SOURCE
    CreateAtEdgeNearSource = 0,
    /// CREATE_AT_EDGE_NEAR_TARGET
    CreateAtEdgeNearTarget = 1,
    /// CREATE_AT_LOCATION
    CreateAtLocation = 2,
    /// USE_OWNER_OBJECT
    UseOwnerObject = 3,
    /// CREATE_ABOVE_LOCATION
    CreateAboveLocation = 4,
    /// CREATE_AT_EDGE_FARTHEST_FROM_TARGET
    CreateAtEdgeFarthestFromTarget = 5,
}

impl Default for OCLCreateLocType {
    fn default() -> Self {
        OCLCreateLocType::CreateAtEdgeNearSource
    }
}

/// OCL upgrade pair: a science prerequisite maps to a different OCL.
/// Matches C++ OCLSpecialPowerModuleData::Upgrades.
#[derive(Debug, Clone)]
pub struct OCLUpgrade {
    /// Science that unlocks this OCL variant
    pub science: ScienceType,
    /// Name of the object creation list
    pub ocl_name: AsciiString,
}

impl Default for OCLUpgrade {
    fn default() -> Self {
        Self {
            science: crate::common::science::SCIENCE_INVALID,
            ocl_name: AsciiString::default(),
        }
    }
}

/// Module data for OCLSpecialPower.
/// Matches C++ OCLSpecialPowerModuleData.
#[derive(Debug, Clone)]
pub struct OclSpecialPowerModuleData {
    pub base: SpecialPowerModuleData,
    /// Default OCL name (used when no upgrade science is met)
    pub default_ocl: AsciiString,
    /// Upgrade OCL pairs: if player has science, use that OCL instead
    pub upgrade_ocl: Vec<OCLUpgrade>,
    /// Where created objects originate from
    pub create_loc: OCLCreateLocType,
    /// Whether to adjust target position to nearest passable cell
    pub ocl_adjust_position_to_passable: bool,
    /// Reference thing template name (for construction site placement)
    pub reference_thing_name: AsciiString,
}

impl Default for OclSpecialPowerModuleData {
    fn default() -> Self {
        Self {
            base: SpecialPowerModuleData::default(),
            default_ocl: AsciiString::default(),
            upgrade_ocl: Vec::new(),
            create_loc: OCLCreateLocType::default(),
            ocl_adjust_position_to_passable: false,
            reference_thing_name: AsciiString::default(),
        }
    }
}

impl OclSpecialPowerModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        // The C++ subclass adds its leaf table after SpecialPowerModuleData.
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            crate::object::special_power_module::SPECIAL_POWER_MODULE_FIELDS,
            OCL_SPECIAL_POWER_FIELDS,
        )
    }
}

impl ModuleData for OclSpecialPowerModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.base.get_module_tag_name_key()
    }
}

impl Snapshotable for OclSpecialPowerModuleData {
    fn crc(&self, xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        self.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

/// OCLSpecialPower module.
///
/// Matches C++ OCLSpecialPower which extends SpecialPowerModule.
/// Creates objects from an ObjectCreationList at a target location.
pub struct OclSpecialPower {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
    owner_object_id: ObjectID,
    base_module: crate::object::special_power_module::SpecialPowerModule,
}

impl OclSpecialPower {
    pub fn new(
        module_name_key: NameKeyType,
        owner_object_id: ObjectID,
        data: ModuleDataHandle,
    ) -> Self {
        let base_module = super::interface::make_shared_base_module!(owner_object_id, data, OclSpecialPowerModuleData);
        Self {
            module_name_key,
            owner_object_id,
            base_module,
            data,
        }
    }

    /// Find the best OCL to use, checking upgrade science first.
    /// Matches C++ OCLSpecialPower::findOCL().
    fn find_ocl_name(&self) -> Option<AsciiString> {
        let guard = self.data.read();
        let data = guard.as_any().downcast_ref::<OclSpecialPowerModuleData>()
            .expect("OCL special power data type");
        let upgraded_ocl = crate::object::registry::OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner_guard| {
                owner_guard
                    .with_controlling_player(|player_guard| {
                        data
                            .upgrade_ocl
                            .iter()
                            .find(|upgrade| player_guard.has_science(upgrade.science))
                            .map(|upgrade| upgrade.ocl_name.clone())
                    })
                    .flatten()
            })
            .flatten();
        if let Some(ocl) = upgraded_ocl {
            return Some(ocl);
        }
        if data.default_ocl.is_empty() {
            None
        } else {
            Some(data.default_ocl.clone())
        }
    }

    /// Get the reference thing template name (for construction site placement).
    /// Matches C++ OCLSpecialPower::getReferenceThingTemplate().
    pub fn get_reference_thing_template(&self) -> Option<String> {
        let guard = self.data.read();
        let data = guard.as_any().downcast_ref::<OclSpecialPowerModuleData>()
            .expect("OCL special power data type");
        if data.reference_thing_name.is_empty() {
            None
        } else {
            Some(data.reference_thing_name.to_string())
        }
    }

    /// Execute the OCL power at a location.
    /// Matches C++ OCLSpecialPower::doSpecialPowerAtLocation().
    pub fn do_special_power_at_location(&self, loc: &Coord3D, angle: Real) -> Result<(), String> {
        // Wave 406: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let target_coord = self.resolve_target_coord(loc);
        self.spawn_ocl_at_resolved_location(&target_coord, angle)
    }

    /// Compute the passable-adjusted target coordinate per C++
    /// `OCLSpecialPower.cpp:141-153` (`m_isOCLAdjustPositionToPassable`).
    fn resolve_target_coord(&self, loc: &Coord3D) -> Coord3D {
        let adjust_position = {
            let guard = self.data.read();
            guard
                .as_any()
                .downcast_ref::<OclSpecialPowerModuleData>()
                .expect("OCL special power data type")
                .ocl_adjust_position_to_passable
        };
        if adjust_position {
            if let Some(adjusted) = find_passable_position_near(loc) {
                return adjusted;
            }
        }
        *loc
    }

    fn is_owner_disabled(&self) -> bool {
        TheGameLogic::find_object_by_id(self.owner_object_id)
            .and_then(|owner| owner.read().ok().map(|guard| guard.is_disabled()))
            .unwrap_or(false)
    }

    fn spawn_ocl_at_resolved_location(
        &self,
        target_coord: &Coord3D,
        angle: Real,
    ) -> Result<(), String> {
        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_object_id) else {
            return Ok(());
        };
        {
            let Ok(owner_guard) = owner.read() else {
                return Ok(());
            };
            if owner_guard.is_disabled() {
                return Ok(());
            }
        }

        let Some(ocl_name) = self.find_ocl_name() else {
            return Ok(());
        };

        let Some(ocl) = TheObjectCreationListStore::find_object_creation_list(ocl_name.as_str())
        else {
            log::warn!("OCLSpecialPower: OCL '{}' not found", ocl_name.as_str());
            return Ok(());
        };

        let target_coord = *target_coord;
        let create_loc = {
            let guard = self.data.read();
            guard
                .as_any()
                .downcast_ref::<OclSpecialPowerModuleData>()
                .expect("OCL special power data type")
                .create_loc
        };

        let Ok(owner_guard) = owner.read() else {
            return Ok(());
        };

        // Compute creation coordinate based on create_loc
        // Matches C++ OCLSpecialPower::doSpecialPowerAtLocation() creation coord logic
        let creation_coord = match create_loc {
            OCLCreateLocType::CreateAtEdgeNearSource => TheTerrainLogic::get()
                .map(|terrain| terrain.find_closest_edge_point(owner_guard.get_position()))
                .unwrap_or(*owner_guard.get_position()),
            OCLCreateLocType::CreateAtEdgeNearTarget => TheTerrainLogic::get()
                .map(|terrain| terrain.find_closest_edge_point(&target_coord))
                .unwrap_or(target_coord),
            OCLCreateLocType::CreateAtEdgeFarthestFromTarget => {
                let mut edge = TheTerrainLogic::get()
                    .map(|terrain| terrain.find_farthest_edge_point(&target_coord))
                    .unwrap_or(target_coord);
                edge.z += CREATE_ABOVE_LOCATION_HEIGHT;
                edge
            }
            OCLCreateLocType::CreateAtLocation => target_coord,
            OCLCreateLocType::UseOwnerObject => target_coord,
            OCLCreateLocType::CreateAboveLocation => {
                let mut above = target_coord;
                above.z += CREATE_ABOVE_LOCATION_HEIGHT;
                above
            }
        };
        drop(owner_guard);

        // C++ OCLSpecialPower.cpp:185 passes `angle, false`: the latter is
        // lifetimeFrames, so even USE_OWNER_OBJECT selects the angle overload.
        let ctx = crate::object_creation_list::live_creation_context();

        let result = ocl.create_with_owner_handle(
            &ctx,
            &owner,
            &creation_coord,
            &target_coord,
            Some(angle),
            true,
            0,
        );

        if let Some(created) = result {
            log::debug!(
                "OCLSpecialPower: created object at ({:.1}, {:.1}, {:.1})",
                target_coord.x,
                target_coord.y,
                target_coord.z
            );
            let _ = created; // Object created and added to game world
        }

        Ok(())
    }

    /// Execute the OCL power at an object's position.
    /// Matches C++ OCLSpecialPower::doSpecialPowerAtObject().
    pub fn do_special_power_at_object(&self, obj_id: ObjectID) -> Result<(), String> {
        // Wave 406: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        // Check disabled
        let owner_disabled = crate::object::registry::OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner_guard| {
                owner_guard.is_disabled()
            })
            .unwrap_or(false);
        if owner_disabled {
            return Ok(());
        }

        let Some(obj) = TheGameLogic::find_object_by_id(obj_id) else {
            return Ok(());
        };

        let Ok(obj_guard) = obj.read() else {
            return Ok(());
        };

        let pos = *obj_guard.get_position();
        drop(obj_guard);

        // C++ uses INVALID_ANGLE for object targeting
        let invalid_angle: Real = -999999.0;
        self.do_special_power_at_location(&pos, invalid_angle)
    }

    /// Execute the OCL power with no specific target (use owner position).
    /// Matches C++ OCLSpecialPower::doSpecialPower().
    pub fn do_special_power(&self) -> Result<(), String> {
        // Wave 406: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_object_id) else {
            return Ok(());
        };
        {
            let Ok(owner_guard) = owner.read() else {
                return Ok(());
            };
            if owner_guard.is_disabled() {
                return Ok(());
            }
        }

        let Some(ocl_name) = self.find_ocl_name() else {
            return Ok(());
        };

        let Some(ocl) = TheObjectCreationListStore::find_object_creation_list(ocl_name.as_str())
        else {
            return Ok(());
        };

        let Ok(owner_guard) = owner.read() else {
            return Ok(());
        };
        let pos = *owner_guard.get_position();
        drop(owner_guard);

        let ctx = crate::object_creation_list::live_creation_context();
        // C++ ObjectCreationList::create(..., false) — createOwner=false so
        // DeliverPayload reuses the firing object instead of spawning a transport.
        let _ = ocl.create_with_owner_handle(&ctx, &owner, &pos, &pos, None, false, 0);
        Ok(())
    }

    fn dispatch_do_special_power(
        &mut self,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_object_id) else {
            return;
        };
        let Ok(owner_guard) = owner.read() else {
            return;
        };
        if owner_guard.is_disabled() {
            return;
        }
        let pos = *owner_guard.get_position();
        drop(owner_guard);
        // C++ OCLSpecialPower::doSpecialPower calls the base at-location path first.
        self.base_module
            .do_special_power_at_location(&pos, -999999.0, command_options);
        let _ = OclSpecialPower::do_special_power(self);
    }

    fn dispatch_do_special_power_at_object(
        &mut self,
        object_id: crate::object::special_power_module::ObjectId,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        if self.is_owner_disabled() {
            return;
        }
        let target_pos = crate::object::registry::OBJECT_REGISTRY
            .with_object(object_id, |guard| *guard.get_position())
            .or_else(|| {
                TheGameLogic::find_object_by_id(object_id)
                    .and_then(|obj| obj.read().ok().map(|guard| *guard.get_position()))
            });
        // C++ OCLSpecialPower.cpp:198-207: convert target object to its
        // position and run the full doSpecialPowerAtLocation flow (including
        // passable-coordinate adjustment before the base trigger).
        if let Some(pos) = target_pos {
            self.dispatch_do_special_power_at_location(&pos, -999999.0, command_options);
        }
    }

    fn dispatch_do_special_power_at_location(
        &mut self,
        location: &Coord3D,
        angle: f32,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        if self.is_owner_disabled() {
            return;
        }
        // C++ OCLSpecialPower.cpp:141-157: adjust targetCoord to a passable
        // cell BEFORE running SpecialPowerModule::doSpecialPowerAtLocation so
        // the view object (shroud reveal), sound position, and OCL all use the
        // adjusted point.
        let target_coord = self.resolve_target_coord(location);
        self.base_module
            .do_special_power_at_location(&target_coord, angle, command_options);
        if !dual_world_registry_unavailable() {
            let _ = self.spawn_ocl_at_resolved_location(&target_coord, angle);
        }
    }

    fn dispatch_reference_thing_template(&self) -> Option<String> {
        OclSpecialPower::get_reference_thing_template(self)
    }

    fn dispatch_on_special_power_creation(&mut self) {}
}

/// Try to find a passable position near the given coordinate.
/// Simplified version - the full C++ version uses PartitionManager::findPositionAround
/// with FPF_CLEAR_CELLS_ONLY flag and MAX_ADJUST_RADIUS.
fn find_passable_position_near(target: &Coord3D) -> Option<Coord3D> {
    let Some(partition) = crate::helpers::ThePartitionManager::get() else {
        return Some(*target);
    };

    let options = crate::helpers::FindPositionOptions {
        max_radius: MAX_ADJUST_RADIUS,
        flags: crate::helpers::FPF_CLEAR_CELLS_ONLY,
        ..Default::default()
    };

    let mut result = *target;
    if partition.find_position_around_with_options(target, &options, &mut result) {
        Some(result)
    } else {
        Some(*target)
    }
}

impl Module for OclSpecialPower {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.data)
    }

    fn on_object_created(&mut self) {
        self.base_module.initialize_from_owner();
    }
}

impl Snapshotable for OclSpecialPower {
    fn crc(&self, xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        super::interface::xfer_special_power_subclass(
            &mut self.base_module,
            xfer,
            "OCLSpecialPower",
        )
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        super::interface::load_post_process_special_power_subclass(&mut self.base_module)
    }
}

impl BehaviorModuleInterface for OclSpecialPower {
    fn get_module_name(&self) -> &'static str {
        "OCLSpecialPower"
    }

    fn get_special_power_module_interface(
        &mut self,
    ) -> Option<&mut dyn crate::modules::SpecialPowerModuleInterface> {
        Some(self)
    }

    fn get_special_power_module_interface_const(
        &self,
    ) -> Option<&dyn crate::modules::SpecialPowerModuleInterface> {
        Some(self)
    }
}

super::interface::impl_special_power_subclass!(OclSpecialPower);

// INI field parsers

fn parse_ocl_field(
    _ini: &mut INI,
    data: &mut OclSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .find(|t| **t != "=")
        .ok_or(INIError::InvalidData)?;
    data.default_ocl = AsciiString::from(*token);
    Ok(())
}

fn parse_create_location(
    _ini: &mut INI,
    data: &mut OclSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .find(|t| **t != "=")
        .ok_or(INIError::InvalidData)?;
    data.create_loc = match *token {
        "CREATE_AT_EDGE_NEAR_SOURCE" => OCLCreateLocType::CreateAtEdgeNearSource,
        "CREATE_AT_EDGE_NEAR_TARGET" => OCLCreateLocType::CreateAtEdgeNearTarget,
        "CREATE_AT_LOCATION" => OCLCreateLocType::CreateAtLocation,
        "USE_OWNER_OBJECT" => OCLCreateLocType::UseOwnerObject,
        "CREATE_ABOVE_LOCATION" => OCLCreateLocType::CreateAboveLocation,
        "CREATE_AT_EDGE_FARTHEST_FROM_TARGET" => OCLCreateLocType::CreateAtEdgeFarthestFromTarget,
        _ => {
            // Try to parse as index
            match token.parse::<u8>() {
                Ok(0) => OCLCreateLocType::CreateAtEdgeNearSource,
                Ok(1) => OCLCreateLocType::CreateAtEdgeNearTarget,
                Ok(2) => OCLCreateLocType::CreateAtLocation,
                Ok(3) => OCLCreateLocType::UseOwnerObject,
                Ok(4) => OCLCreateLocType::CreateAboveLocation,
                Ok(5) => OCLCreateLocType::CreateAtEdgeFarthestFromTarget,
                _ => OCLCreateLocType::default(),
            }
        }
    };
    Ok(())
}

fn parse_reference_object(
    _ini: &mut INI,
    data: &mut OclSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .find(|t| **t != "=")
        .ok_or(INIError::InvalidData)?;
    data.reference_thing_name = AsciiString::from(*token);
    Ok(())
}

fn parse_ocl_adjust_position(
    _ini: &mut INI,
    data: &mut OclSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .find(|t| **t != "=")
        .ok_or(INIError::InvalidData)?;
    data.ocl_adjust_position_to_passable = INI::parse_bool(token)?;
    Ok(())
}

fn parse_upgrade_ocl(
    ini: &mut INI,
    data: &mut OclSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    // C++ parseOCLUpgradePair: first token is science (INI::parseScience), second is OCL name
    let non_eq: Vec<&&str> = tokens.iter().filter(|t| **t != "=").collect();
    if non_eq.len() < 2 {
        return Err(INIError::InvalidData);
    }

    let science_name = *non_eq[0];
    let science = if science_name.is_empty() {
        game_engine::common::rts::SCIENCE_INVALID
    } else if let Some(facts) = ini.receiving_science_names() {
        facts
            .science(science_name)
            .unwrap_or(game_engine::common::rts::SCIENCE_INVALID)
    } else {
        game_engine::common::rts::get_science_store()
            .map(|store| store.get_science_from_internal_name(science_name))
            .unwrap_or(game_engine::common::rts::SCIENCE_INVALID)
    };
    let ocl_name = AsciiString::from(*non_eq[1]);

    data.upgrade_ocl.push(OCLUpgrade { science, ocl_name });
    Ok(())
}

const OCL_SPECIAL_POWER_FIELDS: &[FieldParse<OclSpecialPowerModuleData>] = &[
    FieldParse {
        token: "OCL",
        parse: parse_ocl_field,
    },
    FieldParse {
        token: "CreateLocation",
        parse: parse_create_location,
    },
    FieldParse {
        token: "ReferenceObject",
        parse: parse_reference_object,
    },
    FieldParse {
        token: "OCLAdjustPositionToPassable",
        parse: parse_ocl_adjust_position,
    },
    FieldParse {
        token: "UpgradeOCL",
        parse: parse_upgrade_ocl,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ocl_special_power_default() {
        let data = OclSpecialPowerModuleData::default();
        assert!(data.default_ocl.is_empty());
        assert!(data.upgrade_ocl.is_empty());
        assert_eq!(data.create_loc, OCLCreateLocType::CreateAtEdgeNearSource);
        assert!(!data.ocl_adjust_position_to_passable);
    }

    #[test]
    fn test_ocl_create_loc_type_default() {
        assert_eq!(
            OCLCreateLocType::default(),
            OCLCreateLocType::CreateAtEdgeNearSource
        );
    }

    #[test]
    fn test_ocl_create_loc_type_values() {
        assert_eq!(OCLCreateLocType::CreateAtEdgeNearSource as u8, 0);
        assert_eq!(OCLCreateLocType::CreateAtEdgeNearTarget as u8, 1);
        assert_eq!(OCLCreateLocType::CreateAtLocation as u8, 2);
        assert_eq!(OCLCreateLocType::UseOwnerObject as u8, 3);
        assert_eq!(OCLCreateLocType::CreateAboveLocation as u8, 4);
        assert_eq!(OCLCreateLocType::CreateAtEdgeFarthestFromTarget as u8, 5);
    }

    #[test]
    fn test_find_ocl_name_no_upgrades() {
        let mut data = OclSpecialPowerModuleData::default();
        data.default_ocl = AsciiString::from("OCL_TestDefault");
        let power = OclSpecialPower::new(0, 0, ModuleDataHandle::new(data));
        // Without a valid owner, falls back to default
        assert_eq!(
            power.find_ocl_name(),
            Some(AsciiString::from("OCL_TestDefault"))
        );
    }

    #[test]
    fn test_find_ocl_name_empty_default() {
        let data = OclSpecialPowerModuleData::default();
        let power = OclSpecialPower::new(0, 0, ModuleDataHandle::new(data));
        assert_eq!(power.find_ocl_name(), None);
    }

    #[test]
    fn test_module_name() {
        let data = OclSpecialPowerModuleData::default();
        let power = OclSpecialPower::new(0, 0, ModuleDataHandle::new(data));
        assert_eq!(power.get_module_name(), "OCLSpecialPower");
    }

    #[test]
    fn test_parse_upgrade_ocl_uses_science_store_not_string_hash() {
        use game_engine::common::rts::science::{ScienceInfo, ScienceNameFacts, ScienceStore};
        use std::sync::Arc;

        let mut store = ScienceStore::new_owned();
        store.add_science(ScienceInfo::new(811, "SCIENCE_ClusterMines"));
        let facts = Arc::new(ScienceNameFacts::from_store(&store));

        let mut ini = INI::new();
        ini.set_receiving_science_names(facts);

        let mut data = OclSpecialPowerModuleData::default();
        parse_upgrade_ocl(
            &mut ini,
            &mut data,
            &["=", "SCIENCE_ClusterMines", "OCL_SuperClusterMines"],
        )
        .unwrap();
        parse_upgrade_ocl(&mut ini, &mut data, &["=", "SCIENCE_Unknown", "OCL_None"]).unwrap();

        assert_eq!(data.upgrade_ocl.len(), 2);
        assert_eq!(data.upgrade_ocl[0].science, 811);
        assert_eq!(
            data.upgrade_ocl[0].ocl_name.as_str(),
            "OCL_SuperClusterMines"
        );
        assert_eq!(
            data.upgrade_ocl[1].science,
            game_engine::common::rts::SCIENCE_INVALID
        );
    }

    #[test]
    fn test_resolve_target_coord_preserves_input_when_adjust_disabled() {
        let mut data = OclSpecialPowerModuleData::default();
        data.ocl_adjust_position_to_passable = false;
        let power = OclSpecialPower::new(0, 0, ModuleDataHandle::new(data));
        let input = Coord3D::new(123.0, 456.0, 7.0);
        assert_eq!(power.resolve_target_coord(&input), input);
    }
}
