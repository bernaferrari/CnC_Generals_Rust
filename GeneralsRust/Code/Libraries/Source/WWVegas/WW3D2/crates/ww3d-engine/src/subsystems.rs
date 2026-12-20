//! Frame timing, input events, subsystem container, and FPS tracking.

use super::*;

/// Frame timing information for game logic updates
/// Matches C++ WW3D::Sync() timing system from ww3d.cpp:1097-1101
#[derive(Debug, Clone, Copy)]
pub struct FrameTiming {
    /// Current frame number (matches WW3D::FrameCount)
    pub frame_number: u64,
    /// Time elapsed since last frame (delta time)
    pub delta_time: Duration,
    /// Total elapsed time since engine start
    pub total_time: Duration,
    /// Current frames per second
    pub fps: f32,
    /// Time when this frame started
    pub frame_start: Instant,
    /// Current sync time in milliseconds (matches WW3D::SyncTime)
    /// Reference: ww3d.h:291
    pub sync_time: u32,
    /// Previous sync time in milliseconds (matches WW3D::PreviousSyncTime)
    /// Reference: ww3d.h:297
    pub previous_sync_time: u32,
}

impl FrameTiming {
    /// Get delta time as seconds (f32)
    pub fn delta_seconds(&self) -> f32 {
        self.delta_time.as_secs_f32()
    }

    /// Get total time as seconds (f32)
    pub fn total_seconds(&self) -> f32 {
        self.total_time.as_secs_f32()
    }

    /// Get frame time in milliseconds (matches WW3D::Get_Frame_Time())
    /// Reference: ww3d.h:136
    pub fn frame_time_ms(&self) -> u32 {
        self.sync_time.wrapping_sub(self.previous_sync_time)
    }
}

/// Input event types for game logic
#[derive(Debug, Clone)]
pub enum InputEvent {
    /// Keyboard key pressed
    KeyPressed { key: String },
    /// Keyboard key released
    KeyReleased { key: String },
    /// Mouse button pressed
    MousePressed { button: u32, x: f32, y: f32 },
    /// Mouse button released
    MouseReleased { button: u32, x: f32, y: f32 },
    /// Mouse moved
    MouseMoved { x: f32, y: f32 },
    /// Mouse scrolled
    MouseScrolled { delta: f32 },
}

/// Callback trait for handling input events
pub trait InputHandler: Send + Sync {
    fn handle_input(&mut self, event: &InputEvent);
}

/// Trait for updateable subsystems
pub trait Subsystem: Send + Sync {
    /// Update the subsystem with frame timing
    fn update(&mut self, timing: &FrameTiming);

    /// Get a debug name for this subsystem
    fn name(&self) -> &str {
        "Unknown Subsystem"
    }
}

/// Container for all game subsystems
pub struct EngineSubsystems {
    /// Registered subsystems
    subsystems: Vec<Box<dyn Subsystem>>,
    /// Input event queue
    input_events: VecDeque<InputEvent>,
    /// Optional input handler callback
    input_handler: Option<Box<dyn InputHandler>>,
}

impl std::fmt::Debug for EngineSubsystems {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineSubsystems")
            .field("subsystem_count", &self.subsystems.len())
            .field("has_input_handler", &self.input_handler.is_some())
            .finish()
    }
}

impl Default for EngineSubsystems {
    fn default() -> Self {
        Self::new()
    }
}

impl EngineSubsystems {
    /// Create new subsystems container
    pub fn new() -> Self {
        Self {
            subsystems: Vec::new(),
            input_events: VecDeque::new(),
            input_handler: None,
        }
    }

    /// Register a subsystem
    pub fn register_subsystem(&mut self, subsystem: Box<dyn Subsystem>) {
        self.subsystems.push(subsystem);
    }

    /// Set an input handler for processing input events
    pub fn set_input_handler(&mut self, handler: Box<dyn InputHandler>) {
        self.input_handler = Some(handler);
    }

    /// Queue an input event for processing
    pub fn queue_input(&mut self, event: InputEvent) {
        self.input_events.push_back(event);
    }

    /// Process all queued input events
    pub fn process_input(&mut self) {
        if let Some(handler) = &mut self.input_handler {
            while let Some(event) = self.input_events.pop_front() {
                handler.handle_input(&event);
            }
        } else {
            // Clear events if no handler is set
            self.input_events.clear();
        }
    }

    /// Update all registered subsystems with frame timing
    pub fn update(&mut self, timing: &FrameTiming) {
        // Update all registered subsystems
        for subsystem in &mut self.subsystems {
            subsystem.update(timing);
        }

        // Process input events
        self.process_input();
    }

    /// Get the number of registered subsystems
    pub fn subsystem_count(&self) -> usize {
        self.subsystems.len()
    }
}

/// Frame clock override used by deterministic golden captures: every frame
/// reports the same total time and delta instead of wall time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedClock {
    pub total_time: Duration,
    pub delta_time: Duration,
}

/// FPS calculation helper
#[derive(Debug, Clone)]
pub(super) struct FpsCounter {
    pub(super) frame_times: VecDeque<Instant>,
    current_fps: f32,
    update_interval: Duration,
    last_update: Instant,
}

impl FpsCounter {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Self {
            frame_times: VecDeque::with_capacity(60),
            current_fps: 0.0,
            update_interval: Duration::from_millis(500),
            last_update: now,
        }
    }

    pub(super) fn record_frame(&mut self, frame_time: Instant) {
        self.frame_times.push_back(frame_time);

        // Keep only last second of frames
        let cutoff = frame_time - Duration::from_secs(1);
        while let Some(&oldest) = self.frame_times.front() {
            if oldest < cutoff {
                self.frame_times.pop_front();
            } else {
                break;
            }
        }

        // Update FPS periodically
        if frame_time.duration_since(self.last_update) >= self.update_interval {
            if self.frame_times.len() > 1 {
                let elapsed = frame_time.duration_since(self.frame_times[0]).as_secs_f32();
                if elapsed > 0.0 {
                    self.current_fps = (self.frame_times.len() as f32 - 1.0) / elapsed;
                }
            }
            self.last_update = frame_time;
        }
    }

    pub(super) fn fps(&self) -> f32 {
        self.current_fps
    }
}
