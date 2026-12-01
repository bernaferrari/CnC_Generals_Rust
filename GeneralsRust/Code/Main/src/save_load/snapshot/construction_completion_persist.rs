//! Persist owned construction admission and status continuation flags.
//! C++ Object::xfer preserves status independently of BuildAssistant sellList.
//! Restoring these flags never calls Player or CreateModules.
use super::lifecycle_footers::ConstructionCompletionFooterSnapshot;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstructionCompletionRow {
    pub object_id: ObjectId,
    pub power_admitted: bool,
    pub sold: bool,
    pub reconstructing: bool,
}

pub(super) fn capture(world: &GameLogic) -> ConstructionCompletionFooterSnapshot {
    let mut rows: Vec<_> = world
        .host_objects()
        .registered_values()
        .filter(|object| {
            object.construction_power_admitted || object.status.sold || object.status.reconstructing
        })
        .map(|object| ConstructionCompletionRow {
            object_id: object.id,
            power_admitted: object.construction_power_admitted,
            sold: object.status.sold,
            reconstructing: object.status.reconstructing,
        })
        .collect();
    rows.sort_unstable_by_key(|row| row.object_id);
    ConstructionCompletionFooterSnapshot { rows }
}

pub(super) fn validate(saved: &ConstructionCompletionFooterSnapshot) -> SaveLoadResult<()> {
    if !saved
        .rows
        .is_sorted_by(|first, second| first.object_id < second.object_id)
    {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
const MAGIC: &[u8; 4] = b"CPAD";

#[cfg(test)]
pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, world: &GameLogic) {
    let rows = capture(world).rows;
    bytes.extend_from_slice(&(rows.len() as u32).to_le_bytes());
    for row in &rows {
        let flags = u32::from(row.power_admitted)
            | (u32::from(row.sold) << 1)
            | (u32::from(row.reconstructing) << 2);
        bytes.extend_from_slice(&row.object_id.0.to_le_bytes());
        bytes.extend_from_slice(&flags.to_le_bytes());
    }
    bytes.extend_from_slice(&2_u32.to_le_bytes());
    bytes.extend_from_slice(&(4 + rows.len() as u32 * 8).to_le_bytes());
    bytes.extend_from_slice(MAGIC);
}

fn invalid() -> SaveLoadError {
    SaveLoadError::Corrupted("invalid CPAD construction admission footer".into())
}

#[cfg(test)]
fn decode_rows(
    version: u32,
    payload: &[u8],
    world: Option<&GameLogic>,
) -> SaveLoadResult<std::collections::BTreeMap<ObjectId, u32>> {
    if !matches!(version, 1 | 2) || payload.len() < 4 {
        return Err(invalid());
    }
    let read = |offset| u32::from_le_bytes(payload[offset..offset + 4].try_into().unwrap());
    let count = read(0) as usize;
    let stride = if version == 1 { 4 } else { 8 };
    if payload.len()
        != count
            .checked_mul(stride)
            .and_then(|value| value.checked_add(4))
            .ok_or_else(invalid)?
    {
        return Err(invalid());
    }
    let mut rows = std::collections::BTreeMap::new();
    for index in 0..count {
        let offset = 4 + index * stride;
        let id = ObjectId(read(offset));
        let flags = if version == 1 { 1 } else { read(offset + 4) };
        if flags & !7 != 0
            || world.is_some_and(|world| world.host_object(id).is_none())
            || rows.insert(id, flags).is_some()
        {
            return Err(invalid());
        }
    }
    Ok(rows)
}

#[cfg(test)]
fn apply_payload(version: u32, payload: &[u8], world: &mut GameLogic) -> SaveLoadResult<()> {
    // Validate the complete capsule before touching any receiving Object.
    let rows = decode_rows(version, payload, Some(world))?;
    for object in world.host_objects_mut().registered_values_mut() {
        let flags = rows.get(&object.id).copied().unwrap_or(0);
        object.construction_power_admitted = flags & 1 != 0;
        // Version one contained only power IDs. It never overwrites status
        // fields, preserving its exact historical interpretation.
        if version == 2 {
            object.status.sold = flags & 2 != 0;
            object.status.reconstructing = flags & 4 != 0;
        }
    }
    Ok(())
}

fn apply_absent(world: &mut GameLogic) -> SaveLoadResult<()> {
    // Historical saves do not prove admission. Never infer it from
    // transient factory percent or invoke completion while loading.
    for object in world.host_objects_mut().registered_values_mut() {
        object.construction_power_admitted = false;
    }
    Ok(())
}

#[cfg(test)]
pub fn apply_from_lifecycle_tail(bytes: &[u8], world: &mut GameLogic) -> SaveLoadResult<()> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(bytes)?;
    let Some(footer_frame) = footers.get(MAGIC) else {
        return apply_absent(world);
    };
    apply_payload(footer_frame.version, footer_frame.payload, world)
}

pub fn apply_from_snapshot(
    snapshot: &super::WorldSnapshot,
    world: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(saved) = &snapshot.lifecycle_footers.construction_completion else {
        return apply_absent(world);
    };
    validate(saved)?;
    if saved
        .rows
        .iter()
        .any(|row| world.host_object(row.object_id).is_none())
    {
        return Err(invalid());
    }
    for object in world.host_objects_mut().registered_values_mut() {
        let row = saved
            .rows
            .binary_search_by_key(&object.id, |row| row.object_id)
            .ok()
            .map(|index| &saved.rows[index]);
        object.construction_power_admitted = row.is_some_and(|state| state.power_admitted);
        object.status.sold = row.is_some_and(|state| state.sold);
        object.status.reconstructing = row.is_some_and(|state| state.reconstructing);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;
    #[test]
    fn construction_power_admission_restores_without_player_callbacks() {
        let mut source = GameLogic::new();
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let mut template = ThingTemplate::new("InstantPower");
        template.add_kind_of(KindOf::Structure).set_health(500.0);
        source.templates.insert("InstantPower".into(), template);
        let id = source
            .create_object_for_player("InstantPower", 0, Vec3::ZERO)
            .unwrap();
        source
            .host_object_mut(id)
            .unwrap()
            .construction_power_admitted = true;
        // An unrelated payload can contain the exact marker without
        // becoming a bogus header or masking the real framed footer.
        let mut bytes = b"unrelatedCPADpayload".to_vec();
        append_to_lifecycle_tail(&mut bytes, &source);
        source
            .host_object_mut(id)
            .unwrap()
            .construction_power_admitted = false;
        apply_from_lifecycle_tail(&bytes, &mut source).unwrap();
        assert!(source.host_object(id).unwrap().construction_power_admitted);
        assert_eq!(
            source
                .script_interpreter()
                .unwrap()
                .object_count_changed_frame(),
            0
        );
        let mut bad = bytes.clone();
        let version = bad.len() - 12;
        bad[version..version + 4].copy_from_slice(&3_u32.to_le_bytes());
        assert!(apply_from_lifecycle_tail(&bad, &mut source).is_err());
        assert!(source.host_object(id).unwrap().construction_power_admitted);
        let mut oversized = bytes.clone();
        let length = oversized.len() - 8;
        oversized[length..length + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(apply_from_lifecycle_tail(&oversized, &mut source).is_err());
        assert!(source.host_object(id).unwrap().construction_power_admitted);
        let mut absent = bytes.clone();
        let object_id_offset = absent.len() - 20;
        absent[object_id_offset..object_id_offset + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(apply_from_lifecycle_tail(&absent, &mut source).is_err());
        assert!(source.host_object(id).unwrap().construction_power_admitted);
    }
}

#[cfg(test)]
#[path = "construction_status_persist_tests.rs"]
mod status_tests;
