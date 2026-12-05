//! ParkingPlaceBehavior stalls shared by the simulation and legacy module.

use std::collections::{HashMap, HashSet};

use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};

/// A stall can hold an aircraft or be reserved for a pending production exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParkingSlot<Id = ObjectId> {
    pub object_id: Option<Id>,
    pub reserved_for_exit: bool,
}

impl<Id> Default for ParkingSlot<Id> {
    fn default() -> Self {
        Self {
            object_id: None,
            reserved_for_exit: false,
        }
    }
}

impl<Id> ParkingSlot<Id> {
    pub fn is_available(&self) -> bool {
        self.object_id.is_none() && !self.reserved_for_exit
    }

    pub fn is_exit_reserved(&self) -> bool {
        self.object_id.is_none() && self.reserved_for_exit
    }

    pub fn assign_aircraft(&mut self, aircraft: Id) {
        self.object_id = Some(aircraft);
        self.reserved_for_exit = false;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AirfieldParkingReservations {
    pub airfield_id: ObjectId,
    pub spaces: Vec<ParkingSlot>,
}

/// World-scoped stalls. Geometry, callbacks and the aircraft's own producer
/// identity remain with their native owners.
#[derive(Debug, Default)]
pub struct AirfieldParking {
    fields: HashMap<ObjectId, Vec<ParkingSlot>>,
}

impl AirfieldParking {
    pub fn stalls(&self, airfield: ObjectId) -> Option<&[ParkingSlot]> {
        self.fields.get(&airfield).map(Vec::as_slice)
    }

    pub fn stall_index(&self, airfield: ObjectId, aircraft: ObjectId) -> Option<usize> {
        self.stalls(airfield)?
            .iter()
            .position(|slot| slot.object_id == Some(aircraft))
    }

    pub fn stalls_mut(&mut self, airfield: ObjectId) -> Option<&mut [ParkingSlot]> {
        self.fields.get_mut(&airfield).map(Vec::as_mut_slice)
    }

    pub fn take_stalls(&mut self, airfield: ObjectId) -> Option<Vec<ParkingSlot>> {
        self.fields.remove(&airfield)
    }

    pub fn install_stalls(&mut self, airfield: ObjectId, spaces: Vec<ParkingSlot>) {
        self.fields.insert(airfield, spaces);
    }

    pub fn ensure_stalls(&mut self, airfield: ObjectId, capacity: usize) {
        self.fields
            .entry(airfield)
            .or_insert_with(|| vec![ParkingSlot::default(); capacity]);
    }

    pub fn release_aircraft(&mut self, aircraft: ObjectId) -> Option<ObjectId> {
        let mut released_from = None;
        for (&airfield, spaces) in &mut self.fields {
            for space in spaces {
                if space.object_id == Some(aircraft) {
                    *space = ParkingSlot::default();
                    released_from = Some(airfield);
                }
            }
        }
        released_from
    }

    pub fn airfields_for_aircraft(
        &self,
        aircraft: ObjectId,
    ) -> impl Iterator<Item = ObjectId> + '_ {
        self.fields.iter().filter_map(move |(&airfield, spaces)| {
            spaces
                .iter()
                .any(|space| space.object_id == Some(aircraft))
                .then_some(airfield)
        })
    }

    pub fn clear(&mut self) {
        self.fields.clear();
    }

    pub fn snapshot(&self) -> Vec<AirfieldParkingReservations> {
        let mut rows: Vec<_> = self
            .fields
            .iter()
            .map(|(&airfield_id, spaces)| AirfieldParkingReservations {
                airfield_id,
                spaces: spaces.clone(),
            })
            .collect();
        rows.sort_by_key(|field| field.airfield_id);
        rows
    }

    pub fn validate_snapshot(rows: &[AirfieldParkingReservations]) -> bool {
        let mut fields = HashSet::with_capacity(rows.len());
        rows.iter().all(|row| {
            let mut aircraft = HashSet::with_capacity(row.spaces.len());
            row.airfield_id.0 != 0
                && fields.insert(row.airfield_id)
                && row.spaces.iter().all(|slot| {
                    slot.object_id.is_none_or(|id| {
                        id.0 != 0 && !slot.reserved_for_exit && aircraft.insert(id)
                    })
                })
        })
    }

    pub fn restore(&mut self, rows: &[AirfieldParkingReservations]) {
        self.fields.clear();
        self.fields
            .extend(rows.iter().map(|row| (row.airfield_id, row.spaces.clone())));
    }
}
