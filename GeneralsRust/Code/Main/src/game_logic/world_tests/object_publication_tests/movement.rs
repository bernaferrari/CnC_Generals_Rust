//! Path, locomotor, and movement state.

use super::*;

#[test]
fn locomotor_advances_the_pose_that_is_published() {
    let mut logic = GameLogic::new();

    let cfg = golden_skirmish_config("MvAuth");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("RangerMv")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0)
            .walker()],
    );
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    let oid = logic
        .create_object("RangerMv", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("id");
    {
        let (o, mut movement_events) = logic.host_object_and_movement_events_mut(oid).expect("o");
        let binding = crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding(
            "BasicHumanLocomotor",
        )
        .expect("authored locomotor");
        o.motion.locomotor.locomotor_set_names = vec!["BasicHumanLocomotor".into()];
        o.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
        crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(o, &binding);
        o.movement.max_speed = 60.0;
        o.movement.velocity = glam::Vec3::ZERO;
        o.move_to(
            glam::Vec3::new(100.0, 0.0, 0.0),
            0,
            &mut movement_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let initial = publish(&mut logic);
    let before = actor(&initial, oid).position.x;
    for _ in 0..10 {
        logic.update_movement_for_test(&[oid], 1.0 / 30.0);
    }
    let frame = publish(&mut logic);
    let after = actor(&frame, oid).position.x;
    assert!(after > before + 0.1, "before={before} after={after}");
    assert_eq!(after, logic.host_object(oid).unwrap().get_position().x);
    assert_eq!(actor(&initial, oid).position.x, before);
}

#[test]
fn fixed_updates_and_publication_follow_the_same_moving_object() {
    let mut logic = GameLogic::new();

    let cfg = golden_skirmish_config("MvSkip");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("RangerSk")
                .kind_of("INFANTRY")
                .health(100.0)
                .walker(),
            crate::fixture_content::FixtureObject::new("VictoryKeepAlive")
                .kind_of("STRUCTURE MP_COUNT_FOR_VICTORY")
                .health(100.0),
        ],
    );
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    let oid = logic
        .create_object(
            "RangerSk",
            crate::game_logic::Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("id");
    {
        let (o, mut movement_events) = logic.host_object_and_movement_events_mut(oid).expect("o");
        o.movement.max_speed = 60.0;
        // The original locomotor ramps movement by authored acceleration.
        o.movement.acceleration = 240.0;
        o.move_to(
            glam::Vec3::new(50.0, 0.0, 0.0),
            0,
            &mut movement_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    // Keep the player in the skirmish while the movement fixture runs.
    let _keep_alive = logic
        .create_object(
            "VictoryKeepAlive",
            Team::USA,
            glam::Vec3::new(30.0, 0.0, 0.0),
        )
        .expect("keep-alive structure");
    let before = logic
        .host_objects()
        .lookup(&oid)
        .expect("o")
        .get_position()
        .x;
    let initial = publish(&mut logic);
    for _ in 0..10 {
        logic.update();
        logic.complete_presentation_observations();
        let frame = publish(&mut logic);
        assert_eq!(
            actor(&frame, oid).position,
            logic.host_object(oid).unwrap().get_position()
        );
    }
    let after = logic.host_object(oid).unwrap().get_position().x;
    assert!(after > before + 1.0, "before={before} after={after}");
    assert_eq!(actor(&initial, oid).position.x, before);
}

#[test]
fn waypoint_emits_its_final_destination() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("PathLog");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("PathU")
            .kind_of("SELECTABLE")
            .health(100.0)],
    );
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    if let Some(t) = logic.definitions.templates.get_mut("PathU") {
        t.add_kind_of(KindOf::Infantry);
    }
    let id = logic
        .create_object("PathU", Team::USA, glam::Vec3::ZERO)
        .expect("id");
    {
        let o = logic.host_object_mut(id).unwrap();
        o.movement.max_speed = 20.0;
    }
    let dest = glam::Vec3::new(40.0, 0.0, 10.0);
    assert!(
        logic.append_unit_waypoint(id, dest),
        "append waypoint should succeed for mobile unit"
    );
    let events = logic.feedback.movement_events.drain_for_host_boundary();
    assert!(
        events.iter().any(|e| {
            e.unit == id
                && e.destination
                    .map(|d| (d[0] - 40.0).abs() < 0.5 && (d[2] - 10.0).abs() < 0.5)
                    .unwrap_or(false)
        }),
        "append_unit_waypoint must log final dest: {events:?}"
    );
}

#[test]
fn set_destination_emits_the_mobile_object_receipt() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("MoveLog");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("MoveLogU")
            .kind_of("SELECTABLE")
            .health(100.0)],
    );
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    if let Some(tmpl) = logic.definitions.templates.get_mut("MoveLogU") {
        tmpl.add_kind_of(KindOf::Infantry);
    }
    let a = logic
        .create_object("MoveLogU", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("a");
    assert!(
        logic.host_objects().lookup(&a).unwrap().is_mobile(),
        "template Infantry should make object mobile"
    );
    let (object, mut events) = logic.host_object_and_movement_events_mut(a).unwrap();
    object.set_destination(
        glam::Vec3::new(10.0, 0.0, 0.0),
        0,
        &mut events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    let ev = logic.feedback.movement_events.drain_for_host_boundary();
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].unit, a);
    assert_eq!(ev[0].destination, Some([10.0, 0.0, 0.0]));
}

#[test]
fn fixed_step_advances_an_authored_locomotor_path() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("MoveBridge");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("VictoryKeepAlive")
                .kind_of("STRUCTURE MP_COUNT_FOR_VICTORY")
                .health(100.0),
            // C++ moves only through m_curLocomotor (AIUpdate.cpp doLocomotor).
            crate::fixture_content::FixtureObject::new("MoveBrU")
                .kind_of("INFANTRY SELECTABLE")
                .health(100.0)
                .walker(),
        ],
    );
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    // update_with_dt evaluates the skirmish NO_BUILDINGS victory rule
    // (C++ VictoryConditions.cpp:87-95/168-196): a structure-less playable
    // player is defeated on frame 0-1 and kill_player_for_victory destroys
    // its army — the unit under test disappears from host_objects. Seed the
    // retail-style MpCountForVictory keep-alive (sell_heal.rs precedent).
    let _keep_alive = logic
        .create_object(
            "VictoryKeepAlive",
            Team::USA,
            glam::Vec3::new(300.0, 0.0, 300.0),
        )
        .expect("keep-alive structure");
    let id = logic
        .create_object("MoveBrU", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("id");
    {
        let o = logic.host_object_mut(id).unwrap();
        o.movement.set_path_coords(vec![
            glam::Vec3::new(0.0, 0.0, 0.0),
            glam::Vec3::new(50.0, 0.0, 0.0),
        ]);
        o.movement.max_speed = 20.0;
        // C++ Locomotor::getMaxAcceleration: retail locomotors author
        // Acceleration (infantry ~220); the host integrate velocity-ramps by
        // acceleration*dt, so a 0-accel fixture never builds velocity.
        o.movement.acceleration = 240.0;
        o.movement.target_position = Some(glam::Vec3::new(50.0, 0.0, 0.0));
        o.status.moving = true;
        o.movement.max_speed = 20.0;
    }
    for _ in 0..10 {
        logic.update_with_dt(1.0 / 30.0);
    }
    let p = logic.host_objects().lookup(&id).unwrap().get_position();
    assert!(p.x > 0.05, "authored path must advance; pos={p:?}");
}

#[test]
fn path_assignment_leaves_a_published_moving_state() {
    use crate::game_logic::AIState;

    let mut logic = GameLogic::new();

    let cfg = golden_skirmish_config("PathMv");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("PmU")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0)
            .walker()],
    );
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    let oid = logic
        .create_object("PmU", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("id");
    if let Some(o) = logic.host_object_mut(oid) {
        // Ensure mobile (max_speed > 0).
        o.movement.max_speed = 20.0;
    }
    let ok = logic.assign_unit_path_for_test(oid, glam::Vec3::new(50.0, 0.0, 0.0), &[]);
    assert!(ok, "path assign should succeed");

    assert_eq!(
        logic.host_objects().lookup(&oid).unwrap().ai_state(),
        AIState::Moving,
        "host Moving immediate"
    );
    assert!(
        logic.host_objects().lookup(&oid).unwrap().status.moving
            || logic
                .host_objects()
                .lookup(&oid)
                .unwrap()
                .movement
                .target_position
                .is_some()
            || !logic
                .host_objects()
                .lookup(&oid)
                .unwrap()
                .movement
                .path
                .is_empty(),
        "movement residual still on host"
    );
    let frame = publish(&mut logic);
    let row = actor(&frame, oid);
    assert_eq!(row.orders.ai_state_ordinal, AIState::Moving.to_ordinal());
}

#[test]
fn appending_a_waypoint_publishes_a_moving_state() {
    use crate::game_logic::AIState;

    let mut logic = GameLogic::new();

    let cfg = golden_skirmish_config("WpAuth");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("WpU")
            .kind_of("INFANTRY")
            .health(100.0)
            .walker()],
    );
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    let oid = logic
        .create_object("WpU", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("id");
    if let Some(o) = logic.host_object_mut(oid) {
        o.movement.max_speed = 20.0;
    }
    assert!(logic.append_unit_waypoint_for_test(oid, glam::Vec3::new(30.0, 0.0, 0.0)));

    assert_eq!(
        logic.host_objects().lookup(&oid).unwrap().ai_state(),
        AIState::Moving,
        "host Moving immediate"
    );
    let frame = publish(&mut logic);
    let row = actor(&frame, oid);
    assert_eq!(row.orders.ai_state_ordinal, AIState::Moving.to_ordinal());
}

#[test]
fn gathering_is_published_after_the_ai_order() {
    use crate::game_logic::AIState;

    let mut logic = GameLogic::new();

    let cfg = golden_skirmish_config("StateAw");
    logic
        .admit_object_ini_sources([("fixture-objects.ini".into(), "Object SaU\nEnd\n".into())])
        .expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    {
        let mut t = ThingTemplate::new("SaU");
        t.add_kind_of(KindOf::Infantry);
        logic.definitions.templates.insert("SaU".into(), t);
    }
    let oid = logic
        .create_object("SaU", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("id");
    logic.set_ai_state_decision_aware_for_test(oid, AIState::Gathering);

    // C++ AIUpdate applies this state synchronously to the receiving owner.
    assert_eq!(
        logic.host_objects().lookup(&oid).unwrap().ai_state(),
        AIState::Gathering
    );
    let frame = publish(&mut logic);
    let row = actor(&frame, oid);
    assert_eq!(row.orders.ai_state_ordinal, AIState::Gathering.to_ordinal());
}

#[test]
fn repairing_is_published_for_the_receiving_worker() {
    use crate::game_logic::AIState;

    let mut logic = GameLogic::new();

    let cfg = golden_skirmish_config("DzAuth");
    logic
        .admit_object_ini_sources([("fixture-objects.ini".into(), "Object DzU\nEnd\n".into())])
        .expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    {
        let mut t = ThingTemplate::new("DzU");
        t.add_kind_of(KindOf::Vehicle);
        t.add_kind_of(KindOf::Worker);
        logic.definitions.templates.insert("DzU".into(), t);
    }
    let oid = logic
        .create_object("DzU", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("id");
    logic.set_ai_state_decision_aware_for_test(oid, AIState::Repairing);

    assert_eq!(
        logic.host_objects().lookup(&oid).unwrap().ai_state(),
        AIState::Repairing,
        "host AI state applies immediately"
    );
    let frame = publish(&mut logic);
    let row = actor(&frame, oid);
    assert_eq!(row.orders.ai_state_ordinal, AIState::Repairing.to_ordinal());
}

#[test]
fn front_crush_publishes_the_front_condition_without_back_crush() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("CrushFl");
    logic
        .admit_object_ini_sources([("fixture-objects.ini".into(), "Object CrushMe\nEnd\n".into())])
        .expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    {
        let mut t = ThingTemplate::new("CrushMe");
        t.add_kind_of(KindOf::Infantry);
        logic.definitions.templates.insert("CrushMe".into(), t);
    }
    let oid = logic
        .create_object("CrushMe", Team::USA, glam::Vec3::new(4.0, 0.0, 4.0))
        .expect("id");
    {
        let o = logic.host_object_mut(oid).expect("o");
        o.active_body_ledger.front_crushed = true;
        o.active_body_ledger.back_crushed = false;
        o.motion.collision.crusher_level = 1;
        o.motion.collision.crushable_level = 1;
    }
    let frame = publish(&mut logic);
    let row = actor(&frame, oid);

    assert!(row.damage.front_crushed && !row.damage.back_crushed);
    assert!(logic.host_object(oid).unwrap().active_body_ledger.front_crushed);
}

#[test]
fn publication_preserves_the_waiting_path_request() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("WaitPath");
    logic
        .admit_object_ini_sources([(
            "fixture-objects.ini".into(),
            "Object WaitUnit\nEnd\n".into(),
        )])
        .expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    {
        let mut t = ThingTemplate::new("WaitUnit");
        t.add_kind_of(KindOf::Infantry);
        logic.definitions.templates.insert("WaitUnit".into(), t);
    }
    let oid = logic
        .create_object("WaitUnit", Team::USA, glam::Vec3::new(6.0, 0.0, 6.0))
        .expect("id");
    {
        let o = logic.host_object_mut(oid).expect("o");
        o.motion.navigation.waiting_for_path = true;
        o.movement.max_speed = 12.0;
    }
    let frame = publish(&mut logic);
    let row = actor(&frame, oid);
    assert_eq!(row.motion.move_max_speed, 12.0);
    let o = logic.host_object(oid).unwrap();
    assert!(o.motion.navigation.waiting_for_path);
}

#[test]
fn publication_preserves_locomotor_request_flags_and_frame_stamps() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("LocoPath");
    logic
        .admit_object_ini_sources([("fixture-objects.ini".into(), "Object LocoU\nEnd\n".into())])
        .expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    {
        let mut t = ThingTemplate::new("LocoU");
        t.add_kind_of(KindOf::Vehicle);
        logic.definitions.templates.insert("LocoU".into(), t);
    }
    let oid = logic
        .create_object("LocoU", Team::USA, glam::Vec3::new(9.0, 0.0, 9.0))
        .expect("id");
    {
        let o = logic.host_object_mut(oid).expect("o");
        o.motion.locomotor.locomotor_surfaces = 0b101; // ground|cliff
        o.motion.navigation.is_attack_path = true;
        o.motion.locomotor.is_braking = true;
        o.motion.blocking.is_blocked_and_stuck = false;
        o.motion.navigation.is_safe_path = true;
        o.motion.navigation.queue_for_path_frame = 3;
        o.motion.navigation.path_timestamp = 42;
        o.motion.navigation.waiting_for_path = true;
        o.movement.max_speed = 15.0;
    }
    let frame = publish(&mut logic);
    let row = actor(&frame, oid);
    assert_eq!(row.motion.move_max_speed, 15.0);
    let o = logic.host_object(oid).unwrap();

    assert_eq!(o.motion.locomotor.locomotor_surfaces, 0b101);
    assert!(o.motion.navigation.is_attack_path && o.motion.locomotor.is_braking && o.motion.navigation.is_safe_path && o.motion.navigation.waiting_for_path);
    assert_eq!((o.motion.navigation.queue_for_path_frame, o.motion.navigation.path_timestamp), (3, 42));
}

#[test]
fn publication_preserves_blocked_path_state_and_exact_peer_ids() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("BlockP");
    logic
        .admit_object_ini_sources([("fixture-objects.ini".into(), "Object BlockU\nEnd\n".into())])
        .expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    {
        let mut t = ThingTemplate::new("BlockU");
        t.add_kind_of(KindOf::Infantry);
        logic.definitions.templates.insert("BlockU".into(), t);
    }
    let oid = logic
        .create_object("BlockU", Team::USA, glam::Vec3::new(12.0, 0.0, 12.0))
        .expect("id");
    let other = logic
        .create_object("BlockU", Team::USA, glam::Vec3::new(14.0, 0.0, 12.0))
        .expect("other");
    {
        let o = logic.host_object_mut(oid).expect("o");
        o.motion.blocking.cur_max_blocked_speed = 3.5;
        o.motion.blocking.num_frames_blocked = 7;
        o.motion.blocking.is_blocked = true;
        o.motion.movement_yield.move_away_from = Some(other);
        o.motion.navigation.requested_victim_id = Some(other);
        o.movement.max_speed = 10.0;
    }
    let frame = publish(&mut logic);
    let row = actor(&frame, oid);
    assert_eq!(row.motion.move_max_speed, 10.0);
    let o = logic.host_object(oid).unwrap();

    assert_eq!((o.motion.blocking.cur_max_blocked_speed, o.motion.blocking.num_frames_blocked), (3.5, 7));
    assert!(o.motion.blocking.is_blocked);
    assert_eq!(
        (o.motion.movement_yield.move_away_from, o.motion.navigation.requested_victim_id),
        (Some(other), Some(other))
    );
}

#[test]
fn published_path_retains_the_receiving_velocity_and_cursor() {
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("MvCh");
    logic
        .admit_object_ini_sources([("fixture-objects.ini".into(), "Object MvU\nEnd\n".into())])
        .expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    {
        let mut t = ThingTemplate::new("MvU");
        t.set_health(200.0);
        t.add_kind_of(KindOf::Selectable);
        t.add_kind_of(KindOf::Vehicle);
        logic.definitions.templates.insert("MvU".into(), t);
    }
    let oid = logic
        .create_object("MvU", Team::USA, glam::Vec3::new(26.0, 0.0, 26.0))
        .expect("id");

    {
        let o = logic.host_object_mut(oid).expect("o");
        o.movement.velocity = Vec3::new(3.0, 0.0, 4.0);
        o.movement.max_speed = 12.5;
        o.movement
            .set_path_coords(vec![Vec3::new(1.0, 0.0, 1.0), Vec3::new(2.0, 0.0, 2.0)]);
        o.movement.path_cursor = o.movement.path.cursor_at_ordinal(1);
    }
    let frame = publish(&mut logic);
    let row = actor(&frame, oid);

    assert_eq!(row.motion.velocity.x, 3.0);
    assert_eq!(row.motion.move_max_speed, 12.5);
    assert_eq!(row.motion.path_index, 1);
    assert_eq!(row.motion.path_len, 2);
    assert_eq!(row.path_waypoints.len(), 2);
    let owner = logic.host_object(oid).unwrap();
    assert_eq!(
        owner
            .movement
            .path
            .cursor_ordinal(&owner.movement.path_cursor),
        1
    );
}

#[test]
fn attitude_is_isolated_across_publication_restore_and_peer_reset() {
    fn world() -> (GameLogic, crate::game_logic::ObjectId) {
        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("AttitudeOwner");
        template.set_health(100.0);
        template.add_kind_of(KindOf::Selectable);
        logic.definitions.templates.insert("AttitudeOwner".into(), template);
        let id = logic
            .create_object("AttitudeOwner", Team::USA, glam::Vec3::new(15.0, 0.0, 15.0))
            .unwrap();
        (logic, id)
    }
    let (mut first, id) = world();
    first.host_object_mut(id).unwrap().set_ai_attitude_i8(2);
    let (mut second, peer_id) = world();
    assert_eq!(id, peer_id);
    assert_eq!(
        first
            .host_objects()
            .lookup(&id)
            .expect("admitted host Object")
            .orders.ai_attitude,
        2,
        "construction must not publish another owner"
    );
    second
        .host_object_mut(peer_id)
        .unwrap()
        .set_ai_attitude_i8(-2);
    let original = publish(&mut first);
    let foreign = publish(&mut second);
    assert_eq!(actor(&original, id).orders.ai_attitude, 2);
    assert_eq!(actor(&foreign, peer_id).orders.ai_attitude, -2);
    first.host_object_mut(id).unwrap().set_ai_attitude_i8(1);
    assert_eq!(actor(&publish(&mut first), id).orders.ai_attitude, 1);

    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&first).unwrap();
    let mut restored = GameLogic::new();
    restored.definitions.templates = first.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(actor(&publish(&mut restored), id).orders.ai_attitude, 1);
    restored.host_object_mut(id).unwrap().set_ai_attitude_i8(-2);
    second.reset();
    drop(second);
    assert_eq!(actor(&publish(&mut first), id).orders.ai_attitude, 1);

    first.host_object_mut(id).unwrap().set_ai_attitude_i8(127);
    assert_eq!(first.host_object(id).unwrap().orders.ai_attitude, 2);
    first
        .host_object_mut(id)
        .unwrap()
        .set_ai_attitude(crate::game_logic::host_strategy_center::HostAiAttitude::Passive);
    assert_eq!(first.host_object(id).unwrap().orders.ai_attitude, -1);
    assert_eq!(actor(&original, id).orders.ai_attitude, 2);
    assert_eq!(actor(&foreign, peer_id).orders.ai_attitude, -2);
}

fn admit_mood_rate_actor(world: &mut GameLogic, name: &str, ai_body: &str) -> ObjectId {
    world.add_player(crate::game_logic::Player::new(0, Team::USA, "AI owner", true));
    let ini = format!(
        "Object {name}\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = AIUpdateInterface ModuleTag_AI\nAutoAcquireEnemiesWhenIdle = Yes\n{ai_body}End\nEnd\n"
    );
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "mood-rate-ai.ini".into(),
                ini,
            )])
            .unwrap(),
        )
        .unwrap();
    world
        .create_object_for_player(name, 0, glam::Vec3::ZERO)
        .expect("mood-rate actor")
}

#[test]
fn authored_mood_attack_check_rate_controls_idle_scan_frame_schedule() {
    let mut world = GameLogic::new();
    let id = admit_mood_rate_actor(&mut world, "MoodRate250", "MoodAttackCheckRate = 250\n");

    // INI durations are milliseconds rounded up to logic frames: 250ms * 30fps = 7.5 -> 8.
    assert_eq!(world.host_object(id).unwrap().orders.mood_attack_check_rate, 8);
    world.timing.frame = 10;
    world.host_object_mut(id).unwrap().orders.randomly_offset_mood_check = false;
    assert!(world.get_next_mood_target(id, true, true).is_none());
    assert_eq!(world.host_object(id).unwrap().orders.next_mood_check_time, 18);
}

#[test]
fn default_mood_attack_check_rate_is_cpp_two_seconds_before_scan_scheduling() {
    let mut world = GameLogic::new();
    let id = admit_mood_rate_actor(&mut world, "MoodRateDefault", "");

    // AIUpdateModuleData's constructor default is LOGICFRAMES_PER_SECOND * 2 (60),
    // not the legacy one-second host residual.
    assert_eq!(world.host_object(id).unwrap().orders.mood_attack_check_rate, 60);
    world.timing.frame = 4;
    world.host_object_mut(id).unwrap().orders.randomly_offset_mood_check = false;
    assert!(world.get_next_mood_target(id, true, true).is_none());
    assert_eq!(world.host_object(id).unwrap().orders.next_mood_check_time, 64);
}

#[test]
fn publication_preserves_the_owners_mood_configuration() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("AiMood");
    logic
        .admit_object_ini_sources([("fixture-objects.ini".into(), "Object MoodU\nEnd\n".into())])
        .expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    {
        let mut t = ThingTemplate::new("MoodU");
        t.add_kind_of(KindOf::Infantry);
        logic.definitions.templates.insert("MoodU".into(), t);
    }
    let oid = logic
        .create_object("MoodU", Team::USA, glam::Vec3::new(40.0, 0.0, 40.0))
        .expect("id");
    {
        let o = logic.host_object_mut(oid).expect("o");
        o.orders.idle_since_frame = 120;
        o.orders.mood_attack_check_rate = 45;
        o.set_auto_acquire_when_idle(false);
        o.orders.attack_priority_set = Some("Soldier".into());
    }
    let _frame = publish(&mut logic);
    let o = logic.host_object(oid).unwrap();

    assert_eq!(o.orders.idle_since_frame, 120);
    assert_eq!(o.orders.mood_attack_check_rate, 45);
    assert!(!o.auto_acquire_when_idle());
    assert_eq!(o.orders.attack_priority_set.as_deref(), Some("Soldier"));
}

#[test]
fn publication_preserves_motive_force_and_collision_state() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("PhysMot");
    logic
        .admit_object_ini_sources([("fixture-objects.ini".into(), "Object PhysU\nEnd\n".into())])
        .expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    {
        let mut t = ThingTemplate::new("PhysU");
        t.add_kind_of(KindOf::Vehicle);
        logic.definitions.templates.insert("PhysU".into(), t);
    }
    let oid = logic
        .create_object("PhysU", Team::USA, glam::Vec3::new(70.0, 0.0, 70.0))
        .expect("id");
    {
        let o = logic.host_object_mut(oid).expect("o");
        o.motion.physics.motive_force_expires = 12;
        o.motion.physics.physics_mass = 2.5;
        o.motion.physics.pending_velocity_change = glam::Vec3::new(1.0, 0.0, 0.5);
        o.motion.physics.forward_friction = 0.15;
        o.motion.physics.lateral_friction = 0.2;
        o.motion.physics.z_friction = 0.1;
        o.motion.collision.can_path_through_units = true;
        o.motion.collision.ignore_collisions_until_frame = 40;
        o.orders.is_panicking = true;
        o.motion.movement_yield.move_away_frames = 5;
        o.motion.physics.aerodynamic_friction = 0.05;
        o.motion.physics_motion.extra_friction = 0.02;
        o.motion.physics_motion.apply_friction_2d_when_airborne = true;
        o.motion.physics.center_of_mass_offset = -0.5;
        o.motion.physics.pitch_roll_yaw_factor = 1.2;
        o.motion.collision.immune_to_falling_damage = true;
    }
    let _frame = publish(&mut logic);
    let o = logic.host_object(oid).unwrap();

    assert_eq!(o.motion.physics.motive_force_expires, 12);
    assert!(o.is_motive(11));
    assert!(!o.is_motive(12));
    assert_eq!(o.motion.physics.physics_mass, 2.5);
    assert_eq!(o.motion.physics.pending_velocity_change, Vec3::new(1.0, 0.0, 0.5));
    assert!(o.motion.collision.can_path_through_units && o.orders.is_panicking);
    assert_eq!(o.motion.collision.ignore_collisions_until_frame, 40);
    assert_eq!(o.motion.physics.aerodynamic_friction, 0.05);
    assert!(o.motion.collision.immune_to_falling_damage);
}

#[test]
fn publication_preserves_landing_and_pending_bounce_audio() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("BounceL");
    logic
        .admit_object_ini_sources([("fixture-objects.ini".into(), "Object BounceU\nEnd\n".into())])
        .expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    {
        let mut t = ThingTemplate::new("BounceU");
        t.add_kind_of(KindOf::Infantry);
        logic.definitions.templates.insert("BounceU".into(), t);
    }
    let oid = logic
        .create_object("BounceU", Team::USA, glam::Vec3::new(80.0, 0.0, 80.0))
        .expect("id");
    let other = logic
        .create_object("BounceU", Team::USA, glam::Vec3::new(82.0, 0.0, 80.0))
        .expect("other");
    {
        let o = logic.host_object_mut(oid).expect("o");
        o.motion.collision.kill_when_resting_on_ground = true;
        o.motion.collision.landing_bounce.events = 3;
        o.motion.collision.landing_bounce.fall_dy = 12.0;
        o.motion.collision.landing_bounce.sound_name = "Module:Bounce".into();
        o.motion.collision.landing_bounce.volume = 0.75;
        o.motion.collision.landing_bounce.audio_pending = 2;
        o.motion.collision.allow_collide_force = false;
        o.motion.collision.collision_interaction.last_collidee = Some(other);
        o.motion.collision.collision_interaction.ignore_collisions_with = Some(other);
    }
    let _frame = publish(&mut logic);
    let o = logic.host_object(oid).unwrap();

    assert!(o.motion.collision.kill_when_resting_on_ground);
    assert_eq!((o.motion.collision.landing_bounce.events, o.motion.collision.landing_bounce.audio_pending), (3, 2));
    assert_eq!(o.motion.collision.landing_bounce.fall_dy, 12.0);
    assert_eq!(o.motion.collision.landing_bounce.sound_name, "Module:Bounce");
    assert_eq!(o.motion.collision.landing_bounce.volume, 0.75);
    assert!(!o.motion.collision.allow_collide_force);
    assert_eq!(o.motion.collision.collision_interaction.last_collidee, Some(other));
}

#[test]
fn publication_preserves_locomotor_height_turning_and_path_state() {
    use crate::game_logic::{LocomotorAppearance, LocomotorBehaviorZ};

    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("Loco");
    logic
        .admit_object_ini_sources([("fixture-objects.ini".into(), "Object LocoU\nEnd\n".into())])
        .expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    {
        let mut t = ThingTemplate::new("LocoU");
        t.add_kind_of(KindOf::Vehicle);
        logic.definitions.templates.insert("LocoU".into(), t);
    }
    let oid = logic
        .create_object("LocoU", Team::USA, glam::Vec3::new(150.0, 0.0, 150.0))
        .expect("id");
    {
        let o = logic.host_object_mut(oid).expect("o");
        o.motion.navigation.is_approach_path = true;
        o.motion.surface.on_invalid_movement_terrain = true;
        o.motion.physics_motion.was_airborne_last_frame = true;
        o.motion.locomotor.moving_backwards = true;
        o.motion.locomotor.no_slow_down_as_approaching_dest = true;
        o.motion.locomotor.turn_pivot_offset = -0.5;
        o.motion.locomotor.wander_width_factor = 0.2;
        o.motion.locomotor.loco_preferred_height = 40.0;
        o.motion.locomotor.loco_preferred_height_damping = 0.7;
        o.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
        o.motion.locomotor.loco_behavior_z = LocomotorBehaviorZ::AbsoluteHeight;
        o.motion.locomotor.min_turn_speed = 5.5;
        o.motion.physics.physics_turning = crate::game_logic::PhysicsTurningType::TurnPositive;
    }
    let frame = publish(&mut logic);
    let row = actor(&frame, oid);
    assert!(row.motion.moving_backwards);
    let o = logic.host_object(oid).unwrap();

    assert!(o.motion.navigation.is_approach_path && o.motion.physics_motion.was_airborne_last_frame && o.motion.locomotor.moving_backwards);
    assert_eq!((o.motion.locomotor.turn_pivot_offset, o.motion.locomotor.loco_preferred_height), (-0.5, 40.0));
    assert_eq!(o.motion.locomotor.loco_appearance, LocomotorAppearance::Wings);
    assert_eq!(o.motion.locomotor.loco_behavior_z, LocomotorBehaviorZ::AbsoluteHeight);
    assert_eq!(o.motion.locomotor.min_turn_speed, 5.5);
    assert_eq!(
        o.motion.physics.physics_turning,
        crate::game_logic::PhysicsTurningType::TurnPositive
    );
}

#[test]
fn publication_preserves_target_requests_and_pending_actor_state() {
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("AiReq");
    logic
        .admit_object_ini_sources([("fixture-objects.ini".into(), "Object AiU\nEnd\n".into())])
        .expect("fixture Object content admitted before NewGame");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    {
        let mut t = ThingTemplate::new("AiU");
        t.add_kind_of(KindOf::Infantry);
        logic.definitions.templates.insert("AiU".into(), t);
    }
    let oid = logic
        .create_object("AiU", Team::USA, glam::Vec3::new(170.0, 0.0, 170.0))
        .expect("id");
    let victim = logic
        .create_object("AiU", Team::China, glam::Vec3::new(200.0, 0.0, 170.0))
        .expect("v");
    {
        let o = logic.host_object_mut(oid).expect("o");
        o.motion.navigation.requested_victim_id = Some(victim);
        o.motion.navigation.requested_destination = Some(glam::Vec3::new(9.0, 0.0, 8.0));
        o.set_prev_victim_pos(Some(glam::Vec3::new(1.0, 2.0, 3.0)));
        o.orders.crate_created = Some(ObjectId(99));
        o.set_guard_retaliate_victim(Some(victim));
        o.set_guard_retaliate_anchor(Some(glam::Vec3::new(4.0, 0.0, 5.0)));
        o.motion.navigation.path_timestamp = 77;
        o.sensors.disguise.pending_template = Some("FakeTank".into());
        o.sensors.disguise.pending_team = Some(Team::GLA);
        o.set_weapon_condition_at_frame(5, true, 0);
        o.armament.upgrades.armor_crate_upgrade = 1;
        o.display.appearance.selection_flash.remaining = 15;
    }
    let frame = publish(&mut logic);
    let row = actor(&frame, oid);
    assert_eq!(row.selection.flash_remaining, 15);
    let o = logic.host_object(oid).unwrap();

    assert_eq!(o.motion.navigation.requested_victim_id, Some(victim));
    assert_eq!(o.motion.navigation.requested_destination, Some(Vec3::new(9.0, 0.0, 8.0)));
    assert_eq!(o.prev_victim_pos(), Some(Vec3::new(1.0, 2.0, 3.0)));
    assert_eq!(o.orders.crate_created, Some(ObjectId(99)));
    assert_eq!(o.guard_retaliate_victim(), Some(victim));
    assert_eq!(o.motion.navigation.path_timestamp, 77);
    assert_eq!(o.sensors.disguise.pending_template.as_deref(), Some("FakeTank"));
    assert_eq!(o.sensors.disguise.pending_team, Some(Team::GLA));
    assert_eq!(o.weapon_crate_upgrade(), 2);
}
