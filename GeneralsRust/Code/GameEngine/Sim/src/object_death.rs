//! Object death phase decisions that are independent of object storage.
//!
//! Concrete object lookup, partition storage, interpreter loans, script
//! execution, damage, FX, and every object mutation remain host effects. This
//! module owns portable `Object::onDie` admission and ordering chains so the
//! receiving world decides phase entry and selection without sharing object
//! state across instances.

use crate::GameLogicResult;
use crate::team::TeamID;
use generals_game_domain::primitives::ObjectID;

/// Host-observed death and membership facts for the object entering onDie.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectDeathNotificationFacts {
    /// Exact team instance bound to the object at the notification boundary.
    pub current_team: Option<TeamID>,
    /// The object birth whose death started is still the installed object.
    ///
    /// C++ uses object pointers, so replacement under the same numeric ID is
    /// impossible. Rust hosts prove this pointer-equivalent admission fact
    /// explicitly after reentrant Die/spawner callbacks.
    pub exact_instance_live: bool,
    /// The admitted Object::onDie callback has started for this birth.
    pub on_die_started: bool,
}

/// Host-resolved script callback facts for one exact team instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamObjectDeathScript {
    pub name: String,
    pub controlling_player: Option<u32>,
}

/// Owning-world surface for the synchronous object-death team notification.
pub trait ObjectDeathNotificationHost {
    /// Read the dying object's current exact membership without retargeting or
    /// creating a same-name team.
    fn object_death_notification_facts(
        &mut self,
        object_id: ObjectID,
    ) -> Option<ObjectDeathNotificationFacts>;

    /// Resolve the script configured on this exact team instance. `None`
    /// means the instance no longer exists; an empty name means its template
    /// has no unit-destroyed script.
    fn team_object_death_script(&mut self, team: TeamID) -> Option<TeamObjectDeathScript>;

    /// Execute the script synchronously with the exact team as its calling
    /// team and the team controller as its current player. Interpreter borrowing
    /// and all script actions are host effects.
    fn run_team_object_death_script(
        &mut self,
        team: TeamID,
        script: &str,
        controlling_player: Option<u32>,
    ) -> GameLogicResult<()>;
}

/// C++ script lookup performs no work for an empty string or `"<none>"`.
pub fn executable_team_object_death_script(name: &str) -> bool {
    !name.is_empty() && name != "<none>"
}

/// Execute the portable portion of C++ `Object::onDie` team notification.
///
/// Returns true only when the synchronous script invocation was admitted. The
/// caller remains responsible for placing this phase after Die modules,
/// radar/decal cleanup, spawner notification, and partition maintenance, and
/// before EVA, idle-worker, and reconstruction notifications.
pub fn execute_object_death_team_notification<H>(
    host: &mut H,
    object_id: ObjectID,
) -> GameLogicResult<bool>
where
    H: ObjectDeathNotificationHost + ?Sized,
{
    let Some(facts) = host.object_death_notification_facts(object_id) else {
        return Ok(false);
    };
    if !facts.exact_instance_live || !facts.on_die_started {
        return Ok(false);
    }
    let Some(team) = facts.current_team else {
        return Ok(false);
    };
    let Some(script) = host.team_object_death_script(team) else {
        return Ok(false);
    };
    if !executable_team_object_death_script(&script.name) {
        return Ok(false);
    }
    host.run_team_object_death_script(team, &script.name, script.controlling_player)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Event {
        ObjectFacts(ObjectID),
        TeamFacts(TeamID),
        Run(TeamID, String, Option<u32>),
    }

    struct Host {
        objects: HashMap<ObjectID, ObjectDeathNotificationFacts>,
        scripts: HashMap<TeamID, Option<TeamObjectDeathScript>>,
        events: Vec<Event>,
    }

    impl Host {
        fn member(script: &str) -> Self {
            let mut objects = HashMap::new();
            objects.insert(
                11,
                ObjectDeathNotificationFacts {
                    current_team: Some(7),
                    exact_instance_live: true,
                    on_die_started: true,
                },
            );
            let mut scripts = HashMap::new();
            scripts.insert(
                7,
                Some(TeamObjectDeathScript {
                    name: script.into(),
                    controlling_player: Some(3),
                }),
            );
            Self {
                objects,
                scripts,
                events: Vec::new(),
            }
        }
    }

    impl ObjectDeathNotificationHost for Host {
        fn object_death_notification_facts(
            &mut self,
            object_id: ObjectID,
        ) -> Option<ObjectDeathNotificationFacts> {
            self.events.push(Event::ObjectFacts(object_id));
            self.objects.get(&object_id).copied()
        }

        fn team_object_death_script(&mut self, team: TeamID) -> Option<TeamObjectDeathScript> {
            self.events.push(Event::TeamFacts(team));
            self.scripts.get(&team).cloned().flatten()
        }

        fn run_team_object_death_script(
            &mut self,
            team: TeamID,
            script: &str,
            controlling_player: Option<u32>,
        ) -> GameLogicResult<()> {
            self.events
                .push(Event::Run(team, script.into(), controlling_player));
            Ok(())
        }
    }

    #[test]
    fn resident_team_script_runs_after_exact_object_and_team_resolution() {
        let mut host = Host::member("OnMemberDeath");

        assert!(execute_object_death_team_notification(&mut host, 11).unwrap());
        assert_eq!(
            host.events,
            [
                Event::ObjectFacts(11),
                Event::TeamFacts(7),
                Event::Run(7, "OnMemberDeath".into(), Some(3)),
            ]
        );
    }

    #[test]
    fn missing_or_incomplete_death_admission_never_resolves_the_team() {
        let mut host = Host::member("OnMemberDeath");
        assert!(!execute_object_death_team_notification(&mut host, 99).unwrap());
        assert_eq!(host.events, [Event::ObjectFacts(99)]);

        for (exact_instance_live, on_die_started) in [(false, true), (true, false)] {
            let mut host = Host::member("OnMemberDeath");
            host.objects.insert(
                11,
                ObjectDeathNotificationFacts {
                    current_team: Some(7),
                    exact_instance_live,
                    on_die_started,
                },
            );
            assert!(!execute_object_death_team_notification(&mut host, 11).unwrap());
            assert_eq!(host.events, [Event::ObjectFacts(11)]);
        }
    }

    #[test]
    fn empty_and_none_script_names_are_cpp_noops() {
        for name in ["", "<none>"] {
            let mut host = Host::member(name);
            assert!(!execute_object_death_team_notification(&mut host, 11).unwrap());
            assert_eq!(
                host.events,
                [Event::ObjectFacts(11), Event::TeamFacts(7)],
                "script name {name:?} must stop before execution"
            );
        }
        assert!(executable_team_object_death_script("OnMemberDeath"));
    }

    #[test]
    fn absent_team_or_absent_script_facts_do_not_execute() {
        let mut host = Host::member("OnMemberDeath");
        host.objects.insert(
            11,
            ObjectDeathNotificationFacts {
                current_team: None,
                exact_instance_live: true,
                on_die_started: true,
            },
        );
        assert!(!execute_object_death_team_notification(&mut host, 11).unwrap());
        assert_eq!(host.events, [Event::ObjectFacts(11)]);

        let mut host = Host::member("OnMemberDeath");
        host.scripts.insert(7, None);
        assert!(!execute_object_death_team_notification(&mut host, 11).unwrap());
        assert_eq!(host.events, [Event::ObjectFacts(11), Event::TeamFacts(7)]);
    }
}

// ---------------------------------------------------------------------------
// Booby-trap detonation decisions (first C++ Object::onDie phase)
// ---------------------------------------------------------------------------

/// C++ Object.cpp `BOOBY_TRAP_SCAN_RANGE` (25.0).
pub const BOOBY_TRAP_SCAN_RANGE: f32 = 25.0;

/// Host-observed facts for the trapped object being checked.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ObjectDeathBoobyTrapTargetFacts {
    /// C++ `OBJECT_STATUS_BOOBY_TRAPPED`; the scan is not performed without it.
    pub trapped: bool,
    /// C++ `getGeometryInfo().getBoundingCircleRadius()`.
    pub bounding_circle_radius: f32,
    /// C++ partition scan map-status equality input (`testStatus(OBJECT_STATUS_OFFMAP)`).
    pub off_map: bool,
}

/// One host partition-scan row. Sim filters and orders these rows using the C++
/// decision inputs; partition storage and object lookup remain host effects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectDeathBoobyTrapCandidate {
    pub object_id: ObjectID,
    pub producer_id: Option<ObjectID>,
    pub is_booby_trap: bool,
    /// Whether the selected template has the authored StickyBombUpdate module.
    /// C++ chooses the nearest producer-matching charge first and only then
    /// checks this module; it does not continue scanning past a module-less hit.
    pub has_sticky_bomb_update: bool,
    pub off_map: bool,
    /// 2D distance from the trapped object, supplied in host partition order.
    pub distance: f32,
}

/// Result of the portable booby-trap trigger decision chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectDeathBoobyTrapOutcome {
    /// Missing object facts or no BOOBY_TRAPPED status.
    NotTrapped,
    /// No producer-matching BOOBY_TRAP candidate existed in scan range.
    NoCharge,
    /// C++ picked this charge but its template has no StickyBombUpdate.
    MissingStickyBombUpdate(ObjectID),
    /// C++ suppresses detonation for a trigger allied with the charge controller.
    AllySuppressed(ObjectID),
    /// Rust exact-object adaptation: a non-null trigger id did not resolve.
    MissingTrigger(ObjectID),
    /// The host detonation effect ran and returned its destroyed-victim count.
    Detonated { charge_id: ObjectID, hits: u32 },
}

impl ObjectDeathBoobyTrapOutcome {
    pub fn hits(self) -> u32 {
        match self {
            Self::Detonated { hits, .. } => hits,
            _ => 0,
        }
    }
}

/// Owning-world surface for booby-trap scan facts and detonation effects.
pub trait ObjectDeathBoobyTrapHost {
    /// Read target facts without changing object state.
    fn booby_trap_target_facts(
        &mut self,
        target_id: ObjectID,
    ) -> Option<ObjectDeathBoobyTrapTargetFacts>;

    /// Return partition rows in the host's iteration order. This may include
    /// rows the sim will reject; preserving unfiltered rows makes the sim's
    /// kind/producer/map/range predicate explicit and testable.
    fn booby_trap_scan_candidates(
        &mut self,
        target_id: ObjectID,
        scan_radius: f32,
    ) -> Vec<ObjectDeathBoobyTrapCandidate>;

    /// Resolve the selected charge controller's relationship to the trigger's
    /// exact team instance. `None` means the trigger/charge no longer resolves.
    fn booby_trap_trigger_relationship(
        &mut self,
        charge_id: ObjectID,
        trigger_id: ObjectID,
    ) -> Option<game_engine::common::game_common::Relationship>;

    /// Execute StickyBombUpdate::detonate() host effects for the exact selected
    /// charge and return the number of destroyed victims. Geometry damage, FX,
    /// status mutation, kill credit, and charge death all remain host effects.
    fn detonate_booby_trap_charge(
        &mut self,
        target_id: ObjectID,
        charge_id: ObjectID,
    ) -> GameLogicResult<u32>;
}

/// Execute the portable portion of C++ `Object::checkAndDetonateBoobyTrap`.
///
/// The host supplies rows in partition iteration order. This function owns the
/// C++ scan predicate, near-to-far stable ordering, nearest-hit module gate,
/// and ALLIES suppression; it does not own partition storage or any mutation.
pub fn execute_object_death_booby_trap<H>(
    host: &mut H,
    target_id: ObjectID,
    trigger_id: Option<ObjectID>,
) -> GameLogicResult<ObjectDeathBoobyTrapOutcome>
where
    H: ObjectDeathBoobyTrapHost + ?Sized,
{
    let Some(facts) = host.booby_trap_target_facts(target_id) else {
        return Ok(ObjectDeathBoobyTrapOutcome::NotTrapped);
    };
    if !facts.trapped {
        return Ok(ObjectDeathBoobyTrapOutcome::NotTrapped);
    }

    let scan_radius = BOOBY_TRAP_SCAN_RANGE + facts.bounding_circle_radius;
    let mut candidates = host.booby_trap_scan_candidates(target_id, scan_radius);
    candidates.retain(|candidate| {
        candidate.is_booby_trap
            && candidate.off_map == facts.off_map
            && candidate.producer_id == Some(target_id)
            && candidate.distance <= scan_radius
    });
    // C++ iterates FROM_BOUNDINGSPHERE_2D sorted near to far. The host supplies
    // its partition iteration order; a stable distance sort preserves ties in
    // that order while making the ordering decision executable in sim.
    candidates.sort_by(|a, b| a.distance.total_cmp(&b.distance));

    let Some(charge) = candidates.first().copied() else {
        return Ok(ObjectDeathBoobyTrapOutcome::NoCharge);
    };
    if !charge.has_sticky_bomb_update {
        return Ok(ObjectDeathBoobyTrapOutcome::MissingStickyBombUpdate(
            charge.object_id,
        ));
    }

    if let Some(trigger_id) = trigger_id {
        match host.booby_trap_trigger_relationship(charge.object_id, trigger_id) {
            Some(game_engine::common::game_common::Relationship::Allies) => {
                return Ok(ObjectDeathBoobyTrapOutcome::AllySuppressed(
                    charge.object_id,
                ));
            }
            Some(_) => {}
            None => {
                return Ok(ObjectDeathBoobyTrapOutcome::MissingTrigger(
                    charge.object_id,
                ))
            }
        }
    }

    let hits = host.detonate_booby_trap_charge(target_id, charge.object_id)?;
    Ok(ObjectDeathBoobyTrapOutcome::Detonated {
        charge_id: charge.object_id,
        hits,
    })
}

#[cfg(test)]
mod booby_trap_tests {
    use super::*;
    use game_engine::common::game_common::Relationship;

    #[derive(Debug, Clone, PartialEq)]
    enum Event {
        TargetFacts(ObjectID),
        Scan(ObjectID, f32),
        Relationship(ObjectID, ObjectID),
        Detonate(ObjectID, ObjectID),
    }

    struct Host {
        target: Option<ObjectDeathBoobyTrapTargetFacts>,
        candidates: Vec<ObjectDeathBoobyTrapCandidate>,
        relationship: Option<Relationship>,
        events: Vec<Event>,
    }

    impl Host {
        fn new() -> Self {
            Self {
                target: Some(ObjectDeathBoobyTrapTargetFacts {
                    trapped: true,
                    bounding_circle_radius: 3.0,
                    off_map: false,
                }),
                candidates: Vec::new(),
                relationship: Some(Relationship::Enemies),
                events: Vec::new(),
            }
        }

        fn candidate(
            object_id: ObjectID,
            producer_id: Option<ObjectID>,
            is_booby_trap: bool,
            has_sticky_bomb_update: bool,
            distance: f32,
        ) -> ObjectDeathBoobyTrapCandidate {
            ObjectDeathBoobyTrapCandidate {
                object_id,
                producer_id,
                is_booby_trap,
                has_sticky_bomb_update,
                off_map: false,
                distance,
            }
        }
    }

    impl ObjectDeathBoobyTrapHost for Host {
        fn booby_trap_target_facts(
            &mut self,
            target_id: ObjectID,
        ) -> Option<ObjectDeathBoobyTrapTargetFacts> {
            self.events.push(Event::TargetFacts(target_id));
            self.target
        }

        fn booby_trap_scan_candidates(
            &mut self,
            target_id: ObjectID,
            scan_radius: f32,
        ) -> Vec<ObjectDeathBoobyTrapCandidate> {
            self.events.push(Event::Scan(target_id, scan_radius));
            self.candidates.clone()
        }

        fn booby_trap_trigger_relationship(
            &mut self,
            charge_id: ObjectID,
            trigger_id: ObjectID,
        ) -> Option<Relationship> {
            self.events.push(Event::Relationship(charge_id, trigger_id));
            self.relationship
        }

        fn detonate_booby_trap_charge(
            &mut self,
            target_id: ObjectID,
            charge_id: ObjectID,
        ) -> GameLogicResult<u32> {
            self.events.push(Event::Detonate(target_id, charge_id));
            Ok(2)
        }
    }

    #[test]
    fn untrapped_target_stops_before_partition_scan() {
        let mut host = Host::new();
        host.target.as_mut().unwrap().trapped = false;

        assert_eq!(
            execute_object_death_booby_trap(&mut host, 11, None).unwrap(),
            ObjectDeathBoobyTrapOutcome::NotTrapped
        );
        assert_eq!(host.events, [Event::TargetFacts(11)]);
    }

    #[test]
    fn scan_radius_is_cpp_constant_plus_target_bounding_circle() {
        let mut host = Host::new();

        assert_eq!(
            execute_object_death_booby_trap(&mut host, 11, None).unwrap(),
            ObjectDeathBoobyTrapOutcome::NoCharge
        );
        assert_eq!(host.events, [Event::TargetFacts(11), Event::Scan(11, 28.0)]);
    }

    #[test]
    fn nearest_valid_producer_charge_wins_after_stable_distance_order() {
        let mut host = Host::new();
        host.candidates = vec![
            Host::candidate(20, Some(11), true, true, 10.0),
            Host::candidate(21, Some(99), true, true, 1.0),
            Host::candidate(22, Some(11), false, true, 0.5),
            Host::candidate(23, Some(11), true, true, 29.0),
            Host::candidate(24, Some(11), true, true, 4.0),
        ];
        host.candidates[3].distance = scan_radius_for_test();

        fn scan_radius_for_test() -> f32 {
            BOOBY_TRAP_SCAN_RANGE + 3.0
        }

        assert_eq!(
            execute_object_death_booby_trap(&mut host, 11, None).unwrap(),
            ObjectDeathBoobyTrapOutcome::Detonated {
                charge_id: 24,
                hits: 2,
            }
        );
        assert_eq!(
            host.events,
            [
                Event::TargetFacts(11),
                Event::Scan(11, 28.0),
                Event::Detonate(11, 24),
            ]
        );
    }

    #[test]
    fn equal_distance_charges_keep_host_iteration_order() {
        let mut host = Host::new();
        host.candidates = vec![
            Host::candidate(20, Some(11), true, true, 4.0),
            Host::candidate(21, Some(11), true, true, 4.0),
        ];

        assert_eq!(
            execute_object_death_booby_trap(&mut host, 11, None).unwrap(),
            ObjectDeathBoobyTrapOutcome::Detonated {
                charge_id: 20,
                hits: 2,
            }
        );
    }

    #[test]
    fn offmap_mismatch_is_rejected() {
        let mut host = Host::new();
        host.candidates = vec![ObjectDeathBoobyTrapCandidate {
            off_map: true,
            ..Host::candidate(20, Some(11), true, true, 1.0)
        }];

        assert_eq!(
            execute_object_death_booby_trap(&mut host, 11, None).unwrap(),
            ObjectDeathBoobyTrapOutcome::NoCharge
        );
    }

    #[test]
    fn module_less_nearest_hit_stops_scan_instead_of_falling_through() {
        let mut host = Host::new();
        host.candidates = vec![
            Host::candidate(20, Some(11), true, false, 1.0),
            Host::candidate(21, Some(11), true, true, 2.0),
        ];

        assert_eq!(
            execute_object_death_booby_trap(&mut host, 11, None).unwrap(),
            ObjectDeathBoobyTrapOutcome::MissingStickyBombUpdate(20)
        );
        assert_eq!(host.events.len(), 2, "no relationship or detonation query");
    }

    #[test]
    fn allied_trigger_suppresses_before_detonation_effect() {
        let mut host = Host::new();
        host.candidates = vec![Host::candidate(20, Some(11), true, true, 1.0)];
        host.relationship = Some(Relationship::Allies);

        assert_eq!(
            execute_object_death_booby_trap(&mut host, 11, Some(30)).unwrap(),
            ObjectDeathBoobyTrapOutcome::AllySuppressed(20)
        );
        assert_eq!(
            host.events,
            [
                Event::TargetFacts(11),
                Event::Scan(11, 28.0),
                Event::Relationship(20, 30),
            ]
        );
    }

    #[test]
    fn enemy_trigger_detonates_and_missing_trigger_fails_closed() {
        let mut host = Host::new();
        host.candidates = vec![Host::candidate(20, Some(11), true, true, 1.0)];
        assert_eq!(
            execute_object_death_booby_trap(&mut host, 11, Some(30)).unwrap(),
            ObjectDeathBoobyTrapOutcome::Detonated {
                charge_id: 20,
                hits: 2,
            }
        );

        let mut host = Host::new();
        host.candidates = vec![Host::candidate(20, Some(11), true, true, 1.0)];
        host.relationship = None;
        assert_eq!(
            execute_object_death_booby_trap(&mut host, 11, Some(30)).unwrap(),
            ObjectDeathBoobyTrapOutcome::MissingTrigger(20)
        );
        assert!(!host
            .events
            .iter()
            .any(|event| matches!(event, Event::Detonate(..))));
    }
}
