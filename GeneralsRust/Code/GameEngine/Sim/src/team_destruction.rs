//! Team instance destruction and empty-team sweep ordering.
//!
//! Concrete script engines, players, object mutation, rosters, and team catalog
//! storage remain host effects. This module owns the C++ observation order:
//! factory relationship cleanup, script notification, numeric-player
//! `preTeamDestroy`, repeated first-member `setTeam(NULL)` departure, instance
//! finalization, and the empty-team sweep's filter/restart scan.

use crate::GameLogicResult;
use crate::team::TeamID;
use generals_game_domain::primitives::ObjectID;

/// Host-observed membership facts for a `setTeam(NULL)` departure.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TeamDepartureFacts {
    pub current_team: Option<TeamID>,
}

/// Owning-world surface for the roster/backpointer portion of
/// `Object::setOrRestoreTeam(NULL)`.
///
/// Radar, drawable, UI, partition, capture, and module effects remain host
/// residuals outside this slice. The host's `commit_team_departure` performs
/// the concrete object owner/allegiance mutation appropriate to that world.
pub trait TeamDepartureHost {
    fn team_departure_facts(&mut self, object_id: ObjectID) -> Option<TeamDepartureFacts>;

    /// Remove one roster link. Returns whether the object was present.
    fn remove_departing_roster_member(&mut self, object_id: ObjectID, team: TeamID) -> bool;

    /// C++ `Player::becomingTeamMember(object, false)`.
    fn departing_team_member(&mut self, object_id: ObjectID);

    /// Commit the object-to-team backpointer to no team.
    fn commit_team_departure(&mut self, object_id: ObjectID);
}

/// Execute the portable portion of `Object::setOrRestoreTeam(NULL)`.
///
/// The C++ no-op is exact team identity: an object with no current team does
/// not emit roster, player, or object-owner effects. Otherwise roster unlink
/// precedes the departure callback, and both precede the committed null
/// backpointer.
pub fn execute_team_membership_departure<H>(
    host: &mut H,
    object_id: ObjectID,
) -> GameLogicResult<bool>
where
    H: TeamDepartureHost + ?Sized,
{
    let Some(facts) = host.team_departure_facts(object_id) else {
        return Ok(false);
    };
    let Some(old_team) = facts.current_team else {
        return Ok(false);
    };
    if host.remove_departing_roster_member(object_id, old_team) {
        host.departing_team_member(object_id);
    }
    host.commit_team_departure(object_id);
    Ok(true)
}

/// Owning-world surface for one exact Team instance destruction.
pub trait TeamInstanceDestructionHost: TeamDepartureHost {
    /// Pin the exact instance and perform the pre-destructor
    /// `TeamFactory::teamAboutToBeDeleted` observer cleanup. Returns false
    /// when the instance is absent.
    fn prepare_team_instance_destruction(&mut self, team: TeamID) -> bool;

    /// C++ `TheScriptEngine->notifyOfTeamDestruction(team)`.
    fn notify_script_team_destruction(&mut self, team: TeamID);

    /// Observer slots in the order the host's PlayerList/AI owner visits them.
    /// Canonical production supplies numeric player order.
    fn team_destruction_observers(&mut self) -> Vec<u32>;

    /// C++ `Player::preTeamDestroy(team)` for one observer slot.
    fn pre_team_destroy(&mut self, observer: u32, team: TeamID);

    /// Re-read the current first member after every synchronous departure.
    /// This intentionally is not a frozen roster snapshot.
    fn first_team_member(&mut self, team: TeamID) -> Option<ObjectID>;

    /// Unlink/finalize only the pinned instance after member departure.
    fn finalize_team_instance_destruction(&mut self, team: TeamID) -> bool;
}

/// Execute C++ `TeamFactory::teamAboutToBeDeleted` + `Team::~Team` ordering.
///
/// Ordering contract:
/// 1. relationship observers are cleaned while the exact instance is pinned;
/// 2. the script engine is notified first in the destructor;
/// 3. every player observer receives `preTeamDestroy` in host-supplied list
///    order before any member departs;
/// 4. the first member is re-read and removed through `setTeam(NULL)` until
///    the roster is empty;
/// 5. only then is the exact instance unlinked/finalized.
pub fn execute_team_instance_destruction<H>(host: &mut H, team: TeamID) -> GameLogicResult<bool>
where
    H: TeamInstanceDestructionHost + ?Sized,
{
    if !host.prepare_team_instance_destruction(team) {
        return Ok(false);
    }
    host.notify_script_team_destruction(team);
    for observer in host.team_destruction_observers() {
        host.pre_team_destroy(observer, team);
    }
    while let Some(member) = host.first_team_member(team) {
        execute_team_membership_departure(host, member)?;
    }
    Ok(host.finalize_team_instance_destruction(team))
}

/// Facts used by the empty-team sweep for one candidate instance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EmptyTeamInstanceFacts {
    pub empty: bool,
    pub active: bool,
    pub controller_default: bool,
}

/// C++ empty-team eligibility in `TeamPrototype::updateState`.
pub fn empty_team_is_eligible(prototype_singleton: bool, facts: EmptyTeamInstanceFacts) -> bool {
    facts.empty && !prototype_singleton && !facts.controller_default && facts.active
}

/// Owning-world surface for the per-prototype empty-team sweep.
pub trait EmptyTeamSweepHost {
    /// Current admitted instance order for this exact prototype. This is
    /// re-queried after every deletion because C++ restarts its iterator.
    fn prototype_instance_order(&mut self, prototype: &str) -> Vec<TeamID>;

    fn empty_team_facts(&mut self, team: TeamID) -> Option<EmptyTeamInstanceFacts>;

    /// Delete one eligible instance through the full host destruction path.
    /// Returns false when the pinned instance no longer exists.
    fn delete_empty_team(&mut self, team: TeamID) -> GameLogicResult<bool>;
}

/// Execute the scan/restart portion of C++ `TeamPrototype::updateState`.
///
/// Instance updates are intentionally outside this function: callers perform
/// the mutable/scripting update walk first, then invoke this sweep. Each scan
/// starts at the prototype list head; after one deletion the scan restarts at
/// the head rather than retaining an invalidated iterator.
pub fn execute_empty_team_sweep<H>(
    prototype: &str,
    prototype_singleton: bool,
    host: &mut H,
) -> GameLogicResult<usize>
where
    H: EmptyTeamSweepHost + ?Sized,
{
    if prototype_singleton {
        return Ok(0);
    }
    let mut deleted = 0;
    loop {
        let candidate = host
            .prototype_instance_order(prototype)
            .into_iter()
            .find(|team| {
                host.empty_team_facts(*team)
                    .is_some_and(|facts| empty_team_is_eligible(prototype_singleton, facts))
            });
        let Some(team) = candidate else {
            break;
        };
        if !host.delete_empty_team(team)? {
            break;
        }
        deleted += 1;
    }
    Ok(deleted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Event {
        Facts(ObjectID),
        Remove(ObjectID, TeamID),
        Departing(ObjectID),
        Commit(ObjectID),
        Prepare(TeamID),
        Script(TeamID),
        Observers,
        PreDestroy(u32, TeamID),
        First(TeamID),
        Finalize(TeamID),
        InstanceOrder,
        EmptyFacts(TeamID),
        DeleteEmpty(TeamID),
    }

    struct Host {
        object_teams: HashMap<ObjectID, Option<TeamID>>,
        rosters: HashMap<TeamID, Vec<ObjectID>>,
        observers: Vec<u32>,
        events: Vec<Event>,
        departures_that_reinsert: HashSet<ObjectID>,
    }

    impl Host {
        fn new() -> Self {
            Self {
                object_teams: HashMap::new(),
                rosters: HashMap::new(),
                observers: vec![0, 1, 2],
                events: Vec::new(),
                departures_that_reinsert: HashSet::new(),
            }
        }

        fn add(&mut self, team: TeamID, object: ObjectID) {
            self.object_teams.insert(object, Some(team));
            self.rosters.entry(team).or_default().push(object);
        }
    }

    impl TeamDepartureHost for Host {
        fn team_departure_facts(&mut self, object_id: ObjectID) -> Option<TeamDepartureFacts> {
            self.events.push(Event::Facts(object_id));
            self.object_teams
                .get(&object_id)
                .map(|team| TeamDepartureFacts {
                    current_team: *team,
                })
        }

        fn remove_departing_roster_member(&mut self, object_id: ObjectID, team: TeamID) -> bool {
            self.events.push(Event::Remove(object_id, team));
            let roster = self.rosters.entry(team).or_default();
            let present = roster.contains(&object_id);
            roster.retain(|member| *member != object_id);
            present
        }

        fn departing_team_member(&mut self, object_id: ObjectID) {
            self.events.push(Event::Departing(object_id));
        }

        fn commit_team_departure(&mut self, object_id: ObjectID) {
            self.events.push(Event::Commit(object_id));
            self.object_teams.insert(object_id, None);
            if self.departures_that_reinsert.remove(&object_id) {
                self.object_teams.insert(object_id, Some(7));
                self.rosters.entry(7).or_default().push(object_id);
            }
        }
    }

    impl TeamInstanceDestructionHost for Host {
        fn prepare_team_instance_destruction(&mut self, team: TeamID) -> bool {
            self.events.push(Event::Prepare(team));
            self.rosters.contains_key(&team)
        }

        fn notify_script_team_destruction(&mut self, team: TeamID) {
            self.events.push(Event::Script(team));
        }

        fn team_destruction_observers(&mut self) -> Vec<u32> {
            self.events.push(Event::Observers);
            self.observers.clone()
        }

        fn pre_team_destroy(&mut self, observer: u32, team: TeamID) {
            self.events.push(Event::PreDestroy(observer, team));
        }

        fn first_team_member(&mut self, team: TeamID) -> Option<ObjectID> {
            self.events.push(Event::First(team));
            self.rosters.get(&team)?.first().copied()
        }

        fn finalize_team_instance_destruction(&mut self, team: TeamID) -> bool {
            self.events.push(Event::Finalize(team));
            self.rosters.remove(&team).is_some()
        }
    }

    #[test]
    fn departure_unlinks_then_callbacks_then_commits_null_backpointer() {
        let mut host = Host::new();
        host.add(7, 11);

        assert!(execute_team_membership_departure(&mut host, 11).unwrap());
        assert_eq!(
            host.events,
            [
                Event::Facts(11),
                Event::Remove(11, 7),
                Event::Departing(11),
                Event::Commit(11),
            ]
        );
        assert_eq!(host.object_teams[&11], None);
    }

    #[test]
    fn departure_noops_without_current_team_and_skips_callback_when_not_linked() {
        let mut host = Host::new();
        host.object_teams.insert(11, None);
        assert!(!execute_team_membership_departure(&mut host, 11).unwrap());
        assert_eq!(host.events, [Event::Facts(11)]);

        host.object_teams.insert(12, Some(7));
        host.events.clear();
        assert!(execute_team_membership_departure(&mut host, 12).unwrap());
        assert_eq!(
            host.events,
            [Event::Facts(12), Event::Remove(12, 7), Event::Commit(12)]
        );
    }

    #[test]
    fn instance_destruction_orders_script_players_dynamic_members_and_finalize() {
        let mut host = Host::new();
        host.rosters.insert(7, Vec::new());
        host.add(7, 11);
        host.add(7, 12);
        // Reinsertion proves the loop re-reads the first roster member rather
        // than consuming a frozen member snapshot.
        host.departures_that_reinsert.insert(12);

        assert!(execute_team_instance_destruction(&mut host, 7).unwrap());

        let prepare = host
            .events
            .iter()
            .position(|e| *e == Event::Prepare(7))
            .unwrap();
        let script = host
            .events
            .iter()
            .position(|e| *e == Event::Script(7))
            .unwrap();
        let first_pre = host
            .events
            .iter()
            .position(|e| matches!(e, Event::PreDestroy(_, 7)))
            .unwrap();
        let first_remove = host
            .events
            .iter()
            .position(|e| matches!(e, Event::Remove(_, 7)))
            .unwrap();
        let finalize = host
            .events
            .iter()
            .position(|e| *e == Event::Finalize(7))
            .unwrap();
        assert!(
            prepare < script
                && script < first_pre
                && first_pre < first_remove
                && first_remove < finalize
        );
        let observers = host
            .events
            .iter()
            .filter_map(|event| match event {
                Event::PreDestroy(observer, 7) => Some(*observer),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(observers, [0, 1, 2]);
        assert_eq!(
            host.events
                .iter()
                .filter(|event| matches!(event, Event::Remove(12, 7)))
                .count(),
            2,
            "a member reinserted by the host is departed again from the re-read head"
        );
    }

    struct SweepHost {
        order: Vec<TeamID>,
        facts: HashMap<TeamID, EmptyTeamInstanceFacts>,
        events: Vec<Event>,
        delete_returns: bool,
    }

    impl EmptyTeamSweepHost for SweepHost {
        fn prototype_instance_order(&mut self, _prototype: &str) -> Vec<TeamID> {
            self.events.push(Event::InstanceOrder);
            self.order.clone()
        }

        fn empty_team_facts(&mut self, team: TeamID) -> Option<EmptyTeamInstanceFacts> {
            self.events.push(Event::EmptyFacts(team));
            self.facts.get(&team).copied()
        }

        fn delete_empty_team(&mut self, team: TeamID) -> GameLogicResult<bool> {
            self.events.push(Event::DeleteEmpty(team));
            if self.delete_returns {
                self.order.retain(|candidate| *candidate != team);
                self.facts.remove(&team);
            }
            Ok(self.delete_returns)
        }
    }

    #[test]
    fn empty_sweep_filters_cpp_ineligible_instances_and_restarts_after_delete() {
        let live = EmptyTeamInstanceFacts {
            empty: false,
            active: true,
            controller_default: false,
        };
        let inactive = EmptyTeamInstanceFacts {
            empty: true,
            active: false,
            controller_default: false,
        };
        let default = EmptyTeamInstanceFacts {
            empty: true,
            active: true,
            controller_default: true,
        };
        let eligible = EmptyTeamInstanceFacts {
            empty: true,
            active: true,
            controller_default: false,
        };
        let mut host = SweepHost {
            order: vec![1, 2, 3, 4],
            facts: HashMap::from([(1, live), (2, inactive), (3, default), (4, eligible)]),
            events: Vec::new(),
            delete_returns: true,
        };

        assert_eq!(
            execute_empty_team_sweep("Proto", false, &mut host).unwrap(),
            1
        );
        assert_eq!(
            host.events,
            [
                Event::InstanceOrder,
                Event::EmptyFacts(1),
                Event::EmptyFacts(2),
                Event::EmptyFacts(3),
                Event::EmptyFacts(4),
                Event::DeleteEmpty(4),
                Event::InstanceOrder,
                Event::EmptyFacts(1),
                Event::EmptyFacts(2),
                Event::EmptyFacts(3),
            ]
        );
    }

    #[test]
    fn empty_sweep_never_deletes_singleton_prototypes() {
        let mut host = SweepHost {
            order: vec![1],
            facts: HashMap::from([(
                1,
                EmptyTeamInstanceFacts {
                    empty: true,
                    active: true,
                    controller_default: false,
                },
            )]),
            events: Vec::new(),
            delete_returns: true,
        };

        assert_eq!(
            execute_empty_team_sweep("Proto", true, &mut host).unwrap(),
            0
        );
        assert!(
            !host
                .events
                .iter()
                .any(|event| matches!(event, Event::DeleteEmpty(_)))
        );
    }
}
