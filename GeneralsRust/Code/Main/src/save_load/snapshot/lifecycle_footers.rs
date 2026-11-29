//! Typed lifecycle footer fields promoted out of the positional byte tail.
//!
//! Schema 62 begins the footer migration with the AI queue continuation; schema
//! 63 adds the A10 flight registry continuation, schema 64 adds the Body
//! rules continuation, and schema 65 adds the original Garrison Team identity
//! continuation. The typed values keep the owner capsule versions and
//! payload bytes, while footer tags, trailer lengths, and positions in
//! `lifecycle_tail` cease to be wire state. The embedded AITQ tag is redundant
//! in typed storage too: `aitq` is the record body (`u32 AITQ version + u32
//! payload length + payload`).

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

/// A10F footer continuation without its positional frame. `frame_version` is
/// the A10F trailer version (currently 2); `payload` remains the module-owned
/// bincode capsule body validated by `a10_flight_persist`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct A10FlightFooterSnapshot {
    pub frame_version: u32,
    pub payload: Vec<u8>,
}

/// BDRF footer continuation without its positional frame. `frame_version` is
/// the BDRF trailer version (currently 1); `payload` remains the module-owned
/// nine-byte Body rules capsule validated by `body_rules_persist`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyRulesFooterSnapshot {
    pub frame_version: u32,
    pub payload: Vec<u8>,
}

/// GOTS footer continuation without its positional frame. `frame_version` is
/// the GOTS trailer version (currently 1); `payload` remains the module-owned
/// bincode row capsule validated by `garrison_team_identity_persist`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GarrisonTeamIdentityFooterSnapshot {
    pub frame_version: u32,
    pub payload: Vec<u8>,
}

/// Footer continuations promoted out of `lifecycle_tail`, in canonical legacy
/// wire order as fields are added module by module.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleFooterSnapshots {
    /// Schema-62 typed AIQF/AITQ continuation.
    #[serde(default)]
    pub ai_player_queue: Option<AiPlayerQueueFooterSnapshot>,
    /// Schema-63 typed A10F flight registry continuation.
    #[serde(default)]
    pub a10_flight: Option<A10FlightFooterSnapshot>,
    /// Schema-64 typed BDRF Body rules continuation.
    #[serde(default)]
    pub body_rules: Option<BodyRulesFooterSnapshot>,
    /// Schema-65 typed GOTS original Garrison Team identity continuation.
    #[serde(default)]
    pub garrison_team_identity: Option<GarrisonTeamIdentityFooterSnapshot>,
}

impl LifecycleFooterSnapshots {
    /// Validate typed capsule framing before restore can mutate a receiver.
    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        if let Some(ai) = &self.ai_player_queue {
            validate_ai_player_queue(ai)?;
        }
        if let Some(a10) = &self.a10_flight {
            validate_a10_flight(a10)?;
        }
        if let Some(body_rules) = &self.body_rules {
            validate_body_rules(body_rules)?;
        }
        if let Some(garrison) = &self.garrison_team_identity {
            validate_garrison_team_identity(garrison)?;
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
        Self::migrate_typed_from_legacy_tail(&mut tail, &mut migrated)?;
        migrated.validate()
    }

    /// Lift every currently typed legacy footer once out of a byte tail,
    /// preserving the relative order of all remaining positional capsules.
    pub(super) fn migrate_typed_from_legacy_tail(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
    ) -> SaveLoadResult<()> {
        Self::migrate_ai_player_queue_from_legacy_tail(lifecycle_tail, typed)?;
        Self::migrate_a10_flight_from_legacy_tail(lifecycle_tail, typed)?;
        Self::migrate_body_rules_from_legacy_tail(lifecycle_tail, typed)?;
        Self::migrate_garrison_team_identity_from_legacy_tail(lifecycle_tail, typed)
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

    /// Lift the legacy A10F frame once out of a byte tail. Any later footer
    /// bytes remain positional for their own migration slices.
    pub(super) fn migrate_a10_flight_from_legacy_tail(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
    ) -> SaveLoadResult<()> {
        let footers = super::lifecycle_records::LifecycleFooters::parse(lifecycle_tail)?;
        let Some(frame) = footers.get(b"A10F") else {
            return Ok(());
        };
        if typed.a10_flight.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed A10 flight footer".to_string(),
            ));
        }
        typed.a10_flight = Some(A10FlightFooterSnapshot {
            frame_version: frame.version,
            payload: frame.payload.to_vec(),
        });
        validate_a10_flight(typed.a10_flight.as_ref().expect("just stored"))?;
        lifecycle_tail.drain(frame.start..frame.end);
        Ok(())
    }

    /// Lift the legacy BDRF frame once out of a byte tail. Any later footer
    /// bytes remain positional for their own migration slices.
    pub(super) fn migrate_body_rules_from_legacy_tail(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
    ) -> SaveLoadResult<()> {
        let footers = super::lifecycle_records::LifecycleFooters::parse(lifecycle_tail)?;
        let Some(frame) = footers.get(b"BDRF") else {
            return Ok(());
        };
        if typed.body_rules.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed Body rules footer".to_string(),
            ));
        }
        typed.body_rules = Some(BodyRulesFooterSnapshot {
            frame_version: frame.version,
            payload: frame.payload.to_vec(),
        });
        validate_body_rules(typed.body_rules.as_ref().expect("just stored"))?;
        lifecycle_tail.drain(frame.start..frame.end);
        Ok(())
    }

    /// Lift the legacy GOTS frame once out of a byte tail. Any later footer
    /// bytes remain positional for their own migration slices.
    pub(super) fn migrate_garrison_team_identity_from_legacy_tail(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
    ) -> SaveLoadResult<()> {
        let footers = super::lifecycle_records::LifecycleFooters::parse(lifecycle_tail)?;
        let Some(frame) = footers.get(b"GOTS") else {
            return Ok(());
        };
        if typed.garrison_team_identity.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed Garrison Team identity footer".to_string(),
            ));
        }
        typed.garrison_team_identity = Some(GarrisonTeamIdentityFooterSnapshot {
            frame_version: frame.version,
            payload: frame.payload.to_vec(),
        });
        validate_garrison_team_identity(
            typed.garrison_team_identity.as_ref().expect("just stored"),
        )?;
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

pub(super) fn validate_a10_flight(a10: &A10FlightFooterSnapshot) -> SaveLoadResult<()> {
    super::a10_flight_persist::validate_typed_capsule(a10.frame_version, &a10.payload)
}

pub(super) fn validate_body_rules(body_rules: &BodyRulesFooterSnapshot) -> SaveLoadResult<()> {
    super::body_rules_persist::validate_typed_capsule(
        body_rules.frame_version,
        &body_rules.payload,
    )
}

pub(super) fn validate_garrison_team_identity(
    garrison: &GarrisonTeamIdentityFooterSnapshot,
) -> SaveLoadResult<()> {
    super::garrison_team_identity_persist::validate_typed_capsule(
        garrison.frame_version,
        &garrison.payload,
    )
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

    fn legacy_a10f_bytes() -> Vec<u8> {
        let logic = crate::game_logic::GameLogic::new();
        let mut bytes = Vec::new();
        super::super::a10_flight_persist::append_to_lifecycle_tail(&mut bytes, &logic).unwrap();
        bytes
    }

    fn legacy_bdrf_bytes() -> Vec<u8> {
        let mut bytes = Vec::new();
        super::super::body_rules_persist::append_policy(
            &mut bytes,
            crate::game_logic::body_damage_rules::BodyDamagePolicy::StandaloneRetail,
        );
        bytes
    }

    fn legacy_gots_bytes() -> Vec<u8> {
        let rows = vec![super::super::ObjectGarrisonOriginalTeamSnapshot {
            object_id: crate::game_logic::ObjectId(7),
            team_instance_id: 17,
            team_instance_name: "GarrisonTeam7".to_string(),
        }];
        let payload = bincode_legacy::serialize(&rows).unwrap();
        let payload_len = payload.len() as u32;
        let mut bytes = payload;
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&payload_len.to_le_bytes());
        bytes.extend_from_slice(b"GOTS");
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

    #[test]
    fn legacy_a10f_migrates_to_typed_payload_and_preserves_later_footer_bytes() {
        let a10_len;
        let mut bytes = legacy_a10f_bytes();
        a10_len = bytes.len();
        super::super::body_rules_persist::append_policy(
            &mut bytes,
            crate::game_logic::body_damage_rules::BodyDamagePolicy::StandaloneRetail,
        );
        let later = bytes[a10_len..].to_vec();
        let original_len = bytes.len();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_a10_flight_from_legacy_tail(&mut bytes, &mut typed)
            .unwrap();
        assert_eq!(bytes, later);
        let a10 = typed.a10_flight.as_ref().expect("typed A10 flight footer");
        assert_eq!(a10.frame_version, 2);
        assert_eq!(a10.payload.len() + 12 + later.len(), original_len);
        assert!(LifecycleFooterSnapshots::validate_migration(&bytes, &typed).is_ok());
    }

    #[test]
    fn duplicate_legacy_and_typed_a10f_is_rejected() {
        let mut bytes = legacy_a10f_bytes();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_a10_flight_from_legacy_tail(&mut bytes, &mut typed)
            .unwrap();
        let mut legacy_again = legacy_a10f_bytes();
        let error = LifecycleFooterSnapshots::migrate_a10_flight_from_legacy_tail(
            &mut legacy_again,
            &mut typed,
        )
        .unwrap_err();
        assert!(error
            .to_string()
            .contains("duplicate legacy and typed A10 flight"));
    }

    #[test]
    fn malformed_typed_a10_payload_is_rejected_before_restore() {
        let mut bytes = legacy_a10f_bytes();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_a10_flight_from_legacy_tail(&mut bytes, &mut typed)
            .unwrap();
        typed
            .a10_flight
            .as_mut()
            .unwrap()
            .payload
            .push(0);
        assert!(LifecycleFooterSnapshots::validate_migration(&bytes, &typed).is_err());
    }

    #[test]
    fn legacy_bdrf_migrates_to_typed_payload_and_preserves_later_footer_bytes() {
        let mut bytes = legacy_bdrf_bytes();
        let bdrf_len = bytes.len();
        let logic = crate::game_logic::GameLogic::new();
        super::super::garrison_team_identity_persist::append_to_lifecycle_tail(&mut bytes, &logic)
            .unwrap();
        let later = bytes[bdrf_len..].to_vec();
        let original_len = bytes.len();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_body_rules_from_legacy_tail(&mut bytes, &mut typed)
            .unwrap();
        assert_eq!(bytes, later);
        let body_rules = typed.body_rules.as_ref().expect("typed Body rules footer");
        assert_eq!(body_rules.frame_version, 1);
        assert_eq!(body_rules.payload.len(), 9);
        assert_eq!(body_rules.payload.len() + 12 + later.len(), original_len);
        assert!(LifecycleFooterSnapshots::validate_migration(&bytes, &typed).is_ok());
    }

    #[test]
    fn duplicate_legacy_and_typed_bdrf_is_rejected() {
        let mut bytes = legacy_bdrf_bytes();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_body_rules_from_legacy_tail(&mut bytes, &mut typed)
            .unwrap();
        let mut legacy_again = legacy_bdrf_bytes();
        let error = LifecycleFooterSnapshots::migrate_body_rules_from_legacy_tail(
            &mut legacy_again,
            &mut typed,
        )
        .unwrap_err();
        assert!(error
            .to_string()
            .contains("duplicate legacy and typed Body rules"));
    }

    #[test]
    fn malformed_typed_bdrf_payload_is_rejected_before_restore() {
        let mut bytes = legacy_bdrf_bytes();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_body_rules_from_legacy_tail(&mut bytes, &mut typed)
            .unwrap();
        typed.body_rules.as_mut().unwrap().payload.push(0);
        assert!(LifecycleFooterSnapshots::validate_migration(&bytes, &typed).is_err());
    }

    #[test]
    fn legacy_gots_migrates_to_typed_payload_and_preserves_later_footer_bytes() {
        let mut bytes = legacy_gots_bytes();
        let gots_len = bytes.len();
        let logic = crate::game_logic::GameLogic::new();
        super::super::player_academy_persist::append_to_lifecycle_tail(&mut bytes, &logic);
        let later = bytes[gots_len..].to_vec();
        let original_len = bytes.len();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_garrison_team_identity_from_legacy_tail(
            &mut bytes, &mut typed,
        )
        .unwrap();
        assert_eq!(bytes, later);
        let garrison = typed
            .garrison_team_identity
            .as_ref()
            .expect("typed Garrison Team identity footer");
        assert_eq!(garrison.frame_version, 1);
        assert!(!garrison.payload.is_empty());
        assert_eq!(garrison.payload.len() + 12 + later.len(), original_len);
        assert!(LifecycleFooterSnapshots::validate_migration(&bytes, &typed).is_ok());
    }

    #[test]
    fn duplicate_legacy_and_typed_gots_is_rejected() {
        let mut bytes = legacy_gots_bytes();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_garrison_team_identity_from_legacy_tail(
            &mut bytes, &mut typed,
        )
        .unwrap();
        let mut legacy_again = legacy_gots_bytes();
        let error = LifecycleFooterSnapshots::migrate_garrison_team_identity_from_legacy_tail(
            &mut legacy_again,
            &mut typed,
        )
        .unwrap_err();
        assert!(error
            .to_string()
            .contains("duplicate legacy and typed Garrison Team identity"));
    }

    #[test]
    fn malformed_typed_gots_payload_is_rejected_before_restore() {
        let mut bytes = legacy_gots_bytes();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_garrison_team_identity_from_legacy_tail(
            &mut bytes, &mut typed,
        )
        .unwrap();
        typed
            .garrison_team_identity
            .as_mut()
            .unwrap()
            .payload
            .pop();
        assert!(LifecycleFooterSnapshots::validate_migration(&bytes, &typed).is_err());
    }

}
