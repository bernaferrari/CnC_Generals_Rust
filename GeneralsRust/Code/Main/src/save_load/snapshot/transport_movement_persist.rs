//! Object-owned transport orders. The temporary-move deadline and saved
//! destinations belong to the same Object's BaseAI continuation.

use super::{ModuleSnapshot, WorldSnapshot};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::object::ai::TransportReturnState;

pub use generals_sim::object::ai::TransportMovement as TransportMovementSnapshot;

pub(super) fn validate(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    let frame = snapshot.frame_number as u32;
    for object in snapshot.objects.values() {
        let state = object.transport_movement.and_then(|record| record.state);
        let temporary = match object.modules.get("ReceivingBaseAI") {
            Some(ModuleSnapshot::BaseAi(owner)) => owner
                .continuation()
                .and_then(|control| control.temporary_move()),
            _ => None, // Object preflight validates the BaseAI record and key.
        };
        let active_temporary = temporary.filter(|value| frame <= value.deadline);
        if active_temporary.is_some_and(|value| value.deadline - frame >= 601) {
            return Err(SaveLoadError::Corrupted(format!(
                "invalid saved temporary move deadline on Object {}",
                object.id
            )));
        }
        let valid = match state {
            Some(TransportReturnState::MoveAndEvacuate { origin })
            | Some(TransportReturnState::MoveAndDelete { origin, .. }) => {
                origin.is_finite() && active_temporary.is_none()
            }
            Some(TransportReturnState::TemporaryMove {
                origin,
                parent_goal,
                ..
            }) => {
                origin.is_finite()
                    && parent_goal.is_finite()
                    && active_temporary.is_none_or(|value| value.saved_destination.is_some())
            }
            None => true,
        };
        if !valid {
            return Err(SaveLoadError::Corrupted(format!(
                "invalid saved transport movement state on Object {}",
                object.id
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    use crate::save_load::snapshot::SnapshotBuilder;

    #[test]
    fn malformed_object_transport_continuation_is_rejected_before_restore() {
        let mut world = GameLogic::new();
        let name = "TransportSnapshotOwner";
        world
            .templates
            .insert(name.into(), ThingTemplate::new(name));
        let id = world
            .create_object(name, Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let builder = SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&world).unwrap();
        assert!(snapshot.objects[&id].transport_movement.is_none());
        snapshot.objects.get_mut(&id).unwrap().transport_movement =
            Some(TransportMovementSnapshot {
                state: Some(TransportReturnState::MoveAndDelete {
                    origin: glam::Vec3::splat(f32::NAN),
                    append_goal: false,
                }),
                ..Default::default()
            });
        let error = builder
            .restore_from_snapshot(&snapshot, &mut world)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("invalid saved transport movement state")
        );
        assert!(
            world
                .host_object(id)
                .unwrap()
                .transport_movement().state
                .is_none()
        );
    }
}
