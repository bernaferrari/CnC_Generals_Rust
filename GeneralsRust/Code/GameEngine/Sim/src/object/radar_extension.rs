//! The installed RadarUpdate module's per-object animation continuation.

use serde::{Deserialize, Serialize};

/// C++ RadarUpdate.cpp serializes these three values in this order. The
/// active flag enables radar immediately, independently of the completion latch.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RadarExtension {
    deadline: u32,
    complete: bool,
    active: bool,
}

impl RadarExtension {
    pub fn from_saved_fields(deadline: u32, complete: bool, active: bool) -> Self {
        Self {
            deadline,
            complete,
            active,
        }
    }

    /// Zero is the original scheduler sentinel, including on frame wrap.
    pub fn deadline(&self) -> u32 {
        self.deadline
    }

    pub fn is_complete(&self) -> bool {
        self.complete
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The completion latch survives later requests (RadarUpdate.cpp:50–67).
    pub fn schedule(&mut self, deadline: u32) {
        self.deadline = deadline;
        self.active = true;
    }

    /// Publish completion before the caller updates its Drawable.
    pub fn finish_if_due(&mut self, frame: u32) -> bool {
        if self.deadline == 0 || self.complete || frame <= self.deadline {
            return false;
        }
        self.complete = true;
        self.deadline = 0;
        true
    }
}
