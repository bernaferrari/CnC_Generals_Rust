//! Immutable receiving Body rules continuation.
use crate::game_logic::GameLogic;
use crate::game_logic::body_damage_rules::{BodyDamagePolicy, BodyDamageRules};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::object::BodyDamageType;
use serde::{Deserialize, Serialize};

/// Receiving thresholds stored as exact IEEE bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyRulesSnapshot {
    StandaloneRetail,
    Receiving {
        damaged_bits: u32,
        really_damaged_bits: u32,
    },
    /// Preserve the existing Receiving wire representation for the retail default.
    ReceivingWithMovementPenalty {
        damaged_bits: u32,
        really_damaged_bits: u32,
        penalty: BodyDamageType,
    },
}

fn corrupt(message: &str) -> SaveLoadError {
    SaveLoadError::Corrupted(message.into())
}

pub(super) fn capture(world: &GameLogic) -> BodyRulesSnapshot {
    match world.body_damage_policy() {
        BodyDamagePolicy::StandaloneRetail => BodyRulesSnapshot::StandaloneRetail,
        BodyDamagePolicy::Receiving(rules) => {
            let (damaged, really_damaged) = rules.thresholds();
            let damaged_bits = damaged.to_bits();
            let really_damaged_bits = really_damaged.to_bits();
            let penalty = rules.movement_penalty_damage_state;
            if penalty == BodyDamageType::ReallyDamaged {
                BodyRulesSnapshot::Receiving {
                    damaged_bits,
                    really_damaged_bits,
                }
            } else {
                BodyRulesSnapshot::ReceivingWithMovementPenalty {
                    damaged_bits,
                    really_damaged_bits,
                    penalty,
                }
            }
        }
    }
}

pub(super) fn decode_policy(rules: &BodyRulesSnapshot) -> SaveLoadResult<BodyDamagePolicy> {
    let (damaged, really_damaged, penalty) = match *rules {
        BodyRulesSnapshot::StandaloneRetail => return Ok(BodyDamagePolicy::StandaloneRetail),
        BodyRulesSnapshot::Receiving {
            damaged_bits,
            really_damaged_bits,
        } => (damaged_bits, really_damaged_bits, BodyDamageType::ReallyDamaged),
        BodyRulesSnapshot::ReceivingWithMovementPenalty {
            damaged_bits,
            really_damaged_bits,
            penalty,
        } => (damaged_bits, really_damaged_bits, penalty),
    };
    let mut rules = BodyDamageRules::from_thresholds(
        f32::from_bits(damaged),
        f32::from_bits(really_damaged),
    )
    .map_err(|error| corrupt(&error))?;
    rules.movement_penalty_damage_state = penalty;
    Ok(BodyDamagePolicy::Receiving(rules))
}

#[cfg(test)]
#[path = "body_rules_persist_tests.rs"]
mod tests;
