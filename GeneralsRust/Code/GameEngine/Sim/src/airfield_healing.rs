//! Regular airfield healing continuations from C++ ParkingPlaceBehavior.
use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const HEAL_RATE_FRAMES: u32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Healee {
    aircraft: ObjectId,
    start_frame: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AirfieldHealing {
    owner: ObjectId,
    healees: Vec<Healee>,
    next_heal_frame: u32,
}

#[derive(Default)]
pub struct AirfieldHealingRoster {
    airfields: HashMap<ObjectId, AirfieldHealing>,
}

impl AirfieldHealingRoster {
    pub fn clear(&mut self) {
        self.airfields.clear();
    }

    pub fn set_healee(&mut self, owner: ObjectId, aircraft: ObjectId, add: bool, frame: u32) {
        if !add {
            self.retain_healees(owner, frame, |id| id != aircraft);
            return;
        }

        let healing = self
            .airfields
            .entry(owner)
            .or_insert_with(|| AirfieldHealing {
                owner,
                healees: Vec::new(),
                next_heal_frame: frame.saturating_add(HEAL_RATE_FRAMES),
            });
        if !healing
            .healees
            .iter()
            .any(|healee| healee.aircraft == aircraft)
        {
            healing.healees.push(Healee {
                aircraft,
                start_frame: frame,
            });
            healing.next_heal_frame = frame.saturating_add(HEAL_RATE_FRAMES);
        }
    }

    pub fn retain_healees(
        &mut self,
        owner: ObjectId,
        frame: u32,
        mut retain: impl FnMut(ObjectId) -> bool,
    ) {
        let Some(healing) = self.airfields.get_mut(&owner) else {
            return;
        };
        let before = healing.healees.len();
        healing.healees.retain(|healee| retain(healee.aircraft));
        if healing.healees.is_empty() {
            self.airfields.remove(&owner);
        } else if healing.healees.len() != before {
            healing.next_heal_frame = frame.saturating_add(HEAL_RATE_FRAMES);
        }
    }

    pub fn owners(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.airfields.keys().copied()
    }

    pub fn registered(&self) -> impl Iterator<Item = (ObjectId, ObjectId)> + '_ {
        self.airfields.values().flat_map(|healing| {
            healing
                .healees
                .iter()
                .map(move |healee| (healing.owner, healee.aircraft))
        })
    }

    pub fn take_due_pulse(&mut self, owner: ObjectId, frame: u32) -> Option<Vec<ObjectId>> {
        let healing = self.airfields.get_mut(&owner)?;
        if frame < healing.next_heal_frame {
            return None;
        }
        healing.next_heal_frame = frame.saturating_add(HEAL_RATE_FRAMES);
        Some(
            healing
                .healees
                .iter()
                .map(|healee| healee.aircraft)
                .collect(),
        )
    }

    pub fn snapshot(&self) -> Vec<AirfieldHealing> {
        let mut rows: Vec<_> = self.airfields.values().cloned().collect();
        rows.sort_unstable_by_key(|healing| healing.owner);
        rows
    }

    pub fn validate_snapshot(rows: &[AirfieldHealing]) -> bool {
        let mut owners = HashSet::new();
        rows.iter().all(|row| {
            let mut aircraft = HashSet::new();
            owners.insert(row.owner)
                && !row.healees.is_empty()
                && row
                    .healees
                    .iter()
                    .all(|healee| aircraft.insert(healee.aircraft))
        })
    }

    pub fn restore_validated(&mut self, rows: &[AirfieldHealing]) {
        self.airfields.clear();
        self.airfields
            .extend(rows.iter().map(|healing| (healing.owner, healing.clone())));
    }
}
