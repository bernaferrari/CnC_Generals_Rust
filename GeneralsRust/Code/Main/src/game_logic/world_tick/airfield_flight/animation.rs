//! Animation layer: hangar door hold-open model state per parking stall.
//!
//! C++ `ParkingPlaceBehavior::reserveSpace/releaseSpace/purgeDead` call
//! `setHoldDoorOpen(ppi->m_door)` for that stall only. Stall index ==
//! ExitDoorType (DOOR_1..4).

use super::*;

/// Desired door holds for the first four stalls: held while a stall is
/// occupied or reserved for an exiting aircraft.
pub(super) fn stall_door_holds(stalls: impl IntoIterator<Item = (bool, bool)>) -> [bool; 4] {
    let mut holds = [false; 4];
    for (i, (occupied, reserved_for_exit)) in stalls.into_iter().enumerate().take(4) {
        holds[i] = occupied || reserved_for_exit;
    }
    holds
}

impl GameLogic {
    pub(in super::super) fn sync_airfield_hangar_doors(&mut self, airfield_id: ObjectId) {
        let holds = stall_door_holds(
            self.logistics.airfields.parking
                .stalls(airfield_id)
                .into_iter()
                .flatten()
                .map(|space| (space.object_id.is_some(), space.reserved_for_exit)),
        );
        let frame = self.timing.frame;
        if let Some(airfield) = self.objects.get_mut(&airfield_id) {
            let count = airfield.production_door_count();
            for (i, held) in holds.into_iter().take(count).enumerate() {
                if airfield.production_door_is_held(i) != held {
                    airfield.set_production_door_hold_open_at(i, held, frame);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::stall_door_holds;

    #[test]
    fn occupied_or_exit_reserved_stalls_hold_their_door() {
        let holds = stall_door_holds([(true, false), (false, false), (false, true)]);
        assert_eq!(holds, [true, false, true, false]);
    }

    #[test]
    fn only_the_four_door_stalls_are_considered() {
        let holds = stall_door_holds([(true, false); 6]);
        assert_eq!(holds, [true; 4]);
    }
}
