//! Object lifecycle records carried by the Rust world snapshot.
//!
//! C++ Object::xfer restores each authored module after the Object header.
//! The Rust world schema stores the same continuations as typed fields.

use crate::game_logic::object::{ObjectBehaviorRecords, ObjectLifecycleComponents};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Required per-Object state. Identity and destruction status belong to
/// the enclosing Object record.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObjectLifecycleSnapshot {
    pub object_status_bits: u64,
    pub(crate) body_kind: Option<crate::game_logic::thing::BodyKind>,
    pub(crate) geometry_shape: Option<generals_sim::object::GeometryShape>,
    /// A missing layer uses the Object constructor's ground layer.
    pub current_layer: Option<u8>,
    /// C++ TransportContain::m_frameExitNotBusy, zero until an exit is busy.
    pub(crate) frame_exit_not_busy: u32,
    pub(crate) behaviors: Box<ObjectBehaviorRecords>,
    pub(crate) components: ObjectLifecycleComponents,
}

/// A lifecycle continuation failed owner or state validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectLifecycleError {
    InvalidOwnerComponent { component: &'static str },
}

impl fmt::Display for ObjectLifecycleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOwnerComponent { component } => {
                write!(f, "invalid or missing owner context for {component}")
            }
        }
    }
}

impl std::error::Error for ObjectLifecycleError {}
