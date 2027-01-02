// Imports, DestroyReason, AIAttitudeType, and re-exports
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

use crate::ai::CommandSourceType;
use crate::common::*;
use crate::object::behavior::behavior_module::ParkingPlaceBehaviorInterface;

use crate::object::SpecialPowerTemplate;
use crate::player::PlayerIndex;
use std::any::Any;
pub(crate) use crate::object::body::body_module::BodyModuleInterface;
use crate::object::Object;
use std::fmt;
use std::sync::{Arc, Mutex, RwLock};

/// AI Attitude types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AIAttitudeType {
    Normal,
    Aggressive,
    Defensive,
    Passive,
    Sleep,
}

// Forward declarations for convenience
pub use crate::player::Player;
