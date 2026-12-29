use super::*;

#[test]
fn guard_retaliate_returns_to_guard_not_idle() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("GR3");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(4520);
    let mut o = Object::new(t, id, Team::USA);
    o.set_position(glam::Vec3::new(200.0, 0.0, 0.0));
    crate::fixture_content::arm_with_stats(
        &mut o,
        crate::game_logic::Weapon {
            range: 40.0,
            ..Default::default()
        },
    );
    o.set_guard_position_data(Some(glam::Vec3::ZERO));
    o.set_ai_state(
        AIState::GuardingArea,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(id, o);
    let vid = ObjectId(4521);
    let mut et = ThingTemplate::new("EV2");
    et.add_kind_of(KindOf::Infantry);
    logic.objects.insert(vid, {
        let mut e = Object::new(et, vid, Team::GLA);
        e.set_position(glam::Vec3::new(200.0, 0.0, 0.0));
        e
    });
    logic.objects.get_mut(&id).unwrap().begin_guard_retaliate(
        vid,
        Some(glam::Vec3::ZERO),
        None,
        logic.timing.frame,
        &mut logic.events.attack_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    if let Some(e) = logic.objects.get_mut(&vid) {
        e.status.destroyed = true;
        e.active_body_ledger.health.current = 0.0;
    }
    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    let o = &logic.objects[&id];
    assert_eq!(
        o.ai_state(),
        AIState::GuardRetaliating,
        "far from post after kill must RETURN inside retaliate, got {:?}",
        o.ai_state()
    );
    assert!(o.movement.target_position.is_some());
    // Arrive at post. C++ AIStates.cpp:701 defines AI_GUARD_RETALIATE's
    // success and failure successors as AI_IDLE; the machine does not
    // resume the previous guard root after returning.
    logic.set_fixture_object_position(id, glam::Vec3::ZERO);
    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    let o = &logic.objects[&id];
    assert_eq!(o.ai_state(), AIState::Idle);
}

#[test]
fn guarding_interrupts_to_last_attacker() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut gt = ThingTemplate::new("Guard");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(4701);
    let mut g = Object::new(gt, gid, Team::USA);
    g.set_position(glam::Vec3::ZERO);
    g.set_guard_position_data(Some(glam::Vec3::ZERO));
    g.orders.guard_radius = 80.0;
    g.sensors.vision.vision_range = 100.0;
    crate::fixture_content::arm_with_stats(
        &mut g,
        crate::game_logic::Weapon {
            range: 150.0,
            ..Default::default()
        },
    );
    g.set_ai_state(
        AIState::GuardingArea,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(gid, g);

    let mut et = ThingTemplate::new("Sniper");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(4702);
    let mut e = Object::new(et, eid, Team::GLA);
    e.set_position(glam::Vec3::new(250.0, 0.0, 0.0));
    crate::fixture_content::arm_with_stats(
        &mut e,
        crate::game_logic::Weapon {
            range: 300.0,
            ..Default::default()
        },
    );
    logic.objects.insert(eid, e);

    logic.objects.get_mut(&gid).unwrap().condition.damage.last_damage_source = Some(eid);
    let _ = logic.update_support_states(&[gid, eid], 1.0 / 30.0);
    let g = &logic.objects[&gid];
    assert_eq!(
        g.targeting.target,
        Some(eid),
        "guard must return fire at last attacker"
    );
}

#[test]
fn attack_move_picks_up_created_crate() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut ut = ThingTemplate::new("AtkMove");
    ut.add_kind_of(KindOf::Infantry);
    let uid = ObjectId(4640);
    let mut unit = Object::new(ut, uid, Team::China);
    unit.set_ai_state(
        AIState::AttackMoving,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.movement.max_speed = 8.0;
    unit.set_position(glam::Vec3::ZERO);
    logic.objects.insert(uid, unit);

    let ct = ThingTemplate::new("SupplyDropZoneCrate");
    let cid = ObjectId(4641);
    let mut crate_obj = Object::new(ct, cid, Team::Neutral);
    crate_obj.set_position(glam::Vec3::new(60.0, 0.0, 0.0));
    logic.objects.insert(cid, crate_obj);
    logic.economy.income.host_money_crates.register_supply_drop_crate(cid);

    assert!(logic.notify_unit_crate(uid, cid));
    assert!(logic.try_idle_crate_pickup(uid));
    let u = &logic.objects[&uid];
    assert_eq!(
        u.ai_state(),
        AIState::AttackMoving,
        "Attack-Move crate pickup must keep parent AI"
    );
    assert_eq!(u.motion.navigation.requested_victim_id, Some(cid));
}

/// C++ ExperienceTracker.cpp:65-78 `setMinVeterancyLevel`: no-op when already
/// at or above the level (no XP seeding); on promotion XP is *assigned* the
/// template minimum for the new level. Limits: standalone Object, no world tick.
#[test]
fn set_min_veterancy_level_matches_cpp_noop_and_assignment() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut t = ThingTemplate::new("MinVetProbe");
    t.veterancy.veterancy_xp_thresholds = [40.0, 90.0, 170.0];
    let thresholds = t.veterancy.veterancy_xp_thresholds;
    let mut o = Object::new(t, ObjectId(6200), Team::USA);
    o.veterancy.experience.level = VeterancyLevel::Veteran;
    o.veterancy.experience.current = 1.0;
    let changed = o.set_min_veterancy_level(
        VeterancyLevel::Veteran,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        &mut crate::game_logic::VeterancyFeedback::standalone(),
    );
    assert!(!changed);
    assert_eq!(
        o.veterancy.experience.current, 1.0,
        "C++ does not seed XP when level is unchanged"
    );

    o.veterancy.experience.level = VeterancyLevel::Rookie;
    o.veterancy.experience.current = thresholds[2] + 500.0;
    assert!(o.set_min_veterancy_level(
        VeterancyLevel::Elite,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        &mut crate::game_logic::VeterancyFeedback::standalone(),
    ));
    assert_eq!(o.veterancy.experience.level, VeterancyLevel::Elite);
    assert_eq!(
        o.veterancy.experience.current, thresholds[1],
        "C++ assigns getExperienceRequired(newLevel)"
    );
}

#[test]
fn death_start_loss_notification_is_not_replayed_at_physical_retirement() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "Enemy", false));
    let mut template = ThingTemplate::new("DeathStartRanger");
    template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert("DeathStartRanger".into(), template);
    let id = logic
        .create_object("DeathStartRanger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");

    logic
        .mark_object_for_destruction(id, Some(Team::GLA))
        .expect("death start");
    assert_eq!(logic.special_ops.unit_abilities.saboteur.eva_unit_lost, 1);
    assert!(logic.take_eva_requests().contains(&EvaEvent::UnitLost));

    logic.process_destroy_list();
    assert_eq!(
        logic.special_ops.unit_abilities.saboteur.eva_unit_lost, 1,
        "physical retirement must not replay the synchronous Object::onDie EVA phase"
    );
    assert!(!logic.take_eva_requests().contains(&EvaEvent::UnitLost));
}

#[test]
fn death_start_self_infliction_uses_exact_input_source_not_damage_history() {
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};
    use crate::game_logic::object::OnDieInput;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    let mut template = ThingTemplate::new("SelfInflictedRanger");
    template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert("SelfInflictedRanger".into(), template);
    let id = logic
        .create_object("SelfInflictedRanger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    // Mutable preferred history may name another source; C++ selfInflicted is
    // damageInfo->in.m_sourceID at this exact onDie invocation.
    if let Some(object) = logic.objects.get_mut(&id) {
        object.condition.damage.last_damage_source = Some(ObjectId(9999));
    }
    let input = OnDieInput {
        source: Some(id),
        damage_type: crate::game_logic::combat::DamageType::Unresistable,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        actual_damage_dealt: 100.0,
        actual_damage_clipped: 100.0,
    };
    logic
        .mark_object_for_destruction_with_topple(id, None, input, None)
        .expect("self-inflicted death start");
    assert_eq!(logic.special_ops.unit_abilities.saboteur.eva_unit_lost, 0);
}

#[test]
fn death_start_idle_worker_removal_updates_presentation_membership() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    let mut template = ThingTemplate::new("AmericaWorkerDeathTest");
    template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaWorkerDeathTest".into(), template);
    let id = logic
        .create_object("AmericaWorkerDeathTest", Team::USA, glam::Vec3::ZERO)
        .expect("worker");
    let before = PresentationFrame::try_build_from_logic(&mut logic, 0).expect("frame before");
    assert!(
        before
            .alive_selectable_friendly_idle_worker_ids(Team::USA)
            .contains(&id),
        "worker-like object fixture must start in the derived idle list"
    );

    logic
        .mark_object_for_destruction(id, None)
        .expect("death start");
    assert!(logic.objects[&id].status.death.idle_worker_removed);
    let after = PresentationFrame::try_build_from_logic(&mut logic, 0).expect("frame after");
    assert!(
        !after
            .alive_selectable_friendly_idle_worker_ids(Team::USA)
            .contains(&id),
        "Object::onDie removeIdleWorker receipt must subtract this birth before physical retirement"
    );
}
