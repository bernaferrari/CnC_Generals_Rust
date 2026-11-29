//! Native save frame for the simulation's live side lists.
use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::scripting::side_scripts::SideScriptContinuation;

const MAGIC: &[u8; 4] = b"SLSR";
const VERSION: u32 = 1;
const MAX_BYTES: usize = 4 * 1024 * 1024;

fn invalid(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("side script continuation: {error}"))
}

pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
    let interpreter = world
        .script_interpreter()
        .ok_or_else(|| invalid("missing script owner"))?;
    let saved = interpreter.sides().capture().map_err(invalid)?;
    let payload =
        bincode::serde::encode_to_vec(&saved, bincode::config::legacy().with_limit::<MAX_BYTES>())
            .map_err(invalid)?;
    if payload.len() > MAX_BYTES {
        return Err(invalid("payload too large"));
    }
    // Historical lifecycle readers scan uppercase tags. Lowercase hex
    // keeps authored names and nested data outside that namespace.
    let encoded = hex::encode(payload);
    bytes.extend_from_slice(encoded.as_bytes());
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&(encoded.len() as u32).to_le_bytes());
    bytes.extend_from_slice(MAGIC);
    Ok(())
}

/// Hex was positional-frame escaping, not owner state. Decode it only at the
/// legacy migration boundary; typed schema-66 state stores the bincode body.
pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<Vec<u8>> {
    hex::decode(payload).map_err(invalid)
}

fn decode_typed_payload(payload: &[u8]) -> SaveLoadResult<SideScriptContinuation> {
    if payload.len() > MAX_BYTES {
        return Err(invalid("payload too large"));
    }
    let (saved, consumed) = bincode::serde::decode_from_slice(
        payload,
        bincode::config::legacy().with_limit::<MAX_BYTES>(),
    )
    .map_err(invalid)?;
    if consumed != payload.len() {
        return Err(invalid("trailing payload bytes"));
    }
    Ok(saved)
}

/// Validate the schema-66 typed representation before restore.
pub(super) fn validate_typed_capsule(frame_version: u32, payload: &[u8]) -> SaveLoadResult<()> {
    if frame_version != VERSION {
        return Err(invalid("invalid version"));
    }
    decode_typed_payload(payload).map(|_| ())
}

fn prepare_payload(
    payload: &[u8],
    world: &GameLogic,
) -> SaveLoadResult<SideScriptContinuation> {
    let saved = decode_typed_payload(payload)?;
    let interpreter = world
        .script_interpreter()
        .ok_or_else(|| invalid("missing receiver"))?;
    interpreter.sides().validate(&saved).map_err(invalid)?;
    Ok(saved)
}

pub(super) fn prepare(
    bytes: &[u8],
    world: &GameLogic,
) -> SaveLoadResult<Option<SideScriptContinuation>> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(bytes)?;
    let Some(payload) = footers.get(MAGIC).map(|footer| footer.payload) else {
        return Ok(None);
    };
    let decoded = decode_legacy_payload(payload)?;
    prepare_payload(&decoded, world).map(Some)
}

/// Read the schema-66 typed continuation when present. Legacy byte input is
/// still accepted as a migration aid for detached/in-memory values, but both
/// representations together are ambiguous and rejected before mutation.
pub(super) fn prepare_from_snapshot(
    snapshot: &super::WorldSnapshot,
    world: &GameLogic,
) -> SaveLoadResult<Option<SideScriptContinuation>> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(&snapshot.lifecycle_tail)?;
    let legacy = footers.get(MAGIC);
    if let Some(typed) = snapshot.lifecycle_footers.side_script_lists.as_ref() {
        if legacy.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed side script footer".to_string(),
            ));
        }
        super::lifecycle_footers::validate_side_script_lists(typed)?;
        return prepare_payload(&typed.payload, world).map(Some);
    }
    let Some(footer) = legacy else {
        return Ok(None);
    };
    let decoded = decode_legacy_payload(footer.payload)?;
    prepare_payload(&decoded, world).map(Some)
}

pub(super) fn restore(saved: &SideScriptContinuation, world: &GameLogic) -> SaveLoadResult<()> {
    let interpreter = world
        .script_interpreter()
        .ok_or_else(|| invalid("missing receiver"))?;
    interpreter.sides().restore(saved).map_err(invalid)
}
