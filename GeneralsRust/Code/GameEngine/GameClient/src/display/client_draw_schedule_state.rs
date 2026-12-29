//! Frame admission for one W3D display (W3DDisplay.cpp:1730–1782).

#[derive(Debug)]
pub struct ClientDrawScheduleState {
    pub sync_time_ms: u32,
    last_client_frame: u32,
    #[cfg(test)]
    pub(super) drawn: Vec<u32>,
}

impl Default for ClientDrawScheduleState {
    fn default() -> Self {
        Self {
            sync_time_ms: 0,
            // Original unsigned lastFrame = ~0, including on the first call.
            last_client_frame: u32::MAX,
            #[cfg(test)]
            drawn: Vec::new(),
        }
    }
}

impl ClientDrawScheduleState {
    /// A frozen display still consumes this frame. Unpausing in the same
    /// client frame must not admit a second pass over the drawables.
    pub(super) fn begin_frame(&mut self, frame: u32) -> bool {
        #[cfg(test)]
        self.drawn.clear();
        std::mem::replace(&mut self.last_client_frame, frame) != frame
    }

    pub(super) fn advance_visual_sync(&mut self) {
        self.sync_time_ms = self.sync_time_ms.wrapping_add(super::W3D_FRAME_LENGTH_MS);
    }
}
