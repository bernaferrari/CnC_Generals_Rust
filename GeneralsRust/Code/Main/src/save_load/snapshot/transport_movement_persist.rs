//! Object-owned transport orders. The temporary-move deadline and saved
//! destinations belong to the same Object's BaseAI continuation.

use super::{ModuleSnapshot, WorldSnapshot};
use crate::game_logic::Object;
use crate::game_logic::host_transport_return::TransportReturnState;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct TransportMovementSnapshot {
    pub state: Option<TransportReturnState>,
    pub pending_evacuate: bool,
    pub pending_exit: bool,
    pub pending_stream: bool,
}

impl TransportMovementSnapshot {
    pub(super) fn capture(object: &Object) -> Option<Self> {
        let record = Self {
            state: object.transport_return_state,
            pending_evacuate: object.pending_evacuate_on_stop,
            pending_exit: object.pending_exit_after_evacuate,
            pending_stream: object.pending_stream_exit,
        };
        (record != Self::default()).then_some(record)
    }

    pub(super) fn apply(self, object: &mut Object) {
        object.transport_return_state = self.state;
        object.pending_evacuate_on_stop = self.pending_evacuate;
        object.pending_exit_after_evacuate = self.pending_exit;
        object.pending_stream_exit = self.pending_stream;
    }
}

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
                .transport_return_state
                .is_none()
        );
    }
}
