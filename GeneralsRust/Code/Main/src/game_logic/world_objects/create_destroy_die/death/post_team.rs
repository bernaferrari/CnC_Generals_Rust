//! Host binding for the sim-owned post-team Object::onDie notification phases.
//! EVA/radar queues and the presentation removal receipt remain Main effects.
use super::*;
use generals_sim::object_death::{
    ObjectDeathIdleWorkerFacts, ObjectDeathIdleWorkerHost, ObjectDeathIdleWorkerOutcome,
    ObjectDeathLossFacts, ObjectDeathLossNotificationHost, ObjectDeathLossNotificationOutcome,
};

struct OwnedObjectDeathPostTeamHost<'world> {
    world: &'world mut GameLogic,
    birth: u64,
    epoch: u64,
}

impl OwnedObjectDeathPostTeamHost<'_> {
    fn exact_instance_live(&self, id: ObjectId) -> bool {
        self.world.spawn_identity_matches(id, self.birth, self.epoch)
    }
}

impl ObjectDeathLossNotificationHost for OwnedObjectDeathPostTeamHost<'_> {
    fn object_death_loss_facts(
        &mut self,
        object_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<ObjectDeathLossFacts> {
        let id = ObjectId(object_id);
        let object = self.world.objects.get(&id)?;
        let controlling_player = self.world.player_owner_for_host_object(object);
        Some(ObjectDeathLossFacts {
            exact_instance_live: self.exact_instance_live(id),
            on_die_started: object.status.death.started,
            locally_controlled: controlling_player
                .is_some_and(|player| self.world.is_local_player(player)),
            structure: object.is_kind_of(KindOf::Structure),
            mp_count_for_victory: object.is_kind_of(KindOf::MpCountForVictory),
            infantry: object.is_kind_of(KindOf::Infantry),
            vehicle: object.is_kind_of(KindOf::Vehicle),
            position: object.get_position(),
        })
    }

    fn queue_object_death_loss_eva(&mut self, event: generals_sim::eva::EvaEvent) {
        self.world.feedback.eva_announcements.request(event);
        match event {
            generals_sim::eva::EvaEvent::BuildingLost => {
                self.world.special_ops.unit_abilities.saboteur.record_eva_building_lost();
            }
            generals_sim::eva::EvaEvent::UnitLost => {
                self.world.special_ops.unit_abilities.saboteur.record_eva_unit_lost();
            }
            _ => {}
        }
    }

    fn try_object_death_fake_radar_event(&mut self, position: glam::Vec3) {
        // Main uses Y-up object coordinates; the Common radar type uses the
        // original X/Z-ground-plane layout. Preserve the established conversion.
        let radar = self.world.radar_mut();
        let loc = game_engine::common::system::radar::Coord3D {
            x: position.x,
            y: position.z,
            z: position.y,
        };
        let _ = radar.try_event(
            game_engine::common::system::radar::RadarEventType::Fake,
            &loc,
        );
    }
}

impl ObjectDeathIdleWorkerHost for OwnedObjectDeathPostTeamHost<'_> {
    fn object_death_idle_worker_facts(
        &mut self,
        object_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<ObjectDeathIdleWorkerFacts> {
        let id = ObjectId(object_id);
        let object = self.world.objects.get(&id)?;
        Some(ObjectDeathIdleWorkerFacts {
            exact_instance_live: self.exact_instance_live(id),
            on_die_started: object.status.death.started,
            controlling_player: self.world.player_owner_for_host_object(object),
        })
    }

    fn remove_object_death_idle_worker(
        &mut self,
        object_id: generals_game_domain::primitives::ObjectID,
        _player_index: u32,
    ) {
        // Main represents the idle-worker list as a live presentation query
        // rather than C++ InGameUI's mutable Object*. The removal receipt is
        // therefore stored on the exact dying object birth and subtracted by
        // that query; this is the same observable UI effect without a second
        // object registry.
        if let Some(object) = self.world.objects.get_mut(&ObjectId(object_id)) {
            object.status.death.idle_worker_removed = true;
        }
    }
}

impl GameLogic {
    /// Execute C++ Object::onDie's EVA loss/fake-radar phase for the admitted
    /// object birth. Sim owns local/self/kind admission and effect ordering.
    pub(super) fn execute_owned_object_death_loss_notification(
        &mut self,
        id: ObjectId,
        birth: u64,
        epoch: u64,
        damage_source: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<ObjectDeathLossNotificationOutcome> {
        let mut host = OwnedObjectDeathPostTeamHost {
            world: self,
            birth,
            epoch,
        };
        generals_sim::object_death::execute_object_death_loss_notification(
            &mut host,
            id.0,
            damage_source.map(|source| source.0),
        )
    }

    /// Execute C++ Object::onDie's idle-worker removal phase for the admitted
    /// object birth. Sim owns controller admission; Main stores the receiving
    /// presentation removal receipt.
    pub(super) fn execute_owned_object_death_idle_worker_removal(
        &mut self,
        id: ObjectId,
        birth: u64,
        epoch: u64,
    ) -> generals_sim::GameLogicResult<ObjectDeathIdleWorkerOutcome> {
        let mut host = OwnedObjectDeathPostTeamHost {
            world: self,
            birth,
            epoch,
        };
        generals_sim::object_death::execute_object_death_idle_worker_removal(&mut host, id.0)
    }
}
