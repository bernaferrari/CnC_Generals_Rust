//! Typed world continuations validated before restoring a receiving world.

use super::a10_flight_persist::A10FlightSnapshot;
use super::body_rules_persist::BodyRulesSnapshot;
use super::ObjectGarrisonOriginalTeamSnapshot;
use super::ai_player_queue_persist::AiPlayerQueueSnapshot;
use super::combat_particle_attachment_persist::CombatParticleAttachmentRow;
use super::construction_completion_persist::ConstructionCompletionRow;
use super::initial_skirmish::InitialAdmissionRecord;
use super::player_team_chunks::PlayerTeamChunks;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use game_engine::common::rts::academy_stats::AcademyStats;
use generals_sim::scripting::side_scripts::SideScriptContinuation;
use serde::{Deserialize, Serialize};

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
    pub ai_player_queue: Option<AiPlayerQueueSnapshot>,
    /// Schema-63 typed A10F flight registry continuation.
    #[serde(default)]
    pub a10_flight: Option<A10FlightSnapshot>,
    /// Schema-64 typed BDRF Body rules continuation.
    #[serde(default)]
    pub body_rules: Option<BodyRulesSnapshot>,
    /// Schema-65 typed GOTS original Garrison Team identity continuation.
    #[serde(default)]
    pub garrison_team_identity: Option<Vec<ObjectGarrisonOriginalTeamSnapshot>>,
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
    /// Validate saved continuations before restore can mutate a receiver.
    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        if let Some(ai) = &self.ai_player_queue {
            ai.validate()?;
        }
        if let Some(a10) = &self.a10_flight {
            super::a10_flight_persist::validate(a10)?;
        }
        if let Some(body_rules) = &self.body_rules {
            super::body_rules_persist::decode_policy(body_rules)?;
        }
        if let Some(garrison) = &self.garrison_team_identity {
            super::garrison_team_identity_persist::validate_rows(garrison)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_typed_a10_payload_is_rejected_before_restore() {
        let logic = crate::game_logic::GameLogic::new();
        let mut typed = LifecycleFooterSnapshots {
            a10_flight: Some(super::super::a10_flight_persist::capture(&logic).unwrap()),
            ..Default::default()
        };
        typed
            .a10_flight
            .as_mut()
            .unwrap()
            .lighting
            .time_of_day = u8::MAX;
        assert!(typed.validate().is_err());
    }

    #[test]
    fn malformed_typed_bdrf_payload_is_rejected_before_restore() {
        let typed = LifecycleFooterSnapshots {
            body_rules: Some(BodyRulesSnapshot::Receiving {
                damaged_bits: f32::NAN.to_bits(),
                really_damaged_bits: 0,
            }),
            ..Default::default()
        };
        assert!(typed.validate().is_err());
    }

    #[test]
    fn malformed_typed_garrison_identity_is_rejected_before_restore() {
        let typed = LifecycleFooterSnapshots {
            garrison_team_identity: Some(vec![ObjectGarrisonOriginalTeamSnapshot {
                object_id: crate::game_logic::ObjectId(7),
                team_instance_id: 0,
                team_instance_name: "GarrisonTeam7".into(),
            }]),
            ..Default::default()
        };
        assert!(typed.validate().is_err());
    }
}
