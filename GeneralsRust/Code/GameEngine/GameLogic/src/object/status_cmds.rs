//! Object status/geometry/selectability helpers (C++ Object.cpp).
//!
//! Lives beside `object_status.rs` so the live status file stays a thin
//! dispatcher and Fix02 can keep growing `object.rs` with only `mod` lines.


use super::*;

impl Object {

    /// C++ `Object::setStatus` REPULSOR arm (Object.cpp:965-970).
    pub(super) fn wake_repulsor_helper_for_status(&mut self) {
        let Some(helper) = &mut self.installed.helpers.repulsor else {
            return;
        };
        let wake_frame =
            crate::helpers::TheGameLogic::get_frame().saturating_add(2 * LOGICFRAMES_PER_SECOND);
        helper.wake_for_clear(wake_frame);
    }
}
