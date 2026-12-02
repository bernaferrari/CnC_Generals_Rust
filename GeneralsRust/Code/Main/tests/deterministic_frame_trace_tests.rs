use generals_main::command_system::{CommandType, GameCommand, ModifierKeys};
use generals_main::deterministic_trace::{
    FrameTrace, TraceDifference, TraceEvent, TraceObject, TracePlayer, TraceScenario,
    calculate_frame_crc, compare_frame_traces, first_trace_difference,
    first_trace_field_difference, run_trace_scenario,
};
use generals_main::game_logic::{AbleToAttackType, CanAttackResult, GameLogic, ObjectId, Player, Team};
use glam::Vec3;
use std::time::{Duration, UNIX_EPOCH};

fn command(
    command_id: u32,
    command_type: CommandType,
    selected_units: Vec<ObjectId>,
) -> GameCommand {
    GameCommand {
        command_type,
        player_id: 0,
        command_id,
        timestamp: UNIX_EPOCH + Duration::from_secs(command_id as u64),
        selected_units,
        modifier_keys: ModifierKeys::default(),
    }
}

fn seed() -> [u32; 6] {
    [
        0x12345678, 0x9abcdef0, 0x13579bdf, 0x2468ace0, 0xfedcba98, 0x76543210,
    ]
}

fn baseline_trace(command_order_reversed: bool) -> Vec<FrameTrace> {
    let mut frame_10_commands = vec![
        command(
            2,
            CommandType::AttackObject {
                target_id: ObjectId(20),
            },
            vec![ObjectId(10)],
        ),
        command(
            1,
            CommandType::MoveTo {
                destination: Vec3::new(128.0, 0.0, 256.0),
                waypoints: Vec::new(),
            },
            vec![ObjectId(10)],
        ),
    ];
    if command_order_reversed {
        frame_10_commands.reverse();
    }

    vec![
        FrameTrace::new(
            10,
            seed(),
            frame_10_commands,
            vec![
                trace_object(
                    ObjectId(20),
                    "GLAInfantryRebel",
                    Team::GLA,
                    256.0,
                    256.0,
                    100.0,
                ),
                trace_object(
                    ObjectId(10),
                    "AmericaVehicleHumvee",
                    Team::USA,
                    100.0,
                    200.0,
                    360.0,
                ),
            ],
            None,
        ),
        FrameTrace::new(
            11,
            seed(),
            Vec::new(),
            vec![
                trace_object(
                    ObjectId(10),
                    "AmericaVehicleHumvee",
                    Team::USA,
                    104.0,
                    204.0,
                    360.0,
                ),
                trace_object(
                    ObjectId(20),
                    "GLAInfantryRebel",
                    Team::GLA,
                    256.0,
                    256.0,
                    70.0,
                ),
            ],
            None,
        ),
    ]
}

fn trace_object(
    id: ObjectId,
    template: &str,
    team: Team,
    x: f32,
    z: f32,
    health: f32,
) -> TraceObject {
    TraceObject {
        id,
        template: template.to_string(),
        team,
        position: Vec3::new(x, 0.0, z),
        orientation: 0.0,
        health,
        max_health: health,
        status_bits: 0,
        ai_state: "Idle".to_string(),
        target: None,
        target_location: None,
        construction_percent: 1.0,
    }
}

fn traced_game_logic() -> (GameLogic, ObjectId, ObjectId) {
    let mut game_logic = GameLogic::new();
    game_logic
        .admit_object_ini_sources([(
            "TraceObjects.ini".into(),
            r#"
Object TraceHumvee
    KindOf = VEHICLE SELECTABLE CAN_ATTACK
    Body = ActiveBody Body
        MaxHealth = 360
        InitialHealth = 360
    End
    Behavior = AIUpdateInterface Brain
    End
    WeaponSet
        Conditions = NONE
        Weapon = PRIMARY TraceGun
    End
End
Object TraceTechnical
    KindOf = VEHICLE SELECTABLE
    Body = ActiveBody Body
        MaxHealth = 240
        InitialHealth = 240
    End
End
"#
            .into(),
        )])
        .unwrap();
    let mut weapon = generals_sim::weapon::WeaponDefinition::new("TraceGun".into());
    weapon.primary_damage = 25.0;
    weapon.attack_range = 100.0;
    weapon.projectile_name = "NONE".into();
    game_logic
        .admit_receiving_weapon_snapshot(vec![("TraceGun".into(), weapon)])
        .unwrap();

    let mut source_player = Player::new(0, Team::USA, "USA", true);
    let mut target_player = Player::new(1, Team::GLA, "GLA", false);
    // Distinct factions alone do not declare enemies for owner-admitted units.
    source_player.alliance_team = 0;
    target_player.alliance_team = 1;
    game_logic.add_player(source_player);
    game_logic.add_player(target_player);
    let humvee = game_logic
        .create_object("TraceHumvee", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("humvee should spawn");
    let technical = game_logic
        // Keep the fixture inside the retail close-range LOS bypass. The
        // differential trace is meant to exercise command/combat state, not
        // depend on whichever terrain/path grid another test initialized.
        .create_object("TraceTechnical", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("technical should spawn");

    let source = game_logic.get_object(humvee).expect("humvee exists");
    let target = game_logic.get_object(technical).expect("technical exists");
    assert_eq!(source.owner_player_id, Some(0));
    assert_eq!(target.owner_player_id, Some(1));
    assert_eq!(source.weapon_name_for_slot(0), Some("TraceGun"));
    let admitted_weapon = source.weapon.as_ref().expect("authored weapon is admitted");
    assert_eq!(admitted_weapon.damage, 25.0);
    assert_eq!(admitted_weapon.range, 100.0);
    assert_eq!(source.fire_intent_count, 0);
    assert_eq!(source.weapon_discharge_marker().sequence, 0);
    assert_eq!(source.health.current, 360.0);
    assert_eq!(target.health.current, 240.0);
    assert_trace_attack_legal(&game_logic, humvee, technical);

    (game_logic, humvee, technical)
}

fn assert_trace_attack_legal(game_logic: &GameLogic, source: ObjectId, target: ObjectId) {
    use game_engine::common::game_common::Relationship;
    assert_eq!(game_logic.player_relationship(0, 1), Relationship::Enemies);
    assert_eq!(game_logic.player_relationship(1, 0), Relationship::Enemies);
    assert_eq!(
        game_logic.get_able_to_attack_specific_object(
            source,
            target,
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible
    );
}

fn assert_trace_discharge(
    game_logic: &GameLogic,
    source: ObjectId,
    target: ObjectId,
    first_processed_frame: u32,
    traces: &[&FrameTrace],
) {
    let source = game_logic
        .get_object(source)
        .expect("shooter remains admitted");
    let marker = source.weapon_discharge_marker();
    assert!(source.fire_intent_count > 0, "attack must produce a shot");
    assert!(marker.sequence > 0, "shot must be an accepted discharge");
    assert_eq!(source.last_fire_victim_host, target.0);
    assert_eq!(source.last_fire_slot, 0);
    assert_eq!(source.last_fire_damage, 25.0);
    assert_eq!(marker.weapon_slot, 0);
    assert_eq!(source.last_fire_frame, marker.logic_frame);
    assert!((first_processed_frame..game_logic.get_frame()).contains(&marker.logic_frame));
    // The shot is stamped during simulation; captures use the incremented frame.
    assert!(
        traces
            .iter()
            .any(|trace| trace.frame == marker.logic_frame + 1)
    );
    println!(
        "trace combat: processed={} capture={} shots={} marker={marker:?} target_health={}",
        marker.logic_frame,
        marker.logic_frame + 1,
        source.fire_intent_count,
        game_logic.get_object(target).unwrap().health.current,
    );
}

#[test]
fn frame_trace_is_stable_across_command_and_object_ordering() {
    let trace_a = baseline_trace(false);
    let trace_b = baseline_trace(true);

    assert_eq!(trace_a, trace_b);
    assert_eq!(trace_a[0].commands[0].command_id, 1);
    assert_eq!(trace_a[0].objects[0].id, ObjectId(10));
}

#[test]
fn frame_trace_reports_first_divergent_frame() {
    let expected = baseline_trace(false);
    let mut actual = baseline_trace(false);
    actual[1].objects[1].health = 69.0;
    actual[1].crc = calculate_frame_crc(
        actual[1].frame,
        &actual[1].rng_seed,
        &actual[1].commands,
        &actual[1].objects,
        &actual[1].players,
        actual[1].victory_state.as_deref(),
    );

    let (expected_frame, actual_frame) =
        first_trace_difference(&expected, &actual).expect("frame 11 should diverge");

    assert_eq!(expected_frame.frame, 11);
    assert_eq!(actual_frame.frame, 11);
    assert_ne!(expected_frame.crc, actual_frame.crc);
}

#[test]
fn frame_trace_compare_reports_crc_mismatch_with_frame_context() {
    let expected = baseline_trace(false);
    let mut actual = baseline_trace(false);
    actual[1].objects[1].health = 69.0;
    actual[1].crc = calculate_frame_crc(
        actual[1].frame,
        &actual[1].rng_seed,
        &actual[1].commands,
        &actual[1].objects,
        &actual[1].players,
        actual[1].victory_state.as_deref(),
    );

    let difference = compare_frame_traces(&expected, &actual).expect_err("frame 11 should diverge");

    assert_eq!(
        difference,
        TraceDifference::FrameCrc {
            index: 1,
            left_frame: 11,
            right_frame: 11,
            left_crc: expected[1].crc,
            right_crc: actual[1].crc,
        }
    );
}

#[test]
fn frame_trace_compare_reports_length_mismatch_after_common_prefix() {
    let expected = baseline_trace(false);
    let actual = expected[..1].to_vec();

    let difference =
        compare_frame_traces(&expected, &actual).expect_err("missing frame should diverge");

    assert_eq!(
        difference,
        TraceDifference::Length {
            matching_frames: 1,
            left_len: 2,
            right_len: 1,
        }
    );
}

#[test]
fn detailed_trace_reports_first_rng_state_event_and_xfer_byte() {
    let baseline = baseline_trace(false);

    let mut rng_changed = baseline.clone();
    rng_changed[0].rng_seed[2] ^= 1;
    let difference = first_trace_field_difference(&baseline, &rng_changed).unwrap();
    assert_eq!(difference.category, "rng");
    assert_eq!(difference.path, "rng[2]");

    let mut state_changed = baseline.clone();
    state_changed[0].objects[0].health -= 1.0;
    let difference = first_trace_field_difference(&baseline, &state_changed).unwrap();
    assert_eq!(difference.category, "objects");
    assert!(difference.path.ends_with(".health"));

    let mut event_changed = baseline.clone();
    event_changed[0].events.push(TraceEvent {
        kind: "Audio".to_string(),
        source: Some(ObjectId(10)),
        target: None,
        payload: "WeaponFire".to_string(),
    });
    let difference = first_trace_field_difference(&baseline, &event_changed).unwrap();
    assert_eq!(difference.category, "events");
    assert!(difference.path.starts_with("events[0]"));

    let mut xfer_changed = baseline.clone();
    xfer_changed[0].xfer_bytes = vec![1, 2, 3];
    let difference = first_trace_field_difference(&baseline, &xfer_changed).unwrap();
    assert_eq!(difference.category, "xfer");
    assert_eq!(difference.path, "xfer[0]");
}

#[test]
fn frame_trace_captures_real_game_logic_command_and_damage_frames() {
    let (mut game_logic, humvee, technical) = traced_game_logic();
    let attack = command(
        1,
        CommandType::AttackObject {
            target_id: technical,
        },
        vec![humvee],
    );

    assert_trace_attack_legal(&game_logic, humvee, technical);
    let first_processed_frame = game_logic.get_frame();
    game_logic.queue_command(attack.clone());
    game_logic.update();
    let frame_1 = FrameTrace::from_game_logic(&game_logic, vec![attack], None);

    game_logic.update();
    let frame_2 = FrameTrace::from_game_logic(&game_logic, Vec::new(), None);

    assert_eq!(frame_1.frame, 1);
    assert_eq!(frame_1.commands[0].command_id, 1);
    assert_ne!(frame_1.crc, frame_2.crc);

    let traced_technical = frame_2
        .objects
        .iter()
        .find(|object| object.id == technical)
        .expect("technical should be traced");
    assert!(traced_technical.health < 240.0);
    assert_trace_discharge(
        &game_logic,
        humvee,
        technical,
        first_processed_frame,
        &[&frame_1, &frame_2],
    );
}

#[test]
fn trace_scenario_runs_scheduled_commands_before_each_frame_capture() {
    let (mut game_logic, humvee, technical) = traced_game_logic();
    let scenario = TraceScenario::new(seed(), 3).with_commands(
        1,
        vec![command(
            7,
            CommandType::AttackObject {
                target_id: technical,
            },
            vec![humvee],
        )],
    );

    assert_trace_attack_legal(&game_logic, humvee, technical);
    let first_processed_frame = game_logic.get_frame();
    let trace = run_trace_scenario(&mut game_logic, &scenario).unwrap();

    assert_eq!(trace.len(), 3);
    assert_eq!(trace[0].frame, 1);
    assert_eq!(trace[0].commands.len(), 1);
    assert_eq!(trace[0].commands[0].command_id, 7);
    assert!(trace[1].commands.is_empty());
    assert_ne!(trace[0].crc, trace[2].crc);

    let final_technical = trace[2]
        .objects
        .iter()
        .find(|object| object.id == technical)
        .expect("technical should be traced");
    assert!(final_technical.health < 240.0);
    assert_trace_discharge(
        &game_logic,
        humvee,
        technical,
        first_processed_frame,
        &trace.iter().collect::<Vec<_>>(),
    );
}

#[test]
fn frame_trace_captures_player_progression_and_scorekeeper() {
    let mut player = Player::new(3, Team::GLA, "GLA", false);
    player.rank_level = 4;
    player.skill_points = 375;
    player.science_purchase_points = 7;
    player.add_money_earned(525);
    let trace = TracePlayer::from_player(&player);
    assert_eq!((trace.rank_level, trace.skill_points, trace.science_purchase_points), (4, 375, 7));
    assert_eq!(trace.total_score, 525);
}

#[test]
fn frame_trace_captures_player_economy_state_in_crc() {
    let mut player_a = TracePlayer {
        id: 1,
        name: "GLA".to_string(),
        side: "GLA".to_string(),
        base_side: "GLA".to_string(),
        player_type: "Computer".to_string(),
        money: 5_000,
        power: 0,
        low_power: false,
        has_radar: false,
        is_dead: false,
        rank_level: 1,
        skill_points: 0,
        science_purchase_points: 0,
        total_score: 0,
    };
    let player_b = TracePlayer {
        id: 0,
        name: "USA".to_string(),
        side: "America".to_string(),
        base_side: "America".to_string(),
        player_type: "Human".to_string(),
        money: 10_000,
        power: 5,
        low_power: false,
        has_radar: true,
        is_dead: false,
        rank_level: 1,
        skill_points: 0,
        science_purchase_points: 0,
        total_score: 0,
    };

    let trace_a = FrameTrace::new_with_players(
        1,
        seed(),
        Vec::new(),
        Vec::new(),
        vec![player_a.clone(), player_b.clone()],
        None,
    );
    let trace_b = FrameTrace::new_with_players(
        1,
        seed(),
        Vec::new(),
        Vec::new(),
        vec![player_b, player_a.clone()],
        None,
    );

    assert_eq!(trace_a, trace_b);
    assert_eq!(trace_a.players[0].id, 0);

    player_a.money -= 500;
    let trace_c =
        FrameTrace::new_with_players(1, seed(), Vec::new(), Vec::new(), vec![player_a], None);

    assert_ne!(trace_a.crc, trace_c.crc);
}
