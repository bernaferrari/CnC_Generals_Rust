//! Team polygon-area evaluation rules.
//!
//! Concrete objects, trigger-edge storage, and team rosters remain host-owned.
//! This module owns the C++ `Team` filtering and aggregation rules for area
//! membership and enter/exit transitions; hosts supply one synchronous facts
//! row for each roster member in roster order.

use crate::scripting::world::{ScriptTeamAreaMembership, ScriptTeamAreaTransition};
use game_engine::polygon_trigger::PolygonTrigger;
use generals_game_domain::primitives::ObjectID;

/// Facts observed by the owning world for one team member at one polygon.
///
/// `locomotor_surfaces` is the member's valid locomotor surface mask after the
/// host applies the C++ no-AI ground-unit fallback. Enter/exit/inside are the
/// object's tracked edge slots for this exact trigger, not point-in-polygon
/// recomputation, except where the host's legacy object model defines them so.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TeamAreaMemberFacts {
    pub locomotor_surfaces: u32,
    pub effectively_dead: bool,
    pub destroyed: bool,
    pub inert: bool,
    pub projectile: bool,
    pub mine: bool,
    pub inside: bool,
    pub entered: bool,
    pub exited: bool,
}

/// Synchronous member-facts port bound to one owning world.
pub trait TeamAreaHost {
    fn member_facts(
        &mut self,
        object_id: ObjectID,
        trigger: &PolygonTrigger,
        current_frame: u32,
    ) -> Option<TeamAreaMemberFacts>;
}

/// C++ Team.cpp `locoSetMatches` input-bit normalization: authored bit 0 is
/// ground and authored bit 1 is shifted onto the airborne locomotor bit.
pub fn team_area_considered_surfaces(surfaces_allowed: u32) -> u32 {
    (surfaces_allowed & 0x01) | ((surfaces_allowed & 0x02) << 2)
}

fn counts_for_area(facts: &TeamAreaMemberFacts, considered_surfaces: u32) -> bool {
    (facts.locomotor_surfaces & considered_surfaces) != 0
        && !facts.effectively_dead
        && !facts.inert
}

fn counts_as_object(facts: &TeamAreaMemberFacts) -> bool {
    !facts.effectively_dead
        && !facts.destroyed
        && !facts.projectile
        && !facts.inert
        && !facts.mine
}

fn observe_members<H>(
    member_ids: &[ObjectID],
    surfaces_allowed: u32,
    trigger: &PolygonTrigger,
    current_frame: u32,
    host: &mut H,
    mut observe: impl FnMut(ObjectID, &TeamAreaMemberFacts, bool),
) where
    H: TeamAreaHost + ?Sized,
{
    let considered_surfaces = team_area_considered_surfaces(surfaces_allowed);
    for &object_id in member_ids {
        let Some(facts) = host.member_facts(object_id, trigger, current_frame) else {
            continue;
        };
        let considered = counts_for_area(&facts, considered_surfaces);
        observe(object_id, &facts, considered);
    }
}

/// C++ `Team::didAllEnter`, `didPartialEnter`, `didAllExit`, and
/// `didPartialExit`. Roster order, missing-member skips, surface/dead/inert
/// filters, and the exact aggregate expressions are owned here. In particular
/// `didAllEnter` preserves the original `entered && !outside` expression; its
/// local `anyConsidered` is diagnostic-only in C++ and is not part of the result.
pub fn evaluate_team_area_transition<H>(
    transition: ScriptTeamAreaTransition,
    entered_or_exited: bool,
    member_ids: &[ObjectID],
    surfaces_allowed: u32,
    trigger: &PolygonTrigger,
    current_frame: u32,
    host: &mut H,
) -> bool
where
    H: TeamAreaHost + ?Sized,
{
    if !entered_or_exited {
        return false;
    }

    let mut any_considered = false;
    let mut entered = false;
    let mut outside = false;
    let mut exited = false;
    let mut inside = false;
    observe_members(
        member_ids,
        surfaces_allowed,
        trigger,
        current_frame,
        host,
        |_, facts, considered| {
            if !considered {
                return;
            }
            any_considered = true;
            match transition {
                ScriptTeamAreaTransition::AllEntered
                | ScriptTeamAreaTransition::PartiallyEntered => {
                    if facts.entered {
                        entered = true;
                    } else if !facts.inside {
                        outside = true;
                    }
                }
                ScriptTeamAreaTransition::AllExited
                | ScriptTeamAreaTransition::PartiallyExited => {
                    if facts.exited {
                        exited = true;
                    } else if facts.inside {
                        inside = true;
                    }
                }
            }
        },
    );

    match transition {
        ScriptTeamAreaTransition::AllEntered => entered && !outside,
        ScriptTeamAreaTransition::PartiallyEntered => entered,
        ScriptTeamAreaTransition::AllExited => any_considered && exited && !inside,
        ScriptTeamAreaTransition::PartiallyExited => exited,
    }
}

/// C++ `Team::{allInside,noneInside,someInsideSomeOutside}` inputs plus the
/// independent `Team::hasAnyObjects` census. `has_any_objects` deliberately is
/// not surface-filtered: it is the precondition used by `allInside` before the
/// area walk begins.
pub fn evaluate_team_area_membership<H>(
    member_ids: &[ObjectID],
    surfaces_allowed: u32,
    trigger: &PolygonTrigger,
    current_frame: u32,
    host: &mut H,
) -> ScriptTeamAreaMembership
where
    H: TeamAreaHost + ?Sized,
{
    let mut membership = ScriptTeamAreaMembership::default();
    observe_members(
        member_ids,
        surfaces_allowed,
        trigger,
        current_frame,
        host,
        |_, facts, considered| {
            if counts_as_object(facts) {
                membership.has_any_objects = true;
            }
            if !considered {
                return;
            }
            membership.any_considered = true;
            if facts.inside {
                membership.any_inside = true;
            } else {
                membership.any_outside = true;
            }
        },
    );
    membership
}

/// C++ `Team::allInside`, including the prior `hasAnyObjects` gate.
pub fn team_area_all_inside(membership: ScriptTeamAreaMembership) -> bool {
    membership.has_any_objects && membership.any_considered && !membership.any_outside
}

/// C++ `Team::someInsideSomeOutside`.
pub fn team_area_some_inside_some_outside(membership: ScriptTeamAreaMembership) -> bool {
    membership.any_considered && membership.any_inside && membership.any_outside
}

/// C++ `Team::noneInside`.
pub fn team_area_none_inside(membership: ScriptTeamAreaMembership) -> bool {
    membership.any_considered && !membership.any_inside
}

/// C++ `evaluateTeamInsideAreaPartially`:
/// `someInsideSomeOutside || allInside`.
pub fn team_area_partially_inside(membership: ScriptTeamAreaMembership) -> bool {
    team_area_some_inside_some_outside(membership) || team_area_all_inside(membership)
}

/// C++ `evaluateTeamOutsideAreaEntirely`.
pub fn team_area_outside_entirely(membership: ScriptTeamAreaMembership) -> bool {
    !(team_area_all_inside(membership) || team_area_partially_inside(membership))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pathfinding::{SURFACE_AIR, SURFACE_GROUND};
    use std::cell::RefCell;
    use std::collections::HashMap;

    struct FactsHost {
        facts: HashMap<ObjectID, TeamAreaMemberFacts>,
        calls: RefCell<Vec<ObjectID>>,
    }

    impl FactsHost {
        fn new(rows: &[(ObjectID, TeamAreaMemberFacts)]) -> Self {
            Self {
                facts: rows.iter().copied().collect(),
                calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl TeamAreaHost for FactsHost {
        fn member_facts(
            &mut self,
            object_id: ObjectID,
            _trigger: &PolygonTrigger,
            _current_frame: u32,
        ) -> Option<TeamAreaMemberFacts> {
            self.calls.borrow_mut().push(object_id);
            self.facts.get(&object_id).copied()
        }
    }

    fn trigger() -> PolygonTrigger {
        PolygonTrigger::new(
            7,
            "Area".into(),
            vec![
                glam::IVec3::new(0, 0, 0),
                glam::IVec3::new(10, 0, 0),
                glam::IVec3::new(10, 10, 0),
                glam::IVec3::new(0, 10, 0),
            ],
        )
    }

    fn ground() -> TeamAreaMemberFacts {
        TeamAreaMemberFacts {
            locomotor_surfaces: SURFACE_GROUND,
            ..Default::default()
        }
    }

    #[test]
    fn surface_bits_follow_cpp_locomotor_mapping() {
        assert_eq!(team_area_considered_surfaces(0), 0);
        assert_eq!(team_area_considered_surfaces(1), SURFACE_GROUND);
        assert_eq!(team_area_considered_surfaces(2), SURFACE_AIR);
        assert_eq!(team_area_considered_surfaces(3), SURFACE_GROUND | SURFACE_AIR);
    }

    #[test]
    fn transition_filters_in_roster_order_and_uses_exact_all_enter_expression() {
        let trigger = trigger();
        let mut rows = HashMap::new();
        rows.insert(
            9,
            TeamAreaMemberFacts {
                entered: true,
                inside: true,
                ..ground()
            },
        );
        rows.insert(
            8,
            TeamAreaMemberFacts {
                inert: true,
                inside: false,
                ..ground()
            },
        );
        rows.insert(
            7,
            TeamAreaMemberFacts {
                inside: true,
                ..ground()
            },
        );
        let mut host = FactsHost::new(&rows.iter().map(|(id, facts)| (*id, *facts)).collect::<Vec<_>>());

        assert!(evaluate_team_area_transition(
            ScriptTeamAreaTransition::AllEntered,
            true,
            &[9, 8, 7, 404],
            1,
            &trigger,
            30,
            &mut host,
        ));
        assert_eq!(*host.calls.borrow(), [9, 8, 7, 404]);

        assert!(!evaluate_team_area_transition(
            ScriptTeamAreaTransition::AllEntered,
            false,
            &[9, 7],
            1,
            &trigger,
            30,
            &mut host,
        ));
    }

    #[test]
    fn exit_aggregation_requires_a_considered_member() {
        let trigger = trigger();
        let exited = TeamAreaMemberFacts {
            exited: true,
            inside: false,
            ..ground()
        };
        let mut host = FactsHost::new(&[(3, exited)]);

        assert!(evaluate_team_area_transition(
            ScriptTeamAreaTransition::AllExited,
            true,
            &[3],
            1,
            &trigger,
            30,
            &mut host,
        ));
        assert!(!evaluate_team_area_transition(
            ScriptTeamAreaTransition::AllExited,
            true,
            &[404],
            1,
            &trigger,
            30,
            &mut host,
        ));
    }

    #[test]
    fn membership_tracks_has_any_objects_independently_of_surface_filtering() {
        let trigger = trigger();
        let air_inside = TeamAreaMemberFacts {
            locomotor_surfaces: SURFACE_AIR,
            inside: true,
            ..Default::default()
        };
        let mut host = FactsHost::new(&[(1, air_inside)]);

        let membership = evaluate_team_area_membership(&[1], 1, &trigger, 30, &mut host);

        assert!(membership.has_any_objects);
        assert!(!membership.any_considered);
        assert!(!team_area_all_inside(membership));

        let mut projectile_only = FactsHost::new(&[(2, TeamAreaMemberFacts {
            projectile: true,
            inside: true,
            ..ground()
        })]);
        let projectile_membership =
            evaluate_team_area_membership(&[2], 1, &trigger, 30, &mut projectile_only);
        assert!(projectile_membership.any_considered);
        assert!(projectile_membership.any_inside);
        assert!(!team_area_all_inside(projectile_membership));
        assert!(!team_area_partially_inside(projectile_membership));
        assert!(team_area_outside_entirely(projectile_membership));
    }

    #[test]
    fn membership_aggregation_matches_inside_queries() {
        let membership = ScriptTeamAreaMembership {
            any_considered: true,
            any_inside: true,
            any_outside: true,
            has_any_objects: true,
        };
        assert!(team_area_some_inside_some_outside(membership));
        assert!(team_area_partially_inside(membership));
        assert!(!team_area_none_inside(membership));
        assert!(!team_area_outside_entirely(membership));

        let all_inside = ScriptTeamAreaMembership {
            any_considered: true,
            any_inside: true,
            any_outside: false,
            has_any_objects: true,
        };
        assert!(team_area_all_inside(all_inside));
        assert!(team_area_partially_inside(all_inside));
        assert!(!team_area_outside_entirely(all_inside));

        let outside = ScriptTeamAreaMembership {
            any_considered: true,
            any_inside: false,
            any_outside: true,
            has_any_objects: true,
        };
        assert!(team_area_none_inside(outside));
        assert!(team_area_outside_entirely(outside));
    }
}
