/*
**  Command & Conquer Generals Zero Hour(tm)
**  Client-side beacon visual/state tracking.
**
**  The original C++ GameClient reacted to beacon placement/removal commands
**  immediately so the HUD, EVA, and radar could respond without waiting for
**  round‑trip confirmation.  This module mirrors that behaviour by keeping a
**  lightweight cache of active beacon markers plus a queue of notifications
**  that the UI layer can consume every frame.
*/

use crate::message_stream::game_message::Coord3D;
use log::{info, warn};

/// Matches the fuzzy comparison used by GameLogic when pairing commands with
/// already-active beacons.  Using the same tolerance keeps the client-side UI
/// aligned with the authoritative simulation.
pub(crate) const BEACON_MATCH_THRESHOLD: f32 = 3.0;

#[derive(Debug, Clone)]
pub struct BeaconMarker {
    pub player_id: i32,
    pub position: Coord3D,
    pub text: Option<String>,
}

#[derive(Debug, Clone)]
pub enum BeaconNotification {
    Placed(BeaconMarker),
    Removed {
        player_id: i32,
        position: Coord3D,
    },
    TextUpdated {
        player_id: i32,
        position: Coord3D,
        text: String,
    },
}

#[derive(Default)]
pub struct BeaconDisplayState {
    markers: Vec<BeaconMarker>,
    pending: Vec<BeaconNotification>,
    residual_last_action: u8,
    residual_marker_count: usize,
}

impl BeaconDisplayState {
    fn place(&mut self, marker: BeaconMarker) {
        if let Some(index) = self.find_marker_index(marker.player_id, &marker.position) {
            self.markers.remove(index);
        }

        self.pending
            .push(BeaconNotification::Placed(marker.clone()));
        self.markers.push(marker);
    }

    fn remove(&mut self, player_id: i32, position: &Coord3D) {
        if let Some(index) = self.find_marker_index(player_id, position) {
            let removed = self.markers.remove(index);
            self.pending.push(BeaconNotification::Removed {
                player_id,
                position: removed.position,
            });
        } else {
            warn!(
                "Unable to remove beacon for player {} near ({:.1}, {:.1}, {:.1})",
                player_id, position.x, position.y, position.z
            );
        }
    }

    fn find_marker_index(&self, player_id: i32, position: &Coord3D) -> Option<usize> {
        self.markers.iter().position(|marker| {
            marker.player_id == player_id
                && distance(&marker.position, position) <= BEACON_MATCH_THRESHOLD
        })
    }

    fn drain_notifications(&mut self) -> Vec<BeaconNotification> {
        std::mem::take(&mut self.pending)
    }
}

fn distance(a: &Coord3D, b: &Coord3D) -> f32 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    let dz = a.z - b.z;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

pub fn drain_notifications(state: &mut BeaconDisplayState) -> Vec<BeaconNotification> {
    state.drain_notifications()
}

/// Residual: last Beacon display action requested by residual peels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ResidualBeaconAction {
    None = 0,
    Place = 1,
    Remove = 2,
    Text = 3,
    Drain = 4,
}

#[cfg(test)]
mod tests {
    use super::*;
}
