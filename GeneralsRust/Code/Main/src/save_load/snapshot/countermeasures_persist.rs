//! Save the aircraft continuation and the world-owned flare spawn queue.

use crate::game_logic::ObjectId;
use crate::game_logic::host_countermeasures::{
    HostCountermeasuresRegistry, HostCountermeasuresState, PendingCountermeasureFlareSpawn,
};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CountermeasuresSnapshot {
    aircraft: Vec<(ObjectId, HostCountermeasuresState)>,
    pending_flares: Vec<PendingCountermeasureFlareSpawn>,
}

impl CountermeasuresSnapshot {
    pub(super) fn capture(registry: &HostCountermeasuresRegistry) -> SaveLoadResult<Self> {
        let snapshot = Self {
            aircraft: registry
                .aircraft_ids()
                .into_iter()
                .filter_map(|id| registry.get(id).cloned().map(|state| (id, state)))
                .collect(),
            pending_flares: registry.pending_flare_spawns().to_vec(),
        };
        snapshot.validate()?;
        Ok(snapshot)
    }

    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        let mut aircraft = HashSet::with_capacity(self.aircraft.len());
        for (id, _) in &self.aircraft {
            if !aircraft.insert(*id) {
                return Err(SaveLoadError::Corrupted(
                    "duplicate countermeasures aircraft".into(),
                ));
            }
        }
        let mut flares = HashSet::with_capacity(self.pending_flares.len());
        for row in &self.pending_flares {
            if !flares.insert((row.aircraft_id, row.frame, row.volley_index)) {
                return Err(SaveLoadError::Corrupted(
                    "duplicate pending countermeasure flare".into(),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn apply(&self, registry: &mut HostCountermeasuresRegistry) {
        registry.clear();
        for (id, state) in &self.aircraft {
            registry.restore_state(*id, state.clone());
        }
        registry.restore_pending_flare_spawns(self.pending_flares.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_countermeasure_continuations_are_rejected() {
        let id = ObjectId(7);
        let state = HostCountermeasuresState::full_load();
        let mut snapshot = CountermeasuresSnapshot {
            aircraft: vec![(id, state.clone()), (id, state)],
            pending_flares: Vec::new(),
        };
        assert!(snapshot.validate().is_err());

        snapshot.aircraft.pop();
        let flare = PendingCountermeasureFlareSpawn {
            aircraft_id: id,
            frame: 40,
            volley_index: 1,
        };
        snapshot.pending_flares = vec![flare.clone(), flare];
        assert!(snapshot.validate().is_err());
    }

    #[test]
    fn empty_continuation_clears_the_receiving_registry() {
        let id = ObjectId(7);
        let mut receiving = HostCountermeasuresRegistry::new();
        receiving.ensure(id);
        receiving.restore_pending_flare_spawns(vec![PendingCountermeasureFlareSpawn {
            aircraft_id: id,
            frame: 40,
            volley_index: 1,
        }]);
        CountermeasuresSnapshot::default().apply(&mut receiving);
        assert!(receiving.aircraft_ids().is_empty());
        assert!(receiving.pending_flare_spawns().is_empty());
    }
}
