//! Persist C++ `RebuildHoleBehavior::xfer` onto the live host.
//!
//! C++ (`RebuildHoleBehavior.cpp:382-456`) writes worker id, reconstructing
//! id, spawner id, worker-wait counter, and the rebuild template name. After
//! load the 20s worker clock and scaffold resume. Live host stores the same
//! values nested under `Object.rebuild_hole` (module presence / template name
//! / ready frame / worker / reconstructing / spawner ids), but
//! `save_load/` had zero coverage — restore rebuilt a fresh Object from the
//! hole template with constructor defaults, so the crater sat forever.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload
//! so older decoders ignore the extra bytes. No world snapshot version bump.

use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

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
) -> SaveLoadResult<Option<Vec<RebuildHoleRecordSnapshot>>> {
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
    Ok(Some(objects))
}

pub(super) fn apply(rows: Option<&[RebuildHoleRecordSnapshot]>, game_logic: &mut GameLogic) {
    apply_payload(game_logic, rows.unwrap_or_default());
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
        if !object.rebuild_hole.present
            && object.rebuild_hole.template_name.is_none()
            && object.rebuild_hole.ready_frame == 0
            && object.rebuild_hole.spawner_id.is_none()
            && object.rebuild_hole.worker_id.is_none()
            && object.rebuild_hole.reconstructing_id.is_none()
        {
            continue;
        }
        objects.push(RebuildHoleRecordSnapshot {
            object_id: id,
            is_rebuild_hole: object.rebuild_hole.present,
            rebuild_template_name: object.rebuild_hole.template_name.clone(),
            rebuild_ready_frame: object.rebuild_hole.ready_frame,
            rebuild_spawner_id: object.rebuild_hole.spawner_id,
            rebuild_worker_id: object.rebuild_hole.worker_id,
            rebuild_reconstructing_id: object.rebuild_hole.reconstructing_id,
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

fn apply_payload(game_logic: &mut GameLogic, rows: &[RebuildHoleRecordSnapshot]) {
    for entry in rows {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        object.rebuild_hole.present = entry.is_rebuild_hole;
        object
            .rebuild_hole
            .template_name
            .clone_from(&entry.rebuild_template_name);
        object.rebuild_hole.ready_frame = entry.rebuild_ready_frame;
        object.rebuild_hole.spawner_id = entry.rebuild_spawner_id;
        object.rebuild_hole.worker_id = entry.rebuild_worker_id;
        object.rebuild_hole.reconstructing_id = entry.rebuild_reconstructing_id;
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
        apply(None, &mut GameLogic::new());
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
            hole.rebuild_hole.present = true;
            hole.rebuild_hole.template_name = Some("GLABarracks".to_string());
            hole.rebuild_hole.ready_frame = 780;
            hole.rebuild_hole.spawner_id = Some(ObjectId(11));
            hole.rebuild_hole.worker_id = Some(ObjectId(22));
            hole.rebuild_hole.reconstructing_id = Some(ObjectId(33));
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.rebuild_holes.is_some(),
            "rebuild_holes rows must be captured"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(hole_id).expect("restored hole");
        assert!(loaded.rebuild_hole.present, "hole must stay a rebuild crater");
        assert_eq!(
            loaded.rebuild_hole.template_name.as_deref(),
            Some("GLABarracks"),
            "m_rebuildTemplate must survive load"
        );
        assert_eq!(
            loaded.rebuild_hole.ready_frame, 780,
            "worker-wait / ready frame must survive load"
        );
        assert_eq!(loaded.rebuild_hole.spawner_id, Some(ObjectId(11)));
        assert_eq!(loaded.rebuild_hole.worker_id, Some(ObjectId(22)));
        assert_eq!(loaded.rebuild_hole.reconstructing_id, Some(ObjectId(33)));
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
        let encoded = generals_save::codec::encode(&rows).unwrap();
        let restored: Vec<RebuildHoleRecordSnapshot> = generals_save::codec::decode_exact(&encoded).unwrap();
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
        source
            .host_object_mut(hole_id)
            .unwrap()
            .rebuild_hole
            .present = true;
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let rows = snapshot.lifecycle_records.rebuild_holes.as_mut().unwrap();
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

}
