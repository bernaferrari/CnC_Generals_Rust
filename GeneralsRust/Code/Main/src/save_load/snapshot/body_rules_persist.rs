//! Immutable receiving Body rules continuation.
use super::lifecycle_footers::BodyRulesPayloadSnapshot;
use crate::game_logic::GameLogic;
use crate::game_logic::body_damage_rules::{BodyDamagePolicy, BodyDamageRules};
use crate::save_load::{SaveLoadError, SaveLoadResult};
const VERSION: u32 = 1;
fn corrupt(message: &str) -> SaveLoadError {
    SaveLoadError::Corrupted(message.into())
}

pub(super) fn capture_footer(world: &GameLogic) -> SaveLoadResult<super::BodyRulesFooterSnapshot> {
    let footer = policy_footer(world.body_damage_policy());
    validate_typed_payload(&footer.payload)?;
    Ok(footer)
}

pub(super) fn policy_footer(policy: BodyDamagePolicy) -> super::BodyRulesFooterSnapshot {
    super::BodyRulesFooterSnapshot {
        frame_version: VERSION,
        payload: typed_policy(policy),
    }
}
/// Read the Body rules continuation from the typed world snapshot.
pub(super) fn prepare_from_snapshot(
    snapshot: &super::WorldSnapshot,
) -> SaveLoadResult<Option<BodyDamagePolicy>> {
    let typed = snapshot.lifecycle_footers.body_rules.as_ref()
        .ok_or_else(|| corrupt("saved world requires receiving Body rules"))?;
    super::lifecycle_footers::validate_body_rules(typed)?;
    decode_typed_policy(&typed.payload).map(Some)
}

/// Validate the version and thresholds before restoring the receiving policy.
pub(super) fn validate_typed_capsule(
    frame_version: u32,
    payload: &BodyRulesPayloadSnapshot,
) -> SaveLoadResult<()> {
    if frame_version != VERSION {
        return Err(corrupt("invalid Body rules version"));
    }
    validate_typed_payload(payload)
}

fn validate_typed_payload(payload: &BodyRulesPayloadSnapshot) -> SaveLoadResult<()> {
    if let BodyRulesPayloadSnapshot::Receiving {
        damaged_bits,
        really_damaged_bits,
    } = *payload
    {
        let damaged = f32::from_bits(damaged_bits);
        let really_damaged = f32::from_bits(really_damaged_bits);
        BodyDamageRules::from_thresholds(damaged, really_damaged)
            .map_err(|error| corrupt(&error))?;
    }
    Ok(())
}

/// Decode the semantic schema-67 payload for restore. Exact bits are retained
/// in typed storage; conversion back to f32 happens only after validation.
pub(super) fn decode_typed_policy(
    payload: &BodyRulesPayloadSnapshot,
) -> SaveLoadResult<BodyDamagePolicy> {
    validate_typed_payload(payload)?;
    Ok(match *payload {
        BodyRulesPayloadSnapshot::StandaloneRetail => BodyDamagePolicy::StandaloneRetail,
        BodyRulesPayloadSnapshot::Receiving {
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

fn typed_policy(policy: BodyDamagePolicy) -> BodyRulesPayloadSnapshot {
    match policy {
        BodyDamagePolicy::StandaloneRetail => BodyRulesPayloadSnapshot::StandaloneRetail,
        BodyDamagePolicy::Receiving(rules) => {
            let (damaged, really_damaged) = rules.thresholds();
            BodyRulesPayloadSnapshot::Receiving {
                damaged_bits: damaged.to_bits(),
                really_damaged_bits: really_damaged.to_bits(),
            }
        }
    }
}

#[cfg(test)]
#[path = "body_rules_persist_tests.rs"]
mod tests;
