//! GhostObject - lightweight object proxy for partition/visibility tracking.
//!
//! This mirrors the original C++ GhostObject/GhostObjectManager implementation.

use crate::common::{Bool, INVALID_ID, Int, ObjectID};
use std::sync::{Arc, RwLock};
