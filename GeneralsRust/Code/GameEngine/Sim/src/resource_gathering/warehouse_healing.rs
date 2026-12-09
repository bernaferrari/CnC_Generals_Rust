//! SupplyWarehouseCripplingBehavior healing deadlines and per-world roster.

use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The two C++ SupplyWarehouseCripplingBehavior frame counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarehouseHealingDeadlines {
    pub healing_suppressed_until_frame: u32,
    pub next_healing_frame: u32,
}

impl WarehouseHealingDeadlines {
    pub fn suppress_until(&mut self, frame: u32) {
        self.healing_suppressed_until_frame = frame;
        self.next_healing_frame = frame;
    }

    fn is_ready(self, frame: u32) -> bool {
        frame >= self.healing_suppressed_until_frame && frame >= self.next_healing_frame
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WarehouseCripplingState {
    /// Last body observation used to distinguish a new hit from saved damage.
    pub last_health: f32,
    pub deadlines: WarehouseHealingDeadlines,
}

impl WarehouseCripplingState {
    pub fn new(last_health: f32, suppressed_until: u32, next_frame: u32) -> Self {
        Self {
            last_health,
            deadlines: WarehouseHealingDeadlines {
                healing_suppressed_until_frame: suppressed_until,
                next_healing_frame: next_frame,
            },
        }
    }

    pub fn next_pulse(
        &mut self,
        frame: u32,
        health: f32,
        max_health: f32,
        rules: WarehouseHealingRules,
    ) -> f32 {
        if health + 0.01 < self.last_health {
            self.deadlines
                .suppress_until(frame.saturating_add(rules.suppression_frames));
        }
        if max_health <= 0.0
            || health >= max_health - f32::EPSILON
            || !self.deadlines.is_ready(frame)
        {
            return 0.0;
        }
        self.deadlines.next_healing_frame = frame.saturating_add(rules.pulse_interval_frames);
        rules.heal_amount
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WarehouseHealingRules {
    pub suppression_frames: u32,
    pub pulse_interval_frames: u32,
    pub heal_amount: f32,
}

/// Healing clocks for the admitted warehouse objects in one simulation.
#[derive(Default)]
pub struct WarehouseHealing(BTreeMap<ObjectId, WarehouseCripplingState>);

impl WarehouseHealing {
    pub fn retain(&mut self, exists: impl Fn(ObjectId) -> bool) {
        self.0.retain(|id, _| exists(*id));
    }

    pub fn remove(&mut self, id: ObjectId) {
        self.0.remove(&id);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn snapshot(&self) -> Vec<(ObjectId, WarehouseCripplingState)> {
        self.0.iter().map(|(&id, &state)| (id, state)).collect()
    }

    pub fn restore(
        &mut self,
        states: impl IntoIterator<Item = (ObjectId, WarehouseCripplingState)>,
    ) {
        self.0 = states.into_iter().collect();
    }

    pub fn next_pulse(
        &mut self,
        id: ObjectId,
        frame: u32,
        health: f32,
        max_health: f32,
        rules: WarehouseHealingRules,
    ) -> f32 {
        self.0
            .entry(id)
            .or_insert_with(|| {
                // First observation below max means damage has already happened.
                let observed_health = if health + 0.01 < max_health {
                    max_health
                } else {
                    health
                };
                WarehouseCripplingState::new(observed_health, u32::MAX, u32::MAX)
            })
            .next_pulse(frame, health, max_health, rules)
    }

    pub fn observe_health(&mut self, id: ObjectId, health: f32) {
        if let Some(state) = self.0.get_mut(&id) {
            state.last_health = health;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warehouse_crippling_heals_after_suppression() {
        let rules = WarehouseHealingRules {
            suppression_frames: 90,
            pulse_interval_frames: 15,
            heal_amount: 5.0,
        };
        let mut clock = WarehouseCripplingState::new(1000.0, 0, 0);
        assert_eq!(clock.next_pulse(10, 200.0, 1000.0, rules), 0.0);
        assert_eq!(clock.deadlines.healing_suppressed_until_frame, 100);
        assert_eq!(clock.deadlines.next_healing_frame, 100);
        clock.last_health = 200.0;
        assert_eq!(clock.next_pulse(99, 200.0, 1000.0, rules), 0.0);
        assert_eq!(clock.next_pulse(100, 200.0, 1000.0, rules), 5.0);
        assert_eq!(clock.deadlines.next_healing_frame, 115);
        clock.last_health = 1000.0;
        assert_eq!(clock.next_pulse(200, 1000.0, 1000.0, rules), 0.0);
    }
}
