use generals_game_domain::primitives::MAX_COMMANDS_PER_SET;
use std::collections::{BTreeMap, HashMap};

/// A missing slot keeps the authored button. A present empty slot removes it.
pub type ControlBarOverrides = HashMap<String, Option<String>>;

/// GameLogic.cpp stores the slot prefix followed by the CommandSet name.
pub fn control_bar_override_key(set: &str, slot: i32) -> Option<String> {
    if !(0..MAX_COMMANDS_PER_SET as i32).contains(&slot) {
        return None;
    }
    Some(format!(
        "{}{set}",
        char::from_u32('0' as u32 + slot as u32)?
    ))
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
        if let Some(key) = control_bar_override_key(set, slot) {
            self.buttons.insert(key, button.map(str::to_string));
        }
    }

    pub fn button(&self, set: &str, slot: i32) -> Option<Option<&str>> {
        self.buttons
            .get(&control_bar_override_key(set, slot)?)
            .map(|value| value.as_deref())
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

    pub fn snapshot_buttons(&self) -> Vec<(String, Option<String>)> {
        let mut entries: Vec<_> = self
            .buttons
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries
    }

    pub fn restore_buildability(&mut self, entries: Vec<(String, i32)>) {
        self.buildability = entries.into_iter().collect();
    }

    pub fn restore_buttons(&mut self, entries: Vec<(String, Option<String>)>) {
        self.buttons = entries.into_iter().collect();
    }

    pub fn clear(&mut self) {
        self.buildability.clear();
        self.buttons.clear();
    }
}
