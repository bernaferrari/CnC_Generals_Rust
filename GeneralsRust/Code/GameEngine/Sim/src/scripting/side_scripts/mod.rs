//! Ordered side-script ownership and immediate subroutine dispatch.
//! ScriptEngine.cpp:6269–6308, 6797–6865 and 7653–7667.

mod continuation;

pub use continuation::SideScriptContinuation;

use super::program::{Script, ScriptGroup, ScriptList};
use crate::{GameLogicError, GameLogicResult};
use std::cell::{Cell, RefCell};

/// A location in the C++ `ScriptList` linked-list layout.  Keeping the
/// location rather than a pointer lets a script be removed temporarily while
/// its action chain is dispatched, then reinserted at exactly the same spot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ScriptLocation {
    side_index: usize,
    container: ScriptContainer,
    script_index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScriptContainer {
    Root,
    Group(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GroupLocation {
    side_index: usize,
    group_index: usize,
}

/// Keep an executing script's position without sharing a mutable borrow.
/// Caches `Arc<str>` for the script name so `DetachedScript::take` / `Drop`
/// moves the handle in-place with zero string allocations per frame.
enum ScriptSlot {
    Stored {
        script: Box<Script>,
        name: std::sync::Arc<str>,
    },
    Executing {
        name: std::sync::Arc<str>,
        is_subroutine: bool,
    },
    Empty,
}

impl ScriptSlot {
    fn from_script(script: Box<Script>) -> Self {
        let name: std::sync::Arc<str> = std::sync::Arc::from(script.script_name.as_str());
        Self::Stored { script, name }
    }

    fn stored(&self) -> Option<&Script> {
        match self {
            Self::Stored { script, .. } => Some(script),
            Self::Executing { .. } | Self::Empty => None,
        }
    }

    fn stored_mut(&mut self) -> Option<&mut Script> {
        match self {
            Self::Stored { script, .. } => Some(script),
            Self::Executing { .. } | Self::Empty => None,
        }
    }
}

struct SideGroup {
    definition: Box<ScriptGroup>,
    scripts: Vec<ScriptSlot>,
}

struct SideList {
    roots: Vec<ScriptSlot>,
    groups: Vec<SideGroup>,
}

impl SideList {
    fn from_authored(list: ScriptList) -> Self {
        fn into_slots(mut head: Option<Box<Script>>) -> Vec<ScriptSlot> {
            let mut slots = Vec::new();
            while let Some(mut script) = head {
                head = script.next_script.take();
                slots.push(ScriptSlot::from_script(script));
            }
            slots
        }

        let mut head = list.first_group;
        let mut groups = Vec::new();
        while let Some(mut definition) = head {
            head = definition.next_group.take();
            let scripts = into_slots(definition.first_script.take());
            groups.push(SideGroup {
                definition,
                scripts,
            });
        }
        Self {
            roots: into_slots(list.first_script),
            groups,
        }
    }

    fn scripts_mut(&mut self, container: ScriptContainer) -> Option<&mut [ScriptSlot]> {
        match container {
            ScriptContainer::Root => Some(&mut self.roots),
            ScriptContainer::Group(index) => Some(&mut self.groups.get_mut(index)?.scripts),
        }
    }

    fn chains(&self) -> impl Iterator<Item = &[ScriptSlot]> {
        std::iter::once(self.roots.as_slice())
            .chain(self.groups.iter().map(|group| group.scripts.as_slice()))
    }
}

struct ListState {
    lists: Vec<Option<SideList>>,
    executing_groups: Vec<GroupLocation>,
}

impl ListState {
    fn slot_mut(&mut self, location: ScriptLocation) -> Option<&mut ScriptSlot> {
        self.lists
            .get_mut(location.side_index)?
            .as_mut()?
            .scripts_mut(location.container)?
            .get_mut(location.script_index)
    }
}

/// Result of an exact C++ `findGroup` then `findScript` lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SubroutineLookup {
    Group {
        location: GroupLocation,
        is_subroutine: bool,
        is_active: bool,
    },
    Script {
        location: ScriptLocation,
        is_subroutine: bool,
    },
    /// The matching script is currently executing in this immediate call
    /// stack.  It is deliberately distinguished from `Missing`: C++ would
    /// recurse through the same object, which cannot be represented with two
    /// safe mutable borrows of this linked-list node.
    ReentrantScript {
        location: ScriptLocation,
        is_subroutine: bool,
    },
    Missing,
}

/// Temporarily owns one executing Script.  Dropping it reinstalls the node at
/// the original linked-list position before its enclosing list store restores
/// to the interpreter.
struct DetachedScript<'a> {
    active_lists: &'a std::cell::RefCell<ListState>,
    location: ScriptLocation,
    script: Option<Box<Script>>,
}

impl<'a> DetachedScript<'a> {
    fn take(
        active_lists: &'a std::cell::RefCell<ListState>,
        location: ScriptLocation,
    ) -> Option<Self> {
        let mut state = active_lists.borrow_mut();
        let slot = state.slot_mut(location)?;
        if !matches!(slot, ScriptSlot::Stored { .. }) {
            return None;
        }
        let ScriptSlot::Stored { script, name } = std::mem::replace(slot, ScriptSlot::Empty) else {
            unreachable!("checked resident script")
        };
        debug_assert_eq!(name.as_ref(), script.script_name.as_str());
        *slot = ScriptSlot::Executing {
            name,
            is_subroutine: script.is_subroutine,
        };
        Some(Self {
            active_lists,
            location,
            script: Some(script),
        })
    }

    fn script_mut(&mut self) -> &mut Script {
        self.script
            .as_deref_mut()
            .expect("DetachedScript always owns its Script until Drop")
    }
}

impl Drop for DetachedScript<'_> {
    fn drop(&mut self) {
        let Some(mut script) = self.script.take() else {
            return;
        };
        // The interpreter owns the linked suffix, including when code touches
        // the detached Script's original link during an action.
        script.next_script = None;
        let mut state = self.active_lists.borrow_mut();
        if let Some(slot) = state.slot_mut(self.location)
            && matches!(slot, ScriptSlot::Executing { .. })
        {
            let ScriptSlot::Executing { name, .. } = std::mem::replace(slot, ScriptSlot::Empty) else {
                unreachable!("checked executing slot")
            };
            debug_assert_eq!(name.as_ref(), script.script_name.as_str());
            *slot = ScriptSlot::Stored { script, name };
        } else {
            // Replacing a side while a callback is executing invalidates the slot.
            log::error!(
                "lost detached Script at side {}, location {:?} while restoring immediate execution",
                self.location.side_index,
                self.location
            );
        }
    }
}

/// Marks a subroutine group as executing without borrowing the group over an
/// action dispatch.  A nested call to that exact group is reported explicitly
/// instead of being accidentally invisible.
struct ExecutingGroupGuard<'a> {
    active_lists: &'a std::cell::RefCell<ListState>,
    location: GroupLocation,
}

impl Drop for ExecutingGroupGuard<'_> {
    fn drop(&mut self) {
        self.active_lists
            .borrow_mut()
            .executing_groups
            .retain(|location| *location != self.location);
    }
}

/// Hard cap on nested CALL_SUBROUTINE depth (C++ is stack-bound; we fail closed).
const MAX_SUBROUTINE_CALL_DEPTH: u32 = 32;

struct SubroutineDepthGuard<'a> {
    depth: &'a Cell<u32>,
}

impl<'a> SubroutineDepthGuard<'a> {
    fn enter(depth: &'a Cell<u32>) -> Option<Self> {
        let current = depth.get();
        if current >= MAX_SUBROUTINE_CALL_DEPTH {
            log::warn!(
                "CALL_SUBROUTINE depth limit ({}) exceeded; aborting nested call",
                MAX_SUBROUTINE_CALL_DEPTH
            );
            None
        } else {
            depth.set(current + 1);
            Some(Self { depth })
        }
    }
}

impl Drop for SubroutineDepthGuard<'_> {
    fn drop(&mut self) {
        self.depth.set(self.depth.get().saturating_sub(1));
    }
}

struct ExecutionGuard<'a>(&'a Cell<bool>);

impl Drop for ExecutionGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// Interpreter-owned side lists and the synchronous re-entry state.
pub struct SideScripts {
    state: RefCell<ListState>,
    executing: Cell<bool>,
    subroutine_depth: Cell<u32>,
}

impl SideScripts {
    pub fn new(side_count: usize) -> Self {
        Self {
            state: RefCell::new(ListState {
                lists: std::iter::repeat_with(|| None).take(side_count).collect(),
                executing_groups: Vec::new(),
            }),
            executing: Cell::new(false),
            subroutine_depth: Cell::new(0),
        }
    }

    pub(super) fn side_count(&self) -> usize {
        self.state.borrow().lists.len()
    }

    pub fn install(
        &self,
        side: usize,
        mut list: Option<Box<ScriptList>>,
        initialize: impl FnOnce(&mut ScriptList),
    ) -> GameLogicResult<()> {
        if side >= self.state.borrow().lists.len() {
            return Err(GameLogicError::Configuration(format!(
                "Player index {} out of range for ScriptEngine",
                side
            )));
        }
        if let Some(list) = list.as_deref_mut() {
            initialize(list);
        }
        self.state.borrow_mut().lists[side] = list.map(|list| SideList::from_authored(*list));
        Ok(())
    }

    pub fn clear(&mut self) {
        for slot in &mut self.state.get_mut().lists {
            *slot = None;
        }
    }

    pub fn set_active(&self, name: &str, active: bool) -> bool {
        Self::set_script_or_group_active_in_lists(&mut self.state.borrow_mut().lists, name, active)
    }

    pub fn find_script(
        &self,
        name: &str,
        require_subroutine: bool,
        copy_script: fn(&Script) -> Script,
    ) -> Option<Script> {
        self.with_script_suffix(name, require_subroutine, |suffix| {
            copy_script(&Self::clone_linked_suffix(suffix))
        })
    }

    pub(super) fn clone_script(&self, name: &str) -> Option<Script> {
        self.with_script_suffix(name, false, Self::clone_linked_suffix)
    }

    fn clone_linked_suffix(suffix: &[ScriptSlot]) -> Script {
        let mut head = suffix[0].stored().expect("matched resident script").clone();
        head.next_script = suffix[1..]
            .iter()
            .filter_map(ScriptSlot::stored)
            .rev()
            .fold(None, |next, script| {
                let mut script = script.clone();
                script.next_script = next;
                Some(Box::new(script))
            });
        head
    }

    pub(super) fn find_definition(&self, name: &str) -> Option<Script> {
        self.with_script_suffix(name, false, |suffix| {
            suffix[0]
                .stored()
                .expect("matched resident script")
                .duplicate_definition()
        })
    }

    fn with_script_suffix<R>(
        &self,
        name: &str,
        require_subroutine: bool,
        read: impl FnOnce(&[ScriptSlot]) -> R,
    ) -> Option<R> {
        let state = self.state.borrow();
        for list in state.lists.iter().flatten() {
            for chain in list.chains() {
                if let Some(index) = chain.iter().position(|slot| {
                    slot.stored().is_some_and(|script| {
                        script.script_name == name && (!require_subroutine || script.is_subroutine)
                    })
                }) {
                    return Some(read(&chain[index..]));
                }
            }
        }
        None
    }

    /// Keep saves outside the active script walk, including its driver callbacks.
    /// Nested execution on this instance shares the same list and node positions.
    pub fn with_execution<R>(&self, execute: impl FnOnce() -> R) -> R {
        if self.executing.replace(true) {
            return execute();
        }
        let _guard = ExecutionGuard(&self.executing);
        execute()
    }

    /// Visit the side's root scripts, then its active non-subroutine groups.
    /// Re-read the next group after dispatch because an action may toggle it.
    pub fn execute_side(
        &self,
        side_index: usize,
        mut execute: impl FnMut(&mut Script) -> GameLogicResult<()>,
    ) -> GameLogicResult<()> {
        self.with_execution(|| {
            self.execute_non_subroutine_scripts_in_container(
                side_index,
                ScriptContainer::Root,
                None,
                None,
                &mut execute,
            )?;
            let mut group_index = 0;
            while let Some((active, subroutine)) = self.group_state_at(GroupLocation {
                side_index,
                group_index,
            }) {
                if active && !subroutine {
                    self.execute_non_subroutine_scripts_in_container(
                        side_index,
                        ScriptContainer::Group(group_index),
                        None,
                        None,
                        &mut execute,
                    )?;
                }
                group_index += 1;
            }
            Ok(())
        })
    }

    /// Frame-filtered variant of `execute_side` that skips inactive, delayed,
    /// and wrong-difficulty scripts in place without detaching or re-inserting
    /// their `ScriptSlot`.
    pub(super) fn execute_side_at_frame(
        &self,
        side_index: usize,
        frame: u32,
        difficulty_mask: u8,
        mut execute: impl FnMut(&mut Script) -> GameLogicResult<()>,
    ) -> GameLogicResult<()> {
        self.with_execution(|| {
            self.execute_non_subroutine_scripts_in_container(
                side_index,
                ScriptContainer::Root,
                Some(frame),
                Some(difficulty_mask),
                &mut execute,
            )?;
            let mut group_index = 0;
            while let Some((active, subroutine)) = self.group_state_at(GroupLocation {
                side_index,
                group_index,
            }) {
                if active && !subroutine {
                    self.execute_non_subroutine_scripts_in_container(
                        side_index,
                        ScriptContainer::Group(group_index),
                        Some(frame),
                        Some(difficulty_mask),
                        &mut execute,
                    )?;
                }
                group_index += 1;
            }
            Ok(())
        })
    }

    pub fn call_subroutine(
        &self,
        name: &str,
        mut execute: impl FnMut(&mut Script) -> GameLogicResult<()>,
    ) -> GameLogicResult<bool> {
        self.with_execution(|| {
            let Some(_depth) = SubroutineDepthGuard::enter(&self.subroutine_depth) else {
                return Ok(false);
            };
            self.call_in_execution(name, &mut execute)
        })
    }

    /// C++ findScript takes the first visible root or group declaration.
    fn set_script_active_in_lists(
        lists: &mut [Option<SideList>],
        name: &str,
        active: bool,
    ) -> bool {
        for list in lists.iter_mut().flatten() {
            let slots = list
                .roots
                .iter_mut()
                .chain(list.groups.iter_mut().flat_map(|group| &mut group.scripts));
            for script in slots.filter_map(ScriptSlot::stored_mut) {
                if script.script_name == name {
                    script.is_active = active;
                    return true;
                }
            }
        }
        false
    }

    fn set_group_active_in_lists(lists: &mut [Option<SideList>], name: &str, active: bool) -> bool {
        for group in lists.iter_mut().flatten().flat_map(|list| &mut list.groups) {
            if group.definition.group_name == name {
                group.definition.is_group_active = active;
                return true;
            }
        }
        false
    }

    /// C++ enableScript searches for a group before a script. Disable reverses
    /// the two independent lookups.
    fn set_script_or_group_active_in_lists(
        lists: &mut [Option<SideList>],
        name: &str,
        active: bool,
    ) -> bool {
        if active {
            let group_updated = Self::set_group_active_in_lists(lists, name, true);
            let script_updated = Self::set_script_active_in_lists(lists, name, true);
            group_updated || script_updated
        } else {
            let script_updated = Self::set_script_active_in_lists(lists, name, false);
            let group_updated = Self::set_group_active_in_lists(lists, name, false);
            script_updated || group_updated
        }
    }

    fn find_script_in_chain(
        chain: &[ScriptSlot],
        side_index: usize,
        container: ScriptContainer,
        name: &str,
    ) -> Option<SubroutineLookup> {
        for (script_index, slot) in chain.iter().enumerate() {
            let location = ScriptLocation {
                side_index,
                container,
                script_index,
            };
            match slot {
                ScriptSlot::Stored { script, .. } if script.script_name == name => {
                    return Some(SubroutineLookup::Script {
                        location,
                        is_subroutine: script.is_subroutine,
                    });
                }
                ScriptSlot::Executing {
                    name: running,
                    is_subroutine,
                } if running.as_ref() == name => {
                    return Some(SubroutineLookup::ReentrantScript {
                        location,
                        is_subroutine: *is_subroutine,
                    });
                }
                _ => {}
            }
        }
        None
    }

    fn find_subroutine_lookup(&self, name: &str) -> SubroutineLookup {
        let state = self.state.borrow();
        let sides = || {
            state
                .lists
                .iter()
                .enumerate()
                .filter_map(|(index, list)| Some((index, list.as_ref()?)))
        };

        // C++ findGroup scans all sides before callSubroutine tries findScript.
        for (side_index, list) in sides() {
            for (group_index, group) in list.groups.iter().enumerate() {
                let group = &group.definition;
                if group.group_name == name {
                    return SubroutineLookup::Group {
                        location: GroupLocation {
                            side_index,
                            group_index,
                        },
                        is_subroutine: group.is_group_subroutine,
                        is_active: group.is_group_active,
                    };
                }
            }
        }

        for (side_index, list) in sides() {
            if let Some(found) =
                Self::find_script_in_chain(&list.roots, side_index, ScriptContainer::Root, name)
            {
                return found;
            }
            for (group_index, group) in list.groups.iter().enumerate() {
                if let Some(found) = Self::find_script_in_chain(
                    &group.scripts,
                    side_index,
                    ScriptContainer::Group(group_index),
                    name,
                ) {
                    return found;
                }
            }
        }
        SubroutineLookup::Missing
    }

    fn with_detached_script<R>(
        &self,
        location: ScriptLocation,
        execute: impl FnOnce(&mut Script) -> GameLogicResult<R>,
    ) -> GameLogicResult<R> {
        let mut script = DetachedScript::take(&self.state, location).ok_or_else(|| {
            GameLogicError::Configuration(format!(
                "Script at side {}, location {:?} disappeared during immediate execution",
                location.side_index, location
            ))
        })?;
        execute(script.script_mut())
    }

    fn with_executing_subroutine_group<R>(
        &self,
        location: GroupLocation,
        execute: impl FnOnce() -> GameLogicResult<R>,
    ) -> GameLogicResult<R> {
        {
            let mut state = self.state.borrow_mut();
            if state.executing_groups.contains(&location) {
                return Err(GameLogicError::Configuration(format!(
                    "recursive CALL_SUBROUTINE group at side {}, group {} is rejected by the safe re-entry boundary",
                    location.side_index, location.group_index
                )));
            }
            state.executing_groups.push(location);
        }
        let _group = ExecutingGroupGuard {
            active_lists: &self.state,
            location,
        };
        execute()
    }

    fn group_state_at(&self, location: GroupLocation) -> Option<(bool, bool)> {
        let state = self.state.borrow();
        let list = state.lists.get(location.side_index)?.as_ref()?;
        let group = &list.groups.get(location.group_index)?.definition;
        Some((group.is_group_active, group.is_group_subroutine))
    }

    /// Scan forward in one borrow and detach the next runnable non-subroutine
    /// script, skipping inactive, delayed, wrong-difficulty, and subroutine
    /// slots without mutating `ScriptSlot` or taking/dropping `DetachedScript`.
    fn take_next_runnable_script<'a>(
        &'a self,
        side_index: usize,
        container: ScriptContainer,
        script_index: &mut usize,
        frame_filter: Option<u32>,
        difficulty_mask: Option<u8>,
    ) -> Option<DetachedScript<'a>> {
        let mut state = self.state.borrow_mut();
        let scripts = state
            .lists
            .get_mut(side_index)?
            .as_mut()?
            .scripts_mut(container)?;
        while let Some(slot) = scripts.get_mut(*script_index) {
            let current_index = *script_index;
            *script_index += 1;
            match slot {
                ScriptSlot::Stored { script, .. } => {
                    if script.is_subroutine {
                        continue;
                    }
                    if let Some(frame) = frame_filter {
                        if !script.is_active || frame < script.frame_to_evaluate_at {
                            continue;
                        }
                    }
                    if let Some(mask) = difficulty_mask {
                        let matches = ((mask & 1) != 0 && script.easy)
                            || ((mask & 2) != 0 && script.normal)
                            || ((mask & 4) != 0 && script.hard);
                        if !matches {
                            continue;
                        }
                    }
                    let ScriptSlot::Stored { script, name } =
                        std::mem::replace(slot, ScriptSlot::Empty)
                    else {
                        unreachable!("checked resident script")
                    };
                    debug_assert_eq!(name.as_ref(), script.script_name.as_str());
                    *slot = ScriptSlot::Executing {
                        name,
                        is_subroutine: script.is_subroutine,
                    };
                    return Some(DetachedScript {
                        active_lists: &self.state,
                        location: ScriptLocation {
                            side_index,
                            container,
                            script_index: current_index,
                        },
                        script: Some(script),
                    });
                }
                ScriptSlot::Executing { .. } => continue,
                ScriptSlot::Empty => return None,
            }
        }
        None
    }

    /// Dispatch through the current slot so callbacks can change later scripts
    /// or call sibling subroutines without keeping a mutable borrow alive.
    fn execute_non_subroutine_scripts_in_container(
        &self,
        side_index: usize,
        container: ScriptContainer,
        frame_filter: Option<u32>,
        difficulty_mask: Option<u8>,
        execute: &mut impl FnMut(&mut Script) -> GameLogicResult<()>,
    ) -> GameLogicResult<()> {
        let mut script_index = 0;
        while let Some(mut detached) = self.take_next_runnable_script(
            side_index,
            container,
            &mut script_index,
            frame_filter,
            difficulty_mask,
        ) {
            execute(detached.script_mut())?;
        }
        Ok(())
    }

    fn call_in_execution(
        &self,
        name: &str,
        execute: &mut impl FnMut(&mut Script) -> GameLogicResult<()>,
    ) -> GameLogicResult<bool> {
        match self.find_subroutine_lookup(name) {
            SubroutineLookup::Group {
                location,
                is_subroutine,
                is_active,
            } => {
                if !is_subroutine {
                    log::warn!(
                        "CALL_SUBROUTINE: group '{}' exists but is not a subroutine group",
                        name
                    );
                    return Ok(true);
                }
                if is_active {
                    self.with_executing_subroutine_group(location, || {
                        self.execute_non_subroutine_scripts_in_container(
                            location.side_index,
                            ScriptContainer::Group(location.group_index),
                            None,
                            None,
                            execute,
                        )
                    })?;
                }
                Ok(true)
            }
            SubroutineLookup::Script {
                location,
                is_subroutine,
            } => {
                if !is_subroutine {
                    log::warn!(
                        "CALL_SUBROUTINE: script '{}' exists but is not a subroutine",
                        name
                    );
                    return Ok(true);
                }
                self.with_detached_script(location, execute)?;
                Ok(true)
            }
            SubroutineLookup::ReentrantScript {
                location,
                is_subroutine,
            } => {
                if !is_subroutine {
                    log::warn!(
                        "CALL_SUBROUTINE: active script '{}' exists but is not a subroutine",
                        name
                    );
                    return Ok(true);
                }
                Err(GameLogicError::Configuration(format!(
                    "recursive CALL_SUBROUTINE '{}' at side {}, script {} is rejected by the safe re-entry boundary",
                    name, location.side_index, location.script_index
                )))
            }
            SubroutineLookup::Missing => {
                log::warn!("CALL_SUBROUTINE: script '{}' is not defined", name);
                Ok(false)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn authored() -> Box<ScriptList> {
        let mut list = Box::new(ScriptList::new());
        for name in ["Root", "Next", "Sibling"] {
            let mut script = Box::new(Script::new());
            script.set_name(name.to_owned());
            script.is_subroutine = name == "Sibling";
            list.append_script(script);
        }
        list
    }

    #[test]
    fn script_slots_preserve_live_sibling_calls_and_saved_order() {
        let sides = SideScripts::new(1);
        sides.install(0, Some(authored()), |_| {}).unwrap();
        let mut trace = Vec::new();
        sides
            .execute_side(0, |script| {
                trace.push((script.script_name.clone(), script.is_active));
                if script.script_name == "Root" {
                    assert!(sides.capture().is_err());
                    script.next_script = Some(Box::new(Script::new()));
                    assert!(sides.set_active("Next", false));
                    assert!(sides.call_subroutine("Sibling", |sibling| {
                        trace.push((sibling.script_name.clone(), sibling.is_active));
                        sibling.frame_to_evaluate_at = 123;
                        Ok(())
                    })?);
                    let next = sides.clone_script("Next").unwrap();
                    assert_eq!(next.get_next().unwrap().get_name(), "Sibling");
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(
            trace,
            [
                ("Root".into(), true),
                ("Sibling".into(), true),
                ("Next".into(), false)
            ]
        );
        assert_eq!(
            sides
                .clone_script("Root")
                .unwrap()
                .get_next()
                .unwrap()
                .get_name(),
            "Next"
        );
        let saved = sides.capture().unwrap();
        let restored = SideScripts::new(1);
        restored.install(0, Some(authored()), |_| {}).unwrap();
        restored.restore(&saved).unwrap();
        assert_eq!(restored.capture().unwrap(), saved);
        assert_eq!(
            restored
                .clone_script("Sibling")
                .unwrap()
                .frame_to_evaluate_at,
            123
        );
    }
}
