//! ParkingPlaceBehavior runway reservations and the takeoff queue.

use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// One C++ RunwayInfo reservation, separate from its geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunwaySlot<Id = ObjectId> {
    pub occupant: Option<Id>,
    pub next_takeoff: Option<Id>,
    pub was_in_line: bool,
}

impl<Id> Default for RunwaySlot<Id> {
    fn default() -> Self {
        Self {
            occupant: None,
            next_takeoff: None,
            was_in_line: false,
        }
    }
}

impl<Id: Copy + Eq> RunwaySlot<Id> {
    /// A waiting takeoff request does not hold the runway until promoted.
    pub fn reserve(&mut self, aircraft: Id, for_landing: bool) -> bool {
        if self.occupant == Some(aircraft) {
            return true;
        }
        if self.occupant.is_none() {
            self.occupant = Some(aircraft);
            self.was_in_line = self.next_takeoff == Some(aircraft);
            if self.was_in_line {
                self.next_takeoff = None;
            }
            return true;
        }
        if !for_landing && self.next_takeoff.is_none() {
            self.next_takeoff = Some(aircraft);
        }
        false
    }

    pub fn release(&mut self, aircraft: Id) {
        if self.occupant == Some(aircraft) {
            self.occupant = None;
            self.was_in_line = false;
        }
        if self.next_takeoff == Some(aircraft) {
            self.next_takeoff = None;
        }
    }

    pub fn complete_reservation(&mut self, promote_waiter: bool) {
        self.occupant = self.next_takeoff.take().filter(|_| promote_waiter);
        self.was_in_line = self.occupant.is_some();
    }

    pub fn purge_dead(&mut self, mut live: impl FnMut(Id) -> bool) {
        if self.occupant.is_some_and(|id| !live(id)) {
            self.occupant = None;
            self.was_in_line = false;
        }
        if self.next_takeoff.is_some_and(|id| !live(id)) {
            self.next_takeoff = None;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AirfieldRunwayReservations {
    pub airfield_id: ObjectId,
    pub slots: Vec<RunwaySlot>,
}

/// Land runways owned by one receiving simulation.
#[derive(Default)]
pub struct AirfieldRunways(BTreeMap<ObjectId, Vec<RunwaySlot>>);

impl AirfieldRunways {
    pub fn ensure_layout(&mut self, airfield: ObjectId, runways: usize) {
        self.0
            .entry(airfield)
            .or_default()
            .resize(runways, RunwaySlot::default());
    }

    pub fn ids(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.0.keys().copied()
    }

    pub fn slots(&self, airfield: ObjectId) -> &[RunwaySlot] {
        self.0.get(&airfield).map_or(&[], Vec::as_slice)
    }

    pub fn slots_mut(&mut self, airfield: ObjectId) -> &mut [RunwaySlot] {
        self.0.get_mut(&airfield).map_or(&mut [], Vec::as_mut_slice)
    }

    pub fn release_aircraft(&mut self, aircraft: ObjectId) {
        for slot in self.0.values_mut().flatten() {
            slot.release(aircraft);
        }
    }

    pub fn transfer_to_next(&mut self, holder: ObjectId) {
        for slots in self.0.values_mut() {
            if let Some(slot) = slots.iter_mut().find(|slot| slot.occupant == Some(holder)) {
                if slot.next_takeoff.is_some() {
                    slot.complete_reservation(true);
                }
            }
        }
    }

    pub fn remove(&mut self, airfield: ObjectId) {
        self.0.remove(&airfield);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn snapshot(&self) -> Vec<AirfieldRunwayReservations> {
        self.0
            .iter()
            .map(|(&airfield_id, slots)| AirfieldRunwayReservations {
                airfield_id,
                slots: slots.clone(),
            })
            .collect()
    }

    pub fn validate_snapshot(rows: &[AirfieldRunwayReservations]) -> bool {
        let mut airfields = HashSet::with_capacity(rows.len());
        rows.iter().all(|row| {
            row.airfield_id.0 != 0
                && airfields.insert(row.airfield_id)
                && !row.slots.is_empty()
                && row.slots.iter().all(|slot| {
                    slot.occupant.is_none_or(|id| id.0 != 0)
                        && slot.next_takeoff.is_none_or(|id| id.0 != 0)
                        && (!slot.was_in_line || slot.occupant.is_some())
                        && (slot.next_takeoff.is_none() || slot.next_takeoff != slot.occupant)
                })
        })
    }

    pub fn restore(&mut self, rows: &[AirfieldRunwayReservations]) {
        self.0 = rows
            .iter()
            .map(|row| (row.airfield_id, row.slots.clone()))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_takeoff_and_landing_follow_the_runway_holder() {
        let airfield = ObjectId(1);
        let holder = ObjectId(2);
        let landing = ObjectId(3);
        let queued = ObjectId(4);
        let mut runways = AirfieldRunways::default();
        runways.ensure_layout(airfield, 1);
        let slot = &mut runways.slots_mut(airfield)[0];
        assert!(slot.reserve(holder, false));
        assert!(!slot.reserve(landing, true));
        assert_eq!(slot.next_takeoff, None);
        assert!(!slot.reserve(queued, false));
        assert_eq!(slot.next_takeoff, Some(queued));

        let snapshot = runways.snapshot();
        assert!(AirfieldRunways::validate_snapshot(&snapshot));
        let mut restored = AirfieldRunways::default();
        restored.restore(&snapshot);
        restored.transfer_to_next(holder);
        let slot = restored.slots(airfield)[0];
        assert_eq!(slot.occupant, Some(queued));
        assert_eq!(slot.next_takeoff, None);
        assert!(slot.was_in_line);
        assert_eq!(runways.snapshot(), snapshot);
        restored.release_aircraft(queued);
        assert_eq!(restored.slots(airfield)[0], RunwaySlot::default());
    }

    #[test]
    fn snapshot_rejects_duplicate_owners_and_orphaned_queue_flags() {
        let field = AirfieldRunwayReservations {
            airfield_id: ObjectId(1),
            slots: vec![RunwaySlot::default()],
        };
        assert!(!AirfieldRunways::validate_snapshot(&[
            field.clone(),
            field.clone()
        ]));
        let mut field = field;
        field.slots[0].was_in_line = true;
        assert!(!AirfieldRunways::validate_snapshot(&[field]));
    }
}
