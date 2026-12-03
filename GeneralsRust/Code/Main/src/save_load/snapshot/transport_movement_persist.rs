//! Receiving transport state and temporary movement continuation in OXOB v15.
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct TransportMovementPersist {
    pub(super) object_id: u32,
    pub(super) state: Option<crate::game_logic::host_transport_return::TransportReturnState>,
    pub(super) temporary_move_frames: u32,
    pub(super) temporary_move_saved_dest: Option<glam::Vec3>,
    pub(super) temporary_move_saved_path_goal: Option<glam::Vec3>,
    pub(super) pending_evacuate: bool,
    pub(super) pending_exit: bool,
    pub(super) pending_stream: bool,
}

pub(super) fn capture(game_logic: &GameLogic) -> Vec<TransportMovementPersist> {
    game_logic
        .host_objects()
        .registered()
        .map(|(id, object)| {
            let (temporary_move_frames, temporary_move_saved_dest, temporary_move_saved_path_goal) =
                temporary_projection(object, game_logic.get_frame());
            TransportMovementPersist {
                object_id: id.0,
                state: object.transport_return_state,
                temporary_move_frames,
                temporary_move_saved_dest,
                temporary_move_saved_path_goal,
                pending_evacuate: object.pending_evacuate_on_stop,
                pending_exit: object.pending_exit_after_evacuate,
                pending_stream: object.pending_stream_exit,
            }
        })
        .collect()
}

pub(super) fn validate(
    game_logic: &GameLogic,
    records: &[TransportMovementPersist],
) -> SaveLoadResult<()> {
    use crate::game_logic::host_transport_return::TransportReturnState;
    let mut ids = std::collections::HashSet::new();
    for entry in records {
        let finite_state = match entry.state {
            Some(TransportReturnState::MoveAndEvacuate { origin })
            | Some(TransportReturnState::MoveAndDelete { origin, .. }) => origin.is_finite(),
            Some(TransportReturnState::TemporaryMove {
                origin,
                parent_goal,
                ..
            }) => origin.is_finite() && parent_goal.is_finite(),
            None => true,
        };
        let temporary_consistent = match entry.state {
            Some(TransportReturnState::TemporaryMove { .. }) => {
                entry.temporary_move_frames <= 601
                    && (entry.temporary_move_frames == 0
                        || entry.temporary_move_saved_dest.is_some())
            }
            Some(_) => entry.temporary_move_frames == 0,
            None => entry.temporary_move_frames <= 601,
        };

        if !ids.insert(entry.object_id)
            || game_logic.host_object(ObjectId(entry.object_id)).is_none()
            || !finite_state
            || !temporary_consistent
            || entry
                .temporary_move_saved_dest
                .is_some_and(|value| !value.is_finite())
            || entry
                .temporary_move_saved_path_goal
                .is_some_and(|value| !value.is_finite())
        {
            return Err(SaveLoadError::Corrupted(
                "invalid saved transport movement owner/state".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn reset(game_logic: &mut GameLogic) {
    for object in game_logic.host_objects_mut().registered_values_mut() {
        object.transport_return_state = None;

        object.pending_evacuate_on_stop = false;
        object.pending_exit_after_evacuate = false;
        object.pending_stream_exit = false;
    }
}

pub(super) fn apply(game_logic: &mut GameLogic, records: &[TransportMovementPersist]) {
    for entry in records {
        if let Some(object) = game_logic
            .host_objects_mut()
            .get_mut(&ObjectId(entry.object_id))
        {
            object.transport_return_state = entry.state;

            object.pending_evacuate_on_stop = entry.pending_evacuate;
            object.pending_exit_after_evacuate = entry.pending_exit;
            object.pending_stream_exit = entry.pending_stream;
        }
    }
}

fn temporary_projection(
    object: &crate::game_logic::Object,
    frame: u32,
) -> (u32, Option<glam::Vec3>, Option<glam::Vec3>) {
    match object.unit_ai_runtime.temporary_move() {
        Some(value) => (
            if frame <= value.deadline {
                (value.deadline - frame).saturating_add(1)
            } else {
                0
            },
            value.saved_destination,
            value.saved_path_goal,
        ),
        None => (0, None, None),
    }
}

pub(super) fn validate_base_ai_projection_after_restore(
    game_logic: &GameLogic,
    records: &[TransportMovementPersist],
) -> SaveLoadResult<()> {
    for entry in records {
        let object = game_logic
            .host_object(ObjectId(entry.object_id))
            .ok_or_else(|| SaveLoadError::Corrupted("missing transport projection owner".into()))?;
        let expected = temporary_projection(object, game_logic.get_frame());
        if expected
            != (
                entry.temporary_move_frames,
                entry.temporary_move_saved_dest,
                entry.temporary_move_saved_path_goal,
            )
        {
            return Err(SaveLoadError::Corrupted(
                "transport temporary projection disagrees with native14 owner".into(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_transport_return::TransportReturnState;
    use crate::game_logic::{Team, ThingTemplate};

    #[test]
    fn temporary_record_requires_actual_marker_and_completed_exit_shape() {
        let mut world = GameLogic::new();
        world.templates.insert(
            "TransportCodecOwner".into(),
            ThingTemplate::new("TransportCodecOwner"),
        );
        let id = world
            .create_object("TransportCodecOwner", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let mut records = capture(&world);
        records[0].state = Some(TransportReturnState::TemporaryMove {
            origin: glam::Vec3::ZERO,
            returning: false,
            append_goal: false,
            parent_goal: glam::Vec3::X,
        });
        records[0].temporary_move_frames = 601;
        assert!(
            validate(&world, &records).is_err(),
            "active temporary state without saved parent goal is corrupt"
        );
        records[0].temporary_move_saved_dest = Some(glam::Vec3::X);
        assert!(validate(&world, &records).is_ok());
        records[0].temporary_move_frames = 0;
        assert!(
            validate(&world, &records).is_ok(),
            "expired owner can await its source callback"
        );
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&world)
            .unwrap();
        assert!(
            validate_base_ai_projection_before_restore(&records, &snapshot).is_err(),
            "forged expired projection disagrees with the actual native14 owner"
        );
        records[0].temporary_move_saved_dest = None;
        assert!(
            validate(&world, &records).is_ok(),
            "real completed exit may await its parent callback"
        );
        records[0].state = Some(TransportReturnState::MoveAndDelete {
            origin: glam::Vec3::ZERO,
            append_goal: false,
        });
        records[0].temporary_move_frames = 1;
        assert!(validate(&world, &records).is_err());
        use super::super::{LifecycleRecordPayload, ObjectXferRecordSnapshot};
        let mut record = super::super::capture_record(&world).unwrap().unwrap();
        let LifecycleRecordPayload::ObjectXfer(ObjectXferRecordSnapshot::V28(wire)) =
            &mut record.payload
        else {
            panic!("the current save must capture the full typed object record");
        };
        wire.prior.transport = records;
        assert!(
            super::super::restore_test_record(Some(record), &mut world).is_err(),
            "actual decoder rejects the malformed continuation before receiving mutation"
        );
        assert!(
            world
                .host_object(id)
                .unwrap()
                .transport_return_state
                .is_none()
        );
    }
}

pub(super) fn validate_base_ai_projection_before_restore(
    records: &[TransportMovementPersist],
    snapshot: &crate::save_load::snapshot::WorldSnapshot,
) -> SaveLoadResult<()> {
    for entry in records {
        let saved = snapshot
            .objects
            .get(&ObjectId(entry.object_id))
            .ok_or_else(|| SaveLoadError::Corrupted("missing detached temporary owner".into()))?;
        let control = match saved.modules.get("ReceivingBaseAI") {
            Some(crate::save_load::snapshot::ModuleSnapshot::BaseAi(owner)) => owner.continuation(),
            _ => {
                return Err(SaveLoadError::Corrupted(
                    "missing detached BaseAI capsule".into(),
                ));
            }
        };
        let frame = snapshot.frame_number as u32;
        let expected = match control.and_then(|control| control.temporary_move()) {
            Some(value) => (
                if frame <= value.deadline {
                    (value.deadline - frame).saturating_add(1)
                } else {
                    0
                },
                value.saved_destination,
                value.saved_path_goal,
            ),
            None => (0, None, None),
        };
        if expected
            != (
                entry.temporary_move_frames,
                entry.temporary_move_saved_dest,
                entry.temporary_move_saved_path_goal,
            )
        {
            return Err(SaveLoadError::Corrupted(
                "detached temporary projection disagrees with native14 owner".into(),
            ));
        }
    }
    Ok(())
}
