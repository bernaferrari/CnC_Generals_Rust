//! Persist C++ `ActiveBody::m_currentSubdualDamage` and
//! `SubdualDamageHelper::m_healingStepCountdown` in the typed world snapshot.
//!
//! C++ `ActiveBody::xfer` (`ActiveBody.cpp:1523`) writes the running
//! subdual pool; `SubdualDamageHelper::xfer` (`SubdualDamageHelper.cpp:91`)
//! writes the heal-step countdown. Live host already accumulates and heals
//! those fields, but `ObjectSnapshot` only stored `disabled_subdued`. After
//! load the bit stayed set forever because heal had no pool/countdown to
//! drain. Leftover ActiveBody / SubdualDamageHelper xfer already matches;
//! this suffix wires the same two values onto the live host path.
//!
//! Restore writes the subdual pool/countdown only; it never re-runs damage or
//! healing. Schema 83 stores the rows as typed state.

use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

// Preserve the existing maximum number of saved subdual owners.
const MAX_SUBDUAL_ROWS: usize = 1_398_100;

/// Schema-83 typed subdual row. Positional bincode framing and byte order are
/// not typed state; the residual damage pool retains exact IEEE bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubdualRecordSnapshot {
    pub object_id: ObjectId,
    /// Exact IEEE bits of C++ `ActiveBody::m_currentSubdualDamage`.
    pub current_subdual_damage_bits: u32,
    /// C++ `SubdualDamageHelper::m_healingStepCountdown`.
    pub healing_step_countdown: u32,
}

impl SubdualRecordSnapshot {
    fn current_subdual_damage(self) -> f32 {
        f32::from_bits(self.current_subdual_damage_bits)
    }
}

pub(super) fn capture_record(game_logic: &GameLogic) -> SaveLoadResult<Option<Vec<SubdualRecordSnapshot>>> {
    let rows = capture(game_logic);
    if rows.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&rows)?;
    Ok(Some(rows))
}

pub(super) fn prepare<'a>(
    rows: Option<&'a [SubdualRecordSnapshot]>,
    snapshot: &super::WorldSnapshot,
) -> SaveLoadResult<Option<&'a [SubdualRecordSnapshot]>> {
    let Some(rows) = rows else {
        return Ok(None);
    };
    validate_typed_payload(rows)?;
    if rows
        .iter()
        .any(|entry| !snapshot.objects.contains_key(&entry.object_id))
    {
        return Err(SaveLoadError::Corrupted(
            "SUBD references no saved receiving actor".into(),
        ));
    }
    Ok(Some(rows))
}

pub(super) fn apply(
    payload: Option<&[SubdualRecordSnapshot]>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(payload) = payload else {
        reset_subdual(game_logic);
        return Ok(());
    };
    validate_typed_payload(payload)?;
    // Complete owner validation before assigning or clearing any pool/countdown.
    if payload
        .iter()
        .any(|entry| game_logic.host_object(entry.object_id).is_none())
    {
        return Err(SaveLoadError::Corrupted(
            "SUBD references no receiving actor".into(),
        ));
    }
    reset_subdual(game_logic);
    apply_payload(game_logic, payload);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Vec<SubdualRecordSnapshot> {
    let mut object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    object_ids.sort();
    let mut objects = Vec::new();
    for id in object_ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        if object.active_body_ledger.subdual_damage == 0.0
            && object.active_body_ledger.subdual_heal_countdown == 0
        {
            continue;
        }
        objects.push(SubdualRecordSnapshot {
            object_id: id,
            current_subdual_damage_bits: object.active_body_ledger.subdual_damage.to_bits(),
            healing_step_countdown: object.active_body_ledger.subdual_heal_countdown,
        });
    }
    objects
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Original internalAddSubdualDamage clamps only the upper cap;
/// finite negative residual pools and every unsigned countdown remain valid.
pub(super) fn validate_typed_payload(records: &[SubdualRecordSnapshot]) -> SaveLoadResult<()> {
    if records.len() > MAX_SUBDUAL_ROWS {
        return Err(corrupted("too many saved subdual owners"));
    }
    let mut seen = HashSet::with_capacity(records.len());
    for record in records {
        if record.object_id.0 == 0
            || !record.current_subdual_damage().is_finite()
            || !seen.insert(record.object_id)
        {
            return Err(corrupted("invalid, nonfinite or duplicate SUBD owner"));
        }
    }
    Ok(())
}

fn reset_subdual(game_logic: &mut GameLogic) {
    let ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    for id in ids {
        if let Some(object) = game_logic.host_object_mut(id) {
            object.active_body_ledger.subdual_damage = 0.0;
            object.active_body_ledger.subdual_heal_countdown = 0;
        }
    }
}

fn apply_payload(game_logic: &mut GameLogic, payload: &[SubdualRecordSnapshot]) {
    for entry in payload {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        object.active_body_ledger.subdual_damage = entry.current_subdual_damage();
        object.active_body_ledger.subdual_heal_countdown = entry.healing_step_countdown;
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("subdual continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn foreign_subdual_actor_rejects_before_changing_the_receiving_pool() {
        let mut world = GameLogic::new();
        world.templates.insert(
            "ReceivingSubdual".into(),
            ThingTemplate::new("ReceivingSubdual"),
        );
        world.add_player(Player::new(0, Team::USA, "Owner", true));
        let id = world
            .create_object("ReceivingSubdual", Team::USA, Vec3::ZERO)
            .unwrap();
        {
            let actor = world.host_object_mut(id).unwrap();
            actor.subdual_damage = 12.0;
            actor.subdual_heal_countdown = 3;
        }
        let snapshot = super::super::SnapshotBuilder::new()
            .create_world_snapshot(&world)
            .unwrap();
        let rows = vec![
            SubdualRecordSnapshot {
                object_id: id,
                current_subdual_damage_bits: 99.0f32.to_bits(),
                healing_step_countdown: 7,
            },
            SubdualRecordSnapshot {
                object_id: ObjectId(u32::MAX),
                current_subdual_damage_bits: (-2.0f32).to_bits(),
                healing_step_countdown: u32::MAX,
            },
        ];
        assert!(prepare(Some(&rows), &snapshot).is_err());
        assert!(apply(Some(&rows), &mut world).is_err());
        let actor = world.host_object(id).unwrap();
        assert_eq!(
            (actor.subdual_damage, actor.subdual_heal_countdown),
            (12.0, 3)
        );
    }

    #[test]
    fn snapshot_round_trips_subdual_pool_and_heal_countdown() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "AmericaWarFactory".to_string(),
            ThingTemplate::new("AmericaWarFactory"),
        );
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let factory_id = source
            .create_object("AmericaWarFactory", Team::USA, Vec3::new(20.0, 0.0, 16.0))
            .expect("factory");
        {
            let (factory, health_events) = source
                .host_object_and_health_events_mut(factory_id)
                .expect("factory");
            factory.health.maximum = 2000.0;
            factory.health.current = 2000.0;
            factory.subdual_damage_cap = 2000.0;
            factory.subdual_heal_rate_frames = 15;
            factory.subdual_heal_amount = 50.0;
            factory.subdual_damage = 2000.0;
            factory.subdual_heal_countdown = 11;
            factory.set_disabled_subdued(
                true,
                health_events,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            assert!(factory.is_subdued_disabled());
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            prepare(snapshot.lifecycle_records.subdual.as_deref(), &snapshot)
                .unwrap()
                .is_some(),
            "SUBD typed record must be present"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(factory_id).expect("restored factory");
        assert!(
            (loaded.subdual_damage - 2000.0).abs() < 1e-3,
            "m_currentSubdualDamage must survive load, got {}",
            loaded.subdual_damage
        );
        assert_eq!(
            loaded.subdual_heal_countdown, 11,
            "m_healingStepCountdown must survive load"
        );
        assert!(
            loaded.is_subdued_disabled(),
            "DISABLED_SUBDUED bit still restored from ObjectSnapshot"
        );
    }

    fn sample_subdual_rows() -> Vec<SubdualRecordSnapshot> {
        vec![SubdualRecordSnapshot {
            object_id: ObjectId(7),
            current_subdual_damage_bits: (-3.5f32).to_bits(),
            healing_step_countdown: u32::MAX,
        }]
    }

    #[test]
    fn typed_subdual_row_preserves_negative_pool_and_maximum_countdown() {
        let rows = sample_subdual_rows();
        validate_typed_payload(&rows).unwrap();
        let encoded = generals_save::codec::encode(&rows).unwrap();
        let decoded: Vec<SubdualRecordSnapshot> = generals_save::codec::decode_exact(&encoded).unwrap();
        assert_eq!(decoded, rows);
    }

    #[test]
    fn malformed_typed_subdual_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source
            .templates
            .insert("SubdualOwner".into(), ThingTemplate::new("SubdualOwner"));
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let id = source
            .create_object("SubdualOwner", Team::USA, Vec3::ZERO)
            .unwrap();
        source.host_object_mut(id).unwrap().subdual_damage = 20.0;
        source.host_object_mut(id).unwrap().subdual_heal_countdown = 8;
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let rows = snapshot.lifecycle_records.subdual.as_mut().unwrap();
        rows[0].current_subdual_damage_bits = f32::NAN.to_bits();

        let mut receiving = GameLogic::new();
        receiving.templates = source.templates.clone();
        receiving.add_player(Player::new(0, Team::USA, "USA", true));
        let receiving_id = receiving
            .create_object("SubdualOwner", Team::USA, Vec3::ZERO)
            .unwrap();
        receiving
            .host_object_mut(receiving_id)
            .unwrap()
            .subdual_damage = 12.0;
        receiving
            .host_object_mut(receiving_id)
            .unwrap()
            .subdual_heal_countdown = 3;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(error.to_string().contains("nonfinite"), "{error}");
        let actor = receiving.host_object(receiving_id).unwrap();
        assert_eq!(
            (actor.subdual_damage, actor.subdual_heal_countdown),
            (12.0, 3)
        );
    }

    #[test]
    fn duplicate_typed_subdual_rows_are_rejected() {
        let mut rows = sample_subdual_rows();
        rows.push(rows[0]);
        assert!(validate_typed_payload(&rows)
            .unwrap_err()
            .to_string()
            .contains("duplicate"));
    }

    #[test]
    fn absent_subdual_record_clears_receiving_state() {
        let mut world = GameLogic::new();
        world
            .templates
            .insert("SubdualOwner".into(), ThingTemplate::new("SubdualOwner"));
        let id = world
            .create_object("SubdualOwner", Team::USA, Vec3::ZERO)
            .unwrap();
        world.host_object_mut(id).unwrap().subdual_damage = 12.0;
        world.host_object_mut(id).unwrap().subdual_heal_countdown = 3;
        apply(None, &mut world).unwrap();
        let actor = world.host_object(id).unwrap();
        assert_eq!(
            (actor.subdual_damage, actor.subdual_heal_countdown),
            (0.0, 0)
        );
    }

}
