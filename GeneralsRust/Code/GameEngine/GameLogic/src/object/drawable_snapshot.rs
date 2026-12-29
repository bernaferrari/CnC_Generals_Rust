//! Snapshot/Xfer persistence for drawable state and module payloads.
//!
//! Version ordering and legacy field handling are intentionally unchanged from
//! the source implementation.

use super::*;

impl Drawable {
    /// Object restoration already borrows its owner; do not discover and lock
    /// that owner again through the bound weak reference.
    pub(crate) fn load_post_process_with_owner(&mut self, owner: Option<&Object>) {
        if let Some(owner) = owner {
            self.object_id = owner.get_id();
            self.set_transform(owner.get_transform_matrix());
        }
        if let Some(owner) = owner.filter(|_| {
            self.audio.ambient_sound_enabled && self.audio.ambient_sound_enabled_from_script
        }) {
            let time_of_day = TheGlobalData::get()
                .map(|data| data.get_time_of_day())
                .unwrap_or(TimeOfDay::Day);
            self.start_ambient_sound_internal(owner, time_of_day, true);
        } else {
            self.stop_ambient_sound();
        }
    }
}
