//! Control bar resizer state and policy.
//!
//! Ported from `ControlBarResizer.cpp`.

use std::cell::RefCell;

/// Mirrors the C++ `ResizerWindow` data blob.
#[derive(Debug, Clone)]
pub struct ResizerWindow {
    pub name: String,
    pub default_pos: (i32, i32),
    pub default_size: (u32, u32),
    pub alt_pos: (i32, i32),
    pub alt_size: (u32, u32),
}

impl ResizerWindow {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            default_pos: (0, 0),
            default_size: (0, 0),
            alt_pos: (0, 0),
            alt_size: (0, 0),
        }
    }
}

// THREAD: main thread only — window list is instance state on ControlBarResizerLatch
// (no process TLS); RefCell is local to one resizer instance.
#[derive(Debug)]
pub struct IniControlBarResizer {
    windows: RefCell<Vec<ResizerWindow>>,
    base_resolution: (u32, u32),
}

impl Default for IniControlBarResizer {
    fn default() -> Self {
        Self {
            windows: RefCell::new(Vec::new()),
            base_resolution: (800, 600),
        }
    }
}

impl IniControlBarResizer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_window(&self, window: ResizerWindow) {
        self.windows.borrow_mut().push(window);
    }

    pub fn clear(&self) {
        self.windows.borrow_mut().clear();
    }

    pub fn window_count(&self) -> usize {
        self.windows.borrow().len()
    }
}

impl IniControlBarResizer {
    fn resize(&self, width: u32, height: u32) -> Result<(), Box<dyn std::error::Error>> {
        let (base_w, base_h) = self.base_resolution;
        let scale_x = width as f32 / base_w as f32;
        let scale_y = height as f32 / base_h as f32;

        let windows = self.windows.borrow();
        log::trace!(
            "ControlBarResizer resize {} windows to {}x{} (scale {:.3}, {:.3})",
            windows.len(),
            width,
            height,
            scale_x,
            scale_y
        );

        Ok(())
    }
}

/// Residual: last ControlBar resizer action requested by residual peels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ResidualControlBarResizerAction {
    #[default]
    None = 0,
    AddWindow = 1,
    Clear = 2,
    SetBaseResolution = 3,
    Resize = 4,
    GetOptimal = 5,
    Prepare = 6,
}

/// Per-ControlBar resizer latch (was TLS + process atomics).
///
/// C++ ControlBarResizer is instance state on the bar; Rust owns the resizer
/// and residual peels per client so multiple instances never share TLS/statics.
#[derive(Debug, Default)]
pub struct ControlBarResizerLatch {
    pub last_action: ResidualControlBarResizerAction,
    pub resizer: IniControlBarResizer,
}
