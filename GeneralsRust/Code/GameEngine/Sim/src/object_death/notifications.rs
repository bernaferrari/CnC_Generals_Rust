//! Team script notification, EVA loss notification, idle-worker UI removal,
//! and reconstruction restart/attack transfer (seventh through tenth C++
//! `Object::onDie` phases).

use super::*;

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
