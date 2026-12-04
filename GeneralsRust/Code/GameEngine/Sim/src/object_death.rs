//! Object death phase decisions that are independent of object storage.
//!
//! Concrete object lookup, partition storage, interpreter loans, script
//! execution, damage, FX, and every object mutation remain host effects. This
//! module owns portable `Object::onDie` admission and ordering chains so the
//! receiving world decides phase entry and selection without sharing object
//! state across instances.

use crate::team::TeamID;
use crate::GameLogicResult;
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
    // C++ iterates FROM_CENTER_2D sorted near to far. The host supplies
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

// ---------------------------------------------------------------------------
// Die-module admission and execution ordering (second C++ Object::onDie phase)
// ---------------------------------------------------------------------------

/// All veterancy levels enabled (`VETERANCY_LEVEL_FLAGS_ALL`).
pub const OBJECT_DEATH_VETERANCY_LEVEL_FLAGS_ALL: u32 = 0xffff_ffff;
/// No veterancy levels enabled (`VETERANCY_LEVEL_FLAGS_NONE`).
pub const OBJECT_DEATH_VETERANCY_LEVEL_FLAGS_NONE: u32 = 0;

/// C++ `getVeterancyLevelFlag`: one bit per ordinal veterancy level.
pub fn object_death_veterancy_level_flag(flags: u32, level: crate::object::VeterancyLevel) -> bool {
    (flags & (1u32 << (level as u32))) != 0
}

/// C++ `getDeathTypeFlag` over a death ordinal. `DEATH_NORMAL` is ordinal zero;
/// the original `(dt - 1)` underflow is masked to bit 31 by the x86 shift.
pub fn object_death_type_flag(flags: u32, death_ordinal: u8) -> bool {
    let shift = u32::from(death_ordinal).wrapping_sub(1) & 31;
    (flags & (1u32 << shift)) != 0
}

/// Portable `DieMuxData` inputs used by authored Die module admission.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectDeathDieMux {
    pub death_types: crate::damage::DeathTypeFlags,
    pub veterancy_levels: u32,
    pub exempt_status: u64,
    pub required_status: u64,
}

impl ObjectDeathDieMux {
    /// Default authored DieModule filter.
    pub const ALL: Self = Self {
        death_types: crate::damage::DEATH_TYPE_FLAGS_ALL,
        veterancy_levels: OBJECT_DEATH_VETERANCY_LEVEL_FLAGS_ALL,
        exempt_status: 0,
        required_status: 0,
    };

    /// C++ `DieMuxData::isDieApplicable`, with the object-dependent inputs
    /// supplied by the receiving world at the exact module invocation.
    pub fn allows(
        self,
        death_ordinal: u8,
        veterancy_level: crate::object::VeterancyLevel,
        object_status_bits: u64,
    ) -> bool {
        if !object_death_type_flag(self.death_types, death_ordinal) {
            return false;
        }
        if !object_death_veterancy_level_flag(self.veterancy_levels, veterancy_level) {
            return false;
        }
        if self.exempt_status != 0 && (object_status_bits & self.exempt_status) != 0 {
            return false;
        }
        if self.required_status != 0
            && (object_status_bits & self.required_status) != self.required_status
        {
            return false;
        }
        true
    }
}

/// Select from eligible SlowDeath modules in declaration order.
/// SlowDeathBehavior.cpp:475–503 draws once between 1 and the total weight.
pub fn select_weighted_slow_death<T>(
    mut eligible: impl Iterator<Item = (T, i32)> + Clone,
    draw: impl FnOnce(i32, i32) -> i32,
) -> Option<T> {
    let total = eligible
        .clone()
        .map(|(_, weight)| weight)
        .fold(0, i32::wrapping_add);
    if total <= 0 {
        return None;
    }

    let mut roll = draw(1, total);
    eligible.find_map(|(module, weight)| {
        roll -= weight;
        (roll <= 0).then_some(module)
    })
}

/// How one authored module reaches its Die effect gate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ObjectDeathDieModuleInterface {
    /// Ordinary DieModule-derived class: `isDieApplicable` gates the effect.
    #[default]
    DieMux,
    /// TechBuildingBehavior and NeutronBlastBehavior implement Die directly
    /// without consulting DieMux.
    DirectImplementation,
    /// ParachuteContain performs its airborne override before inherited
    /// OpenContain handling. The Main port currently treats that override as
    /// outside the ordinary central DieMux admission.
    ParachuteContainOverride,
    /// JetSlowDeathBehavior uses its grounded FX/OCL/destroy override without
    /// the inherited DieMux; airborne death extends ordinary SlowDeath.
    JetSlowDeath,
}

/// Host-observed facts for one authored module slot, re-read immediately before
/// that slot's synchronous invocation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectDeathDieModuleFacts {
    pub source_index: u32,
    pub interface: ObjectDeathDieModuleInterface,
    pub gate: ObjectDeathDieMux,
    /// A restored CreateObjectDie continuation owns this slot before its
    /// ordinary gate/completion handling.
    pub pending_create: bool,
    /// Rust's persisted native receipt has already completed this exact slot.
    pub completed: bool,
    /// Only meaningful for `JetSlowDeath`: the object is on/below the terrain
    /// or carries `OBJECT_STATUS_DECK_HEIGHT_OFFSET`.
    pub jet_grounded: bool,
    pub veterancy_level: crate::object::VeterancyLevel,
    pub object_status_bits: u64,
}

/// Result of the portable per-slot admission chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectDeathDieModuleAdmission {
    /// Execute the restored CreateObjectDie continuation and no ordinary slot.
    ExecutePendingCreate,
    /// Mark the slot complete and execute its module-specific host effect.
    Execute,
    /// The applicable DieMux rejected death type, veterancy, or object status.
    SkipDieMux,
    /// The slot is applicable but its persisted completion receipt already ran.
    SkipCompleted,
}

/// Portable admission for one re-read module slot. Ordering matters: the
/// pending create continuation wins first, then DieMux/direct-implementation
/// admission, then the once-only completion receipt.
pub fn admit_object_death_die_module(
    facts: ObjectDeathDieModuleFacts,
    death_ordinal: u8,
) -> ObjectDeathDieModuleAdmission {
    if facts.pending_create {
        return ObjectDeathDieModuleAdmission::ExecutePendingCreate;
    }
    let bypasses_die_mux = match facts.interface {
        ObjectDeathDieModuleInterface::DieMux => false,
        ObjectDeathDieModuleInterface::DirectImplementation
        | ObjectDeathDieModuleInterface::ParachuteContainOverride => true,
        ObjectDeathDieModuleInterface::JetSlowDeath => facts.jet_grounded,
    };
    if !bypasses_die_mux
        && !facts.gate.allows(
            death_ordinal,
            facts.veterancy_level,
            facts.object_status_bits,
        )
    {
        return ObjectDeathDieModuleAdmission::SkipDieMux;
    }
    if facts.completed {
        return ObjectDeathDieModuleAdmission::SkipCompleted;
    }
    ObjectDeathDieModuleAdmission::Execute
}

/// Owning-world surface for authored Die module iteration. The host owns all
/// object mutation and module-internal effects; this seam owns the module array
/// walk, fresh per-slot admission, completion ordering, and stop-on-missing
/// object semantics.
pub trait ObjectDeathDieModuleHost {
    /// Number of immutable authored slots in template order.
    fn object_death_die_module_count(&mut self, object_id: ObjectID) -> usize;

    /// Re-read object/runtime facts for one slot. `None` ends the walk: the
    /// exact object is no longer installed or the slot no longer resolves.
    fn object_death_die_module_facts(
        &mut self,
        object_id: ObjectID,
        ordinal: usize,
    ) -> Option<ObjectDeathDieModuleFacts>;

    /// Execute the restored CreateObjectDie continuation for this slot.
    fn execute_object_death_pending_create(
        &mut self,
        object_id: ObjectID,
        ordinal: usize,
    ) -> GameLogicResult<()>;

    /// Stamp the native completion receipt before any module effect. This
    /// ordering makes reentrant death callbacks once-only just like the host's
    /// persisted runtime receipt requires.
    fn mark_object_death_die_module_completed(&mut self, object_id: ObjectID, source_index: u32);

    /// Execute one admitted module's host effect. The facts are the exact
    /// values used for admission; JetSlowDeath uses `jet_grounded` to choose
    /// its ground override without making a second terrain decision.
    fn execute_object_death_die_module_effect(
        &mut self,
        object_id: ObjectID,
        ordinal: usize,
        facts: ObjectDeathDieModuleFacts,
    ) -> GameLogicResult<()>;
}

/// Execute the portable portion of C++ Object::onDie's behavior-array walk.
///
/// C++ invokes every Die interface in the object's behavior array order; each
/// module then performs its own applicability check. Rust's native declaration
/// roster is immutable for this operation, while object state is deliberately
/// re-read before each slot because earlier synchronous effects may mutate it.
/// Filtered modules are semantically no-ops, so the host is invoked only for
/// admitted effects. Module-internal effects remain host-owned.
pub fn execute_object_death_die_modules<H>(
    host: &mut H,
    object_id: ObjectID,
    death_ordinal: u8,
) -> GameLogicResult<u32>
where
    H: ObjectDeathDieModuleHost + ?Sized,
{
    let count = host.object_death_die_module_count(object_id);
    let mut executed = 0u32;
    for ordinal in 0..count {
        let Some(facts) = host.object_death_die_module_facts(object_id, ordinal) else {
            break;
        };
        match admit_object_death_die_module(facts, death_ordinal) {
            ObjectDeathDieModuleAdmission::ExecutePendingCreate => {
                host.execute_object_death_pending_create(object_id, ordinal)?;
            }
            ObjectDeathDieModuleAdmission::Execute => {
                host.mark_object_death_die_module_completed(object_id, facts.source_index);
                host.execute_object_death_die_module_effect(object_id, ordinal, facts)?;
                executed += 1;
            }
            ObjectDeathDieModuleAdmission::SkipDieMux
            | ObjectDeathDieModuleAdmission::SkipCompleted => {}
        }
    }
    Ok(executed)
}

#[cfg(test)]
mod die_module_tests {
    use super::*;
    use crate::object::VeterancyLevel;

    fn mux() -> ObjectDeathDieMux {
        ObjectDeathDieMux {
            death_types: crate::damage::DEATH_TYPE_FLAGS_ALL,
            veterancy_levels: OBJECT_DEATH_VETERANCY_LEVEL_FLAGS_ALL,
            exempt_status: 0,
            required_status: 0,
        }
    }

    fn facts() -> ObjectDeathDieModuleFacts {
        ObjectDeathDieModuleFacts {
            source_index: 3,
            interface: ObjectDeathDieModuleInterface::DieMux,
            gate: mux(),
            pending_create: false,
            completed: false,
            jet_grounded: false,
            veterancy_level: VeterancyLevel::Veteran,
            object_status_bits: 0,
        }
    }

    #[test]
    fn die_mux_matches_cpp_death_veterancy_and_status_filters() {
        let mut gate = mux();
        assert!(gate.allows(0, VeterancyLevel::Veteran, 0));
        gate.death_types = 1u32 << 31;
        assert!(gate.allows(0, VeterancyLevel::Veteran, 0));
        assert!(!gate.allows(2, VeterancyLevel::Veteran, 0));

        let mut gate = mux();
        gate.veterancy_levels = 1u32 << VeterancyLevel::Elite as u32;
        assert!(!gate.allows(0, VeterancyLevel::Veteran, 0));
        assert!(gate.allows(0, VeterancyLevel::Elite, 0));

        let mut gate = mux();
        gate.exempt_status = 1u64 << 41;
        assert!(!gate.allows(0, VeterancyLevel::Veteran, 1u64 << 41));
        assert!(gate.allows(0, VeterancyLevel::Veteran, 1u64 << 40));

        let mut gate = mux();
        gate.required_status = (1u64 << 21) | (1u64 << 22);
        assert!(!gate.allows(0, VeterancyLevel::Veteran, 1u64 << 21));
        assert!(gate.allows(0, VeterancyLevel::Veteran, (1u64 << 21) | (1u64 << 22)));
    }

    #[test]
    fn pending_create_precedes_gate_and_completion_receipts() {
        let mut input = facts();
        input.pending_create = true;
        input.completed = true;
        input.gate.death_types = crate::damage::DEATH_TYPE_FLAGS_NONE;
        assert_eq!(
            admit_object_death_die_module(input, 2),
            ObjectDeathDieModuleAdmission::ExecutePendingCreate
        );
    }

    #[test]
    fn direct_parachute_and_grounded_jet_interfaces_bypass_die_mux() {
        for interface in [
            ObjectDeathDieModuleInterface::DirectImplementation,
            ObjectDeathDieModuleInterface::ParachuteContainOverride,
        ] {
            let mut input = facts();
            input.interface = interface;
            input.gate.death_types = crate::damage::DEATH_TYPE_FLAGS_NONE;
            assert_eq!(
                admit_object_death_die_module(input, 2),
                ObjectDeathDieModuleAdmission::Execute
            );
        }

        let mut input = facts();
        input.interface = ObjectDeathDieModuleInterface::JetSlowDeath;
        input.jet_grounded = true;
        input.gate.death_types = crate::damage::DEATH_TYPE_FLAGS_NONE;
        assert_eq!(
            admit_object_death_die_module(input, 2),
            ObjectDeathDieModuleAdmission::Execute
        );
        input.jet_grounded = false;
        assert_eq!(
            admit_object_death_die_module(input, 2),
            ObjectDeathDieModuleAdmission::SkipDieMux
        );
    }

    #[test]
    fn completion_is_checked_after_die_mux_admission() {
        let mut input = facts();
        input.completed = true;
        input.gate.death_types = crate::damage::DEATH_TYPE_FLAGS_NONE;
        assert_eq!(
            admit_object_death_die_module(input, 2),
            ObjectDeathDieModuleAdmission::SkipDieMux
        );
        input.gate = mux();
        assert_eq!(
            admit_object_death_die_module(input, 2),
            ObjectDeathDieModuleAdmission::SkipCompleted
        );
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Event {
        Count,
        Facts(usize),
        Pending(usize),
        Mark(u32),
        Effect(usize),
    }

    struct Host {
        slots: Vec<Option<ObjectDeathDieModuleFacts>>,
        events: Vec<Event>,
        complete_on_mark: bool,
    }

    impl Host {
        fn new(slots: Vec<Option<ObjectDeathDieModuleFacts>>) -> Self {
            Self {
                slots,
                events: Vec::new(),
                complete_on_mark: false,
            }
        }
    }

    impl ObjectDeathDieModuleHost for Host {
        fn object_death_die_module_count(&mut self, _object_id: ObjectID) -> usize {
            self.events.push(Event::Count);
            self.slots.len()
        }

        fn object_death_die_module_facts(
            &mut self,
            _object_id: ObjectID,
            ordinal: usize,
        ) -> Option<ObjectDeathDieModuleFacts> {
            self.events.push(Event::Facts(ordinal));
            self.slots.get(ordinal).copied().flatten()
        }

        fn execute_object_death_pending_create(
            &mut self,
            _object_id: ObjectID,
            ordinal: usize,
        ) -> GameLogicResult<()> {
            self.events.push(Event::Pending(ordinal));
            Ok(())
        }

        fn mark_object_death_die_module_completed(
            &mut self,
            _object_id: ObjectID,
            source_index: u32,
        ) {
            self.events.push(Event::Mark(source_index));
            if self.complete_on_mark {
                if let Some(slot) = self
                    .slots
                    .iter_mut()
                    .flatten()
                    .find(|slot| slot.source_index == source_index)
                {
                    slot.completed = true;
                }
            }
        }

        fn execute_object_death_die_module_effect(
            &mut self,
            _object_id: ObjectID,
            ordinal: usize,
            _facts: ObjectDeathDieModuleFacts,
        ) -> GameLogicResult<()> {
            self.events.push(Event::Effect(ordinal));
            Ok(())
        }
    }

    #[test]
    fn executor_walks_template_order_marks_before_effect_and_skips_ineligible_slots() {
        let mut filtered = facts();
        filtered.source_index = 10;
        filtered.gate.death_types = crate::damage::DEATH_TYPE_FLAGS_NONE;
        let mut first = facts();
        first.source_index = 11;
        let mut completed = facts();
        completed.source_index = 12;
        completed.completed = true;
        let mut pending = facts();
        pending.source_index = 13;
        pending.pending_create = true;
        let mut last = facts();
        last.source_index = 14;
        let mut host = Host::new(vec![
            Some(filtered),
            Some(first),
            Some(completed),
            Some(pending),
            Some(last),
        ]);

        assert_eq!(
            execute_object_death_die_modules(&mut host, 99, 0).unwrap(),
            2
        );
        assert_eq!(
            host.events,
            [
                Event::Count,
                Event::Facts(0),
                Event::Facts(1),
                Event::Mark(11),
                Event::Effect(1),
                Event::Facts(2),
                Event::Facts(3),
                Event::Pending(3),
                Event::Facts(4),
                Event::Mark(14),
                Event::Effect(4),
            ]
        );
    }

    #[test]
    fn executor_requeries_facts_after_every_effect_and_stops_when_object_is_missing() {
        let mut first = facts();
        first.source_index = 20;
        let mut host = Host::new(vec![Some(first), None, Some(facts())]);
        assert_eq!(
            execute_object_death_die_modules(&mut host, 99, 0).unwrap(),
            1
        );
        assert_eq!(
            host.events,
            [
                Event::Count,
                Event::Facts(0),
                Event::Mark(20),
                Event::Effect(0),
                Event::Facts(1),
            ]
        );
    }
}

// ---------------------------------------------------------------------------
// Radar removal and terrain-decal fade (third/fourth C++ Object::onDie phases)
// ---------------------------------------------------------------------------

/// C++ Object.cpp:4573 uses target zero for the death-time terrain-decal fade.
pub const OBJECT_DEATH_TERRAIN_DECAL_FADE_TARGET: f32 = 0.0;
/// C++ Object.cpp:4573 uses a negative 0.03 per-frame fade rate.
pub const OBJECT_DEATH_TERRAIN_DECAL_FADE_RATE: f32 = -0.03;

/// Host-observed facts at the post-Die radar cleanup boundary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectDeathRadarDecalFacts {
    /// The object birth whose Die callbacks ran is still the installed object.
    /// C++ uses the Object pointer itself; Rust hosts must prove that the
    /// reentrant callback chain did not replace the same numeric ObjectID.
    pub exact_instance_live: bool,
    /// C++ `m_radarData != NULL`.
    pub radar_data_present: bool,
}

/// Effects admitted by the portable radar/decal phase chain.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectDeathRadarDecalOutcome {
    pub radar_removed: bool,
    pub terrain_decal_fade_started: bool,
}

/// Owning-world surface for the synchronous radar/decal cleanup phases.
///
/// The host owns radar storage, Drawable state, and object mutation. This seam
/// owns the C++ admission checks and their exact relative order.
pub trait ObjectDeathRadarDecalHost {
    /// Read exact-instance and radar-data facts after the Die-module phase.
    /// `None` means the object no longer resolves at all.
    fn object_death_radar_decal_facts(
        &mut self,
        object_id: ObjectID,
    ) -> Option<ObjectDeathRadarDecalFacts>;

    /// Execute C++ `TheRadar->removeObject(this)` for the exact object.
    fn remove_object_death_radar(&mut self, object_id: ObjectID);

    /// Read C++ `getDrawable() != NULL` after the radar-removal phase.
    /// `None` means the object no longer resolves and the decal phase is a no-op.
    fn object_death_terrain_decal_drawable_present(&mut self, object_id: ObjectID) -> Option<bool>;

    /// Execute the host Drawable mutation. The target/rate arguments are the
    /// canonical values selected by the sim phase, not host-chosen policy.
    fn fade_object_death_terrain_decal(&mut self, object_id: ObjectID, target: f32, rate: f32);
}

/// Execute C++ Object::onDie's radar removal followed by terrain-decal fade.
///
/// This function deliberately sequences the two host fact reads around the
/// radar effect: C++ tests `m_radarData` and removes it before querying
/// `getDrawable()`. Effects are host-owned; admission and ordering are not.
pub fn execute_object_death_radar_and_terrain_decal<H>(
    host: &mut H,
    object_id: ObjectID,
) -> GameLogicResult<ObjectDeathRadarDecalOutcome>
where
    H: ObjectDeathRadarDecalHost + ?Sized,
{
    let Some(facts) = host.object_death_radar_decal_facts(object_id) else {
        return Ok(ObjectDeathRadarDecalOutcome::default());
    };
    if !facts.exact_instance_live {
        return Ok(ObjectDeathRadarDecalOutcome::default());
    }

    let mut outcome = ObjectDeathRadarDecalOutcome::default();
    if facts.radar_data_present {
        host.remove_object_death_radar(object_id);
        outcome.radar_removed = true;
    }
    if host
        .object_death_terrain_decal_drawable_present(object_id)
        .unwrap_or(false)
    {
        host.fade_object_death_terrain_decal(
            object_id,
            OBJECT_DEATH_TERRAIN_DECAL_FADE_TARGET,
            OBJECT_DEATH_TERRAIN_DECAL_FADE_RATE,
        );
        outcome.terrain_decal_fade_started = true;
    }
    Ok(outcome)
}

#[cfg(test)]
mod radar_decal_tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    enum Event {
        Facts(ObjectID),
        RemoveRadar(ObjectID),
        DrawableFacts(ObjectID),
        Fade(ObjectID, f32, f32),
    }

    struct Host {
        facts: Option<ObjectDeathRadarDecalFacts>,
        drawable_present: Option<bool>,
        events: Vec<Event>,
    }

    impl Host {
        fn live() -> Self {
            Self {
                facts: Some(ObjectDeathRadarDecalFacts {
                    exact_instance_live: true,
                    radar_data_present: true,
                }),
                drawable_present: Some(true),
                events: Vec::new(),
            }
        }
    }

    impl ObjectDeathRadarDecalHost for Host {
        fn object_death_radar_decal_facts(
            &mut self,
            object_id: ObjectID,
        ) -> Option<ObjectDeathRadarDecalFacts> {
            self.events.push(Event::Facts(object_id));
            self.facts
        }

        fn remove_object_death_radar(&mut self, object_id: ObjectID) {
            self.events.push(Event::RemoveRadar(object_id));
        }

        fn object_death_terrain_decal_drawable_present(
            &mut self,
            object_id: ObjectID,
        ) -> Option<bool> {
            self.events.push(Event::DrawableFacts(object_id));
            self.drawable_present
        }

        fn fade_object_death_terrain_decal(&mut self, object_id: ObjectID, target: f32, rate: f32) {
            self.events.push(Event::Fade(object_id, target, rate));
        }
    }

    #[test]
    fn radar_removal_precedes_drawable_query_and_cpp_fade_values() {
        let mut host = Host::live();

        assert_eq!(
            execute_object_death_radar_and_terrain_decal(&mut host, 11).unwrap(),
            ObjectDeathRadarDecalOutcome {
                radar_removed: true,
                terrain_decal_fade_started: true,
            }
        );
        assert_eq!(
            host.events,
            [
                Event::Facts(11),
                Event::RemoveRadar(11),
                Event::DrawableFacts(11),
                Event::Fade(
                    11,
                    OBJECT_DEATH_TERRAIN_DECAL_FADE_TARGET,
                    OBJECT_DEATH_TERRAIN_DECAL_FADE_RATE,
                ),
            ]
        );
        assert_eq!(OBJECT_DEATH_TERRAIN_DECAL_FADE_TARGET, 0.0);
        assert_eq!(OBJECT_DEATH_TERRAIN_DECAL_FADE_RATE, -0.03);
    }

    #[test]
    fn absent_radar_data_still_allows_the_ordered_decal_phase() {
        let mut host = Host::live();
        host.facts.as_mut().unwrap().radar_data_present = false;

        assert_eq!(
            execute_object_death_radar_and_terrain_decal(&mut host, 11).unwrap(),
            ObjectDeathRadarDecalOutcome {
                radar_removed: false,
                terrain_decal_fade_started: true,
            }
        );
        assert_eq!(
            host.events,
            [
                Event::Facts(11),
                Event::DrawableFacts(11),
                Event::Fade(
                    11,
                    OBJECT_DEATH_TERRAIN_DECAL_FADE_TARGET,
                    OBJECT_DEATH_TERRAIN_DECAL_FADE_RATE,
                ),
            ]
        );
    }

    #[test]
    fn missing_drawable_or_missing_drawable_facts_skip_only_the_decal_effect() {
        for drawable_present in [Some(false), None] {
            let mut host = Host::live();
            host.drawable_present = drawable_present;
            assert_eq!(
                execute_object_death_radar_and_terrain_decal(&mut host, 11).unwrap(),
                ObjectDeathRadarDecalOutcome {
                    radar_removed: true,
                    terrain_decal_fade_started: false,
                }
            );
            assert!(
                !host
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::Fade(..)))
            );
        }
    }

    #[test]
    fn missing_or_replaced_object_never_queries_drawable_or_removes_radar() {
        for facts in [
            None,
            Some(ObjectDeathRadarDecalFacts {
                exact_instance_live: false,
                radar_data_present: true,
            }),
        ] {
            let mut host = Host::live();
            host.facts = facts;
            assert_eq!(
                execute_object_death_radar_and_terrain_decal(&mut host, 11).unwrap(),
                ObjectDeathRadarDecalOutcome::default()
            );
            assert_eq!(host.events, [Event::Facts(11)]);
        }
    }
}

// ---------------------------------------------------------------------------
// Spawn-death notification (fifth C++ Object::onDie phase)
// ---------------------------------------------------------------------------

/// Host-observed facts for the dying object at the spawn-notification boundary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectDeathSpawnFacts {
    /// The object birth whose earlier death phases ran is still installed.
    pub exact_instance_live: bool,
    /// The admitted Object::onDie callback has started for this birth.
    pub on_die_started: bool,
    /// C++ `getProducerID()` resolved through the owning object.
    pub producer_id: Option<ObjectID>,
}

/// Host-observed SpawnBehavior facts for the resolved producer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectDeathSpawnerFacts {
    /// C++ `spawner->getSpawnBehaviorInterface() != NULL`.
    pub spawn_behavior_present: bool,
    /// The exact dying object birth is present in the producer roster.
    pub dead_spawn_member: bool,
    /// C++ `SpawnBehaviorModuleData::m_spawnReplaceDelayData`.
    pub replacement_delay: u32,
    /// C++ `TheGameLogic->getFrame()` at this synchronous boundary.
    pub current_frame: u32,
    /// C++ `SpawnBehaviorModuleData::m_aggregateHealth`.
    pub aggregate_health: bool,
    /// C++ `m_spawnCount` before this death decrements it.
    pub spawn_count: u32,
}

/// Result of the portable spawn-death notification decision chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectDeathSpawnNotificationOutcome {
    /// The dying object is missing, replaced, or never entered onDie.
    NotAdmitted,
    /// C++ `findObjectByID(getProducerID())` found no producer.
    NoProducer,
    /// The producer has no SpawnBehaviorInterface.
    NoSpawnBehavior,
    /// `onSpawnDeath` found no matching dead spawn in `m_spawnIDs`.
    NotSpawned,
    /// The roster mutation ran. `aggregate_spawner_destroyed` records whether
    /// the zero-count AggregateHealth branch invoked the host destroy effect.
    Notified {
        replacement_due_frame: u32,
        aggregate_spawner_destroyed: bool,
    },
}

/// Owning-world surface for C++ SpawnBehavior::onSpawnDeath effects.
///
/// Spawn rosters, score mutation, and destruction are host effects. This seam
/// owns producer resolution, roster admission, replacement-time computation,
/// the zero-count AggregateHealth branch, and their exact order.
pub trait ObjectDeathSpawnNotificationHost {
    /// Read dying-object facts after the radar/decal phases. `None` means the
    /// object no longer resolves and the phase is a no-op.
    fn object_death_spawn_facts(&mut self, object_id: ObjectID) -> Option<ObjectDeathSpawnFacts>;

    /// Resolve C++ `findObjectByID(getProducerID())` and the producer's
    /// SpawnBehavior/roster facts. `None` means no producer object exists.
    fn object_death_spawner_facts(
        &mut self,
        producer_id: ObjectID,
        dead_spawn: ObjectID,
    ) -> Option<ObjectDeathSpawnerFacts>;

    /// Execute the roster mutation in C++ order: push the selected replacement
    /// deadline, erase the admitted dead spawn, and decrement the spawn count.
    fn apply_object_death_spawn_roster_removal(
        &mut self,
        producer_id: ObjectID,
        dead_spawn: ObjectID,
        replacement_due_frame: u32,
    );

    /// Read whether C++ `findObjectByID(damageInfo->in.m_sourceID)` still
    /// resolves for the AggregateHealth kill-credit branch.
    fn object_death_spawn_killer_present(&mut self, killer_id: ObjectID) -> bool;

    /// Execute C++ `killer->scoreTheKill(getObject())` for the exact spawner.
    fn score_object_death_spawn_kill(&mut self, killer_id: ObjectID, producer_id: ObjectID);

    /// Execute C++ `TheGameLogic->destroyObject(getObject())` for the spawner.
    fn destroy_object_death_spawner(&mut self, producer_id: ObjectID) -> GameLogicResult<()>;
}

/// Execute C++ Object::onDie's spawn-death notification phase.
///
/// This begins only after booby-trap, Die-module, radar, and terrain-decal
/// phases, and completes before partition maintenance and team notification.
pub fn execute_object_death_spawn_notification<H>(
    host: &mut H,
    object_id: ObjectID,
    damage_source: Option<ObjectID>,
) -> GameLogicResult<ObjectDeathSpawnNotificationOutcome>
where
    H: ObjectDeathSpawnNotificationHost + ?Sized,
{
    let Some(facts) = host.object_death_spawn_facts(object_id) else {
        return Ok(ObjectDeathSpawnNotificationOutcome::NotAdmitted);
    };
    if !facts.exact_instance_live || !facts.on_die_started {
        return Ok(ObjectDeathSpawnNotificationOutcome::NotAdmitted);
    }
    let Some(producer_id) = facts.producer_id else {
        return Ok(ObjectDeathSpawnNotificationOutcome::NoProducer);
    };
    let Some(spawner) = host.object_death_spawner_facts(producer_id, object_id) else {
        return Ok(ObjectDeathSpawnNotificationOutcome::NoProducer);
    };
    if !spawner.spawn_behavior_present {
        return Ok(ObjectDeathSpawnNotificationOutcome::NoSpawnBehavior);
    }
    if !spawner.dead_spawn_member {
        return Ok(ObjectDeathSpawnNotificationOutcome::NotSpawned);
    }

    let replacement_due_frame = spawner
        .current_frame
        .wrapping_add(spawner.replacement_delay);
    host.apply_object_death_spawn_roster_removal(
        producer_id,
        object_id,
        replacement_due_frame,
    );

    // The roster removal decremented exactly one admitted spawn. A zero
    // post-decrement count therefore means the pre-removal count was one.
    let aggregate_spawner_destroyed = spawner.aggregate_health && spawner.spawn_count == 1;
    if aggregate_spawner_destroyed {
        if let Some(killer_id) = damage_source
            && host.object_death_spawn_killer_present(killer_id)
        {
            host.score_object_death_spawn_kill(killer_id, producer_id);
        }
        host.destroy_object_death_spawner(producer_id)?;
    }
    Ok(ObjectDeathSpawnNotificationOutcome::Notified {
        replacement_due_frame,
        aggregate_spawner_destroyed,
    })
}

#[cfg(test)]
mod spawn_notification_tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Event {
        ObjectFacts(ObjectID),
        SpawnerFacts(ObjectID, ObjectID),
        Remove(ObjectID, ObjectID, u32),
        Killer(ObjectID),
        Score(ObjectID, ObjectID),
        Destroy(ObjectID),
    }

    struct Host {
        object: Option<ObjectDeathSpawnFacts>,
        spawner: Option<ObjectDeathSpawnerFacts>,
        killer_present: bool,
        events: Vec<Event>,
    }

    impl Host {
        fn live() -> Self {
            Self {
                object: Some(ObjectDeathSpawnFacts {
                    exact_instance_live: true,
                    on_die_started: true,
                    producer_id: Some(20),
                }),
                spawner: Some(ObjectDeathSpawnerFacts {
                    spawn_behavior_present: true,
                    dead_spawn_member: true,
                    replacement_delay: 45,
                    current_frame: 7,
                    aggregate_health: false,
                    spawn_count: 2,
                }),
                killer_present: true,
                events: Vec::new(),
            }
        }
    }

    impl ObjectDeathSpawnNotificationHost for Host {
        fn object_death_spawn_facts(&mut self, object_id: ObjectID) -> Option<ObjectDeathSpawnFacts> {
            self.events.push(Event::ObjectFacts(object_id));
            self.object
        }

        fn object_death_spawner_facts(
            &mut self,
            producer_id: ObjectID,
            dead_spawn: ObjectID,
        ) -> Option<ObjectDeathSpawnerFacts> {
            self.events.push(Event::SpawnerFacts(producer_id, dead_spawn));
            self.spawner
        }

        fn apply_object_death_spawn_roster_removal(
            &mut self,
            producer_id: ObjectID,
            dead_spawn: ObjectID,
            replacement_due_frame: u32,
        ) {
            self.events
                .push(Event::Remove(producer_id, dead_spawn, replacement_due_frame));
        }

        fn object_death_spawn_killer_present(&mut self, killer_id: ObjectID) -> bool {
            self.events.push(Event::Killer(killer_id));
            self.killer_present
        }

        fn score_object_death_spawn_kill(&mut self, killer_id: ObjectID, producer_id: ObjectID) {
            self.events.push(Event::Score(killer_id, producer_id));
        }

        fn destroy_object_death_spawner(&mut self, producer_id: ObjectID) -> GameLogicResult<()> {
            self.events.push(Event::Destroy(producer_id));
            Ok(())
        }
    }

    #[test]
    fn member_notification_uses_cpp_frame_plus_delay_and_stops_before_aggregate_branch() {
        let mut host = Host::live();
        assert_eq!(
            execute_object_death_spawn_notification(&mut host, 11, Some(30)).unwrap(),
            ObjectDeathSpawnNotificationOutcome::Notified {
                replacement_due_frame: 52,
                aggregate_spawner_destroyed: false,
            }
        );
        assert_eq!(
            host.events,
            [
                Event::ObjectFacts(11),
                Event::SpawnerFacts(20, 11),
                Event::Remove(20, 11, 52),
            ]
        );
    }

    #[test]
    fn replacement_deadline_wraps_like_host_logic_frames() {
        let mut host = Host::live();
        host.spawner.as_mut().unwrap().current_frame = u32::MAX - 3;
        host.spawner.as_mut().unwrap().replacement_delay = 10;
        assert_eq!(
            execute_object_death_spawn_notification(&mut host, 11, None).unwrap(),
            ObjectDeathSpawnNotificationOutcome::Notified {
                replacement_due_frame: 6,
                aggregate_spawner_destroyed: false,
            }
        );
    }

    #[test]
    fn missing_or_replaced_death_instance_never_queries_producer() {
        for object in [
            None,
            Some(ObjectDeathSpawnFacts {
                exact_instance_live: false,
                on_die_started: true,
                producer_id: Some(20),
            }),
            Some(ObjectDeathSpawnFacts {
                exact_instance_live: true,
                on_die_started: false,
                producer_id: Some(20),
            }),
        ] {
            let mut host = Host::live();
            host.object = object;
            assert_eq!(
                execute_object_death_spawn_notification(&mut host, 11, None).unwrap(),
                ObjectDeathSpawnNotificationOutcome::NotAdmitted
            );
            assert_eq!(host.events, [Event::ObjectFacts(11)]);
        }
    }

    #[test]
    fn missing_producer_interface_or_roster_membership_stop_in_cpp_order() {
        for (producer_id, spawner, expected) in [
            (None, Some(ObjectDeathSpawnerFacts::default()), ObjectDeathSpawnNotificationOutcome::NoProducer),
            (Some(20), None, ObjectDeathSpawnNotificationOutcome::NoProducer),
            (
                Some(20),
                Some(ObjectDeathSpawnerFacts {
                    spawn_behavior_present: false,
                    dead_spawn_member: true,
                    ..Host::live().spawner.unwrap()
                }),
                ObjectDeathSpawnNotificationOutcome::NoSpawnBehavior,
            ),
            (
                Some(20),
                Some(ObjectDeathSpawnerFacts {
                    dead_spawn_member: false,
                    ..Host::live().spawner.unwrap()
                }),
                ObjectDeathSpawnNotificationOutcome::NotSpawned,
            ),
        ] {
            let mut host = Host::live();
            host.object.as_mut().unwrap().producer_id = producer_id;
            host.spawner = spawner;
            assert_eq!(
                execute_object_death_spawn_notification(&mut host, 11, None).unwrap(),
                expected
            );
            assert!(
                !host.events.iter().any(|event| matches!(event, Event::Remove(..))),
                "no roster mutation for {expected:?}"
            );
        }
    }

    #[test]
    fn aggregate_last_spawn_scores_existing_killer_then_destroys_spawner() {
        let mut host = Host::live();
        host.spawner.as_mut().unwrap().aggregate_health = true;
        host.spawner.as_mut().unwrap().spawn_count = 1;

        assert_eq!(
            execute_object_death_spawn_notification(&mut host, 11, Some(30)).unwrap(),
            ObjectDeathSpawnNotificationOutcome::Notified {
                replacement_due_frame: 52,
                aggregate_spawner_destroyed: true,
            }
        );
        assert_eq!(
            host.events,
            [
                Event::ObjectFacts(11),
                Event::SpawnerFacts(20, 11),
                Event::Remove(20, 11, 52),
                Event::Killer(30),
                Event::Score(30, 20),
                Event::Destroy(20),
            ]
        );
    }

    #[test]
    fn aggregate_last_spawn_destroys_without_credit_when_killer_is_missing() {
        let mut host = Host::live();
        host.spawner.as_mut().unwrap().aggregate_health = true;
        host.spawner.as_mut().unwrap().spawn_count = 1;
        host.killer_present = false;

        assert_eq!(
            execute_object_death_spawn_notification(&mut host, 11, Some(30)).unwrap(),
            ObjectDeathSpawnNotificationOutcome::Notified {
                replacement_due_frame: 52,
                aggregate_spawner_destroyed: true,
            }
        );
        assert_eq!(
            host.events,
            [
                Event::ObjectFacts(11),
                Event::SpawnerFacts(20, 11),
                Event::Remove(20, 11, 52),
                Event::Killer(30),
                Event::Destroy(20),
            ]
        );
    }

    #[test]
    fn aggregate_with_remaining_spawns_never_queries_killer() {
        let mut host = Host::live();
        host.spawner.as_mut().unwrap().aggregate_health = true;
        host.spawner.as_mut().unwrap().spawn_count = 2;

        assert_eq!(
            execute_object_death_spawn_notification(&mut host, 11, Some(30)).unwrap(),
            ObjectDeathSpawnNotificationOutcome::Notified {
                replacement_due_frame: 52,
                aggregate_spawner_destroyed: false,
            }
        );
        assert_eq!(
            host.events,
            [
                Event::ObjectFacts(11),
                Event::SpawnerFacts(20, 11),
                Event::Remove(20, 11, 52),
            ]
        );
    }
}

// ---------------------------------------------------------------------------
// Partition/shroud/value/threat maintenance (sixth C++ Object::onDie phase)
// ---------------------------------------------------------------------------

/// One player-list row captured by the host for partition mask construction.
/// Rows are supplied in the host's ascending player-list order; the sim walks
/// them in the same direction as the original C++ pass that needs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectDeathPartitionPlayer {
    pub player_index: u32,
    pub player_mask: u32,
    /// C++ `getControllingPlayer()->getRelationship(player->getDefaultTeam())`.
    pub relationship_to_controller: game_engine::common::game_common::Relationship,
}

/// Host-observed object, relationship, and stamp facts for partition maintenance.
///
/// Stamp presence is semantic rather than representation-specific. Main may
/// store look/cover receipts centrally and may combine value+threat cell
/// mutation into one scalar receipt; it still reports the two C++ receipt
/// slots independently here.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectDeathPartitionFacts {
    /// The object birth whose earlier death phases ran is still installed.
    pub exact_instance_live: bool,
    /// The admitted Object::onDie callback has started for this birth.
    pub on_die_started: bool,
    /// C++ `getPosition()` at this synchronous boundary, in object/world axes.
    pub position: glam::Vec3,
    /// C++ controlling player's mask. `None` suppresses controller-owned add phases.
    pub controlling_player_mask: Option<u32>,
    /// C++ controlling player's PlayerList index. `getPlayersWithRelationship`
    /// skips the source player even if its stored self-relation is hostile.
    pub controlling_player_index: Option<u32>,
    /// Every player visible to the partition pass, in ascending player-list order.
    pub players: Vec<ObjectDeathPartitionPlayer>,
    /// C++ `m_visionSpiedMask`; ORed into the ordinary look mask.
    pub vision_spied_mask: u32,
    /// C++ `isDestroyed()`.
    pub destroyed: bool,
    /// C++ `isEffectivelyDead()`.
    pub effectively_dead: bool,
    /// C++ `OBJECT_STATUS_UNDER_CONSTRUCTION`.
    pub under_construction: bool,
    /// C++ `OBJECT_STATUS_STEALTHED`.
    pub stealthed: bool,
    /// C++ `OBJECT_STATUS_DETECTED`.
    pub detected: bool,
    /// C++ `OBJECT_STATUS_DISGUISED`.
    pub disguised: bool,
    /// Whether C++ `getContainedBy()` is non-null.
    pub contained: bool,
    /// Whether that container's contain module is garrisonable or absent.
    pub container_garrisonable: bool,
    /// C++ `getShroudClearingRange()` after under-construction adjustment.
    pub shroud_clearing_range: f32,
    /// C++ `getVisionRange()`.
    pub vision_range: f32,
    /// C++ `getShroudRange()`.
    pub shroud_range: f32,
    /// C++ `getTemplate()->getShroudRevealToAllRange()`.
    pub shroud_reveal_to_all_range: f32,
    /// C++ `isKindOf(KINDOF_REVEAL_TO_ALL)`.
    pub reveal_to_all: bool,
    /// C++ `friend_getBuildCost()` / value-affect payload.
    pub build_cost: u32,
    /// C++ `getThreatValue()` payload.
    pub threat_value: u32,
    /// Whether C++ `m_partitionLastLook` is valid.
    pub look_stamp_present: bool,
    /// Whether C++ `m_partitionRevealAllLastLook` is valid.
    pub reveal_all_stamp_present: bool,
    /// Whether C++ `m_partitionLastShroud` is valid.
    pub shroud_stamp_present: bool,
    /// Whether C++ `m_partitionLastValue` is valid.
    pub value_stamp_present: bool,
    /// Whether C++ `m_partitionLastThreat` is valid.
    pub threat_stamp_present: bool,
}

/// One ordered partition-maintenance effect. Hosts own all service mutation;
/// sim owns emission order and every admission/gating decision leading to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ObjectDeathPartitionEffect {
    /// Rust adaptation: publish the exact position before refreshing receipts.
    PublishPosition { position: glam::Vec3 },
    /// C++ `unlook()` for `m_partitionLastLook`.
    UndoLook,
    /// C++ `unlook()` for `m_partitionRevealAllLastLook`. This is nested under
    /// the normal-look validity gate in the original and is emitted only there.
    UndoRevealAllLook,
    /// C++ `unshroud()`.
    UndoShroudCover,
    /// C++ `shroud()` / `doShroudCover`.
    ApplyShroudCover {
        position: glam::Vec3,
        range: f32,
        mask: u32,
    },
    /// C++ ordinary `look()` / `doShroudReveal`.
    ApplyLook {
        position: glam::Vec3,
        range: f32,
        mask: u32,
    },
    /// C++ template `ShroudRevealToAllRange` reveal inside `look()`.
    ApplyRevealAllLook {
        position: glam::Vec3,
        range: f32,
        mask: u32,
    },
    /// C++ `removeValue()`.
    UndoValueAffect,
    /// C++ `addValue()` / `doValueAffect`.
    ApplyValueAffect {
        position: glam::Vec3,
        range: f32,
        mask: u32,
        value: u32,
    },
    /// C++ `removeThreat()`.
    UndoThreatAffect,
    /// C++ `addThreat()` / `doThreatAffect`.
    ApplyThreatAffect {
        position: glam::Vec3,
        range: f32,
        mask: u32,
        threat: u32,
    },
}

/// Result of the portable partition-maintenance decision chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectDeathPartitionMaintenanceOutcome {
    /// The dying object is missing, replaced, or never entered onDie.
    NotAdmitted,
    /// The exact maintenance chain ran. `effects` includes position publication
    /// and excludes no-op undo phases whose stamps were invalid.
    Maintained { effects: usize },
}

/// Owning-world surface for partition maintenance facts and effects.
pub trait ObjectDeathPartitionMaintenanceHost {
    /// Read all object, relationship, and receipt facts after spawn notification.
    fn object_death_partition_facts(
        &mut self,
        object_id: ObjectID,
    ) -> Option<ObjectDeathPartitionFacts>;

    /// Execute one effect in the order supplied by the sim executor.
    fn apply_object_death_partition_effect(
        &mut self,
        object_id: ObjectID,
        effect: ObjectDeathPartitionEffect,
    ) -> GameLogicResult<()>;
}

fn mask_in_reverse_player_order(
    players: &[ObjectDeathPartitionPlayer],
    accept: impl Fn(game_engine::common::game_common::Relationship) -> bool,
) -> u32 {
    let mut mask = 0;
    // Object::look and Object::shroud iterate ThePlayerList from last to first.
    for player in players.iter().rev() {
        if accept(player.relationship_to_controller) {
            mask |= player.player_mask;
        }
    }
    mask
}

fn mask_in_player_order(
    players: &[ObjectDeathPartitionPlayer],
    controlling_player_index: Option<u32>,
    accept: impl Fn(game_engine::common::game_common::Relationship) -> bool,
) -> u32 {
    let mut mask = 0;
    // PlayerList::getPlayersWithRelationship iterates first to last for the
    // reveal-to-enemies/neutral mask and skips the source player before the
    // relationship filter. OR is commutative, but preserving the original
    // traversal and source-player exclusion keeps the ownership decision exact.
    for player in players {
        if Some(player.player_index) == controlling_player_index {
            continue;
        }
        if accept(player.relationship_to_controller) {
            mask |= player.player_mask;
        }
    }
    mask
}

fn plan_object_death_partition_effects(
    facts: &ObjectDeathPartitionFacts,
) -> Vec<ObjectDeathPartitionEffect> {
    use game_engine::common::game_common::Relationship;
    let mut effects = Vec::with_capacity(11);
    let position = facts.position;
    effects.push(ObjectDeathPartitionEffect::PublishPosition { position });

    // handleShroud: unlook, unshroud, shroud, look. C++ unlook returns before
    // examining the reveal-all receipt whenever the ordinary look receipt is
    // invalid; preserve that exact coupled gate.
    if facts.look_stamp_present {
        effects.push(ObjectDeathPartitionEffect::UndoLook);
        if facts.reveal_all_stamp_present {
            effects.push(ObjectDeathPartitionEffect::UndoRevealAllLook);
        }
    }
    if facts.shroud_stamp_present {
        effects.push(ObjectDeathPartitionEffect::UndoShroudCover);
    }

    let allies_reverse = mask_in_reverse_player_order(&facts.players, |relationship| {
        relationship == Relationship::Allies
    });
    let non_allies_reverse = mask_in_reverse_player_order(&facts.players, |relationship| {
        relationship != Relationship::Allies
    });
    let enemies_neutral_forward = mask_in_player_order(
        &facts.players,
        facts.controlling_player_index,
        |relationship| matches!(relationship, Relationship::Enemies | Relationship::Neutral),
    );

    // Object::shroud checks controller, UNDER_CONSTRUCTION, effectively-dead,
    // and positive ShroudRange. Unlike look, DESTROYED alone is not a gate.
    if facts.controlling_player_mask.is_some()
        && !facts.under_construction
        && !facts.effectively_dead
        && facts.shroud_range > 0.0
    {
        effects.push(ObjectDeathPartitionEffect::ApplyShroudCover {
            position,
            range: facts.shroud_range,
            mask: non_allies_reverse,
        });
    }

    // Object::look checks controller, DESTROYED, effectively-dead, and the
    // non-garrisonable container gate before either reveal branch.
    let look_outer_admitted = facts.controlling_player_mask.is_some()
        && !facts.destroyed
        && !facts.effectively_dead
        && !(facts.contained && !facts.container_garrisonable);
    if look_outer_admitted {
        if facts.shroud_clearing_range > 0.0 {
            let mask = if facts.reveal_to_all {
                u32::from(game_engine::common::game_common::PLAYERMASK_ALL)
            } else {
                allies_reverse | facts.vision_spied_mask
            };
            effects.push(ObjectDeathPartitionEffect::ApplyLook {
                position,
                range: facts.shroud_clearing_range,
                mask,
            });
        }
        let stealthed_and_not_detected = facts.stealthed && !facts.detected && !facts.disguised;
        if facts.shroud_reveal_to_all_range > 0.0
            && !facts.under_construction
            && !stealthed_and_not_detected
        {
            effects.push(ObjectDeathPartitionEffect::ApplyRevealAllLook {
                position,
                range: facts.shroud_reveal_to_all_range,
                mask: enemies_neutral_forward,
            });
        }
    }

    // handleValueMap then handleThreatMap. Their add gates are identical in
    // C++; they remain distinct semantic operations even when a host stores a
    // unified scalar receipt.
    if facts.value_stamp_present {
        effects.push(ObjectDeathPartitionEffect::UndoValueAffect);
    }
    let scalar_add_admitted = facts.controlling_player_mask.is_some()
        && !facts.under_construction
        && !facts.effectively_dead
        && facts.shroud_clearing_range > 0.0;
    if scalar_add_admitted {
        effects.push(ObjectDeathPartitionEffect::ApplyValueAffect {
            position,
            range: facts.vision_range,
            mask: facts.controlling_player_mask.unwrap_or(0),
            value: facts.build_cost,
        });
    }
    if facts.threat_stamp_present {
        effects.push(ObjectDeathPartitionEffect::UndoThreatAffect);
    }
    if scalar_add_admitted {
        effects.push(ObjectDeathPartitionEffect::ApplyThreatAffect {
            position,
            range: facts.vision_range,
            mask: facts.controlling_player_mask.unwrap_or(0),
            threat: facts.threat_value,
        });
    }
    effects
}

/// Execute C++ Object::onDie's partition cell maintenance phase.
///
/// The sim owns stamp validity ordering, controller/ally/enemy mask selection,
/// container/stealth/under-construction/death gates, and value-before-threat
/// sequencing. The host owns every partition/shroud/scalar mutation and may
/// represent value+threat as one receipt when their observable gates coincide.
pub fn execute_object_death_partition_maintenance<H>(
    host: &mut H,
    object_id: ObjectID,
) -> GameLogicResult<ObjectDeathPartitionMaintenanceOutcome>
where
    H: ObjectDeathPartitionMaintenanceHost + ?Sized,
{
    let Some(facts) = host.object_death_partition_facts(object_id) else {
        return Ok(ObjectDeathPartitionMaintenanceOutcome::NotAdmitted);
    };
    if !facts.exact_instance_live || !facts.on_die_started {
        return Ok(ObjectDeathPartitionMaintenanceOutcome::NotAdmitted);
    }
    let effects = plan_object_death_partition_effects(&facts);
    let count = effects.len();
    for effect in effects {
        host.apply_object_death_partition_effect(object_id, effect)?;
    }
    Ok(ObjectDeathPartitionMaintenanceOutcome::Maintained { effects: count })
}

#[cfg(test)]
mod partition_maintenance_tests {
    use super::*;
    use game_engine::common::game_common::Relationship;

    #[derive(Debug, Clone, PartialEq)]
    enum Event {
        Facts(ObjectID),
        Effect(ObjectID, ObjectDeathPartitionEffect),
    }

    struct Host {
        facts: Option<ObjectDeathPartitionFacts>,
        events: Vec<Event>,
    }

    impl Host {
        fn facts() -> ObjectDeathPartitionFacts {
            ObjectDeathPartitionFacts {
                exact_instance_live: true,
                on_die_started: true,
                position: glam::Vec3::new(10.0, 20.0, 30.0),
                controlling_player_mask: Some(1 << 0),
                controlling_player_index: Some(0),
                players: vec![
                    ObjectDeathPartitionPlayer {
                        player_index: 0,
                        player_mask: 1 << 0,
                        relationship_to_controller: Relationship::Allies,
                    },
                    ObjectDeathPartitionPlayer {
                        player_index: 1,
                        player_mask: 1 << 1,
                        relationship_to_controller: Relationship::Enemies,
                    },
                    ObjectDeathPartitionPlayer {
                        player_index: 2,
                        player_mask: 1 << 2,
                        relationship_to_controller: Relationship::Neutral,
                    },
                    ObjectDeathPartitionPlayer {
                        player_index: 3,
                        player_mask: 1 << 3,
                        relationship_to_controller: Relationship::Allies,
                    },
                ],
                vision_spied_mask: 1 << 4,
                destroyed: false,
                effectively_dead: false,
                under_construction: false,
                stealthed: false,
                detected: false,
                disguised: false,
                contained: false,
                container_garrisonable: true,
                shroud_clearing_range: 80.0,
                vision_range: 120.0,
                shroud_range: 30.0,
                shroud_reveal_to_all_range: 40.0,
                reveal_to_all: false,
                build_cost: 700,
                threat_value: 90,
                look_stamp_present: true,
                reveal_all_stamp_present: true,
                shroud_stamp_present: true,
                value_stamp_present: true,
                threat_stamp_present: true,
            }
        }

        fn new() -> Self {
            Self {
                facts: Some(Self::facts()),
                events: Vec::new(),
            }
        }

        fn effects(&self) -> Vec<ObjectDeathPartitionEffect> {
            self.events
                .iter()
                .filter_map(|event| match event {
                    Event::Effect(_, effect) => Some(*effect),
                    _ => None,
                })
                .collect()
        }
    }

    impl ObjectDeathPartitionMaintenanceHost for Host {
        fn object_death_partition_facts(
            &mut self,
            object_id: ObjectID,
        ) -> Option<ObjectDeathPartitionFacts> {
            self.events.push(Event::Facts(object_id));
            self.facts.clone()
        }

        fn apply_object_death_partition_effect(
            &mut self,
            object_id: ObjectID,
            effect: ObjectDeathPartitionEffect,
        ) -> GameLogicResult<()> {
            self.events.push(Event::Effect(object_id, effect));
            Ok(())
        }
    }

    #[test]
    fn maintenance_effects_follow_cpp_unlook_unshroud_reapply_and_scalar_order() {
        let mut host = Host::new();
        let position = glam::Vec3::new(10.0, 20.0, 30.0);
        assert_eq!(
            execute_object_death_partition_maintenance(&mut host, 11).unwrap(),
            ObjectDeathPartitionMaintenanceOutcome::Maintained { effects: 11 }
        );
        assert_eq!(
            host.effects(),
            [
                ObjectDeathPartitionEffect::PublishPosition { position },
                ObjectDeathPartitionEffect::UndoLook,
                ObjectDeathPartitionEffect::UndoRevealAllLook,
                ObjectDeathPartitionEffect::UndoShroudCover,
                ObjectDeathPartitionEffect::ApplyShroudCover {
                    position,
                    range: 30.0,
                    mask: (1 << 1) | (1 << 2),
                },
                ObjectDeathPartitionEffect::ApplyLook {
                    position,
                    range: 80.0,
                    mask: (1 << 0) | (1 << 3) | (1 << 4),
                },
                ObjectDeathPartitionEffect::ApplyRevealAllLook {
                    position,
                    range: 40.0,
                    mask: (1 << 1) | (1 << 2),
                },
                ObjectDeathPartitionEffect::UndoValueAffect,
                ObjectDeathPartitionEffect::ApplyValueAffect {
                    position,
                    range: 120.0,
                    mask: 1,
                    value: 700,
                },
                ObjectDeathPartitionEffect::UndoThreatAffect,
                ObjectDeathPartitionEffect::ApplyThreatAffect {
                    position,
                    range: 120.0,
                    mask: 1,
                    threat: 90,
                },
            ]
        );
        assert_eq!(host.events.first(), Some(&Event::Facts(11)));
    }

    #[test]
    fn death_suppresses_reapplication_but_retires_existing_receipts() {
        let mut host = Host::new();
        host.facts.as_mut().unwrap().effectively_dead = true;
        host.facts.as_mut().unwrap().destroyed = true;
        assert_eq!(
            execute_object_death_partition_maintenance(&mut host, 11).unwrap(),
            ObjectDeathPartitionMaintenanceOutcome::Maintained { effects: 6 }
        );
        assert_eq!(
            host.effects(),
            [
                ObjectDeathPartitionEffect::PublishPosition {
                    position: glam::Vec3::new(10.0, 20.0, 30.0),
                },
                ObjectDeathPartitionEffect::UndoLook,
                ObjectDeathPartitionEffect::UndoRevealAllLook,
                ObjectDeathPartitionEffect::UndoShroudCover,
                ObjectDeathPartitionEffect::UndoValueAffect,
                ObjectDeathPartitionEffect::UndoThreatAffect,
            ]
        );
    }

    #[test]
    fn invalid_normal_look_receipt_gates_reveal_all_undo_exactly_like_cpp() {
        let mut host = Host::new();
        host.facts.as_mut().unwrap().look_stamp_present = false;
        host.facts.as_mut().unwrap().effectively_dead = true;
        execute_object_death_partition_maintenance(&mut host, 11).unwrap();
        assert!(
            !host.effects().iter().any(|effect| matches!(
                effect,
                ObjectDeathPartitionEffect::UndoLook
                    | ObjectDeathPartitionEffect::UndoRevealAllLook
            )),
            "reveal-all undo is nested inside the ordinary unlook validity gate"
        );
    }

    #[test]
    fn look_gates_are_distinct_for_container_construction_stealth_and_reveal_all() {
        let mut host = Host::new();
        let facts = host.facts.as_mut().unwrap();
        facts.contained = true;
        facts.container_garrisonable = false;
        facts.shroud_range = 0.0;
        facts.value_stamp_present = false;
        facts.threat_stamp_present = false;
        execute_object_death_partition_maintenance(&mut host, 11).unwrap();
        assert!(
            !host.effects().iter().any(|effect| matches!(
                effect,
                ObjectDeathPartitionEffect::ApplyLook { .. }
                    | ObjectDeathPartitionEffect::ApplyRevealAllLook { .. }
            )),
            "non-garrisonable containment suppresses the entire look outer branch"
        );

        let mut host = Host::new();
        let facts = host.facts.as_mut().unwrap();
        facts.stealthed = true;
        facts.detected = false;
        facts.disguised = false;
        facts.value_stamp_present = false;
        facts.threat_stamp_present = false;
        execute_object_death_partition_maintenance(&mut host, 11).unwrap();
        assert!(
            host.effects()
                .iter()
                .any(|effect| matches!(effect, ObjectDeathPartitionEffect::ApplyLook { .. }))
        );
        assert!(!host.effects().iter().any(|effect| matches!(
            effect,
            ObjectDeathPartitionEffect::ApplyRevealAllLook { .. }
        )));

        let mut host = Host::new();
        host.facts.as_mut().unwrap().reveal_to_all = true;
        execute_object_death_partition_maintenance(&mut host, 11).unwrap();
        assert!(host.effects().iter().any(|effect| matches!(
            effect,
            ObjectDeathPartitionEffect::ApplyLook { mask, .. }
                if *mask == u32::from(game_engine::common::game_common::PLAYERMASK_ALL)
        )));
    }

    #[test]
    fn reveal_to_enemy_mask_skips_controller_even_with_hostile_self_relation() {
        let mut host = Host::new();
        host.facts.as_mut().unwrap().players[0].relationship_to_controller = Relationship::Enemies;
        execute_object_death_partition_maintenance(&mut host, 11).unwrap();
        let reveal_mask = host
            .effects()
            .into_iter()
            .find_map(|effect| match effect {
                ObjectDeathPartitionEffect::ApplyRevealAllLook { mask, .. } => Some(mask),
                _ => None,
            })
            .unwrap();
        assert_eq!(reveal_mask & 1, 0);
        assert_ne!(reveal_mask & (1 << 1), 0);
    }

    #[test]
    fn missing_replaced_or_unstarted_death_never_publishes_or_mutates() {
        for facts in [
            None,
            Some(ObjectDeathPartitionFacts {
                exact_instance_live: false,
                ..Host::facts()
            }),
            Some(ObjectDeathPartitionFacts {
                on_die_started: false,
                ..Host::facts()
            }),
        ] {
            let mut host = Host::new();
            host.facts = facts;
            assert_eq!(
                execute_object_death_partition_maintenance(&mut host, 11).unwrap(),
                ObjectDeathPartitionMaintenanceOutcome::NotAdmitted
            );
            assert_eq!(host.events, [Event::Facts(11)]);
        }
    }
}

// ---------------------------------------------------------------------------
// EVA loss notification and fake radar event (eighth C++ Object::onDie phase)
// ---------------------------------------------------------------------------

/// Host-observed facts for C++ Object::onDie's local-loss notification gate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectDeathLossFacts {
    /// The object birth whose earlier death phases ran is still installed.
    pub exact_instance_live: bool,
    /// The admitted Object::onDie callback has started for this birth.
    pub on_die_started: bool,
    /// C++ `isLocallyControlled()` at this synchronous boundary.
    pub locally_controlled: bool,
    /// C++ `isKindOf(KINDOF_STRUCTURE)`.
    pub structure: bool,
    /// C++ `isKindOf(KINDOF_MP_COUNT_FOR_VICTORY)`.
    pub mp_count_for_victory: bool,
    /// C++ `isKindOf(KINDOF_INFANTRY)`.
    pub infantry: bool,
    /// C++ `isKindOf(KINDOF_VEHICLE)`.
    pub vehicle: bool,
    /// C++ `getPosition()` supplied to `RADAR_EVENT_FAKE`.
    pub position: glam::Vec3,
}

/// Result of the portable local-loss notification decision chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectDeathLossNotificationOutcome {
    /// The dying object is missing, replaced, or never entered onDie.
    NotAdmitted,
    /// C++ `isLocallyControlled()` is false.
    NotLocallyControlled,
    /// `damageInfo->in.m_sourceID == getID()`.
    SelfInflicted,
    /// STRUCTURE + MP_COUNT_FOR_VICTORY queued EVA_BuildingLost.
    BuildingLost,
    /// INFANTRY or VEHICLE queued EVA_UnitLost, then RADAR_EVENT_FAKE.
    UnitLost,
    /// Locally controlled non-self-inflicted object matches no loss branch.
    NoMatchingKind,
}

/// Owning-world surface for EVA/radar loss effects.
pub trait ObjectDeathLossNotificationHost {
    /// Read dying-object facts after team notification. `None` means the object
    /// no longer resolves and the phase is a no-op.
    fn object_death_loss_facts(&mut self, object_id: ObjectID) -> Option<ObjectDeathLossFacts>;

    /// Execute C++ `TheEva->setShouldPlay` for the selected loss event.
    fn queue_object_death_loss_eva(&mut self, event: crate::eva::EvaEvent);

    /// Execute C++ `TheRadar->tryEvent(RADAR_EVENT_FAKE, getPosition())`.
    fn try_object_death_fake_radar_event(&mut self, position: glam::Vec3);
}

/// Execute C++ Object::onDie's local loss notification phase.
///
/// The exact input damage source, not preferred damage history, decides the
/// self-inflicted gate. Unit loss queues EVA before the fake radar event.
pub fn execute_object_death_loss_notification<H>(
    host: &mut H,
    object_id: ObjectID,
    damage_source: Option<ObjectID>,
) -> GameLogicResult<ObjectDeathLossNotificationOutcome>
where
    H: ObjectDeathLossNotificationHost + ?Sized,
{
    let Some(facts) = host.object_death_loss_facts(object_id) else {
        return Ok(ObjectDeathLossNotificationOutcome::NotAdmitted);
    };
    if !facts.exact_instance_live || !facts.on_die_started {
        return Ok(ObjectDeathLossNotificationOutcome::NotAdmitted);
    }
    if !facts.locally_controlled {
        return Ok(ObjectDeathLossNotificationOutcome::NotLocallyControlled);
    }
    if damage_source == Some(object_id) {
        return Ok(ObjectDeathLossNotificationOutcome::SelfInflicted);
    }
    if facts.structure && facts.mp_count_for_victory {
        host.queue_object_death_loss_eva(crate::eva::EvaEvent::BuildingLost);
        return Ok(ObjectDeathLossNotificationOutcome::BuildingLost);
    }
    if facts.infantry || facts.vehicle {
        host.queue_object_death_loss_eva(crate::eva::EvaEvent::UnitLost);
        host.try_object_death_fake_radar_event(facts.position);
        return Ok(ObjectDeathLossNotificationOutcome::UnitLost);
    }
    Ok(ObjectDeathLossNotificationOutcome::NoMatchingKind)
}

// ---------------------------------------------------------------------------
// Idle-worker UI removal (ninth C++ Object::onDie phase)
// ---------------------------------------------------------------------------

/// Host-observed facts for C++ Object::onDie's idle-worker removal gate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectDeathIdleWorkerFacts {
    /// The object birth whose earlier death phases ran is still installed.
    pub exact_instance_live: bool,
    /// The admitted Object::onDie callback has started for this birth.
    pub on_die_started: bool,
    /// C++ `getControllingPlayer()->getPlayerIndex()` when a controller exists.
    pub controlling_player: Option<u32>,
}

/// Result of the portable idle-worker removal decision chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectDeathIdleWorkerOutcome {
    /// The dying object is missing, replaced, or never entered onDie.
    NotAdmitted,
    /// C++ `getControllingPlayer()` was null; removeIdleWorker is not called.
    NoControllingPlayer,
    /// `TheInGameUI->removeIdleWorker(this, playerIndex)` executed. Removal of
    /// an object absent from the UI list is a successful no-op, as in C++.
    Removed { controlling_player: u32 },
}

/// Owning-world surface for idle-worker UI removal.
pub trait ObjectDeathIdleWorkerHost {
    /// Read dying-object facts after the loss-notification phase.
    fn object_death_idle_worker_facts(
        &mut self,
        object_id: ObjectID,
    ) -> Option<ObjectDeathIdleWorkerFacts>;

    /// Execute C++ `TheInGameUI->removeIdleWorker(this, playerIndex)` on the
    /// receiving presentation owner.
    fn remove_object_death_idle_worker(&mut self, object_id: ObjectID, player_index: u32);
}

/// Execute C++ Object::onDie's idle-worker UI removal phase.
pub fn execute_object_death_idle_worker_removal<H>(
    host: &mut H,
    object_id: ObjectID,
) -> GameLogicResult<ObjectDeathIdleWorkerOutcome>
where
    H: ObjectDeathIdleWorkerHost + ?Sized,
{
    let Some(facts) = host.object_death_idle_worker_facts(object_id) else {
        return Ok(ObjectDeathIdleWorkerOutcome::NotAdmitted);
    };
    if !facts.exact_instance_live || !facts.on_die_started {
        return Ok(ObjectDeathIdleWorkerOutcome::NotAdmitted);
    }
    let Some(controlling_player) = facts.controlling_player else {
        return Ok(ObjectDeathIdleWorkerOutcome::NoControllingPlayer);
    };
    host.remove_object_death_idle_worker(object_id, controlling_player);
    Ok(ObjectDeathIdleWorkerOutcome::Removed { controlling_player })
}

// ---------------------------------------------------------------------------
// Reconstruction restart and attacker transfer (tenth C++ Object::onDie phase)
// ---------------------------------------------------------------------------

/// Host-observed facts for the dying reconstruction scaffold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectDeathReconstructionFacts {
    /// The object birth whose earlier death phases ran is still installed.
    pub exact_instance_live: bool,
    /// The admitted Object::onDie callback has started for this birth.
    pub on_die_started: bool,
    /// C++ `testStatus(OBJECT_STATUS_RECONSTRUCTING)`.
    pub reconstructing: bool,
    /// C++ `getProducerID()` used to resolve the surviving hole.
    pub producer_id: Option<ObjectID>,
    /// C++ `getTemplate()` passed to `startRebuildProcess`.
    pub template_name: String,
}

/// Host-observed RebuildHole facts for the resolved producer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectDeathReconstructionHoleFacts {
    /// C++ `RebuildHoleBehavior::getRebuildHoleBehaviorInterfaceFromObject(hole) != NULL`.
    pub rebuild_hole_behavior_present: bool,
    /// Host representation base frame for its absolute worker deadline. Main
    /// supplies `max(1, currentFrame)` because it stores an absolute deadline
    /// where C++ stores a countdown; the observable delay is unchanged.
    pub restart_base_frame: u32,
    /// C++ `RebuildHoleBehaviorModuleData::m_workerRespawnDelay` in logic frames.
    pub worker_respawn_delay: u32,
}

/// Result of the portable reconstruction-death decision chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectDeathReconstructionOutcome {
    /// The dying object is missing, replaced, or never entered onDie.
    NotAdmitted,
    /// OBJECT_STATUS_RECONSTRUCTING is absent.
    NotReconstructing,
    /// The dying object has no producer ID.
    NoProducer,
    /// C++ `findObjectByID(getProducerID())` found no surviving hole object.
    NoHole,
    /// The hole exists. `restart` records whether a RebuildHole interface was
    /// present; attacker transfer is attempted either way, matching C++.
    HoleNotified {
        restart: Option<u32>,
        transfer_candidates: usize,
    },
}

/// Owning-world surface for reconstruction restart and attack transfer.
pub trait ObjectDeathReconstructionHost {
    /// Read dying-object facts after idle-worker removal.
    fn object_death_reconstruction_facts(
        &mut self,
        object_id: ObjectID,
    ) -> Option<ObjectDeathReconstructionFacts>;

    /// Resolve the producer hole and its RebuildHole facts. `None` means no
    /// object exists for the producer ID.
    fn object_death_reconstruction_hole_facts(
        &mut self,
        hole_id: ObjectID,
    ) -> Option<ObjectDeathReconstructionHoleFacts>;

    /// Execute C++ `rhbi->startRebuildProcess(template, dyingID)` on the exact
    /// hole. Worker destruction and all RebuildHole field mutation are host effects.
    fn restart_object_death_rebuild_process(
        &mut self,
        hole_id: ObjectID,
        template_name: &str,
        spawner_id: ObjectID,
        worker_due_frame: u32,
    ) -> GameLogicResult<()>;

    /// Object IDs in C++ GameLogic linked-list iteration order. Hosts include
    /// exactly the objects for which `obj->getAI()` can resolve.
    fn object_death_attack_transfer_candidates(&mut self) -> Vec<ObjectID>;

    /// Execute C++ `ai->transferAttack(dyingID, holeID)` for one candidate.
    fn transfer_object_death_attack(
        &mut self,
        candidate_id: ObjectID,
        dying_id: ObjectID,
        hole_id: ObjectID,
    );
}

/// Execute C++ Object::onDie's reconstruction restart/attack-transfer phase.
///
/// Rebuild restart is conditional on the interface, but the object-list attack
/// transfer runs whenever the producer object exists. Restart completes before
/// the first transfer candidate is visited.
pub fn execute_object_death_reconstruction_restart<H>(
    host: &mut H,
    object_id: ObjectID,
) -> GameLogicResult<ObjectDeathReconstructionOutcome>
where
    H: ObjectDeathReconstructionHost + ?Sized,
{
    let Some(facts) = host.object_death_reconstruction_facts(object_id) else {
        return Ok(ObjectDeathReconstructionOutcome::NotAdmitted);
    };
    if !facts.exact_instance_live || !facts.on_die_started {
        return Ok(ObjectDeathReconstructionOutcome::NotAdmitted);
    }
    if !facts.reconstructing {
        return Ok(ObjectDeathReconstructionOutcome::NotReconstructing);
    }
    let Some(producer_id) = facts.producer_id else {
        return Ok(ObjectDeathReconstructionOutcome::NoProducer);
    };
    let Some(hole) = host.object_death_reconstruction_hole_facts(producer_id) else {
        return Ok(ObjectDeathReconstructionOutcome::NoHole);
    };

    let restart = hole.rebuild_hole_behavior_present.then(|| {
        hole.restart_base_frame
            .wrapping_add(hole.worker_respawn_delay)
    });
    if let Some(worker_due_frame) = restart {
        host.restart_object_death_rebuild_process(
            producer_id,
            &facts.template_name,
            object_id,
            worker_due_frame,
        )?;
    }

    let candidates = host.object_death_attack_transfer_candidates();
    for candidate_id in &candidates {
        host.transfer_object_death_attack(*candidate_id, object_id, producer_id);
    }
    Ok(ObjectDeathReconstructionOutcome::HoleNotified {
        restart,
        transfer_candidates: candidates.len(),
    })
}

#[cfg(test)]
mod post_team_phase_tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    enum Event {
        LossFacts(ObjectID),
        Eva(crate::eva::EvaEvent),
        FakeRadar(glam::Vec3),
        IdleFacts(ObjectID),
        RemoveIdle(ObjectID, u32),
        ReconFacts(ObjectID),
        HoleFacts(ObjectID),
        Restart(ObjectID, String, ObjectID, u32),
        Candidates,
        Transfer(ObjectID, ObjectID, ObjectID),
    }

    struct PostTeamHost {
        loss: Option<ObjectDeathLossFacts>,
        idle: Option<ObjectDeathIdleWorkerFacts>,
        recon: Option<ObjectDeathReconstructionFacts>,
        hole: Option<ObjectDeathReconstructionHoleFacts>,
        candidates: Vec<ObjectID>,
        events: Vec<Event>,
    }

    impl PostTeamHost {
        fn new() -> Self {
            Self {
                loss: Some(ObjectDeathLossFacts {
                    exact_instance_live: true,
                    on_die_started: true,
                    locally_controlled: true,
                    structure: false,
                    mp_count_for_victory: false,
                    infantry: true,
                    vehicle: false,
                    position: glam::Vec3::new(1.0, 2.0, 3.0),
                }),
                idle: Some(ObjectDeathIdleWorkerFacts {
                    exact_instance_live: true,
                    on_die_started: true,
                    controlling_player: Some(4),
                }),
                recon: Some(ObjectDeathReconstructionFacts {
                    exact_instance_live: true,
                    on_die_started: true,
                    reconstructing: true,
                    producer_id: Some(20),
                    template_name: "GLABarracks".into(),
                }),
                hole: Some(ObjectDeathReconstructionHoleFacts {
                    rebuild_hole_behavior_present: true,
                    restart_base_frame: 7,
                    worker_respawn_delay: 45,
                }),
                candidates: vec![31, 32, 33],
                events: Vec::new(),
            }
        }
    }

    impl ObjectDeathLossNotificationHost for PostTeamHost {
        fn object_death_loss_facts(&mut self, object_id: ObjectID) -> Option<ObjectDeathLossFacts> {
            self.events.push(Event::LossFacts(object_id));
            self.loss
        }
        fn queue_object_death_loss_eva(&mut self, event: crate::eva::EvaEvent) {
            self.events.push(Event::Eva(event));
        }
        fn try_object_death_fake_radar_event(&mut self, position: glam::Vec3) {
            self.events.push(Event::FakeRadar(position));
        }
    }

    impl ObjectDeathIdleWorkerHost for PostTeamHost {
        fn object_death_idle_worker_facts(
            &mut self,
            object_id: ObjectID,
        ) -> Option<ObjectDeathIdleWorkerFacts> {
            self.events.push(Event::IdleFacts(object_id));
            self.idle
        }
        fn remove_object_death_idle_worker(&mut self, object_id: ObjectID, player_index: u32) {
            self.events.push(Event::RemoveIdle(object_id, player_index));
        }
    }

    impl ObjectDeathReconstructionHost for PostTeamHost {
        fn object_death_reconstruction_facts(
            &mut self,
            object_id: ObjectID,
        ) -> Option<ObjectDeathReconstructionFacts> {
            self.events.push(Event::ReconFacts(object_id));
            self.recon.clone()
        }
        fn object_death_reconstruction_hole_facts(
            &mut self,
            hole_id: ObjectID,
        ) -> Option<ObjectDeathReconstructionHoleFacts> {
            self.events.push(Event::HoleFacts(hole_id));
            self.hole
        }
        fn restart_object_death_rebuild_process(
            &mut self,
            hole_id: ObjectID,
            template_name: &str,
            spawner_id: ObjectID,
            worker_due_frame: u32,
        ) -> GameLogicResult<()> {
            self.events.push(Event::Restart(
                hole_id,
                template_name.into(),
                spawner_id,
                worker_due_frame,
            ));
            Ok(())
        }
        fn object_death_attack_transfer_candidates(&mut self) -> Vec<ObjectID> {
            self.events.push(Event::Candidates);
            self.candidates.clone()
        }
        fn transfer_object_death_attack(
            &mut self,
            candidate_id: ObjectID,
            dying_id: ObjectID,
            hole_id: ObjectID,
        ) {
            self.events.push(Event::Transfer(candidate_id, dying_id, hole_id));
        }
    }

    #[test]
    fn infantry_loss_queues_eva_before_fake_radar_at_exact_position() {
        let mut host = PostTeamHost::new();
        assert_eq!(
            execute_object_death_loss_notification(&mut host, 11, Some(30)).unwrap(),
            ObjectDeathLossNotificationOutcome::UnitLost
        );
        assert_eq!(
            host.events,
            [
                Event::LossFacts(11),
                Event::Eva(crate::eva::EvaEvent::UnitLost),
                Event::FakeRadar(glam::Vec3::new(1.0, 2.0, 3.0)),
            ]
        );
    }

    #[test]
    fn victory_structure_uses_building_branch_without_fake_radar() {
        let mut host = PostTeamHost::new();
        host.loss.as_mut().unwrap().structure = true;
        host.loss.as_mut().unwrap().mp_count_for_victory = true;
        host.loss.as_mut().unwrap().infantry = false;
        assert_eq!(
            execute_object_death_loss_notification(&mut host, 11, None).unwrap(),
            ObjectDeathLossNotificationOutcome::BuildingLost
        );
        assert_eq!(
            host.events,
            [Event::LossFacts(11), Event::Eva(crate::eva::EvaEvent::BuildingLost)]
        );
    }

    #[test]
    fn loss_notification_uses_exact_damage_source_for_self_inflicted_gate() {
        let mut host = PostTeamHost::new();
        assert_eq!(
            execute_object_death_loss_notification(&mut host, 11, Some(11)).unwrap(),
            ObjectDeathLossNotificationOutcome::SelfInflicted
        );
        assert_eq!(host.events, [Event::LossFacts(11)]);
    }

    #[test]
    fn loss_notification_stops_on_admission_control_or_kind_gates() {
        for (facts, source, expected) in [
            (None, None, ObjectDeathLossNotificationOutcome::NotAdmitted),
            (
                Some(ObjectDeathLossFacts {
                    exact_instance_live: false,
                    ..PostTeamHost::new().loss.unwrap()
                }),
                None,
                ObjectDeathLossNotificationOutcome::NotAdmitted,
            ),
            (
                Some(ObjectDeathLossFacts {
                    locally_controlled: false,
                    ..PostTeamHost::new().loss.unwrap()
                }),
                None,
                ObjectDeathLossNotificationOutcome::NotLocallyControlled,
            ),
            (
                Some(ObjectDeathLossFacts {
                    infantry: false,
                    ..PostTeamHost::new().loss.unwrap()
                }),
                None,
                ObjectDeathLossNotificationOutcome::NoMatchingKind,
            ),
        ] {
            let mut host = PostTeamHost::new();
            host.loss = facts;
            assert_eq!(
                execute_object_death_loss_notification(&mut host, 11, source).unwrap(),
                expected
            );
            assert!(
                !host.events.iter().any(|event| matches!(event, Event::Eva(_) | Event::FakeRadar(_))),
                "no loss effect for {expected:?}"
            );
        }
    }

    #[test]
    fn idle_worker_removal_uses_controlling_player_after_exact_admission() {
        let mut host = PostTeamHost::new();
        assert_eq!(
            execute_object_death_idle_worker_removal(&mut host, 11).unwrap(),
            ObjectDeathIdleWorkerOutcome::Removed { controlling_player: 4 }
        );
        assert_eq!(
            host.events,
            [Event::IdleFacts(11), Event::RemoveIdle(11, 4)]
        );
    }

    #[test]
    fn idle_worker_missing_controller_or_instance_never_removes() {
        for facts in [
            None,
            Some(ObjectDeathIdleWorkerFacts {
                exact_instance_live: false,
                on_die_started: true,
                controlling_player: Some(4),
            }),
            Some(ObjectDeathIdleWorkerFacts {
                exact_instance_live: true,
                on_die_started: true,
                controlling_player: None,
            }),
        ] {
            let mut host = PostTeamHost::new();
            host.idle = facts;
            let outcome = execute_object_death_idle_worker_removal(&mut host, 11).unwrap();
            assert!(matches!(
                outcome,
                ObjectDeathIdleWorkerOutcome::NotAdmitted
                    | ObjectDeathIdleWorkerOutcome::NoControllingPlayer
            ));
            assert!(
                !host.events.iter().any(|event| matches!(event, Event::RemoveIdle(..))),
                "no removal for {outcome:?}"
            );
        }
    }

    #[test]
    fn reconstruction_restart_precedes_ordered_attack_transfer_candidates() {
        let mut host = PostTeamHost::new();
        assert_eq!(
            execute_object_death_reconstruction_restart(&mut host, 11).unwrap(),
            ObjectDeathReconstructionOutcome::HoleNotified {
                restart: Some(52),
                transfer_candidates: 3,
            }
        );
        assert_eq!(
            host.events,
            [
                Event::ReconFacts(11),
                Event::HoleFacts(20),
                Event::Restart(20, "GLABarracks".into(), 11, 52),
                Event::Candidates,
                Event::Transfer(31, 11, 20),
                Event::Transfer(32, 11, 20),
                Event::Transfer(33, 11, 20),
            ]
        );
    }

    #[test]
    fn reconstruction_hole_without_interface_still_transfers_attackers() {
        let mut host = PostTeamHost::new();
        host.hole.as_mut().unwrap().rebuild_hole_behavior_present = false;
        assert_eq!(
            execute_object_death_reconstruction_restart(&mut host, 11).unwrap(),
            ObjectDeathReconstructionOutcome::HoleNotified {
                restart: None,
                transfer_candidates: 3,
            }
        );
        assert!(
            !host.events.iter().any(|event| matches!(event, Event::Restart(..))),
            "missing interface skips only startRebuildProcess"
        );
        assert!(host.events.iter().any(|event| matches!(event, Event::Transfer(31, 11, 20))));
    }

    #[test]
    fn reconstruction_deadline_wraps_and_carries_dying_template_and_id() {
        let mut host = PostTeamHost::new();
        host.hole.as_mut().unwrap().restart_base_frame = u32::MAX - 3;
        host.hole.as_mut().unwrap().worker_respawn_delay = 10;
        assert_eq!(
            execute_object_death_reconstruction_restart(&mut host, 11).unwrap(),
            ObjectDeathReconstructionOutcome::HoleNotified {
                restart: Some(6),
                transfer_candidates: 3,
            }
        );
        assert!(host.events.iter().any(|event| matches!(
            event,
            Event::Restart(20, template, 11, 6) if template == "GLABarracks"
        )));
    }

    #[test]
    fn reconstruction_gates_stop_before_hole_or_transfer_in_cpp_order() {
        for (recon, hole, expected) in [
            (None, Some(ObjectDeathReconstructionHoleFacts::default()), ObjectDeathReconstructionOutcome::NotAdmitted),
            (
                Some(ObjectDeathReconstructionFacts {
                    reconstructing: false,
                    ..PostTeamHost::new().recon.unwrap()
                }),
                Some(ObjectDeathReconstructionHoleFacts::default()),
                ObjectDeathReconstructionOutcome::NotReconstructing,
            ),
            (
                Some(ObjectDeathReconstructionFacts {
                    producer_id: None,
                    ..PostTeamHost::new().recon.unwrap()
                }),
                Some(ObjectDeathReconstructionHoleFacts::default()),
                ObjectDeathReconstructionOutcome::NoProducer,
            ),
            (
                Some(PostTeamHost::new().recon.unwrap()),
                None,
                ObjectDeathReconstructionOutcome::NoHole,
            ),
        ] {
            let mut host = PostTeamHost::new();
            host.recon = recon;
            host.hole = hole;
            assert_eq!(
                execute_object_death_reconstruction_restart(&mut host, 11).unwrap(),
                expected
            );
            assert!(
                !host.events.iter().any(|event| matches!(event, Event::Restart(..) | Event::Transfer(..))),
                "no reconstruction effect for {expected:?}"
            );
        }
    }
}
