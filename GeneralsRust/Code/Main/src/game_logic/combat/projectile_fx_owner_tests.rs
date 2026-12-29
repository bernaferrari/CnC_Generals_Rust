//! Actual receiving projectile callback and authored ViewShake boundary.
use super::*;
use crate::game_logic::weapon_bootstrap::{
    HostDumbProjectileFlight, HostMissileFlight, HostProjectileFlight,
};
use generals_sim::object::ObjectShroudStatus;

fn world() -> GameLogic {
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::Neutral, "Neutral", false));
    world.add_player(Player::new(1, Team::USA, "Local", true));
    world
}
fn missile(id: ObjectId, delay: u32) -> Projectile {
    let mut p = Projectile::new(
        id,
        Vec3::new(10., 4., 12.),
        Vec3::new(10000., 4., 12.),
        1.,
        DamageType::Unresistable,
        ObjectId(800),
        None,
    );
    p.speed = 30.;
    p.velocity = Vec3::new(30., 0., 0.);
    p.source_owner_player_id = Some(1);
    p.flight = Some(HostProjectileFlight::Missile(HostMissileFlight {
        ignition_delay_frames: delay,
        ignition_fx: "FX_ReceivingProjectile".into(),
        ..Default::default()
    }));
    // Production binds the authored flight after selecting its module. This
    // enters C++ LAUNCH; Projectile::new's unbound runtime is already armed.
    p.bind_authored_flight(p.position, p.target_position, p.speed, |_, _| None);
    p
}
#[cfg(feature = "game_client")]
fn admit_shake(world: &mut GameLogic) {
    assert_eq!(
        world.admit_fx_source(
            "FXList FX_ReceivingProjectile\n  ViewShake\n    Type = NORMAL\n  End\nEnd\n",
        ).unwrap(),
        1,
    );
}
fn reveal_object(world: &GameLogic, id: ObjectId) {
    world
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .set_host_object_shroud_status(1, id.0, ObjectShroudStatus::Clear);
}

#[test]
#[cfg(feature = "game_client")]
fn native_ignition_is_delayed_once_and_uses_receiving_view_after_restore() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_ignition_is_delayed_once_and_uses_receiving_view_after_restore",
        || {
            let id = ObjectId(9001);
            let mut owner = world();
            let mut peer = world();
            admit_shake(&mut owner);
            admit_shake(&mut peer);
            let rules = owner.view.session_view.camera.shake_policy.current();
            assert!(rules.max_shake_range > 0. && rules.shake_normal_intensity > 0.);
            owner.view.session_view.target = Vec3::new(10., 0., 12.);
            peer.view.session_view.target = Vec3::new(10. + rules.max_shake_range * 2., 0., 12.);
            reveal_object(&owner, id);
            reveal_object(&peer, id);
            owner.weapons.combat_system.projectiles.insert_fixture(id, missile(id, 2));
            peer.weapons.combat_system.projectiles.insert_fixture(id, missile(id, 2));
            game_client::display::view::with_tactical_view(|view| {
                view.set_position(&game_client::display::view::Point3::new(
                    -100000., -100000., 0.,
                ));
                view.reset_camera_shake();
            });
            owner.update_owned_projectile_impacts(1. / 30.).unwrap();
            assert_eq!(owner.view.session_view.impulse.intensity, 0.);
            assert!(
                !owner.weapons.combat_system.projectiles.as_map()[&id]
                    .flight_runtime
                    .missile_armed
            );
            let encoded = serde_json::to_vec(&owner.weapons.combat_system.projectiles.as_map()[&id]).unwrap();
            let mut restored = world();
            admit_shake(&mut restored);
            restored
                .view.session_view
                .admit(owner.view.session_view.capture())
                .unwrap();
            reveal_object(&restored, id);
            restored
                .weapons.combat_system
                .projectiles
                .insert_fixture(id, serde_json::from_slice(&encoded).unwrap());
            peer.update_owned_projectile_impacts(2. / 30.).unwrap();
            assert_eq!(
                peer.view.session_view.impulse.intensity, 0.,
                "same ID peer uses its own far target"
            );
            owner.update_owned_projectile_impacts(1. / 30.).unwrap();
            restored.update_owned_projectile_impacts(1. / 30.).unwrap();
            let expected = if rules.shake_normal_intensity > rules.max_shake_intensity {
                3.
            } else {
                rules.shake_normal_intensity
            };
            assert_eq!(
                owner.view.session_view.impulse.intensity, expected,
                "OLD ambient view dispatch leaves this zero"
            );
            assert_eq!(restored.view.session_view.impulse.intensity, expected);
            assert_eq!(owner.view.session_view.impulse.offset, Vec3::ZERO);
            assert!(
                owner.weapons.combat_system.projectiles.as_map()[&id]
                    .flight_runtime
                    .missile_armed
            );
            assert!(
                restored.weapons.combat_system.projectiles.as_map()[&id]
                    .flight_runtime
                    .missile_armed
            );
            // Pre-ignition projectile restore above proves delay/arming/intensity,
            // not equality of independently drawn presentation RNG angles.
            // At a new POST-ignition checkpoint, restore the exact owner impulse
            // and projectile; future offsets must continue that saved value.
            let saved_projectile =
                serde_json::to_vec(&owner.weapons.combat_system.projectiles.as_map()[&id]).unwrap();
            restored
                .weapons.combat_system
                .projectiles
                .insert_fixture(id, serde_json::from_slice(&saved_projectile).unwrap());
            restored
                .view.session_view
                .admit(owner.view.session_view.capture())
                .unwrap();
            for _ in 0..4 {
                let before = owner.view.session_view.impulse.intensity;
                owner.update_owned_projectile_impacts(1. / 30.).unwrap();
                restored.update_owned_projectile_impacts(1. / 30.).unwrap();
                assert_eq!(
                    owner.view.session_view.impulse.intensity, before,
                    "armed missile must not replay ignition"
                );
                assert_eq!(
                    owner.view.session_view.advance_impulse(),
                    restored.view.session_view.advance_impulse()
                );
                // Draw decay makes an accidental second ignition observable.
                let decayed = owner.view.session_view.impulse.intensity;
                owner.update_owned_projectile_impacts(0.).unwrap();
                restored.update_owned_projectile_impacts(0.).unwrap();
                assert_eq!(owner.view.session_view.impulse.intensity, decayed);
            }
            game_client::display::view::with_tactical_view(|view| {
                assert_eq!(view.camera_shake_intensity(), 0.)
            });
        },
    );
}

#[test]
fn ignition_callback_observes_unarmed_event_pose_before_exhaust_and_attack() {
    let mut p = missile(ObjectId(9001), 2);
    let mut calls = Vec::new();
    let mut fx = |name: &str, object: ProjectileFxObject<'_>| {
        let ProjectileFxObject::Projectile(p) = object else {
            panic!("ignition needs missile object");
        };
        calls.push((name.to_owned(), p.position));
        assert!(!p.flight_runtime.missile_armed);
        assert_eq!(p.leftover_exhaust_id, 0);
    };
    p.update_with_terrain_and_fx(1. / 30., true, None, &mut fx);
    p.update_with_terrain_and_fx(1. / 30., true, None, &mut fx);
    p.update_with_terrain_and_fx(1. / 30., true, None, &mut fx);
    assert_eq!(
        calls,
        vec![("FX_ReceivingProjectile".into(), Vec3::new(10., 4., 12.))]
    );
    assert!(p.flight_runtime.missile_armed);
}

#[test]
#[cfg(feature = "game_client")]
fn native_garrison_hit_uses_building_pose_and_suppresses_normal_detonation() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_garrison_hit_uses_building_pose_and_suppresses_normal_detonation",
        || {
            for (eligible, intended_target) in
                [(false, false), (true, false), (false, true), (true, true)]
            {
                let mut owner = world();
                admit_shake(&mut owner);
                let building = ObjectId(2);
                let occupant = ObjectId(3);
                let projectile = ObjectId(9001);
                let pos = Vec3::new(1000., 0., 0.);
                let mut rider = Object::new_simple(
                    occupant,
                    crate::game_logic::ObjectType::Infantry,
                    "Rider".into(),
                );
                rider.set_position(pos);
                owner.objects.insert(occupant, rider);
                let mut bunker = Object::new_simple(
                    building,
                    crate::game_logic::ObjectType::Building,
                    "Bunker".into(),
                );
                bunker.set_position(pos);
                bunker.template_mut().add_kind_of(crate::game_logic::KindOf::Structure);
                bunker.template_mut().transport.contain_module.kind =
                    crate::game_logic::ContainModuleKind::Garrison;
                bunker.template_mut().transport.garrison_contain_max = Some(5);
                let mut data = crate::game_logic::buildings::BuildingData::new(
                    crate::game_logic::buildings::BuildingType::Bunker,
                );
                data.garrisoned_units = vec![occupant];
                bunker.work.building_data = Some(Box::new(data));
                let bunker_health = bunker.active_body_ledger.health.current;
                owner.objects.insert(building, bunker);
                reveal_object(&owner, building);
                owner.view.session_view.target = pos;
                let mut p = Projectile::new(
                    projectile,
                    Vec3::ZERO,
                    pos,
                    1.,
                    DamageType::Unresistable,
                    ObjectId(800),
                    intended_target.then_some(building),
                );
                p.speed = 0.;
                // The normal warhead fires at the contact position.
                // Its radius supplies damage when garrison clearing is disabled.
                p.explosion_radius = 1.0;
                p.projectile_collides =
                    crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_STRUCTURES
                        | crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_CONTROLLED_STRUCTURES;
                p.flight = Some(HostProjectileFlight::Dumb(HostDumbProjectileFlight {
                    garrison_hit_kill_count: if eligible { 1 } else { 0 },
                    garrison_hit_kill_fx: "FX_ReceivingProjectile".into(),
                    ..Default::default()
                }));
                p.detonation_fx_name = "FX_NormalDetonation".into();
                owner.weapons.combat_system.projectiles.insert_fixture(projectile, p);
                let retired = owner.update_owned_projectile_impacts(1. / 30.).unwrap();
                assert_eq!(retired, vec![projectile]);
                if eligible {
                    assert!(
                        owner.view.session_view.impulse.intensity > 0.,
                        "OLD dispatch mutates ambient view instead"
                    );
                    assert!(!owner.objects[&occupant].is_alive());
                    // C++ victim->kill() does not eject the corpse;
                    // GarrisonContain.cpp:885-917 sweeps effectively-dead
                    // occupants from the contain list in the building update.
                    assert_eq!(
                        owner.objects[&building].contained_units(),
                        vec![occupant],
                        "the kill alone leaves the victim rostered until the sweep",
                    );
                    crate::game_logic::buildings::BuildingBehavior::sweep_dead_garrison_occupants(
                        &mut owner.objects,
                        owner.timing.frame,
                        &mut owner.events.ownership_events,
                    );
                    assert!(owner.objects[&building].contained_units().is_empty());
                    assert_eq!(owner.objects[&building].active_body_ledger.health.current, bunker_health);
                    assert!(owner.weapons.combat_system.take_impact_fx().is_empty());
                } else {
                    assert_eq!(owner.view.session_view.impulse.intensity, 0.);
                    assert!(owner.objects[&occupant].is_alive());
                    assert_eq!(owner.objects[&building].active_body_ledger.health.current, bunker_health - 1.);
                    // Detonation FX/OCL flush synchronously before Body damage
                    // (Weapon.cpp handleProjectileDetonation), so the deferred
                    // end-phase queue must already be empty.
                    assert!(owner.weapons.combat_system.take_impact_fx().is_empty());
                }
            }
        },
    );
}

#[test]
fn no_authored_ignition_fx_still_observes_pose_without_an_effect_callback() {
    let mut p = missile(ObjectId(9002), 0);
    if let Some(HostProjectileFlight::Missile(flight)) = &mut p.flight {
        flight.ignition_fx.clear();
    }
    let mut poses = Vec::new();
    let mut effects = Vec::new();
    p.update_with_terrain_fx_and_pose(
        1.0 / 30.0,
        true,
        None,
        &mut |name, _| effects.push(name.to_string()),
        &mut |projectile| {
            assert!(!projectile.flight_runtime.missile_armed);
            assert_eq!(projectile.leftover_exhaust_id, 0);
            poses.push(projectile.position);
        },
    );
    assert_eq!(poses, vec![Vec3::new(10.0, 4.0, 12.0)]);
    assert!(effects.is_empty());
    assert!(p.flight_runtime.missile_armed);
}

#[test]
#[cfg(feature = "game_client")]
fn native_ignition_fx_uses_receiving_visibility_for_matching_ids() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_ignition_fx_uses_receiving_visibility_for_matching_ids",
        || {
            let id = ObjectId(9002);
            let mut owner = world();
            let mut peer = world();
            admit_shake(&mut owner);
            admit_shake(&mut peer);
            reveal_object(&owner, id);
            peer.services.world_services
                .shroud()
                .lock()
                .unwrap()
                .set_host_object_shroud_status(1, id.0, ObjectShroudStatus::Fogged);
            let p = missile(id, 0);
            // C++ FXList::doFXObj receives the missile pose. Both views are
            // centered above that pose, so shroud alone changes the effect.
            owner.view.session_view.target = Vec3::new(10., 0., 12.);
            peer.view.session_view.target = owner.view.session_view.target;
            owner.weapons.combat_system.projectiles.insert_fixture(id, p.clone());
            peer.weapons.combat_system.projectiles.insert_fixture(id, p);
            peer.update_owned_projectile_impacts(1.0 / 30.0).unwrap();
            assert!(peer.weapons.combat_system.projectiles.as_map()[&id].is_warhead_armed());
            assert_eq!(peer.view.session_view.impulse.intensity, 0.);
            owner.update_owned_projectile_impacts(1.0 / 30.0).unwrap();
            assert!(owner.weapons.combat_system.projectiles.as_map()[&id].is_warhead_armed());
            assert!(owner.view.session_view.impulse.intensity > 0.);
            reveal_object(&peer, id);
            peer.update_owned_projectile_impacts(1.0 / 30.0).unwrap();
            assert_eq!(peer.view.session_view.impulse.intensity, 0., "ignition must not replay when revealed");
        },
    );
}

#[test]
#[cfg(feature = "game_client")]
fn detonation_fx_flushes_before_body_damage_and_empties_deferred_queue() {
    // C++ Weapon.cpp:889-949 — ProjectileDetonationFX/OCL before Body damage.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "detonation_fx_flushes_before_body_damage_and_empties_deferred_queue",
        || {
            let mut owner = world();
            admit_shake(&mut owner);
            let shooter = ObjectId(10);
            let victim = ObjectId(20);
            let projectile = ObjectId(9007);
            let pos = Vec3::new(1000., 0., 0.);
            let mut src = Object::new_simple(
                shooter,
                crate::game_logic::ObjectType::Vehicle,
                "Shooter".into(),
            );
            src.set_position(Vec3::ZERO);
            owner.objects.insert(shooter, src);
            let mut tgt = Object::new_simple(
                victim,
                crate::game_logic::ObjectType::Vehicle,
                "Victim".into(),
            );
            tgt.set_position(pos);
            tgt.active_body_ledger.health.current = 100.0;
            tgt.active_body_ledger.health.maximum = 100.0;
            tgt.template_mut().add_kind_of(crate::game_logic::KindOf::Attackable);
            owner.objects.insert(victim, tgt);
            reveal_object(&owner, shooter);
            reveal_object(&owner, victim);
            reveal_object(&owner, projectile);
            owner.view.session_view.target = pos;
            let mut p = Projectile::new(
                projectile,
                pos,
                pos,
                40.0,
                DamageType::Unresistable,
                shooter,
                Some(victim),
            );
            p.speed = 0.;
            p.explosion_radius = 1.0;
            p.detonation_fx_name = "FX_ReceivingProjectile".into();
            p.flight = Some(HostProjectileFlight::Dumb(HostDumbProjectileFlight {
                ..Default::default()
            }));
            owner.weapons.combat_system.projectiles.insert_fixture(projectile, p);
            let before = owner.objects[&victim].active_body_ledger.health.current;
            let retired = owner.update_owned_projectile_impacts(1. / 30.).unwrap();
            assert_eq!(retired, vec![projectile], "projectile must detonate");
            let after = owner.objects[&victim].active_body_ledger.health.current;
            assert_eq!(after, before - 40.0, "positional damage reaches the Body");
            assert!(
                owner.weapons.combat_system.take_impact_fx().is_empty(),
                "flush-before-damage must drain the deferred end-phase impact_fx queue"
            );
        },
    );
}
