//! Immutable receiving Body rules continuation. Framed after A10F and before
//! APRO. Each owner asks the next frame for its boundary; payloads are never scanned.
use super::lifecycle_footers::BodyRulesPayloadSnapshot;
use crate::game_logic::GameLogic;
use crate::game_logic::body_damage_rules::{BodyDamagePolicy, BodyDamageRules};
use crate::save_load::{SaveLoadError, SaveLoadResult};
const MAGIC: &[u8; 4] = b"BDRF";
const VERSION: u32 = 1;
const PAYLOAD_BYTES: usize = 9;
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
#[cfg(test)]
pub(super) fn append_policy(bytes: &mut Vec<u8>, policy: BodyDamagePolicy) {
    let (receiving, rules) = match policy {
        BodyDamagePolicy::StandaloneRetail => (0u8, BodyDamageRules::standalone_retail()),
        BodyDamagePolicy::Receiving(rules) => (1u8, rules),
    };
    let (damaged, really_damaged) = rules.thresholds();
    bytes.push(receiving);
    bytes.extend_from_slice(&damaged.to_le_bytes());
    bytes.extend_from_slice(&really_damaged.to_le_bytes());
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&(PAYLOAD_BYTES as u32).to_le_bytes());
    bytes.extend_from_slice(MAGIC);
}
pub(super) fn prepare(
    bytes: &[u8],
    world_version: u32,
) -> SaveLoadResult<Option<BodyDamagePolicy>> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(bytes)?;
    let Some(footer) = footers.get(MAGIC) else {
        if world_version >= 31 {
            return Err(corrupt("world31 requires receiving Body rules"));
        }
        // Versions23–30 did not save these rules. Their policy comes from the
        // receiving application/map content; custom continuation was not encoded.
        return Ok(None);
    };
    decode_policy(footer.payload)
}

/// Read the schema-67 typed continuation when present. Legacy byte input is
/// still accepted as a migration aid for detached/in-memory values, but both
/// representations together are ambiguous and rejected before mutation.
pub(super) fn prepare_from_snapshot(
    snapshot: &super::WorldSnapshot,
) -> SaveLoadResult<Option<BodyDamagePolicy>> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(&snapshot.lifecycle_tail)?;
    let legacy = footers.get(MAGIC);
    if let Some(typed) = snapshot.lifecycle_footers.body_rules.as_ref() {
        if legacy.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed Body rules footer".to_string(),
            ));
        }
        super::lifecycle_footers::validate_body_rules(typed)?;
        return decode_typed_policy(&typed.payload).map(Some);
    }
    if let Some(footer) = legacy {
        return decode_policy(footer.payload);
    }
    if snapshot.version >= 31 {
        return Err(corrupt("world31 requires receiving Body rules"));
    }
    // Versions23–30 did not save these rules. Their policy comes from the
    // receiving application/map content; custom continuation was not encoded.
    Ok(None)
}

/// Validate the versioned typed representation before restore. This is the
/// same owner capsule validation as the positional peel, without depending on
/// byte positions that typed serde state intentionally does not have.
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

/// Lift one legacy nine-byte capsule body into semantic typed state. Valid
/// legacy provenance zero always carries the standalone retail thresholds, so
/// those redundant bytes are normalized away without losing accepted state.
pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<BodyRulesPayloadSnapshot> {
    let Some(policy) = decode_policy(payload)? else {
        return Err(corrupt("invalid Body rules payload"));
    };
    Ok(typed_policy(policy))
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

pub(super) fn decode_policy(payload: &[u8]) -> SaveLoadResult<Option<BodyDamagePolicy>> {
    if payload.len() != PAYLOAD_BYTES {
        return Err(corrupt("invalid Body rules payload length"));
    }
    let damaged = f32::from_le_bytes(payload[1..5].try_into().unwrap());
    let really_damaged = f32::from_le_bytes(payload[5..9].try_into().unwrap());
    let rules = BodyDamageRules::from_thresholds(damaged, really_damaged)
        .map_err(|error| corrupt(&error))?;
    match payload[0] {
        0 if rules == BodyDamageRules::standalone_retail() => {
            Ok(Some(BodyDamagePolicy::StandaloneRetail))
        }
        1 => Ok(Some(BodyDamagePolicy::Receiving(rules))),
        _ => Err(corrupt("invalid Body rules policy provenance")),
    }
}
#[cfg(test)]
#[path = "body_rules_persist_tests.rs"]
mod tests;
