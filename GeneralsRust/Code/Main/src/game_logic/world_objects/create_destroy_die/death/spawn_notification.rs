//! Host binding for the sim-owned Object::onDie spawn-death notification.
//! Spawn rosters, kill credit, and destruction remain Main effects.
use super::*;
use generals_sim::object_death::{
    ObjectDeathSpawnFacts, ObjectDeathSpawnNotificationHost, ObjectDeathSpawnNotificationOutcome,
    ObjectDeathSpawnerFacts,
};

struct OwnedObjectDeathSpawnNotificationHost<'world, 'effects, 'presentation> {
    world: &'world mut GameLogic,
    birth: u64,
    epoch: u64,
    effects: &'effects mut crate::game_logic::ScriptPresentationEffects<'presentation>,
}

impl ObjectDeathSpawnNotificationHost for OwnedObjectDeathSpawnNotificationHost<'_, '_, '_> {
    fn object_death_spawn_facts(
        &mut self,
        object_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<ObjectDeathSpawnFacts> {
        let id = ObjectId(object_id);
        let object = self.world.objects.get(&id)?;
        Some(ObjectDeathSpawnFacts {
            exact_instance_live: self.world.spawn_identity_matches(id, self.birth, self.epoch),
            on_die_started: object.status.on_die_started,
            producer_id: object.producer_id.map(|producer| producer.0),
        })
    }

    fn object_death_spawner_facts(
        &mut self,
        producer_id: generals_game_domain::primitives::ObjectID,
        dead_spawn: generals_game_domain::primitives::ObjectID,
    ) -> Option<ObjectDeathSpawnerFacts> {
        let producer = self.world.objects.get(&ObjectId(producer_id))?;
        let spec = GameLogic::resolve_host_spawn_behavior_spec(producer);
        Some(ObjectDeathSpawnerFacts {
            spawn_behavior_present: spec.is_some(),
            dead_spawn_member: producer.spawn_behavior.contains_child(
                ObjectId(dead_spawn),
                &self.birth,
            ),
            replacement_delay: spec.as_ref().map_or(0, |spec| spec.replacement_delay),
            current_frame: self.world.frame,
            aggregate_health: producer.spawn_behavior.schedule.aggregate_health,
            spawn_count: producer.spawn_behavior.schedule.spawn_count as u32,
        })
    }

    fn apply_object_death_spawn_roster_removal(
        &mut self,
        producer_id: generals_game_domain::primitives::ObjectID,
        dead_spawn: generals_game_domain::primitives::ObjectID,
        replacement_due_frame: u32,
    ) {
        if let Some(producer) = self.world.objects.get_mut(&ObjectId(producer_id)) {
            producer.spawn_behavior.schedule.enqueue_replacement(replacement_due_frame);
            let _ = producer.spawn_behavior.forget_child(ObjectId(dead_spawn), &self.birth);
            // SpawnBehavior.cpp:745-747 erases the roster member and then
            // decrements the independent count without a floor.
            producer.spawn_behavior.schedule.spawn_count = producer.spawn_behavior.schedule.spawn_count.wrapping_sub(1);
        }
    }

    fn object_death_spawn_killer_present(
        &mut self,
        killer_id: generals_game_domain::primitives::ObjectID,
    ) -> bool {
        self.world.objects.contains_key(&ObjectId(killer_id))
    }

    fn score_object_death_spawn_kill(
        &mut self,
        killer_id: generals_game_domain::primitives::ObjectID,
        producer_id: generals_game_domain::primitives::ObjectID,
    ) {
        self.world
            .record_owned_score_the_kill(ObjectId(killer_id), ObjectId(producer_id));
    }

    fn destroy_object_death_spawner(
        &mut self,
        producer_id: generals_game_domain::primitives::ObjectID,
    ) -> generals_sim::GameLogicResult<()> {
        self.world.destroy_object_with_effects(
            ObjectId(producer_id),
            &mut *self.effects,
        )
    }
}

impl GameLogic {
    /// Execute C++ Object::onDie's SpawnBehavior::onSpawnDeath phase for the
    /// admitted object birth. Sim owns resolution/admission/branch order; this
    /// adapter only supplies facts and performs owning-world mutations.
    pub(super) fn execute_owned_object_death_spawn_notification(
        &mut self,
        id: ObjectId,
        birth: u64,
        epoch: u64,
        damage_source: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<ObjectDeathSpawnNotificationOutcome> {
        let mut host = OwnedObjectDeathSpawnNotificationHost {
            world: self,
            birth,
            epoch,
            effects,
        };
        generals_sim::object_death::execute_object_death_spawn_notification(
            &mut host,
            id.0,
            damage_source.map(|source| source.0),
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::{GameLogic, ObjectId, Player, Team};
    use glam::Vec3;

    fn fixture(aggregate: bool) -> (GameLogic, ObjectId, ObjectId) {
        let aggregate_line = if aggregate { "  AggregateHealth = Yes\n" } else { "" };
        let ini = format!(
            r#"Object SpawnDeathNest
 KindOf = STRUCTURE
 Behavior = SpawnBehavior Spawn
  SpawnNumber = 1
  SpawnTemplateName = SpawnDeathChild
  SpawnReplaceDelay = 1500
{aggregate_line} End
End
Object SpawnDeathChild
 KindOf = INFANTRY
End
"#
        );
        let content = crate::assets::ReceivingObjectContent::from_sources([(
            "spawn-death.ini".into(),
            ini,
        )])
        .unwrap();
        let mut world = GameLogic::new();
        world.admit_receiving_module_content(content).unwrap();
        world.add_player(Player::new(0, Team::GLA, "Local", true));
        let parent = world
            .create_object("SpawnDeathNest", Team::GLA, Vec3::ZERO)
            .unwrap();
        let child = world
            .create_object("SpawnDeathChild", Team::GLA, Vec3::ZERO)
            .unwrap();
        let birth = world.host_object(child).unwrap().visual_object_generation;
        {
            let parent_object = world.host_object_mut(parent).unwrap();
            parent_object.spawn_behavior.remember_child(child, birth, None);
            parent_object.spawn_behavior.schedule.spawn_count = 1;
        }
        world.host_object_mut(child).unwrap().producer_id = Some(parent);
        world.set_current_frame(7);
        (world, parent, child)
    }

    fn kill(world: &mut GameLogic, id: ObjectId) {
        let input = crate::game_logic::object::OnDieInput {
            source: None,
            damage_type: DamageType::Unresistable,
            death_type: HostDeathType::Normal,
            actual_damage_dealt: 100.0,
            actual_damage_clipped: 100.0,
        };
        world
            .mark_object_for_destruction_with_topple(id, None, input, None)
            .expect("death start");
    }

    #[test]
    fn object_death_spawn_notification_enqueues_cpp_delay_and_removes_exact_child() {
        let (mut world, parent, child) = fixture(false);

        kill(&mut world, child);

        let parent_object = world.host_object(parent).unwrap();
        assert_eq!(parent_object.spawn_behavior.schedule.replacement_times(), &[52]);
        assert!(parent_object.spawn_behavior.child_births().is_empty());
    }

    #[test]
    fn object_death_spawn_notification_rejects_producer_id_without_roster_membership() {
        let (mut world, parent, child) = fixture(false);
        let birth = world.host_object(child).unwrap().visual_object_generation;
        assert!(
            world
                .host_object_mut(parent)
                .unwrap()
                .spawn_behavior.forget_child(child, &birth)
        );

        kill(&mut world, child);

        let parent_object = world.host_object(parent).unwrap();
        assert!(parent_object.spawn_behavior.schedule.replacement_times().is_empty());
        assert!(parent_object.spawn_behavior.child_births().is_empty());
    }

    #[test]
    fn object_death_spawn_aggregate_last_spawn_queues_spawner_direct_destruction() {
        let (mut world, parent, child) = fixture(true);

        kill(&mut world, child);

        assert_eq!(world.host_object(parent).unwrap().spawn_behavior.schedule.spawn_count, 0);
        assert!(world.host_object(parent).unwrap().status.destroyed);
        assert!(
            world
                .pending_object_removal_snapshot()
                .iter()
                .any(|record| record.id == parent && !record.needs_death_effects()),
            "AggregateHealth uses GameLogic::destroyObject, not a second onDie"
        );
    }

    #[test]
    fn object_death_spawn_notification_stays_on_driving_world_with_same_ids() {
        let (mut owner, parent, child) = fixture(false);
        let (peer, peer_parent, peer_child) = fixture(false);
        assert_eq!((parent, child), (peer_parent, peer_child));

        peer.with_own_services(|| kill(&mut owner, child));

        assert_eq!(
            owner.host_object(parent).unwrap().spawn_behavior.schedule.replacement_times(),
            &[52]
        );
        assert!(owner.host_object(parent).unwrap().spawn_behavior.child_births().is_empty());
        assert!(
            peer
                .host_object(peer_parent)
                .unwrap()
                .spawn_behavior.schedule.replacement_times()
                .is_empty()
        );
        assert_eq!(
            peer.host_object(peer_parent).unwrap().spawn_behavior.child_births().len(),
            1
        );
    }
}
