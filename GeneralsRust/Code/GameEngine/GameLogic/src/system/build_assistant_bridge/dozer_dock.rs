//! The C++ Build dock search, using only the scaffold's receiving match.
use generals_sim::pathfinding::{PathfindCellType, PathfindLayerEnum};
use crate::common::{Coord3D, ObjectID};
use generals_sim::pathfinding::find_position_around_candidates;
use crate::object::Object;
use crate::object::collide::collision_geometry::{
    CollideInfo, GeometryInfo, collide_test_dispatch,
};
use crate::object::collide::partition_distance::{DistanceCalculationType, distance_from_position};
use crate::object::update::ai_update::dozer_ai_update::DozerAIUpdate;
use crate::system::engine_stores::EngineStores;
use game_engine::common::common_services::{LogicRandom, ReceivingLogicRandom};
use std::sync::{Arc, RwLock};

