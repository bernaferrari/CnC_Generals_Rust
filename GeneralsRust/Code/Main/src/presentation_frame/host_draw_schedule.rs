//! Per-presentation matrix cache for the host physics test harness.
//!
//! Native draws advance the receiving drawable directly, including repeat
//! draws across views. Only the frozen-input harness reuses a local matrix.

use crate::game_logic::ObjectId;
use glam::Mat4;
use std::collections::HashMap;

pub(super) const HOST_VISUAL_FRAME_MS: u32 = 33;

#[derive(Debug, Clone, Copy)]
pub(super) struct HostPresentVisualInput {
    pub visual_dt_ms: u32,
    pub frozen: bool,
}

#[derive(Debug, Default)]
pub(super) struct HostDrawSchedule {
    frame: Option<HostPresentVisualInput>,
    applied: HashMap<ObjectId, Mat4>,
}

impl HostDrawSchedule {
    pub(super) fn begin_presented_frame(&mut self, input: HostPresentVisualInput) {
        self.frame = Some(input);
        self.applied.clear();
    }

    pub(super) fn cached_applied_matrix(&self, id: ObjectId) -> Option<Mat4> {
        self.applied.get(&id).copied()
    }

    pub(super) fn note_loco_applied(&mut self, id: ObjectId, matrix: Mat4) {
        if self.frame.is_some() {
            self.applied.insert(id, matrix);
        }
    }

    pub(super) fn should_calc_loco(&self, id: ObjectId) -> bool {
        self.frame
            .is_none_or(|frame| !frame.frozen && frame.visual_dt_ms != 0)
            && !self.applied.contains_key(&id)
    }
}
