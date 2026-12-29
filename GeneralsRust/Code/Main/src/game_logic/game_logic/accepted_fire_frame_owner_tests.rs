//! Actual admitted normal FIRE path: driving frame remains distinct from f32 time.
//! CPP Weapon.cpp:2573,2617; FiringTracker.cpp:62,104,148.
use super::*;

fn assert_one_owned_cue(world: &mut GameLogic, source: ObjectId, frame: u32) {
    let object = &world.objects[&source];
    assert_eq!(object.armament.weapon.as_ref().unwrap().ammo, Some(7));
    assert_eq!(object.armament.weapon.as_ref().unwrap().last_fire_frame, frame);
    let marker = object.weapon_discharge_marker();
    assert_eq!(marker.sequence, 1);
    assert_eq!(marker.weapon_slot, 0);
    assert_eq!(marker.logic_frame, frame);
    let cues = world.take_weapon_discharges_for_presentation();
    assert_eq!(cues.len(), 1);
    assert_eq!(cues[0].source, source);
    assert_eq!(cues[0].sequence, marker.sequence);
    assert_eq!(cues[0].weapon_slot, marker.weapon_slot);
    assert_eq!(cues[0].fired_barrel, marker.fired_barrel);
    assert_eq!(cues[0].logic_frame, frame);
    assert!(world.take_weapon_discharges_for_presentation().is_empty());
}

fn assert_immediate_damage_is_not_reapplied_by_drain(
    first: &mut GameLogic,
    second: &mut GameLogic,
    target: ObjectId,
    other_target: ObjectId,
) {
    // C++ Weapon.cpp1035: these fast NONE shots hit during acceptance.
    assert_eq!(first.objects[&target].active_body_ledger.health.current, 83.0);
    assert_eq!(second.objects[&other_target].active_body_ledger.health.current, 87.0);
    assert_eq!(first.objects[&target].active_body_ledger.last_damage_timestamp, Some(100));
    assert_eq!(
        second.objects[&other_target].active_body_ledger.last_damage_timestamp,
        Some(300)
    );
    assert_eq!(first.weapons.combat_system.projectile_count(), 0);
    assert_eq!(second.weapons.combat_system.projectile_count(), 0);
    for _ in 0..2 {
        first.drain_pending_projectiles_into_combat();
        second.drain_pending_projectiles_into_combat();
        assert_eq!(first.objects[&target].active_body_ledger.health.current, 83.0);
        assert_eq!(second.objects[&other_target].active_body_ledger.health.current, 87.0);
        assert_eq!(first.objects[&target].active_body_ledger.last_damage_timestamp, Some(100));
        assert_eq!(
            second.objects[&other_target].active_body_ledger.last_damage_timestamp,
            Some(300)
        );
    }
}

#[test]
fn accepted_fire_frame_foreign_drain_cannot_stamp_other_worlds_normal_shot() {
    let (mut first, source, target) = world(FIRST_WEAPON);
    let (mut second, other_source, other_target) = world(SECOND_WEAPON);
    assert_eq!((source, target), (other_source, other_target));
    assert_eq!(first.get_current_frame(), 100);
    second.set_current_frame(300);

    // Ordinary production materialization publishes the second world's frame;
    // no test writes the compatibility clock to manufacture the defect.
    second.drain_pending_projectiles_into_combat();
    accept(&mut first, source, target, 10.0);
    assert_eq!(first.objects[&target].active_body_ledger.health.current, 83.0);
    assert_eq!(second.objects[&other_target].active_body_ledger.health.current, 100.0);
    accept(&mut second, other_source, other_target, 10.0);
    assert_one_owned_cue(&mut first, source, 100);
    assert_one_owned_cue(&mut second, other_source, 300);
    assert_immediate_damage_is_not_reapplied_by_drain(
        &mut first,
        &mut second,
        target,
        other_target,
    );
    assert_eq!(first.objects[&source].armament.firing.last_fire_sim_time, 10.0);
    assert_eq!(second.objects[&other_source].armament.firing.last_fire_sim_time, 10.0);
    assert_eq!(second.objects[&other_source].armament.firing.last_fire_frame, 300);
    // Real acceptance, ammo, cues and immediate damage use the driving frame.
    assert_eq!(
        first.objects[&source].armament.firing.last_fire_frame, 100,
        "normal accepted fire must use its driving world, after a foreign ordinary drain"
    );
}

#[test]
fn accepted_fire_frame_own_drain_control_keeps_timestamps_ammo_and_damage_order() {
    let (mut first, source, target) = world(FIRST_WEAPON);
    let (mut second, other_source, other_target) = world(SECOND_WEAPON);
    assert_eq!((source, target), (other_source, other_target));
    second.set_current_frame(300);

    first.drain_pending_projectiles_into_combat();
    accept(&mut first, source, target, 10.0);
    // First's synchronous impact remains owned after the foreign drain.
    second.drain_pending_projectiles_into_combat();
    accept(&mut second, other_source, other_target, 10.0);
    assert_one_owned_cue(&mut first, source, 100);
    assert_one_owned_cue(&mut second, other_source, 300);
    assert_immediate_damage_is_not_reapplied_by_drain(
        &mut first,
        &mut second,
        target,
        other_target,
    );
    assert_eq!(first.objects[&source].armament.firing.last_fire_frame, 100);
    assert_eq!(second.objects[&other_source].armament.firing.last_fire_frame, 300);
    // Same f32 time deliberately accompanies two distinct actual frames.
    assert_eq!(first.objects[&source].armament.firing.last_fire_sim_time, 10.0);
    assert_eq!(second.objects[&other_source].armament.firing.last_fire_sim_time, 10.0);
}

#[test]
fn a_second_shot_waits_for_the_owning_units_reload_frame() {
    let (mut game, source, target) = world(FIRST_WEAPON);
    let (mut peer, other, _) = world(FIRST_WEAPON);
    assert_eq!(source, other);
    accept(&mut game, source, target, 100. / 30.);
    let weapon = game.objects[&source].armament.weapon.as_ref().unwrap();
    assert_eq!(weapon.last_fire_frame, 100);
    let deadline = weapon.next_fire_frame;
    // Infantry vary a 30-tick interval by up to 34% (rounded to whole ticks).
    assert!((120..=140).contains(&deadline), "unexpected deadline {deadline}");
    let ready = |game: &GameLogic| {
        game.objects[&source].can_fire_slot_at_frame_with_owned_rof(0, game.timing.frame, 1.)
    };
    // Advancing another world cannot consume this clip or end this wait.
    game.set_current_frame(u64::from(deadline - 1));
    peer.set_current_frame(600);
    assert!(ready(&peer));
    assert!(!ready(&game));
    assert_eq!(game.objects[&source].armament.weapon.as_ref().unwrap().ammo, Some(7));
    game.set_current_frame(u64::from(deadline));
    assert!(ready(&game));
    accept(&mut game, source, target, deadline as f32 / 30.);
    assert_eq!(game.objects[&source].armament.weapon.as_ref().unwrap().ammo, Some(6));
    assert_eq!(game.objects[&target].active_body_ledger.health.current, 66.);
    assert_eq!(peer.objects[&other].armament.weapon.as_ref().unwrap().ammo, Some(8));
}
