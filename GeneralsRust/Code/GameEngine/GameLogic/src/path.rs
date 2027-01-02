//! Pathfinding cells, layers, terrain metadata and coordinate helpers.
//!
//! The current AI Pathfinder is `crate::ai::Pathfinder`. Canonical UnitAI path
//! snapshots use the owned `crate::ai::pathfind::Path`.




pub(crate) use generals_sim::pathfinding::PATHFIND_CELL_SIZE_F;
pub(crate) use generals_sim::pathfinding::PathfindLayerEnum;

/// Path identifier
pub(crate) type PathId = u32;

// Helper functions using types from sub-modules

// Additional types referenced in other modules

