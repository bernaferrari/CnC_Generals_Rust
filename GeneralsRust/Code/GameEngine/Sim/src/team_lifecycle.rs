//! Team member kill/delete selection and effect ordering.
//!
//! Object storage, container eviction, damage, death, neutral transfer, and
//! script callbacks remain host effects. This module owns the C++ Team
//! lifecycle scan order: collect evacuation candidates, evacuate, re-read the
//! roster, collect kill targets before killing, while delete evaluates and
//! destroys members inline.

use crate::GameLogicResult;
use generals_game_domain::primitives::ObjectID;

/// C++ Team::deleteTeam or Team::killTeam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamLifecycleMode {
    Delete { ignore_dead: bool },
    Kill,
}

/// Host-observed facts for one roster member at the scan point.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TeamLifecycleMemberFacts {
    pub destroyed: bool,
    pub effectively_dead: bool,
    pub occupied: bool,
    pub beacon: bool,
    pub tech_building: bool,
    pub same_team: bool,
}

/// One synchronous owning-world surface for Team member lifecycle effects.
pub trait TeamLifecycleHost {
    /// Current roster order for the exact team instance.
    fn roster_members(&mut self) -> Vec<ObjectID>;

    /// Facts for one object, or None when the object is absent from this world.
    fn member_facts(&mut self, object_id: ObjectID) -> Option<TeamLifecycleMemberFacts>;

    fn evacuate_container(&mut self, object_id: ObjectID) -> GameLogicResult<()>;
    fn destroy_object(&mut self, object_id: ObjectID) -> GameLogicResult<()>;
    fn transfer_to_neutral(&mut self, object_id: ObjectID) -> GameLogicResult<()>;
    fn kill_object(&mut self, object_id: ObjectID) -> GameLogicResult<()>;
}

fn evacuation_candidate(mode: TeamLifecycleMode, facts: TeamLifecycleMemberFacts) -> bool {
    if !facts.occupied {
        return false;
    }
    match mode {
        // Team::deleteTeam's default-team pre-pass has no dead/destroyed filter.
        TeamLifecycleMode::Delete { .. } => true,
        // Team::evacuateTeam skips destroyed and effectively-dead containers.
        TeamLifecycleMode::Kill => !facts.destroyed && !facts.effectively_dead,
    }
}

fn kill_action(facts: TeamLifecycleMemberFacts) -> Option<KillAction> {
    if facts.destroyed || (facts.effectively_dead && !facts.beacon) || !facts.same_team {
        return None;
    }
    Some(if facts.tech_building {
        KillAction::TransferToNeutral
    } else {
        KillAction::Kill
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KillAction {
    TransferToNeutral,
    Kill,
}

/// Execute the member-effect portion of C++ Team::deleteTeam/Team::killTeam.
///
/// `is_default_team` is the controller/default-team precondition for delete's
/// evacuation pre-pass. Kill always evacuates first. Kill's post-evacuation
/// roster scan freezes target selection before any kill/transfer effect runs;
/// delete intentionally evaluates each member immediately before destroying it.
pub fn execute_team_lifecycle<H>(
    mode: TeamLifecycleMode,
    is_default_team: bool,
    host: &mut H,
) -> GameLogicResult<()>
where
    H: TeamLifecycleHost + ?Sized,
{
    let evacuate = match mode {
        TeamLifecycleMode::Delete { .. } => is_default_team,
        TeamLifecycleMode::Kill => true,
    };
    if evacuate {
        let initial_roster = host.roster_members();
        let mut containers = Vec::new();
        for object_id in initial_roster {
            let Some(facts) = host.member_facts(object_id) else {
                continue;
            };
            if evacuation_candidate(mode, facts) {
                containers.push(object_id);
            }
        }
        for object_id in containers {
            host.evacuate_container(object_id)?;
        }
    }

    let roster = host.roster_members();
    match mode {
        TeamLifecycleMode::Delete { ignore_dead } => {
            for object_id in roster {
                let Some(facts) = host.member_facts(object_id) else {
                    continue;
                };
                if ignore_dead && facts.effectively_dead {
                    continue;
                }
                host.destroy_object(object_id)?;
            }
        }
        TeamLifecycleMode::Kill => {
            let mut actions = Vec::new();
            for object_id in roster {
                let Some(facts) = host.member_facts(object_id) else {
                    continue;
                };
                if let Some(action) = kill_action(facts) {
                    actions.push((object_id, action));
                }
            }
            for (object_id, action) in actions {
                match action {
                    KillAction::TransferToNeutral => host.transfer_to_neutral(object_id)?,
                    KillAction::Kill => host.kill_object(object_id)?,
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Event {
        Roster,
        Facts(ObjectID),
        Evacuate(ObjectID),
        Destroy(ObjectID),
        Transfer(ObjectID),
        Kill(ObjectID),
    }

    struct Host {
        roster: Vec<ObjectID>,
        facts: HashMap<ObjectID, TeamLifecycleMemberFacts>,
        events: Vec<Event>,
        mutate_on_evacuate: Option<Box<dyn FnMut(&mut Self)>>,
    }

    impl Host {
        fn new(roster: &[ObjectID], facts: &[(ObjectID, TeamLifecycleMemberFacts)]) -> Self {
            Self {
                roster: roster.to_vec(),
                facts: facts.iter().copied().collect(),
                events: Vec::new(),
                mutate_on_evacuate: None,
            }
        }

        fn events(&self) -> &[Event] {
            &self.events
        }
    }

    impl TeamLifecycleHost for Host {
        fn roster_members(&mut self) -> Vec<ObjectID> {
            self.events.push(Event::Roster);
            self.roster.clone()
        }

        fn member_facts(&mut self, object_id: ObjectID) -> Option<TeamLifecycleMemberFacts> {
            self.events.push(Event::Facts(object_id));
            self.facts.get(&object_id).copied()
        }

        fn evacuate_container(&mut self, object_id: ObjectID) -> GameLogicResult<()> {
            self.events.push(Event::Evacuate(object_id));
            if let Some(mut mutate) = self.mutate_on_evacuate.take() {
                mutate(self);
            }
            Ok(())
        }

        fn destroy_object(&mut self, object_id: ObjectID) -> GameLogicResult<()> {
            self.events.push(Event::Destroy(object_id));
            Ok(())
        }

        fn transfer_to_neutral(&mut self, object_id: ObjectID) -> GameLogicResult<()> {
            self.events.push(Event::Transfer(object_id));
            Ok(())
        }

        fn kill_object(&mut self, object_id: ObjectID) -> GameLogicResult<()> {
            self.events.push(Event::Kill(object_id));
            Ok(())
        }
    }

    fn live() -> TeamLifecycleMemberFacts {
        TeamLifecycleMemberFacts {
            same_team: true,
            ..Default::default()
        }
    }

    #[test]
    fn kill_evacuates_then_scans_fresh_roster_and_freezes_targets_before_effects() {
        let occupied = TeamLifecycleMemberFacts {
            occupied: true,
            ..live()
        };
        let dead_occupied = TeamLifecycleMemberFacts {
            occupied: true,
            effectively_dead: true,
            ..live()
        };
        let beacon_dead = TeamLifecycleMemberFacts {
            effectively_dead: true,
            beacon: true,
            ..live()
        };
        let tech = TeamLifecycleMemberFacts {
            tech_building: true,
            ..live()
        };
        let foreign = TeamLifecycleMemberFacts::default();
        let mut host = Host::new(
            &[1, 2, 3, 4, 5, 6],
            &[
                (1, occupied),
                (2, dead_occupied),
                (3, beacon_dead),
                (4, tech),
                (5, foreign),
                (6, live()),
            ],
        );
        host.mutate_on_evacuate = Some(Box::new(|host| {
            host.roster.retain(|id| *id != 2);
            host.facts.insert(
                6,
                TeamLifecycleMemberFacts {
                    effectively_dead: true,
                    ..live()
                },
            );
        }));

        execute_team_lifecycle(TeamLifecycleMode::Kill, false, &mut host).unwrap();

        assert_eq!(
            host.events(),
            &[
                Event::Roster,
                Event::Facts(1),
                Event::Facts(2),
                Event::Facts(3),
                Event::Facts(4),
                Event::Facts(5),
                Event::Facts(6),
                Event::Evacuate(1),
                Event::Roster,
                Event::Facts(1),
                Event::Facts(3),
                Event::Facts(4),
                Event::Facts(5),
                Event::Facts(6),
                Event::Kill(1),
                Event::Kill(3),
                Event::Transfer(4),
            ],
            "kill target selection completes before the first kill/transfer effect"
        );
    }

    #[test]
    fn kill_requires_occupancy_for_evacuation_and_skips_missing_facts() {
        let mut host = Host::new(
            &[1, 2, 3],
            &[
                (
                    1,
                    TeamLifecycleMemberFacts {
                        destroyed: true,
                        occupied: true,
                        ..live()
                    },
                ),
                (2, live()),
            ],
        );

        execute_team_lifecycle(TeamLifecycleMode::Kill, false, &mut host).unwrap();

        assert!(!host.events().contains(&Event::Evacuate(1)));
        assert_eq!(
            host.events()
                .iter()
                .filter(|event| matches!(event, Event::Kill(_)))
                .collect::<Vec<_>>(),
            [&Event::Kill(2)]
        );
    }

    #[test]
    fn delete_evacuates_only_default_team_and_inline_destroy_order_is_roster_order() {
        let dead = TeamLifecycleMemberFacts {
            occupied: true,
            effectively_dead: true,
            ..live()
        };
        for (is_default, expect_evacuate) in [(false, false), (true, true)] {
            let mut host = Host::new(&[1, 2], &[(1, dead), (2, live())]);
            execute_team_lifecycle(
                TeamLifecycleMode::Delete { ignore_dead: false },
                is_default,
                &mut host,
            )
            .unwrap();
            assert_eq!(
                host.events().contains(&Event::Evacuate(1)),
                expect_evacuate
            );
            let destroy_phase = host
                .events()
                .iter()
                .skip(host.events().iter().position(|event| matches!(event, Event::Destroy(1))).unwrap())
                .cloned()
                .collect::<Vec<_>>();
            assert_eq!(
                destroy_phase,
                [
                    Event::Destroy(1),
                    Event::Facts(2),
                    Event::Destroy(2)
                ],
                "delete has no collect phase after evacuation"
            );
            let first_destroy_scan = host
                .events()
                .iter()
                .position(|event| matches!(event, Event::Destroy(1)))
                .unwrap();
            assert_eq!(host.events()[first_destroy_scan - 1], Event::Facts(1));
        }
    }

    #[test]
    fn delete_living_skips_effectively_dead_but_not_zeroed_or_missing_objects() {
        let dead = TeamLifecycleMemberFacts {
            effectively_dead: true,
            ..live()
        };
        let mut host = Host::new(&[1, 2, 3], &[(1, dead), (3, live())]);

        execute_team_lifecycle(
            TeamLifecycleMode::Delete { ignore_dead: true },
            false,
            &mut host,
        )
        .unwrap();

        assert!(!host.events().contains(&Event::Destroy(1)));
        assert!(!host.events().contains(&Event::Destroy(2)));
        assert!(host.events().contains(&Event::Destroy(3)));
    }
}
