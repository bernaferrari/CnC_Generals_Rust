
/// Animation override settings
///
/// Used to override animation behavior (duration, frame, etc.)
#[derive(Debug, Clone)]
struct AnimationOverride {
    /// Override for animation loop duration (in frames)
    duration_frames: Option<u32>,

    /// Override for animation completion time (in frames, for ONCE animations)
    completion_frames: Option<u32>,

    /// Manual frame override
    manual_frame: Option<i32>,
}

impl AnimationOverride {
    fn new() -> Self {
        Self {
            duration_frames: None,
            completion_frames: None,
            manual_frame: None,
        }
    }

    #[allow(dead_code)]
    fn clear(&mut self) {
        self.duration_frames = None;
        self.completion_frames = None;
        self.manual_frame = None;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveModelState {
    Condition(usize),
    Transition(usize),
}
