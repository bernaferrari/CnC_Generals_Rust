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
use super::combat_particle_attachment_persist::CombatParticleAttachmentRow;
use super::construction_completion_persist::ConstructionCompletionRow;
use super::initial_skirmish::InitialAdmissionRecord;
use super::player_team_chunks::PlayerTeamChunks;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use game_engine::common::rts::academy_stats::AcademyStats;
use generals_sim::scripting::side_scripts::SideScriptContinuation;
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

/// Academy counters in player-ID order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerAcademyFooterSnapshot {
    pub players: Vec<(u32, AcademyStats)>,
}

/// Particle attachment descriptors in particle-ID order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatParticleAttachmentsFooterSnapshot {
    pub rows: Vec<CombatParticleAttachmentRow>,
}

/// Construction completion flags in object-ID order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstructionCompletionFooterSnapshot {
    pub rows: Vec<ConstructionCompletionRow>,
}

/// Footer continuations promoted out of `lifecycle_tail`, in canonical legacy
/// wire order as fields are added module by module.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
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
    /// Academy counters stored directly since schema 117.
    #[serde(default)]
    pub player_academy: Option<PlayerAcademyFooterSnapshot>,
    /// Particle attachment rows stored directly since schema 117.
    #[serde(default)]
    pub combat_particle_attachments: Option<CombatParticleAttachmentsFooterSnapshot>,
    /// Construction completion rows stored directly since schema 117.
    #[serde(default)]
    pub construction_completion: Option<ConstructionCompletionFooterSnapshot>,
    /// Side-script state stored directly since schema 117.
    #[serde(default)]
    pub side_script_lists: Option<SideScriptContinuation>,
    /// Players and TeamFactory state stored directly since schema 117.
    #[serde(default)]
    pub player_team_chunks: Option<PlayerTeamChunks>,
    /// Initial session admission stored directly since schema 117.
    #[serde(default)]
    pub(crate) initial_skirmish: Option<Box<InitialAdmissionRecord>>,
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
        if let Some(academy) = &self.player_academy {
            super::player_academy_persist::validate(academy)?;
        }
        if let Some(attachments) = &self.combat_particle_attachments {
            super::combat_particle_attachment_persist::validate(attachments)?;
        }
        if let Some(completion) = &self.construction_completion {
            super::construction_completion_persist::validate(completion)?;
        }
        if let Some(chunks) = &self.player_team_chunks {
            super::player_team_chunks::validate_typed_chunks(chunks)?;
        }
        if let Some(initial) = &self.initial_skirmish {
            initial.validate()?;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_typed_aitq_body_is_rejected_before_restore() {
        let logic = crate::game_logic::GameLogic::new();
        let mut typed = LifecycleFooterSnapshots {
            ai_player_queue: Some(
                super::super::ai_player_queue_persist::capture_footer(&logic).unwrap(),
            ),
            ..Default::default()
        };
        typed.ai_player_queue.as_mut().unwrap().aitq =
            super::super::ai_player_queue_persist::invalid_initialized_owner_payload_for_tests();
        assert!(typed.validate().is_err());
    }

    #[test]
    fn malformed_typed_a10_payload_is_rejected_before_restore() {
        let logic = crate::game_logic::GameLogic::new();
        let mut typed = LifecycleFooterSnapshots {
            a10_flight: Some(super::super::a10_flight_persist::capture_footer(&logic).unwrap()),
            ..Default::default()
        };
        typed
            .a10_flight
            .as_mut()
            .unwrap()
            .payload
            .lighting
            .version = u32::MAX;
        assert!(typed.validate().is_err());
    }

    #[test]
    fn malformed_typed_bdrf_payload_is_rejected_before_restore() {
        let mut typed = LifecycleFooterSnapshots {
            body_rules: Some(BodyRulesFooterSnapshot {
                frame_version: 1,
                payload: BodyRulesPayloadSnapshot::StandaloneRetail,
            }),
            ..Default::default()
        };
        typed.body_rules.as_mut().unwrap().payload = BodyRulesPayloadSnapshot::Receiving {
            damaged_bits: f32::NAN.to_bits(),
            really_damaged_bits: 0,
        };
        assert!(typed.validate().is_err());
    }

    #[test]
    fn malformed_typed_gots_payload_is_rejected_before_restore() {
        let mut typed = LifecycleFooterSnapshots {
            garrison_team_identity: Some(GarrisonTeamIdentityFooterSnapshot {
                frame_version: 1,
                payload: vec![super::super::ObjectGarrisonOriginalTeamSnapshot {
                    object_id: crate::game_logic::ObjectId(7),
                    team_instance_id: 17,
                    team_instance_name: "GarrisonTeam7".into(),
                }],
            }),
            ..Default::default()
        };
        typed
            .garrison_team_identity
            .as_mut()
            .unwrap()
            .payload[0]
            .team_instance_id = 0;
        assert!(typed.validate().is_err());
    }
}
