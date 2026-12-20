use super::mood::scale_strategy_center_search_and_destroy_sight;
use super::*;

#[test]
fn idle_scan_random_draws_stay_with_the_receiving_world() {
    let world_a = game_engine::common::random_value::SessionRandom::default();
    let world_b = game_engine::common::random_value::SessionRandom::default();
    world_a.seed_random(0x51A7);
    world_b.seed_random(0x51A7);
    let untouched_b = world_b.seed_words();

    let interval_a = idle_scan_interval_frames(&world_a);
    assert_eq!(world_b.seed_words(), untouched_b);
    let interval_b = idle_scan_interval_frames(&world_b);
    assert_eq!(interval_a, interval_b);

    let offset_a = idle_scan_desired_offset_deg(&world_a);
    assert_ne!(world_a.seed_words(), world_b.seed_words());
    let offset_b = idle_scan_desired_offset_deg(&world_b);
    assert!((offset_a - offset_b).abs() < f32::EPSILON);
    assert_eq!(world_a.seed_words(), world_b.seed_words());
}

#[test]
fn battle_plan_constants_match_retail_residual() {
    assert!((BOMBARDMENT_DAMAGE_MULT - 1.20).abs() < 0.001);
    assert!((HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR - 0.9).abs() < 0.001);
    assert!((SEARCH_AND_DESTROY_RANGE_MULT - 1.20).abs() < 0.001);
    assert!((SEARCH_AND_DESTROY_SIGHT_RANGE_SCALAR - 1.2).abs() < 0.001);
    assert!((STRATEGY_CENTER_HOLD_THE_LINE_MAX_HEALTH_SCALAR - 2.0).abs() < 0.001);
    assert!((STRATEGY_CENTER_SEARCH_AND_DESTROY_SIGHT_SCALAR - 2.0).abs() < 0.001);
    assert_eq!(BATTLE_PLAN_PARALYZE_TIME_MS, 5000);
    assert_eq!(BATTLE_PLAN_PARALYZE_FRAMES, 150);
    assert!((STRATEGY_CENTER_GUN_DAMAGE - 200.0).abs() < 0.001);
    assert!((STRATEGY_CENTER_GUN_PRIMARY_RADIUS - 25.0).abs() < 0.001);
    assert!((STRATEGY_CENTER_GUN_RANGE - 400.0).abs() < 0.001);
    assert!((STRATEGY_CENTER_GUN_MIN_RANGE - 100.0).abs() < 0.001);
    assert_eq!(STRATEGY_CENTER_GUN_DELAY_FRAMES, 210);
    let gun = strategy_center_gun_weapon();
    assert!((gun.damage - 200.0).abs() < 0.001);
    assert!((gun.range - 400.0).abs() < 0.001);
    assert!((gun.min_range - 100.0).abs() < 0.001);
    assert!((gun.reload_time - 7.0).abs() < 0.001);
    assert!(strategy_center_gun_in_range(150.0));
    assert!(!strategy_center_gun_in_range(50.0));
    assert!(!strategy_center_gun_in_range(500.0));
    assert!((strategy_center_gun_damage_at(10.0) - 200.0).abs() < 0.001);
    assert!((strategy_center_gun_damage_at(30.0) - 0.0).abs() < 0.001);
    assert_eq!(battle_plan_paralyze_frames_from_ms(5000), 150);
    assert_eq!(battle_plan_paralyze_until_frame(10), 160);
    assert!(!BATTLE_PLAN_BOMBARDMENT_AUDIO.is_empty());
    assert!(!BATTLE_PLAN_HOLD_THE_LINE_AUDIO.is_empty());
    assert!(!BATTLE_PLAN_SEARCH_AND_DESTROY_AUDIO.is_empty());
    // StealthDetectorUpdate residual (Strategy Center ModuleTag_16).
    assert!((STRATEGY_CENTER_STEALTH_DETECTION_RANGE - 500.0).abs() < 0.001);
    assert_eq!(STRATEGY_CENTER_STEALTH_DETECTION_RATE_MS, 500);
    assert_eq!(STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES, 15);
    assert_eq!(STRATEGY_CENTER_STEALTH_DETECTION_HOLD_FRAMES, 16);
    assert!(STRATEGY_CENTER_SEARCH_AND_DESTROY_DETECTS_STEALTH);
    assert!(strategy_center_stealth_detector_enabled_for_plan(
        HostBattlePlan::SearchAndDestroy
    ));
    assert!(!strategy_center_stealth_detector_enabled_for_plan(
        HostBattlePlan::Bombardment
    ));
    assert!(!strategy_center_stealth_detector_enabled_for_plan(
        HostBattlePlan::HoldTheLine
    ));
    assert!((strategy_center_stealth_detection_range_when_enabled() - 500.0).abs() < 0.001);
    // Pack/unpack door animation residual (AnimationTime 7000ms → 210 frames).
    assert_eq!(BATTLE_PLAN_ANIMATION_TIME_MS, 7000);
    assert_eq!(BATTLE_PLAN_ANIMATION_FRAMES, 210);
    assert_eq!(BATTLE_PLAN_TRANSITION_IDLE_FRAMES, 0);
    assert_eq!(BATTLE_PLAN_TURRET_RECENTER_FRAMES, 30);
    assert_eq!(battle_plan_animation_frames_from_ms(7000), 210);
    assert_eq!(battle_plan_animation_ready_frame(10), 220);
    assert_eq!(
        HostBattlePlan::Bombardment.door_opening(),
        HostBattlePlanDoor::Door1Opening
    );
    assert_eq!(
        HostBattlePlan::HoldTheLine.door_waiting(),
        HostBattlePlanDoor::Door2WaitingToClose
    );
    assert_eq!(
        HostBattlePlan::SearchAndDestroy.door_closing(),
        HostBattlePlanDoor::Door3Closing
    );
    // Turret natural-position residual gate.
    assert!(strategy_center_turret_is_natural(false, false, None));
    assert!(strategy_center_turret_is_natural(false, false, Some(30)));
    assert!(!strategy_center_turret_is_natural(true, false, None));
    assert!(!strategy_center_turret_is_natural(false, true, None));
    assert!(!strategy_center_turret_is_natural(false, false, Some(5)));
    // Pitch/yaw natural-position residual (NaturalTurretAngle -90 / Pitch 45).
    assert!((STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG - (-90.0)).abs() < 0.001);
    assert!((STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG - 45.0).abs() < 0.001);
    assert!((STRATEGY_CENTER_FIRE_PITCH_DEG - 45.0).abs() < 0.001);
    assert!((STRATEGY_CENTER_TURRET_TURN_DEG_PER_FRAME - 2.0).abs() < 0.001);
    assert!((STRATEGY_CENTER_TURRET_PITCH_DEG_PER_FRAME - 2.0).abs() < 0.001);
    assert!(turret_angles_are_natural(-90.0, 45.0));
    assert!(!turret_angles_are_natural(0.0, 45.0));
    assert!(!turret_angles_are_natural(-90.0, 0.0));
    assert!(!strategy_center_turret_is_natural_with_angles(
        false, false, None, 0.0, 45.0
    ));
    // 60° off natural → 30 frames at 2 deg/frame.
    assert_eq!(turret_recenter_frames_for_angles(-30.0, 45.0), 30);
    let (a1, p1) = step_turret_toward_natural(-30.0, 45.0);
    assert!((a1 - (-32.0)).abs() < 0.001);
    assert!((p1 - 45.0).abs() < 0.001);
    let (aim_a, aim_p) = strategy_center_turret_aim_at(0.0, 0.0, 100.0, 0.0);
    assert!((aim_p - 45.0).abs() < 0.001);
    assert!(!turret_angles_are_natural(aim_a, aim_p) || aim_a.abs() < 0.001);
    // Busy-only non-natural with natural angles → fixed 30 coast.
    assert_eq!(
        strategy_center_turret_recenter_frames(true, -90.0, 45.0),
        BATTLE_PLAN_TURRET_RECENTER_FRAMES
    );
    assert_eq!(
        strategy_center_turret_recenter_frames(false, -30.0, 45.0),
        30
    );

    // TurretAI idle-scan residual matrix (Min/MaxIdleScanAngle/Interval).
    assert_eq!(STRATEGY_CENTER_MIN_IDLE_SCAN_INTERVAL_FRAMES, 15);
    assert_eq!(STRATEGY_CENTER_MAX_IDLE_SCAN_INTERVAL_FRAMES, 30);
    assert!((STRATEGY_CENTER_MIN_IDLE_SCAN_ANGLE_DEG - 0.0).abs() < 0.001);
    assert!((STRATEGY_CENTER_MAX_IDLE_SCAN_ANGLE_DEG - 60.0).abs() < 0.001);
    let random = game_engine::common::random_value::SessionRandom::default();
    let expected_random = game_engine::common::random_value::SessionRandom::default();
    random.seed_random(0xC0FFEE);
    expected_random.seed_random(0xC0FFEE);
    let expected_iv = expected_random.next_int(
        STRATEGY_CENTER_MIN_IDLE_SCAN_INTERVAL_FRAMES as i32,
        STRATEGY_CENTER_MAX_IDLE_SCAN_INTERVAL_FRAMES as i32,
    ) as u32;
    assert_eq!(idle_scan_interval_frames(&random), expected_iv);
    // TurretAI.cpp:1264 GameLogicRandomValue(min, max): the interval is the
    // draw itself, across the whole authored range.
    for want in [
        STRATEGY_CENTER_MIN_IDLE_SCAN_INTERVAL_FRAMES,
        (STRATEGY_CENTER_MIN_IDLE_SCAN_INTERVAL_FRAMES
            + STRATEGY_CENTER_MAX_IDLE_SCAN_INTERVAL_FRAMES)
            / 2,
        STRATEGY_CENTER_MAX_IDLE_SCAN_INTERVAL_FRAMES,
    ] {
        random.script_int(
            STRATEGY_CENTER_MIN_IDLE_SCAN_INTERVAL_FRAMES as i32,
            STRATEGY_CENTER_MAX_IDLE_SCAN_INTERVAL_FRAMES as i32,
            want as i32,
        );
        assert_eq!(idle_scan_interval_frames(&random), want);
    }
    random.seed_random(0xC0FFEE);
    expected_random.seed_random(0xC0FFEE);
    random.seed_random(0xBEEF);
    expected_random.seed_random(0xBEEF);
    let span = (STRATEGY_CENTER_MAX_IDLE_SCAN_ANGLE_DEG
        - STRATEGY_CENTER_MIN_IDLE_SCAN_ANGLE_DEG)
        .max(0.0);
    let mut expected_off =
        STRATEGY_CENTER_MIN_IDLE_SCAN_ANGLE_DEG + expected_random.next_real(0.0, span);
    if expected_random.next_int(0, 1) == 0 {
        expected_off = -expected_off;
    }
    let off = idle_scan_desired_offset_deg(&random);
    assert!((off - expected_off).abs() < 0.001);
    let expected_abs =
        normalize_angle_deg(STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG + expected_off);
    random.seed_random(0xBEEF);
    assert!((idle_scan_desired_angle_deg(&random) - expected_abs).abs() < 0.001);
    // Idle-scan step toward desired: from natural toward -60 at 2 deg/frame.
    let (sa, sp) = step_turret_toward_angles(-90.0, 45.0, -60.0, 45.0);
    assert!((sa - (-88.0)).abs() < 0.001);
    assert!((sp - 45.0).abs() < 0.001);
    assert!(turret_angles_at(-60.0, 45.0, -60.0, 45.0));
    assert!(!turret_angles_at(-90.0, 45.0, -60.0, 45.0));
    // HoldTurret residual: default RecenterTime 60 frames.
    assert_eq!(STRATEGY_CENTER_RECENTER_TIME_FRAMES, 60);
    assert_eq!(hold_turret_until_frame(10), 70);
    assert!(!hold_turret_elapsed(69, 70));
    assert!(hold_turret_elapsed(70, 70));
    assert!(hold_turret_elapsed(71, 70));
    assert!(!hold_turret_elapsed(100, 0));

    // TurretAI idle mood-target residual matrix.
    assert!(strategy_center_mood_target_eligible(
        true, true, false, false
    ));
    assert!(!strategy_center_mood_target_eligible(
        false, true, false, false
    )); // no Bombardment
    assert!(!strategy_center_mood_target_eligible(
        true, true, true, false
    )); // busy
    assert!(!strategy_center_mood_target_eligible(
        true, true, false, true
    )); // already mood
    assert!(strategy_center_mood_target_enemy_legal(
        true, false, false, false, false, 150.0
    ));
    assert!(!strategy_center_mood_target_enemy_legal(
        true, false, false, false, false, 50.0
    )); // below min
    assert!(!strategy_center_mood_target_enemy_legal(
        true, false, false, false, true, 150.0
    )); // air
    assert!(strategy_center_mood_target_should_clear(true, true, false)); // OOR
    assert!(strategy_center_mood_target_should_clear(true, false, true)); // dead
    assert!(!strategy_center_mood_target_should_clear(true, true, true)); // still valid
    assert!(!strategy_center_mood_target_should_clear(
        false, true, false
    )); // not mood-set

    // TurretAI mood matrix Sleep/Passive residual (AttitudeType).
    assert_eq!(HostAiAttitude::from_i8(-2), HostAiAttitude::Sleep);
    assert_eq!(HostAiAttitude::from_i8(-1), HostAiAttitude::Passive);
    assert_eq!(HostAiAttitude::from_i8(0), HostAiAttitude::Normal);
    assert_eq!(HostAiAttitude::from_i8(1), HostAiAttitude::Alert);
    assert_eq!(HostAiAttitude::from_i8(2), HostAiAttitude::Aggressive);
    assert_eq!(HostAiAttitude::from_i8(99), HostAiAttitude::Normal); // fail-closed
    assert!(HostAiAttitude::Sleep.idle_mood_ignore_all());
    assert!(!HostAiAttitude::Passive.idle_mood_ignore_all());
    assert!(HostAiAttitude::Passive.idle_mood_wait_for_attack());
    assert!(!HostAiAttitude::Normal.idle_mood_wait_for_attack());
    assert_eq!(
        strategy_center_idle_mood_adjustment(HostAiAttitude::Sleep),
        MAA_ACTION_OK | MAA_AFFECT_RANGE_IGNORE_ALL
    );
    assert_eq!(
        strategy_center_idle_mood_adjustment(HostAiAttitude::Passive),
        MAA_ACTION_OK | MAA_AFFECT_RANGE_WAIT_FOR_ATTACK
    );
    assert_eq!(
        strategy_center_idle_mood_adjustment(HostAiAttitude::Normal),
        MAA_ACTION_OK
    );
    // Sleep: no free acquire, no wait-for-attack.
    assert!(!strategy_center_mood_target_eligible_with_attitude(
        true,
        true,
        false,
        false,
        HostAiAttitude::Sleep,
        true, // even with last damage, Sleep ignores all
    ));
    // Passive without last damage: blocked.
    assert!(!strategy_center_mood_target_eligible_with_attitude(
        true,
        true,
        false,
        false,
        HostAiAttitude::Passive,
        false,
    ));
    // Passive with last damage source residual: allowed.
    assert!(strategy_center_mood_target_eligible_with_attitude(
        true,
        true,
        false,
        false,
        HostAiAttitude::Passive,
        true,
    ));
    // Normal free acquire.
    assert!(strategy_center_mood_target_eligible_with_attitude(
        true,
        true,
        false,
        false,
        HostAiAttitude::Normal,
        false,
    ));
    // Alert/Aggressive free acquire residual.
    assert!(strategy_center_mood_target_eligible_with_attitude(
        true,
        true,
        false,
        false,
        HostAiAttitude::Alert,
        false,
    ));
    assert!(strategy_center_mood_target_eligible_with_attitude(
        true,
        true,
        false,
        false,
        HostAiAttitude::Aggressive,
        false,
    ));

    // Turret bone pitch/yaw drawable residual.
    let bone = strategy_center_turret_bone_drawable(
        STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG,
        STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
    );
    assert!(bone.is_natural);
    assert!((bone.yaw_deg - (-90.0)).abs() < 0.001);
    assert!((bone.pitch_deg - 45.0).abs() < 0.001);
    let bone_fire = strategy_center_turret_bone_drawable(0.0, STRATEGY_CENTER_FIRE_PITCH_DEG);
    assert!(!bone_fire.is_natural || bone_fire.yaw_deg.abs() < 0.001);

    // VisionObjectName createVisionObject disabled in retail C++.
    assert!(!strategy_center_vision_object_spawn_enabled_in_retail());
    assert!(!STRATEGY_CENTER_VISION_OBJECT_NAME.is_empty());

    // Partition / AI vision mood range residual.
    assert!((STRATEGY_CENTER_BASE_VISION_RANGE - 400.0).abs() < 0.001);
    assert!((strategy_center_mood_vision_range(false) - 400.0).abs() < 0.001);
    assert!((strategy_center_mood_vision_range(true) - 800.0).abs() < 0.001);
    let (vision, shroud) = apply_strategy_center_search_and_destroy_sight(400.0, 400.0);
    assert!((vision - 800.0).abs() < 0.001);
    assert!((shroud - 800.0).abs() < 0.001);
    let (vision, shroud) = remove_strategy_center_search_and_destroy_sight(vision, shroud);
    assert!((vision - 400.0).abs() < 0.001);
    assert!((shroud - 400.0).abs() < 0.001);
    let (vision, shroud) =
        scale_strategy_center_search_and_destroy_sight(400.0, 400.0, 1.0, false);
    assert!((vision - 400.0).abs() < 0.001);
    assert!((shroud - 400.0).abs() < 0.001);
    assert!(strategy_center_mood_target_in_vision(400.0, 400.0));
    assert!(!strategy_center_mood_target_in_vision(401.0, 400.0));
    // Within vision but outside weapon min band → illegal.
    assert!(!strategy_center_mood_target_enemy_legal_with_vision(
        true, false, false, false, false, 50.0, 400.0,
    ));
    // Within vision + weapon band → legal.
    assert!(strategy_center_mood_target_enemy_legal_with_vision(
        true, false, false, false, false, 200.0, 400.0,
    ));
    // Outside vision residual → illegal even if in weapon max band.
    assert!(!strategy_center_mood_target_enemy_legal_with_vision(
        true, false, false, false, false, 200.0, 100.0,
    ));
    // Clear with vision residual.
    assert!(strategy_center_mood_target_should_clear_with_vision(
        true, true, true, false
    ));
    assert!(!strategy_center_mood_target_should_clear_with_vision(
        true, true, true, true
    ));
}

#[test]
fn door_residual_unpack_then_active_matrix() {
    let mut state = HostBattlePlanDoorState::new(ObjectId(1), 0);
    state.begin_unpack(HostBattlePlan::Bombardment, 0);
    assert_eq!(state.status, HostBattlePlanTransition::Unpacking);
    assert_eq!(state.door, HostBattlePlanDoor::Door1Opening);
    assert_eq!(state.next_ready_frame, BATTLE_PLAN_ANIMATION_FRAMES);
    // Mid-animation: no transition.
    assert!(state.tick(100).is_empty());
    assert_eq!(state.status, HostBattlePlanTransition::Unpacking);
    // Animation complete → ACTIVE / WAITING_TO_CLOSE + BecameActive.
    let events = state.tick(BATTLE_PLAN_ANIMATION_FRAMES);
    assert_eq!(state.status, HostBattlePlanTransition::Active);
    assert_eq!(state.door, HostBattlePlanDoor::Door1WaitingToClose);
    assert!(
        events.iter().any(|e| matches!(
            e,
            HostBattlePlanDoorEvent::BecameActive {
                plan: HostBattlePlan::Bombardment,
                ..
            }
        )),
        "unpack complete must emit BecameActive residual"
    );
}

#[test]
fn door_residual_pack_then_unpack_switch_matrix() {
    let mut reg = HostBattlePlanRegistry::new();
    let cid = ObjectId(7);
    let events = reg.begin_door_residual(
        cid,
        0,
        HostBattlePlan::Bombardment,
        0,
        true,
        BATTLE_PLAN_TURRET_RECENTER_FRAMES,
    );
    assert!(events.iter().any(|e| matches!(
        e,
        HostBattlePlanDoorEvent::Audio {
            event: BATTLE_PLAN_BOMBARDMENT_UNPACK_AUDIO,
            ..
        }
    )));
    assert_eq!(reg.door_transition_count(), 1);
    // Complete unpack residual.
    let events = reg.tick_door_residuals(BATTLE_PLAN_ANIMATION_FRAMES);
    assert_eq!(reg.door_active_count(), 1);
    assert!(events.iter().any(|e| matches!(
        e,
        HostBattlePlanDoorEvent::BecameActive {
            plan: HostBattlePlan::Bombardment,
            ..
        }
    )));
    let state = reg.door_state_for_center(cid).unwrap();
    assert_eq!(state.status, HostBattlePlanTransition::Active);
    assert_eq!(state.door, HostBattlePlanDoor::Door1WaitingToClose);
    // Switch to HoldTheLine with natural turret → PACKING door1 CLOSING.
    let pack_events = reg.begin_door_residual(
        cid,
        0,
        HostBattlePlan::HoldTheLine,
        300,
        true,
        BATTLE_PLAN_TURRET_RECENTER_FRAMES,
    );
    assert!(
        pack_events
            .iter()
            .any(|e| matches!(e, HostBattlePlanDoorEvent::BeganPacking { .. }))
    );
    assert!(pack_events.iter().any(|e| matches!(
        e,
        HostBattlePlanDoorEvent::Audio {
            event: BATTLE_PLAN_BOMBARDMENT_PACK_AUDIO,
            ..
        }
    )));
    let state = reg.door_state_for_center(cid).unwrap();
    assert_eq!(state.status, HostBattlePlanTransition::Packing);
    assert_eq!(state.door, HostBattlePlanDoor::Door1Closing);
    // Pack complete enters IDLE on that update; the next update unpacks
    // HoldTheLine even when TransitionIdleTime is zero.
    let events = reg.tick_door_residuals(300 + BATTLE_PLAN_ANIMATION_FRAMES);
    assert!(events.is_empty());
    let state = reg.door_state_for_center(cid).unwrap();
    assert_eq!(state.status, HostBattlePlanTransition::Idle);
    assert_eq!(state.door, HostBattlePlanDoor::None);
    let events = reg.tick_door_residuals(301 + BATTLE_PLAN_ANIMATION_FRAMES);
    assert!(events.iter().any(|e| matches!(
        e,
        HostBattlePlanDoorEvent::Audio {
            event: BATTLE_PLAN_HOLD_THE_LINE_UNPACK_AUDIO,
            ..
        }
    )));
    let state = reg.door_state_for_center(cid).unwrap();
    assert_eq!(state.status, HostBattlePlanTransition::Unpacking);
    assert_eq!(state.door, HostBattlePlanDoor::Door2Opening);
}

#[test]
fn door_residual_bombardment_recenter_before_pack_matrix() {
    let mut reg = HostBattlePlanRegistry::new();
    let cid = ObjectId(9);
    let _ = reg.begin_door_residual(
        cid,
        0,
        HostBattlePlan::Bombardment,
        0,
        true,
        BATTLE_PLAN_TURRET_RECENTER_FRAMES,
    );
    let _ = reg.tick_door_residuals(BATTLE_PLAN_ANIMATION_FRAMES);
    // Non-natural turret → recenter residual (pack deferred).
    let events = reg.begin_door_residual(
        cid,
        0,
        HostBattlePlan::HoldTheLine,
        300,
        false,
        BATTLE_PLAN_TURRET_RECENTER_FRAMES,
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, HostBattlePlanDoorEvent::BeganRecenter { .. }))
    );
    assert_eq!(reg.turret_recenter_count(), 1);
    let state = reg.door_state_for_center(cid).unwrap();
    assert!(state.centering_turret);
    assert_eq!(state.status, HostBattlePlanTransition::Active);
    assert_eq!(
        state.next_ready_frame,
        300 + BATTLE_PLAN_TURRET_RECENTER_FRAMES
    );
    // Recenter complete → PACKING.
    let events = reg.tick_door_residuals(300 + BATTLE_PLAN_TURRET_RECENTER_FRAMES);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, HostBattlePlanDoorEvent::BeganPacking { .. }))
    );
    let state = reg.door_state_for_center(cid).unwrap();
    assert_eq!(state.status, HostBattlePlanTransition::Packing);
    assert!(!state.centering_turret);
}

#[test]
fn stealth_detector_recorders_track_counts() {
    let mut reg = HostBattlePlanRegistry::new();
    assert_eq!(reg.stealth_detector_enable_count(), 0);
    reg.record_stealth_detector_enable();
    assert_eq!(reg.stealth_detector_enable_count(), 1);
    reg.record_stealth_detector_disable();
    assert_eq!(reg.stealth_detector_disable_count(), 1);
}

#[test]
fn strategy_center_name_matrix() {
    assert!(is_strategy_center_template("AmericaStrategyCenter"));
    assert!(is_strategy_center_template("USA_StrategyCenter"));
    assert!(is_strategy_center_template("SupW_AmericaStrategyCenter"));
    assert!(is_strategy_center_template("Lazr_AmericaStrategyCenter"));
    assert!(is_strategy_center_template("AirF_AmericaStrategyCenter"));
    assert!(is_strategy_center_template("TestStrategyCenter"));
    assert!(!is_strategy_center_template("AmericaCommandCenter"));
    assert!(!is_strategy_center_template("StrategyCenterGun"));
    assert!(!is_strategy_center_template("USA_Ranger"));
    assert!(!is_strategy_center_template("TestTank"));
}

#[test]
fn legal_battle_plan_member_matrix() {
    // infantry, vehicle, can_attack, structure, aircraft, dozer, drone, alive, same_team, under_construction
    assert!(is_legal_battle_plan_member(
        true, false, true, false, false, false, false, true, true, false
    ));
    assert!(is_legal_battle_plan_member(
        false, true, true, false, false, false, false, true, true, false
    ));
    assert!(is_legal_battle_plan_member(
        false, false, true, false, false, false, false, true, true, false
    ));
    // Invalid: structure
    assert!(!is_legal_battle_plan_member(
        false, false, true, true, false, false, false, true, true, false
    ));
    // Invalid: aircraft
    assert!(!is_legal_battle_plan_member(
        false, false, true, false, true, false, false, true, true, false
    ));
    // Invalid: dozer
    assert!(!is_legal_battle_plan_member(
        false, true, true, false, false, true, false, true, true, false
    ));
    // Invalid: drone
    assert!(!is_legal_battle_plan_member(
        false, true, true, false, false, false, true, true, true, false
    ));
    // Invalid: enemy / dead / construction
    assert!(!is_legal_battle_plan_member(
        true, false, true, false, false, false, false, true, false, false
    ));
    assert!(!is_legal_battle_plan_member(
        true, false, true, false, false, false, false, false, true, false
    ));
    assert!(!is_legal_battle_plan_member(
        true, false, true, false, false, false, false, true, true, true
    ));
}

#[test]
fn plan_multipliers_and_parse() {
    assert_eq!(HostBattlePlan::from_u8(1), HostBattlePlan::Bombardment);
    assert_eq!(HostBattlePlan::from_u8(2), HostBattlePlan::HoldTheLine);
    assert_eq!(HostBattlePlan::from_u8(3), HostBattlePlan::SearchAndDestroy);
    assert_eq!(HostBattlePlan::from_u8(99), HostBattlePlan::Bombardment); // fail-closed
    assert!((HostBattlePlan::Bombardment.army_damage_multiplier() - 1.20).abs() < 0.001);
    assert!((HostBattlePlan::HoldTheLine.army_armor_damage_scalar() - 0.9).abs() < 0.001);
    assert!((HostBattlePlan::SearchAndDestroy.army_range_multiplier() - 1.20).abs() < 0.001);
    assert!((HostBattlePlan::SearchAndDestroy.army_sight_range_scalar() - 1.2).abs() < 0.001);
    assert!(
        (HostBattlePlan::Bombardment.army_armor_damage_scalar() - 1.0).abs() < f32::EPSILON
    );
    assert!((HostBattlePlan::HoldTheLine.army_damage_multiplier() - 1.0).abs() < f32::EPSILON);
}

#[test]
fn registry_records_selection_effect_counts() {
    let mut reg = HostBattlePlanRegistry::new();
    assert_eq!(reg.selection_count(), 0);
    assert_eq!(reg.buff_count(), 0);
    let id = reg.alloc_id();
    reg.record_selection(
        HostBattlePlanSelection {
            id,
            player_id: 0,
            plan: HostBattlePlan::Bombardment,
            activate_frame: 0,
            strategy_center_id: None,
            buffs: 2,
            building_bonus: true,
            paralyzed: 2,
        },
        true,
    );
    assert_eq!(reg.selection_count(), 1);
    assert_eq!(reg.buff_count(), 2);
    assert_eq!(reg.building_bonus_count(), 1);
    assert_eq!(reg.paralyze_count(), 2);
    assert_eq!(
        reg.active_plan_for_player(0),
        Some(HostBattlePlan::Bombardment)
    );
}
#[test]
fn strategy_center_gun_target_gate() {
    assert!(is_legal_strategy_center_gun_target(
        true, false, false, false, true, false
    ));
    assert!(!is_legal_strategy_center_gun_target(
        true, true, false, false, true, false
    )); // same team
    assert!(!is_legal_strategy_center_gun_target(
        true, false, false, false, true, true
    )); // air
    assert!(!is_legal_strategy_center_gun_target(
        true, false, true, false, true, false
    )); // neutral
}

#[test]
fn turret_fire_recorder_tracks_counts() {
    let mut reg = HostBattlePlanRegistry::new();
    assert_eq!(reg.turret_fire_count(), 0);
    reg.record_turret_fire(2);
    assert_eq!(reg.turret_fire_count(), 1);
    assert_eq!(reg.turret_units_hit(), 2);
}

#[test]
fn strategy_center_gun_scatter_peels() {
    assert!((STRATEGY_CENTER_GUN_SCATTER - 15.0).abs() < 0.01);
    assert!((STRATEGY_CENTER_GUN_SCATTER_VS_INFANTRY - 15.0).abs() < 0.01);
    let aim = glam::Vec3::new(10.0, 0.0, 20.0);
    let (sc, applied) = strategy_center_gun_scatter_aim(aim, false, 31);
    assert!(applied);
    let d = ((sc.x - aim.x).powi(2) + (sc.z - aim.z).powi(2)).sqrt();
    assert!(d > 0.01 && d <= STRATEGY_CENTER_GUN_SCATTER + 0.01);
    let (sci, _) = strategy_center_gun_scatter_aim(aim, true, 31);
    let di = ((sci.x - aim.x).powi(2) + (sci.z - aim.z).powi(2)).sqrt();
    assert!(
        di > 0.01
            && di
                <= STRATEGY_CENTER_GUN_SCATTER + STRATEGY_CENTER_GUN_SCATTER_VS_INFANTRY + 0.01
    );
    assert!(strategy_center_gun_scatter_misses(67, 0.5, true));
    assert!(!strategy_center_gun_scatter_misses(67, 100.0, true));
    assert!(strategy_center_gun_scatter_misses(67, 0.5, false));
}
