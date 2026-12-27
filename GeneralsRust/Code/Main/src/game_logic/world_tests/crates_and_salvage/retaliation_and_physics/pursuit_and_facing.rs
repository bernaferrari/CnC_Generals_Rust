use super::*;

#[test]
fn private_idle_clears_state() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("Idl");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(1311);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::USA);
        o.set_ai_state(
            AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
        o.target = Some(ObjectId(1));
        o.movement.target_position = Some(Vec3::ONE);
        o
    });
    assert!(logic.private_idle(id));
    let o = logic.objects.get(&id).unwrap();
    assert_eq!(o.ai_state(), AIState::Idle);
    assert!(!o.status.attacking);
}

#[test]
fn private_face_turns_toward_target() {
    use crate::game_logic::{KindOf, LocoGoalType, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // C++ movement and facing run only through an authored AI's Locomotor.
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("FcA")
                .kind_of("VEHICLE SELECTABLE")
                .health(100.0)
                .walker(),
            crate::fixture_content::FixtureObject::new("FcV")
                .kind_of("INFANTRY SELECTABLE")
                .health(100.0),
        ],
    );
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let aid = logic
        .create_object_for_player("FcA", 0, Vec3::ZERO)
        .expect("facing unit");
    let vid = logic
        .create_object_for_player("FcV", 2, Vec3::new(0.0, 0.0, 10.0))
        .expect("facing goal");
    let yaw0 = logic.objects.get(&aid).unwrap().get_orientation();
    // C++ AIFaceState::onEnter/update fail if the goal object does not exist.
    assert!(!logic.private_face_object(aid, ObjectId(u32::MAX)));
    let unchanged = logic.objects.get(&aid).unwrap();
    assert_eq!(unchanged.get_orientation(), yaw0);
    assert!(!unchanged.face_active());
    assert_eq!(unchanged.target, None);
    assert!(logic.private_face_object(aid, vid));
    let after_cmd = logic.objects.get(&aid).unwrap();
    assert_eq!(
        after_cmd.ai_state(),
        crate::game_logic::AIState::FacingObject
    );
    assert!(after_cmd.face_active());
    assert!(after_cmd.face_can_turn_in_place());
    assert_eq!(after_cmd.locomotor_goal_type, LocoGoalType::Angle);
    assert_eq!(after_cmd.get_orientation(), yaw0);
    // AI chooses the Angle goal; the Locomotor turns the body on the logic frame.
    // The AI state machine enters FacingObject on its first update and the
    // Locomotor turns on the frames after that.
    for _ in 0..4 {
        let _ = logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    let after_tick = logic.objects.get(&aid).unwrap();
    let yaw1 = after_tick.get_orientation();
    assert!(
        (yaw1 - yaw0).abs() > 1e-4,
        "yaw0={yaw0} yaw1={yaw1} loco={:?} state={:?} goal={:?}",
        after_tick.cur_locomotor_name,
        after_tick.ai_state(),
        after_tick.locomotor_goal_type
    );
}

#[test]
fn private_face_position_sets_angle_goal_without_yaw_snap() {
    use crate::game_logic::{KindOf, LocoGoalType, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FcPos");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1323);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        // C++ movement and facing run only through the AI's current Locomotor.
        crate::fixture_content::locomote(&mut o, &["Surfaces = GROUND", "Speed = 30", "Acceleration = 100", "TurnRate = 180"]);
        o.set_orientation(0.0);
        o.movement.turn_rate = std::f32::consts::PI * 30.0;
        o.min_speed = 0.0;
        o.set_position(Vec3::ZERO);
        o
    });
    let goal = Vec3::new(0.0, 0.0, 10.0);
    let yaw0 = logic.objects.get(&aid).unwrap().get_orientation();
    assert!(logic.private_face_position(aid, goal));
    {
        let o = logic.objects.get(&aid).unwrap();
        assert_eq!(o.ai_state(), crate::game_logic::AIState::FacingPosition);
        assert!(o.face_active());
        assert_eq!(o.locomotor_goal_type, LocoGoalType::Angle);
        assert_eq!(o.get_orientation(), yaw0);
    }
    let _ = logic.update_movement(&[aid], 1.0 / 30.0);
    let o = logic.objects.get(&aid).unwrap();
    assert!((o.get_orientation() - yaw0).abs() > 1e-4);
    assert_eq!(o.locomotor_goal_type, LocoGoalType::Angle);
}

#[test]
fn private_face_object_min_speed_uses_position_explicit() {
    use crate::game_logic::{KindOf, LocoGoalType, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FcJet");
    at.add_kind_of(KindOf::Aircraft);
    let aid = ObjectId(1324);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_orientation(0.0);
        o.min_speed = 25.0;
        o.set_position(Vec3::ZERO);
        o
    });
    let mut vt = ThingTemplate::new("FcJetV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1325);
    let vpos = Vec3::new(0.0, 0.0, 40.0);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(vpos);
        o
    });
    assert!(logic.private_face_object(aid, vid));
    let o = logic.objects.get(&aid).unwrap();
    assert!(!o.face_can_turn_in_place());
    assert_eq!(o.locomotor_goal_type, LocoGoalType::PositionExplicit);
    assert_eq!(o.movement.target_position, Some(vpos));
    assert_eq!(o.get_orientation(), 0.0);
}

#[test]
fn attack_can_fire_at_requires_range() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FireA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1331);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 30.0,
                reload_time: 0.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("FireV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1332);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    assert!(logic.attack_can_fire_at(aid, vid, 0.0, false));
    logic.set_fixture_object_position(vid, Vec3::new(100.0, 0.0, 0.0));
    assert!(!logic.attack_can_fire_at(aid, vid, 0.0, false));
}

#[test]
fn can_pursue_requires_fleeing_speed() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut at = ThingTemplate::new("PrA");
    at.add_kind_of(KindOf::Vehicle);
    let mut a = Object::new(at, ObjectId(1341), Team::USA);
    a.set_position(Vec3::ZERO);
    a.movement.max_speed = 40.0;
    a.set_orientation(0.0);
    let mut vt = ThingTemplate::new("PrV");
    vt.add_kind_of(KindOf::Vehicle);
    let mut v = Object::new(vt, ObjectId(1342), Team::GLA);
    v.set_position(Vec3::new(30.0, 0.0, 0.0));
    v.set_orientation(0.0); // face +X away
    v.movement.velocity = Vec3::new(20.0, 0.0, 0.0); // fleeing at half speed
    assert!(a.can_pursue_target(&v));
    v.movement.velocity = Vec3::new(1.0, 0.0, 0.0); // too slow
    assert!(!a.can_pursue_target(&v));
}

#[test]
fn private_move_to_position_sets_path() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("Mv");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(1201);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::USA);
        o.set_position(Vec3::ZERO);
        o
    });
    assert!(logic.private_move_to_position(id, Vec3::new(40.0, 0.0, 0.0)));
    let o = logic.objects.get(&id).unwrap();
    assert!(o.movement.target_position.is_some() || !o.movement.path.is_empty());
}

#[test]
fn private_stop_clears_attack() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("St");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(1202);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::USA);
        o.set_ai_state(
            crate::game_logic::AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
        o.target = Some(ObjectId(9));
        o.movement.target_position = Some(Vec3::ONE);
        o
    });
    assert!(logic.private_stop(id));
    let o = logic.objects.get(&id).unwrap();
    assert!(!o.status.attacking);
    assert!(o.target.is_none());
    assert!(o.movement.target_position.is_none());
    assert_eq!(o.ai_state(), crate::game_logic::AIState::Idle);
    assert!(!o.idle_mood_reset_pending);
    assert!(o.unit_ai_runtime.machine().idle_initialized);
}

#[test]
fn attack_approach_skips_when_victim_still() {
    use crate::game_logic::{
        KindOf, MIN_RECOMPUTE_TIME_RESIDUAL, Object, ObjectId, Team, ThingTemplate,
        is_same_position_residual,
    };
    use glam::Vec3;
    assert_eq!(MIN_RECOMPUTE_TIME_RESIDUAL, 10);
    let our = Vec3::ZERO;
    let prev = Vec3::new(50.0, 0.0, 0.0);
    assert!(is_same_position_residual(our, prev, prev));
    assert!(!is_same_position_residual(
        our,
        prev,
        Vec3::new(80.0, 0.0, 0.0)
    ));

    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1211);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 50.0,
                ..Default::default()
            },
        );
        o.set_approach_timestamp(100);
        o.set_prev_victim_pos(Some(Vec3::new(40.0, 0.0, 0.0)));
        o
    });
    let mut vt = ThingTemplate::new("AV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1212);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(40.0, 0.0, 0.0));
        o
    });
    logic.frame = 105; // within MIN_RECOMPUTE of 100
    assert!(
        logic
            .attack_approach_compute_path(aid, Some(vid), None)
            .expect("valid attack approach fixture")
    );
}

#[test]
fn request_attack_path_sets_flags() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("Atk");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1101);
    let mut a = Object::new(at, aid, Team::USA);
    a.set_position(Vec3::new(0.0, 0.0, 0.0));
    a.movement.max_speed = 30.0;
    logic.objects.insert(aid, a);

    let mut vt = ThingTemplate::new("Vic");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1102);
    let mut v = Object::new(vt, vid, Team::GLA);
    v.set_position(Vec3::new(80.0, 0.0, 0.0));
    logic.objects.insert(vid, v);

    logic.frame = 10;
    logic
        .request_attack_path(aid, Some(vid), Vec3::new(80.0, 0.0, 0.0))
        .expect("valid attack request fixture");
    let a = logic.objects.get(&aid).unwrap();
    assert!(a.is_attack_path || a.movement.target_position.is_some() || a.status.attacking);
    assert_eq!(a.requested_victim_id, Some(vid));
}

#[test]
fn request_attack_path_rate_limits() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("RL");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1111);
    let mut a = Object::new(at, aid, Team::USA);
    a.set_position(Vec3::ZERO);
    logic.objects.insert(aid, a);
    logic.frame = 100;
    logic
        .request_attack_path(aid, None, Vec3::new(10.0, 0.0, 0.0))
        .expect("valid attack request fixture");
    logic.frame = 101; // within 3 frames
    let deferred = !logic
        .request_attack_path(aid, None, Vec3::new(20.0, 0.0, 0.0))
        .expect("valid deferred attack fixture");
    let a = logic.objects.get(&aid).unwrap();
    assert!(deferred || a.queue_for_path_frame > 0);
}

#[test]
fn private_attack_object_sets_target_and_shots() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("PA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1121);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        // C++ AIUpdateInterface::privateAttackObject → Object::isAbleToAttack
        // (Object.cpp:3167) requires a live WeaponSet; a weaponless unit can
        // never enter the attack machine.
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("PV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1122);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(5.0, 0.0, 0.0));
        o
    });
    assert!(
        logic
            .private_attack_object(aid, vid, 3)
            .expect("valid private attack fixture")
    );
    let a = logic.objects.get(&aid).unwrap();
    assert_eq!(a.target, Some(vid));
    assert_eq!(a.max_shots_to_fire, 3);
    assert!(a.status.attacking);
}

#[test]
fn private_attack_object_installs_max_shots_after_attack_enter() {
    // AIUpdate.cpp:3412-3416 installs maxShotsToFire *after*
    // setState(AI_ATTACK_OBJECT) because AttackState::onEnter resets it.
    // An explicit 0 must survive entry instead of becoming unlimited.
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("PA0");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1131);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("PV0");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1132);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(5.0, 0.0, 0.0));
        o
    });
    assert!(
        logic
            .private_attack_object(aid, vid, 0)
            .expect("valid private attack fixture")
    );
    let a = logic.objects.get(&aid).unwrap();
    assert_eq!(a.target, Some(vid));
    assert_eq!(a.max_shots_to_fire, 0);
}

#[test]
fn request_object_path_sets_target() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("PathUnit");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(1001);
    let mut o = Object::new(t, id, Team::USA);
    o.set_position(Vec3::new(0.0, 0.0, 0.0));
    logic.objects.insert(id, o);
    assert!(logic.request_object_path(id, Vec3::new(50.0, 0.0, 0.0)));
    let o = logic.objects.get(&id).unwrap();
    assert!(o.movement.target_position.is_some());
    assert!(!o.movement.path.is_empty());
    assert!(!o.waiting_for_path);
}
