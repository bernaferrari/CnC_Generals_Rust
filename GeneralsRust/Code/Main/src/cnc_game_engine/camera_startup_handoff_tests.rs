//! Actual startup handoff kernel used by host_replace_game_logic, without a window.
use super::*;
#[test]
fn startup_handoff_keeps_worker_rules_and_persistent_pose_hag_with_peer_isolation() {
    let mut previous = GameLogic::new();
    let mut candidate = GameLogic::new();
    let peer = GameLogic::new();
    let rules = crate::presentation_frame::camera::settings::CameraContentRules {
        min_camera_height: 100.,
        max_camera_height: 300.,
        ..Default::default()
    };
    previous.admit_camera_application_rules(rules).unwrap();
    candidate.admit_camera_application_rules(rules).unwrap();
    previous
        .admit_camera_map_rules(
            crate::presentation_frame::camera::settings::CameraContentRules {
                camera_height: 333.,
                max_camera_height: 900.,
                ..rules
            },
        )
        .unwrap();
    candidate
        .admit_camera_map_rules(
            crate::presentation_frame::camera::settings::CameraContentRules {
                camera_height: 444.,
                camera_pitch: 41.,
                camera_yaw: 17.,
                max_camera_height: 600.,
                ..rules
            },
        )
        .unwrap();
    previous.admit_camera_application_clip(Default::default());
    candidate.admit_camera_application_clip(
        crate::presentation_frame::camera::clip::CameraClipRules {
            draw_entire_terrain: true,
        },
    );
    previous
        .admit_camera_application_shake(Default::default())
        .unwrap();
    candidate
        .admit_camera_application_shake(game_engine::common::ini::ini_game_data::CameraShakeRules {
            max_shake_range: 543.,
            ..Default::default()
        })
        .unwrap();
    previous.view.session_view.target = Vec3::new(91., 0., 93.);
    previous
        .view.session_view
        .camera
        .native_camera
        .initialize_map(23., 333., 35., 19.);
    previous
        .view.session_view
        .camera
        .native_camera
        .set_height(177., 100., 900.);
    previous.view.session_view.commit_orbit_pose();
    let target = previous.view.session_view.target;
    let view = previous.view.session_view.camera.view_matrix;
    let eye = previous.view.session_view.camera.camera_position;
    let hag = serde_json::to_value(
        previous
            .view.session_view
            .camera
            .native_camera
            .capture_continuation(),
    )
    .unwrap();
    candidate.view.session_view.pending_focus_previous_target = Some(Vec3::new(17., 18., 19.));
    candidate.view.session_view.scripted.script_default_camera_pitch = 0.75;
    candidate.view.session_view.pending_letterbox_visibility = vec![true, false];
    #[cfg(feature = "game_client")]
    {
        candidate
            .view.session_view
            .filter
            .set_filter(game_client::display::view::FilterType::MotionBlur);
    }
    let rules_before = candidate.view.session_view.camera.settings;
    let clip_before = candidate.view.session_view.camera.clip_policy;
    let shake_before = candidate.view.session_view.camera.shake_policy;
    let peer_before = peer.capture_camera_continuation().unwrap();
    CnCGameEngine::admit_startup_candidate_view(
        &mut previous.view.session_view,
        &mut candidate.view.session_view,
    );
    assert_eq!(candidate.view.session_view.camera.settings, rules_before);
    assert_eq!(candidate.view.session_view.camera.clip_policy, clip_before);
    assert_eq!(candidate.view.session_view.camera.shake_policy, shake_before);
    assert_eq!(
        candidate
            .view.session_view
            .camera
            .settings
            .current()
            .max_camera_height,
        600.
    );
    assert_eq!(candidate.view.session_view.target, target);
    assert_eq!(candidate.view.session_view.camera.view_matrix, view);
    assert_eq!(candidate.view.session_view.camera.camera_position, eye);
    assert_eq!(
        serde_json::to_value(
            candidate
                .view.session_view
                .camera
                .native_camera
                .capture_continuation()
        )
        .unwrap(),
        hag
    );
    assert_eq!(
        candidate.view.session_view.pending_focus_previous_target,
        Some(Vec3::new(17., 18., 19.))
    );
    assert_eq!(
        candidate.view.session_view.scripted.script_default_camera_pitch,
        0.75
    );
    assert_eq!(
        candidate.view.session_view.pending_letterbox_visibility,
        vec![true, false]
    );
    #[cfg(feature = "game_client")]
    assert_eq!(
        candidate.view.session_view.filter.filter(),
        game_client::display::view::FilterType::MotionBlur
    );
    let defaults = CnCGameEngine::startup_camera_defaults_for(&candidate);
    assert_eq!(defaults.camera_height, 444.);
    assert_eq!(defaults.pitch_degrees, 41.);
    assert_eq!(defaults.yaw_degrees, 17.);
    assert_eq!(defaults.max_camera_height, 300.);
    assert_eq!(peer_before, peer.capture_camera_continuation().unwrap());
}

#[cfg(feature = "game_client")]
#[test]
fn startup_and_restore_keep_loaded_maps_effects_and_base_catalog() {
    fn sound(name: &str) -> String {
        format!("FXList BeachImpact\n Sound\n Name = {name}\n End\nEnd\n")
    }

    for staged in [None, Some(false), Some(true)] {
        let mut previous = GameLogic::new();
        if staged.is_some() {
            previous.admit_fx_source(&sound("Outgoing")).unwrap();
        }
        let mut loaded = GameLogic::new();
        loaded.admit_fx_source(&sound("Base")).unwrap();
        loaded.admit_fx_companion_sources(&[sound("MapOverride")]).unwrap();

        match staged {
            None => CnCGameEngine::admit_startup_candidate_view(
                &mut previous.view.session_view,
                &mut loaded.view.session_view,
            ),
            Some(camera) => admit_staged_session_view(
                &mut previous.view.session_view,
                &mut loaded.view.session_view,
                camera,
            ),
        }

        assert_eq!(loaded.fx_list_sound_names("BeachImpact"), ["MapOverride"]);
        loaded.reset_fx_definitions();
        assert_eq!(loaded.fx_list_sound_names("BeachImpact"), ["Base"]);
    }
}
