//! Dock update modules
//!
//! Provides docking infrastructure for units to enter buildings for various
//! purposes: repair, supply collection, transport, etc.

use crate::common::xfer::XferExt;
use crate::common::*;
use crate::damage::DamageInfoInput;
use crate::helpers::{
    FindPositionOptions, TheGameText, TheInGameUI, ThePartitionManager, TheTerrainLogic,
};

use crate::modules::{BehaviorModule, BehaviorModuleInterface, DockUpdateInterface};
use crate::object::behavior::behavior_module::{BehaviorModuleData, xfer_update_module_base_state};
use crate::object::drawable::DrawableArcExt;
use crate::object::{Object, ObjectLockExt};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{Module, ModuleData, ModuleDataHandle, ModuleDataRead};
use generals_game_domain::ObjectId;
use generals_sim::docking::{DYNAMIC_APPROACH_VECTOR_FLAG, DockApproachQueue, RepairDockCache};
use std::sync::{Arc, RwLock};

const SINGLE_DOCK_BONE_START_INDEX: usize = 0;
const APPROACH_BONE_START_INDEX: usize = 1;

/// Base dock update module data.
#[derive(Debug, Clone)]
pub struct DockUpdateModuleData {
    pub base: BehaviorModuleData,
    /// A positive number is an absolute, DYNAMIC_APPROACH_VECTOR_FLAG means dynamic vector.
    pub number_approach_positions_data: Int,
    pub is_allow_passthrough: Bool,
}

impl DockUpdateModuleData {
    pub fn new() -> Self {
        Self {
            base: BehaviorModuleData::default(),
            number_approach_positions_data: 0,
            is_allow_passthrough: true,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, DOCK_UPDATE_FIELDS)
    }
}

impl Default for DockUpdateModuleData {
    fn default() -> Self {
        Self::new()
    }
}

pub type DockUpdateData = DockUpdateModuleData;

crate::impl_behavior_module_data_via_base!(DockUpdateModuleData, base);

fn parse_number_approach_positions(
    _ini: &mut INI,
    data: &mut DockUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.number_approach_positions_data = INI::parse_int(token)?;
    Ok(())
}

fn parse_allows_passthrough(
    _ini: &mut INI,
    data: &mut DockUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.is_allow_passthrough = INI::parse_bool(token)?;
    Ok(())
}

pub(super) const DOCK_UPDATE_FIELDS: &[FieldParse<DockUpdateModuleData>] = &[
    FieldParse {
        token: "NumberApproachPositions",
        parse: parse_number_approach_positions,
    },
    FieldParse {
        token: "AllowsPassthrough",
        parse: parse_allows_passthrough,
    },
];

/// Main dock update module
#[derive(Debug)]
pub struct DockUpdate {
    /// Module configuration
    pub(super) data: ModuleDataHandle,
    /// Owning object ID
    owner_id: ObjectID,
    /// UpdateModule scheduler state serialized by the C++ base class.
    next_call_frame_and_phase: UnsignedInt,
    /// Dock positions loaded from drawable bones.
    enter_position: Coord3D,
    dock_position: Coord3D,
    exit_position: Coord3D,
    positions_loaded: Bool,
    approach: DockApproachQueue,
    active_docker: ObjectID,
    docker_inside: Bool,
    dock_crippled: Bool,
    dock_open: Bool,
}

fn dock_base_data(data: &dyn ModuleData) -> &DockUpdateModuleData {
    let data = data.as_any();
    if let Some(data) = data.downcast_ref::<DockUpdateModuleData>() {
        data
    } else if let Some(data) = data.downcast_ref::<RepairDockUpdateData>() {
        &data.base
    } else if let Some(data) = data.downcast_ref::<SupplyCenterDockUpdateData>() {
        &data.base
    } else if let Some(data) = data.downcast_ref::<super::RailedTransportDockUpdateData>() {
        &data.base
    } else if let Some(data) = data.downcast_ref::<super::SupplyWarehouseDockUpdateData>() {
        &data.base
    } else if let Some(data) = data.downcast_ref::<super::PrisonDockUpdateData>() {
        &data.base
    } else {
        panic!("DockUpdate requires dock module data")
    }
}

impl DockUpdate {
    /// Create a new dock update module
    pub fn new(data: DockUpdateModuleData, owner_id: ObjectID, owner_position: &Coord3D) -> Self {
        Self::from_shared(ModuleDataHandle::new(data), owner_id, owner_position)
    }

    pub fn from_shared(data: ModuleDataHandle, owner_id: ObjectID, _owner_position: &Coord3D) -> Self {
        let number_approach_positions = dock_base_data(&*data.read()).number_approach_positions_data;
        let mut approach = DockApproachQueue::new(number_approach_positions);
        approach.number_approach_position_bones = -1;
        approach.waiting_bones.resize(approach.owners.len(), Coord3D::ZERO);

        Self {
            data,
            owner_id,
            next_call_frame_and_phase: 0,
            enter_position: Coord3D::ZERO,
            dock_position: Coord3D::ZERO,
            exit_position: Coord3D::ZERO,
            positions_loaded: false,
            approach,
            active_docker: INVALID_ID,
            docker_inside: false,
            dock_crippled: false,
            dock_open: true,
        }
    }

    pub fn owner_id(&self) -> ObjectID {
        self.owner_id
    }

    fn load_dock_positions(&mut self) {
        let Some((ignore_bones, drawable)) =
            crate::object::registry::OBJECT_REGISTRY.with_object(self.owner_id, |owner_guard| {
                (
                    owner_guard.is_kind_of(KindOf::IgnoreDockingBones),
                    owner_guard.get_drawable(),
                )
            })
        else {
            return;
        };
        let Some(drawable) = drawable else {
            return;
        };
        let Ok(drawable_guard) = drawable.read() else {
            return;
        };

        if !ignore_bones {
            if let Some(pos) = drawable_guard
                .get_pristine_bone_positions("DockStart", SINGLE_DOCK_BONE_START_INDEX, 1)
                .first()
            {
                self.enter_position = *pos;
            }
            if let Some(pos) = drawable_guard
                .get_pristine_bone_positions("DockAction", SINGLE_DOCK_BONE_START_INDEX, 1)
                .first()
            {
                self.dock_position = *pos;
            }
            if let Some(pos) = drawable_guard
                .get_pristine_bone_positions("DockEnd", SINGLE_DOCK_BONE_START_INDEX, 1)
                .first()
            {
                self.exit_position = *pos;
            }

            if self.approach.number_approach_positions != DYNAMIC_APPROACH_VECTOR_FLAG {
                let count = self.approach.waiting_bones.len();
                let positions = drawable_guard.get_pristine_bone_positions(
                    "DockWaiting",
                    APPROACH_BONE_START_INDEX,
                    count,
                );
                self.approach.number_approach_position_bones = positions.len() as Int;
                if count == positions.len() {
                    for (slot, pos) in self.approach.waiting_bones.iter_mut().zip(positions.iter()) {
                        *slot = *pos;
                    }
                }
            } else {
                self.approach.number_approach_position_bones = 0;
            }
        } else {
            self.approach.number_approach_position_bones = 0;
        }

        self.positions_loaded = true;
    }

    fn compute_approach_position(
        &mut self,
        position_index: usize,
        docker_id: ObjectID,
        their_position: Coord3D,
        airborne: bool,
    ) -> Coord3D {
        if !self.positions_loaded {
            self.load_dock_positions();
        }

        let approach = if position_index < self.approach.waiting_bones.len() {
            Some(self.approach.waiting_bones[position_index])
        } else {
            None
        };
        let Some(mut working_position) =
            crate::object::registry::OBJECT_REGISTRY.with_object(self.owner_id, |owner_guard| {
                let mut working_position = if let Some(approach_pos) = approach {
                    owner_guard
                        .convert_bone_pos_to_world_pos(Some(&approach_pos), None)
                        .transform_point3(Coord3D::ZERO)
                } else {
                    *owner_guard.get_position()
                };

                if self.approach.number_approach_position_bones == 0 {
                    let our_position = owner_guard.get_position();
                    let mut offset = their_position - *our_position;
                    if offset.length_squared() > 0.0001 {
                        offset = offset.normalize();
                        offset *= owner_guard.get_geometry_info().get_major_radius() * 0.5;
                    }
                    working_position += offset;
                }
                working_position
            })
        else {
            return Coord3D::ZERO;
        };

        if let Some(partition) = ThePartitionManager::get() {
            let mut best_position = working_position;
            let mut options = FindPositionOptions::default();
            options.min_radius = 0.0;
            options.max_radius = 100.0;
            options.source_to_path_to_dest_id = Some(docker_id);
            if airborne {
                options.ignore_object_id = Some(self.owner_id);
            }

            if partition.find_position_around_with_options(
                &working_position,
                &options,
                &mut best_position,
            ) {
                return best_position;
            }
        }

        working_position
    }

    #[allow(dead_code)]
    pub(crate) fn approach_positions_len(&self) -> usize {
        self.approach.waiting_bones.len()
    }

    #[allow(dead_code)]
    pub(crate) fn all_approaches_unoccupied(&self) -> bool {
        self.approach.owned_dockers().next().is_none()
    }

    pub(crate) fn active_docker_id(&self) -> ObjectID {
        self.active_docker
    }

    pub(crate) fn docker_inside(&self) -> Bool {
        self.docker_inside
    }

    /// C++ `getEnterPosition` loads bones if `m_positionsLoaded` is false.
    fn enter_position_or_peek(&self) -> Coord3D {
        if self.positions_loaded {
            self.enter_position
        } else {
            peek_pristine_dock_bone(self.owner_id, "DockStart").unwrap_or(self.enter_position)
        }
    }

    fn dock_position_or_peek(&self) -> Coord3D {
        if self.positions_loaded {
            self.dock_position
        } else {
            peek_pristine_dock_bone(self.owner_id, "DockAction").unwrap_or(self.dock_position)
        }
    }

    fn exit_position_or_peek(&self) -> Coord3D {
        if self.positions_loaded {
            self.exit_position
        } else {
            peek_pristine_dock_bone(self.owner_id, "DockEnd").unwrap_or(self.exit_position)
        }
    }
}

impl BehaviorModuleInterface for DockUpdate {
    fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.active_docker == INVALID_ID && !self.dock_crippled {
            self.active_docker = self
                .approach
                .promote_active(None, false, false)
                .map_or(INVALID_ID, |docker| docker.0);
        } else {
            let _ = crate::object::registry::OBJECT_REGISTRY.with_object(
                self.owner_id,
                |owner_guard| {
                    if owner_guard.is_kind_of(KindOf::SupplySource) {
                        if let Some(docker) =
                            crate::helpers::TheGameLogic::find_object_by_id(self.active_docker)
                        {
                            if let Ok(mut docker_guard) = docker.write() {
                                if docker_guard.is_kind_of(KindOf::Dozer)
                                    && docker_guard.is_kind_of(KindOf::Harvester)
                                {
                                    if let Some(drawable) = docker_guard.get_drawable() {
                                        let flags = drawable.get_model_condition_flags();
                                        if flags.contains(MODELCONDITION_DOCKING_BEGINNING) {
                                            let _ = docker_guard.clear_model_condition_flags(
                                                ModelConditionFlags::MOVING,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
            );
        }

        Ok(())
    }

    fn get_module_name(&self) -> &str {
        "DockUpdate"
    }

    fn get_interface_mask() -> u32 {
        0x00000004 // DOCK_UPDATE interface
    }

    fn get_dock_update_interface(&mut self) -> Option<&mut dyn DockUpdateInterface> {
        Some(self)
    }
}

impl BehaviorModule for DockUpdate {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log::info!("DockUpdate module initialized for object {}", self.owner_id);
        Ok(())
    }

    fn on_destroy(&mut self) {
        log::info!("DockUpdate module destroyed for object {}", self.owner_id);
        self.approach.waiting_bones.clear();
        self.approach.owners.clear();
        self.approach.reached.clear();
    }
}

fn resolve_dock_object(id: ObjectID) -> Option<Arc<RwLock<Object>>> {
    if id == INVALID_ID {
        return None;
    }
    crate::object::registry::OBJECT_REGISTRY.get_object(id)
}

fn peek_pristine_dock_bone(owner_id: ObjectID, bone: &str) -> Option<Coord3D> {
    crate::object::registry::OBJECT_REGISTRY.with_object(owner_id, |owner_guard| {
        if owner_guard.is_kind_of(KindOf::IgnoreDockingBones) {
            return None;
        }
        let drawable = owner_guard.get_drawable()?;
        let drawable_guard = drawable.read().ok()?;
        drawable_guard
            .get_pristine_bone_positions(bone, SINGLE_DOCK_BONE_START_INDEX, 1)
            .first()
            .copied()
    })?
}

impl DockUpdateInterface for DockUpdate {
    fn is_dock_open(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(self.dock_open)
    }

    fn set_dock_open(&mut self, open: Bool) {
        self.dock_open = open;
    }

    fn is_clear_to_approach(
        &self,
        obj_id: ObjectID,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(self.approach.is_clear_to_approach(ObjectId(obj_id)))
    }

    fn cancel_dock(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if obj_id == INVALID_ID {
            return Ok(());
        }

        // The actor can already be gone when its reservation is cancelled.
        self.approach.cancel_docker(ObjectId(obj_id));

        if self.active_docker == obj_id {
            self.active_docker = INVALID_ID;
            self.docker_inside = false;
            let clear = MODELCONDITION_DOCKING_ENDING
                | MODELCONDITION_DOCKING_BEGINNING
                | MODELCONDITION_DOCKING_ACTIVE
                | MODELCONDITION_DOCKING;
            let registry = crate::object::registry::OBJECT_REGISTRY;
            let _ = registry.with_object_mut(self.owner_id, |owner| {
                let _ = owner.clear_model_condition_flags(clear);
            });
            let _ = registry.with_object_mut(obj_id, |docker| {
                let _ = docker.clear_model_condition_flags(clear);
            });
        }

        Ok(())
    }

    fn reserve_approach_position(
        &mut self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
        approach_pos: &mut i32,
        airborne: bool,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        if !self.positions_loaded {
            self.load_dock_positions();
        }

        let Some(obj) = resolve_dock_object(obj_id) else {
            return Ok(false);
        };
        // Partition search reads the docker again. Keep only immutable query inputs
        // on the stack and release its Object borrow before entering the search.
        let their_position = *obj
            .read()
            .map_err(|_| "dock actor borrowed")?
            .get_position();

        let previous_len = self.approach.owners.len();
        let Some(index) = self.approach.reserve_approach_in_slot_order(ObjectId(obj_id)) else {
            return Ok(false);
        };
        if index == previous_len {
            self.approach.waiting_bones.push(Coord3D::ZERO);
            self.load_dock_positions();
        }
        *goal_pos = self.compute_approach_position(index, obj_id, their_position, airborne);
        *approach_pos = index as i32;
        Ok(true)
    }

    fn advance_approach_position(
        &mut self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
        approach_pos: &mut i32,
        airborne: bool,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        if !self.positions_loaded {
            self.load_dock_positions();
        }

        let Some(obj) = resolve_dock_object(obj_id) else {
            return Ok(false);
        };
        // Partition search reads the docker again. Keep only immutable query inputs
        // on the stack and release its Object borrow before entering the search.
        let their_position = *obj
            .read()
            .map_err(|_| "dock actor borrowed")?
            .get_position();

        let Some(next) = self
            .approach
            .advance_into_previous_slot(ObjectId(obj_id), *approach_pos)
        else {
            return Ok(false);
        };
        *goal_pos = self.compute_approach_position(next as usize, obj_id, their_position, airborne);
        *approach_pos = next;
        Ok(true)
    }

    fn is_clear_to_advance(
        &self,
        obj_id: ObjectID,
        approach_position: i32,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(self.approach.is_clear_to_advance(ObjectId(obj_id), approach_position))
    }

    fn on_approach_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.approach.on_approach_reached(ObjectId(obj_id));
        Ok(())
    }

    fn is_clear_to_enter(
        &self,
        obj_id: ObjectID,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(obj_id == self.active_docker)
    }

    fn get_enter_position(
        &self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
        airborne: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // C++ getEnterPosition always loadDockPositions if not loaded.
        let enter = self.enter_position_or_peek();
        let zero = Coord3D::ZERO;
        if enter == zero {
            if let Some(obj) = resolve_dock_object(obj_id) {
                if let Ok(docker_guard) = obj.read() {
                    if airborne {
                        if let Some(owner) =
                            crate::helpers::TheGameLogic::find_object_by_id(self.owner_id)
                        {
                            if let Ok(owner_guard) = owner.read() {
                                *goal_pos = *owner_guard.get_position();
                                return Ok(());
                            }
                        }
                    }
                    *goal_pos = *docker_guard.get_position();
                }
            }
            return Ok(());
        }

        let _ =
            crate::object::registry::OBJECT_REGISTRY.with_object(self.owner_id, |owner_guard| {
                let world = owner_guard.convert_bone_pos_to_world_pos(Some(&enter), None);
                *goal_pos = world.transform_point3(Coord3D::ZERO);
            });
        Ok(())
    }

    fn on_enter_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(obj) = resolve_dock_object(obj_id) else {
            return Ok(());
        };
        let mut obj_guard = obj.write().unwrap();

        let clear = MODELCONDITION_DOCKING_ENDING;
        let set = MODELCONDITION_DOCKING_BEGINNING | MODELCONDITION_DOCKING;
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object_mut(
            self.owner_id,
            |owner_guard| {
                let _ = owner_guard.clear_and_set_model_condition_flags(clear, set);
            },
        );
        let _ = obj_guard.clear_and_set_model_condition_flags(clear, set);

        self.docker_inside = true;

        self.approach.on_enter_reached(ObjectId(obj_id));
        Ok(())
    }

    fn get_dock_position(
        &self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let enter = self.enter_position_or_peek();
        let dock = self.dock_position_or_peek();
        let zero = Coord3D::ZERO;
        if enter == zero {
            if let Some(obj) = resolve_dock_object(obj_id) {
                if let Ok(docker_guard) = obj.read() {
                    *goal_pos = *docker_guard.get_position();
                }
            }
            return Ok(());
        }

        let _ =
            crate::object::registry::OBJECT_REGISTRY.with_object(self.owner_id, |owner_guard| {
                let world = owner_guard.convert_bone_pos_to_world_pos(Some(&dock), None);
                *goal_pos = world.transform_point3(Coord3D::ZERO);
            });
        Ok(())
    }

    fn on_dock_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(obj) = resolve_dock_object(obj_id) else {
            return Ok(());
        };
        let mut obj_guard = obj.write().unwrap();

        let clear = MODELCONDITION_DOCKING_BEGINNING;
        let set = MODELCONDITION_DOCKING_ACTIVE;
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object_mut(
            self.owner_id,
            |owner_guard| {
                let _ = owner_guard.clear_and_set_model_condition_flags(clear, set);
            },
        );
        let _ = obj_guard.clear_and_set_model_condition_flags(clear, set);

        Ok(())
    }

    fn action(
        &mut self,
        _obj_id: ObjectID,
        _drone_id: Option<ObjectID>,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(false)
    }

    fn get_exit_position(
        &self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let enter = self.enter_position_or_peek();
        let exit = self.exit_position_or_peek();
        let zero = Coord3D::ZERO;
        if enter == zero {
            if let Some(obj) = resolve_dock_object(obj_id) {
                if let Ok(docker_guard) = obj.read() {
                    *goal_pos = *docker_guard.get_position();
                }
            }
            return Ok(());
        }

        let _ =
            crate::object::registry::OBJECT_REGISTRY.with_object(self.owner_id, |owner_guard| {
                let world = owner_guard.convert_bone_pos_to_world_pos(Some(&exit), None);
                *goal_pos = world.transform_point3(Coord3D::ZERO);
            });
        Ok(())
    }

    fn on_exit_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(obj) = resolve_dock_object(obj_id) else {
            return Ok(());
        };
        let mut obj_guard = obj.write().unwrap();

        let clear = MODELCONDITION_DOCKING_ACTIVE | MODELCONDITION_DOCKING;
        let set = MODELCONDITION_DOCKING_ENDING;
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object_mut(
            self.owner_id,
            |owner_guard| {
                let _ = owner_guard.clear_and_set_model_condition_flags(clear, set);
            },
        );
        let _ = obj_guard.clear_and_set_model_condition_flags(clear, set);

        self.docker_inside = false;
        if self.active_docker == obj_id {
            self.active_docker = INVALID_ID;
        } else if self.dock_open {
            log::warn!(
                "DockUpdate {}: exit reached by unexpected docker {}",
                self.owner_id,
                obj_id
            );
        }

        Ok(())
    }

    fn is_allow_passthrough_type(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(dock_base_data(&*self.data.read()).is_allow_passthrough)
    }

    fn is_rally_point_after_dock_type(
        &self,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(false)
    }

    fn set_dock_crippled(
        &mut self,
        crippled: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.dock_crippled = crippled;
        Ok(())
    }
}

impl Snapshotable for DockUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|err| format!("DockUpdate::xfer version failed: {err}"))?;

        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase)?;

        xfer.xfer_coord3d(&mut self.enter_position);
        xfer.xfer_coord3d(&mut self.dock_position);
        xfer.xfer_coord3d(&mut self.exit_position);
        // A rejected vector must leave the receiving slot table internally consistent.
        let mut staged_approach = xfer.is_reading().then(|| {
            let mut queue = DockApproachQueue::new(0);
            queue.number_approach_position_bones = self.approach.number_approach_position_bones;
            queue
        });
        let approach = staged_approach.as_mut().unwrap_or(&mut self.approach);
        xfer.xfer_int(&mut approach.number_approach_positions)
            .map_err(|err| format!("DockUpdate::xfer number_approach_positions failed: {err}"))?;
        xfer.xfer_bool(&mut self.positions_loaded)
            .map_err(|err| format!("DockUpdate::xfer positions_loaded failed: {err}"))?;

        let mut position_count = approach.waiting_bones.len() as Int;
        xfer.xfer_int(&mut position_count)
            .map_err(|err| format!("DockUpdate::xfer approach_positions size failed: {err}"))?;
        let count = usize::try_from(position_count)
            .map_err(|_| "DockUpdate::xfer negative approach position count")?;
        approach.waiting_bones.resize(count, Coord3D::ZERO);
        for position in &mut approach.waiting_bones {
            xfer.xfer_coord3d(position);
        }

        let mut owner_count = approach.owners.len() as Int;
        xfer.xfer_int(&mut owner_count)
            .map_err(|err| format!("DockUpdate::xfer approach_position_owners size failed: {err}"))?;
        if owner_count != position_count {
            return Err("DockUpdate::xfer approach position and owner counts differ".into());
        }
        approach.owners.resize(count, None);
        for owner in &mut approach.owners {
            let mut id = owner.map_or(INVALID_ID, |docker| docker.0);
            xfer.xfer_object_id(&mut id)
                .map_err(|err| format!("DockUpdate::xfer approach_position_owner failed: {err}"))?;
            *owner = (id != INVALID_ID).then_some(ObjectId(id));
        }

        let mut reached_count = approach.reached.len() as Int;
        xfer.xfer_int(&mut reached_count)
            .map_err(|err| format!("DockUpdate::xfer approach_position_reached size failed: {err}"))?;
        if reached_count != position_count {
            return Err("DockUpdate::xfer approach position and reached counts differ".into());
        }
        approach.reached.resize(count, false);
        for reached in &mut approach.reached {
            xfer.xfer_bool(reached).map_err(|err| {
                format!("DockUpdate::xfer approach_position_reached failed: {err}")
            })?;
        }

        xfer.xfer_object_id(&mut self.active_docker)
            .map_err(|err| format!("DockUpdate::xfer active_docker failed: {err}"))?;
        xfer.xfer_bool(&mut self.docker_inside)
            .map_err(|err| format!("DockUpdate::xfer docker_inside failed: {err}"))?;
        xfer.xfer_bool(&mut self.dock_crippled)
            .map_err(|err| format!("DockUpdate::xfer dock_crippled failed: {err}"))?;
        xfer.xfer_bool(&mut self.dock_open)
            .map_err(|err| format!("DockUpdate::xfer dock_open failed: {err}"))?;
        if let Some(approach) = staged_approach {
            self.approach = approach;
        }
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

// ============================================================================
// SPECIALIZED DOCK TYPES
// ============================================================================

/// Repair dock for vehicle repair
#[derive(Debug, Clone)]
pub struct RepairDockUpdateData {
    /// Base dock data
    pub base: DockUpdateModuleData,
    /// Frames required for full heal
    pub frames_for_full_heal: Real,
}

impl RepairDockUpdateData {
    pub fn new() -> Self {
        Self {
            base: DockUpdateModuleData::default(),
            frames_for_full_heal: 1.0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            DOCK_UPDATE_FIELDS,
            REPAIR_DOCK_UPDATE_FIELDS,
        )
    }
}

impl Default for RepairDockUpdateData {
    fn default() -> Self {
        Self::new()
    }
}

impl Snapshotable for RepairDockUpdateData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

crate::impl_legacy_module_data_via_base!(RepairDockUpdateData, base);

fn parse_time_for_full_heal(
    _ini: &mut INI,
    data: &mut RepairDockUpdateData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.frames_for_full_heal = INI::parse_duration_real(token)?;
    Ok(())
}

const REPAIR_DOCK_UPDATE_FIELDS: &[FieldParse<RepairDockUpdateData>] = &[FieldParse {
    token: "TimeForFullHeal",
    parse: parse_time_for_full_heal,
}];

/// Repair dock module
#[derive(Debug)]
pub struct RepairDockUpdate {
    /// Base dock
    base: DockUpdate,
    /// Repair configuration
    data: ModuleDataHandle,
    repair_cache: RepairDockCache,
}

impl RepairDockUpdate {
    pub fn new(data: RepairDockUpdateData, owner_id: ObjectID, owner_position: &Coord3D) -> Self {
        Self::from_shared(ModuleDataHandle::new(data), owner_id, owner_position)
    }

    pub fn from_shared(data: ModuleDataHandle, owner_id: ObjectID, owner_position: &Coord3D) -> Self {
        Self {
            base: DockUpdate::from_shared(data.clone(), owner_id, owner_position),
            data,
            repair_cache: RepairDockCache::default(),
        }
    }

    fn repair_unit(&mut self, unit_id: ObjectID) -> Result<bool, String> {
        let Some(unit) = resolve_dock_object(unit_id) else {
            return Ok(false);
        };

        // C++ heals through the body interface. Release the Object read before
        // body callbacks, which may synchronously read or mutate their owner.
        let body = { unit.read().unwrap().get_body_module() };
        let Some(body) = body else {
            return Ok(false);
        };
        let mut body_guard = body.lock().expect("repair dock body module poisoned");
        let current_health = body_guard.get_health();
        let max_health = body_guard.get_max_health();

        let amount = self.repair_cache.rate_for(
            ObjectId(unit_id),
            max_health,
            current_health,
            || {
                let data = self.data.read();
                let data = ModuleData::as_any(&*data)
                    .downcast_ref::<RepairDockUpdateData>()
                    .expect("RepairDockUpdate requires RepairDockUpdateData");
                Some(data.frames_for_full_heal)
            },
        );
        if current_health >= max_health {
            self.repair_cache.last_repair = None;
            return Ok(false);
        }

        let mut healing_info = repair_healing_info(amount, self.base.owner_id);
        let _ = body_guard.attempt_healing(&mut healing_info);
        Ok(true)
    }
}

fn repair_healing_info(amount: Real, source_id: ObjectID) -> DamageInfo {
    let mut healing_info = DamageInfo {
        input: DamageInfoInput {
            damage_type: DamageType::Healing,
            death_type: DeathType::None,
            source_id,
            amount,
            ..Default::default()
        },
        ..Default::default()
    };
    healing_info.sync_from_input();
    healing_info
}

// Delegate to base implementation
impl BehaviorModuleInterface for RepairDockUpdate {
    fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.update()
    }

    fn get_module_name(&self) -> &str {
        "RepairDockUpdate"
    }

    fn get_interface_mask() -> u32 {
        0x00000004
    }

    fn get_dock_update_interface(&mut self) -> Option<&mut dyn DockUpdateInterface> {
        Some(self)
    }
}

impl BehaviorModule for RepairDockUpdate {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.init()
    }

    fn on_destroy(&mut self) {
        crate::resource::remove_supply_center(self.base.owner_id());
        self.base.on_destroy()
    }
}

impl DockUpdateInterface for RepairDockUpdate {
    fn is_dock_open(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base.is_dock_open()
    }

    fn set_dock_open(&mut self, open: Bool) {
        self.base.set_dock_open(open);
    }

    fn is_clear_to_approach(
        &self,
        obj_id: ObjectID,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base.is_clear_to_approach(obj_id)
    }

    fn cancel_dock(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.cancel_dock(obj_id)
    }

    fn reserve_approach_position(
        &mut self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
        approach_pos: &mut i32,
        airborne: bool,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base
            .reserve_approach_position(obj_id, goal_pos, approach_pos, airborne)
    }

    fn advance_approach_position(
        &mut self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
        approach_pos: &mut i32,
        airborne: bool,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base
            .advance_approach_position(obj_id, goal_pos, approach_pos, airborne)
    }

    fn is_clear_to_advance(
        &self,
        obj_id: ObjectID,
        approach_position: i32,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base.is_clear_to_advance(obj_id, approach_position)
    }

    fn on_approach_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_approach_reached(obj_id)
    }

    fn is_clear_to_enter(
        &self,
        obj_id: ObjectID,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base.is_clear_to_enter(obj_id)
    }

    fn get_enter_position(
        &self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
        airborne: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.get_enter_position(obj_id, goal_pos, airborne)
    }

    fn on_enter_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_enter_reached(obj_id)
    }

    fn get_dock_position(
        &self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.get_dock_position(obj_id, goal_pos)
    }

    fn on_dock_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_dock_reached(obj_id)
    }

    fn action(
        &mut self,
        obj_id: ObjectID,
        drone_id: Option<ObjectID>,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        let keep_docked = self.repair_unit(obj_id)?;
        if keep_docked {
            if let Some(drone_id) = drone_id {
                if let Some(drone) = resolve_dock_object(drone_id) {
                    let body = { drone.read().unwrap().get_body_module() };
                    if let Some(body) = body {
                        let mut body_guard = body.lock().expect("repair dock drone body poisoned");
                        let mut healing_info =
                            repair_healing_info(body_guard.get_max_health(), self.base.owner_id);
                        let _ = body_guard.attempt_healing(&mut healing_info);
                    }
                }
            }
        }
        Ok(keep_docked)
    }

    fn get_exit_position(
        &self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.get_exit_position(obj_id, goal_pos)
    }

    fn on_exit_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_exit_reached(obj_id)
    }

    fn is_allow_passthrough_type(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base.is_allow_passthrough_type()
    }

    fn is_rally_point_after_dock_type(
        &self,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        // C++ RepairDockUpdate overrides DockUpdate::isRallyPointAfterDockType() to TRUE.
        Ok(true)
    }

    fn set_dock_crippled(
        &mut self,
        crippled: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.set_dock_crippled(crippled)
    }
}

/// Supply center dock data
#[derive(Debug, Clone)]
pub struct SupplyCenterDockUpdateData {
    /// Base dock data
    pub base: DockUpdateModuleData,
    /// Temporary stealth grant frames
    pub grant_temporary_stealth_frames: UnsignedInt,
}

impl SupplyCenterDockUpdateData {
    pub fn new() -> Self {
        Self {
            base: DockUpdateModuleData::default(),
            grant_temporary_stealth_frames: 0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            DOCK_UPDATE_FIELDS,
            SUPPLY_CENTER_DOCK_UPDATE_FIELDS,
        )
    }
}

impl Default for SupplyCenterDockUpdateData {
    fn default() -> Self {
        Self::new()
    }
}

impl Snapshotable for SupplyCenterDockUpdateData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

crate::impl_legacy_module_data_via_base!(SupplyCenterDockUpdateData, base);

fn parse_grant_temporary_stealth(
    _ini: &mut INI,
    data: &mut SupplyCenterDockUpdateData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.grant_temporary_stealth_frames = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

const SUPPLY_CENTER_DOCK_UPDATE_FIELDS: &[FieldParse<SupplyCenterDockUpdateData>] = &[FieldParse {
    token: "GrantTemporaryStealth",
    parse: parse_grant_temporary_stealth,
}];

/// Supply center dock module
#[derive(Debug)]
pub struct SupplyCenterDockUpdate {
    /// Base dock
    base: DockUpdate,
    /// Supply configuration
    data: ModuleDataHandle,
}

impl SupplyCenterDockUpdate {
    pub fn new(
        data: SupplyCenterDockUpdateData,
        owner_id: ObjectID,
        owner_position: &Coord3D,
    ) -> Self {
        Self::from_shared(ModuleDataHandle::new(data), owner_id, owner_position)
    }

    pub fn from_shared(data: ModuleDataHandle, owner_id: ObjectID, owner_position: &Coord3D) -> Self {
        Self {
            base: DockUpdate::from_shared(data.clone(), owner_id, owner_position),
            data,
        }
    }
    /// GameLogic-owned control path used when the caller already holds the AI loan.
    /// The stored Common seam uses only the narrowed supply-truck capability.
    pub fn action_with_ai(
        &mut self,
        docker: &Arc<RwLock<Object>>,
        _drone_id: Option<ObjectID>,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        let mut absent = crate::modules::NoSupplyTruckDockControl;
        let mut control = ai
            .get_supply_truck_ai_interface_mut()
            .map(crate::modules::SupplyTruckAiDockControlAdapter::new);
        let control = match control.as_mut() {
            Some(control) => Some(control as &mut dyn crate::modules::SupplyTruckDockControl),
            None => Some(&mut absent as &mut dyn crate::modules::SupplyTruckDockControl),
        };
        self.perform_supply_delivery(docker, control)
    }

    fn perform_supply_delivery(
        &mut self,
        obj: &Arc<RwLock<Object>>,
        supply_truck: Option<&mut dyn crate::modules::SupplyTruckDockControl>,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        let legacy_ai = if supply_truck.is_none() {
            let Some(handle) = obj.read().unwrap().get_ai_update_interface() else {
                return Ok(false);
            };
            Some(handle)
        } else {
            None
        };

        let Some(owner_player) =
            crate::helpers::TheGameLogic::find_object_by_id(self.base.owner_id)
                .and_then(|owner| owner.read().ok()?.get_controlling_player())
        else {
            return Ok(false);
        };
        let supply_box_value = owner_player
            .read()
            .map(|player| player.get_supply_box_value())
            .unwrap_or(0);

        let unload = |truck: &mut dyn crate::modules::SupplyTruckDockControl| {
            let mut value: u32 = 0;
            while truck.lose_one_box() {
                value = value.saturating_add(supply_box_value);
            }
            value.saturating_add(truck.upgraded_supply_boost())
        };
        let value = if let Some(truck) = supply_truck {
            unload(truck)
        } else if let Some(handle) = legacy_ai {
            match handle.lock() {
                Ok(mut guard) => {
                    let Some(truck) = guard.get_supply_truck_ai_interface_mut() else {
                        return Ok(false);
                    };
                    let mut control = crate::modules::SupplyTruckAiDockControlAdapter::new(truck);
                    unload(&mut control)
                }
                // Preserve the standalone adapter's existing poisoned-lock result.
                Err(_) => 0,
            }
        } else {
            return Ok(false);
        };

        if value > 0 {
            if let Ok(mut player_guard) = owner_player.write() {
                let _ = player_guard.get_money_mut().deposit(value);
                player_guard.get_score_keeper_mut().add_money_earned(value);
            }

            let stealth_frames = {
                let data = self.data.read();
                ModuleData::as_any(&*data).downcast_ref::<SupplyCenterDockUpdateData>()
                    .expect("SupplyCenterDockUpdate requires SupplyCenterDockUpdateData")
                    .grant_temporary_stealth_frames
            };
            if stealth_frames > 0 {
                if let Some(owner) =
                    crate::helpers::TheGameLogic::find_object_by_id(self.base.owner_id)
                {
                    if let Ok(owner_guard) = owner.read() {
                        if owner_guard.test_status(ObjectStatusTypes::Stealthed) {
                            let (can_stealth, stealth) = {
                                let docker = obj.read().unwrap();
                                (
                                    docker.test_status(ObjectStatusTypes::CanStealth),
                                    docker.get_stealth(),
                                )
                            };
                            if let Some(stealth) = stealth {
                                if let Ok(mut stealth_guard) = stealth.lock() {
                                    // GPS / innate stealth wins unless the existing grant is temporary.
                                    if stealth_guard.is_temporary_grant() || !can_stealth {
                                        let _ = stealth_guard.receive_grant(
                                            true,
                                            stealth_frames,
                                            crate::helpers::TheGameLogic::get_frame(),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let mut display_money = true;
            if let Some(owner) = crate::helpers::TheGameLogic::find_object_by_id(self.base.owner_id)
            {
                if let Ok(owner_guard) = owner.read() {
                    if owner_guard.test_status(ObjectStatusTypes::Stealthed) {
                        if !owner_guard.is_locally_controlled()
                            && !owner_guard.test_status(ObjectStatusTypes::Detected)
                        {
                            display_money = false;
                        }
                    }
                }
            }

            if display_money {
                let mut pos = *obj.read().unwrap().get_position();
                pos.z = TheTerrainLogic::get()
                    .map(|terrain| terrain.get_ground_height(pos.x, pos.y, None))
                    .unwrap_or(pos.z);
                // C++ TheGameText / TheInGameUI of the docker's engine.
                let world = obj.read().ok().and_then(|guard| guard.owning_world_services());
                let template = TheGameText::fetch_from(world.as_ref(), "GUI:AddCash");
                let text = if template.contains("%d") {
                    template.replace("%d", &value.to_string())
                } else if template.contains("%i") {
                    template.replace("%i", &value.to_string())
                } else if template.is_empty() || template == "GUI:AddCash" {
                    format!("+${}", value)
                } else {
                    format!("{}{}", template, value)
                };
                let color = if let Some(owner) =
                    crate::helpers::TheGameLogic::find_object_by_id(self.base.owner_id)
                {
                    if let Ok(owner_guard) = owner.read() {
                        if let Some(player) = owner_guard.get_controlling_player() {
                            if let Ok(player_guard) = player.read() {
                                let base = player_guard.get_player_color();
                                Color::new(base.r, base.g, base.b, 230)
                            } else {
                                Color::white()
                            }
                        } else {
                            Color::white()
                        }
                    } else {
                        Color::white()
                    }
                } else {
                    Color::white()
                };

                TheInGameUI::add_floating_text_from(world.as_ref(), &text, &pos, color);
            }
        }

        Ok(false)
    }
}

// Similar delegate pattern for SupplyCenterDockUpdate...
impl BehaviorModuleInterface for SupplyCenterDockUpdate {
    fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.update()
    }

    fn get_module_name(&self) -> &str {
        "SupplyCenterDockUpdate"
    }

    fn get_interface_mask() -> u32 {
        0x00000004
    }

    fn get_dock_update_interface(&mut self) -> Option<&mut dyn DockUpdateInterface> {
        Some(self)
    }
}

impl BehaviorModule for SupplyCenterDockUpdate {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.init()
    }

    fn on_destroy(&mut self) {
        self.base.on_destroy()
    }
}

impl DockUpdateInterface for SupplyCenterDockUpdate {
    fn is_dock_open(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base.is_dock_open()
    }

    fn set_dock_open(&mut self, open: Bool) {
        self.base.set_dock_open(open);
    }

    fn is_clear_to_approach(
        &self,
        obj_id: ObjectID,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base.is_clear_to_approach(obj_id)
    }

    fn cancel_dock(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.cancel_dock(obj_id)
    }

    fn reserve_approach_position(
        &mut self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
        approach_pos: &mut i32,
        airborne: bool,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base
            .reserve_approach_position(obj_id, goal_pos, approach_pos, airborne)
    }

    fn advance_approach_position(
        &mut self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
        approach_pos: &mut i32,
        airborne: bool,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base
            .advance_approach_position(obj_id, goal_pos, approach_pos, airborne)
    }

    fn is_clear_to_advance(
        &self,
        obj_id: ObjectID,
        approach_position: i32,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base.is_clear_to_advance(obj_id, approach_position)
    }

    fn on_approach_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_approach_reached(obj_id)
    }

    fn is_clear_to_enter(
        &self,
        obj_id: ObjectID,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base.is_clear_to_enter(obj_id)
    }

    fn get_enter_position(
        &self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
        airborne: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.get_enter_position(obj_id, goal_pos, airborne)
    }

    fn on_enter_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_enter_reached(obj_id)
    }

    fn get_dock_position(
        &self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.get_dock_position(obj_id, goal_pos)
    }

    fn on_dock_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_dock_reached(obj_id)
    }

    fn action(
        &mut self,
        obj_id: ObjectID,
        _drone_id: Option<ObjectID>,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        let Some(obj) = resolve_dock_object(obj_id) else {
            return Ok(false);
        };
        self.perform_supply_delivery(&obj, None)
    }

    fn action_with_supply_truck_control(
        &mut self,
        obj_id: ObjectID,
        _drone_id: Option<ObjectID>,
        supply_truck: Option<&mut dyn crate::modules::SupplyTruckDockControl>,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        let Some(obj) = resolve_dock_object(obj_id) else {
            return Ok(false);
        };
        self.perform_supply_delivery(&obj, supply_truck)
    }

    fn get_exit_position(
        &self,
        obj_id: ObjectID,
        goal_pos: &mut Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.get_exit_position(obj_id, goal_pos)
    }

    fn on_exit_reached(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_exit_reached(obj_id)
    }

    fn is_allow_passthrough_type(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base.is_allow_passthrough_type()
    }

    fn is_rally_point_after_dock_type(
        &self,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        self.base.is_rally_point_after_dock_type()
    }

    fn set_dock_crippled(
        &mut self,
        crippled: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.set_dock_crippled(crippled)
    }
}

/// Glue that exposes RepairDockUpdate through the common Module trait.
pub struct RepairDockUpdateModule {
    behavior: RepairDockUpdate,
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
}

impl RepairDockUpdateModule {
    pub fn new(
        mut behavior: RepairDockUpdate,
        module_name: &AsciiString,
        module_data: ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        behavior.data = module_data.clone();
        behavior.base.data = module_data.clone();
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior(&self) -> &RepairDockUpdate {
        &self.behavior
    }

    pub fn behavior_mut(&mut self) -> &mut RepairDockUpdate {
        &mut self.behavior
    }
}

impl Snapshotable for RepairDockUpdateModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|err| format!("RepairDockUpdateModule::xfer version failed: {err}"))?;
        self.behavior.base.xfer(xfer)?;
        let cache = &mut self.behavior.repair_cache;
        let mut last_repair = cache.last_repair.map_or(INVALID_ID, |id| id.0);
        xfer.xfer_object_id(&mut last_repair)
            .map_err(|err| format!("RepairDockUpdateModule::xfer last_repair failed: {err}"))?;
        cache.last_repair = (last_repair != INVALID_ID).then_some(ObjectId(last_repair));
        xfer.xfer_real(&mut cache.health_per_frame)
            .map_err(|err| {
                format!("RepairDockUpdateModule::xfer health_to_add_per_frame failed: {err}")
            })
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.behavior.base.load_post_process()
    }
}

impl Module for RepairDockUpdateModule {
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
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }

    fn get_dock_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::DockUpdateInterface> {
        Some(self.behavior_mut())
    }
}

/// Glue that exposes SupplyCenterDockUpdate through the common Module trait.
pub struct SupplyCenterDockUpdateModule {
    behavior: SupplyCenterDockUpdate,
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
}

impl SupplyCenterDockUpdateModule {
    pub fn new(
        mut behavior: SupplyCenterDockUpdate,
        module_name: &AsciiString,
        module_data: ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        behavior.data = module_data.clone();
        behavior.base.data = module_data.clone();
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior(&self) -> &SupplyCenterDockUpdate {
        &self.behavior
    }

    pub fn behavior_mut(&mut self) -> &mut SupplyCenterDockUpdate {
        &mut self.behavior
    }
}

impl Snapshotable for SupplyCenterDockUpdateModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|err| format!("SupplyCenterDockUpdateModule::xfer version failed: {err}"))?;
        self.behavior.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.behavior.base.load_post_process()
    }
}

impl Module for SupplyCenterDockUpdateModule {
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
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }

    fn get_dock_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::DockUpdateInterface> {
        Some(self.behavior_mut())
    }
}

#[cfg(test)]
#[path = "dock_update/repair_tests.rs"]
mod tests;

#[cfg(test)]
mod approach_tests {
    use super::*;
    use game_engine::common::system::{xfer_load::XferLoad, xfer_save::XferSave};
    use std::io::Cursor;

    #[test]
    fn core_dock_sizes_fixed_and_dynamic_queues() {
        for (configured, capacity) in [(3, 3), (DYNAMIC_APPROACH_VECTOR_FLAG, 10)] {
            let data = DockUpdateModuleData {
                number_approach_positions_data: configured,
                ..Default::default()
            };
            let dock = DockUpdate::new(data, 1, &Coord3D::ZERO);
            assert_eq!(dock.approach.owners, vec![None; capacity]);
            assert!(dock.is_clear_to_approach(123).unwrap());
            assert!(dock.is_allow_passthrough_type().unwrap());
            assert!(!dock.is_rally_point_after_dock_type().unwrap());
            assert!(dock.is_dock_open().unwrap());
        }
    }

    #[test]
    fn core_dock_grants_entry_to_first_arrival_when_uncrippled() {
        let data = DockUpdateModuleData {
            number_approach_positions_data: 2,
            ..Default::default()
        };
        let mut dock = DockUpdate::new(data, 1, &Coord3D::ZERO);
        dock.approach.owners = vec![Some(ObjectId(10)), Some(ObjectId(11))];
        dock.approach.reached = vec![true, true];

        dock.set_dock_crippled(true).unwrap();
        dock.update().unwrap();
        assert_eq!(dock.active_docker_id(), INVALID_ID);
        assert!(!dock.is_clear_to_enter(10).unwrap());

        dock.set_dock_crippled(false).unwrap();
        dock.update().unwrap();
        assert_eq!(dock.active_docker_id(), 10);
        assert!(dock.is_clear_to_enter(10).unwrap());
        assert!(!dock.is_clear_to_enter(11).unwrap());
    }

    #[test]
    fn core_dock_releases_slots_after_actor_leaves_registry() {
        let data = DockUpdateModuleData {
            number_approach_positions_data: 3,
            ..Default::default()
        };
        let docker = u32::MAX - 1;
        let other = ObjectId(11);
        let mut dock = DockUpdate::new(data, 1, &Coord3D::ZERO);
        dock.approach.owners = vec![Some(ObjectId(docker)), Some(other), Some(ObjectId(docker))];
        dock.approach.reached = vec![true, true, true];
        dock.active_docker = docker;
        dock.docker_inside = true;
        assert!(resolve_dock_object(docker).is_none());

        dock.cancel_dock(docker).unwrap();
        assert_eq!(dock.approach.owners, [None, Some(other), None]);
        assert_eq!(dock.approach.reached, [false, true, false]);
        assert_eq!(dock.active_docker_id(), INVALID_ID);
        assert!(!dock.docker_inside());

        dock.update().unwrap();
        assert_eq!(dock.active_docker_id(), other.0);
    }

    #[test]
    fn core_dock_retries_loading_positions_when_drawable_is_missing() {
        let mut dock = DockUpdate::new(DockUpdateModuleData::default(), u32::MAX, &Coord3D::ZERO);
        let mut goal = Coord3D::ZERO;
        dock.get_enter_position(INVALID_ID, &mut goal, false)
            .unwrap();
        dock.load_dock_positions();
        assert!(!dock.positions_loaded);
    }

    #[test]
    fn core_dock_wire_round_trip_retains_original_slot_vectors() {
        let data = DockUpdateModuleData {
            number_approach_positions_data: 2,
            ..Default::default()
        };
        let mut source = DockUpdate::new(data, 51, &Coord3D::ZERO);
        source.next_call_frame_and_phase = 403;
        source.positions_loaded = true;
        source.approach.waiting_bones[1] = Coord3D::new(1.25, -2.0, 3.5);
        source.approach.owners[1] = Some(ObjectId(42));
        source.approach.reached[1] = true;
        source.active_docker = 42;
        source.docker_inside = true;

        let mut bytes = Vec::new();
        source
            .xfer(&mut XferSave::new(Cursor::new(&mut bytes), 1))
            .unwrap();

        // DockUpdate.cpp:532–603 writes distinct coordinate, owner and reached vectors.
        let mut expected = vec![1; 5];
        expected.extend(403u32.to_le_bytes());
        expected.extend([0; 36]);
        expected.extend([2, 0, 0, 0, 1]);
        expected.extend(2i32.to_le_bytes());
        for coordinate in [0.0f32, 0.0, 0.0, 1.25, -2.0, 3.5] {
            expected.extend(coordinate.to_le_bytes());
        }
        let owner_count_offset = expected.len();
        expected.extend([2, 0, 0, 0, 0, 0, 0, 0, 42, 0, 0, 0]);
        expected.extend([2, 0, 0, 0, 0, 1]);
        expected.extend([42, 0, 0, 0, 1, 0, 1]);
        assert_eq!(bytes, expected);

        let mut receiving = DockUpdate::new(DockUpdateModuleData::default(), 51, &Coord3D::ZERO);
        receiving
            .xfer(&mut XferLoad::new(Cursor::new(&bytes), 1))
            .unwrap();
        assert_eq!(receiving.approach.number_approach_positions, 2);
        assert_eq!(
            receiving.approach.waiting_bones[1],
            Coord3D::new(1.25, -2.0, 3.5)
        );
        assert_eq!(receiving.approach.owners, [None, Some(ObjectId(42))]);
        assert_eq!(receiving.approach.reached, [false, true]);
        assert_eq!(receiving.active_docker_id(), 42);
        assert!(receiving.docker_inside());
        assert!(!receiving.dock_crippled);
        assert!(receiving.dock_open);

        bytes[owner_count_offset..owner_count_offset + 4].copy_from_slice(&1i32.to_le_bytes());
        assert!(
            receiving
                .xfer(&mut XferLoad::new(Cursor::new(&bytes), 1))
                .unwrap_err()
                .contains("approach position and owner counts differ")
        );
        assert_eq!(receiving.approach.owners, [None, Some(ObjectId(42))]);
        assert_eq!(receiving.approach.reached, [false, true]);
    }
}

#[cfg(test)]
mod inherited_parser_tests {
    use super::*;
    #[test]
    fn repair_and_supply_docks_share_original_base_table_with_their_own_leaf_data() {
        let mut ini = INI::new();
        let mut repair = RepairDockUpdateData::default();
        ini.with_inline_source(
            "TimeForFullHeal = 1500ms\nNumberApproachPositions = 4\nAllowsPassthrough = No\nEnd\n",
            |ini| repair.parse_from_ini(ini),
        )
        .unwrap();
        assert_eq!(repair.frames_for_full_heal, 45.0);
        assert_eq!(repair.base.number_approach_positions_data, 4);
        assert!(!repair.base.is_allow_passthrough);
        let mut supply = SupplyCenterDockUpdateData::default();
        ini.with_inline_source("AllowsPassthrough = No\nGrantTemporaryStealth = 2s\nNumberApproachPositions = 6\nEnd\n", |ini| supply.parse_from_ini(ini)).unwrap();
        assert_eq!(supply.grant_temporary_stealth_frames, 60);
        assert_eq!(supply.base.number_approach_positions_data, 6);
        assert!(!supply.base.is_allow_passthrough);
        assert!(
            ini.with_inline_source(
                "GrantTemporaryStealth = 1s\nUnknownDockField = 3\nEnd\n",
                |ini| supply.parse_from_ini(ini)
            )
            .is_err()
        );
    }
}
