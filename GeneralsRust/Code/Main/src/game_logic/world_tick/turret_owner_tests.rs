//! Actual Main turret routing, isolated by ordinary session/object ownership.
use super::*;

/// C++ loads the same Object/Weapon INI into every world before NewGame or a
/// save load; the Turret comes from the AIUpdate module's authored block
/// (AIUpdate.cpp TurretAIData) and the gun from the default WeaponSet.
fn admit_turret_content(world: &mut GameLogic) {
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};
    admit_fixture_content(
        world,
        &[
            FixtureObject::new("AmericaVehicleHumvee")
                .kind_of("VEHICLE")
                .health(100.0)
                .armed("FixtureHumveeGun")
                .module(
                    "Behavior = AIUpdateInterface ModuleTag_AI\n  Turret\n    TurretTurnRate = 180\n    ControlledWeaponSlots = PRIMARY\n  End\nEnd",
                ),
            FixtureObject::new("OwnedTurretVictim").kind_of("VEHICLE").health(100.0),
        ],
        &[FixtureWeapon::new("FixtureHumveeGun").range(1000.0).damage(1.0)],
    );
}

fn receiving_world() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    admit_turret_content(&mut world);
    let owner = world
        .create_object("AmericaVehicleHumvee", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let object = world.host_object(owner).unwrap();
    assert!(
        object.turrets.turret_ai.turret_enabled,
        "actual Humvee turret definition is installed at birth"
    );
    assert!(
        object.turrets.turret_ai.turret_turn_rate_rad > 0.07,
        "authored turn rate admits one sweep step"
    );
    assert!(
        object.armament.weapon.is_some(),
        "template authors the actual primary weapon"
    );
    (world, owner)
}

#[test]
fn turret_containment_pose_updates_only_receiving_world_path_cells() {
    use crate::game_logic::pathfinding::{GridPos, PathfindingSystem};
    use glam::Vec3;

    let setup = || {
        let (mut world, carrier) = receiving_world();
        world.pathfinding_system = PathfindingSystem::new(400.0, 400.0);
        world.pathfinding_system.map_ready = true;
        let passenger = world
            .create_object("AmericaVehicleHumvee", Team::USA, Vec3::new(30.0, 0.0, 100.0))
            .unwrap();
        {
            let rider = world.host_object_mut(passenger).unwrap();
            rider.motion.locomotor.cur_locomotor_name = Some("ground".into());
            rider.motion.locomotor.locomotor_surfaces = generals_sim::pathfinding::SURFACE_GROUND;
        }
        assert!(world.set_registered_object_position(carrier, Vec3::new(100.0, 0.0, 100.0)));
        assert!(world.set_registered_object_position(passenger, Vec3::new(40.0, 0.0, 100.0)));
        world.host_object_mut(carrier).unwrap().transit.occupants.push(passenger);
        world.host_object_mut(carrier).unwrap().turrets.turret_ai.turret_angle_deg = 30.0;
        (world, carrier, passenger)
    };
    let (mut world, carrier, passenger) = setup();
    let (mut peer, peer_carrier, peer_passenger) = setup();
    assert_eq!((carrier, passenger), (peer_carrier, peer_passenger));
    world.apply_turret_rotate_fx(carrier, 0.0, &mut Default::default());
    assert_eq!(world.pathfinding_ground_position(GridPos::new(4, 10)), None);
    assert_eq!(world.pathfinding_ground_position(GridPos::new(10, 10)), Some(passenger));
    assert_eq!(peer.pathfinding_ground_position(GridPos::new(4, 10)), Some(passenger));
    assert_eq!(peer.pathfinding_ground_position(GridPos::new(10, 10)), None);
    peer.apply_turret_rotate_fx(peer_carrier, 0.0, &mut Default::default());
    assert_eq!(peer.pathfinding_ground_position(GridPos::new(10, 10)), Some(passenger));
}

fn admit_sweep(world: &mut GameLogic, owner: ObjectId, frame: u32, sweep: f32) {
    world.timing.frame = frame;
    world.set_turret_target_position(owner, Some(glam::Vec3::new(20.0, 0.0, 0.0)));
    world.set_turret_fire_angle_sweep(owner, 0, sweep);
    world.notify_turret_fired(owner);
}

#[test]
fn receiving_turret_sweep_and_target_do_not_observe_same_id_peer() {
    let (mut world, owner) = receiving_world();
    admit_sweep(&mut world, owner, 10, 0.035);
    let (mut peer, peer_owner) = receiving_world();
    assert_eq!(owner, peer_owner);
    admit_sweep(&mut peer, peer_owner, 100, 0.07);
    peer.set_turret_target_position(peer_owner, Some(glam::Vec3::new(0.0, 0.0, 20.0)));
    let _ = peer.tick_turret_aim(peer_owner, 1.0);
    let _ = world.tick_turret_aim(owner, 1.0);
    let actual = world.host_object(owner).unwrap();
    assert!((actual.turrets.turret_ai.turret_angle_deg.to_radians() - 0.035).abs() < 0.0001);
    assert_eq!(actual.turrets.turret_runtime.enable_sweep_until, 13);
    assert!(!actual.turrets.turret_runtime.positive_sweep);
    assert_eq!(
        actual.turrets.turret_runtime.target_pos,
        Some(glam::Vec3::new(20.0, 0.0, 0.0))
    );
    let clone = actual.clone();
    peer.set_turret_target_position(peer_owner, None);
    drop(peer);
    assert_eq!(clone.turrets.turret_runtime.enable_sweep_until, 13);
    world.timing.frame = 11;
    let _ = world.tick_turret_aim(owner, 1.0);
    assert!(world.host_object(owner).unwrap().turrets.turret_ai.turret_angle_deg < 0.0);
    world
        .host_object_mut(owner)
        .unwrap()
        .set_turret_target_object(None, false);
    assert_eq!(
        world.host_object(owner).unwrap().turret_target_kind(),
        HostTurretTargetKind::None
    );
    assert!(
        world
            .host_object(owner)
            .unwrap()
            .turrets.turret_runtime
            .target_pos
            .is_none()
    );
}

#[test]
fn idle_scan_random_draws_belong_to_each_receiving_world() {
    let (mut world, owner) = receiving_world();
    let (mut peer, peer_owner) = receiving_world();
    assert_eq!(owner, peer_owner);

    const SEED: u32 = 0x51A7_CAFE;
    for logic in [&mut world, &mut peer] {
        logic.timing.logic_random.seed_random(SEED);
        logic.set_turret_idle_scan_params(owner, 0.2, 0.8, 0, 0);
    }

    // Idle entry consumes the interval draw, then its due transition enters
    // IdleScan on the following update. Interleave the same-ID peer between
    // those callbacks to detect process-global RNG contamination.
    assert_eq!(
        world.tick_turret_state_machine(owner, 0.0, 10),
        AttackAimResult::Continue
    );
    assert_eq!(
        peer.tick_turret_state_machine(peer_owner, 0.0, 10),
        AttackAimResult::Continue
    );
    assert_eq!(
        world.tick_turret_state_machine(owner, 0.0, 10),
        AttackAimResult::Continue
    );
    assert_eq!(
        peer.tick_turret_state_machine(peer_owner, 0.0, 10),
        AttackAimResult::Continue
    );

    let world_extra = &world.host_object(owner).unwrap().turrets.turret_runtime;
    let peer_extra = &peer.host_object(peer_owner).unwrap().turrets.turret_runtime;
    assert!(world_extra.idle_scan_entered && peer_extra.idle_scan_entered);
    assert_eq!(
        world_extra.idle_scan_desired_rad,
        peer_extra.idle_scan_desired_rad
    );

    let expected = game_engine::common::random_value::SessionRandom::default();
    expected.seed_random(SEED);
    assert_eq!(expected.next_int(0, 0), 0);
    let mut expected_angle = 0.2 + expected.next_real(0.0, 0.6);
    if expected.next_int(0, 1) == 0 {
        expected_angle = -expected_angle;
    }
    assert!((world_extra.idle_scan_desired_rad - expected_angle).abs() < 1e-6);
    assert_eq!(world.timing.logic_random.seed_words(), expected.seed_words());
    assert_eq!(peer.timing.logic_random.seed_words(), expected.seed_words());
}

#[test]
fn idle_scan_keeps_disabled_and_zero_angle_rng_draws_suppressed() {
    let (mut world, owner) = receiving_world();
    world.timing.logic_random.seed_random(0x1D1E_5CA1);
    world.set_turret_idle_scan_params(owner, 0.0, 0.0, 0, 0);
    let before = world.timing.logic_random.seed_words();

    // Disabled TurretAI returns before the idle state machine.
    world.host_object_mut(owner).unwrap().turrets.turret_ai.turret_enabled = false;
    assert_eq!(
        world.tick_turret_state_machine(owner, 0.0, 10),
        AttackAimResult::Failure
    );
    assert_eq!(world.timing.logic_random.seed_words(), before);

    // The classic zero-angle IdleScan entry transitions directly to HOLD
    // without drawing either the random offset or the random sign.
    {
        let unit = world.host_object_mut(owner).unwrap();
        unit.turrets.turret_ai.turret_enabled = true;
        unit.turrets.turret_ai.turret_substate = crate::game_logic::object::TurretSubState::IdleScan;
        unit.turrets.turret_runtime.idle_scan_entered = false;
    }
    assert_eq!(
        world.tick_turret_state_machine(owner, 0.0, 10),
        AttackAimResult::Continue
    );
    assert_eq!(world.timing.logic_random.seed_words(), before);
}

#[test]
fn normal_encoded_save_continues_existing_sweep_before_another_shot() {
    let (mut original, owner) = receiving_world();
    admit_sweep(&mut original, owner, 10, 0.035);
    let _ = original.tick_turret_aim(owner, 1.0);
    assert!(
        !original
            .host_object(owner)
            .unwrap()
            .turrets.turret_runtime
            .positive_sweep
    );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&original).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut loaded = GameLogic::new();
    admit_turret_content(&mut loaded);
    builder
        .restore_from_snapshot(&decoded, &mut loaded)
        .unwrap();
    assert_eq!(
        loaded
            .host_object(owner)
            .unwrap()
            .turrets.turret_runtime
            .enable_sweep_until,
        13
    );
    assert!(
        !loaded
            .host_object(owner)
            .unwrap()
            .turrets.turret_runtime
            .positive_sweep
    );
    for frame in [11, 12, 13, 14] {
        original.timing.frame = frame;
        loaded.timing.frame = frame;
        let expected = original.tick_turret_aim(owner, 1.0);
        let actual = loaded.tick_turret_aim(owner, 1.0);
        assert_eq!(actual, expected, "frame {frame}");
        let original_owner = original.host_object(owner).unwrap();
        let loaded_owner = loaded.host_object(owner).unwrap();
        assert!(
            (original_owner.turrets.turret_ai.turret_angle_deg - loaded_owner.turrets.turret_ai.turret_angle_deg).abs() < 0.0001,
            "frame {frame}"
        );
        assert_eq!(
            original_owner.turrets.turret_runtime.positive_sweep,
            loaded_owner.turrets.turret_runtime.positive_sweep
        );
        assert_eq!(
            loaded_owner.turrets.turret_runtime.target_pos,
            original_owner.turrets.turret_runtime.target_pos
        );
        if frame == 11 {
            assert!(
                loaded_owner.turrets.turret_ai.turret_angle_deg < 0.0,
                "saved negative sweep applies without notifyFired"
            );
        }
        if frame >= 13 {
            assert!(
                loaded_owner.turrets.turret_ai.turret_angle_deg.abs() < 0.0001,
                "original three-frame sweep expiry"
            );
        }
    }
}

#[test]
fn receiving_object_target_captures_team_immediately_and_load_resolves_actual_victim() {
    let (mut world, owner) = receiving_world();
    let victim = world
        .create_object(
            "OwnedTurretVictim",
            Team::China,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .unwrap();
    world.set_turret_target_object(owner, Some(victim), false);
    assert_eq!(
        world.host_object(owner).unwrap().turrets.turret_runtime.victim_team,
        Some(Team::China)
    );
    assert_eq!(
        world.host_object(owner).unwrap().turret_target_kind(),
        HostTurretTargetKind::Object
    );
    world.set_turret_target_object(owner, Some(owner), true);
    assert_eq!(
        world.host_object(owner).unwrap().turrets.turret_runtime.victim_team,
        Some(Team::USA)
    );
    world.set_turret_target_object(owner, Some(victim), false);
    // Original loadPostProcess rereads current loaded team; it does not save
    // the pre-change surrogate alongside a target ID.
    world.host_object_mut(victim).unwrap().team = Team::GLA;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let snapshot = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut loaded = GameLogic::new();
    admit_turret_content(&mut loaded);
    builder
        .restore_from_snapshot(&snapshot, &mut loaded)
        .unwrap();
    let actual_team = loaded.host_object(victim).unwrap().team;
    assert_eq!(actual_team, Team::GLA);
    assert_eq!(
        loaded
            .host_object(owner)
            .unwrap()
            .turrets.turret_runtime
            .victim_team,
        Some(actual_team)
    );
    assert_eq!(
        loaded.host_object(owner).unwrap().turrets.turret_ai.turret_target_id,
        Some(victim)
    );
}

#[test]
fn turret_launch_pose_faces_the_target_on_either_side_of_a_rotated_chassis() {
    use glam::{Mat4, Vec3};
    for side in [-1.0, 1.0] {
        let (mut world, owner) = receiving_world();
        let body = Mat4::from_rotation_y(0.63);
        assert!(world.set_registered_object_transform(owner, body));
        let direction = body.transform_vector3(Vec3::Z * side);
        world.set_turret_target_position(owner, Some(direction * 100.0));
        for frame in 1..=20 {
            world.timing.frame = frame;
            let _ = world.tick_turret_aim(owner, 1.0);
        }
        let unit = world.host_object(owner).unwrap();
        let pose = unit.projectile_launch_transform(0, 0, None).unwrap();
        let forward = pose.x_axis.truncate();
        assert!(forward.dot(direction) > 0.999, "{forward:?} versus {direction:?}");
    }
}
