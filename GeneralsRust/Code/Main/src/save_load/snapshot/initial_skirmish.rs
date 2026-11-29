//! One detached resolved start capsule outside the historical PTSC envelope.
//! No positional World/Player/Team records change. Hex prevents nested owner
//! payloads being mistaken for historical lifecycle tags.
use super::WorldSnapshot;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use crate::skirmish_config::saved_admission::SavedSkirmishAdmission;
pub(super) const TAG: &[u8; 4] = b"SINI";
const LIMIT: usize = 1024 * 1024;
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) enum InitialAdmissionRecord {
    Native(SavedSkirmishAdmission),
    Original(game_engine::common::system::skirmish_game_info::SkirmishGameInfo),
}
impl InitialAdmissionRecord {
    fn validate(&self) -> SaveLoadResult<()> {
        match self {
            Self::Native(value) => value.validate().map_err(invalid),
            Self::Original(value) => value
                .encode()
                .map(|_| ())
                .map_err(|e| invalid(e.to_string())),
        }
    }
}

fn invalid(message: impl Into<String>) -> SaveLoadError {
    SaveLoadError::Corrupted(message.into())
}

fn admission_record(world: &WorldSnapshot) -> SaveLoadResult<Option<InitialAdmissionRecord>> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(&world.lifecycle_tail)?;
    let legacy = footers.get(TAG);
    if let Some(typed) = snapshot_typed(world) {
        if legacy.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed initial Skirmish footer".to_string(),
            ));
        }
        return decode_admission_bytes(&typed.payload).map(Some);
    }
    legacy
        .map(|footer| decode_admission(footer.payload))
        .transpose()
}

fn snapshot_typed(
    world: &WorldSnapshot,
) -> Option<&super::lifecycle_footers::InitialSkirmishFooterSnapshot> {
    world.lifecycle_footers.initial_skirmish.as_ref()
}

/// Hex was positional-frame escaping, not owner state. Decode it only at the
/// legacy migration boundary; typed schema-66 state stores the bincode body.
pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<Vec<u8>> {
    if payload.len() % 2 != 0 {
        return Err(invalid("invalid initial Skirmish admission hex"));
    }
    let mut decoded = Vec::with_capacity(payload.len() / 2);
    for pair in payload.chunks_exact(2) {
        let digit = |n| match n {
            b'0'..=b'9' => Ok(n - b'0'),
            b'a'..=b'f' => Ok(n - b'a' + 10),
            _ => Err(invalid("invalid initial Skirmish admission hex")),
        };
        decoded.push((digit(pair[0])? << 4) | digit(pair[1])?);
    }
    Ok(decoded)
}

fn decode_admission_bytes(decoded: &[u8]) -> SaveLoadResult<InitialAdmissionRecord> {
    let ((version, admission), consumed): ((u32, InitialAdmissionRecord), usize) =
        bincode::serde::decode_from_slice(
            decoded,
            bincode::config::legacy().with_limit::<LIMIT>(),
        )
        .map_err(|e| invalid(format!("invalid initial Skirmish admission: {e}")))?;
    if consumed != decoded.len() {
        return Err(invalid("trailing initial Skirmish admission bytes"));
    }
    if version != 1 {
        return Err(invalid(format!(
            "unsupported initial Skirmish admission version {version}"
        )));
    }
    admission.validate()?;
    Ok(admission)
}

/// Validate the schema-66 typed representation before restore.
pub(super) fn validate_typed_capsule(payload: &[u8]) -> SaveLoadResult<()> {
    decode_admission_bytes(payload).map(|_| ())
}

fn encode_admission_bytes(admission: &InitialAdmissionRecord) -> SaveLoadResult<Vec<u8>> {
    admission.validate()?;
    let encoded =
        bincode_legacy::serialize(&(1u32, admission)).map_err(|e| invalid(e.to_string()))?;
    if encoded.len() > LIMIT {
        return Err(invalid("initial Skirmish admission exceeds 1 MiB"));
    }
    Ok(encoded)
}

pub(super) fn typed_capsule(
    admission: &InitialAdmissionRecord,
) -> SaveLoadResult<super::lifecycle_footers::InitialSkirmishFooterSnapshot> {
    Ok(super::lifecycle_footers::InitialSkirmishFooterSnapshot {
        payload: encode_admission_bytes(admission)?,
    })
}

pub(super) fn decode_admission(payload: &[u8]) -> SaveLoadResult<InitialAdmissionRecord> {
    decode_admission_bytes(&decode_legacy_payload(payload)?)
}

pub(crate) fn read(world: &WorldSnapshot) -> SaveLoadResult<Option<Box<SavedSkirmishAdmission>>> {
    Ok(match admission_record(world)? {
        Some(InitialAdmissionRecord::Native(value)) => Some(Box::new(value)),
        _ => None,
    })
}
/// The actual receiving admission boundary, never called by archive decoding.
pub(crate) fn read_for_restore(
    world: &WorldSnapshot,
    definitions: Option<&game_engine::common::rts::player_template::PlayerTemplateStore>,
) -> SaveLoadResult<Option<Box<SavedSkirmishAdmission>>> {
    read_for_restore_with_settings(world, definitions, None)
}

pub(crate) fn read_for_restore_with_settings(
    world: &WorldSnapshot,
    definitions: Option<&game_engine::common::rts::player_template::PlayerTemplateStore>,
    multiplayer: Option<&game_engine::common::ini::ini_multiplayer::MultiplayerSettings>,
) -> SaveLoadResult<Option<Box<SavedSkirmishAdmission>>> {
    match admission_record(world)? {
        Some(InitialAdmissionRecord::Native(value)) => Ok(Some(Box::new(value))),
        Some(InitialAdmissionRecord::Original(source)) => {
            let admission = match definitions {
                Some(store) => {
                    SavedSkirmishAdmission::from_original_with_settings(source, store, multiplayer)
                }
                None => {
                    game_engine::common::ini::ensure_player_templates_loaded();
                    SavedSkirmishAdmission::from_original_with_settings(
                        source,
                        &game_engine::common::rts::player_template::get_player_template_store(),
                        multiplayer,
                    )
                }
            };
            admission.map(|v| Some(Box::new(v))).map_err(invalid)
        }
        None => Ok(None),
    }
}
pub(crate) fn source(
    world: &WorldSnapshot,
) -> SaveLoadResult<Option<game_engine::common::system::skirmish_game_info::SkirmishGameInfo>> {
    Ok(match admission_record(world)? {
        Some(InitialAdmissionRecord::Native(value)) => value.source,
        Some(InitialAdmissionRecord::Original(value)) => Some(value),
        None => None,
    })
}
pub(crate) fn append_original(
    bytes: &mut Vec<u8>,
    source: game_engine::common::system::skirmish_game_info::SkirmishGameInfo,
) -> SaveLoadResult<()> {
    append_record(bytes, &InitialAdmissionRecord::Original(source))
}
pub(crate) fn append(
    bytes: &mut Vec<u8>,
    admission: &SavedSkirmishAdmission,
) -> SaveLoadResult<()> {
    append_record(bytes, &InitialAdmissionRecord::Native(admission.clone()))
}

/// Write the schema-66 typed representation, replacing any detached legacy
/// capsule so the two forms cannot coexist in a current snapshot.
pub(crate) fn append_to_world(
    world: &mut WorldSnapshot,
    admission: &SavedSkirmishAdmission,
) -> SaveLoadResult<()> {
    append_record_to_world(world, &InitialAdmissionRecord::Native(admission.clone()))
}

/// Write original unresolved metadata through the same typed boundary.
pub(crate) fn append_original_to_world(
    world: &mut WorldSnapshot,
    source: game_engine::common::system::skirmish_game_info::SkirmishGameInfo,
) -> SaveLoadResult<()> {
    append_record_to_world(world, &InitialAdmissionRecord::Original(source))
}

pub(super) fn append_record_to_world(
    world: &mut WorldSnapshot,
    admission: &InitialAdmissionRecord,
) -> SaveLoadResult<()> {
    let typed = typed_capsule(admission)?;
    let footers = super::lifecycle_records::LifecycleFooters::parse(&world.lifecycle_tail)?;
    if let Some(frame) = footers.get(TAG) {
        world.lifecycle_tail.drain(frame.start..frame.end);
    }
    world.lifecycle_footers.initial_skirmish = Some(typed);
    Ok(())
}
pub(super) fn append_record(
    bytes: &mut Vec<u8>,
    admission: &InitialAdmissionRecord,
) -> SaveLoadResult<()> {
    admission.validate()?;
    let encoded =
        bincode_legacy::serialize(&(1u32, admission)).map_err(|e| invalid(e.to_string()))?;
    if encoded.len() > LIMIT {
        return Err(invalid("initial Skirmish admission exceeds 1 MiB"));
    }
    let footers = super::lifecycle_records::LifecycleFooters::parse(bytes)?;
    let prefix_len = footers.start_at_or_after(TAG);
    let mut next = bytes[..prefix_len].to_vec();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for byte in &encoded {
        next.push(HEX[(byte >> 4) as usize]);
        next.push(HEX[(byte & 15) as usize]);
    }
    next.extend_from_slice(&((encoded.len() * 2) as u32).to_le_bytes());
    next.extend_from_slice(TAG);
    *bytes = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_outer_capsule_rejects_without_replacing_existing_tail() {
        let original = b"unrelated exact lifecycle prefix".to_vec();
        for bytes in [
            b"SINI".to_vec(),
            b"01000000\xff\xff\xff\xffSINI".to_vec(),
            b"z002000000SINI".to_vec(),
        ] {
            assert!(super::super::lifecycle_records::LifecycleFooters::parse(&bytes).is_err());
        }
        let mut world = crate::game_logic::GameLogic::new();
        let source = game_engine::common::system::skirmish_game_info::SkirmishGameInfo::default();
        let mut bytes = original.clone();
        append_original(&mut bytes, source.clone()).unwrap();
        let footers = super::super::lifecycle_records::LifecycleFooters::parse(&bytes).unwrap();
        let record = footers.get(TAG).map(|f| decode_admission(f.payload)).transpose().unwrap();
        assert_eq!(footers.start_at_or_after(TAG), original.len());
        assert!(matches!(record,Some(InitialAdmissionRecord::Original(value)) if value==source));
        let mut bad = source;
        bad.map_name = "x".repeat(256);
        let before = bytes.clone();
        assert!(append_original(&mut bytes, bad).is_err());
        assert_eq!(bytes, before);
        assert!(world.initial_skirmish_admission.is_none());
        world.clear_all_players();
        assert!(world.initial_skirmish_admission.is_none());
    }
}
