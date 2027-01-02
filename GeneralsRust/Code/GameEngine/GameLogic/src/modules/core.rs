// Imports, DestroyReason, AIAttitudeType, and re-exports
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

use crate::ai::CommandSourceType;
use crate::common::*;

use crate::object::SpecialPowerTemplate;
use crate::player::PlayerIndex;
use std::any::Any;
pub(crate) use crate::object::body::body_module::BodyModuleInterface;
use std::fmt;
use std::sync::{Arc, Mutex, RwLock};

// Forward declarations for convenience
pub use crate::player::Player;
