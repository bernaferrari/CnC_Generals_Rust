// FiringTracker, ObjectHeldHelper, and ObjectDisabledHelper
//
// Split from `helpers.rs` for module-size parity.

/// Firing tracker for weapon firing statistics (matching C++ FiringTracker).
#[derive(Debug)]
pub(crate) struct FiringTracker {
    object_id: ObjectID,
    consecutive_shots: i32,
    victim_id: ObjectID,
    frame_to_start_cooldown: UnsignedInt,
    frame_to_force_reload: UnsignedInt,
    frame_to_stop_looping_sound: UnsignedInt,
    audio_handle: crate::common::audio::AudioHandle,
    /// The engine whose TheAudio is playing `audio_handle`.
    audio: Option<TheAudio>,
    last_shot_frame: UnsignedInt,
    next_call_frame_and_phase: UnsignedInt,
}

impl Drop for FiringTracker {
    fn drop(&mut self) {
        if self.audio_handle != 0 {
            if let Some(audio) = self.audio.take() {
                audio.remove_audio_event(self.audio_handle);
            }
            self.audio_handle = 0;
        }
    }
}

impl FiringTracker {

    // C++ FiringTracker::xfer persists the tracker counters and deadlines.
    #[cfg(test)]
    pub(crate) fn set_xfer_test_state(
        &mut self,
        consecutive_shots: i32,
        victim_id: ObjectID,
        frame_to_start_cooldown: UnsignedInt,
        frame_to_force_reload: UnsignedInt,
        frame_to_stop_looping_sound: UnsignedInt,
    ) {
        self.consecutive_shots = consecutive_shots;
        self.victim_id = victim_id;
        self.frame_to_start_cooldown = frame_to_start_cooldown;
        self.frame_to_force_reload = frame_to_force_reload;
        self.frame_to_stop_looping_sound = frame_to_stop_looping_sound;
    }

    #[cfg(test)]
    pub(crate) fn xfer_test_state(&self) -> (i32, ObjectID, UnsignedInt, UnsignedInt, UnsignedInt) {
        (
            self.consecutive_shots,
            self.victim_id,
            self.frame_to_start_cooldown,
            self.frame_to_force_reload,
            self.frame_to_stop_looping_sound,
        )
    }
}

