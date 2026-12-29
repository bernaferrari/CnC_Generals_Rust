//! Exercises the camera record written by the world archive.
use super::*;

pub(super) fn roundtrip_record(
    record: &NativeCameraContinuation,
) -> Result<NativeCameraContinuation, String> {
    let bytes = generals_save::codec::encode(record).map_err(|e| e.to_string())?;
    let restored: NativeCameraContinuation =
        generals_save::codec::decode_exact(&bytes).map_err(|e| e.to_string())?;
    restored.validate()?;
    Ok(restored)
}

fn with_completed_view(
    state: &CameraState,
    view: glam::Mat4,
    filter: Option<(glam::Vec2, Vec3)>,
) -> NativeCameraContinuation {
    let mut record = super::tests::complete_record(state.clone());
    record.1.completed_view = view;
    record.1.filter = filter;
    record
}

pub(super) fn record_for_camera(state: &CameraState, camera: &SessionCamera) -> NativeCameraContinuation {
    let mut record = with_completed_view(state, camera.view_matrix, None);
    record.1.follow_snap_immediate = camera.camera_follow_snap_immediate;
    record.1.constraints = camera.constraints;
    record.1.camera_settings = camera.settings;
    record.1.clip_policy = camera.clip_policy;
    record.1.shake_policy = camera.shake_policy;
    record.1.rotation_timing = camera.rotation;
    record.1.rotation_registers = camera.rotation_registers.capture();
    record
}

#[test]
fn native_axes_keep_positional_order_and_session_report_keeps_flat_keys() {
    use crate::presentation_frame::camera::{
        continuation::SessionCameraState,
        registers::RotationRegisters,
        rotation::{RotationTime, RotationTiming},
    };

    let mut camera = SessionCamera::default();
    camera.camera_zoom = 1.25;
    camera.camera_zoom_target = Some(1.75);
    camera.camera_zoom_start = 1.0;
    camera.camera_zoom_duration = 2.0;
    camera.camera_zoom_frame = 3;
    camera.camera_zoom_ease_in = 0.25;
    camera.camera_zoom_ease_out = 0.125;
    camera.camera_pitch_radians = 0.5;
    camera.camera_pitch_target = None;
    camera.camera_pitch_start = 0.625;
    camera.camera_pitch_duration = 1.5;
    camera.camera_pitch_frame = 4;
    camera.camera_pitch_ease_in = 0.75;
    camera.camera_pitch_ease_out = 0.375;
    camera.camera_fx_pitch = 0.875;
    camera.camera_yaw_radians = -0.25;
    camera.camera_yaw_frame = 5;
    camera.rotation_registers = RotationRegisters::import_v7_scalar(-1.0, Some(0.75));
    camera.rotation = RotationTiming::historical(3.0, 0.125, 0.25, RotationTime::default());

    // This is the pre-component sequence of scalar fields. The pitch effect
    // occupies its own slot between the pitch motion and the yaw observation.
    type Axis = (f32, Option<f32>, f32, f32, u32, f32, f32);
    let legacy: (Axis, Axis, f32, Axis) = (
        (1.25, Some(1.75), 1.0, 2.0, 3, 0.25, 0.125),
        (0.5, None, 0.625, 1.5, 4, 0.75, 0.375),
        0.875,
        (-0.25, Some(0.75), -1.0, 3.0, 5, 0.125, 0.25),
    );
    let bytes = generals_save::codec::encode(&legacy).unwrap();
    let axes = CameraAxes::capture(&camera);
    assert_eq!(generals_save::codec::encode(&axes).unwrap(), bytes);
    let record = SessionCameraState::capture(&camera);
    let report = serde_json::to_value(&record).unwrap();
    assert_eq!(report["camera_zoom_target"], 1.75);
    assert_eq!(report["camera_pitch_frame"], 4);
    assert_eq!(report["camera_yaw_target"], 0.75);
    let decoded: SessionCameraState = serde_json::from_value(report).unwrap();
    let mut restored = SessionCamera::default();
    decoded.admit(&mut restored);
    assert_eq!(generals_save::codec::encode(&CameraAxes::capture(&restored)).unwrap(), bytes);
}

#[test]
fn native_record_requires_the_completed_matrix_and_signed_limiter() {
    let record = super::tests::complete_record(super::tests::fixture());
    for field in ["completed_view", "fps_limiter"] {
        let mut payload = serde_json::to_value(&record).unwrap();
        payload[1].as_object_mut().unwrap().remove(field);
        assert!(serde_json::from_value::<NativeCameraContinuation>(payload).is_err());
    }
}

#[cfg(feature = "game_client")]
mod tests {
    use super::*;
    use game_client::display::view::{FilterMode, FilterType, Point3, Vector2};

    #[test]
    fn native_clip_policy_roundtrip_rejects_peer() {
        use crate::presentation_frame::camera::clip::{CameraClipPolicy, CameraClipRules};
        let state = super::super::tests::fixture();
        let clip = CameraClipPolicy::for_application(CameraClipRules {
            draw_entire_terrain: true,
        });
        let mut record = with_completed_view(&state, state.completed_view(), None);
        record.1.clip_policy = clip;
        let decoded = roundtrip_record(&record).unwrap();
        assert_eq!(decoded.1.clip_policy, clip);
        let world = crate::game_logic::GameLogic::new();
        let before = world.capture_camera_continuation().unwrap();
        let logic = crate::game_logic::GameLogic::decode_camera_continuation(&before).unwrap();
        assert!(
            decoded
                .validate_logic_continuation(&logic)
                .unwrap_err()
                .contains("clip policy")
        );
        assert_eq!(before, world.capture_camera_continuation().unwrap());
    }

    #[test]
    fn native_shake_policy_rejects_peer_and_nonfinite_definition() {
        use crate::presentation_frame::camera::shake_rules::CameraShakePolicy;
        let mut state = super::super::tests::fixture();
        state.screen_shake_intensity = 1.75;
        state.screen_shake_angle_cos = 0.6;
        state.screen_shake_angle_sin = -0.8;
        state.camera_shake_offset = Vec3::new(0.3, 0., -0.4);
        let shake = CameraShakePolicy::for_application(
            game_engine::common::ini::ini_game_data::CameraShakeRules {
                max_shake_range: 543.,
                ..Default::default()
            },
        )
        .unwrap();
        let mut record = with_completed_view(&state, state.completed_view(), None);
        record.1.shake_policy = shake;
        let decoded = roundtrip_record(&record).unwrap();
        assert_eq!(decoded.1.shake_policy, shake);
        assert_eq!(
            decoded.0.screen_shake_intensity,
            state.screen_shake_intensity
        );
        assert_eq!(
            decoded.0.screen_shake_angle_cos,
            state.screen_shake_angle_cos
        );
        assert_eq!(
            decoded.0.screen_shake_angle_sin,
            state.screen_shake_angle_sin
        );
        assert_eq!(decoded.0.camera_shake_offset, state.camera_shake_offset);

        let world = crate::game_logic::GameLogic::new();
        let before = world.capture_camera_continuation().unwrap();
        let logic = crate::game_logic::GameLogic::decode_camera_continuation(&before).unwrap();
        assert!(
            decoded
                .validate_logic_continuation(&logic)
                .unwrap_err()
                .contains("shake policy")
        );
        assert!(
            CameraShakePolicy::for_application(
                game_engine::common::ini::ini_game_data::CameraShakeRules {
                    max_shake_range: f32::NAN,
                    ..Default::default()
                },
            )
            .is_err()
        );
        assert_eq!(before, world.capture_camera_continuation().unwrap());
    }

    #[test]
    fn native_record_keeps_logic_activity_clock_and_receiving_client_click_duration() {
        use crate::cnc_game_engine::mouse::{CameraInputLoan, LookAtHostModes};
        use game_client::core::game_client::GameClient;
        let mut client = GameClient::new().unwrap();
        let mut peer_client = GameClient::new().unwrap();
        client.set_frame(37);
        peer_client.set_frame(900);
        let mut world = crate::game_logic::GameLogic::new();
        world.set_current_frame(713);
        let peer = crate::game_logic::GameLogic::new();
        let peer_before = peer.capture_camera_continuation().unwrap();
        let (mut modes, mut rotating, mut anchor) = (LookAtHostModes::default(), false, None);
        {
            let (frame, _, _) = client.split_frame_snow_and_drawable_presence();
            CameraInputLoan::new(&mut modes, &mut rotating, &mut anchor, frame)
                .begin_mmb((100., 100.), &world);
        }
        let mut state = super::super::tests::fixture();
        state.frame_counter = 777;
        state.look_at = modes.capture_continuation();
        state.input.is_mmb_rotating = rotating;
        state.input.mmb_anchor = anchor;
        let record = with_completed_view(&state, state.completed_view(), None);
        let decoded = roundtrip_record(&record).unwrap();
        assert_eq!(decoded.0.frame_counter, 777);
        let mut restored = LookAtHostModes::default();
        restored.admit_continuation(decoded.0.look_at);
        let (mut restored_rotating, mut restored_anchor) =
            (decoded.0.input.is_mmb_rotating, decoded.0.input.mmb_anchor);
        let mut recent = |world: &crate::game_logic::GameLogic| {
            let (frame, _, _) = client.split_frame_snow_and_drawable_presence();
            CameraInputLoan::new(
                &mut restored,
                &mut restored_rotating,
                &mut restored_anchor,
                frame,
            )
            .observe_recent_activity(world)
        };
        assert!(recent(&world));
        world.set_current_frame(743);
        assert!(recent(&world));
        world.set_current_frame(744);
        assert!(!recent(&world));
        drop(recent);
        world.set_current_frame(713);
        let owner_before = world.capture_camera_continuation().unwrap();
        client.set_frame(42);
        peer_client.set_frame(38);
        let (frame, _, _) = client.split_frame_snow_and_drawable_presence();
        assert!(
            !CameraInputLoan::new(
                &mut restored,
                &mut restored_rotating,
                &mut restored_anchor,
                frame
            )
            .end_mmb((100., 101.), &mut world, &mut Default::default())
            .unwrap(),
            "five receiving Client frames are not a short click despite paused Logic713 and Engine777"
        );
        assert!(!restored_rotating);
        assert_eq!(restored_anchor, None);
        assert_eq!(world.capture_camera_continuation().unwrap(), owner_before);
        assert_eq!(peer.capture_camera_continuation().unwrap(), peer_before);
    }

    #[test]
    fn native_captured_rules_roundtrip_and_reject_malformed_record() {
        use crate::presentation_frame::camera::settings::{CameraContentRules, CameraSettings};
        let state = super::super::tests::fixture();
        let view = state.completed_view();
        let mut settings = CameraSettings::for_application(CameraContentRules {
            min_camera_height: 100.,
            max_camera_height: 300.,
            ..Default::default()
        })
        .unwrap();
        settings
            .admit_map(CameraContentRules {
                min_camera_height: 200.,
                max_camera_height: 600.,
                ..Default::default()
            })
            .unwrap();
        settings.capture_default(0.75).unwrap();
        let mut record = with_completed_view(&state, view, None);
        record.1.camera_settings = settings;
        let decoded = roundtrip_record(&record).unwrap();
        assert_eq!(decoded.1.camera_settings, settings);
        assert_eq!(decoded.1.camera_settings.bounds(), (100., 450.));
        let mut malformed = generals_save::codec::encode(&settings).unwrap();
        let len = malformed.len();
        malformed[len - 4..].copy_from_slice(&f32::NAN.to_le_bytes());
        record.1.camera_settings = generals_save::codec::decode_exact(&malformed).unwrap();
        assert!(roundtrip_record(&record).is_err());
        malformed[len - 4..].copy_from_slice(&450f32.to_le_bytes());
        malformed[len - 8..len - 4].copy_from_slice(&99f32.to_le_bytes());
        record.1.camera_settings = generals_save::codec::decode_exact(&malformed).unwrap();
        assert!(roundtrip_record(&record).is_err());

        let world = crate::game_logic::GameLogic::new();
        let before = world.capture_camera_continuation().unwrap();
        let logic = crate::game_logic::GameLogic::decode_camera_continuation(&before).unwrap();
        assert!(
            decoded
                .validate_logic_continuation(&logic)
                .unwrap_err()
                .contains("captured camera settings")
        );
        assert_eq!(before, world.capture_camera_continuation().unwrap());
    }

    #[test]
    fn filter_and_hag_resume_together_without_peer_or_extra_present_advancement() {
        let camera = super::super::tests::fixture();
        let observations = generals_save::codec::encode(&camera).unwrap();
        let mut world = crate::game_logic::GameLogic::new();
        world.view.session_view.filter.set_filter(FilterType::MotionBlur);
        world
            .view.session_view
            .filter
            .set_mode(FilterMode::MBInAndOutAlpha);
        world
            .view.session_view
            .filter
            .set_pos(Point3::new(100., 200., 30.));
        for frame in 1..=5 {
            world
                .view.session_view
                .filter
                .post_render(frame, Vector2::zero());
        }
        let logic = world.capture_camera_continuation().unwrap();
        let record = with_completed_view(
            &camera,
            camera.completed_view(),
            Some((glam::Vec2::new(0.2, -0.3), Vec3::new(13., 0., 14.))),
        );
        let decoded = roundtrip_record(&record).unwrap();
        assert_eq!(
            generals_save::codec::encode(&decoded.0).unwrap(),
            observations,
            "HAG basis/goal and camera movement records are unchanged"
        );
        let (scroll, previous_target) = decoded.1.filter.unwrap();
        assert_eq!(previous_target, Vec3::new(13., 0., 14.));
        assert_eq!(scroll, glam::Vec2::new(0.2, -0.3));
        let mut restored = crate::game_logic::GameLogic::new();
        restored
            .admit_camera_continuation(
                crate::game_logic::GameLogic::decode_camera_continuation(&logic).unwrap(),
            )
            .unwrap();
        let mut peer = crate::game_logic::GameLogic::new();
        let mut peaks = Vec::new();
        for frame in 6..=30 {
            peer.view.session_view.filter.reset();
            peer.view.session_view
                .filter
                .set_filter(FilterType::BlackAndWhite);
            peer.view.session_view.filter.set_fade_parameters(2, 1);
            peer.view.session_view.filter.tick_fade();
            let actual = world
                .view.session_view
                .filter
                .post_render(frame, Vector2::zero());
            let loaded = restored
                .view.session_view
                .filter
                .post_render(frame, Vector2::zero());
            assert_eq!(actual.motion_blur_count, loaded.motion_blur_count);
            assert_eq!(actual.look_at, loaded.look_at);
            assert_eq!(actual.continue_effect, loaded.continue_effect);
            if actual.look_at.is_some() {
                peaks.push(frame);
            }
            for _ in 0..3 {
                let repeat = restored
                    .view.session_view
                    .filter
                    .post_render(frame, Vector2::zero());
                assert!(repeat.look_at.is_none());
                assert_eq!(repeat.motion_blur_count, loaded.motion_blur_count);
            }
        }
        assert_eq!(peaks, vec![12]);
        assert_eq!(world.view.session_view.filter.filter(), FilterType::Null);
        assert_eq!(restored.view.session_view.filter.filter(), FilterType::Null);
    }
}

#[path = "completed_matrix_tests.rs"]
mod completed_matrix_tests;
#[path = "constraint_tests.rs"]
mod constraint_tests;
#[path = "follow_snap_tests.rs"]
mod follow_snap_tests;
#[path = "rotation_register_tests.rs"]
mod rotation_register_tests;
#[cfg(feature = "game_client")]
#[path = "screen_shake_phase_save_tests.rs"]
mod screen_shake_phase_save_tests;

#[test]
fn nonfinite_native_filter_rejects_without_admission() {
    let state = super::tests::fixture();
    let record = with_completed_view(
        &state,
        state.completed_view(),
        Some((glam::Vec2::splat(f32::NAN), Vec3::ZERO)),
    );
    assert!(roundtrip_record(&record).is_err());
}
