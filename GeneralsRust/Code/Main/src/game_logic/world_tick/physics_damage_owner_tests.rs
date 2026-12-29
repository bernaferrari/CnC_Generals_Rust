//! Receiving Physics Body effects, CPP PhysicsUpdate overlap/landing order.
use super::*;
use crate::game_logic::{KindOf, Object, ObjectId, Player, Team, ThingTemplate};
use glam::Vec3;

fn crush_world() -> (GameLogic, ObjectId, ObjectId) {
    let mut world = GameLogic::new();
    world
        .roster.players
        .insert(1, Player::new(1, Team::GLA, "Victim", false));
    world
        .roster.players
        .insert(2, Player::new(2, Team::USA, "Crusher", true));
    let mut tank_template = ThingTemplate::new("OwnedCrushTank");
    tank_template.add_kind_of(KindOf::Vehicle);
    let tank_id = ObjectId(101);
    let mut tank = Object::new(tank_template, tank_id, Team::USA);
    tank.owner_player_id = Some(2);
    tank.motion.collision.crusher_level = 1;
    tank.set_orientation(0.0);
    tank.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    tank.set_position(Vec3::new(-20.0, 0.0, 0.0));
    world.objects.insert(tank_id, tank);
    let mut infantry = ThingTemplate::new("OwnedCrushInfantry");
    infantry.add_kind_of(KindOf::Infantry);
    infantry.set_health(100.0);
    let victim_id = ObjectId(102);
    let mut victim = Object::new(infantry, victim_id, Team::GLA);
    victim.owner_player_id = Some(1);
    victim.motion.collision.crushable_level = 0;
    victim.motion.collision.has_squish_collide = false;
    victim.condition.damage.last_damage_source = Some(tank_id);
    // Templates always author Geometry; PhysicsUpdate.cpp:1490/1672 aims the
    // crush at majorRadius/2 and is past it within 1.5 offsets.
    let mut geometry = *victim.geometry_info();
    geometry.authored = true;
    geometry.major_radius = 10.0;
    victim.set_geometry_shape(geometry);
    world.objects.insert(victim_id, victim);
    (world, tank_id, victim_id)
}

#[test]
fn resident_crush_zero_then_huge_uses_receiving_player_source_and_frame() {
    let (mut receiving, crusher, victim) = crush_world();
    let (peer, peer_crusher, peer_victim) = crush_world();
    assert_eq!((crusher, victim), (peer_crusher, peer_victim));
    receiving.timing.frame = 31;
    assert!(receiving.apply_overlap_crush_check(crusher, victim, false).unwrap());
    assert_eq!(receiving.host_object(victim).unwrap().active_body_ledger.health.current, 100.0);
    assert!(receiving.host_object(crusher).is_some());
    assert!(
        !receiving.roster.players[&1].get_attacked_by(2),
        "CPP zero-amount crush FX cannot notify a retained previous attacker"
    );
    assert_eq!(receiving.roster.players[&1].attacked_frame, 0);
    receiving.set_fixture_object_position(crusher, Vec3::new(6.0, 0.0, 0.0));
    receiving.timing.frame = 32;
    assert!(receiving.apply_overlap_crush_check(crusher, victim, false).unwrap());
    let actual = receiving.host_object(victim).unwrap();
    assert!(actual.status.destroyed);
    assert_eq!(actual.condition.damage.last_damage_source, Some(crusher));
    assert!(receiving.roster.players[&1].get_attacked_by(2));
    assert_eq!(receiving.roster.players[&1].attacked_frame, 32);
    assert_eq!(
        receiving.objects.registered_len(),
        2,
        "both canonical participants remain resident through the Body/Player operation"
    );
    assert!(!peer.roster.players[&1].get_attacked_by(2));
    assert_eq!(peer.host_object(victim).unwrap().active_body_ledger.health.current, 100.0);
}

#[test]
fn landing_self_source_and_null_rest_kill_never_notify_another_world() {
    let (mut receiving, _, id) = crush_world();
    let (peer, _, peer_id) = crush_world();
    assert_eq!(id, peer_id);
    receiving.timing.frame = 45;
    {
        let (object, fixture_partition_object) =
            receiving.host_object_and_partition_mut(id).unwrap();
        object.set_position_with_partition_owner(
            Vec3::new(0.0, -1.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_object,
        );
        object.motion.physics_motion.was_airborne_last_frame = true;
        object.motion.collision.immune_to_falling_damage = false;
        object.set_velocity_per_tick(Vec3::new(0.0, -4.0, 0.0));
        object.motion.physics.physics_mass = 1.0;
        object.motion.collision.fall_height_damage_factor = 1.0;
    }
    receiving.stamp_airborne_targets_from_locomotor(&[id]);
    assert!(receiving.host_object(id).unwrap().active_body_ledger.health.current < 100.0);
    assert!(receiving.roster.players[&1].get_attacked_by(1));
    assert_eq!(receiving.roster.players[&1].attacked_frame, 45);
    receiving.timing.frame = 46;
    {
        let object = receiving.host_object_mut(id).unwrap();
        object.motion.collision.kill_when_resting_on_ground = true;
        object.movement.velocity = Vec3::ZERO;
    }
    receiving.stamp_airborne_targets_from_locomotor(&[id]);
    assert!(receiving.host_object(id).unwrap().status.destroyed);
    assert_eq!(
        receiving.roster.players[&1].attacked_frame, 46,
        "CPP retains the valid prior SELF source on the next frame and notifies again"
    );
    assert_eq!(
        receiving.host_object(id).unwrap().condition.damage.last_damage_source,
        Some(id)
    );
    assert!(
        receiving.roster.players[&1]
            .attacked_by
            .iter()
            .enumerate()
            .all(|(index, value)| *value == (index == 1)),
        "only the retained SELF attacker may be recorded"
    );
    assert!(!peer.roster.players[&1].get_attacked_by(1));
    assert_eq!(peer.host_object(id).unwrap().active_body_ledger.health.current, 100.0);
}

#[test]
fn full_shipping_motion_landing_supplies_receiving_player_and_frame() {
    let (mut receiving, crusher, victim) = crush_world();
    let (peer, _, peer_victim) = crush_world();
    assert_eq!(victim, peer_victim);
    receiving.set_fixture_object_position(crusher, Vec3::new(1000.0, 0.0, 1000.0));
    receiving
        .host_object_mut(crusher)
        .unwrap()
        .movement
        .velocity = Vec3::ZERO;
    receiving.timing.frame = 61;
    {
        let (object, fixture_partition_object) =
            receiving.host_object_and_partition_mut(victim).unwrap();
        object.set_position_with_partition_owner(
            Vec3::new(0.0, 1.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_object,
        );
        object.set_velocity_per_tick(Vec3::new(0.0, -4.0, 0.0));
        object.motion.physics_motion.was_airborne_last_frame = true;
        object.motion.collision.immune_to_falling_damage = false;
        object.motion.physics.physics_mass = 1.0;
        object.motion.collision.fall_height_damage_factor = 1.0;
        object.motion.physics_motion.stick_to_ground = false;
        object.motion.physics_motion.allow_to_fall = true;
    }
    receiving.tick_physics_collisions_all();
    let actual = receiving.host_object(victim).unwrap();
    assert!(actual.active_body_ledger.health.current < 100.0);
    assert_eq!(actual.condition.damage.last_damage_source, Some(victim));
    assert!(receiving.roster.players[&1].get_attacked_by(1));
    assert_eq!(receiving.roster.players[&1].attacked_frame, 61);
    assert!(!peer.roster.players[&1].get_attacked_by(1));
    assert_eq!(peer.host_object(victim).unwrap().active_body_ledger.health.current, 100.0);
}
/// PhysicsUpdate.cpp:609-610, 626-627, 746-747, 804-843: a HELD
/// object can still receive its ground collision after an external move, but
/// activeVelZ remains zero because Euler integration was skipped.
#[test]
fn held_airborne_to_ground_dispatches_collision_without_false_fall_damage() {
    let (mut receiving, crusher, victim) = crush_world();
    let (peer, _, peer_victim) = crush_world();
    assert_eq!(victim, peer_victim);
    receiving.set_fixture_object_position(crusher, Vec3::new(1000.0, 0.0, 1000.0));
    receiving.host_object_mut(crusher).unwrap().movement.velocity = Vec3::ZERO;
    receiving.set_fixture_object_position(victim, Vec3::new(0.0, 10.0, 0.0));
    {
        let object = receiving.host_object_mut(victim).unwrap();
        object.status.disabled.held = true;
        object.motion.physics_motion.was_airborne_last_frame = true;
        object.motion.collision.immune_to_falling_damage = false;
        object.set_velocity_per_tick(Vec3::new(0.0, -10.0, 0.0));
        object.motion.physics.physics_mass = 1.0;
        object.motion.collision.min_fall_speed_for_damage = 0.0;
        object.motion.collision.fall_height_damage_factor = 1.0;
        // A prior object-collide identity, as written by the object-object
        // path (PhysicsUpdate.cpp:1302). No object in this fixture carries
        // id 999, so only retention can reproduce it after the landing.
        object.motion.collision.collision_interaction.last_collidee = Some(ObjectId(999));
    }
    // A carrier moves the held object onto the surface between Physics updates.
    receiving.set_fixture_object_position(victim, Vec3::ZERO);
    receiving.update_with_dt(1.0 / 30.0);
    let actual = receiving.host_object(victim).unwrap();
    assert_eq!(actual.active_body_ledger.health.current, 100.0);
    assert!(!actual.status.destroyed);
    assert_eq!(actual.velocity_per_tick().y, -10.0, "HELD skips Euler integration");
    assert_eq!(actual.motion.collision.landing_bounce.events, 1, "the landing edge still runs");
    // C++ PhysicsUpdate.cpp:1156-1165 — the other == NULL ground path forwards
    // to the container and returns early, before the only m_lastCollidee write
    // (PhysicsUpdate.cpp:1302, object-object path). The ground onCollide(NULL)
    // dispatch therefore never clears or rewrites the prior collidee, which the
    // slow-death shrubbery checks (SlowDeathBehavior.cpp:408,
    // JetSlowDeathBehavior.cpp:255, HelicopterSlowDeathUpdate.cpp:405) still
    // observe after contact. bounce_land_events above proves the landing edge —
    // and with it the ContactStep::GroundCollide dispatch — ran this frame.
    assert_eq!(
        actual.motion.collision.collision_interaction.last_collidee,
        Some(ObjectId(999)),
        "ground onCollide(NULL) returns before the m_lastCollidee write in C++"
    );
    assert!(!actual.motion.physics_motion.was_airborne_last_frame);
    assert_eq!(peer.host_object(peer_victim).unwrap().active_body_ledger.health.current, 100.0);
    assert_eq!(peer.host_object(peer_victim).unwrap().motion.collision.landing_bounce.events, 0);

    // The same downward speed remains damaging when the object is not HELD.
    let (mut falling, other_crusher, other_victim) = crush_world();
    falling.set_fixture_object_position(other_crusher, Vec3::new(1000.0, 0.0, 1000.0));
    falling.host_object_mut(other_crusher).unwrap().movement.velocity = Vec3::ZERO;
    falling.set_fixture_object_position(other_victim, Vec3::new(0.0, 1.0, 0.0));
    {
        let object = falling.host_object_mut(other_victim).unwrap();
        object.motion.physics_motion.was_airborne_last_frame = true;
        object.motion.collision.immune_to_falling_damage = false;
        object.set_velocity_per_tick(Vec3::new(0.0, -10.0, 0.0));
        object.motion.physics.physics_mass = 1.0;
        object.motion.collision.min_fall_speed_for_damage = 0.0;
        object.motion.collision.fall_height_damage_factor = 1.0;
        object.motion.physics_motion.allow_to_fall = true;
    }
    falling.update_with_dt(1.0 / 30.0);
    assert!(falling.host_object(other_victim).unwrap().active_body_ledger.health.current < 100.0);
}

#[test]
fn full_shipping_stun_fall_and_inverted_death_keep_self_then_null_source_order() {
    let (mut receiving, _, victim) = crush_world();
    let (peer, _, peer_victim) = crush_world();
    assert_eq!(victim, peer_victim);
    receiving.timing.frame = 71;
    {
        let (object, fixture_partition_object) =
            receiving.host_object_and_partition_mut(victim).unwrap();
        object.set_position_with_partition_owner(
            Vec3::new(0.0, 1.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_object,
        );
        object.set_velocity_per_tick(Vec3::new(0.0, -4.0, 0.0));
        object.motion.shock.stun_frames = 20;
        object.motion.shock.was_airborne = true;
        object.motion.shock.allow_bounce = false;
        object.motion.collision.immune_to_falling_damage = false;
        object.motion.physics.physics_mass = 1.0;
        object.motion.collision.fall_height_damage_factor = 1.0;
    }
    receiving.tick_shock_stun_all();
    assert!(receiving.host_object(victim).unwrap().active_body_ledger.health.current < 100.0);
    assert!(receiving.roster.players[&1].get_attacked_by(1));
    assert_eq!(receiving.roster.players[&1].attacked_frame, 71);
    receiving.timing.frame = 72;
    {
        let object = receiving.host_object_mut(victim).unwrap();
        object.set_transform_matrix(glam::Mat4::from_scale_rotation_translation(
            Vec3::ONE,
            glam::Quat::from_rotation_z(std::f32::consts::PI),
            Vec3::new(0.0, 1.0, 0.0),
        ));
        object.set_velocity_per_tick(Vec3::new(0.0, -4.0, 0.0));
        object.motion.shock.stun_frames = 20;
        object.motion.shock.allow_bounce = true;
        object.motion.shock.grounded_once = false;
    }
    receiving.tick_shock_stun_all();
    assert!(receiving.host_object(victim).unwrap().status.destroyed);
    assert_eq!(
        receiving.roster.players[&1].attacked_frame, 72,
        "CPP retains the valid prior SELF source for next-frame null-source destruction"
    );
    assert_eq!(
        receiving.host_object(victim).unwrap().condition.damage.last_damage_source,
        Some(victim)
    );
    assert!(
        receiving.roster.players[&1]
            .attacked_by
            .iter()
            .enumerate()
            .all(|(index, value)| *value == (index == 1)),
        "only the retained SELF attacker may be recorded"
    );
    assert!(!peer.roster.players[&1].get_attacked_by(1));
    assert_eq!(peer.host_object(victim).unwrap().active_body_ledger.health.current, 100.0);
}

#[test]
fn nonlethal_physics_self_hit_prefers_actual_infantry_over_prior_vehicle() {
    let (mut receiving, crusher, victim) = crush_world();
    let (peer, _, _) = crush_world();
    receiving.timing.frame = 90;
    {
        let object = receiving.host_object_mut(victim).unwrap();
        object.active_body_ledger.last_damage_timestamp = Some(90);
        object.condition.damage.last_damage_source = Some(crusher);
        object.set_position(Vec3::new(0.0, -1.0, 0.0));
        object.motion.physics_motion.was_airborne_last_frame = true;
        object.motion.collision.immune_to_falling_damage = false;
        object.set_velocity_per_tick(Vec3::new(0.0, -4.0, 0.0));
        object.motion.physics.physics_mass = 1.0;
        object.motion.collision.fall_height_damage_factor = 1.0;
    }
    receiving.stamp_airborne_targets_from_locomotor(&[victim]);
    let actual = receiving.host_object(victim).unwrap();
    assert!(actual.active_body_ledger.health.current > 0.0 && actual.active_body_ledger.health.current < 100.0);
    assert_eq!(
        actual.condition.damage.last_damage_source,
        Some(victim),
        "CPP prefers a real incoming infantry even when the hit is nonlethal"
    );
    assert!(receiving.roster.players[&1].get_attacked_by(1));
    assert!(!receiving.roster.players[&1].get_attacked_by(2));
    assert_eq!(receiving.roster.players[&1].attacked_frame, 90);
    assert_eq!(
        peer.host_object(victim).unwrap().condition.damage.last_damage_source,
        Some(crusher)
    );
    assert_eq!(peer.host_object(victim).unwrap().active_body_ledger.health.current, 100.0);
    assert_eq!(peer.roster.players[&1].attacked_frame, 0);
}
