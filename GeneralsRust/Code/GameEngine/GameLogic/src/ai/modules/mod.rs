//! AI Update Modules - Specialized AI behaviors for different unit types
//!
//! This module contains specialized AI update modules that control the behavior
//! of different types of units and structures. Each module implements specific
//! logic for its unit type, including:
//!
//! - DozerAI: Construction vehicle behavior (building, repairing)
//! - SupplyTruckAI: Resource collection and delivery
//! - WorkerAI: Chinese worker unit behavior
//! - TransportAI: Troop transport and evacuation
//! - ChinookAI: Supply chinook behavior
//! - JetAI: Fighter jet and aircraft behavior
//! - TurretAI: Base defense turret targeting
//! - WanderAI: Idle unit exploration
//! - DeployStyleAI: Unit deployment mechanics
//!
//! Author: Converted from C++ original


// Re-export commonly used types

use crate::ai::AiError;
use crate::common::{Coord3D, ObjectID, Real, SECONDS_PER_LOGICFRAME_REAL};

