//! Continuation of the executing side lists, in ScriptList::xfer order.
use super::{GameLogicError, GameLogicResult, ScriptSlot, SideList, SideScripts};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideScriptContinuation(Vec<Option<List>>);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct List {
    roots: Vec<ScriptState>,
    groups: Vec<GroupState>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct GroupState {
    name: String,
    active: bool,
    children: Vec<ScriptState>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ScriptState {
    name: String,
    active: bool,
    // The original stores the active flag alone. A native save also retains
    // the evaluation deadline so periodic scripts keep their phase.
    evaluate_at: u32,
}

fn capture_scripts(slots: &[ScriptSlot]) -> Vec<ScriptState> {
    slots
        .iter()
        .map(|slot| {
            let script = slot
                .stored()
                .expect("save boundary has no executing scripts");
            ScriptState {
                name: script.get_name().to_owned(),
                active: script.is_active(),
                evaluate_at: script.frame_to_evaluate_at,
            }
        })
        .collect()
}

fn matches_scripts(saved: &[ScriptState], slots: &[ScriptSlot]) -> bool {
    saved.len() == slots.len()
        && saved.iter().zip(slots).all(|(entry, slot)| {
            slot.stored()
                .is_some_and(|script| entry.name == script.get_name())
        })
}

fn restore_scripts(saved: &[ScriptState], slots: &mut [ScriptSlot]) {
    for (entry, slot) in saved.iter().zip(slots) {
        let script = slot.stored_mut().expect("validated script order");
        script.set_active(entry.active);
        script.frame_to_evaluate_at = entry.evaluate_at;
    }
}

impl List {
    fn capture(list: &SideList) -> Self {
        Self {
            roots: capture_scripts(&list.roots),
            groups: list
                .groups
                .iter()
                .map(|group| GroupState {
                    name: group.definition.get_name().to_owned(),
                    active: group.definition.is_active(),
                    children: capture_scripts(&group.scripts),
                })
                .collect(),
        }
    }

    fn matches(&self, list: &SideList) -> bool {
        matches_scripts(&self.roots, &list.roots)
            && self.groups.len() == list.groups.len()
            && self.groups.iter().zip(&list.groups).all(|(entry, group)| {
                entry.name == group.definition.get_name()
                    && matches_scripts(&entry.children, &group.scripts)
            })
    }

    fn restore(&self, list: &mut SideList) {
        restore_scripts(&self.roots, &mut list.roots);
        for (entry, group) in self.groups.iter().zip(&mut list.groups) {
            group.definition.set_active(entry.active);
            restore_scripts(&entry.children, &mut group.scripts);
        }
    }
}

impl SideScripts {
    fn check_save_boundary(&self) -> GameLogicResult<()> {
        if self.executing.get() {
            return Err(GameLogicError::Configuration(
                "side scripts are executing during save or restore".into(),
            ));
        }
        Ok(())
    }

    pub fn capture(&self) -> GameLogicResult<SideScriptContinuation> {
        self.check_save_boundary()?;
        Ok(SideScriptContinuation(
            self.state
                .borrow()
                .lists
                .iter()
                .map(|list| list.as_ref().map(List::capture))
                .collect(),
        ))
    }

    pub fn validate(&self, saved: &SideScriptContinuation) -> GameLogicResult<()> {
        self.check_save_boundary()?;
        let state = self.state.borrow();
        if state.lists.len() != saved.0.len() {
            return Err(GameLogicError::Configuration(
                "saved script slot count differs".into(),
            ));
        }
        for (slot, (saved, live)) in saved.0.iter().zip(&state.lists).enumerate() {
            let valid = match (saved, live) {
                (Some(saved), Some(live)) => saved.matches(live),
                (None, None) => true,
                _ => false,
            };
            if !valid {
                return Err(GameLogicError::Configuration(format!(
                    "saved script layout differs in side slot {slot}"
                )));
            }
        }
        Ok(())
    }

    pub fn restore(&self, saved: &SideScriptContinuation) -> GameLogicResult<()> {
        self.validate(saved)?;
        for (saved, list) in saved.0.iter().zip(&mut self.state.borrow_mut().lists) {
            if let (Some(saved), Some(list)) = (saved, list) {
                saved.restore(list);
            }
        }
        Ok(())
    }
}
