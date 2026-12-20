//! Radar removal, terrain-decal fade, and spawn-death notification
//! (third through fifth C++ `Object::onDie` phases).

use super::*;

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
