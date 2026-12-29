use super::*;

#[test]
fn missile_ai_ignition_fx_plays_on_delay_zero_and_after_delay() {
    let _combat_serial = combat_test_guard();
    use crate::game_logic::weapon_bootstrap::{
        HostMissileFlight, HostMissilePhase, HostProjectileFlight,
    };

    let mut delay0 = Projectile::new(
        ObjectId(100_001),
        Vec3::ZERO,
        Vec3::new(100.0, 0.0, 0.0),
        10.0,
        DamageType::Explosive,
        ObjectId(1),
        None,
    );
    delay0.speed = 100.0;
    delay0.flight = Some(HostProjectileFlight::Missile(HostMissileFlight {
        ignition_delay_frames: 0,
        ignition_fx: "FX_MissileIgnition".into(),
        ..HostMissileFlight::default()
    }));
    delay0.bind_authored_flight(Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), 100.0, |_, _| None);
    assert!(
        !delay0.is_warhead_armed(),
            "C++ delay 0 still starts LAUNCH so IgnitionFX can play"
    );
    assert_eq!(
        delay0.flight_runtime.missile_phase,
        HostMissilePhase::Launch
    );
    let _ = delay0.update(1.0 / 30.0, true);
    assert!(delay0.is_warhead_armed());
    assert_eq!(
        delay0.flight_runtime.missile_phase,
        HostMissilePhase::Attack
    );

    let mut delayed = Projectile::new(
        ObjectId(100_002),
        Vec3::ZERO,
        Vec3::new(100.0, 0.0, 0.0),
        10.0,
        DamageType::Explosive,
        ObjectId(1),
        None,
    );
    delayed.speed = 100.0;
    delayed.flight = Some(HostProjectileFlight::Missile(HostMissileFlight {
        ignition_delay_frames: 2,
        ignition_fx: "FX_MissileIgnition".into(),
        ..HostMissileFlight::default()
    }));
    delayed.bind_authored_flight(Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), 100.0, |_, _| None);
    assert!(!delayed.is_warhead_armed());
    let _ = delayed.update(1.0 / 30.0, true);
    assert!(
        !delayed.is_warhead_armed(),
            "frame 1 must stay in LAUNCH when IgnitionDelay is 2"
    );
    let _ = delayed.update(1.0 / 30.0, true);
    assert!(delayed.is_warhead_armed());
    assert_eq!(
        delayed.flight_runtime.missile_phase,
        HostMissilePhase::Attack
    );
}

#[test]
fn missile_ignition_precedes_target_loss_and_fuel_expiration() {
    use crate::game_logic::weapon_bootstrap::{
        HostMissileFlight, HostProjectileFlight, HostProjectileLifecycle,
    };

    let make_missile = |target, detonate_on_no_fuel| {
        let mut missile = Projectile::new(
            ObjectId(100_004), Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0),
            10.0, DamageType::Explosive, ObjectId(1), target,
        );
        missile.speed = 30.0;
        missile.velocity = Vec3::X * 30.0;
        missile.is_homing = target.is_some();
        missile.flight = Some(HostProjectileFlight::Missile(HostMissileFlight::default()));
        missile.set_projectile_lifecycle(Some(HostProjectileLifecycle::Missile {
            try_to_follow_target: true,
            fuel_lifetime_frames: 1,
            detonate_on_no_fuel,
            detonate_calls_kill: false,
            kill_self_delay_frames: 3,
        }));
        missile.bind_authored_flight(Vec3::ZERO, missile.target_position, 30.0, |_, _| None);
        missile
    };

    let mut lost = make_missile(Some(ObjectId(2)), false);
    assert_eq!(lost.update(1.0 / 30.0, false), ProjectileStep::Alive);
    assert!(lost.is_warhead_armed());
    assert_eq!(lost.update(1.0 / 30.0, false), ProjectileStep::Hold);

    let mut fuel = make_missile(None, true);
    assert_eq!(fuel.update(1.0 / 30.0, true), ProjectileStep::Alive);
    let pose = glam::Mat4::from_translation(fuel.position);
    assert_eq!(fuel.update(1.0 / 30.0, true), ProjectileStep::Detonate {
        retain_actor: true, pre_physics_pose: Some(pose),
    });

    let mut terminal = make_missile(None, false);
    assert_eq!(terminal.update(1.0 / 30.0, true), ProjectileStep::Alive);
    terminal.flight_runtime.missile_phase =
        crate::game_logic::weapon_bootstrap::HostMissilePhase::Kill;
    assert_eq!(terminal.update(1.0 / 30.0, true), ProjectileStep::Hold);
}

#[test]
fn countermeasure_dispatch_respects_following_goal_and_tracks_real_flare_loss() {
    use generals_sim::combat::countermeasures::{
        CountermeasuresRegistry, report_missile_for_countermeasures,
        MISSILE_DECOY_DELAY_FRAMES,
    };
    use crate::game_logic::weapon_bootstrap::{
        HostMissileFlight, HostProjectileFlight, HostProjectileLifecycle,
    };
    let aircraft = ObjectId(3);
    let flare = ObjectId(4);
    let shot_id = ObjectId(100_006);
    let report_frame = 10;
    for follows in [false, true] {
        let mut objects = crate::game_logic::HostObjectStore::new();
        let mut victim = make_obj("Aircraft", aircraft, Team::USA,
            Vec3::new(1000.0, 10.0, 0.0), &[KindOf::Aircraft], 0.0);
        victim.armament.upgrades.applied_upgrades.insert("Upgrade_AmericaCountermeasures".into());
        objects.insert(aircraft, victim);
        let mut decoy = make_obj("CountermeasureFlare", flare, Team::USA,
            Vec3::new(1000.0, 10.0, 5.0), &[], 0.0);
        decoy.effects.payload.countermeasure_flare = true;
        decoy.work.producer_id = Some(aircraft);
        objects.insert(flare, decoy);
        let mut registry = CountermeasuresRegistry::new();
        registry.record_flare_id(aircraft, flare);
        let mut combat = CombatSystem::new();
        let weapon = Weapon::default();
        combat.projectiles.admit(Projectile::fired(
            shot_id,
            Vec3::new(0.0, 10.0, 0.0),
            Vec3::new(1000.0, 10.0, 0.0),
            weapon.damage,
            weapon.splash_radius,
            ObjectId(1),
            Some(aircraft),
            30.0,
            follows,
        ));
        let missile = combat.projectile_mut(shot_id).unwrap();
        missile.is_small_missile = true;
        missile.flight = Some(HostProjectileFlight::Missile(HostMissileFlight::default()));
        missile.set_projectile_lifecycle(Some(HostProjectileLifecycle::Missile {
            try_to_follow_target: follows, fuel_lifetime_frames: 0,
            detonate_on_no_fuel: false, detonate_calls_kill: false, kill_self_delay_frames: 3,
        }));
        missile.bind_authored_flight(missile.position, missile.target_position, 30.0, |_, _| None);
        // Production reporting now happens synchronously when the projectile
        // materializes. This update-only fixture models the already-launched
        // missile state that follows an admitted report.
        let random = game_engine::common::random_value::SessionRandom::default();
        random.script_raw([0]);
        assert!(report_missile_for_countermeasures(
            &mut registry, aircraft, shot_id, report_frame, true,
            &random,
        ));
        missile.frames_till_decoyed = report_frame + MISSILE_DECOY_DELAY_FRAMES;
        missile.cm_reported = true;
        let mut health = crate::game_logic::HostHealthEvents::default();
        let mut ownership = crate::game_logic::host_owner_log::OwnershipEvents::default();
        combat.update_projectiles_with_countermeasures(1.0 / 30.0, &mut objects,
            Some(&mut registry), report_frame, &mut health, &mut ownership);
        combat.update_projectiles_with_countermeasures(1.0 / 30.0, &mut objects,
            Some(&mut registry), report_frame + MISSILE_DECOY_DELAY_FRAMES, &mut health, &mut ownership);
        let missile = combat.projectile_mut(shot_id).unwrap();
        assert!(missile.no_damage);
        assert_eq!(missile.target_id, Some(if follows { flare } else { aircraft }));
        objects.remove(&flare);
        combat.update_projectiles_with_countermeasures(1.0 / 30.0, &mut objects,
            Some(&mut registry), report_frame + MISSILE_DECOY_DELAY_FRAMES + 1, &mut health, &mut ownership);
        assert_eq!(combat.projectile_mut(shot_id).unwrap().missile_kill_self_started_frame.is_some(), follows);
    }
}

#[test]
fn missile_below_world_is_removed_before_ignition() {
    use crate::game_logic::weapon_bootstrap::{HostMissileFlight, HostProjectileFlight};
    let mut missile = Projectile::new(
        ObjectId(100_005), Vec3::new(0.0, -1.0, 0.0),
        Vec3::new(100.0, 0.0, 0.0), 10.0, DamageType::Explosive,
        ObjectId(1), None,
    );
    missile.flight = Some(HostProjectileFlight::Missile(HostMissileFlight::default()));
    missile.bind_authored_flight(missile.position, missile.target_position, 30.0, |_, _| None);
    assert_eq!(missile.update(1.0 / 30.0, true), ProjectileStep::Remove);
    assert!(!missile.is_warhead_armed());
}

#[test]
fn missile_ignition_and_lock_use_separate_update_states() {
    use crate::game_logic::weapon_bootstrap::{
        HostMissileFlight, HostMissilePhase, HostProjectileFlight,
    };
    let mut missile = Projectile::new(
        ObjectId(100_003), Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0),
        10.0, DamageType::Explosive, ObjectId(1), None,
    );
    missile.speed = 30.0;
    missile.velocity = Vec3::X * 30.0;
    missile.flight = Some(HostProjectileFlight::Missile(HostMissileFlight::default()));
    missile.bind_authored_flight(Vec3::ZERO, missile.target_position, 30.0, |_, _| None);

    missile.update(1.0 / 30.0, true);
    assert_eq!(missile.flight_runtime.missile_phase, HostMissilePhase::Attack);
    missile.update(1.0 / 30.0, true);
    assert_eq!(missile.flight_runtime.missile_phase, HostMissilePhase::Kill);
    assert_eq!(missile.position, Vec3::new(2.0, 0.0, 0.0));
}
