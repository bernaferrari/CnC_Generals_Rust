use generals_game_domain::primitives::MAX_COMMANDS_PER_SET;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlBarSlotOverride {
    pub command_set: String,
    pub slot: u8,
    pub button: Option<String>,
}

/// A missing slot keeps the authored button. A present empty slot removes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ControlBarOverrides(BTreeMap<String, BTreeMap<u8, Option<String>>>);

impl ControlBarOverrides {
    pub fn set_button(&mut self, set: &str, slot: i32, button: Option<&str>) {
        if let Some(slot) = command_slot(slot) {
            self.0
                .entry(set.to_owned())
                .or_default()
                .insert(slot, button.map(str::to_owned));
        }
    }

    pub fn button(&self, set: &str, slot: i32) -> Option<Option<&str>> {
        self.0
            .get(set)?
            .get(&command_slot(slot)?)
            .map(Option::as_deref)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn snapshot(&self) -> Vec<ControlBarSlotOverride> {
        let mut records = Vec::new();
        for (command_set, slots) in &self.0 {
            for (&slot, button) in slots {
                records.push(ControlBarSlotOverride {
                    command_set: command_set.clone(),
                    slot,
                    button: button.clone(),
                });
            }
        }
        records
    }

    pub fn from_snapshot(records: &[ControlBarSlotOverride]) -> Result<Self, &'static str> {
        let mut overrides = Self::default();
        for record in records {
            let slot = command_slot(i32::from(record.slot)).ok_or("invalid command bar slot")?;
            let slots = overrides.0.entry(record.command_set.clone()).or_default();
            if slots.insert(slot, record.button.clone()).is_some() {
                return Err("duplicate command bar slot override");
            }
        }
        Ok(overrides)
    }
}

fn command_slot(slot: i32) -> Option<u8> {
    u8::try_from(slot)
        .ok()
        .filter(|slot| usize::from(*slot) < MAX_COMMANDS_PER_SET)
}

/// Script overrides retained by one receiving simulation.
#[derive(Default)]
pub struct CommandOverrides {
    buildability: BTreeMap<String, i32>,
    buttons: ControlBarOverrides,
}

impl CommandOverrides {
    pub fn set_buildability(&mut self, template: &str, status: i32) {
        self.buildability.insert(template.to_string(), status);
    }

    pub fn buildability(&self, template: &str) -> Option<i32> {
        self.buildability.get(template).copied()
    }

    pub fn set_button(&mut self, set: &str, slot: i32, button: Option<&str>) {
        self.buttons.set_button(set, slot, button);
    }

    pub fn button(&self, set: &str, slot: i32) -> Option<Option<&str>> {
        self.buttons.button(set, slot)
    }

    pub fn buttons(&self) -> &ControlBarOverrides {
        &self.buttons
    }

    pub fn snapshot_buildability(&self) -> Vec<(String, i32)> {
        self.buildability
            .iter()
            .map(|(key, value)| (key.clone(), *value))
            .collect()
    }

    pub fn restore_buildability(&mut self, entries: Vec<(String, i32)>) {
        self.buildability = entries.into_iter().collect();
    }

    pub fn restore_buttons(&mut self, overrides: ControlBarOverrides) {
        self.buttons = overrides;
    }

    pub fn clear(&mut self) {
        self.buildability.clear();
        self.buttons.clear();
    }
}
