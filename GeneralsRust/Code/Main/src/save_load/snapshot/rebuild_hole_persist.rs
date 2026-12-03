//! Persist C++ `RebuildHoleBehavior::xfer` onto the live host.
//!
//! C++ (`RebuildHoleBehavior.cpp:382-456`) writes worker id, reconstructing
//! id, spawner id, worker-wait counter, and the rebuild template name. After
//! load the 20s worker clock and scaffold resume. Live host stores the same
//! values as `Object.is_rebuild_hole` / `rebuild_template_name` /
//! `rebuild_ready_frame` / worker / reconstructing / spawner ids, but
//! `save_load/` had zero coverage — restore rebuilt a fresh Object from the
//! hole template with constructor defaults, so the crater sat forever.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload
//! so older decoders ignore the extra bytes. No world snapshot version bump.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const RHBH_MAGIC: &[u8; 4] = b"RHBH";
const RHBH_VERSION: u32 = 1;

/// Schema-73 typed RebuildHole row. The legacy zero id and empty-string
/// sentinels are represented as `None` in typed state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebuildHoleRecordSnapshot {
    pub object_id: ObjectId,
    pub is_rebuild_hole: bool,
    pub rebuild_template_name: Option<String>,
    pub rebuild_ready_frame: u32,
    pub rebuild_spawner_id: Option<ObjectId>,
    pub rebuild_worker_id: Option<ObjectId>,
    pub rebuild_reconstructing_id: Option<ObjectId>,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let mut objects = capture(game_logic);
    if objects.is_empty() {
        return Ok(None);
    }
    for row in &mut objects {
        row.rebuild_template_name = row.rebuild_template_name.take().filter(|name| !name.is_empty());
        row.rebuild_spawner_id = row.rebuild_spawner_id.filter(|id| id.0 != 0);
        row.rebuild_worker_id = row.rebuild_worker_id.filter(|id| id.0 != 0);
        row.rebuild_reconstructing_id = row.rebuild_reconstructing_id.filter(|id| id.0 != 0);
    }
    validate_typed_payload(&objects)?;
    Ok(Some(super::LifecycleRecordSnapshot::rebuild_holes(RHBH_VERSION, objects)))
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(RHBH_MAGIC) else {
        return Ok(());
    };
    if record.version() != RHBH_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown RHBH record version {}",
            record.version()
        )));
    }
    let rows = match record.typed_payload() {
        Some(LifecycleRecordPayload::RebuildHoles(rows)) => rows.clone(),
        _ => return Err(corrupted("invalid typed rebuild-hole representation")),
    };
    apply_payload(game_logic, rows);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Vec<RebuildHoleRecordSnapshot> {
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
        if !object.is_rebuild_hole
            && object.rebuild_template_name.is_none()
            && object.rebuild_ready_frame == 0
            && object.rebuild_spawner_id.is_none()
            && object.rebuild_worker_id.is_none()
            && object.rebuild_reconstructing_id.is_none()
        {
            continue;
        }
        objects.push(RebuildHoleRecordSnapshot {
            object_id: id,
            is_rebuild_hole: object.is_rebuild_hole,
            rebuild_template_name: object.rebuild_template_name.clone(),
            rebuild_ready_frame: object.rebuild_ready_frame,
            rebuild_spawner_id: object.rebuild_spawner_id,
            rebuild_worker_id: object.rebuild_worker_id,
            rebuild_reconstructing_id: object.rebuild_reconstructing_id,
        });
    }
    objects
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Missing destination objects remain the restore owner's documented
/// tolerance.
pub(super) fn validate_typed_payload(rows: &[RebuildHoleRecordSnapshot]) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(rows.len());
    if rows.iter().any(|row| {
        row.object_id.0 == 0
            || row.rebuild_spawner_id.is_some_and(|id| id.0 == 0)
            || row.rebuild_worker_id.is_some_and(|id| id.0 == 0)
            || row.rebuild_reconstructing_id.is_some_and(|id| id.0 == 0)
            || !seen.insert(row.object_id)
    }) {
        return Err(corrupted("RHBH invalid or duplicate rebuild-hole Object"));
    }
    Ok(())
}

fn apply_payload(game_logic: &mut GameLogic, rows: Vec<RebuildHoleRecordSnapshot>) {
    for entry in rows {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        object.is_rebuild_hole = entry.is_rebuild_hole;
        object.rebuild_template_name = entry.rebuild_template_name;
        object.rebuild_ready_frame = entry.rebuild_ready_frame;
        object.rebuild_spawner_id = entry.rebuild_spawner_id;
        object.rebuild_worker_id = entry.rebuild_worker_id;
        object.rebuild_reconstructing_id = entry.rebuild_reconstructing_id;
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("rebuild-hole continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn absent_suffix_is_ignored() {
        assert!(
            LifecycleRecords::default()
                .get(RHBH_MAGIC)
                .is_none()
        );
        apply(
            &LifecycleRecords::default(),
            &mut GameLogic::new(),
        )
        .expect("apply");
    }

    #[test]
    fn snapshot_round_trips_rebuild_hole_reconstruction() {
        let mut source = GameLogic::new();
        source
            .templates
            .insert("GLAHole".to_string(), ThingTemplate::new("GLAHole"));
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let hole_id = source
            .create_object("GLAHole", Team::GLA, Vec3::new(40.0, 0.0, 24.0))
            .expect("hole");
        {
            let hole = source.host_object_mut(hole_id).expect("hole");
            hole.is_rebuild_hole = true;
            hole.rebuild_template_name = Some("GLABarracks".to_string());
            hole.rebuild_ready_frame = 780;
            hole.rebuild_spawner_id = Some(ObjectId(11));
            hole.rebuild_worker_id = Some(ObjectId(22));
            hole.rebuild_reconstructing_id = Some(ObjectId(33));
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(RHBH_MAGIC)
                .is_some(),
            "RHBH suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(hole_id).expect("restored hole");
        assert!(loaded.is_rebuild_hole, "hole must stay a rebuild crater");
        assert_eq!(
            loaded.rebuild_template_name.as_deref(),
            Some("GLABarracks"),
            "m_rebuildTemplate must survive load"
        );
        assert_eq!(
            loaded.rebuild_ready_frame, 780,
            "worker-wait / ready frame must survive load"
        );
        assert_eq!(loaded.rebuild_spawner_id, Some(ObjectId(11)));
        assert_eq!(loaded.rebuild_worker_id, Some(ObjectId(22)));
        assert_eq!(loaded.rebuild_reconstructing_id, Some(ObjectId(33)));
    }

    #[test]
    fn typed_rebuild_hole_payload_round_trips_exactly() {
        let rows = vec![RebuildHoleRecordSnapshot {
            object_id: ObjectId(7),
            is_rebuild_hole: true,
            rebuild_template_name: Some("GLABarracks".to_string()),
            rebuild_ready_frame: 780,
            rebuild_spawner_id: Some(ObjectId(11)),
            rebuild_worker_id: None,
            rebuild_reconstructing_id: Some(ObjectId(33)),
        }];
        let encoded = bincode_legacy::serialize(&rows).unwrap();
        let restored: Vec<RebuildHoleRecordSnapshot> = bincode_legacy::deserialize(&encoded).unwrap();
        assert_eq!(restored, rows);
    }

    #[test]
    fn malformed_typed_rebuild_hole_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source
            .templates
            .insert("GLAHole".to_string(), ThingTemplate::new("GLAHole"));
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let hole_id = source
            .create_object("GLAHole", Team::GLA, Vec3::ZERO)
            .unwrap();
        source.host_object_mut(hole_id).unwrap().is_rebuild_hole = true;
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let record = snapshot.lifecycle_records.rebuild_holes.as_mut().unwrap();
        let LifecycleRecordPayload::RebuildHoles(rows) = &mut record.payload else {
            panic!("schema-73 RHBH payload must be typed rows");
        };
        rows[0].rebuild_worker_id = Some(ObjectId(0));
        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("invalid or duplicate rebuild-hole Object"),
            "{error}"
        );
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }

    #[test]
    fn rebuild_hole_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::RebuildHoles(vec![
            RebuildHoleRecordSnapshot {
                object_id: ObjectId(7),
                is_rebuild_hole: true,
                rebuild_template_name: None,
                rebuild_ready_frame: 0,
                rebuild_spawner_id: None,
                rebuild_worker_id: None,
                rebuild_reconstructing_id: None,
            },
        ]);
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic RHBH payload on CPRJ must be rejected"),
            Err(error) => error,
        };
        assert!(
            error
                .to_string()
                .contains("semantic payload on the wrong record"),
            "{error}"
        );
    }

}
