use super::*;
use crate::game_logic::{GameLogic, ObjectId, Player, Team, ThingTemplate};
use glam::Vec3;

#[test]
fn movement_configuration_is_not_saved_pose_and_receiving_policy_survives_admission() {
    let mut source = GameLogic::new();
    let mut receiver = GameLogic::new();
    let ordinary = source.capture_camera_continuation().unwrap();
    source.admit_camera_application_movement(CameraMovementRules {
        disable_camera_movement: true,
        ..Default::default()
    });
    assert_eq!(
        source.capture_camera_continuation().unwrap(),
        ordinary,
        "original View Xfer does not persist DisableCameraMovements"
    );
    source.view.session_view.camera.install_zoom(2., 1., 0., 0.);
    let bytes = source.capture_camera_continuation().unwrap();
    receiver
        .admit_camera_continuation(GameLogic::decode_camera_continuation(&bytes).unwrap())
        .unwrap();
    assert!(!receiver.camera_movement_disabled());
    assert!(source.camera_movement_disabled());
    let unchanged = source.view.session_view.camera.camera_zoom;
    assert!(source.headless_camera_view_offer(33).unwrap());
    assert!(receiver.headless_camera_view_offer(33).unwrap());
    assert_eq!(source.view.session_view.camera.camera_zoom, unchanged);
    assert_ne!(receiver.view.session_view.camera.camera_zoom, unchanged);
}

#[test]
fn private_map_solo_overrides_are_ordered_atomic_and_reset_to_receiving_application() {
    let mut owner = GameLogic::new();
    let peer = GameLogic::new();
    owner.admit_camera_application_movement(CameraMovementRules {
        disable_camera_movement: true,
        ..Default::default()
    });
    owner
        .apply_camera_movement_overrides(&["GameData\n DisableCameraMovements = No\n End\n".into()])
        .unwrap();
    assert!(!owner.camera_movement_disabled());
    let before = owner.view.session_view.camera.movement_policy;
    assert!(
        owner
            .apply_camera_movement_overrides(&[
                "GameData\n DisableCameraMovements = Yes\n End\n".into(),
                "GameData\n DisableCameraMovements = impossible\n End\n".into()
            ])
            .is_err()
    );
    assert_eq!(owner.view.session_view.camera.movement_policy, before);
    assert!(!peer.camera_movement_disabled());
    owner.view.session_view.camera.movement_policy.clear_map_rules();
    assert!(owner.camera_movement_disabled());
    assert!(
        owner
            .view.session_view
            .camera
            .movement_policy
            .reset_seed()
            .current()
            .disable_camera_movement
    );
}

#[test]
fn disabled_set_camera_lock_still_allows_clear_and_later_script_snap_mode() {
    let mut owner = GameLogic::new();
    let id = ObjectId(7);
    owner.set_camera_follow_object(Some(id));
    owner.admit_camera_application_movement(CameraMovementRules {
        disable_camera_movement: true,
        ..Default::default()
    });
    owner.set_camera_follow_object(Some(ObjectId(8)));
    assert_eq!(owner.camera_follow_object_id(), Some(id));
    owner.set_camera_follow_object(None);
    assert_eq!(owner.camera_follow_object_id(), None);
    owner.set_camera_tether_object(ObjectId(8), true, 4.);
    assert_eq!(owner.camera_follow_object_id(), None);
    assert_eq!(owner.view.session_view.scripted.camera_tether_play, Some(4.));
    assert!(owner.view.session_view.camera.camera_follow_snap_immediate);
    assert_eq!(owner.view.session_view.target, Vec3::ZERO);
}
