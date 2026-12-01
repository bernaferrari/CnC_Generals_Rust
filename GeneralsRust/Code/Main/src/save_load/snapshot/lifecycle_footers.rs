//! Typed lifecycle footer fields promoted out of the positional byte tail.
//!
//! Schema 62 begins the footer migration with the AI queue continuation; schema
//! 63 adds the A10 flight registry continuation, schema 64 adds the Body
//! rules continuation, and schema 65 adds the original Garrison Team identity
//! continuation; schema 66 completes the remaining footer migration. Schema 67
//! decodes the BDRF capsule body into typed threshold state, and schema 68
//! types the embedded AITQ record framing. Typed values keep
//! owner capsule versions and semantic payload state, while footer tags,
//! trailer lengths, byte positions, and positional escaping cease to be wire
//! state. Since schema 114 the embedded AITQ tag, length, and bincode framing
//! are redundant in typed storage: `aitq` is the decoded semantic v1-v9 payload.
//! Schema 116 likewise removes the A10F bincode capsule: registry rows are
//! semantic save state and lighting floats are exact IEEE bit rows.

use super::ai_player_queue_persist::AiPlayerQueuePayloadSnapshot;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

/// AIQF footer continuation without its positional frame. `frame_version` is
/// the AIQF trailer version (currently 1); `aitq` owns the decoded semantic
/// AITQ payload shape after its redundant tag, length, and bincode framing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiPlayerQueueFooterSnapshot {
    pub frame_version: u32,
    pub(crate) aitq: AiPlayerQueuePayloadSnapshot,
}

/// A10F footer continuation without its positional frame. `frame_version` is
/// the A10F trailer version (currently 2); `payload` is the decoded semantic
/// registry plus exact-bit lighting continuation validated by
/// `a10_flight_persist`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct A10FlightFooterSnapshot {
    pub frame_version: u32,
    pub(crate) payload: super::a10_flight_persist::A10FlightPayloadSnapshot,
}

/// Decoded schema-67 BDRF capsule body. Thresholds are stored as exact IEEE
/// bits so `-0.0` and authored bit patterns survive; validation rejects
/// non-finite values before restore. The standalone variant needs no threshold
/// payload because valid legacy standalone capsules always encode the retail
/// thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyRulesPayloadSnapshot {
    StandaloneRetail,
    Receiving {
        damaged_bits: u32,
        really_damaged_bits: u32,
    },
}

/// BDRF footer continuation without its positional frame. `frame_version` is
/// the BDRF trailer version (currently 1); `payload` is the decoded semantic
/// Body rules capsule validated by `body_rules_persist`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyRulesFooterSnapshot {
    pub frame_version: u32,
    pub payload: BodyRulesPayloadSnapshot,
}

/// GOTS footer continuation without its positional frame. `frame_version` is
/// the GOTS trailer version (currently 1); `payload` is the decoded ordered
/// original-Garrison-Team row state validated by `garrison_team_identity_persist`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GarrisonTeamIdentityFooterSnapshot {
    pub frame_version: u32,
    pub payload: Vec<super::ObjectGarrisonOriginalTeamSnapshot>,
}

/// NMLF legacy/test-only named-unit projection without its positional frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedUnitHistoryFooterSnapshot {
    pub frame_version: u32,
    pub payload: Vec<u8>,
}

/// APRO Player Academy continuation without its positional frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerAcademyFooterSnapshot {
    pub frame_version: u32,
    pub payload: Vec<u8>,
}

/// CPAT particle attachment continuation without its positional frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatParticleAttachmentsFooterSnapshot {
    pub frame_version: u32,
    pub payload: Vec<u8>,
}

/// CPAD construction completion continuation without its positional frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstructionCompletionFooterSnapshot {
    pub frame_version: u32,
    pub payload: Vec<u8>,
}

/// SLSR side-script continuation. `payload` is the module-owned bincode body;
/// legacy hex was positional escaping and is not typed wire state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideScriptListsFooterSnapshot {
    pub frame_version: u32,
    pub payload: Vec<u8>,
}

/// PTSC Players/TeamFactory continuation. `payload` is the unescaped capsule
/// envelope; legacy hex was positional escaping and is not typed wire state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerTeamChunksFooterSnapshot {
    pub payload: Vec<u8>,
}

/// SINI initial Skirmish admission continuation. `payload` is the unescaped
/// versioned admission record; legacy hex was positional escaping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitialSkirmishFooterSnapshot {
    pub payload: Vec<u8>,
}

/// Footer continuations promoted out of `lifecycle_tail`, in canonical legacy
/// wire order as fields are added module by module.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleFooterSnapshots {
    /// Schema-66 typed NMLF legacy/test-only projection.
    #[serde(default)]
    pub named_unit_history: Option<NamedUnitHistoryFooterSnapshot>,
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
    /// Schema-66 typed APRO Player Academy continuation.
    #[serde(default)]
    pub player_academy: Option<PlayerAcademyFooterSnapshot>,
    /// Schema-66 typed CPAT particle attachment continuation.
    #[serde(default)]
    pub combat_particle_attachments: Option<CombatParticleAttachmentsFooterSnapshot>,
    /// Schema-66 typed CPAD construction completion continuation.
    #[serde(default)]
    pub construction_completion: Option<ConstructionCompletionFooterSnapshot>,
    /// Schema-66 typed SLSR side-script continuation.
    #[serde(default)]
    pub side_script_lists: Option<SideScriptListsFooterSnapshot>,
    /// Schema-66 typed PTSC Players/TeamFactory continuation.
    #[serde(default)]
    pub player_team_chunks: Option<PlayerTeamChunksFooterSnapshot>,
    /// Schema-66 typed SINI initial Skirmish admission continuation.
    #[serde(default)]
    pub initial_skirmish: Option<InitialSkirmishFooterSnapshot>,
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
        if let Some(named) = &self.named_unit_history {
            validate_named_unit_history(named)?;
        }
        if let Some(academy) = &self.player_academy {
            validate_player_academy(academy)?;
        }
        if let Some(attachments) = &self.combat_particle_attachments {
            validate_combat_particle_attachments(attachments)?;
        }
        if let Some(completion) = &self.construction_completion {
            validate_construction_completion(completion)?;
        }
        if let Some(scripts) = &self.side_script_lists {
            validate_side_script_lists(scripts)?;
        }
        if let Some(chunks) = &self.player_team_chunks {
            validate_player_team_chunks(chunks)?;
        }
        if let Some(initial) = &self.initial_skirmish {
            validate_initial_skirmish(initial)?;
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
        Self::migrate_garrison_team_identity_from_legacy_tail(lifecycle_tail, typed)?;
        Self::migrate_named_unit_history_from_legacy_tail(lifecycle_tail, typed)?;
        Self::migrate_player_academy_from_legacy_tail(lifecycle_tail, typed)?;
        Self::migrate_combat_particle_attachments_from_legacy_tail(lifecycle_tail, typed)?;
        Self::migrate_construction_completion_from_legacy_tail(lifecycle_tail, typed)?;
        Self::migrate_side_script_lists_from_legacy_tail(lifecycle_tail, typed)?;
        Self::migrate_player_team_chunks_from_legacy_tail(lifecycle_tail, typed)?;
        Self::migrate_initial_skirmish_from_legacy_tail(lifecycle_tail, typed)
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
            aitq: super::ai_player_queue_persist::decode_legacy_payload(
                u32::from_le_bytes(payload[4..8].try_into().unwrap()),
                &payload[12..],
            )?,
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
            payload: super::a10_flight_persist::decode_legacy_payload(frame.payload)?,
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
            payload: super::body_rules_persist::decode_legacy_payload(frame.payload)?,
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
            payload: super::garrison_team_identity_persist::decode_legacy_payload(frame.payload)?,
        });
        validate_garrison_team_identity(
            typed.garrison_team_identity.as_ref().expect("just stored"),
        )?;
        lifecycle_tail.drain(frame.start..frame.end);
        Ok(())
    }

    fn migrate_raw_footer<Set, Validate>(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
        tag: &[u8; 4],
        duplicate: &'static str,
        set: Set,
        validate: Validate,
    ) -> SaveLoadResult<()>
    where
        Set: FnOnce(&mut Self, u32, Vec<u8>) -> bool,
        Validate: FnOnce(&Self) -> SaveLoadResult<()>,
    {
        let footers = super::lifecycle_records::LifecycleFooters::parse(lifecycle_tail)?;
        let Some(frame) = footers.get(tag) else {
            return Ok(());
        };
        if !set(typed, frame.version, frame.payload.to_vec()) {
            return Err(SaveLoadError::Serialization(duplicate.to_string()));
        }
        validate(typed)?;
        lifecycle_tail.drain(frame.start..frame.end);
        Ok(())
    }

    pub(super) fn migrate_named_unit_history_from_legacy_tail(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
    ) -> SaveLoadResult<()> {
        Self::migrate_raw_footer(
            lifecycle_tail,
            typed,
            b"NMLF",
            "duplicate legacy and typed named unit history footer",
            |typed, frame_version, payload| {
                let duplicate = typed.named_unit_history.is_some();
                if !duplicate {
                    typed.named_unit_history = Some(NamedUnitHistoryFooterSnapshot { frame_version, payload });
                }
                !duplicate
            },
            |typed| validate_named_unit_history(typed.named_unit_history.as_ref().expect("just stored")),
        )
    }

    pub(super) fn migrate_player_academy_from_legacy_tail(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
    ) -> SaveLoadResult<()> {
        Self::migrate_raw_footer(
            lifecycle_tail,
            typed,
            b"APRO",
            "duplicate legacy and typed Player Academy footer",
            |typed, frame_version, payload| {
                let duplicate = typed.player_academy.is_some();
                if !duplicate {
                    typed.player_academy = Some(PlayerAcademyFooterSnapshot { frame_version, payload });
                }
                !duplicate
            },
            |typed| validate_player_academy(typed.player_academy.as_ref().expect("just stored")),
        )
    }

    pub(super) fn migrate_combat_particle_attachments_from_legacy_tail(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
    ) -> SaveLoadResult<()> {
        Self::migrate_raw_footer(
            lifecycle_tail,
            typed,
            b"CPAT",
            "duplicate legacy and typed particle attachment footer",
            |typed, frame_version, payload| {
                let duplicate = typed.combat_particle_attachments.is_some();
                if !duplicate {
                    typed.combat_particle_attachments = Some(CombatParticleAttachmentsFooterSnapshot { frame_version, payload });
                }
                !duplicate
            },
            |typed| validate_combat_particle_attachments(typed.combat_particle_attachments.as_ref().expect("just stored")),
        )
    }

    pub(super) fn migrate_construction_completion_from_legacy_tail(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
    ) -> SaveLoadResult<()> {
        Self::migrate_raw_footer(
            lifecycle_tail,
            typed,
            b"CPAD",
            "duplicate legacy and typed construction completion footer",
            |typed, frame_version, payload| {
                let duplicate = typed.construction_completion.is_some();
                if !duplicate {
                    typed.construction_completion = Some(ConstructionCompletionFooterSnapshot { frame_version, payload });
                }
                !duplicate
            },
            |typed| validate_construction_completion(typed.construction_completion.as_ref().expect("just stored")),
        )
    }

    pub(super) fn migrate_side_script_lists_from_legacy_tail(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
    ) -> SaveLoadResult<()> {
        let footers = super::lifecycle_records::LifecycleFooters::parse(lifecycle_tail)?;
        let Some(frame) = footers.get(b"SLSR") else { return Ok(()); };
        if typed.side_script_lists.is_some() {
            return Err(SaveLoadError::Serialization("duplicate legacy and typed side script footer".to_string()));
        }
        typed.side_script_lists = Some(SideScriptListsFooterSnapshot {
            frame_version: frame.version,
            payload: super::script_lists_persist::decode_legacy_payload(frame.payload)?,
        });
        validate_side_script_lists(typed.side_script_lists.as_ref().expect("just stored"))?;
        lifecycle_tail.drain(frame.start..frame.end);
        Ok(())
    }

    pub(super) fn migrate_player_team_chunks_from_legacy_tail(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
    ) -> SaveLoadResult<()> {
        let footers = super::lifecycle_records::LifecycleFooters::parse(lifecycle_tail)?;
        let Some(frame) = footers.get(b"PTSC") else { return Ok(()); };
        if typed.player_team_chunks.is_some() {
            return Err(SaveLoadError::Serialization("duplicate legacy and typed Players/teams footer".to_string()));
        }
        typed.player_team_chunks = Some(PlayerTeamChunksFooterSnapshot {
            payload: super::player_team_chunks::decode_legacy_payload(frame.payload)?,
        });
        validate_player_team_chunks(typed.player_team_chunks.as_ref().expect("just stored"))?;
        lifecycle_tail.drain(frame.start..frame.end);
        Ok(())
    }

    pub(super) fn migrate_initial_skirmish_from_legacy_tail(
        lifecycle_tail: &mut Vec<u8>,
        typed: &mut Self,
    ) -> SaveLoadResult<()> {
        let footers = super::lifecycle_records::LifecycleFooters::parse(lifecycle_tail)?;
        let Some(frame) = footers.get(b"SINI") else { return Ok(()); };
        if typed.initial_skirmish.is_some() {
            return Err(SaveLoadError::Serialization("duplicate legacy and typed initial Skirmish footer".to_string()));
        }
        typed.initial_skirmish = Some(InitialSkirmishFooterSnapshot {
            payload: super::initial_skirmish::decode_legacy_payload(frame.payload)?,
        });
        validate_initial_skirmish(typed.initial_skirmish.as_ref().expect("just stored"))?;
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
    super::ai_player_queue_persist::validate_typed_payload(&ai.aitq)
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

pub(super) fn validate_named_unit_history(
    named: &NamedUnitHistoryFooterSnapshot,
) -> SaveLoadResult<()> {
    super::named_unit_history_persist::validate_typed_capsule(named.frame_version, &named.payload)
}

pub(super) fn validate_player_academy(
    academy: &PlayerAcademyFooterSnapshot,
) -> SaveLoadResult<()> {
    super::player_academy_persist::validate_typed_capsule(academy.frame_version, &academy.payload)
}

pub(super) fn validate_combat_particle_attachments(
    attachments: &CombatParticleAttachmentsFooterSnapshot,
) -> SaveLoadResult<()> {
    super::combat_particle_attachment_persist::validate_typed_capsule(
        attachments.frame_version,
        &attachments.payload,
    )
}

pub(super) fn validate_construction_completion(
    completion: &ConstructionCompletionFooterSnapshot,
) -> SaveLoadResult<()> {
    super::construction_completion_persist::validate_typed_capsule(
        completion.frame_version,
        &completion.payload,
    )
}

pub(super) fn validate_side_script_lists(
    scripts: &SideScriptListsFooterSnapshot,
) -> SaveLoadResult<()> {
    super::script_lists_persist::validate_typed_capsule(scripts.frame_version, &scripts.payload)
}

pub(super) fn validate_player_team_chunks(
    chunks: &PlayerTeamChunksFooterSnapshot,
) -> SaveLoadResult<()> {
    super::player_team_chunks::validate_typed_capsule(&chunks.payload)
}

pub(super) fn validate_initial_skirmish(
    initial: &InitialSkirmishFooterSnapshot,
) -> SaveLoadResult<()> {
    super::initial_skirmish::validate_typed_capsule(&initial.payload)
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
            crate::game_logic::body_damage_rules::BodyDamagePolicy::Receiving(
                crate::game_logic::body_damage_rules::BodyDamageRules::from_thresholds(0.8, 0.4)
                    .unwrap(),
            ),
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
        let original = bytes.clone();
        let original_len = bytes.len();
        let mut typed = LifecycleFooterSnapshots::default();
        LifecycleFooterSnapshots::migrate_ai_player_queue_from_legacy_tail(&mut bytes, &mut typed)
            .unwrap();
        assert!(bytes.is_empty());
        let ai = typed.ai_player_queue.expect("typed AI queue footer");
        assert_eq!(ai.frame_version, 1);
        let encoded = super::super::ai_player_queue_persist::encode_legacy_payload(&ai.aitq).unwrap();
        assert_eq!(encoded.len() + 24, original_len);
        assert_eq!(encoded.as_slice(), &original[12..12 + encoded.len()]);
        assert!(!encoded.is_empty());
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
        typed.ai_player_queue.as_mut().unwrap().aitq =
            super::super::ai_player_queue_persist::invalid_initialized_owner_payload_for_tests();
        assert!(LifecycleFooterSnapshots::validate_migration(&bytes, &typed).is_err());
    }

    #[test]
    fn legacy_a10f_migrates_to_typed_payload_and_preserves_later_footer_bytes() {
        let a10_len;
        let mut bytes = legacy_a10f_bytes();
        a10_len = bytes.len();
        let legacy_payload = bytes[..a10_len - 12].to_vec();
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
        assert!(a10.payload.registry.deliveries.is_empty());
        let reencoded = super::super::a10_flight_persist::encode_legacy_payload(&a10.payload)
            .unwrap();
        assert_eq!(reencoded, legacy_payload);
        assert_eq!(reencoded.len() + 12 + later.len(), original_len);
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
            .lighting
            .version = u32::MAX;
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
        assert_eq!(
            body_rules.payload,
            BodyRulesPayloadSnapshot::Receiving {
                damaged_bits: 0.8f32.to_bits(),
                really_damaged_bits: 0.4f32.to_bits(),
            }
        );
        assert_eq!(bdrf_len + later.len(), original_len);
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
        typed.body_rules.as_mut().unwrap().payload = BodyRulesPayloadSnapshot::Receiving {
            damaged_bits: f32::NAN.to_bits(),
            really_damaged_bits: 0,
        };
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
        assert_eq!(garrison.payload.len(), 1);
        assert_eq!(garrison.payload[0].object_id, crate::game_logic::ObjectId(7));
        let reencoded = bincode_legacy::serialize(&garrison.payload).unwrap();
        let payload_len = reencoded.len();
        assert_eq!(reencoded.as_slice(), &legacy_gots_bytes()[..payload_len]);
        assert!(payload_len + 12 + later.len() == original_len);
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
            .payload[0]
            .team_instance_id = 0;
        assert!(LifecycleFooterSnapshots::validate_migration(&bytes, &typed).is_err());
    }

}
