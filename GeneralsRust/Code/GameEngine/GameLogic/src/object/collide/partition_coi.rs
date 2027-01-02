//! C++ `PartitionData` COI stamping (`doSmallFill` / `doCircleFill` / `doRectFill`).
//!
//! `PartitionData::updateCellsTouched` (`PartitionManager.cpp:1997`) puts an object
//! into every overlapping partition cell, not just the cell that contains its center.

use generals_game_domain::math::PortableMath as _;
use super::partition_manager::{CellCoord, PARTITION_CELL_SIZE};

