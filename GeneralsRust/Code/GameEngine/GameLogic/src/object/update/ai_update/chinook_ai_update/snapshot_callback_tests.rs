//! Bounded Chinook-to-SupplyTruck snapshot delegation. Full AI CRC and
//! post-load locomotor/pathfinder reconstruction remain separate contracts.

use super::{ChinookAIUpdate, ChinookFlightStatus};
use crate::common::Coord3D;
use crate::modules::SupplyTruckAIInterface;
use crate::supply_system::SupplyTruckState;
use std::io::Cursor;



