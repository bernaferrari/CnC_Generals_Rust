//! Live team instance resolution at object/team boundaries.
//!
//! The simulation owns the live instance table, admission order, and C++
//! identity rules. Hosts supply the concrete Team and object admission effects.

use crate::team::TeamID;
use game_engine::common::thing::thing_factory::Team as ThingFactoryTeam;
use rustc_hash::FxHashMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, RwLock};

fn read_or_recover<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// One world's live TeamFactory instances and their two traversal orders.
#[derive(Debug)]
pub struct TeamInstanceRoster<T> {
    by_id: FxHashMap<TeamID, Arc<RwLock<T>>>,
    order: Vec<TeamID>,
    by_prototype: FxHashMap<String, Vec<TeamID>>,
    admission_epoch: u64,
}

impl<T> Default for TeamInstanceRoster<T> {
    fn default() -> Self {
        Self {
            by_id: FxHashMap::default(),
            order: Vec::new(),
            by_prototype: FxHashMap::default(),
            admission_epoch: 0,
        }
    }
}

impl<T> TeamInstanceRoster<T> {
    #[inline]
    pub fn admission_epoch(&self) -> u64 {
        self.admission_epoch
    }

    pub fn clear(&mut self) {
        self.by_id.clear();
        self.order.clear();
        self.by_prototype.clear();
        self.admission_epoch = self.admission_epoch.wrapping_add(1);
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    pub fn get(&self, id: &TeamID) -> Option<&Arc<RwLock<T>>> {
        self.by_id.get(id)
    }

    pub fn find_by_id(&self, id: TeamID) -> Option<Arc<RwLock<T>>> {
        self.get(&id).cloned()
    }

    pub fn keys(&self) -> impl Iterator<Item = &TeamID> {
        self.by_id.keys()
    }

    /// Compatibility traversal for callers that already walk the ID table.
    pub fn iter(&self) -> impl Iterator<Item = (&TeamID, &Arc<RwLock<T>>)> {
        self.by_id.iter()
    }

    pub fn values(&self) -> impl Iterator<Item = &Arc<RwLock<T>>> {
        self.by_id.values()
    }

    pub fn ordered_ids(&self) -> &[TeamID] {
        &self.order
    }

    /// Team.cpp:1315 prepends a new instance. Restoring an existing ID
    /// replaces its handle without moving its links (Team.cpp:1249–1258).
    pub fn admit(&mut self, id: TeamID, team: Arc<RwLock<T>>, prototype_name: impl Fn(&T) -> &str) {
        self.admission_epoch = self.admission_epoch.wrapping_add(1);
        match self.by_id.entry(id) {
            Entry::Occupied(mut entry) => {
                entry.insert(team);
                self.rebuild_prototype_order(&prototype_name);
            }
            Entry::Vacant(entry) => {
                let name = Self::prototype_name(&team, &prototype_name);
                entry.insert(team);
                self.order.insert(0, id);
                self.by_prototype.entry(name).or_default().insert(0, id);
            }
        }
    }

    fn prototype_name(team: &RwLock<T>, name: &impl Fn(&T) -> &str) -> String {
        let team = read_or_recover(team);
        name(&team).to_owned()
    }

    fn rebuild_prototype_order(&mut self, name: &impl Fn(&T) -> &str) {
        self.by_prototype.clear();
        for &id in &self.order {
            if let Some(team) = self.by_id.get(&id) {
                self.by_prototype
                    .entry(Self::prototype_name(team, name))
                    .or_default()
                    .push(id);
            }
        }
    }

    pub fn remove(&mut self, id: TeamID, name: impl Fn(&T) -> &str) {
        let Some(team) = self.by_id.remove(&id) else {
            return;
        };
        self.order.retain(|admitted| *admitted != id);
        if let Entry::Occupied(mut entry) =
            self.by_prototype.entry(Self::prototype_name(&team, &name))
        {
            entry.get_mut().retain(|admitted| *admitted != id);
            if entry.get().is_empty() {
                entry.remove_entry();
            }
        }
    }

    pub fn for_prototype(&self, name: &str) -> impl Iterator<Item = &Arc<RwLock<T>>> {
        self.by_prototype
            .get(name)
            .into_iter()
            .flatten()
            .filter_map(|id| self.by_id.get(id))
            .filter(|team| !team.is_poisoned())
    }

    pub fn first_for_prototype(&self, name: &str) -> Option<Arc<RwLock<T>>> {
        self.for_prototype(name).next().cloned()
    }

    pub fn snapshot_for_prototype(&self, name: &str) -> Vec<Arc<RwLock<T>>> {
        self.for_prototype(name).cloned().collect()
    }

    pub fn snapshot(&self) -> Vec<Arc<RwLock<T>>> {
        self.order
            .iter()
            .filter_map(|id| self.by_id.get(id).cloned())
            .collect()
    }

    /// Reread the live list after each synchronous script. A deleted
    /// cursor stops traversal, including when another instance shares its name.
    pub fn condition_after(&self, prototype_name: &str, after: Option<TeamID>) -> Option<TeamID> {
        let instances = self.by_prototype.get(prototype_name)?;
        let start = match after {
            Some(id) => instances.iter().position(|live| *live == id)? + 1,
            None => 0,
        };
        instances.get(start).copied()
    }
}

/// Read-only live-team lookup bound to one owning world.
///
/// Implementations answer with the exact live Team handle admitted in that
/// world. They must not resolve through a process-active compatibility factory.
pub trait TeamInstanceLookupHost {
    type LiveTeam;

    fn find_live_team_by_id(&self, team_id: TeamID) -> Option<Self::LiveTeam>;
}

/// C++ `ThingFactory::newObject` carries an optional type-erased team. Only a
/// present serialized identity is resolved; absent handles and absent identities
/// both mean "no team" before object creation begins.
pub fn resolve_object_creation_team<H>(
    team: Option<Arc<dyn ThingFactoryTeam>>,
    host: &H,
) -> Option<H::LiveTeam>
where
    H: TeamInstanceLookupHost + ?Sized,
{
    let team = team?;
    let team_id = team.team_id()?;
    host.find_live_team_by_id(team_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::any::Any;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[test]
    fn roster_keeps_exact_handles_and_live_cursor_order() {
        let team = |name: &str| Arc::new(RwLock::new(name.to_owned()));
        let first = team("Patrol");
        let second = team("Patrol");
        let mut world = TeamInstanceRoster::default();
        world.admit(70, first.clone(), String::as_str);
        world.admit(10, second.clone(), String::as_str);
        assert_eq!(world.ordered_ids(), [10, 70]);
        assert_eq!(world.condition_after("Patrol", Some(10)), Some(70));
        assert!(Arc::ptr_eq(
            &world.snapshot_for_prototype("Patrol")[0],
            &second
        ));

        // Force the explicit order to disagree with this table's hash order.
        let hash_first = *world.by_id.keys().next().unwrap();
        let alternate = if hash_first == 70 { 10 } else { 70 };
        world.order.copy_from_slice(&[alternate, hash_first]);
        world.rebuild_prototype_order(&String::as_str);
        assert_eq!(world.condition_after("Patrol", None), Some(alternate));
        assert!(Arc::ptr_eq(
            &world.first_for_prototype("Patrol").unwrap(),
            world.get(&alternate).unwrap(),
        ));
        world.order.copy_from_slice(&[10, 70]);
        world.rebuild_prototype_order(&String::as_str);

        let replacement = team("Reserve");
        world.admit(10, replacement.clone(), String::as_str);
        assert_eq!(world.ordered_ids(), [10, 70]);
        assert!(Arc::ptr_eq(world.get(&10).unwrap(), &replacement));
        assert_eq!(world.condition_after("Patrol", Some(10)), None);
        assert_eq!(world.condition_after("Patrol", None), Some(70));

        let same_id = team("Patrol");
        let mut peer = TeamInstanceRoster::default();
        peer.admit(70, same_id.clone(), String::as_str);
        world.remove(70, String::as_str);
        assert_eq!(world.condition_after("Patrol", None), None);
        assert!(Arc::ptr_eq(peer.get(&70).unwrap(), &same_id));
        assert!(!Arc::ptr_eq(peer.get(&70).unwrap(), &first));
    }

    struct WireTeam {
        id: Option<TeamID>,
    }

    impl ThingFactoryTeam for WireTeam {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn team_id(&self) -> Option<u32> {
            self.id
        }
    }

    #[derive(Default)]
    struct LookupHost {
        teams: HashMap<TeamID, usize>,
        calls: RefCell<Vec<TeamID>>,
    }

    impl TeamInstanceLookupHost for LookupHost {
        type LiveTeam = usize;

        fn find_live_team_by_id(&self, team_id: TeamID) -> Option<Self::LiveTeam> {
            self.calls.borrow_mut().push(team_id);
            self.teams.get(&team_id).copied()
        }
    }

    #[test]
    fn object_creation_team_resolution_only_looks_up_present_identity() {
        let host = LookupHost {
            teams: HashMap::from([(42, 7)]),
            calls: RefCell::new(Vec::new()),
        };

        assert_eq!(resolve_object_creation_team(None, &host), None);
        assert!(host.calls.borrow().is_empty());

        let idless = Arc::new(WireTeam { id: None });
        assert_eq!(resolve_object_creation_team(Some(idless), &host), None);
        assert!(host.calls.borrow().is_empty());

        let unknown = Arc::new(WireTeam { id: Some(9) });
        assert_eq!(resolve_object_creation_team(Some(unknown), &host), None);
        assert_eq!(*host.calls.borrow(), [9]);

        let known = Arc::new(WireTeam { id: Some(42) });
        assert_eq!(resolve_object_creation_team(Some(known), &host), Some(7));
        assert_eq!(*host.calls.borrow(), [9, 42]);
    }
}
