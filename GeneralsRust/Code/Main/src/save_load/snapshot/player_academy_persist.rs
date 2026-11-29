//! Canonical session Player Academy continuation. Framed immediately before CPAD;
//! restore does not produce objects or call completion callbacks.
use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use game_engine::common::rts::academy_stats::AcademyStats;
const MAGIC: &[u8; 4] = b"APRO";

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, world: &GameLogic) {
    let start = bytes.len();
    bytes.extend_from_slice(&(world.get_players().len() as u32).to_le_bytes());
    let mut players: Vec<_> = world.get_players().iter().collect();
    players.sort_unstable_by_key(|(id, _)| **id);
    for (&id, player) in players {
        let state = player.academy_stats.serialize();
        bytes.extend_from_slice(&id.to_le_bytes());
        bytes.extend_from_slice(&(state.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&state);
    }
    let length = bytes.len() - start;
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(length as u32).to_le_bytes());
    bytes.extend_from_slice(MAGIC);
}

fn invalid() -> SaveLoadError {
    SaveLoadError::Corrupted("invalid APRO Academy continuation".into())
}

fn decode_payload(
    payload: &[u8],
    world: Option<&GameLogic>,
) -> SaveLoadResult<Vec<(u32, AcademyStats)>> {
    let footer = payload.len();
    let mut cursor = 0usize;
    let read_u32 = |cursor: &mut usize| -> SaveLoadResult<u32> {
        let end = cursor.checked_add(4).ok_or_else(invalid)?;
        let raw = payload
            .get(*cursor..end)
            .filter(|_| end <= footer)
            .ok_or_else(invalid)?;
        *cursor = end;
        Ok(u32::from_le_bytes(raw.try_into().unwrap()))
    };
    let count = read_u32(&mut cursor)? as usize;
    if let Some(world) = world
        && count != world.get_players().len()
    {
        return Err(invalid());
    }
    let mut states = Vec::new();
    for _ in 0..count {
        let id = read_u32(&mut cursor)?;
        let length = read_u32(&mut cursor)? as usize;
        let end = cursor
            .checked_add(length)
            .filter(|end| *end <= footer)
            .ok_or_else(invalid)?;
        let raw = &payload[cursor..end];
        if world.is_some_and(|world| world.get_player(id).is_none())
            || states.iter().any(|(existing, _)| *existing == id)
        {
            return Err(invalid());
        }
        let mut state = AcademyStats::new();
        state.deserialize(raw);
        // Existing Academy decoder is tolerant. Canonical re-encoding rejects
        // malformed/truncated fields before the live owner is changed.
        if state.serialize() != raw {
            return Err(invalid());
        }
        states.push((id, state));
        cursor = end;
    }
    if cursor != footer {
        return Err(invalid());
    }
    Ok(states)
}

/// Validate the schema-66 typed representation before restore. The payload
/// remains the module-owned APRO row capsule; only the tag, length, and byte
/// position are removed from wire state.
pub(super) fn validate_typed_capsule(frame_version: u32, payload: &[u8]) -> SaveLoadResult<()> {
    if frame_version != 1 {
        return Err(invalid());
    }
    decode_payload(payload, None).map(|_| ())
}

fn apply_payload(payload: &[u8], world: &mut GameLogic) -> SaveLoadResult<()> {
    let states = decode_payload(payload, Some(world))?;
    for (id, state) in states {
        world.get_player_mut(id).unwrap().academy_stats = state;
    }
    Ok(())
}

pub fn apply_from_lifecycle_tail(bytes: &[u8], world: &mut GameLogic) -> SaveLoadResult<()> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(bytes)?;
    let Some(footer_frame) = footers.get(MAGIC) else {
        return Ok(());
    };
    if footer_frame.version != 1 {
        return Err(invalid());
    }
    apply_payload(footer_frame.payload, world)
}

/// Apply the schema-66 typed continuation when present. Legacy byte input is
/// still accepted as a migration aid for detached/in-memory values, but both
/// representations together are ambiguous and rejected before mutation.
pub fn apply_from_snapshot(
    snapshot: &super::WorldSnapshot,
    world: &mut GameLogic,
) -> SaveLoadResult<()> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(&snapshot.lifecycle_tail)?;
    let legacy = footers.get(MAGIC);
    if let Some(typed) = snapshot.lifecycle_footers.player_academy.as_ref() {
        if legacy.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed Player Academy footer".to_string(),
            ));
        }
        super::lifecycle_footers::validate_player_academy(typed)?;
        return apply_payload(&typed.payload, world);
    }
    let Some(footer_frame) = legacy else {
        return Ok(());
    };
    if footer_frame.version != 1 {
        return Err(invalid());
    }
    apply_payload(footer_frame.payload, world)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team};
    use game_engine::common::system::kind_of::KindOfMask;
    #[test]
    fn academy_owner_restore_is_framed_and_transactional() {
        let mut source = GameLogic::new();
        source.add_player(Player::new(0, Team::USA, "source", true));
        source
            .get_player_mut(0)
            .unwrap()
            .academy_stats
            .record_production_at(KindOfMask::FS_SUPPLY_CENTER.bits(), false, 9000);
        let mut bytes = b"unrelatedAPROpayload".to_vec();
        append_to_lifecycle_tail(&mut bytes, &source);
        super::super::construction_completion_persist::append_to_lifecycle_tail(
            &mut bytes, &source,
        );
        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "restored", true));
        apply_from_lifecycle_tail(&bytes, &mut restored).unwrap();
        assert!(
            restored
                .get_player(0)
                .unwrap()
                .academy_stats
                .had_a_supply_center()
        );
        let expected = restored.get_player(0).unwrap().academy_stats.serialize();
        let end = super::super::lifecycle_records::LifecycleFooters::parse(&bytes)
            .unwrap()
            .start_at_or_after(b"CPAT");
        bytes[end - 12] = 7;
        assert!(apply_from_lifecycle_tail(&bytes, &mut restored).is_err());
        assert_eq!(
            restored.get_player(0).unwrap().academy_stats.serialize(),
            expected
        );
    }
}
