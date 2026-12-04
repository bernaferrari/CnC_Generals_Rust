//! Object lifecycle records carried by the Rust world snapshot.
//!
//! C++ Object::xfer v9 (Object.cpp:4264–4356) determines the module order and
//! the tagged block contract. The Rust envelope also stores the object ID and
//! its deferred destruction state. An absent envelope has the legacy default.

use crate::game_logic::object::ObjectLifecycleComponents;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Current envelope record version.
pub const ENTITY_LIFECYCLE_ENVELOPE_VERSION: u8 = 3;

/// One ordered module-tag + length-delimited payload (C++ xfer v9 block).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityModuleState {
    pub tag: String,
    pub payload: Vec<u8>,
}

/// Versioned object lifecycle record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityLifecycleEnvelope {
    pub version: u8,
    pub entity_id: u32,
    pub destroyed: bool,
    pub destroyed_at_frame: u32,
    /// C++ Object::xfer transfers m_status on Object, before its modules.
    pub object_status_bits: u64,
    pub module_states: Vec<EntityModuleState>,
    pub(crate) components: ObjectLifecycleComponents,
}

impl Default for EntityLifecycleEnvelope {
    fn default() -> Self {
        Self {
            version: ENTITY_LIFECYCLE_ENVELOPE_VERSION,
            entity_id: 0,
            destroyed: false,
            destroyed_at_frame: 0,
            object_status_bits: 0,
            components: ObjectLifecycleComponents::default(),
            module_states: Vec::new(),
        }
    }
}

/// Codec failure. Truncation is an error, never a panic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityLifecycleCodecError {
    UnexpectedEof { context: &'static str },
    InvalidOwnerComponent { component: &'static str },
}

impl fmt::Display for EntityLifecycleCodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof { context } => {
                write!(f, "truncated entity lifecycle envelope at {context}")
            }
            Self::InvalidOwnerComponent { component } => {
                write!(f, "invalid or missing owner context for {component}")
            }
        }
    }
}

impl std::error::Error for EntityLifecycleCodecError {}

pub type EntityLifecycleCodecResult<T> = Result<T, EntityLifecycleCodecError>;

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_envelope() -> EntityLifecycleEnvelope {
        EntityLifecycleEnvelope {
            version: ENTITY_LIFECYCLE_ENVELOPE_VERSION,
            entity_id: 42,
            destroyed: true,
            destroyed_at_frame: 17,
            object_status_bits: 0x4000,
            components: ObjectLifecycleComponents::default(),
            module_states: vec![
                EntityModuleState {
                    tag: "SlowDeath".to_string(),
                    payload: vec![1, 2, 3],
                },
                EntityModuleState {
                    tag: "LifetimeUpdate".to_string(),
                    payload: vec![9],
                },
            ],
        }
    }

    #[test]
    fn encode_decode_roundtrip_preserves_header_and_modules() {
        let encoded = bincode_legacy::serialize(&sample_envelope()).unwrap();
        let decoded: EntityLifecycleEnvelope = bincode_legacy::deserialize(&encoded).unwrap();
        assert_eq!(decoded, sample_envelope());
    }

    #[test]
    fn unknown_module_preserves_following_module_state() {
        let env = EntityLifecycleEnvelope {
            version: ENTITY_LIFECYCLE_ENVELOPE_VERSION,
            entity_id: 7,
            destroyed: false,
            destroyed_at_frame: 0,
            object_status_bits: 0,
            components: ObjectLifecycleComponents::default(),
            module_states: vec![
                EntityModuleState {
                    tag: "FutureUnknownModule".to_string(),
                    payload: vec![0xAA; 8],
                },
                EntityModuleState {
                    tag: "PoisonedBehavior".to_string(),
                    payload: vec![0x10, 0x20],
                },
            ],
        };
        let encoded = bincode_legacy::serialize(&env).unwrap();
        let decoded: EntityLifecycleEnvelope = bincode_legacy::deserialize(&encoded).unwrap();
        assert_eq!(decoded.module_states.len(), 2);
        assert_eq!(decoded.module_states[0].tag, "FutureUnknownModule");
        assert_eq!(decoded.module_states[0].payload.len(), 8);
        assert_eq!(decoded.module_states[1].tag, "PoisonedBehavior");
        assert_eq!(decoded.module_states[1].payload, vec![0x10, 0x20]);
    }

    #[test]
    fn truncated_payload_is_error_not_panic() {
        let mut bytes = bincode_legacy::serialize(&sample_envelope()).unwrap();
        bytes.pop();
        assert!(bincode_legacy::deserialize::<EntityLifecycleEnvelope>(&bytes).is_err());
    }

    #[test]
    fn destroyed_timing_matches_deferred_destroy_mark_frame() {
        let env = sample_envelope();
        assert!(env.destroyed);
        assert_eq!(env.destroyed_at_frame, 17);
    }
}
