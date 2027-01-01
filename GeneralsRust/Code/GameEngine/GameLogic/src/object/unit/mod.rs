//! Unit class - gutted stub preserving external signatures and `registry.rs`.
//!
//! All heavyweight unit AI runtime and test files were removed under the
//! zero-conflict gutting pass while keeping `registry.rs` intact.

#![allow(unused_imports, unused_variables)]

use crate::ai::CommandSourceType;
use crate::common::{
    Coord2D, Coord3D, ICoord2D, INVALID_ID, LocomotorSetType, ObjectID, PathfindLayerEnum, Real,
    ThingTemplate, TurretType, UnsignedInt,
};
use crate::modules::ai_state_runtime::AiStateRuntime;
use crate::modules::{AIUpdateInterface, SupplyTruckAIInterface};
use crate::object::Object;
use crate::object::update::ai_update_interface::AIUpdateModuleData;
use crate::object::update::{
    AssaultTransportAIUpdate, ChinookAIUpdate, DeliverPayloadAIUpdate, DeployStyleAIUpdate,
    DozerAIUpdate, HackInternetAIUpdate, JetAIUpdate, RailedTransportAIUpdate, TransportAIUpdate,
    WanderAIUpdate,
};
use crate::path::Waypoint;
use crate::supply_system::{SupplyTruckAIUpdate, WorkerAIUpdate};
use std::marker::PhantomData;
use std::sync::{Arc, Mutex, RwLock};

mod imports {
    pub(super) use crate::common::{INVALID_ID, ObjectID};
    pub(super) use std::sync::RwLock as StdRwLock;
    pub(super) use std::sync::{Arc, RwLock, Weak};
}

mod identity {
    use super::*;

    pub struct Unit {
        base_object: Arc<RwLock<Object>>,
        object_id: ObjectID,
    }

    impl Unit {
        pub fn new(
            base_object: Arc<RwLock<Object>>,
            _thing_template: &dyn ThingTemplate,
        ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
            let object_id = base_object.read().map(|g| g.get_id()).unwrap_or(INVALID_ID);
            Ok(Self {
                base_object,
                object_id,
            })
        }

        pub fn unload_all(&mut self) -> Vec<ObjectID> {
            Vec::new()
        }

        pub fn occupant_count(&self) -> usize {
            0
        }

        pub fn base_object(&self) -> Option<Arc<RwLock<Object>>> {
            Some(Arc::clone(&self.base_object))
        }

        pub fn object_id(&self) -> ObjectID {
            self.object_id
        }

        pub fn get_id(&self) -> ObjectID {
            self.object_id
        }

        pub fn get_orientation(&self) -> Real {
            0.0
        }

        pub fn set_orientation(&mut self, _angle: Real) -> Result<(), String> {
            Ok(())
        }

        pub fn get_unit_direction_vector_2d(&self) -> (f32, f32) {
            (1.0, 0.0)
        }

        pub fn get_ai_update_interface(&self) -> Option<Arc<Mutex<dyn AIUpdateInterface>>> {
            None
        }
    }

}

mod registry;

mod types {
    use super::*;

    /// Formation positions for group movement
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum FormationType {
        None,
        Line,
        Column,
        Wedge,
        Box,
        Scattered,
    }

}

/// Specialized runtimes selected from one Object's authored modules.
pub(crate) struct UnitAiComponents {}

/// Stubbed AI update interface for gutted `object/unit/`.
#[derive(Debug)]
pub struct UnitAIUpdate;

impl UnitAIUpdate {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        _unit_id: ObjectID,
        _supply_truck_ai: Option<SupplyTruckAIUpdate>,
        _chinook_ai: Option<ChinookAIUpdate>,
        _jet_ai: Option<JetAIUpdate>,
        _worker_ai: Option<WorkerAIUpdate>,
        _dozer_ai: Option<DozerAIUpdate>,
        _railed_transport_ai: Option<RailedTransportAIUpdate>,
        _hack_internet_ai: Option<HackInternetAIUpdate>,
        _assault_transport_ai: Option<AssaultTransportAIUpdate>,
        _deliver_payload_ai: Option<DeliverPayloadAIUpdate>,
        _transport_ai: Option<TransportAIUpdate>,
        _deploy_style_ai: Option<DeployStyleAIUpdate>,
        _wander_ai: Option<WanderAIUpdate>,
    ) -> Self {
        Self
    }

    pub(crate) fn new_for_object(
        _unit_id: ObjectID,
        _owner: &Arc<RwLock<Object>>,
        _components: UnitAiComponents,
    ) -> Self {
        Self
    }

    pub(crate) fn apply_factory_ai_update_module_data(&mut self, _data: &AIUpdateModuleData) {}

    pub(crate) fn apply_factory_ai_update_module_data_with_locomotors(
        &mut self,
        _data: &AIUpdateModuleData,
        _lookup: &mut crate::locomotor::LocomotorTemplateLookup<'_>,
    ) -> Result<(), String> {
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn validate_enter_completion_for_test(
        &self,
        _world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(false)
    }

    #[cfg(test)]
    pub(crate) fn set_queue_deadline_for_test(&mut self, _deadline: u32) {}

    #[cfg(test)]
    pub(crate) fn queue_deadline_for_test(&self) -> u32 {
        0
    }

    #[cfg(test)]
    pub(crate) fn update_with_scheduled_motive_for_test(
        &mut self,
        _schedule: &mut dyn game_engine::common::thing::update_module::UpdateScheduleContext,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn install_native_path_for_test(&mut self, _points: &[Coord3D]) {}

    #[cfg(test)]
    pub(crate) fn native_waypoint_observation_for_test(&self) -> NativeWaypointObservation {
        NativeWaypointObservation {
            queue_for_path_frame: 0,
            path_points: Vec::new(),
            pathfind_goal_cell: ICoord2D::new(-1, -1),
            pathfind_cur_cell: ICoord2D::new(-1, -1),
            locomotor_goal_type: 0,
            locomotor_goal_data: Coord3D::new(0.0, 0.0, 0.0),
            movement_complete: false,
            temporary_state: None,
            requested_destination: Coord3D::new(0.0, 0.0, 0.0),
            waiting_for_path: false,
            has_path: false,
            do_final_position: false,
            current_waypoint: None,
            completed_waypoint: None,
            parent_goal: None,
        }
    }
}

impl AIUpdateInterface for UnitAIUpdate {
    #[cfg(test)]
    fn unit_ai_for_test(&mut self) -> Option<&mut UnitAIUpdate> {
        Some(self)
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn is_moving(&self) -> bool {
        false
    }

    fn is_idle(&self) -> bool {
        true
    }

    fn set_movement_target(&mut self, _target: &Coord3D) -> Result<(), String> {
        Ok(())
    }
}

/// Stubbed synchronous loan of an AI runtime to its executing state.
pub(crate) struct UnitAiStateLoan<'runtime, 'world>(
    PhantomData<(&'runtime mut (), &'world mut ())>,
);

impl UnitAiStateLoan<'_, '_> {}

impl AiStateRuntime for UnitAiStateLoan<'_, '_> {
    fn set_final_position(&mut self, _position: &Coord3D) {}

    fn set_movement_target(&mut self, _target: &Coord3D) -> Result<(), String> {
        Ok(())
    }

    fn with_cur_locomotor(&self, _f: &mut dyn FnMut(&crate::locomotor::Locomotor)) {}

    fn with_cur_locomotor_mut(&mut self, _f: &mut dyn FnMut(&mut crate::locomotor::Locomotor)) {}

    fn get_path(&self) -> Option<()> {
        None
    }

    fn get_path_last_node(&self) -> Option<Coord3D> {
        None
    }

    fn installed_path_last_layer(&self) -> Option<u8> {
        None
    }

    fn get_retry_path(&self) -> bool {
        false
    }

    fn get_locomotor_distance_to_goal(&mut self, _fallback_goal: Option<Coord3D>) -> Real {
        0.0
    }

    fn get_last_command_source(&self) -> CommandSourceType {
        CommandSourceType::FromAi
    }

    fn set_locomotor_goal_none(&mut self) {}

    fn remove_pathfinder_goal(&mut self) {}

    fn set_locomotor_goal_position_on_path(&mut self) {}

    fn friend_ending_move(&mut self) {}

    fn friend_starting_move(&mut self) {}

    fn is_allowed_to_adjust_destination(&self) -> bool {
        false
    }

    fn set_desired_speed(&mut self, _speed: Real) {}

    fn is_weapon_slot_on_turret_and_aiming_at_target(
        &self,
        _slot: crate::weapon::WeaponSlotType,
        _target: ObjectID,
    ) -> bool {
        false
    }

    fn is_blocked_and_stuck(&self) -> bool {
        false
    }

    fn get_num_frames_blocked(&self) -> u32 {
        0
    }

    fn request_path(&mut self, _destination: &Coord3D, _is_final_goal: bool) -> Result<(), String> {
        Ok(())
    }

    fn can_compute_quick_path(&self) -> bool {
        false
    }

    fn set_path_extra_distance(
        &mut self,
        _distance: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn is_waiting_for_path(&self) -> bool {
        false
    }

    fn is_doing_ground_movement(&self) -> bool {
        false
    }

    fn update_goal_position(
        &mut self,
        _goal: &Coord3D,
        _layer: PathfindLayerEnum,
    ) -> Result<(), String> {
        Ok(())
    }

    fn adjust_destination(&mut self, _goal: &mut Coord3D) -> bool {
        false
    }

    fn snap_closest_goal_position(&mut self, _owner: &Object, _goal: &mut Coord3D) -> bool {
        false
    }
}

pub fn leftover_should_force_direct_path_for_off_map_start(
    _start: &Coord3D,
    _destination: &Coord3D,
) -> bool {
    false
}

pub fn leftover_should_use_direct_path_for_line_passable_non_final_goal(
    _is_final_goal: bool,
    _start: &Coord3D,
    _destination: &Coord3D,
    _surfaces: u32,
    _ignore_obstacle_id: Option<ObjectID>,
) -> bool {
    false
}

pub use identity::Unit;
pub use registry::{UnitRegistry, new_unit_registry};
pub use types::FormationType;

#[cfg(test)]
#[derive(Debug)]
pub(crate) struct NativeWaypointObservation {
    pub(crate) queue_for_path_frame: u32,
    pub(crate) path_points: Vec<Coord3D>,
    pub(crate) pathfind_goal_cell: ICoord2D,
    pub(crate) pathfind_cur_cell: ICoord2D,
    pub(crate) locomotor_goal_type: u32,
    pub(crate) locomotor_goal_data: Coord3D,
    pub(crate) movement_complete: bool,
    pub(crate) temporary_state: Option<u32>,
    pub(crate) requested_destination: Coord3D,
    pub(crate) waiting_for_path: bool,
    pub(crate) has_path: bool,
    pub(crate) do_final_position: bool,
    pub(crate) current_waypoint: Option<crate::waypoint::WaypointId>,
    pub(crate) completed_waypoint: Option<crate::waypoint::WaypointId>,
    pub(crate) parent_goal: Option<Coord3D>,
}
