//! Original compiled predicate/cancellation-tail records, not a terrain or
//! full-engine oracle. Regenerate with scripts/generate_camera_completion_cpp.py.
use super::*;
use game_client::display::view::{FilterMode, FilterType};

#[test]
fn receiving_camera_completion_and_look_at_match_original_cpp_component() {
    let filters = [
        FilterType::Null,
        FilterType::BlackAndWhite,
        FilterType::Crossfade,
        FilterType::MotionBlur,
    ];
    let modes = [
        FilterMode::Null,
        FilterMode::BWBlackAndWhite,
        FilterMode::BWRedAndWhite,
        FilterMode::BWGreenAndWhite,
        FilterMode::CrossfadeFbMask,
        FilterMode::MBInAndOutAlpha,
        FilterMode::MBInAndOutSaturate,
        FilterMode::MBInAlpha,
        FilterMode::MBOutAlpha,
        FilterMode::MBInSaturate,
        FilterMode::MBOutSaturate,
        FilterMode::MBEndPanAlpha,
        FilterMode::MBPanAlpha,
        FilterMode::MBPanAlpha1,
        FilterMode::MBPanAlpha2,
        FilterMode::MBPanAlpha3,
    ];
    let mut world = GameLogic::new();
    let mut count = 0;
    for line in include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/camera_completion_cpp.csv"
    ))
    .lines()
    .filter(|l| !l.starts_with('#'))
    {
        let row: Vec<usize> = line.split(',').map(|v| v.parse().unwrap()).collect();
        assert_eq!(row.len(), 8);
        let [mask, filter, mode, before, after, rotate, pitch, zoom]: [usize; 8] =
            row.try_into().unwrap();
        world.view.session_view.camera.rotation_registers =
            crate::presentation_frame::camera::registers::RotationRegisters::import_v7_scalar(
                world
                    .view.session_view
                    .camera
                    .rotation_registers
                    .scalar_start()
                    .unwrap_or(0.),
                (mask & 1 != 0).then_some(1.),
            );
        world.view.session_view.camera.camera_pitch_target = (mask & 2 != 0).then_some(1.);
        world.view.session_view.camera.camera_zoom_target = (mask & 4 != 0).then_some(1.);
        world.view.session_view.scripted.script_camera_freeze_time = true;
        world.view.session_view.filter.set_filter(filters[filter]);
        world.view.session_view.filter.set_mode(modes[mode]);
        assert_eq!(
            world.camera_movement_finished(),
            before != 0,
            "before {line}"
        );
        assert_eq!(
            world.is_script_camera_time_frozen(),
            before == 0,
            "freeze before {line}"
        );
        world.cancel_scripted_camera_from_player_look_at();
        assert_eq!(world.camera_movement_finished(), after != 0, "after {line}");
        assert_eq!(
            world.is_script_camera_time_frozen(),
            after == 0,
            "freeze after {line}"
        );
        assert!(
            world.view.session_view.scripted.script_camera_freeze_time,
            "LookAt does not disarm freeze {line}"
        );
        assert_eq!(
            world.view.session_view.camera.rotation_registers.active(),
            rotate != 0,
            "rotate {line}"
        );
        assert_eq!(
            world.view.session_view.camera.camera_pitch_target.is_some(),
            pitch != 0,
            "pitch {line}"
        );
        assert_eq!(
            world.view.session_view.camera.camera_zoom_target.is_some(),
            zoom != 0,
            "zoom {line}"
        );
        count += 1;
    }
    assert_eq!(count, 512);
}
