//! Validate the ordered factory requests against the saved aircraft roster.

use super::WorldSnapshot;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use std::collections::HashSet;

impl WorldSnapshot {
    pub(super) fn validate_pending_countermeasure_flares(&self) -> SaveLoadResult<()> {
        let mut seen = HashSet::with_capacity(self.pending_countermeasure_flares.len());
        for request in &self.pending_countermeasure_flares {
            if !self
                .objects
                .get(&request.aircraft_id)
                .is_some_and(|aircraft| aircraft.aircraft_countermeasures.is_some())
            {
                return Err(SaveLoadError::Corrupted(
                    "pending countermeasure flare has no saved aircraft continuation".into(),
                ));
            }
            if !seen.insert((request.aircraft_id, request.frame, request.volley_index)) {
                return Err(SaveLoadError::Corrupted(
                    "duplicate pending countermeasure flare".into(),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;
    use generals_sim::combat::countermeasures::{
        AircraftCountermeasures, PendingCountermeasureFlareSpawn,
    };

    #[test]
    fn pending_flares_require_a_unique_request_and_an_aircraft_continuation() {
        let mut snapshot = WorldSnapshot::default();
        let id = ObjectId(7);
        let request = PendingCountermeasureFlareSpawn {
            aircraft_id: id,
            frame: 40,
            volley_index: 1,
        };
        snapshot.pending_countermeasure_flares.push(request.clone());
        assert!(snapshot.validate_pending_countermeasure_flares().is_err());
        let mut aircraft = super::super::test_snapshot_defaults::default_object_snapshot();
        aircraft.id = id;
        aircraft.aircraft_countermeasures = Some(AircraftCountermeasures::full_load());
        snapshot.objects.insert(id, aircraft);
        assert!(snapshot.validate_pending_countermeasure_flares().is_ok());
        snapshot.pending_countermeasure_flares.push(request);
        assert!(snapshot.validate_pending_countermeasure_flares().is_err());
    }
}
