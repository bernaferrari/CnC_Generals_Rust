use super::*;

#[test]
fn authored_1999_milliseconds_survive_camera_record_restore() {
    use crate::presentation_frame::camera::rotation::{RotationTime, RotationTiming};
    let timing =
        RotationTiming::milliseconds(1999, 0.033, 0.066, RotationTime { start: 2, end: 5 });
    assert_eq!(timing.duration_ms(), 1999);
    assert_eq!(timing.turn_frames, 60);
    let mut source = GameLogic::new();
    source
        .session_view
        .install_rotate(0.25, 1.999, 0.033, 0.066, 2.);
    assert_eq!(source.session_view.camera.rotation.duration_ms(), 1999);
    let saved = source.capture_camera_continuation().unwrap();
    let mut restored = GameLogic::new();
    restored
        .admit_camera_continuation(GameLogic::decode_camera_continuation(&saved).unwrap())
        .unwrap();
    assert_eq!(restored.session_view.camera.rotation.duration_ms(), 1999);
    assert_eq!(
        restored.session_view.camera.rotation,
        source.session_view.camera.rotation
    );
}

#[test]
fn near_zero_prefix_count_and_retained_curve_survive_save_and_shortened_expiry() {
    fn offer(world: &mut GameLogic) {
        world.headless_camera_view_offer(33).unwrap();
    }
    for (seconds, first_offers) in [(0.99, 1), (0.001, 10)] {
        let mut source = GameLogic::new();
        source.session_view.install_rotate(
            0.25,
            if first_offers == 1 { 0.132 } else { 0.99 },
            0.033,
            0.033,
            1.,
        );
        source.session_view.camera.rotation.time.end = 31;
        for _ in 0..first_offers {
            offer(&mut source);
        }
        let curve_before = source.session_view.camera.rotation;
        let frame_before = source.session_view.camera.camera_yaw_frame;
        let current_before = source.visual_speed_multiplier;
        let target = source.session_view.target;
        assert!(
            !source
                .session_view
                .install_look_toward(target, target, seconds, 0., 0., false, 99.)
        );
        assert_eq!(source.session_view.camera.camera_yaw_frame, frame_before);
        assert_eq!(
            source
                .session_view
                .camera
                .rotation
                .duration_seconds()
                .to_bits(),
            curve_before.duration_seconds().to_bits()
        );
        assert_eq!(
            source.session_view.camera.rotation.ease_in().to_bits(),
            curve_before.ease_in().to_bits()
        );
        assert_eq!(source.session_view.camera.rotation.time, curve_before.time);
        assert_eq!(
            source.session_view.camera.rotation.turn_frames,
            if first_offers == 1 { 30 } else { 1 }
        );
        let saved = source.capture_camera_continuation().unwrap();
        let mut restored = GameLogic::new();
        restored
            .admit_camera_continuation(GameLogic::decode_camera_continuation(&saved).unwrap())
            .unwrap();
        let mut peer = GameLogic::new();
        peer.session_view.install_rotate(1., 0.033, 0., 0., 17.);
        offer(&mut peer);
        offer(&mut source);
        offer(&mut restored);
        assert_eq!(
            source.capture_camera_continuation().unwrap(),
            restored.capture_camera_continuation().unwrap()
        );
        if first_offers == 1 {
            let factor =
                crate::presentation_frame::camera::motion::parabolic_ease(2. / 30., 0.25, 0.25);
            assert_eq!(
                source.visual_speed_multiplier,
                curve_before.time.sample(factor)
            );
            assert!(source.session_view.camera.rotation_registers.active());
        } else {
            assert_eq!(
                source.visual_speed_multiplier, current_before,
                "expired interpolation must not publish the endpoint"
            );
            assert!(!source.session_view.camera.rotation_registers.active());
        }
    }
}

#[test]
fn malformed_owned_rotation_rejects_capture_and_direct_admission_without_mutation() {
    let mut source = GameLogic::new();
    let bytes = source.capture_camera_continuation().unwrap();
    let mut malformed = GameLogic::decode_camera_continuation(&bytes).unwrap();
    malformed
        .owned_extras
        .rotation_timing
        .as_mut()
        .unwrap()
        .turn_frames = 0;
    let mut receiving = GameLogic::new();
    let before = receiving.capture_camera_continuation().unwrap();
    assert!(receiving.admit_camera_continuation(malformed).is_err());
    assert_eq!(receiving.capture_camera_continuation().unwrap(), before);
    source.session_view.camera.rotation.turn_frames = 0;
    assert!(source.capture_camera_continuation().is_err());
}

#[test]
fn inconsistent_tracking_timing_rejects_capture_and_direct_admission_without_mutation() {
    use crate::presentation_frame::camera::rotation::{RotationTime, RotationTiming};
    let mut source = GameLogic::new();
    source.session_view.camera.rotation =
        RotationTiming::milliseconds(132, 0., 0., RotationTime::constant(1));
    source.session_view.camera.rotation_registers.begin_scalar(
        source
            .session_view
            .camera
            .rotation_registers
            .scalar_start()
            .unwrap_or(0.),
        0.2,
    );
    source
        .session_view
        .camera
        .rotation_registers
        .begin_tracking(42, 4);
    source
        .session_view
        .camera
        .rotation_registers
        .observe_tracking(Some(Vec3::new(100., 0., 0.)));
    let saved = source.capture_camera_continuation().unwrap();
    let mut malformed = GameLogic::decode_camera_continuation(&saved).unwrap();
    malformed
        .owned_extras
        .rotation_timing
        .as_mut()
        .unwrap()
        .turn_frames = 999;
    // Keep the legacy remaining-time observation consistent with the malformed
    // count, so this specifically exercises the tracking count/curve contract.
    malformed.script_camera_rotate_remaining = (999 + 4) as f32 * 0.033;
    let mut receiving = GameLogic::new();
    let before = receiving.capture_camera_continuation().unwrap();
    assert!(
        receiving
            .admit_camera_continuation(malformed)
            .unwrap_err()
            .contains("tracking rotation timing")
    );
    assert_eq!(receiving.capture_camera_continuation().unwrap(), before);
    source.session_view.camera.rotation.turn_frames = 999;
    assert!(
        source
            .capture_camera_continuation()
            .unwrap_err()
            .contains("tracking rotation timing")
    );
    let mut missing = GameLogic::decode_camera_continuation(&saved).unwrap();
    missing.owned_extras.rotation_timing = None;
    assert!(
        receiving
            .admit_camera_continuation(missing)
            .unwrap_err()
            .contains("missing its rotation timing")
    );
    assert_eq!(receiving.capture_camera_continuation().unwrap(), before);
}
