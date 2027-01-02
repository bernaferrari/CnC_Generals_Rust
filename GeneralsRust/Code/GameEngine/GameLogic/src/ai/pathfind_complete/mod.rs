//! Classic GameLogic adapters for the shared simulation grid and path queue.

pub(crate) use generals_sim::pathfinding::AStarPathfinder;
pub(crate) use generals_sim::pathfinding::GridCoord;
pub(crate) use generals_sim::pathfinding::PathfindCellType;
pub(crate) use generals_sim::pathfinding::PathfindLayerEnum;

use crate::common::{Coord3D, ICoord2D, ObjectID};

mod system;
mod terrain;
mod types;

pub(crate) use system::PathfindingSystem;
