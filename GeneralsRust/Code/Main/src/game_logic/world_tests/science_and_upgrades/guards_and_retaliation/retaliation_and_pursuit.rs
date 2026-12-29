use super::*;

#[test]
fn guard_retaliate_chase_gives_up_on_timer() {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    use crate::game_logic::{
        AIState, GUARD_CHASE_PHASE_RETALIATE, KindOf, Object, ObjectId, Team, ThingTemplate,
    };
    let mut logic = guard_test_world();
    let mut t = ThingTemplate::new("ChaseGiver");
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Attackable);
    let id = ObjectId(6130);
    let mut o = guard_test_object(t, id, Team::USA);
    o.set_position(glam::Vec3::ZERO);
    o.sensors.vision.vision_range = 100.0;
    arm_guard(&mut o);
    logic.objects.insert(id, o);

    let vid = ObjectId(6131);
    let mut et = ThingTemplate::new("ChaseVictim");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    logic.objects.insert(vid, {
        let mut e = Object::new(et, vid, Team::GLA);
        e.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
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
    assert_eq!(
        logic.objects[&id].guard_chase_phase(),
        GUARD_CHASE_PHASE_RETALIATE
    );

    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    let give = logic.objects[&id].guard_chase_give_up_frame().unwrap();
    assert!(give > 0, "first tick must stamp give-up frame");
    assert_eq!(logic.objects[&id].guard_retaliate_victim(), Some(vid));

    logic.timing.frame = give;
    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    let o = &logic.objects[&id];
    assert!(
        o.guard_retaliate_victim().is_none(),
        "timer must drop the live victim"
    );
    assert!(
        matches!(
            o.ai_state(),
            AIState::GuardingArea | AIState::Idle | AIState::Moving
        ),
        "got {:?}",
        o.ai_state()
    );
}

#[test]
fn guard_retaliate_inner_scan_allows_base_defense() {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    let mut logic = guard_test_world();
    logic.add_player(Player::new(0, Team::USA, "Human", true));

    let mut t = ThingTemplate::new("Retaliator");
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Attackable);
    let id = ObjectId(6140);
    let mut o = guard_test_object(t, id, Team::USA);
    o.set_position(glam::Vec3::ZERO);
    o.owner_player_id = Some(0);
    o.sensors.vision.vision_range = 200.0;
    arm_guard(&mut o);
    logic.objects.insert(id, o);

    let vid = ObjectId(6141);
    let mut vt = ThingTemplate::new("DeadAggr");
    vt.add_kind_of(KindOf::Infantry);
    logic.objects.insert(vid, {
        let mut e = Object::new(vt, vid, Team::GLA);
        e.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
        e
    });

    let mut wt = ThingTemplate::new("Warehouse");
    wt.add_kind_of(KindOf::Structure);
    wt.add_kind_of(KindOf::Attackable);
    let wid = ObjectId(6142);
    let mut warehouse = Object::new(wt, wid, Team::GLA);
    warehouse.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
    logic.objects.insert(wid, warehouse);

    let mut pt = ThingTemplate::new("Patriot");
    pt.add_kind_of(KindOf::Structure);
    pt.add_kind_of(KindOf::FSBaseDefense);
    pt.add_kind_of(KindOf::Attackable);
    let pid = ObjectId(6143);
    let mut patriot = Object::new(pt, pid, Team::GLA);
    patriot.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
    logic.objects.insert(pid, patriot);

    logic.objects.get_mut(&id).unwrap().begin_guard_retaliate(
        vid,
        Some(glam::Vec3::ZERO),
        None,
        logic.timing.frame,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.get_mut(&vid).unwrap().status.destroyed = true;
    logic.objects.get_mut(&vid).unwrap().active_body_ledger.health.current = 0.0;
    mark_guard_scan_due(&mut logic, id);
    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    assert_eq!(
        logic.objects[&id].guard_retaliate_victim(),
        Some(pid),
        "human retaliate rescan must pick Patriot, not warehouse"
    );
}

#[test]
fn guard_retaliate_computer_scan_allows_any_enemy_structure() {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    use crate::game_logic::{KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    let mut logic = guard_test_world();
    logic.add_player(Player::new(1, Team::China, "AI", false));

    let mut t = ThingTemplate::new("AiRet");
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Attackable);
    let id = ObjectId(6150);
    let mut o = guard_test_object(t, id, Team::China);
    o.set_position(glam::Vec3::ZERO);
    o.owner_player_id = Some(1);
    o.sensors.vision.vision_range = 200.0;
    arm_guard(&mut o);
    logic.objects.insert(id, o);

    let vid = ObjectId(6151);
    let mut vt = ThingTemplate::new("Dead2");
    vt.add_kind_of(KindOf::Infantry);
    logic.objects.insert(vid, {
        let mut e = Object::new(vt, vid, Team::USA);
        e.set_position(glam::Vec3::new(8.0, 0.0, 0.0));
        e
    });

    let mut wt = ThingTemplate::new("Warfact");
    wt.add_kind_of(KindOf::Structure);
    wt.add_kind_of(KindOf::Attackable);
    let wid = ObjectId(6152);
    let mut warehouse = Object::new(wt, wid, Team::USA);
    warehouse.set_position(glam::Vec3::new(25.0, 0.0, 0.0));
    logic.objects.insert(wid, warehouse);

    logic.objects.get_mut(&id).unwrap().begin_guard_retaliate(
        vid,
        Some(glam::Vec3::ZERO),
        None,
        logic.timing.frame,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.get_mut(&vid).unwrap().status.destroyed = true;
    logic.objects.get_mut(&vid).unwrap().active_body_ledger.health.current = 0.0;
    mark_guard_scan_due(&mut logic, id);
    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    assert_eq!(
        logic.objects[&id].guard_retaliate_victim(),
        Some(wid),
        "computer retaliate rescan must acquire enemy structures"
    );
}

#[test]
fn host_guardee_follow_is_per_axis_two_cells_not_inner_radius() {
    use crate::game_logic::host_repair::PATHFIND_CELL_SIZE_F;
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};

    // C++ AIGuard.cpp:722-730 — 2.5 cells on X (25wu) is still well inside
    // inner vision (~80+). Pre-fix live only followed when farther than inner.

    let mut logic = guard_test_world();
    let mut gt = ThingTemplate::new("RangerFollow");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(6201);
    let mut g = guard_test_object(gt, gid, Team::USA);
    g.set_position(glam::Vec3::ZERO);
    g.sensors.vision.vision_range = 200.0;
    // C++ AIGuardReturnState::onEnter pre-adjusts only when
    // isDoingGroundMovement, which needs a current locomotor (AIUpdate.cpp:2352).
    g.motion.locomotor.cur_locomotor_name = Some(crate::game_logic::BASIC_HUMAN_LOCOMOTOR.to_string());
    g.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    arm_guard(&mut g);
    g.set_ai_state(
        AIState::GuardingObject,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(gid, g);

    let mut ct = ThingTemplate::new("CrusaderFollow");
    ct.add_kind_of(KindOf::Vehicle);
    ct.add_kind_of(KindOf::Attackable);
    let cid = ObjectId(6202);
    let mut crusader = Object::new(ct, cid, Team::USA);
    crusader.set_position(glam::Vec3::ZERO);
    logic.objects.insert(cid, crusader);
    logic
        .objects
        .get_mut(&gid)
        .unwrap()
        .set_guard_target_data(Some(cid));

    let now = logic.timing.frame;
    let runtime = logic.unit_ai_runtime_mut(gid).unwrap();
    runtime.set_guard_phase(Some(
        generals_sim::object::ai::GuardPhase::Idle,
    ));
    runtime.set_guard_scan_deadline(Some(now));
    let _ = logic.update_support_states(&[gid, cid], 1.0 / 30.0);
    assert!(
        logic.objects[&gid].movement.target_position.is_none(),
        "first idle tick only stamps m_guardeePos"
    );

    logic.set_fixture_object_position(cid, glam::Vec3::new(PATHFIND_CELL_SIZE_F * 2.5, 0.0, 0.0));
    logic.timing.frame = logic.host_guard_enemy_scan_rate();
    mark_guard_scan_due(&mut logic, gid);
    let guardee_pos = logic.objects[&cid].get_position();
    let _ = logic.update_support_states(&[gid, cid], 1.0 / 30.0);
    let dest = logic.objects[&gid].movement.target_position;
    // C++ AIGuardReturnState::onEnter (AIGuard.cpp:602-626) paths toward the
    // guardee even while it is still inside inner vision; the solver-adjusted
    // goal cell is pathfinder internals, so the oracle is "a move was issued
    // toward the guardee", not an exact coordinate.
    let own_pos = logic.objects[&gid].get_position();
    assert!(
        dest.is_some_and(|p| (p - guardee_pos).length() < (own_pos - guardee_pos).length()),
        "2.5-cell guardee walk must path toward the guardee even while still inside inner vision; dest={dest:?}"
    );
}

#[test]
fn inner_guard_attack_switches_to_new_last_attacker() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    const INNER: GuardChasePhase = GuardChasePhase::Inner;
    const AGGRESSOR: GuardChasePhase = GuardChasePhase::Aggressor;

    let mut logic = guard_test_world();
    let mut gt = ThingTemplate::new("InnerSwitch");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(6210);
    let mut g = guard_test_object(gt, gid, Team::USA);
    g.set_position(glam::Vec3::ZERO);
    g.set_guard_position_data(Some(glam::Vec3::ZERO));
    g.orders.guard_radius = 200.0;
    g.sensors.vision.vision_range = 200.0;
    arm_guard(&mut g);
    g.set_ai_state(
        AIState::Attacking,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    g.targeting.target = Some(ObjectId(6211));
    g.set_guard_chase_phase(INNER);
    g.status.attacking = true;
    logic.objects.insert(gid, g);

    let mut at = ThingTemplate::new("EnemyA");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(6211);
    let mut a = Object::new(at, aid, Team::GLA);
    a.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
    logic.objects.insert(aid, a);

    let mut bt = ThingTemplate::new("EnemyB");
    bt.add_kind_of(KindOf::Infantry);
    bt.add_kind_of(KindOf::Attackable);
    let bid = ObjectId(6212);
    let mut b = Object::new(bt, bid, Team::GLA);
    b.set_position(glam::Vec3::new(25.0, 0.0, 0.0));
    logic.objects.insert(bid, b);

    logic.objects.get_mut(&gid).unwrap().condition.damage.last_damage_source = Some(bid);
    let _ = logic.update_support_states(&[gid, aid, bid], 1.0 / 30.0);
    let g = &logic.objects[&gid];
    assert_eq!(
        g.targeting.target,
        Some(bid),
        "INNER attack must switch to new last attacker"
    );
    assert_eq!(
        g.guard_chase_phase(),
        AGGRESSOR,
        "switch must enter AttackAggressor, not stay INNER"
    );
}

#[test]
fn guard_idle_acquire_uses_scan_rate_cadence() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};

    let mut logic = guard_test_world();
    let mut gt = ThingTemplate::new("ScanCadence");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(6220);
    let mut g = guard_test_object(gt, gid, Team::China);
    g.set_position(glam::Vec3::ZERO);
    g.set_guard_position_data(Some(glam::Vec3::ZERO));
    g.sensors.vision.vision_range = 200.0;
    arm_guard(&mut g);
    g.set_ai_state(
        AIState::GuardingArea,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(gid, g);

    let mut et = ThingTemplate::new("ScanPrey");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(6221);
    let mut e = Object::new(et, eid, Team::USA);
    e.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
    logic.objects.insert(eid, e);

    let rate = logic.host_guard_enemy_scan_rate().max(1);
    let scan_deadline = logic.timing.frame.saturating_add(rate);
    logic
        .unit_ai_runtime_mut(gid)
        .expect("unit")
        .set_guard_scan_deadline(Some(scan_deadline));
    let _ = logic.update_support_states(&[gid, eid], 1.0 / 30.0);
    assert!(
        logic.objects[&gid].targeting.target.is_none(),
        "idle must not acquire before GuardEnemyScanRate"
    );

    logic.timing.frame = logic.timing.frame.saturating_add(rate);
    mark_guard_scan_due(&mut logic, gid);
    let _ = logic.update_support_states(&[gid, eid], 1.0 / 30.0);
    assert_eq!(
        logic.objects[&gid].targeting.target,
        Some(eid),
        "idle acquire must fire when scan time is due"
    );

    // Return to idle; same-frame rescan must wait the rate.
    {
        let g = logic.objects.get_mut(&gid).unwrap();
        g.targeting.target = None;
        g.status.attacking = false;
        g.clear_guard_chase();
        g.set_ai_state(
            AIState::GuardingArea,
            logic.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        g.condition.damage.last_damage_source = None;
    }
    let _ = logic.update_support_states(&[gid, eid], 1.0 / 30.0);
    assert!(
        logic.objects[&gid].targeting.target.is_none(),
        "second idle look in the same frame must wait GuardEnemyScanRate"
    );
}

#[test]
fn end_guard_chase_attack_clears_team_attack_common_target() {
    // C++ AIGuardInnerState::onExit / AttackAggressor::onExit:
    // getTeam()->setTeamTargetObject(NULL) so the next lookForInnerTarget
    // re-scans instead of re-pulling the same kite.
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    const INNER: GuardChasePhase = GuardChasePhase::Inner;

    let mut logic = guard_test_world();
    logic.add_player(Player::new(1, Team::China, "China AI", false));

    let mut gt = ThingTemplate::new("W26ChaseClear");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(6301);
    let mut g = guard_test_object(gt, gid, Team::China);
    g.set_position(glam::Vec3::ZERO);
    g.set_guard_position_data(Some(glam::Vec3::ZERO));
    g.sensors.vision.vision_range = 200.0;
    arm_guard(&mut g);
    g.set_ai_state(
        AIState::Attacking,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    g.set_guard_chase_phase(INNER);
    g.status.attacking = true;
    g.owner_player_id = Some(1);
    g.identity.team_instance_name = "China_GuardSquad".into();
    logic.objects.insert(gid, g);

    let mut et = ThingTemplate::new("W26Kite");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(6302);
    let mut e = Object::new(et, eid, Team::USA);
    e.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
    logic.objects.insert(eid, e);

    logic.objects.get_mut(&gid).unwrap().targeting.target = Some(eid);
    logic.bind_common_target_fixture(gid, "China_GuardSquad");
    logic.set_fixture_common_target(gid, eid);

    // Authored AI outer range is 200 * 2.2 * 1.5 = 660.
    // Victim left the outer ring: chase-exit must drop the shared victim.
    logic.set_fixture_object_position(eid, glam::Vec3::new(800.0, 0.0, 0.0));
    let _ = logic.update_support_states(&[gid, eid], 1.0 / 30.0);
    assert!(
        logic.fixture_common_target(gid).is_none(),
        "inner/aggressor exit must setTeamTargetObject(NULL)"
    );
}

#[test]
fn retaliate_chase_exit_clears_team_attack_common_target() {
    // C++ AIGuardRetaliateInner/Aggressor onExit: setTeamTargetObject(NULL).
    use crate::game_logic::{
        AIState, GUARD_CHASE_PHASE_RETALIATE, KindOf, Object, ObjectId, Player, Team, ThingTemplate,
    };

    let mut logic = guard_test_world();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));

    let mut gt = ThingTemplate::new("W26RetClear");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(6310);
    let mut g = guard_test_object(gt, gid, Team::USA);
    g.set_position(glam::Vec3::ZERO);
    g.sensors.vision.vision_range = 200.0;
    arm_guard(&mut g);
    g.owner_player_id = Some(1);
    g.identity.team_instance_name = "USA_RetSquad".into();
    logic.objects.insert(gid, g);

    let mut et = ThingTemplate::new("W26RetKite");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(6311);
    let mut e = Object::new(et, eid, Team::GLA);
    e.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
    logic.objects.insert(eid, e);

    {
        let o = logic.objects.get_mut(&gid).unwrap();
        o.begin_guard_retaliate(
            eid,
            Some(glam::Vec3::ZERO),
            None,
            logic.timing.frame,
            &mut logic.events.attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_guard_chase_phase(GUARD_CHASE_PHASE_RETALIATE);
        o.set_guard_chase_give_up_frame(Some(1));
        o.targeting.target = Some(eid);
    }
    logic.timing.frame = 10;
    logic.bind_common_target_fixture(gid, "USA_RetSquad");
    logic.set_fixture_common_target(gid, eid);

    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    assert!(
        logic.fixture_common_target(gid).is_none(),
        "retaliate chase-exit must setTeamTargetObject(NULL)"
    );
}

#[test]
fn guarding_object_prefers_team_attack_common_target() {
    // C++ lookForInnerTarget returns getTeamTargetObject first for Guard Object
    // as well as Area. A squad guarding a dozer must focus-fire the shared victim.
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Player, Team, ThingTemplate};

    let mut logic = guard_test_world();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));

    let mut gt = ThingTemplate::new("W26ObjGuard");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(6320);
    let mut g = guard_test_object(gt, gid, Team::USA);
    g.set_position(glam::Vec3::ZERO);
    g.sensors.vision.vision_range = 200.0;
    arm_guard(&mut g);
    g.set_ai_state(
        AIState::GuardingObject,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    g.owner_player_id = Some(1);
    g.identity.team_instance_name = "USA_DozerGuard".into();
    logic.objects.insert(gid, g);

    let mut dt = ThingTemplate::new("W26Dozer");
    dt.add_kind_of(KindOf::Vehicle);
    dt.add_kind_of(KindOf::Dozer);
    dt.add_kind_of(KindOf::Attackable);
    let did = ObjectId(6321);
    let mut d = Object::new(dt, did, Team::USA);
    d.set_position(glam::Vec3::ZERO);
    logic.objects.insert(did, d);
    logic
        .objects
        .get_mut(&gid)
        .unwrap()
        .set_guard_target_data(Some(did));

    let mut close_t = ThingTemplate::new("W26CloseEnemy");
    close_t.add_kind_of(KindOf::Infantry);
    close_t.add_kind_of(KindOf::Attackable);
    let close_id = ObjectId(6322);
    let mut close = Object::new(close_t, close_id, Team::GLA);
    close.set_position(glam::Vec3::new(15.0, 0.0, 0.0));
    logic.objects.insert(close_id, close);

    let mut team_t = ThingTemplate::new("W26TeamVictim");
    team_t.add_kind_of(KindOf::Infantry);
    team_t.add_kind_of(KindOf::Attackable);
    let team_id = ObjectId(6323);
    let mut team_v = Object::new(team_t, team_id, Team::GLA);
    team_v.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    logic.objects.insert(team_id, team_v);

    logic.bind_common_target_fixture(gid, "USA_DozerGuard");
    logic.set_fixture_common_target(gid, team_id);
    mark_guard_scan_due(&mut logic, gid);
    let _ = logic.update_support_states(&[gid, did, close_id, team_id], 1.0 / 30.0);
    assert_eq!(
        logic.objects[&gid].targeting.target,
        Some(team_id),
        "GuardingObject must prefer team attackCommonTarget over closer scan"
    );
}

#[test]
fn enter_guard_inner_scan_requires_can_enter_object() {
    // C++ PartitionFilterPossibleToEnter + ALLOW_NEUTRAL: closest *enterable*
    // Neutral wins. A closer civilian/prop must not beat a garrison building.
    use crate::game_logic::{
        ContainAdmission, ContainModuleKind, ContainModuleMetadata, KindOf, Object, ObjectId, Team,
        ThingTemplate,
    };

    let mut logic = guard_test_world();
    let mut ht = ThingTemplate::new("W26Terrorist");
    ht.add_kind_of(KindOf::Infantry);
    ht.add_kind_of(KindOf::Attackable);
    ht.ai.enter_guard = true;
    ht.transport.transport_slot_count = Some(1);
    let hid = ObjectId(6330);
    let mut h = guard_test_object(ht, hid, Team::GLA);
    h.set_position(glam::Vec3::ZERO);
    h.sensors.vision.vision_range = 200.0;
    logic.objects.insert(hid, h);

    let mut civ_t = ThingTemplate::new("W26Civilian");
    civ_t.add_kind_of(KindOf::Infantry);
    let civ_id = ObjectId(6331);
    let mut civ = Object::new(civ_t, civ_id, Team::Neutral);
    civ.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
    logic.objects.insert(civ_id, civ);

    let mut bunk_t = ThingTemplate::new("W26NeutralBunker");
    bunk_t.add_kind_of(KindOf::Structure);
    bunk_t.add_kind_of(KindOf::Attackable);
    bunk_t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(5),
        admission: ContainAdmission::InfantryOnly,
        allow_allies_inside: true,
        allow_enemies_inside: true,
        allow_neutral_inside: true,
        ..ContainModuleMetadata::default()
    };
    let bunk_id = ObjectId(6332);
    let mut bunk = Object::new(bunk_t, bunk_id, Team::Neutral);
    bunk.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
    if let Some(bd) = bunk.work.building_data.as_mut() {
        bd.max_garrison = 5;
    } else {
        let mut bd = crate::game_logic::BuildingData::new(crate::game_logic::BuildingType::Bunker);
        bd.max_garrison = 5;
        bunk.work.building_data = Some(Box::new(bd));
    }
    logic.objects.insert(bunk_id, bunk);

    assert!(
        logic.can_unit_enter_normal_target(hid, bunk_id),
        "bunker must be enterable"
    );
    assert!(
        !logic.can_unit_enter_normal_target(hid, civ_id),
        "civilian must not be enterable"
    );

    let found = logic.scan_guard_inner_target_for_test(
        hid,
        Team::GLA,
        glam::Vec3::ZERO,
        200.0,
        false,
        true,
        false,
        None,
    );
    assert_eq!(
        found,
        Some(bunk_id),
        "EnterGuard scan must pick closest enterable Neutral, not closer civilian"
    );
}

#[test]
fn area_guard_outer_chase_uses_polygon_radius() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    use game_engine::common::ascii_string::AsciiString;
    use glam::IVec3 as ICoord3D;
    use game_engine::polygon_trigger::PolygonTrigger;

    let trigger = PolygonTrigger::new(
        6300,
        AsciiString::from("Wave26GuardOuterPoly"),
        vec![
            ICoord3D::new(0, 0, 0),
            ICoord3D::new(600, 0, 0),
            ICoord3D::new(600, 600, 0),
            ICoord3D::new(0, 600, 0),
        ],
    );
    let poly_r = trigger.get_radius();
    let mut logic = guard_test_world();
    logic
        .host_trigger_world
        .lock()
        .expect("owned guard geometry")
        .set_trigger_areas(&[trigger]);
    let mut gt = ThingTemplate::new("PolyOuterGuard");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(6301);
    let mut g = guard_test_object(gt, gid, Team::China);
    let center = glam::Vec3::new(300.0, 0.0, 300.0);
    g.set_position(center);
    g.set_guard_position_data(Some(center));
    g.set_guard_area_trigger(Some("Wave26GuardOuterPoly".into()));
    g.sensors.vision.vision_range = 100.0;
    arm_guard(&mut g);
    g.set_ai_state(
        AIState::Attacking,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    g.set_guard_chase_phase(GuardChasePhase::Outer); // OUTER
    g.set_guard_chase_give_up_frame(Some(logic.timing.frame.saturating_add(10_000)));
    g.status.attacking = true;
    logic.objects.insert(gid, g);

    let (inner, outer) = logic.host_std_guard_ranges(gid);
    assert!(
        poly_r > outer && outer > 0.0,
        "polygon radius {poly_r} must exceed vision outer {outer}"
    );
    let mid = (outer + poly_r) * 0.5;
    assert!(mid > inner, "chase sample must sit outside inner {inner}");

    let mut et = ThingTemplate::new("PolyOuterPrey");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(6302);
    let mut e = Object::new(et, eid, Team::USA);
    e.set_position(glam::Vec3::new(center.x + mid, 0.0, center.z));
    logic.objects.insert(eid, e);
    logic.objects.get_mut(&gid).unwrap().targeting.target = Some(eid);

    let _ = logic.update_support_states(&[gid, eid], 1.0 / 30.0);
    assert_eq!(
        logic.objects[&gid].targeting.target,
        Some(eid),
        "area-guard outer must keep a victim inside polygon radius ({poly_r}) even past vision ({outer})"
    );
}

#[test]
fn guard_retaliate_scan_victim_uses_inner_1_5x_not_aggressor() {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = guard_test_world();
    let mut t = ThingTemplate::new("ScanLeash");
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Attackable);
    let id = ObjectId(6310);
    let mut o = guard_test_object(t, id, Team::USA);
    o.set_position(glam::Vec3::ZERO);
    o.sensors.vision.vision_range = 180.0;
    arm_guard(&mut o);
    logic.objects.insert(id, o);

    let (inner, outer) = logic.host_std_guard_ranges(id);
    assert!(inner > 0.0 && outer > 0.0);
    let inner_1_5 = 1.5 * inner;
    let aggressor = outer + inner;
    assert!(
        aggressor > inner_1_5,
        "aggressor {aggressor} must exceed 1.5x inner {inner_1_5}"
    );
    let between = (inner_1_5 + aggressor) * 0.5;

    let vid = ObjectId(6311);
    let mut vt = ThingTemplate::new("DeadAggr26");
    vt.add_kind_of(KindOf::Infantry);
    logic.objects.insert(vid, {
        let mut e = Object::new(vt, vid, Team::GLA);
        e.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
        e
    });

    let sid = ObjectId(6312);
    let mut st = ThingTemplate::new("ScanPrey26");
    st.add_kind_of(KindOf::Infantry);
    st.add_kind_of(KindOf::Attackable);
    logic.objects.insert(sid, {
        let mut e = Object::new(st, sid, Team::GLA);
        e.set_position(glam::Vec3::new(between, 0.0, 0.0));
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
    logic.objects.get_mut(&vid).unwrap().status.destroyed = true;
    logic.objects.get_mut(&vid).unwrap().active_body_ledger.health.current = 0.0;
    // Place the scan victim inside acquire (inner) so lookForInner finds it,
    // then walk it out to the 1.5x..aggressor band.
    logic.set_fixture_object_position(sid, glam::Vec3::new(inner * 0.5, 0.0, 0.0));
    mark_guard_scan_due(&mut logic, id);
    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    assert_eq!(
        logic.objects[&id].guard_retaliate_victim(),
        Some(sid),
        "dead aggressor must re-acquire the scan victim"
    );
    assert_eq!(
        logic.objects[&id].guard_chase_phase(),
        GuardChasePhase::Inner,
        "scan re-acquire must enter Inner (no aggressor timer)"
    );
    assert_eq!(
        logic.objects[&id].guard_chase_give_up_frame(),
        None,
        "Inner scan victims are timer-free"
    );

    logic.set_fixture_object_position(sid, glam::Vec3::new(between, 0.0, 0.0));
    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    assert_eq!(
        logic.objects[&id].guard_chase_phase(),
        GuardChasePhase::Outer,
        "INNER leash fail must escalate to OUTER (C++ success AND failure → OUTER)"
    );
    assert_eq!(
        logic.objects[&id].guard_retaliate_victim(),
        Some(sid),
        "OUTER onEnter re-attacks the same nemesis"
    );
    assert!(
        logic.objects[&id]
            .guard_chase_give_up_frame()
            .is_some_and(|frame| frame > 0),
        "OUTER must stamp GuardChaseUnitsDuration"
    );

    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    assert!(
        logic.objects[&id].guard_retaliate_victim().is_none(),
        "scan victim past OUTER 0.67*(vision+std) must then drop"
    );
}

#[test]
fn guard_walks_back_to_post_after_chase() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = guard_test_world();
    let mut gt = ThingTemplate::new("ReturnGuard");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(6320);
    let mut g = guard_test_object(gt, gid, Team::China);
    g.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    g.set_guard_position_data(Some(glam::Vec3::ZERO));
    g.sensors.vision.vision_range = 200.0;
    arm_guard(&mut g);
    g.set_ai_state(
        AIState::Attacking,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    g.set_guard_chase_phase(GuardChasePhase::Inner);
    g.status.attacking = true;
    logic.objects.insert(gid, g);

    let eid = ObjectId(6321);
    let mut et = ThingTemplate::new("DeadInsideRing");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    logic.objects.insert(eid, {
        let mut e = Object::new(et, eid, Team::USA);
        e.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
        e.status.destroyed = true;
        e.active_body_ledger.health.current = 0.0;
        e
    });
    logic.objects.get_mut(&gid).unwrap().targeting.target = Some(eid);

    let (inner, _) = logic.host_std_guard_ranges(gid);
    assert!(50.0 < inner, "kill site must sit inside the inner ring");

    let _ = logic.update_support_states(&[gid, eid], 1.0 / 30.0);
    let g = &logic.objects[&gid];
    let dest = g
        .movement
        .target_position
        .or_else(|| g.movement.path.last().copied())
        .expect("return-to-post must issue a destination");
    assert!(
        dest.x.abs() < 15.0 && dest.z.abs() < 15.0,
        "must walk back to the post, got {dest:?}"
    );
    assert!(
        matches!(g.ai_state(), AIState::GuardingArea),
        "return must restore GuardingArea, got {:?}",
        g.ai_state()
    );
}

#[test]
fn without_pursuit_acquires_while_guarder_outside_ring() {
    use crate::game_logic::{AIState, GuardMode, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = guard_test_world();
    // This case authors a remote human guard: 180 * 1.1 = 198 < 250.
    logic.roster.players.get_mut(&1).unwrap().is_human = true;
    let mut gt = ThingTemplate::new("NoPursuitGuard");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(6330);
    let mut g = guard_test_object(gt, gid, Team::China);
    g.set_position(glam::Vec3::new(250.0, 0.0, 0.0));
    g.set_guard_position_data(Some(glam::Vec3::ZERO));
    g.orders.guard_mode = GuardMode::WithoutPursuit;
    g.sensors.vision.vision_range = 180.0;
    arm_guard(&mut g);
    g.set_ai_state(
        AIState::GuardingArea,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(gid, g);

    let (inner, _) = logic.host_std_guard_ranges(gid);
    assert!(250.0 > inner && inner > 20.0);

    let mut et = ThingTemplate::new("InsideRing");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(6331);
    let mut e = Object::new(et, eid, Team::USA);
    e.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
    logic.objects.insert(eid, e);

    mark_guard_scan_due(&mut logic, gid);
    let _ = logic.update_support_states(&[gid, eid], 1.0 / 30.0);
    assert_eq!(
        logic.objects[&gid].targeting.target,
        Some(eid),
        "WithoutPursuit must still acquire a target inside the ring while the guarder walks back"
    );
}

#[test]
fn guard_retaliate_outer_refreshes_timer_while_victim_in_std_guard() {
    // C++ AIGuardRetaliateOuterState::update: if goal is within stdGuardRange
    // of the center, m_attackGiveUpFrame = now + GuardChaseUnitsDuration.
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = guard_test_world();
    let mut t = ThingTemplate::new("OuterRefresh");
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Attackable);
    let id = ObjectId(6401);
    let mut o = guard_test_object(t, id, Team::USA);
    o.set_position(glam::Vec3::ZERO);
    o.sensors.vision.vision_range = 180.0;
    arm_guard(&mut o);
    logic.objects.insert(id, o);

    let vid = ObjectId(6402);
    let mut vt = ThingTemplate::new("OuterPrey");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    logic.objects.insert(vid, {
        let mut e = Object::new(vt, vid, Team::GLA);
        e.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
        e
    });

    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.begin_guard_retaliate(
            vid,
            Some(glam::Vec3::ZERO),
            None,
            logic.timing.frame,
            &mut logic.events.attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_guard_chase_phase(GuardChasePhase::Outer);
        o.set_guard_chase_give_up_frame(Some(logic.timing.frame.saturating_add(1)));
        o.targeting.target = Some(vid);
    }
    let frames = logic.host_guard_chase_unit_frames();
    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    assert_eq!(
        logic.objects[&id].guard_chase_give_up_frame(),
        Some(logic.timing.frame.wrapping_add(frames)),
        "OUTER must refresh give-up while the victim stays inside stdGuard"
    );
    assert_eq!(
        logic.objects[&id].guard_retaliate_victim(),
        Some(vid),
        "in-range OUTER victim must not be dropped"
    );
}
