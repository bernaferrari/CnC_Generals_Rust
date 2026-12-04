//! Immutable receiving Body rules continuation.
use crate::game_logic::GameLogic;
use crate::game_logic::body_damage_rules::{BodyDamagePolicy, BodyDamageRules};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

/// Receiving thresholds stored as exact IEEE bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyRulesSnapshot {
    StandaloneRetail,
    Receiving {
        damaged_bits: u32,
        really_damaged_bits: u32,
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
            BodyRulesSnapshot::Receiving {
                damaged_bits: damaged.to_bits(),
                really_damaged_bits: really_damaged.to_bits(),
            }
        }
    }
}

pub(super) fn prepare_from_snapshot(
    snapshot: &super::WorldSnapshot,
) -> SaveLoadResult<Option<BodyDamagePolicy>> {
    let rules = snapshot.lifecycle_footers.body_rules.as_ref()
        .ok_or_else(|| corrupt("saved world requires receiving Body rules"))?;
    decode_policy(rules).map(Some)
}

pub(super) fn decode_policy(rules: &BodyRulesSnapshot) -> SaveLoadResult<BodyDamagePolicy> {
    Ok(match *rules {
        BodyRulesSnapshot::StandaloneRetail => BodyDamagePolicy::StandaloneRetail,
        BodyRulesSnapshot::Receiving {
            damaged_bits,
            really_damaged_bits,
        } => BodyDamagePolicy::Receiving(
            BodyDamageRules::from_thresholds(
                f32::from_bits(damaged_bits),
                f32::from_bits(really_damaged_bits),
            )
            .map_err(|error| corrupt(&error))?,
        ),
    })
}

#[cfg(test)]
#[path = "body_rules_persist_tests.rs"]
mod tests;
