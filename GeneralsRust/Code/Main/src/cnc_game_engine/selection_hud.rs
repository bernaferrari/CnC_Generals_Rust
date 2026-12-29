//! Selection / HUD click gates that C++ owns in Mouse / SelectionXlat / LookAtXlat.

pub(super) use crate::pick_ray::{
    OS_DOUBLE_CLICK_SLOP_PX, is_os_style_double_click, world_lmb_selection_allowed,
};

/// Mouse.cpp:209–214 and 245–250 receive OS double-click events. Sample the
/// current setting on each click when emulating these events in the host.
pub(super) fn os_double_click_time_ms() -> u128 {
    u128::from(game_engine::common::system::mouse::double_click_time_ms().unwrap_or(500))
}

/// C++ `LookAtXlat.cpp:352-358` + `SelectionXlat.cpp:1253-1258` OPTIONS.
pub(super) fn meta_options_clears_lookat_and_drag() -> (bool, bool) {
    (false, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_respects_the_exclusive_os_time_limit() {
        let limit = os_double_click_time_ms();
        assert!(limit > 0);
        let double_click =
            |elapsed| is_os_style_double_click(elapsed, 0.0, 0.0, limit, OS_DOUBLE_CLICK_SLOP_PX);
        assert!(double_click(limit - 1));
        assert!(!double_click(limit));
    }

    #[test]
    fn options_stops_rmb_scroll_and_cancels_drag() {
        let (scrolling, dragging) = meta_options_clears_lookat_and_drag();
        assert!(!scrolling);
        assert!(!dragging);
    }
}
