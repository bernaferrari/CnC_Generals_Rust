//! Team production and recruitment decision arithmetic.
//!
//! Simulation-owned core of C++ `AIPlayer::selectTeamToBuild`,
//! `AIPlayer::buildSpecificAITeam` work-order construction, and
//! `Team::tryToRecruit` (`AIPlayer.cpp`, `AISkirmishPlayer.cpp`, `Team.cpp`).
//! Hosts supply already-resolved object/team facts in world scan order; this
//! module performs no object lookup and selects no ambient world.

use generals_game_domain::primitives::ObjectID;

/// Sentinel used by C++ `AIPlayer::selectTeamToBuild` before any eligible
/// prototype has been admitted.
pub const INVALID_TEAM_PRODUCTION_PRIORITY: i32 = -99999;

/// One object row in the C++ `Team::tryToRecruit` scan.
///
/// `planar_x`/`planar_y` are the leftover ground-plane coordinates used by
/// C++ (`Coord3D.x`, `Coord3D.y`), not a host 3D projection. Boolean facts are
/// resolved by the receiving world because object storage, controller facts,
/// template equivalence, and team instance state are host-owned.
#[derive(Debug, Clone, PartialEq)]
pub struct TeamRecruitmentCandidate {
    pub object_id: ObjectID,
    pub template_matches: bool,
    pub controlled_by_requesting_player: bool,
    pub source_team_active: bool,
    pub source_team_production_priority: i32,
    pub source_prototype_ai_recruitable: bool,
    pub source_recruitability_set: bool,
    pub source_recruitable: bool,
    pub source_default_team: bool,
    pub object_ai_recruitable: bool,
    pub disabled_held: bool,
    pub planar_x: f32,
    pub planar_y: f32,
}

impl TeamRecruitmentCandidate {
    #[allow(clippy::too_many_arguments)]
    pub fn new(object_id: ObjectID, planar_x: f32, planar_y: f32) -> Self {
        Self {
            object_id,
            template_matches: true,
            controlled_by_requesting_player: true,
            source_team_active: true,
            source_team_production_priority: 0,
            source_prototype_ai_recruitable: true,
            source_recruitability_set: false,
            source_recruitable: false,
            source_default_team: false,
            object_ai_recruitable: true,
            disabled_held: false,
            planar_x,
            planar_y,
        }
    }
}

/// C++ `Team::tryToRecruit`.
///
/// `max_dist` is the squared radius seed exactly as in C++: the initial best
/// distance is `maxDist * maxDist`. Exact ties replace the incumbent because
/// C++ skips only strictly greater distances, and the default-team fallback can seed
/// a candidate outside the nominal radius when no other recruit has been
/// found yet.
pub fn select_recruit_candidate(
    home_x: f32,
    home_y: f32,
    max_dist: f32,
    destination_production_priority: i32,
    candidates: impl IntoIterator<Item = TeamRecruitmentCandidate>,
) -> Option<ObjectID> {
    let mut recruit = None;
    let mut dist_sqr = max_dist * max_dist;

    for candidate in candidates {
        if !candidate.template_matches {
            continue;
        }
        if !candidate.controlled_by_requesting_player {
            continue;
        }
        if !candidate.source_team_active {
            continue;
        }
        if candidate.source_team_production_priority >= destination_production_priority {
            continue;
        }

        let mut team_is_recruitable = candidate.source_default_team;
        if candidate.source_prototype_ai_recruitable {
            team_is_recruitable = true;
        }
        if candidate.source_recruitability_set {
            team_is_recruitable = candidate.source_recruitable;
        }
        if !team_is_recruitable {
            continue;
        }
        if !candidate.object_ai_recruitable {
            continue;
        }
        if candidate.disabled_held {
            continue;
        }

        let dx = home_x - candidate.planar_x;
        let dy = home_y - candidate.planar_y;
        let candidate_dist_sqr = dx * dx + dy * dy;

        if candidate.source_default_team && recruit.is_none() {
            recruit = Some(candidate.object_id);
            dist_sqr = candidate_dist_sqr;
        }
        if candidate_dist_sqr > dist_sqr {
            continue;
        }
        dist_sqr = candidate_dist_sqr;
        recruit = Some(candidate.object_id);
    }

    recruit
}

/// Eligible production prototypes and their C++ highest-priority arithmetic.
#[derive(Debug, Clone)]
pub struct TeamProductionChoiceSet<T> {
    entries: Vec<(T, i32)>,
    highest_priority: i32,
}

impl<T> Default for TeamProductionChoiceSet<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> TeamProductionChoiceSet<T> {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            highest_priority: INVALID_TEAM_PRODUCTION_PRIORITY,
        }
    }

    /// Admit one prototype for which `isAGoodIdeaToBuildTeam` was true.
    /// Admission order is the prototype iteration order supplied by the host.
    pub fn admit(&mut self, prototype: T, production_priority: i32) {
        if production_priority > self.highest_priority {
            self.highest_priority = production_priority;
        }
        self.entries.push((prototype, production_priority));
    }

    pub fn highest_priority(&self) -> i32 {
        self.highest_priority
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// C++ new-team selection: filter to the highest admitted priority and
    /// consume exactly one inclusive random-index draw, even when only one
    /// candidate tied. The closure receives `count - 1` and must return an
    /// index in `0..=count-1` from the host's logic-RNG stream.
    pub fn choose_new_team(&self, draw_index: impl FnOnce(u32) -> usize) -> Option<T>
    where
        T: Clone,
    {
        if self.highest_priority == INVALID_TEAM_PRODUCTION_PRIORITY {
            return None;
        }
        let tied: Vec<&T> = self
            .entries
            .iter()
            .filter(|(_, priority)| *priority == self.highest_priority)
            .map(|(prototype, _)| prototype)
            .collect();
        let upper = tied.len().checked_sub(1)?;
        let which = draw_index(upper as u32);
        tied.get(which).map(|prototype| (*prototype).clone())
    }
}

/// Authored unit row supplied to C++ `buildSpecificAITeam` work-order setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamBuildUnitSpec {
    pub template_name: String,
    pub min_units: i32,
    pub max_units: i32,
    pub template_known: bool,
}

/// C++ work-order decision facts before a host wraps them in its concrete
/// production-order type. `num_required` is unsigned because both production
/// hosts store nonnegative queue counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamBuildWorkOrderPlan {
    pub template_name: String,
    pub num_required: u32,
    pub required: bool,
}

/// Construct the ordered C++ build work-order plan.
///
/// For each known template row, the optional `(max-min)` order is prepended in
/// the first pass; the required `min` order is prepended in the second pass.
/// The double prepend preserves C++ deque order exactly.
pub fn plan_team_build_work_orders(
    units: impl IntoIterator<Item = TeamBuildUnitSpec>,
) -> Vec<TeamBuildWorkOrderPlan> {
    let units: Vec<TeamBuildUnitSpec> = units.into_iter().collect();
    let mut plans = Vec::new();

    for unit in &units {
        if !unit.template_known {
            continue;
        }
        let count = unit.max_units - unit.min_units;
        if count <= 0 {
            continue;
        }
        plans.insert(
            0,
            TeamBuildWorkOrderPlan {
                template_name: unit.template_name.clone(),
                num_required: count as u32,
                required: false,
            },
        );
    }

    for unit in &units {
        if !unit.template_known {
            continue;
        }
        plans.insert(
            0,
            TeamBuildWorkOrderPlan {
                template_name: unit.template_name.clone(),
                num_required: unit.min_units.max(0) as u32,
                required: true,
            },
        );
    }

    plans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: ObjectID, x: f32, y: f32) -> TeamRecruitmentCandidate {
        TeamRecruitmentCandidate::new(id, x, y)
    }

    #[test]
    fn recruitment_applies_cpp_filters_and_recruitability_override() {
        let mut priority_blocked = candidate(2, 1.0, 0.0);
        priority_blocked.source_team_production_priority = 10;
        let mut inactive = candidate(3, 1.0, 0.0);
        inactive.source_team_active = false;
        let mut prototype_blocked = candidate(4, 1.0, 0.0);
        prototype_blocked.source_prototype_ai_recruitable = false;
        let mut explicit_override = candidate(5, 1.0, 0.0);
        explicit_override.source_prototype_ai_recruitable = false;
        explicit_override.source_recruitability_set = true;
        explicit_override.source_recruitable = true;
        let mut wrong_controller = candidate(6, 1.0, 0.0);
        wrong_controller.controlled_by_requesting_player = false;
        let mut ai_blocked = candidate(7, 1.0, 0.0);
        ai_blocked.object_ai_recruitable = false;
        let mut held = candidate(8, 1.0, 0.0);
        held.disabled_held = true;

        let selected = select_recruit_candidate(
            0.0,
            0.0,
            100.0,
            10,
            vec![
                priority_blocked,
                inactive,
                prototype_blocked,
                explicit_override,
                wrong_controller,
                ai_blocked,
                held,
            ],
        );

        assert_eq!(selected, Some(5));
    }

    #[test]
    fn recruitment_ranks_planar_distance_and_replaces_on_exact_tie() {
        let farther_first = candidate(2, 4.0, 0.0);
        let tie = candidate(3, 0.0, 4.0);
        let nearer = candidate(4, 1.0, 0.0);

        assert_eq!(
            select_recruit_candidate(0.0, 0.0, 100.0, 10, vec![farther_first, tie, nearer]),
            Some(4)
        );

        let first_tie = candidate(5, 4.0, 0.0);
        let second_tie = candidate(6, 0.0, 4.0);
        assert_eq!(
            select_recruit_candidate(0.0, 0.0, 100.0, 10, vec![first_tie, second_tie]),
            Some(6),
            "C++ only skips strictly greater distances, so an exact tie replaces the incumbent"
        );
    }

    #[test]
    fn default_team_fallback_can_seed_outside_radius_but_loses_to_closer_recruit() {
        let mut far_default = candidate(2, 200.0, 0.0);
        far_default.source_default_team = true;
        far_default.source_prototype_ai_recruitable = false;
        assert_eq!(
            select_recruit_candidate(0.0, 0.0, 10.0, 10, vec![far_default.clone()]),
            Some(2),
            "C++ seeds the first default-team object before applying the distance test"
        );

        let closer_non_default = candidate(3, 5.0, 0.0);
        assert_eq!(
            select_recruit_candidate(0.0, 0.0, 10.0, 10, vec![far_default, closer_non_default]),
            Some(3)
        );
    }

    #[test]
    fn production_choice_tracks_highest_priority_and_consumes_one_draw_for_singleton() {
        let mut choices = TeamProductionChoiceSet::new();
        choices.admit("low".to_string(), 5);
        choices.admit("high-a".to_string(), 9);
        choices.admit("high-b".to_string(), 9);

        assert_eq!(choices.highest_priority(), 9);
        let mut draws = 0;
        let selected = choices.choose_new_team(|upper| {
            draws += 1;
            assert_eq!(upper, 1);
            1
        });
        assert_eq!(selected.as_deref(), Some("high-b"));
        assert_eq!(draws, 1);

        let mut singleton = TeamProductionChoiceSet::new();
        singleton.admit("only".to_string(), 1);
        let mut singleton_draws = 0;
        assert_eq!(
            singleton.choose_new_team(|upper| {
                singleton_draws += 1;
                assert_eq!(upper, 0);
                0
            }),
            Some("only".to_string())
        );
        assert_eq!(
            singleton_draws, 1,
            "C++ consumes the RNG draw even for one candidate"
        );

        assert!(
            TeamProductionChoiceSet::<String>::new()
                .choose_new_team(|_| panic!("no eligible candidate must not draw"))
                .is_none()
        );
    }

    #[test]
    fn work_order_plan_preserves_cpp_double_prepend_order_and_filters_unknowns() {
        let plans = plan_team_build_work_orders(vec![
            TeamBuildUnitSpec {
                template_name: "a".into(),
                min_units: 1,
                max_units: 4,
                template_known: true,
            },
            TeamBuildUnitSpec {
                template_name: "unknown".into(),
                min_units: 2,
                max_units: 5,
                template_known: false,
            },
            TeamBuildUnitSpec {
                template_name: "b".into(),
                min_units: 2,
                max_units: 2,
                template_known: true,
            },
        ]);

        assert_eq!(
            plans,
            vec![
                TeamBuildWorkOrderPlan {
                    template_name: "b".into(),
                    num_required: 2,
                    required: true,
                },
                TeamBuildWorkOrderPlan {
                    template_name: "a".into(),
                    num_required: 1,
                    required: true,
                },
                TeamBuildWorkOrderPlan {
                    template_name: "a".into(),
                    num_required: 3,
                    required: false,
                },
            ]
        );
    }
}
