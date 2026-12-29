use super::*;

#[test]
fn previous_acceleration_is_owned_even_when_object_ids_match() {
    use glam::Vec3;
    let mut first = Object::new(
        ThingTemplate::new("PhysicsOwnerFirst"),
        ObjectId(934101),
        Team::USA,
    );
    let mut second = Object::new(
        ThingTemplate::new("PhysicsOwnerSecond"),
        first.id,
        Team::GLA,
    );
    first.motion.physics.pending_velocity_change = Vec3::new(1.0, 2.0, 3.0);
    first.integrate_physics_force_phase(0);
    assert_eq!(second.previous_velocity_change(), Vec3::ZERO);
    second.motion.physics.pending_velocity_change = Vec3::new(4.0, 5.0, 6.0);
    second.integrate_physics_force_phase(0);
    assert_eq!(first.previous_velocity_change(), Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(second.previous_velocity_change(), Vec3::new(4.0, 5.0, 6.0));
    let replacement = Object::new(
        ThingTemplate::new("PhysicsOwnerReplacement"),
        first.id,
        Team::USA,
    );
    assert_eq!(replacement.previous_velocity_change(), Vec3::ZERO);
    assert_eq!(first.previous_velocity_change(), Vec3::new(1.0, 2.0, 3.0));
}

#[test]
fn previous_acceleration_clears_with_cpp_dynamic_physics_reset() {
    use glam::Vec3;
    let mut object = Object::new(
        ThingTemplate::new("PhysicsOwnerReset"),
        ObjectId(934102),
        Team::USA,
    );
    object.motion.physics.pending_velocity_change = Vec3::ONE;
    object.integrate_physics_force_phase(0);
    assert_eq!(object.previous_velocity_change(), Vec3::ONE);
    object.reset_dynamic_physics();
    assert_eq!(object.previous_velocity_change(), Vec3::ZERO);
}

#[test]
fn previous_acceleration_survives_clone_and_object_serde_round_trip() {
    use glam::Vec3;
    let mut object = Object::new(
        ThingTemplate::new("PhysicsOwnerSave"),
        ObjectId(934103),
        Team::USA,
    );
    object.motion.physics.pending_velocity_change = Vec3::new(7.0, 8.0, 9.0);
    object.integrate_physics_force_phase(0);
    object.motion.physics.pending_velocity_change = Vec3::new(2., 1., 3.);
    let mut cloned = object.clone();
    let saved = serde_json::to_value(&object).unwrap();
    assert_eq!(saved["pending_velocity_change"], serde_json::json!([2., 1., 3.]));
    assert_eq!(
        saved["last_velocity_change"],
        serde_json::json!([7.0, 8.0, 9.0])
    );
    object.motion.physics.pending_velocity_change = Vec3::ZERO;
    object.integrate_physics_force_phase(0);
    assert_eq!(object.previous_velocity_change(), Vec3::ZERO);
    assert_eq!(cloned.previous_velocity_change(), Vec3::new(7.0, 8.0, 9.0));
    let loaded: Object = serde_json::from_value(saved.clone()).unwrap();
    assert_eq!(loaded.previous_velocity_change(), Vec3::new(7.0, 8.0, 9.0));
    assert_eq!(loaded.motion.physics.pending_velocity_change, Vec3::new(2., 1., 3.));
    let mut incomplete = saved;
    incomplete.as_object_mut().unwrap().remove("last_velocity_change");
    assert!(serde_json::from_value::<Object>(incomplete).is_err());
    cloned.motion.physics.pending_velocity_change = Vec3::ZERO;
    cloned.integrate_physics_force_phase(0);
    assert_eq!(cloned.previous_velocity_change(), Vec3::ZERO);
    assert_eq!(loaded.previous_velocity_change(), Vec3::new(7.0, 8.0, 9.0));
}

#[test]
fn return_to_base_blocks_fire_until_rearm() {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    let mut shot_combat = crate::game_logic::combat::CombatSystem::new();
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut tmpl = ThingTemplate::new("AmericaJetRaptor");
    // Seed-only name so store cannot peel YES over RETURN_TO_BASE.
    tmpl.weapons.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    tmpl.add_kind_of(KindOf::Aircraft);
    tmpl.add_kind_of(KindOf::Attackable);
    let mut jet = Object::new(tmpl, ObjectId(1), Team::USA);
    jet.set_position(Vec3::ZERO);
    // Retail jet missiles are `AutoReloadsClip = RETURN_TO_BASE`: an emptied clip
    // holds fire until the jet rearms at an airfield (Weapon.cpp:1893).
    crate::fixture_content::arm_with_slot_stats_and_fields(
        &mut jet,
        [
            Some(Weapon {
                damage: 100.0,
                range: 200.0,
                reload_time: 0.0,
                last_fire_time: -100.0,
                ammo: Some(2),
                clip_size: 2,
                can_target_air: true,
                can_target_ground: true,
                ..Weapon::default()
            }),
            None,
            None,
        ],
        [&["AutoReloadsClip = RETURN_TO_BASE"], &[], &[]],
    );
    let tgt = ObjectId(9);
    assert!(jet.fire_at(
        tgt,
        1.0,
        0,
        &mut shot_combat,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert_eq!(jet.armament.weapon.as_ref().unwrap().ammo, Some(1));
    assert!(jet.fire_at(
        tgt,
        1.0,
        0,
        &mut shot_combat,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert_eq!(jet.armament.weapon.as_ref().unwrap().ammo, Some(0));
    assert!(jet.needs_return_to_base_rearm());
    assert!(!jet.fire_at(
        tgt,
        2.0,
        0,
        &mut shot_combat,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(!Object::weapon_ready_named(
        jet.armament.weapon.as_ref().unwrap(),
        2.0,
        Some("HostTestRaptorJetMissileWeapon"),
        jet.armament.weapon.as_ref().unwrap().reload_time,
    ));
    assert!(jet.rearm_return_to_base_weapons());
    assert_eq!(jet.armament.weapon.as_ref().unwrap().ammo, Some(2));
    assert!(jet.fire_at(
        tgt,
        3.0,
        0,
        &mut shot_combat,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert_eq!(jet.armament.weapon.as_ref().unwrap().ammo, Some(1));
}

#[test]
fn auto_reload_still_refills_clip() {
    use crate::game_logic::Weapon;
    let mut w = Weapon {
        damage: 10.0,
        range: 100.0,
        reload_time: 0.1,
        ammo: Some(1),
        clip_size: 2,
        clip_reload_time: 1.0,
        last_fire_time: -100.0,
        ..Weapon::default()
    };
    let t0 = 5.0;
    assert!(Object::weapon_ready(&w, t0));
    Object::consume_ammo_on_fire(&mut w, t0);
    assert_eq!(w.ammo, Some(0));
    // After clip reload gap, ready again and refill on fire.
    assert!(
        Object::weapon_ready(&w, t0 + 1.05),
        "last_fire={} reload={}",
        w.last_fire_time,
        w.reload_time
    );
    Object::consume_ammo_on_fire(&mut w, t0 + 1.05);
    assert_eq!(w.ammo, Some(1)); // refilled to 2, spent 1
}

#[test]
fn airfield_rearm_duration_is_remaining_biased() {
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    let mut tmpl = ThingTemplate::new("AmericaJetRaptor");
    tmpl.weapons.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    tmpl.add_kind_of(KindOf::Aircraft);
    let mut jet = Object::new(tmpl, ObjectId(1), Team::USA);
    crate::fixture_content::arm_slot_with_stats(
        &mut jet,
        0,
        Weapon {
            damage: 50.0,
            range: 200.0,
            reload_time: 0.0,
            last_fire_time: -100.0,
            ammo: Some(2),
            clip_size: 4,
            clip_reload_time: 8.0,
            can_target_air: true,
            can_target_ground: true,
            ..Weapon::default()
        },
    );
    // C++ (rt * needed) / clipSize = (240 * 2) / 4 = 120.
    assert_eq!(jet.airfield_rearm_clip_reload_frames(), 120);
    jet.armament.weapon.as_mut().unwrap().ammo = Some(0);
    assert_eq!(jet.airfield_rearm_clip_reload_frames(), 240);
}

#[test]
fn parked_rearm_fills_clip_percent_over_time() {
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    let mut tmpl = ThingTemplate::new("AmericaJetRaptor");
    tmpl.weapons.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    tmpl.add_kind_of(KindOf::Aircraft);
    let mut jet = Object::new(tmpl, ObjectId(1), Team::USA);
    crate::fixture_content::arm_slot_with_stats(
        &mut jet,
        0,
        Weapon {
            damage: 50.0,
            range: 200.0,
            reload_time: 0.0,
            last_fire_time: -100.0,
            ammo: Some(0),
            clip_size: 4,
            clip_reload_time: 8.0,
            can_target_air: true,
            can_target_ground: true,
            ..Weapon::default()
        },
    );
    jet.begin_parked_airfield_rearm(10);
    assert_eq!(jet.airfield_rearm_ready_frame(), Some(250));
    assert!(!jet.tick_parked_airfield_rearm(10));
    assert_eq!(jet.armament.weapon.as_ref().unwrap().ammo, Some(0));
    assert!(!jet.tick_parked_airfield_rearm(70));
    assert_eq!(jet.armament.weapon.as_ref().unwrap().ammo, Some(1));
    assert!(!jet.tick_parked_airfield_rearm(130));
    assert_eq!(jet.armament.weapon.as_ref().unwrap().ammo, Some(2));
    assert!(jet.tick_parked_airfield_rearm(250));
    assert_eq!(jet.armament.weapon.as_ref().unwrap().ammo, Some(4));
    assert!(jet.airfield_rearm_ready_frame().is_none());
}

#[test]
fn empty_jet_circles_last_airfield_not_own_pos() {
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut tmpl = ThingTemplate::new("AmericaJetRaptor");
    tmpl.weapons.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    tmpl.add_kind_of(KindOf::Aircraft);
    tmpl.set_health(100.0);
    let mut jet = Object::new(tmpl, ObjectId(1), Team::USA);
    jet.set_position(Vec3::new(2000.0, 50.0, 0.0));
    crate::fixture_content::arm_with_stats_and_fields(
        &mut jet,
        Weapon {
            damage: 50.0,
            range: 200.0,
            ammo: Some(0),
            clip_size: 4,
            can_target_air: true,
            can_target_ground: true,
            ..Weapon::default()
        },
        &["AutoReloadsClip = RETURN_TO_BASE"],
    );
    jet.capture_jet_producer_location(Some(Vec3::ZERO));
    assert!(!jet.is_at_jet_producer_location(80.0));
    assert!(jet.enter_circling_dead_airfield(
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(jet.jet_circling_dead_airfield());
    jet.leave_circling_dead_airfield();
    jet.set_position(Vec3::new(10.0, 50.0, 0.0));
    assert!(jet.is_at_jet_producer_location(80.0));
}

#[test]
fn parked_jet_takeoff_on_attack_and_move() {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    use crate::game_logic::host_dock_contain_exit_heal::PARKING_PLACE_AIRFIELD_APPROACH_HEIGHT;
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut tmpl = ThingTemplate::new("AmericaJetRaptor");
    tmpl.weapons.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    tmpl.add_kind_of(KindOf::Aircraft);
    tmpl.add_kind_of(KindOf::Attackable);
    tmpl.set_health(100.0);
    let mut jet = Object::new(tmpl, ObjectId(1), Team::USA);
    jet.set_position(Vec3::new(0.0, 0.0, 0.0));
    crate::fixture_content::arm_slot_with_stats(
        &mut jet,
        0,
        Weapon {
            damage: 50.0,
            range: 200.0,
            reload_time: 0.0,
            last_fire_time: -100.0,
            ammo: Some(4),
            clip_size: 4,
            can_target_air: true,
            can_target_ground: true,
            ..Weapon::default()
        },
    );
    jet.transit.contained_by = Some(ObjectId(99));
    jet.set_ai_state(
        AIState::Docked,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    jet.status.airborne_target = false;
    assert!(jet.is_parked_at_airfield());
    assert!(jet.can_attack()); // parked aircraft may sortie
    jet.attack_target(
        ObjectId(7),
        0,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert!(jet.transit.contained_by.is_none());
    assert_ne!(jet.ai_state(), AIState::Docked);
    assert!(jet.status.airborne_target);
    assert!(jet.get_position().y >= PARKING_PLACE_AIRFIELD_APPROACH_HEIGHT - 1e-3);
    assert_eq!(jet.targeting.target, Some(ObjectId(7)));
    assert_eq!(jet.ai_state(), AIState::Attacking);

    // Re-dock and move.
    jet.transit.contained_by = Some(ObjectId(99));
    jet.set_ai_state(
        AIState::Docked,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    jet.status.airborne_target = false;
    jet.set_position(Vec3::new(10.0, 0.0, 0.0));
    let mut movement_events = crate::game_logic::movement_events::MovementEvents::default();
    let mut movement_writer = movement_events.writer(0);
    jet.set_destination(
        Vec3::new(100.0, 0.0, 0.0),
        0,
        &mut movement_writer,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert!(jet.transit.contained_by.is_none());
    assert!(jet.status.airborne_target || jet.ai_state() != AIState::Docked);
    assert!(jet.get_position().y >= PARKING_PLACE_AIRFIELD_APPROACH_HEIGHT - 1e-3);
}

#[test]
fn fire_at_scatter_vs_infantry_only_when_flagged() {
    use crate::game_logic::weapon_bootstrap::host_effective_scatter_radius;
    // Crusader gun: base 0 + ScatterRadiusVsInfantry 10.
    let vs_inf = host_effective_scatter_radius("AmericaTankCrusaderGun", true);
    let vs_veh = host_effective_scatter_radius("AmericaTankCrusaderGun", false);
    assert!(vs_inf >= 10.0 - 1e-3, "vs infantry {vs_inf}");
    assert!(vs_veh < 1e-3, "vs vehicle base {vs_veh}");
    // fire_at_ex is the KindOf-aware entry; fire_at defaults infantry=false (base only).
}
