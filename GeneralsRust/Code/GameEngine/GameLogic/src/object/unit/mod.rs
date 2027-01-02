//! Unit class - gutted stub preserving external signatures and `registry.rs`.
//!
//! All heavyweight unit AI runtime and test files were removed under the
//! zero-conflict gutting pass while keeping `registry.rs` intact.


use crate::common::ObjectID;
use crate::object::Object;
use std::sync::{Arc, RwLock};

mod imports {
    
    
    
}

mod identity {
    use super::*;

    pub(crate) struct Unit {
        base_object: Arc<RwLock<Object>>,
        object_id: ObjectID,
    }

    impl Unit {
    }
}


mod types {
    
}

pub(crate) use identity::Unit;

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
