//! CPU execution of the exact Engine-delivered operations over real receiving
//! Client frame loans. OS dispatch, UI injection and GPU construction are not run.
use super::*;
use game_client::core::game_client::GameClient;
fn owner() -> GameLogic {
    let mut world = GameLogic::new();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 128;
    map.height = 128;
    map.heightmap = vec![0; 128 * 128];
    map.boundaries = vec![glam::IVec2::new(128, 128)];
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .map_state_mut().admit_geometry(map).unwrap();
    world.view.session_view.target = Vec3::new(640., 0., 640.);
    world
        .view.session_view
        .camera
        .native_camera
        .initialize_map(0., 300., 37.5, 0.);
    world
        .view.session_view
        .camera
        .native_camera
        .set_height(200., 100., 300.);
    world
        .commit_native_camera_with_effects(&mut ScriptPresentationEffects::default())
        .unwrap();
    world.view.session_view.camera.script_camera_shakers.push(
        crate::presentation_frame::camera::ScriptCameraShaker::new(Vec3::ZERO, 10000., 30., 0.),
    );
    world
}
fn loan<'a>(
    client: &'a mut GameClient,
    modes: &'a mut LookAtHostModes,
    rotating: &'a mut bool,
    anchor: &'a mut Option<(f32, f32)>,
) -> CameraInputLoan<'a> {
    let (frame, _snow, _presence) = client.split_frame_snow_and_drawable_owner();
    CameraInputLoan::new(modes, rotating, anchor, frame)
}
#[test]
fn delivered_equal_x_cursor_is_a_setter_while_absent_event_and_idle_keys_are_not() {
    let mut client = GameClient::new().unwrap();
    let mut peer_client = GameClient::new().unwrap();
    client.set_frame(37);
    peer_client.set_frame(900);
    let mut world = owner();
    world.set_current_frame(777);
    let peer = owner();
    let peer_before = peer.capture_camera_continuation().unwrap();
    let (mut modes, mut rotating, mut anchor) = (LookAtHostModes::default(), false, None);
    loan(&mut client, &mut modes, &mut rotating, &mut anchor).begin_mmb((100., 100.), &world);
    assert_eq!(modes.mmb_press_frame, 37);
    assert_eq!(modes.last_mouse_move_frame, 777);
    assert!(rotating);
    world.view.session_view.camera.rotation_registers.begin_scalar(
        world
            .view.session_view
            .camera
            .rotation_registers
            .scalar_start()
            .unwrap_or(0.),
        0.5,
    );
    world.view.session_view.camera.rotation =
        crate::presentation_frame::camera::rotation::RotationTiming::historical(
            1.,
            world.view.session_view.camera.rotation.ease_in(),
            world.view.session_view.camera.rotation.ease_out(),
            world.view.session_view.camera.rotation.time,
        );
    let before = world.capture_camera_continuation().unwrap();
    let modes_before = serde_json::to_value(modes.capture_continuation()).unwrap();
    {
        let mut input = loan(&mut client, &mut modes, &mut rotating, &mut anchor);
        assert!(
            !input
                .delivered_cursor(
                    None,
                    true,
                    true,
                    &mut world,
                    &mut ScriptPresentationEffects::default()
                )
                .unwrap()
        );
        input
            .held_keys(
                false,
                false,
                false,
                false,
                0.1,
                1.,
                &mut world,
                &mut ScriptPresentationEffects::default(),
            )
            .unwrap();
    }
    assert_eq!(world.capture_camera_continuation().unwrap(), before);
    assert_eq!(
        serde_json::to_value(modes.capture_continuation()).unwrap(),
        modes_before
    );
    assert_eq!(anchor, Some((100., 100.)));
    let yaw = world.view.session_view.camera.camera_yaw_radians;
    assert!(
        loan(&mut client, &mut modes, &mut rotating, &mut anchor)
            .delivered_cursor(
                Some((100., 101.)),
                true,
                true,
                &mut world,
                &mut ScriptPresentationEffects::default()
            )
            .unwrap()
    );
    assert_eq!(world.view.session_view.camera.camera_yaw_radians, yaw);
    assert!(!world.view.session_view.camera.rotation_registers.active());
    assert_eq!(anchor, Some((100., 101.)));
    assert_eq!(
        world.view.session_view.camera.script_camera_shakers[0].elapsed_seconds,
        1. / 30.
    );
    assert_eq!(peer_before, peer.capture_camera_continuation().unwrap());
    assert_eq!(client.get_frame(), 37);
    assert_eq!(peer_client.get_frame(), 900);
}
#[test]
fn focus_loss_cancels_pan_and_rotation_without_a_late_tap_reset() {
    let mut client = GameClient::new().unwrap();
    let mut world = owner();
    let (mut modes, mut rotating, mut anchor) = (LookAtHostModes::default(), false, None);
    let (mut scrolling, mut pan_anchor) = (true, Some((10., 20.)));
    modes.mouse_locked = true;
    modes.scroll_type = LookAtScrollType::Rmb;
    loan(&mut client, &mut modes, &mut rotating, &mut anchor).begin_mmb((100., 100.), &world);
    let before = world.capture_camera_continuation().unwrap();

    reset_look_at_translator_fields(
        &mut modes,
        &mut rotating,
        &mut anchor,
        &mut scrolling,
        &mut pan_anchor,
    );
    assert!(!modes.look_at_host_is_scrolling() && !modes.look_at_host_mouse_locked());
    assert!(!scrolling && !rotating);
    assert_eq!((pan_anchor, anchor), (None, None));
    let mut input = loan(&mut client, &mut modes, &mut rotating, &mut anchor);
    let mut effects = ScriptPresentationEffects::default();
    assert!(
        !input
            .delivered_cursor(Some((140., 130.)), true, true, &mut world, &mut effects)
            .unwrap()
    );
    assert!(
        !input
            .end_mmb((100., 100.), &mut world, &mut effects)
            .unwrap()
    );
    assert_eq!(world.capture_camera_continuation().unwrap(), before);
}

#[test]
fn middle_release_reads_receiving_client_wrap_and_rejects_foreign_peer_and_engine_frames() {
    for (start, end, short) in [(u32::MAX - 1, 1, true), (37, 42, false)] {
        let mut client = GameClient::new().unwrap();
        let mut peer_client = GameClient::new().unwrap();
        client.set_frame(start);
        peer_client.set_frame(901);
        let mut world = owner();
        world.set_current_frame(777);
        let peer = owner();
        let peer_before = peer.capture_camera_continuation().unwrap();
        let (mut modes, mut rotating, mut anchor) = (LookAtHostModes::default(), false, None);
        loan(&mut client, &mut modes, &mut rotating, &mut anchor).begin_mmb((100., 100.), &world);
        assert_eq!(modes.mmb_press_frame, start);
        let before = world.capture_camera_continuation().unwrap();
        client.set_frame(end);
        world.set_current_frame(888);
        peer_client.set_frame(if short { 1000 } else { 38 });
        let admitted = loan(&mut client, &mut modes, &mut rotating, &mut anchor)
            .end_mmb(
                (100., 101.),
                &mut world,
                &mut ScriptPresentationEffects::default(),
            )
            .unwrap();
        assert_eq!(admitted, short);
        assert_eq!(modes.last_mouse_move_frame, 888);
        assert!(!rotating);
        assert_eq!(anchor, None);
        assert_eq!(modes.mmb_original_anchor, None);
        if short {
            assert_eq!(world.view.session_view.camera.native_camera.desired(), 300.);
            assert_eq!(
                world.view.session_view.camera.script_camera_shakers[0].elapsed_seconds,
                3. * (1. / 30.)
            );
        } else {
            assert_eq!(world.capture_camera_continuation().unwrap(), before);
        }
        assert_eq!(peer_before, peer.capture_camera_continuation().unwrap());
        assert_eq!(client.get_frame(), end);
    }
}
#[test]
fn actual_winit_wheel_delta_per_detent_and_opposite_keys_share_engine_loan_operations() {
    for (delta, expected_goal) in [(2.9, 180.), (-2.9, 220.)] {
        let mut client = GameClient::new().unwrap();
        client.set_frame(37);
        let mut peer_client = GameClient::new().unwrap();
        peer_client.set_frame(900);
        let mut world = owner();
        world.set_current_frame(777);
        let peer = owner();
        let peer_before = peer.capture_camera_continuation().unwrap();
        let (mut modes, mut rotating, mut anchor) = (LookAtHostModes::default(), false, None);
        let (admitted, result) = loan(&mut client, &mut modes, &mut rotating, &mut anchor)
            .delivered_wheel(
                &winit::event::MouseScrollDelta::LineDelta(0., delta),
                &mut world,
                &mut ScriptPresentationEffects::default(),
            );
        assert!(admitted);
        result.unwrap();
        assert_eq!(
            world.view.session_view.camera.native_camera.desired(),
            expected_goal
        );
        assert_eq!(
            world.view.session_view.camera.script_camera_shakers[0].elapsed_seconds,
            4. * (1. / 30.)
        );
        assert_eq!(
            modes.take_scripted_camera_player_cancel(),
            ScriptedCameraPlayerCancel::Set
        );
        world.view.session_view.camera.rotation_registers.begin_scalar(
            world
                .view.session_view
                .camera
                .rotation_registers
                .scalar_start()
                .unwrap_or(0.),
            0.5,
        );
        world.view.session_view.camera.rotation =
            crate::presentation_frame::camera::rotation::RotationTiming::historical(
                1.,
                world.view.session_view.camera.rotation.ease_in(),
                world.view.session_view.camera.rotation.ease_out(),
                world.view.session_view.camera.rotation.time,
            );
        let before = world.capture_camera_continuation().unwrap();
        let mode_before = serde_json::to_value(modes.capture_continuation()).unwrap();
        {
            let mut input = loan(&mut client, &mut modes, &mut rotating, &mut anchor);
            input
                .held_keys(
                    true,
                    true,
                    true,
                    true,
                    0.1,
                    1.,
                    &mut world,
                    &mut ScriptPresentationEffects::default(),
                )
                .unwrap();
            let (admitted, result) = input.delivered_wheel(
                &winit::event::MouseScrollDelta::LineDelta(5., 0.),
                &mut world,
                &mut ScriptPresentationEffects::default(),
            );
            assert!(!admitted);
            result.unwrap();
        }
        assert_eq!(world.capture_camera_continuation().unwrap(), before);
        assert_eq!(
            serde_json::to_value(modes.capture_continuation()).unwrap(),
            mode_before
        );
        assert_eq!(peer_before, peer.capture_camera_continuation().unwrap());
        assert_eq!(client.get_frame(), 37);
        assert_eq!(peer_client.get_frame(), 900);
    }
}
#[test]
fn delivered_cursor_gates_leave_actual_owner_and_anchor_unchanged() {
    let mut client = GameClient::new().unwrap();
    let mut world = owner();
    world.set_current_frame(777);
    let (mut modes, mut rotating, mut anchor) = (LookAtHostModes::default(), false, None);
    loan(&mut client, &mut modes, &mut rotating, &mut anchor).begin_mmb((100., 100.), &world);
    let before = world.capture_camera_continuation().unwrap();
    for (in_match, enabled) in [(false, true), (true, false)] {
        assert!(
            !loan(&mut client, &mut modes, &mut rotating, &mut anchor)
                .delivered_cursor(
                    Some((120., 120.)),
                    in_match,
                    enabled,
                    &mut world,
                    &mut ScriptPresentationEffects::default()
                )
                .unwrap()
        );
        assert_eq!(world.capture_camera_continuation().unwrap(), before);
        assert_eq!(anchor, Some((100., 100.)));
    }
}

#[test]
fn mouse_activity_uses_paused_logic_while_middle_click_duration_uses_client_frames() {
    // CPP LookAtXlat119–124/226/239: activity is measured in Logic frames,
    // while the separate press timestamp and click duration use Client frames.
    let mut client = GameClient::new().unwrap();
    let mut peer_client = GameClient::new().unwrap();
    client.set_frame(37);
    peer_client.set_frame(900);
    let mut world = owner();
    world.set_current_frame(713);
    let mut peer = owner();
    peer.set_current_frame(50);
    let peer_before = peer.capture_camera_continuation().unwrap();
    let (mut modes, mut rotating, mut anchor) = (LookAtHostModes::default(), false, None);
    loan(&mut client, &mut modes, &mut rotating, &mut anchor).begin_mmb((100., 100.), &world);
    assert_eq!(modes.last_mouse_move_frame, 713);
    assert_eq!(modes.mmb_press_frame, 37);
    let before = world.capture_camera_continuation().unwrap();

    // A paused Logic owner can remain at 713 as Client presentation advances.
    client.set_frame(42);
    peer_client.set_frame(38);
    assert!(modes.lookat_has_mouse_moved_recently(world.get_current_frame() as u32));
    assert!(
        !loan(&mut client, &mut modes, &mut rotating, &mut anchor)
            .end_mmb(
                (100., 101.),
                &mut world,
                &mut ScriptPresentationEffects::default(),
            )
            .unwrap(),
        "five receiving Client frames are not a short click despite paused Logic"
    );
    assert_eq!(modes.last_mouse_move_frame, 713);
    assert_eq!(world.capture_camera_continuation().unwrap(), before);
    assert_eq!(world.get_current_frame(), 713);
    assert_eq!(peer.get_current_frame(), 50);
    assert_eq!(peer_before, peer.capture_camera_continuation().unwrap());

    // The recent-motion interval is the original inclusive 30 Logic frames.
    world.set_current_frame(743);
    assert!(modes.lookat_has_mouse_moved_recently(world.get_current_frame() as u32));
    world.set_current_frame(744);
    assert!(!modes.lookat_has_mouse_moved_recently(world.get_current_frame() as u32));

    // Outer Engine calls must use that same owner domain for cursor/scroll.
}

#[test]
fn modern_zoom_is_bounded_and_preserves_legacy_map_defaults() {
    let mut world = owner();
    let mut client = GameClient::new().unwrap();
    let (mut modes, mut rotating, mut anchor) = (LookAtHostModes::default(), false, None);
    let mut input = loan(&mut client, &mut modes, &mut rotating, &mut anchor);
    let mut effects = ScriptPresentationEffects::default();
    let (min, max) = world.view.session_view.camera.settings.bounds();
    input.modern_zoom(1000., None, 0., &mut world, &mut effects).unwrap();
    assert_eq!(world.view.session_view.camera.native_camera.desired(), max * 2.5);
    assert_eq!(world.view.session_view.camera.settings.bounds(), (min, max));
    let at_limit = world.capture_camera_continuation().unwrap();
    input.modern_zoom(0.05, None, 0., &mut world, &mut effects).unwrap();
    assert_eq!(world.capture_camera_continuation().unwrap(), at_limit);
    world.set_cinematic_letterbox(true);
    input.modern_zoom(-1., None, 0., &mut world, &mut effects).unwrap();
    assert_eq!(world.view.session_view.camera.native_camera.desired(), max * 2.5);
    world.set_cinematic_letterbox(false);
    input.modern_zoom(-1000., None, 0., &mut world, &mut effects).unwrap();
    assert_eq!(world.view.session_view.camera.native_camera.desired(), min);
    world.admit_player_camera_height_step(1000., &mut effects).unwrap();
    assert_eq!(world.view.session_view.camera.native_camera.desired(), max);
}

#[test]
fn modern_zoom_keeps_off_center_terrain_and_bridge_pixels_fixed() {
    let mut world = owner();
    let mut client = GameClient::new().unwrap();
    let (mut modes, mut rotating, mut anchor) = (LookAtHostModes::default(), false, None);
    let mut input = loan(&mut client, &mut modes, &mut rotating, &mut anchor);
    let mut effects = ScriptPresentationEffects::default();
    let project = |world: &GameLogic, point: Vec3| {
        let c = &world.view.session_view.camera;
        (c.projection_matrix * c.view_matrix).project_point3(point).truncate()
    };
    for yaw in [0., 0.9, -1.5] {
        world.view.session_view.camera.camera_yaw_radians = yaw;
        world.view.session_view.camera.camera_zoom = 200. / 300.;
        world.commit_native_camera_with_effects(&mut effects).unwrap();
        let center = world.view.session_view.target;
        for height in [0., 24.] {
            let point = center + Vec3::new(35., height, -26.);
            let original = project(&world, point);
            for steps in [-1., -0.25, 0.5, 0.75] {
                input.modern_zoom(steps, Some(point), 0., &mut world, &mut effects).unwrap();
                let pixel = project(&world, point);
                assert!(pixel.abs_diff_eq(original, 0.00015), "{pixel:?} vs {original:?}");
            }
            assert!(center.abs_diff_eq(world.view.session_view.target, 0.002));
        }
    }
}
