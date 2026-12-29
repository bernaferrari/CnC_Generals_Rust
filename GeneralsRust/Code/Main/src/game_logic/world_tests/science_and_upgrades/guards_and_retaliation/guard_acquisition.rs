use super::*;

#[test]
fn enter_guard_does_not_shoot_enemies() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = guard_test_world();
    let mut ht = ThingTemplate::new("Terrorist");
    ht.add_kind_of(KindOf::Infantry);
    ht.add_kind_of(KindOf::Attackable);
    ht.ai.enter_guard = true;
    let hid = ObjectId(4710);
    let mut h = guard_test_object(ht, hid, Team::GLA);
    h.set_position(glam::Vec3::ZERO);
    h.set_guard_position_data(Some(glam::Vec3::ZERO));
    h.sensors.vision.vision_range = 150.0;
    crate::fixture_content::arm_with_stats(
        &mut h,
        crate::game_logic::Weapon {
            range: 80.0,
            ..Default::default()
        },
    );
    h.set_ai_state(
        AIState::GuardingArea,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(hid, h);

    let mut et = ThingTemplate::new("Ranger");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(4711);
    let mut e = Object::new(et, eid, Team::USA);
    e.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
    logic.objects.insert(eid, e);

    let _ = logic.update_support_states(&[hid, eid], 1.0 / 30.0);
    let h = &logic.objects[&hid];
    assert!(
        h.targeting.target.is_none(),
        "EnterGuard must not shoot; got target {:?}",
        h.targeting.target
    );
    assert_eq!(h.ai_state(), AIState::GuardingArea);
}

#[test]
fn hijack_guard_boards_enemy_vehicle() {
    use crate::game_logic::{
        AIState, KindOf, Object, ObjectId, PendingSpecialAbility, Team, ThingTemplate, Weapon,
    };
    let mut logic = guard_test_world();
    let mut ht = ThingTemplate::new("Hijacker");
    ht.add_kind_of(KindOf::Infantry);
    ht.add_kind_of(KindOf::Attackable);
    ht.ai.enter_guard = true;
    ht.ai.hijack_guard = true;
    let hid = ObjectId(4720);
    let mut h = guard_test_object(ht, hid, Team::GLA);
    h.set_position(glam::Vec3::ZERO);
    h.set_guard_position_data(Some(glam::Vec3::ZERO));
    h.sensors.vision.vision_range = 150.0;
    crate::fixture_content::arm_with_stats(
        &mut h,
        crate::game_logic::Weapon {
            range: 20.0,
            ..Default::default()
        },
    );
    h.set_ai_state(
        AIState::GuardingArea,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(hid, h);

    let mut vt = ThingTemplate::new("Humvee");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(4721);
    let mut v = Object::new(vt, vid, Team::USA);
    v.set_position(glam::Vec3::new(30.0, 0.0, 0.0));
    logic.objects.insert(vid, v);

    mark_guard_scan_due(&mut logic, hid);
    let _ = logic.update_support_states(&[hid, vid], 1.0 / 30.0);
    let h = &logic.objects[&hid];
    assert_eq!(h.targeting.target, Some(vid), "HijackGuard must pick the vehicle");
    assert_eq!(h.ai_state(), AIState::SpecialAbility);
    match logic.special_ops.tactical_powers.pending_special_abilities.get(&hid) {
        Some(PendingSpecialAbility::Hijack { target_id }) => {
            assert_eq!(*target_id, vid);
        }
        other => panic!("expected Hijack, got {other:?}"),
    }
}

#[test]
fn hijack_guard_inner_scan_skips_aircraft_and_drone() {
    // C++ ActionManager::canHijackVehicle: not KINDOF_AIRCRAFT, not KINDOF_DRONE.
    // Closest Comanche/drone must lose to a farther legal tank.
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = guard_test_world();
    let mut ht = ThingTemplate::new("Hijacker");
    ht.add_kind_of(KindOf::Infantry);
    ht.add_kind_of(KindOf::Attackable);
    ht.ai.enter_guard = true;
    ht.ai.hijack_guard = true;
    let hid = ObjectId(4722);
    let mut h = guard_test_object(ht, hid, Team::GLA);
    h.set_position(glam::Vec3::ZERO);
    logic.objects.insert(hid, h);

    let mut at = ThingTemplate::new("Comanche");
    at.add_kind_of(KindOf::Vehicle);
    at.add_kind_of(KindOf::Aircraft);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(4723);
    let mut a = Object::new(at, aid, Team::USA);
    a.set_position(glam::Vec3::new(15.0, 0.0, 0.0));
    logic.objects.insert(aid, a);

    let mut dt = ThingTemplate::new("BattleDrone");
    dt.add_kind_of(KindOf::Vehicle);
    dt.add_kind_of(KindOf::Drone);
    dt.add_kind_of(KindOf::Attackable);
    let did = ObjectId(4724);
    let mut d = Object::new(dt, did, Team::USA);
    d.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
    logic.objects.insert(did, d);

    let mut vt = ThingTemplate::new("Humvee");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(4725);
    let mut v = Object::new(vt, vid, Team::USA);
    v.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
    logic.objects.insert(vid, v);

    let found = logic.scan_guard_inner_target_for_test(
        hid,
        Team::GLA,
        glam::Vec3::ZERO,
        200.0,
        false,
        true,
        true,
        None,
    );
    assert_eq!(
        found,
        Some(vid),
        "HijackGuard must skip aircraft/drone and pick the legal tank"
    );
}

#[test]
fn sleep_guard_range_is_zero_not_hardcoded_80() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = guard_test_world();
    let mut gt = ThingTemplate::new("Sleeper");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(4730);
    let mut g = guard_test_object(gt, gid, Team::China);
    g.set_position(glam::Vec3::ZERO);
    g.set_guard_position_data(Some(glam::Vec3::ZERO));
    g.orders.guard_radius = 80.0;
    g.sensors.vision.vision_range = 100.0;
    g.orders.ai_attitude = -2;
    crate::fixture_content::arm_with_stats(
        &mut g,
        crate::game_logic::Weapon {
            range: 80.0,
            ..Default::default()
        },
    );
    g.set_ai_state(
        AIState::GuardingArea,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(gid, g);

    assert_eq!(logic.host_std_guard_ranges(gid), (0.0, 0.0));

    let mut et = ThingTemplate::new("Intruder");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(4731);
    let mut e = Object::new(et, eid, Team::USA);
    e.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
    logic.objects.insert(eid, e);

    let _ = logic.update_support_states(&[gid, eid], 1.0 / 30.0);
    let g = &logic.objects[&gid];
    assert!(
        g.targeting.target.is_none(),
        "Sleep guard must not acquire inside leftover 80 bubble"
    );
}

#[test]
fn aggressive_guard_range_is_mood_widened() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = guard_test_world();
    let mut nt = ThingTemplate::new("NormalG");
    nt.add_kind_of(KindOf::Infantry);
    let nid = ObjectId(4740);
    let mut n = guard_test_object(nt, nid, Team::China);
    n.sensors.vision.vision_range = 100.0;
    n.orders.ai_attitude = 0;
    logic.objects.insert(nid, n);

    let mut at = ThingTemplate::new("AggroG");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(4741);
    let mut a = guard_test_object(at, aid, Team::China);
    a.sensors.vision.vision_range = 100.0;
    a.orders.ai_attitude = 2;
    logic.objects.insert(aid, a);

    let (n_in, n_out) = logic.host_std_guard_ranges(nid);
    let (a_in, a_out) = logic.host_std_guard_ranges(aid);
    assert!(
        n_in > 0.0 && n_out > n_in,
        "normal inner/outer {n_in}/{n_out}"
    );
    assert!(
        a_in > n_in && a_out > n_out,
        "aggressive {a_in}/{a_out} must exceed normal {n_in}/{n_out}"
    );
}

#[test]
fn notify_computer_killer_only() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = guard_test_world();
    logic.add_player(Player::new(0, Team::USA, "Human", true));
    logic.add_player(Player::new(1, Team::China, "AI", false));

    let mut ht = ThingTemplate::new("Hum");
    ht.add_kind_of(KindOf::Infantry);
    let hid = ObjectId(4620);
    logic.objects.insert(hid, Object::new(ht, hid, Team::USA));

    let mut at = ThingTemplate::new("AiK");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(4621);
    logic.objects.insert(aid, Object::new(at, aid, Team::China));

    let cid = ObjectId(4622);
    assert!(!logic.notify_computer_killer_of_crate(hid, cid));
    assert!(logic.objects[&hid].orders.crate_created.is_none());
    assert!(logic.notify_computer_killer_of_crate(aid, cid));
    assert_eq!(logic.objects[&aid].orders.crate_created, Some(cid));
}

#[test]
fn begin_guard_retaliate_sets_state_and_anchor() {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = guard_test_world();
    let mut t = ThingTemplate::new("GR");
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Attackable);
    let id = ObjectId(4501);
    let mut o = guard_test_object(t, id, Team::USA);
    o.set_position(glam::Vec3::new(10.0, 0.0, 20.0));
    crate::fixture_content::arm_with_stats(
        &mut o,
        crate::game_logic::Weapon {
            range: 50.0,
            ..Default::default()
        },
    );
    logic.objects.insert(id, o);
    let victim = ObjectId(4502);
    logic.objects.get_mut(&id).unwrap().begin_guard_retaliate(
        victim,
        Some(glam::Vec3::new(10.0, 0.0, 20.0)),
        Some(5),
        logic.timing.frame,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    let o = &logic.objects[&id];
    assert_eq!(o.ai_state(), AIState::GuardRetaliating);
    assert_eq!(o.guard_retaliate_victim(), Some(victim));
    assert_eq!(o.targeting.target, Some(victim));
    assert_eq!(o.armament.firing.max_shots_to_fire, 5);
}

#[test]
fn begin_guard_retaliate_without_limit_resets_stale_burst_to_no_max() {
    // AIUpdate.cpp:3450-3454 privateGuardRetaliate installs
    // maxShotsToFire after setState; ActiveBody.cpp:696 passes
    // NO_MAX_SHOTS_LIMIT, so a stale limited burst must not survive.
    let mut attack_output = crate::game_logic::host_attack_log::AttackEvents::default();
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = guard_test_world();
    let mut t = ThingTemplate::new("GRN");
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Attackable);
    let id = ObjectId(4521);
    let mut o = guard_test_object(t, id, Team::USA);
    crate::fixture_content::arm_with_stats(
        &mut o,
        crate::game_logic::Weapon {
            range: 50.0,
            ..Default::default()
        },
    );
    o.armament.firing.max_shots_to_fire = 2;
    logic.objects.insert(id, o);
    logic.objects.get_mut(&id).unwrap().begin_guard_retaliate(
        ObjectId(4522),
        None,
        None,
        logic.timing.frame,
        &mut attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert_eq!(logic.objects[&id].armament.firing.max_shots_to_fire, -1);
}

#[test]
fn guard_retaliate_ends_when_victim_dead() {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = guard_test_world();
    let mut t = ThingTemplate::new("GR2");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(4510);
    let mut o = guard_test_object(t, id, Team::USA);
    o.set_position(glam::Vec3::ZERO);
    crate::fixture_content::arm_with_stats(
        &mut o,
        crate::game_logic::Weapon {
            range: 40.0,
            ..Default::default()
        },
    );
    logic.objects.insert(id, o);
    let vid = ObjectId(4511);
    let mut et = ThingTemplate::new("EV");
    et.add_kind_of(KindOf::Infantry);
    logic.objects.insert(vid, {
        let mut e = Object::new(et, vid, Team::GLA);
        e.set_position(glam::Vec3::new(15.0, 0.0, 0.0));
        e
    });
    logic.objects.get_mut(&id).unwrap().begin_guard_retaliate(
        vid,
        Some(glam::Vec3::ZERO),
        None,
        logic.timing.frame,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    // Kill victim
    if let Some(e) = logic.objects.get_mut(&vid) {
        e.status.destroyed = true;
        e.active_body_ledger.health.current = 0.0;
    }
    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    let o = &logic.objects[&id];
    // Victim dead near anchor → end_guard_retaliate → GuardingArea (anchor preserved)
    assert!(
        matches!(
            o.ai_state(),
            AIState::GuardingArea | AIState::Idle | AIState::Moving
        ),
        "got {:?}",
        o.ai_state()
    );
    assert!(o.guard_retaliate_victim().is_none() || matches!(o.ai_state(), AIState::Moving));
}

#[test]
fn friends_retaliate_against_nearby_aggressor() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = guard_test_world();
    // Human local player USA
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    logic.set_logical_retaliation_mode(0, true);
    // The original player's relationship map, not faction spelling, admits enemies.
    logic
        .roster.players
        .get_mut(&0)
        .unwrap()
        .set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    logic
        .roster.players
        .get_mut(&2)
        .unwrap()
        .set_map_relationship(0, game_engine::common::game_common::Relationship::Enemies);

    // Victim
    let mut vt = ThingTemplate::new("Vic");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(4401);
    let mut victim = guard_test_object(vt, vid, Team::USA);
    victim.set_position(glam::Vec3::new(0.0, 0.0, 0.0));
    victim.active_body_ledger.health.current = 100.0;
    victim.active_body_ledger.health.maximum = 100.0;
    logic.objects.insert(vid, victim);

    // Friend idle nearby
    let mut ft = ThingTemplate::new("Friend");
    ft.add_kind_of(KindOf::Infantry);
    ft.add_kind_of(KindOf::Attackable);
    let fid = ObjectId(4402);
    let mut friend = guard_test_object(ft, fid, Team::USA);
    friend.set_position(glam::Vec3::new(30.0, 0.0, 0.0));
    friend.set_ai_state(
        AIState::Idle,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    crate::fixture_content::arm_with_stats(
        &mut friend,
        crate::game_logic::Weapon {
            range: 100.0,
            damage: 10.0,
            ..Default::default()
        },
    );
    logic.objects.insert(fid, friend);

    // Enemy damager within max retaliate distance
    let mut et = ThingTemplate::new("Aggr");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(4403);
    let mut enemy = guard_test_object(et, eid, Team::GLA);
    enemy.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    enemy.active_body_ledger.health.current = 100.0;
    enemy.active_body_ledger.health.maximum = 100.0;
    logic.objects.insert(eid, enemy);

    let n = logic.try_friends_retaliate(vid, eid);
    assert!(n >= 1, "friend should retaliate, got {n}");
    let f = &logic.objects[&fid];
    assert_eq!(f.targeting.target, Some(eid));
    assert_eq!(f.ai_state(), AIState::GuardRetaliating);
    assert_eq!(f.guard_retaliate_victim(), Some(eid));
    assert!(f.guard_retaliate_anchor().is_some());
}

#[test]
fn friends_retaliate_skipped_when_mode_off() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = guard_test_world();
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    // mode off
    let mut vt = ThingTemplate::new("Vic2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(4411);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let mut ft = ThingTemplate::new("Fr2");
    ft.add_kind_of(KindOf::Infantry);
    ft.add_kind_of(KindOf::Attackable);
    let fid = ObjectId(4412);
    logic.objects.insert(fid, {
        let mut o = guard_test_object(ft, fid, Team::USA);
        o.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
        o.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 80.0,
                ..Default::default()
            },
        );
        o
    });
    let mut et = ThingTemplate::new("En2");
    et.add_kind_of(KindOf::Infantry);
    let eid = ObjectId(4413);
    logic.objects.insert(eid, {
        let mut o = Object::new(et, eid, Team::China);
        o.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
        o
    });
    assert_eq!(logic.try_friends_retaliate(vid, eid), 0);
    assert!(logic.objects[&fid].targeting.target.is_none());
}

#[test]
fn guard_idle_acquire_uses_inner_not_outer() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = guard_test_world();
    let mut gt = ThingTemplate::new("InnerGuard");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(6101);
    let mut g = guard_test_object(gt, gid, Team::China);
    g.set_position(glam::Vec3::ZERO);
    g.set_guard_position_data(Some(glam::Vec3::ZERO));
    g.sensors.vision.vision_range = 100.0;
    arm_guard(&mut g);
    g.set_ai_state(
        AIState::GuardingArea,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(gid, g);

    let (inner, outer) = logic.host_std_guard_ranges(gid);
    assert!(outer > inner && inner > 0.0, "inner={inner} outer={outer}");
    let mid = (inner + outer) * 0.5;

    let mut et = ThingTemplate::new("OuterRing");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(6102);
    let mut e = Object::new(et, eid, Team::USA);
    e.set_position(glam::Vec3::new(mid, 0.0, 0.0));
    logic.objects.insert(eid, e);

    let _ = logic.update_support_states(&[gid, eid], 1.0 / 30.0);
    assert!(
        logic.objects[&gid].targeting.target.is_none(),
        "Normal guard must not acquire between inner and outer"
    );
}

#[test]
fn guarding_object_flying_only_skips_ground() {
    use crate::game_logic::{AIState, GuardMode, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = guard_test_world();
    let mut ht = ThingTemplate::new("AAGuard");
    ht.add_kind_of(KindOf::Infantry);
    ht.add_kind_of(KindOf::Attackable);
    let hid = ObjectId(6110);
    let mut h = guard_test_object(ht, hid, Team::USA);
    h.set_position(glam::Vec3::ZERO);
    h.sensors.vision.vision_range = 200.0;
    arm_guard(&mut h);
    h.orders.guard_mode = GuardMode::FlyingUnitsOnly;
    h.set_ai_state(
        AIState::GuardingObject,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(hid, h);

    let mut bt = ThingTemplate::new("Convoy");
    bt.add_kind_of(KindOf::Vehicle);
    bt.add_kind_of(KindOf::Attackable);
    let bid = ObjectId(6111);
    let mut b = Object::new(bt, bid, Team::USA);
    b.set_position(glam::Vec3::ZERO);
    logic.objects.insert(bid, b);
    logic
        .objects
        .get_mut(&hid)
        .unwrap()
        .set_guard_target_data(Some(bid));

    let mut gt = ThingTemplate::new("Tank");
    gt.add_kind_of(KindOf::Vehicle);
    gt.add_kind_of(KindOf::Attackable);
    let tid = ObjectId(6112);
    let mut tank = Object::new(gt, tid, Team::GLA);
    tank.set_position(glam::Vec3::new(30.0, 0.0, 0.0));
    logic.objects.insert(tid, tank);

    let mut at = ThingTemplate::new("Raptor");
    // Retail aircraft author KINDOF_VEHICLE as well; a bare-Aircraft victim
    // yields a zero victim anti-mask (WeaponSet.cpp:347-390) and no shot is
    // ever legal — C++-exact fail-closed.
    at.add_kind_of(KindOf::Aircraft);
    at.add_kind_of(KindOf::Vehicle);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(6113);
    let mut air = Object::new(at, aid, Team::GLA);
    air.set_position(glam::Vec3::new(80.0, 20.0, 0.0));
    air.status.airborne_target = true;
    logic.objects.insert(aid, air);

    mark_guard_scan_due(&mut logic, hid);
    let _ = logic.update_support_states(&[hid, bid, tid, aid], 1.0 / 30.0);
    assert_eq!(
        logic.objects[&hid].targeting.target,
        Some(aid),
        "FlyingUnitsOnly object guard must ignore the closer tank"
    );
}

#[test]
fn guard_area_polygon_rejects_outside_and_covers_far_corner() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    use game_engine::common::ascii_string::AsciiString;
    use glam::IVec3 as ICoord3D;
    use game_engine::polygon_trigger::PolygonTrigger;

    let trigger = PolygonTrigger::new(
        6120,
        AsciiString::from("Wave21GuardAreaPoly"),
        vec![
            // Shifted x-200 so every coordinate sits inside the 512x512
            // default world (PartitionFilterSameMapStatus, AIGuard.cpp:204).
            ICoord3D::new(-200, 0, 0),
            ICoord3D::new(200, 0, 0),
            ICoord3D::new(200, 40, 0),
            ICoord3D::new(-200, 40, 0),
        ],
    );
    let mut logic = guard_test_world();
    logic
        .host_trigger_world
        .lock()
        .expect("owned guard geometry")
        .set_trigger_areas(&[trigger]);
    let mut gt = ThingTemplate::new("PolyGuard");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(6121);
    let mut g = guard_test_object(gt, gid, Team::China);
    g.set_position(glam::Vec3::new(0.0, 0.0, 20.0));
    g.set_guard_position_data(Some(glam::Vec3::new(0.0, 0.0, 20.0)));
    g.set_guard_area_trigger(Some("Wave21GuardAreaPoly".into()));
    g.sensors.vision.vision_range = 100.0;
    arm_guard(&mut g);
    g.set_ai_state(
        AIState::GuardingArea,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(gid, g);

    let mut ot = ThingTemplate::new("OutsidePoly");
    ot.add_kind_of(KindOf::Infantry);
    ot.add_kind_of(KindOf::Attackable);
    let oid = ObjectId(6122);
    let mut outside = Object::new(ot, oid, Team::USA);
    outside.set_position(glam::Vec3::new(0.0, 0.0, 150.0));
    logic.objects.insert(oid, outside);

    mark_guard_scan_due(&mut logic, gid);
    let _ = logic.update_support_states(&[gid, oid], 1.0 / 30.0);
    assert!(
        logic.objects[&gid].targeting.target.is_none(),
        "enemy outside the polygon must not be acquired"
    );

    let mut it = ThingTemplate::new("InsideCorner");
    it.add_kind_of(KindOf::Infantry);
    it.add_kind_of(KindOf::Attackable);
    let iid = ObjectId(6123);
    let mut inside = Object::new(it, iid, Team::USA);
    inside.set_position(glam::Vec3::new(180.0, 0.0, 20.0));
    logic.objects.insert(iid, inside);

    logic.timing.frame += 1; // A second ordinary state update is a new logic frame.
    mark_guard_scan_due(&mut logic, gid);
    let _ = logic.update_support_states(&[gid, oid, iid], 1.0 / 30.0);
    assert_eq!(
        logic.objects[&gid].targeting.target,
        Some(iid),
        "far polygon corner must be covered"
    );
}
