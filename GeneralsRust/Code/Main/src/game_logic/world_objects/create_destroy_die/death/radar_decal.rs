//! Host binding for the sim-owned post-Die radar/terrain-decal phase chain.
//! Radar storage and Drawable residual mutation remain Main effects.
use super::*;
use generals_sim::object_death::{
    ObjectDeathRadarDecalFacts, ObjectDeathRadarDecalHost, ObjectDeathRadarDecalOutcome,
};

struct OwnedObjectDeathRadarDecalHost<'world> {
    world: &'world mut GameLogic,
    birth: u64,
    epoch: u64,
}

impl OwnedObjectDeathRadarDecalHost<'_> {
    fn exact_instance_live(&self, id: ObjectId) -> bool {
        self.world
            .spawn_identity_matches(id, self.birth, self.epoch)
    }
}

impl ObjectDeathRadarDecalHost for OwnedObjectDeathRadarDecalHost<'_> {
    fn object_death_radar_decal_facts(
        &mut self,
        object_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<ObjectDeathRadarDecalFacts> {
        let id = ObjectId(object_id);
        self.world.objects.get(&id)?;
        Some(ObjectDeathRadarDecalFacts {
            exact_instance_live: self.exact_instance_live(id),
            radar_data_present: self.world.radar.contains_object(object_id),
        })
    }

    fn remove_object_death_radar(&mut self, object_id: generals_game_domain::primitives::ObjectID) {
        self.world.host_radar_remove_object(ObjectId(object_id));
    }

    fn object_death_terrain_decal_drawable_present(
        &mut self,
        object_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<bool> {
        self.world
            .objects
            .get(&ObjectId(object_id))
            .map(|object| object.has_drawable)
    }

    fn fade_object_death_terrain_decal(
        &mut self,
        object_id: generals_game_domain::primitives::ObjectID,
        target: f32,
        rate: f32,
    ) {
        if let Some(object) = self.world.objects.get_mut(&ObjectId(object_id)) {
            object.set_terrain_decal_fade_target(target, rate);
        }
    }
}

impl GameLogic {
    /// Execute C++ Object::onDie's post-Die radar removal and decal fade for
    /// the admitted object birth. Sim owns the checks and phase ordering; this
    /// adapter only exposes host facts and performs host mutations.
    pub(super) fn execute_owned_object_death_radar_decal_cleanup(
        &mut self,
        id: ObjectId,
        birth: u64,
        epoch: u64,
    ) -> generals_sim::GameLogicResult<ObjectDeathRadarDecalOutcome> {
        let mut host = OwnedObjectDeathRadarDecalHost {
            world: self,
            birth,
            epoch,
        };
        generals_sim::object_death::execute_object_death_radar_and_terrain_decal(&mut host, id.0)
    }
}

#[cfg(test)]
mod tests {
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::host_battlemaster::TERRAIN_DECAL_CRATE;
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    fn world() -> (GameLogic, crate::game_logic::ObjectId) {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        let mut template = ThingTemplate::new("RadarDecalInfantry");
        template.add_kind_of(KindOf::Infantry).set_health(100.0);
        world
            .templates
            .insert("RadarDecalInfantry".into(), template);
        let id = world
            .create_object_for_player("RadarDecalInfantry", 0, Vec3::ZERO)
            .expect("radar decal object");
        (world, id)
    }

    fn kill(world: &mut GameLogic, id: crate::game_logic::ObjectId) {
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
    fn object_death_removes_radar_and_starts_cpp_terrain_decal_fade_before_retirement() {
        let (mut world, id) = world();
        world.host_radar_add_object(id);
        assert!(world.radar.contains_object(id.0));
        {
            let object = world.objects.get_mut(&id).unwrap();
            object.set_terrain_decal(TERRAIN_DECAL_CRATE);
            object.set_terrain_decal_size(4.0, 4.0);
            object.set_terrain_decal_fade_target(1.0, 0.25);
        }

        kill(&mut world, id);

        assert!(
            !world.radar.contains_object(id.0),
            "C++ Object::onDie removes radar data before spawn/team phases and physical retirement"
        );
        let object = world
            .objects
            .get(&id)
            .expect("death does not physically retire synchronously");
        assert_eq!(object.terrain_decal_fade_target, 0.0);
        assert_eq!(object.terrain_decal_fade_rate, -0.03);
    }

    #[test]
    fn object_death_without_drawable_removes_radar_without_decal_mutation() {
        let (mut world, id) = world();
        world.host_radar_add_object(id);
        {
            let object = world.objects.get_mut(&id).unwrap();
            object.has_drawable = false;
            object.set_terrain_decal(TERRAIN_DECAL_CRATE);
            object.set_terrain_decal_fade_target(1.0, 0.25);
        }

        kill(&mut world, id);

        assert!(!world.radar.contains_object(id.0));
        let object = world.objects.get(&id).unwrap();
        assert_eq!(object.terrain_decal_fade_target, 1.0);
        assert_eq!(object.terrain_decal_fade_rate, 0.25);
    }

    #[test]
    fn object_death_radar_decal_cleanup_stays_on_driving_world() {
        let (mut owner, id) = world();
        let (mut peer, peer_id) = world();
        assert_eq!(id, peer_id);
        for logic in [&mut owner, &mut peer] {
            logic.host_radar_add_object(id);
            let object = logic.objects.get_mut(&id).unwrap();
            object.set_terrain_decal(TERRAIN_DECAL_CRATE);
            object.set_terrain_decal_fade_target(1.0, 0.25);
        }

        peer.with_own_services(|| kill(&mut owner, id));

        assert!(!owner.radar.contains_object(id.0));
        assert!(peer.radar.contains_object(id.0));
        assert_eq!(owner.objects[&id].terrain_decal_fade_target, 0.0);
        assert_eq!(owner.objects[&id].terrain_decal_fade_rate, -0.03);
        assert_eq!(peer.objects[&id].terrain_decal_fade_target, 1.0);
        assert_eq!(peer.objects[&id].terrain_decal_fade_rate, 0.25);
    }

    #[test]
    fn object_death_same_zero_decal_target_preserves_existing_rate_like_cpp_drawable() {
        let (mut world, id) = world();
        {
            let object = world.objects.get_mut(&id).unwrap();
            object.set_terrain_decal(TERRAIN_DECAL_CRATE);
            object.set_terrain_decal_fade_target(1.0, 0.25);
            object.set_terrain_decal_fade_target(0.0, -0.125);
        }

        kill(&mut world, id);

        let object = world.objects.get(&id).unwrap();
        assert_eq!(object.terrain_decal_fade_target, 0.0);
        assert_eq!(
            object.terrain_decal_fade_rate, -0.125,
            "Drawable::setTerrainDecalFadeTarget only replaces the rate when the target changes"
        );
    }
}
