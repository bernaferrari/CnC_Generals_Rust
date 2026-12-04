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
    pub(crate) behaviors: Box<ObjectBehaviorRecords>,
    pub(crate) components: ObjectLifecycleComponents,
}

/// A detached transfer identifies the receiving Object explicitly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityLifecycleEnvelope {
    pub entity_id: u32,
    pub destroyed: bool,
    /// C++ Object::xfer transfers m_status on Object, before its modules.
    pub object_status_bits: u64,
    pub(crate) behaviors: Box<ObjectBehaviorRecords>,
    pub(crate) components: ObjectLifecycleComponents,
}

impl Default for EntityLifecycleEnvelope {
    fn default() -> Self {
        Self {
            entity_id: 0,
            destroyed: false,
            object_status_bits: 0,
            components: ObjectLifecycleComponents::default(),
            behaviors: Box::default(),
        }
    }
}

/// A lifecycle continuation failed owner or state validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityLifecycleCodecError {
    InvalidOwnerComponent { component: &'static str },
}

impl fmt::Display for EntityLifecycleCodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOwnerComponent { component } => {
                write!(f, "invalid or missing owner context for {component}")
            }
        }
    }
}

impl std::error::Error for EntityLifecycleCodecError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_envelope() -> EntityLifecycleEnvelope {
        let mut envelope = EntityLifecycleEnvelope {
            entity_id: 42,
            destroyed: true,
            object_status_bits: 0x4000,
            ..Default::default()
        };
        envelope.behaviors.lifetime_update = Some(generals_sim::object::lifetime::LifetimeTimer {
            active: true,
            expire_at_frame: 111,
        });
        envelope
    }

    #[test]
    fn encode_decode_roundtrip_preserves_header_and_behavior() {
        let encoded = bincode_legacy::serialize(&sample_envelope()).unwrap();
        let decoded: EntityLifecycleEnvelope = bincode_legacy::deserialize(&encoded).unwrap();
        assert_eq!(decoded.entity_id, 42);
        assert_eq!(decoded.object_status_bits, 0x4000);
        assert!(decoded.destroyed);
        let timer = decoded.behaviors.lifetime_update.unwrap();
        assert!(timer.active);
        assert_eq!(timer.expire_at_frame, 111);
    }

    #[test]
    fn truncated_payload_is_error_not_panic() {
        let mut bytes = bincode_legacy::serialize(&sample_envelope()).unwrap();
        bytes.pop();
        assert!(bincode_legacy::deserialize::<EntityLifecycleEnvelope>(&bytes).is_err());
    }
}
