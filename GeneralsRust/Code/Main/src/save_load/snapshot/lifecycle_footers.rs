//! Typed lifecycle footer fields promoted out of the positional byte tail.
//!
//! Schema 62 begins the footer migration with the AI queue continuation. The
//! typed value keeps the owner capsule versions and payload bytes, while the
//! AIQF tag, trailer length, and position in `lifecycle_tail` cease to be wire
//! state. The embedded AITQ tag is redundant in typed storage too: `aitq` is
//! the record body (`u32 AITQ version + u32 payload length + payload`).

use super::lifecycle_records::LifecycleRecordSnapshot;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

/// AIQF footer continuation without its positional frame. `frame_version` is
/// the AIQF trailer version (currently 1); `aitq` owns the embedded AITQ
/// record body after its redundant four-byte tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiPlayerQueueFooterSnapshot {
    pub frame_version: u32,
    pub aitq: LifecycleRecordSnapshot,
}

/// Footer continuations promoted out of `lifecycle_tail`, in canonical legacy
/// wire order as fields are added module by module.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleFooterSnapshots {
    /// Schema-62 typed AIQF/AITQ continuation.
    #[serde(default)]
    pub ai_player_queue: Option<AiPlayerQueueFooterSnapshot>,
}

impl LifecycleFooterSnapshots {
    /// Validate typed capsule framing before restore can mutate a receiver.
    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        if let Some(ai) = &self.ai_player_queue {
            validate_ai_player_queue(ai)?;
        }
        Ok(())
    }

    /// Validate typed state plus any legacy byte representation without
    /// mutating the caller's snapshot. A legacy frame may remain as a
    /// migration input, but never beside its typed counterpart.
    pub(super) fn validate_migration(
        lifecycle_tail: &[u8],
        typed: &Self,
    ) -> SaveLoadResult<()> {
        let mut tail = lifecycle_tail.to_vec();
        let mut migrated = typed.clone();
        Self::migrate_ai_player_queue_from_legacy_tail(&mut tail, &mut migrated)?;
        migrated.validate()
    }

    /// Lift the legacy AIQF frame once out of a byte tail. Any later footer
    /// bytes remain positional for their own migration slices.
    pub(super) fn migrate_ai_player_queue_from_legacy_tail(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
    ) -> SaveLoadResult<()> {
        let footers = super::lifecycle_records::LifecycleFooters::parse(lifecycle_tail)?;
        let Some(frame) = footers.get(b"AIQF") else {
            return Ok(());
        };
        if typed.ai_player_queue.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed AI queue footer".to_string(),
            ));
        }
        let payload = frame.payload;
        if payload.len() < 12 || !payload.starts_with(b"AITQ") {
            return Err(SaveLoadError::Corrupted("invalid AI queue frame".into()));
        }
        let length = u32::from_le_bytes(payload[8..12].try_into().unwrap()) as usize;
        if length.checked_add(12) != Some(payload.len()) {
            return Err(SaveLoadError::Corrupted(
                "invalid AI queue frame length".into(),
            ));
        }
        typed.ai_player_queue = Some(AiPlayerQueueFooterSnapshot {
            frame_version: frame.version,
            aitq: LifecycleRecordSnapshot {
                body: payload[4..].to_vec(),
            },
        });
        validate_ai_player_queue(typed.ai_player_queue.as_ref().expect("just stored"))?;
        lifecycle_tail.drain(frame.start..frame.end);
        Ok(())
    }
}

pub(super) fn validate_ai_player_queue(
    ai: &AiPlayerQueueFooterSnapshot,
) -> SaveLoadResult<()> {
    if ai.frame_version != 1 {
        return Err(SaveLoadError::Corrupted("invalid AIQF footer".into()));
    }
    if ai.aitq.body.len() < 8 {
        return Err(SaveLoadError::Corrupted(
            "AITQ lifecycle footer: truncated header".into(),
        ));
    }
    let payload_len = u32::from_le_bytes(ai.aitq.body[4..8].try_into().unwrap()) as usize;
    if payload_len.checked_add(8) != Some(ai.aitq.body.len()) {
        return Err(SaveLoadError::Corrupted(
            "AITQ lifecycle footer: payload length mismatch".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy_aiqf_bytes() -> Vec<u8> {
        let logic = crate::game_logic::GameLogic::new();
        let mut bytes = Vec::new();
        super::super::ai_player_queue_persist::append_to_lifecycle_tail(&mut bytes, &logic);
        bytes
    }

    #[test]
    fn legacy_aiqf_migrates_to_typed_body_and_drains_exact_frame() {
        let mut bytes = legacy_aiqf_bytes();
        let original_len = bytes.len();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_ai_player_queue_from_legacy_tail(&mut bytes, &mut typed)
            .unwrap();
        assert!(bytes.is_empty());
        let ai = typed.ai_player_queue.expect("typed AI queue footer");
        assert_eq!(ai.frame_version, 1);
        assert_eq!(ai.aitq.body.len() + 16, original_len);
        assert_eq!(
            u32::from_le_bytes(ai.aitq.body[4..8].try_into().unwrap()) as usize + 8,
            ai.aitq.body.len()
        );
    }

    #[test]
    fn duplicate_legacy_and_typed_aiqf_is_rejected() {
        let mut bytes = legacy_aiqf_bytes();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_ai_player_queue_from_legacy_tail(&mut bytes, &mut typed)
            .unwrap();
        let mut legacy_again = legacy_aiqf_bytes();
        let error = LifecycleFooterSnapshots::migrate_ai_player_queue_from_legacy_tail(
            &mut legacy_again,
            &mut typed,
        )
        .unwrap_err();
        assert!(error.to_string().contains("duplicate legacy and typed AI queue"));
    }

    #[test]
    fn malformed_typed_aitq_body_is_rejected_before_restore() {
        let mut bytes = legacy_aiqf_bytes();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_ai_player_queue_from_legacy_tail(&mut bytes, &mut typed)
            .unwrap();
        typed
            .ai_player_queue
            .as_mut()
            .unwrap()
            .aitq
            .body
            .push(0);
        assert!(LifecycleFooterSnapshots::validate_migration(&bytes, &typed).is_err());
    }
}
