use super::host_draw_schedule::{HOST_VISUAL_FRAME_MS, HostDrawSchedule, HostPresentVisualInput};
use crate::game_logic::ObjectId;
use glam::Mat4;

const LIVE: HostPresentVisualInput = HostPresentVisualInput {
    visual_dt_ms: HOST_VISUAL_FRAME_MS,
    frozen: false,
};

#[test]
fn schedules_and_cached_local_matrices_are_instance_owned() {
    let id = ObjectId(8);
    let matrix = Mat4::from_rotation_x(0.4);
    let mut first = HostDrawSchedule::default();
    let mut second = HostDrawSchedule::default();
    first.begin_presented_frame(LIVE);
    first.note_loco_applied(id, matrix);
    second.begin_presented_frame(LIVE);
    assert_eq!(first.cached_applied_matrix(id), Some(matrix));
    assert_eq!(second.cached_applied_matrix(id), None);
    assert!(!first.should_calc_loco(id));
    assert!(second.should_calc_loco(id));
    assert!(first.should_calc_loco(ObjectId(9)));
}

#[test]
fn frozen_and_zero_time_frames_discard_old_matrices_until_thaw() {
    let id = ObjectId(8);
    let mut state = HostDrawSchedule::default();
    for stopped in [
        HostPresentVisualInput {
            frozen: true,
            ..LIVE
        },
        HostPresentVisualInput {
            visual_dt_ms: 0,
            ..LIVE
        },
    ] {
        state.begin_presented_frame(LIVE);
        assert!(state.should_calc_loco(id));
        state.note_loco_applied(id, Mat4::IDENTITY);
        state.begin_presented_frame(stopped);
        assert_eq!(state.cached_applied_matrix(id), None);
        assert!(!state.should_calc_loco(id));
    }
    state.begin_presented_frame(LIVE);
    assert!(state.should_calc_loco(id));
}
