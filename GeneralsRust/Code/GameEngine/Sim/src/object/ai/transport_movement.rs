//! Scripted move-and-evacuate and move-and-delete continuations.

use super::UnitAiRuntime;
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TransportReturnState {
    MoveAndEvacuate {
        origin: Vec3,
    },
    MoveAndDelete {
        origin: Vec3,
        append_goal: bool,
    },
    TemporaryMove {
        origin: Vec3,
        returning: bool,
        append_goal: bool,
        parent_goal: Vec3,
    },
}

impl TransportReturnState {
    /// A temporary AI move suspends the current return order.
    pub fn suspend(self, requested_destination: Option<Vec3>) -> Self {
        match self {
            Self::MoveAndEvacuate { origin } => Self::TemporaryMove {
                origin,
                returning: false,
                append_goal: false,
                parent_goal: requested_destination.unwrap_or(origin),
            },
            Self::MoveAndDelete {
                origin,
                append_goal,
            } => Self::TemporaryMove {
                origin,
                returning: true,
                append_goal,
                parent_goal: origin,
            },
            Self::TemporaryMove { .. } => self,
        }
    }

    /// Restore the suspended order and its goal after the temporary move exits.
    pub fn resume(self) -> Option<(Self, Vec3)> {
        let Self::TemporaryMove {
            origin,
            returning,
            append_goal,
            parent_goal,
        } = self
        else {
            return None;
        };
        let parent = if returning {
            Self::MoveAndDelete {
                origin,
                append_goal,
            }
        } else {
            Self::MoveAndEvacuate { origin }
        };
        Some((parent, parent_goal))
    }
}

/// Saved on its Object. Temporary-move timing and destinations remain in BaseAI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct TransportMovement {
    pub state: Option<TransportReturnState>,
    pub pending_evacuate: bool,
    pub pending_exit: bool,
    /// Riders already ordered out can stream one per ExitDelay while moving.
    pub pending_stream: bool,
    /// C++ AIMoveAndEvacuateState::update activates the object's team when
    /// movement completes and evacuation begins.  Direct evacuate/combat-drop
    /// commands do not carry this continuation.
    #[serde(default)]
    pub activate_team_on_evacuate: bool,
}

impl UnitAiRuntime {
    pub fn transport_movement(&self) -> TransportMovement {
        self.transport_movement
            .as_deref()
            .copied()
            .unwrap_or_default()
    }

    pub fn saved_transport_movement(&self) -> Option<TransportMovement> {
        self.transport_movement.as_deref().copied()
    }

    pub fn set_transport_movement(&mut self, movement: TransportMovement) {
        if movement == TransportMovement::default() {
            self.transport_movement = None;
        } else if let Some(active) = &mut self.transport_movement {
            **active = movement;
        } else {
            self.transport_movement = Some(Box::new(movement));
        }
    }

    pub fn update_transport_movement(&mut self, update: impl FnOnce(&mut TransportMovement)) {
        let mut movement = self.transport_movement();
        update(&mut movement);
        self.set_transport_movement(movement);
    }

    /// Admission restarts base AI control. Scripted transport orders formerly
    /// belonged to the Object fields and remain attached to the admitted value.
    pub fn reset_control_for_admission(&mut self, auto_acquire: bool) {
        let transport_movement = self.transport_movement.take();
        *self = Self::with_auto_acquire(auto_acquire);
        self.transport_movement = transport_movement;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_movement_is_sparse_and_retained_when_base_control_restarts() {
        let mut ai = UnitAiRuntime::default();
        assert!(ai.saved_transport_movement().is_none());
        let state = TransportReturnState::MoveAndDelete {
            origin: Vec3::X,
            append_goal: true,
        };
        ai.update_transport_movement(|movement| {
            movement.state = Some(state.suspend(None));
            movement.pending_stream = true;
        });
        let mut copy = ai.clone();
        copy.reset_control_for_admission(false);
        assert_eq!(copy.transport_movement(), ai.transport_movement());
        assert_eq!(
            copy.transport_movement().state.unwrap().resume(),
            Some((state, Vec3::X))
        );
        copy.set_transport_movement(TransportMovement::default());
        assert!(copy.saved_transport_movement().is_none());
        assert!(ai.transport_movement().pending_stream);
    }
}
