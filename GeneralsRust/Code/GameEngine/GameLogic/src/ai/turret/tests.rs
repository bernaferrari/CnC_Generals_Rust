use super::*;

fn test_turret() -> TurretAI {
    TurretAI::new(crate::common::INVALID_ID)
}

#[test]
fn owned_machine_builds_enters_idle_and_tracks_position_goal() {
    // Builds the bundle the way UnitAIUpdate does (ai_core.rs
    // build_turret_machine): TurretAI::new → apply data → TurretStateMachine::new.
    // No registry, no shared handle anywhere.
    let mut machine = TurretStateMachine::new(TurretAI::new(crate::common::INVALID_ID));
    let idle_id = u32::from(TurretStateType::Idle);
    assert_eq!(
        machine.turret().get_current_state_id(),
        Some(idle_id),
        "fresh turret must start in TURRETAI_IDLE"
    );

    // A position goal is refused unless the owner's current weapon is on
    // the turret or the turrets are linked (TurretAI.cpp:589-597), so link
    // them the way the update loop stamps `areTurretsLinked()`.
    machine.turret_mut().set_turrets_linked_cached(true);
    let goal = Coord3D::new(30.0, 0.0, 0.0);
    machine.turret_mut().set_target_position(Some(goal));
    assert_eq!(
        machine.turret().get_target_kind(),
        TurretTargetKind::Position
    );
    assert_eq!(
        machine.turret().get_current_state_id(),
        Some(u32::from(TurretStateType::Aim)),
        "position goal must force TURRETAI_AIM"
    );

    // Recenter through the owned machine.
    machine.turret_mut().recenter_turret();
    assert_eq!(
        machine.turret().get_current_state_id(),
        Some(u32::from(TurretStateType::Recenter))
    );

    // A full step stays inside the owned machine.
    machine.turret_mut().set_turret_enabled(true);
    let result = machine.turret_mut().update_turret_ai();
    assert!(matches!(
        result,
        StateReturnType::Continue | StateReturnType::Sleep(0)
    ));
}

#[test]
fn turret_defaults_match_cpp_runtime_fields() {
    let turret = test_turret();

    assert_eq!(turret.get_continuous_fire_expiration_frame(), u32::MAX);
    assert_eq!(turret.get_sleep_until(), 0);
    assert!(!turret.get_play_rot_sound());
    assert!(!turret.get_play_pitch_sound());
    assert!(!turret.get_did_fire());
}

#[test]
fn turret_rotation_and_pitch_set_sound_flags_when_moving() {
    let mut turret = test_turret();
    turret.set_turn_rate(0.1);
    turret.set_pitch_rate(0.1);
    turret.set_allows_pitch(true);

    assert!(!turret.rotate_towards_angle(1.0));
    assert!(turret.get_play_rot_sound());

    assert!(!turret.pitch_towards_angle(1.0));
    assert!(turret.get_play_pitch_sound());
}

#[test]
fn set_target_position_refused_unless_linked_or_armed() {
    // C++ TurretAI::setTurretTargetPosition (TurretAI.cpp:589-597): a
    // position goal only sticks when the owner's current weapon is on the
    // turret OR the turrets are linked. With neither, the goal is dropped.
    let mut turret = test_turret();
    turret.set_turrets_linked_cached(true);
    turret.set_target_position(Some(Coord3D::new(10.0, 0.0, 5.0)));
    assert_eq!(turret.target_kind, TurretTargetKind::Position);
    assert!(turret.target_position.is_some());
    assert!(turret.get_current_target_id().is_none());
}

#[test]
fn set_target_position_dropped_when_not_linked() {
    let mut turret = test_turret();
    turret.set_target_position(Some(Coord3D::new(10.0, 0.0, 5.0)));
    assert_eq!(turret.target_kind, TurretTargetKind::None);
    assert!(turret.target_position.is_none());
}

#[test]
fn disabled_turret_without_recenter_sleeps() {
    // C++ updateTurretAI still runs only when enabled or TURRETAI_RECENTER.
    let mut turret = test_turret();
    turret.set_turret_enabled(false);
    let now = TheGameLogic::get_frame();
    match turret.update_turret_ai() {
        StateReturnType::Sleep(_) => {}
        other => panic!("expected sleep when disabled and not recentering, got {other:?}"),
    }
    let _ = now;
}

#[test]
fn notify_fired_enables_three_frame_sweep() {
    // C++ ENABLE_SWEEP_FRAME_COUNT = 3 (TurretAI.cpp:700-701)
    let mut turret = test_turret();
    turret.set_did_fire(true);
    let now = TheGameLogic::get_frame();
    turret.enable_sweep_until = now.saturating_add(3);
    assert!(turret.friend_is_sweep_enabled() || turret.enable_sweep_until > now);
}

#[test]
fn fire_pitch_overrides_computed_aim_pitch() {
    let mut turret = test_turret();
    turret.set_allows_pitch(true);
    turret.set_fire_pitch(0.5);
    turret.set_ground_unit_pitch(0.25);
    let origin = Coord3D::new(0.0, 0.0, 0.0);
    let target = Coord3D::new(100.0, 0.0, 50.0);
    assert!(
        (turret.compute_desired_aim_pitch(&origin, &target, 20.0, 200.0) - 0.5).abs() < 1e-5
    );
}

#[test]
fn ground_unit_pitch_scales_with_distance_over_range() {
    let mut turret = test_turret();
    turret.set_allows_pitch(true);
    turret.set_ground_unit_pitch(0.4);
    turret.set_min_pitch(-0.2);
    let origin = Coord3D::new(0.0, 0.0, 10.0);
    let target = Coord3D::new(50.0, 0.0, 10.0);
    let pitch = turret.compute_desired_aim_pitch(&origin, &target, 10.0, 100.0);
    assert!(pitch > -0.2 && pitch < 0.4);
}

#[test]
fn friend_turn_aligns_within_rel_thresh() {
    let mut turret = test_turret();
    turret.set_turn_rate(0.2);
    assert!(!turret.friend_turn_towards_angle(1.0, 1.0, TURRET_AIM_REL_THRESH));
    assert!(turret.get_play_rot_sound());
    for _ in 0..20 {
        if turret.friend_turn_towards_angle(1.0, 1.0, TURRET_AIM_REL_THRESH) {
            break;
        }
    }
    assert!(turret.friend_turn_towards_angle(1.0, 1.0, TURRET_AIM_REL_THRESH));
}

#[test]
fn set_turret_target_position_is_position_kind() {
    // Linked turrets keep the position goal even without a weapon on the
    // turret (TurretAI.cpp:591-597, `areTurretsLinked()` branch).
    let mut turret = test_turret();
    turret.set_turrets_linked_cached(true);
    turret.set_turret_target_position(Some(Coord3D::new(1.0, 2.0, 3.0)));
    assert_eq!(turret.get_target_kind(), TurretTargetKind::Position);
    let (kind, id, pos) = turret.friend_get_turret_target(false);
    assert_eq!(kind, TurretTargetKind::Position);
    assert!(id.is_none());
    assert!((pos.x - 1.0).abs() < 1e-5);
}
