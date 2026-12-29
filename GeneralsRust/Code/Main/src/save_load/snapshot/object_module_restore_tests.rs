//! Behavioral save/load tests for the Object lifecycle continuations.
use super::object_upgrades::{RadarUpgradeSnapshot, apply_second_life_bits};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::SaveLoadError;

#[cfg(test)]
mod object_creation_upgrade_state_tests {
    use super::*;
    use crate::game_logic::Team;
    use glam::Vec3;

    fn world_with_creation_modules() -> (GameLogic, ObjectId) {
        let mut world = GameLogic::new();
        world
            .admit_object_ini_sources([(
                "saved-creation-upgrade.ini".into(),
                "Object SavedCreationUpgradeHost\n KindOf = VEHICLE SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = ObjectCreationUpgrade FirstCreation\n  TriggeredBy = Upgrade_Veterancy_VETERAN\n  UpgradeObject = None\n End\n Behavior = StatusBitsUpgrade SavedStatus\n  TriggeredBy = Upgrade_Veterancy_VETERAN\n  StatusToSet = BOOBY_TRAPPED\n End\n Behavior = ObjectCreationUpgrade SecondCreation\n  TriggeredBy = Upgrade_Veterancy_ELITE\n  UpgradeObject = None\n End\nEnd\n".into(),
            )])
            .expect("receiving OCU catalog should admit");
        let id = world
            .create_object("SavedCreationUpgradeHost", Team::USA, Vec3::ZERO)
            .expect("catalog host should create");
        (world, id)
    }

    #[test]
    fn executed_module_latches_survive_world_restore() {
        let (mut source, id) = world_with_creation_modules();
        source
            .host_object_mut(id)
            .unwrap()
            .armament.upgrades.applied_modules.object_creation_upgrade_executed = vec![true, false];
        source
            .host_object_mut(id)
            .unwrap()
            .armament.upgrades.applied_modules.status_bits_upgrade_executed = vec![true];

        let builder = super::super::SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&source).unwrap();
        let bytes = generals_save::codec::encode(&saved).unwrap();
        let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();

        let (mut restored, restored_id) = world_with_creation_modules();
        assert_eq!(restored_id, id);
        builder
            .restore_from_snapshot(&decoded, &mut restored)
            .unwrap();
        assert_eq!(
            restored
                .host_object(id)
                .unwrap()
                .armament.upgrades.applied_modules.object_creation_upgrade_executed,
            [true, false]
        );
        assert_eq!(
            restored
                .host_object(id)
                .unwrap()
                .armament.upgrades.applied_modules.status_bits_upgrade_executed,
            [true]
        );
    }

    #[test]
    fn invalid_module_slots_leave_the_receiving_object_unchanged() {
        let (mut source, id) = world_with_creation_modules();
        source.host_object_mut(id).unwrap().armament.upgrades.armor_set_second_life = true;
        source
            .host_object_mut(id)
            .unwrap()
            .armament.upgrades.applied_modules.object_creation_upgrade_executed = vec![true];
        let (mut receiver, receiver_id) = world_with_creation_modules();
        assert_eq!(id, receiver_id);
        let builder = super::super::SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&source).unwrap();

        let error = builder
            .restore_from_snapshot(&saved, &mut receiver)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("ObjectCreationUpgrade executed-state count"),
            "{error}"
        );
        assert!(!receiver.host_object(id).unwrap().armament.upgrades.armor_set_second_life);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_battle_bus::HostBattleBusBodyData;
    use crate::game_logic::host_enum_table_residual::{
        radar_extending_model_bit, radar_upgraded_model_bit, second_life_model_bit,
        stunned_flailing_model_bit,
    };
    use crate::game_logic::host_slow_death::{HostSlowDeathData, HostSlowDeathPhase};
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};
    use glam::Vec3;

    // PhysicsUpdate.cpp:623-663: save after the motive force was applied but
    // before Physics consumes it. Braking suppresses horizontal displacement,
    // not acceleration or vertical displacement.
    #[test]
    fn saved_pending_motive_force_and_braking_continue_in_public_world_frames() {
        fn world() -> (GameLogic, ObjectId) {
            let mut world = GameLogic::new();
            world
                .definitions.templates
                .insert("PhysicsFrame".into(), ThingTemplate::new("PhysicsFrame"));
            world.add_player(Player::new(0, Team::USA, "USA", true));
            let id = world
                .create_object("PhysicsFrame", Team::USA, Vec3::new(10., 100., 20.))
                .unwrap();
            (world, id)
        }
        let (mut source, id) = world();
        let (peer, peer_id) = world();
        assert_eq!(id, peer_id);
        {
            let object = source.host_object_mut(id).unwrap();
            object.motion.physics.physics_mass = 1.;
            object.motion.physics.aerodynamic_friction = 0.;
            object.motion.physics_motion.allow_to_fall = true;
            object.motion.locomotor.is_braking = true;
            object.apply_tick_motive_force(Vec3::new(2., 1., 0.), 0);
            object.motion.physics.motive_force_expires = 2;
        }
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let snapshot = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
        let (mut loaded, loaded_id) = world();
        assert_eq!(id, loaded_id);
        builder
            .restore_from_snapshot(&snapshot, &mut loaded)
            .unwrap();

        for world in [&mut source, &mut loaded] {
            world.update_with_dt(1. / 30.);
            let object = world.host_object(id).unwrap();
            assert_eq!(object.previous_velocity_change(), Vec3::new(60., 30., 0.));
            assert!(object.is_motive(1));
            assert!((object.movement.velocity.x - 60.).abs() < 1e-5);
            assert!((object.movement.velocity.y - (30. - 64. / 30.)).abs() < 1e-5);
            assert!((object.get_position().x - 10.).abs() < 1e-5);
            assert!((object.get_position().y - (101. - 64. / 900.)).abs() < 1e-5);
            world.update_with_dt(1. / 30.);
            assert!(!world.host_object(id).unwrap().is_motive(2));
            world
                .host_object_mut(id)
                .unwrap()
                .apply_tick_force(Vec3::new(3., 0., 0.), 2);
            world.update_with_dt(1. / 30.);
            let object = world.host_object(id).unwrap();
            assert!((object.movement.velocity.x - 150.).abs() < 1e-5);
            assert!((object.get_position().x - 10.).abs() < 1e-5);
        }
        let untouched = peer.host_object(peer_id).unwrap();
        assert_eq!(untouched.get_position(), Vec3::new(10., 100., 20.));
        assert_eq!(untouched.movement.velocity, Vec3::ZERO);
        assert_eq!(untouched.motion.physics.motive_force_expires, 0);
    }

    #[test]
    fn motive_deadline_advances_while_held_and_structure_physics_is_skipped() {
        fn world() -> (GameLogic, ObjectId, ObjectId) {
            let mut world = GameLogic::new();
            world
                .definitions.templates
                .insert("HeldDeadline".into(), ThingTemplate::new("HeldDeadline"));
            let mut structure = ThingTemplate::new("StructureDeadline");
            structure.add_kind_of(crate::game_logic::KindOf::Structure);
            world
                .definitions.templates
                .insert("StructureDeadline".into(), structure);
            world.add_player(Player::new(0, Team::USA, "USA", true));
            let held = world
                .create_object("HeldDeadline", Team::USA, Vec3::new(10., 100., 20.))
                .unwrap();
            let building = world
                .create_object("StructureDeadline", Team::USA, Vec3::new(50., 0., 20.))
                .unwrap();
            (world, held, building)
        }
        let (mut source, held, building) = world();
        let (peer, peer_held, peer_building) = world();
        assert_eq!((held, building), (peer_held, peer_building));
        source.host_object_mut(held).unwrap().status.disabled_held = true;
        for id in [held, building] {
            source
                .host_object_mut(id)
                .unwrap()
                .apply_motive_force(Vec3::ZERO, 0);
        }
        let builder = super::super::SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&source).unwrap();
        let bytes = generals_save::codec::encode(&saved).unwrap();
        let saved = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
        let (mut restored, _, _) = world();
        builder
            .restore_from_snapshot(&saved, &mut restored)
            .unwrap();
        for world in [&mut source, &mut restored] {
            for _ in 0..9 {
                world.update_with_dt(1. / 30.);
            }
            for id in [held, building] {
                assert!(world.host_object(id).unwrap().is_motive(9));
            }
            world.update_with_dt(1. / 30.);
            for id in [held, building] {
                let object = world.host_object(id).unwrap();
                assert_eq!(object.motion.physics.motive_force_expires, 10);
                assert!(!object.is_motive(10));
            }
            world.host_object_mut(held).unwrap().status.disabled_held = false;
            world
                .host_object_mut(held)
                .unwrap()
                .apply_physics_force(Vec3::X, 10);
            assert!(world.host_object(held).unwrap().motion.physics.pending_velocity_change.x > 0.);
        }
        assert_eq!(peer.host_object(peer_held).unwrap().motion.physics.motive_force_expires, 0);
        assert_eq!(
            peer.host_object(peer_building)
                .unwrap()
                .motion.physics.motive_force_expires,
            0
        );
    }

    #[test]
    fn motive_deadline_uses_original_unsigned_wrap_comparison() {
        let mut world = GameLogic::new();
        world
            .definitions.templates
            .insert("WrapDeadline".into(), ThingTemplate::new("WrapDeadline"));
        world.add_player(Player::new(0, Team::USA, "USA", true));
        let id = world
            .create_object("WrapDeadline", Team::USA, Vec3::ZERO)
            .unwrap();
        world.timing.frame = u32::MAX - 1;
        world
            .host_object_mut(id)
            .unwrap()
            .apply_motive_force(Vec3::ZERO, u32::MAX - 1);
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&world).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let snapshot = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
        let mut restored = GameLogic::new();
        restored.definitions.templates = world.definitions.templates.clone();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();
        for object in [
            world.host_object(id).unwrap(),
            restored.host_object(id).unwrap(),
        ] {
            assert_eq!(object.motion.physics.motive_force_expires, 8);
            assert!(!object.is_motive(u32::MAX - 1));
            assert!(object.is_motive(0));
            assert!(!object.is_motive(8));
        }
    }

    #[test]
    fn malformed_physics_world_load_preserves_live_receiver_and_peer() {
        fn world() -> (GameLogic, ObjectId) {
            let mut world = GameLogic::new();
            world
                .definitions.templates
                .insert("PhysicsReject".into(), ThingTemplate::new("PhysicsReject"));
            world.add_player(Player::new(0, Team::USA, "USA", true));
            let id = world
                .create_object("PhysicsReject", Team::USA, Vec3::new(10., 100., 20.))
                .unwrap();
            (world, id)
        }
        let (mut source, id) = world();
        source
            .host_object_mut(id)
            .unwrap()
            .apply_physics_force(Vec3::new(4., 0., 0.), 0);
        let (mut receiver, receiver_id) = world();
        let (peer, peer_id) = world();
        assert_eq!((id, id), (receiver_id, peer_id));
        receiver
            .host_object_mut(id)
            .unwrap()
            .apply_physics_force(Vec3::new(7., 0., 0.), 0);
        let identity = receiver
            .host_object(id)
            .unwrap()
            .display.visual_draw_identity_token
            .clone();
        let pending_before = receiver.host_object(id).unwrap().motion.physics.pending_velocity_change;
        assert!(pending_before.x > 0.);
        let builder = super::super::SnapshotBuilder::new();
        let valid = builder.create_world_snapshot(&source).unwrap();
        let wire = generals_save::codec::encode(&valid).unwrap();

        for corruption in 0..3 {
            let mut bad = super::super::decode_bincode_world_snapshot(&wire).unwrap();
            let saved = bad.objects.get_mut(&id).unwrap();
            let physics = &mut saved.lifecycle.components.physics;
            match corruption {
                0 => physics.as_mut().unwrap().pending_velocity_change.x = f32::NAN,
                1 => physics.as_mut().unwrap().owner = ObjectId(id.0 + 1),
                _ => *physics = None,
            }
            let error = builder
                .restore_from_snapshot(&bad, &mut receiver)
                .unwrap_err();
            assert!(error.to_string().contains("physics lifecycle"), "{error}");
            assert!(std::sync::Arc::ptr_eq(
                &identity,
                &receiver.host_object(id).unwrap().display.visual_draw_identity_token,
            ));
            assert_eq!(
                receiver.host_object(id).unwrap().motion.physics.pending_velocity_change,
                pending_before
            );
            assert_eq!(peer.host_object(peer_id).unwrap().motion.physics.pending_velocity_change, Vec3::ZERO);
        }

        assert!(std::sync::Arc::ptr_eq(
            &identity,
            &receiver.host_object(id).unwrap().display.visual_draw_identity_token
        ));
        builder
            .restore_from_snapshot(&valid, &mut receiver)
            .unwrap();
        assert!(!std::sync::Arc::ptr_eq(
            &identity,
            &receiver.host_object(id).unwrap().display.visual_draw_identity_token
        ));
        assert_eq!(
            receiver.host_object(id).unwrap().motion.physics.pending_velocity_change,
            source.host_object(id).unwrap().motion.physics.pending_velocity_change
        );
        assert_eq!(peer.host_object(peer_id).unwrap().motion.physics.pending_velocity_change, Vec3::ZERO);
    }

    #[test]
    fn physics_world_snapshot_continues_collision_bounce_and_motion() {
        fn world() -> (GameLogic, ObjectId) {
            let mut world = GameLogic::new();
            world
                .definitions.templates
                .insert("PhysicsSave".into(), ThingTemplate::new("PhysicsSave"));
            world.add_player(Player::new(0, Team::USA, "USA", true));
            let id = world
                .create_object("PhysicsSave", Team::USA, Vec3::new(3.0, 1.0, 4.0))
                .unwrap();
            (world, id)
        }
        let (mut source, id) = world();
        let (peer, peer_id) = world();
        assert_eq!(id, peer_id);
        {
            let object = source.host_object_mut(id).unwrap();
            object.set_velocity_per_tick(Vec3::new(2.0, -3.0, 1.0));
            object.motion.physics.pending_velocity_change = Vec3::new(9., 6., -3.);
            object.motion.physics.last_velocity_change = Vec3::new(12., 15., 18.);
            object.motion.physics.physics_mass = 4.0;
            object.motion.physics_motion.extra_bounciness = 0.6;
            object.motion.physics_motion.extra_friction = 0.1;
            object.motion.shock.stun_frames = 24;
            object.motion.shock.yaw_rate = 0.3;
            object.motion.shock.allow_bounce = true;
            object.motion.physics_motion.allow_to_fall = true;
            object.motion.physics_motion.was_airborne_last_frame = true;
            object.motion.collision.immune_to_falling_damage = true;
            object.motion.collision.collision_interaction.current_overlap = Some(ObjectId(8));
            object.motion.collision.collision_interaction.previous_overlap = Some(ObjectId(9));
            object.motion.physics.motive_force_expires = 3;
        }
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let wire = generals_save::codec::encode(&snapshot).unwrap();
        let snapshot = super::super::decode_bincode_world_snapshot(&wire).unwrap();
        let mut loaded = GameLogic::new();
        loaded.definitions.templates = source.definitions.templates.clone();
        loaded.add_player(Player::new(0, Team::USA, "USA", true));
        builder
            .restore_from_snapshot(&snapshot, &mut loaded)
            .unwrap();
        let step = |world: &mut GameLogic| {
            world.update_with_dt(1. / 30.);
            let object = world.host_object(id).unwrap();
            (
                object.get_position(),
                object.movement.velocity,
                object.motion.physics.pending_velocity_change,
                object.motion.physics.last_velocity_change,
                object.motion.shock.allow_bounce,
                object.motion.physics_motion.was_airborne_last_frame,
                object.motion.collision.collision_interaction.current_overlap,
                object.motion.collision.collision_interaction.previous_overlap,
                object.motion.physics.motive_force_expires,
            )
        };
        let expected = step(&mut source);
        assert_eq!(expected.0.y, 0., "ground collision clamps to terrain");
        assert!(
            expected.2.y > 0.0,
            "world landing must retain its bounce force"
        );
        assert_eq!(expected, step(&mut loaded));
        assert_eq!(
            peer.host_object(peer_id).unwrap().movement.velocity,
            Vec3::ZERO
        );
    }

    #[test]
    fn nested_shock_and_collision_preserve_flat_wire_bytes() {
        let shock = generals_sim::shock::ShockPhysicsContinuation {
            stun_frames: 24,
            yaw_rate: 0.4,
            pitch_rate: -0.2,
            roll_rate: 0.1,
            allow_bounce: true,
            was_airborne: false,
            grounded_once: true,
            up_z: -0.75,
        };
        assert_eq!(
            generals_save::codec::encode(&shock).unwrap(),
            generals_save::codec::encode(&(
                shock.stun_frames,
                shock.yaw_rate,
                shock.pitch_rate,
                shock.roll_rate,
                shock.allow_bounce,
                shock.was_airborne,
                shock.grounded_once,
                shock.up_z,
            ))
            .unwrap(),
            "nesting the shock continuation preserves the existing save fields"
        );

        let collision = generals_sim::collision_interaction::CollisionInteractionState {
            current_overlap: Some(ObjectId(8)),
            previous_overlap: Some(ObjectId(9)),
            ignore_collisions_with: Some(ObjectId(3)),
            last_collidee: Some(ObjectId(11)),
        };
        assert_eq!(
            generals_save::codec::encode(&collision).unwrap(),
            generals_save::codec::encode(&(
                collision.current_overlap,
                collision.previous_overlap,
                collision.ignore_collisions_with,
                collision.last_collidee,
            ))
            .unwrap(),
            "nesting collision interaction preserves the existing save fields"
        );
    }

    #[test]
    fn snapshot_round_trips_stun_bus_death_radar() {
        let mut source = GameLogic::new();
        source.definitions.templates.insert(
            "GLAVehicleBattleBus".to_string(),
            ThingTemplate::new("GLAVehicleBattleBus"),
        );
        source.definitions.templates.insert(
            "AmericaInfantryRanger".to_string(),
            ThingTemplate::new("AmericaInfantryRanger"),
        );
        source.definitions.templates.insert(
            "AmericaRadarVan".to_string(),
            ThingTemplate::new("AmericaRadarVan"),
        );
        source.add_player(Player::new(0, Team::USA, "USA", true));
        source.add_player(Player::new(1, Team::GLA, "GLA", false));

        let stunned = source
            .create_object("AmericaInfantryRanger", Team::USA, Vec3::new(0.0, 0.0, 0.0))
            .expect("stunned");
        let bus = source
            .create_object("GLAVehicleBattleBus", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
            .expect("bus");
        let dying = source
            .create_object(
                "AmericaInfantryRanger",
                Team::USA,
                Vec3::new(40.0, 0.0, 0.0),
            )
            .expect("dying");
        let dish = source
            .create_object("AmericaRadarVan", Team::USA, Vec3::new(60.0, 0.0, 0.0))
            .expect("dish");

        {
            let object = source.host_object_mut(stunned).expect("stunned");
            object.motion.shock.stun_frames = 24;
            object.motion.shock.yaw_rate = 0.4;
            object.motion.shock.pitch_rate = 0.2;
            object.motion.shock.roll_rate = 0.1;
            object.motion.shock.allow_bounce = true;
            object.motion.shock.was_airborne = true;
            object.motion.shock.grounded_once = false;
            object.refresh_model_condition_bits();
        }
        {
            let object = source.host_object_mut(bus).expect("bus");
            object.armament.upgrades.armor_set_second_life = true;
            let mut body = HostBattleBusBodyData::new();
            body.begin_first_life_undeath(12);
            object.condition.damage.battle_bus_body = Some(body);
            apply_second_life_bits(object);
        }
        {
            let object = source.host_object_mut(dying).expect("dying");
            let mut death = HostSlowDeathData::default();
            death.phase = HostSlowDeathPhase::Sinking;
            death.begin_frame = 5;
            death.sink_at_frame = 10;
            death.destroy_at_frame = 40;
            death.sink_offset = -2.0;
            object.life.slow_death = Some(Box::new(death));
        }
        {
            let object = source.host_object_mut(dish).expect("dish");
            object.extend_radar(90);
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let radar = snapshot.objects[&dish]
            .lifecycle
            .upgrades
            .radar
            .as_ref()
            .unwrap();
        assert_eq!(
            generals_save::codec::encode(&radar.extension).unwrap(),
            generals_save::codec::encode(&(90_u32, false, true)).unwrap(),
            "nesting the RadarUpdate continuation preserves the existing save fields"
        );

        let mut loaded = GameLogic::new();
        loaded.definitions.templates = source.definitions.templates.clone();
        loaded.add_player(Player::new(0, Team::USA, "USA", true));
        loaded.add_player(Player::new(1, Team::GLA, "GLA", false));
        builder
            .restore_from_snapshot(&snapshot, &mut loaded)
            .expect("restore");

        let loaded_stun = loaded.host_object(stunned).expect("stunned");
        assert_eq!(loaded_stun.motion.shock.stun_frames, 24);
        assert!((loaded_stun.motion.shock.yaw_rate - 0.4).abs() < 1e-5);
        assert!((loaded_stun.motion.shock.pitch_rate - 0.2).abs() < 1e-5);
        assert!((loaded_stun.motion.shock.roll_rate - 0.1).abs() < 1e-5);
        assert!(loaded_stun.motion.shock.allow_bounce);
        assert!(loaded_stun.motion.shock.was_airborne);
        assert_ne!(
            loaded_stun.model_condition_bits & (1u128 << stunned_flailing_model_bit()),
            0
        );

        let loaded_bus = loaded.host_object(bus).expect("bus");
        assert!(loaded_bus.armament.upgrades.armor_set_second_life);
        let body = loaded_bus.condition.damage.battle_bus_body.as_ref().expect("body");
        assert!(body.is_second_life);
        assert!(body.is_in_first_death);
        assert_eq!(body.ground_check_frame, 22);
        assert_ne!(
            loaded_bus.model_condition_bits & (1u128 << second_life_model_bit()),
            0
        );

        let loaded_death = loaded.host_object(dying).expect("dying");
        let death = loaded_death.life.slow_death.as_ref().expect("slow death");
        assert_eq!(death.phase, HostSlowDeathPhase::Sinking);
        assert_eq!(death.destroy_at_frame, 40);
        assert!((death.sink_offset + 2.0).abs() < 1e-5);

        let loaded_dish = loaded.host_object(dish).expect("dish");
        assert!(loaded_dish.sensors.vision.radar_extension.is_active());
        assert!(!loaded_dish.sensors.vision.radar_extension.is_complete());
        assert_eq!(loaded_dish.sensors.vision.radar_extension.deadline(), 90);
        assert_ne!(
            loaded_dish.model_condition_bits & (1u128 << radar_extending_model_bit()),
            0
        );
        assert_eq!(
            loaded_dish.model_condition_bits & (1u128 << radar_upgraded_model_bit()),
            0
        );

        let original_dish = source.host_object_mut(dish).unwrap();
        assert!(original_dish.tick_radar_extend(91));
        original_dish.extend_radar(180);
        let repeated = builder.create_world_snapshot(&source).unwrap();
        builder
            .restore_from_snapshot(&repeated, &mut loaded)
            .unwrap();

        let loaded_dish = loaded.host_object_mut(dish).unwrap();
        assert!(loaded_dish.sensors.vision.radar_extension.is_complete());
        assert_eq!(loaded_dish.sensors.vision.radar_extension.deadline(), 180);
        assert_ne!(
            loaded_dish.model_condition_bits & (1u128 << radar_extending_model_bit()),
            0
        );
        assert_ne!(
            loaded_dish.model_condition_bits & (1u128 << radar_upgraded_model_bit()),
            0
        );
        assert!(!loaded_dish.tick_radar_extend(181));
    }
}

#[cfg(test)]
mod death_start_latch_tests;

#[cfg(test)]
mod retained_keepobject_tests;

#[cfg(test)]
mod retained_schema_tests;
