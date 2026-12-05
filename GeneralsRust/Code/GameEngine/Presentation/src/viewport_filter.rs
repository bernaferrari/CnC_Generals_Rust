//! Viewport filter data shared by the renderer and camera archive.
use serde::{Deserialize, Serialize};

pub const MOTION_BLUR_MAX_COUNT: i32 = 60;
pub const MOTION_BLUR_COUNT_STEP: i32 = 5;

/// Viewport post-process filter type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterType {
    Null,
    BlackAndWhite,
    Crossfade,
    MotionBlur,
}

/// Viewport post-process filter mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterMode {
    Null,
    BWBlackAndWhite,
    BWRedAndWhite,
    BWGreenAndWhite,
    CrossfadeFbMask,
    MBInAndOutAlpha,
    MBInAndOutSaturate,
    MBInAlpha,
    MBOutAlpha,
    MBInSaturate,
    MBOutSaturate,
    MBEndPanAlpha,
    MBPanAlpha,
    MBPanAlpha1,
    MBPanAlpha2,
    MBPanAlpha3,
}

/// State captured at a presentation frame boundary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewportFilterContinuation {
    pub filter: FilterType,
    pub mode: FilterMode,
    pub position: Option<[f32; 3]>,
    pub fade_total: i32,
    pub fade_progress: i32,
    pub fade_direction: i32,
    pub count: i32,
    pub decrement: bool,
    pub last_logic_frame: u32,
    pub skip_render: bool,
    pub prior_scroll: [f32; 2],
    pub pan_factor: i32,
}

impl ViewportFilterContinuation {
    pub fn validate(&self) -> Result<(), String> {
        // C++ completes a nonzero fade before returning from set/preRender.
        // A pending zero-duration fade is valid until its first render, but a
        // positive-duration fade cannot be saved at or beyond completion.
        let completed_fade = self.fade_direction != 0
            && self.fade_total > 0
            && self.fade_progress >= self.fade_total;
        // PAN/ENDPAN retain an authored pan limit; ordinary blur always uses
        // MAX_COUNT. Inactive filters may retain the previous PAN counters.
        let pan = matches!(
            self.mode,
            FilterMode::MBPanAlpha
                | FilterMode::MBPanAlpha1
                | FilterMode::MBPanAlpha2
                | FilterMode::MBPanAlpha3
                | FilterMode::MBEndPanAlpha
        );
        let count_limit = if self.filter == FilterType::MotionBlur && !pan {
            MOTION_BLUR_MAX_COUNT
        } else {
            self.pan_factor.max(MOTION_BLUR_MAX_COUNT)
        };
        if self
            .position
            .is_some_and(|position| !position.into_iter().all(f32::is_finite))
            || !self.prior_scroll.into_iter().all(f32::is_finite)
            || self.fade_total < 0
            || self.fade_progress < 0
            || self.fade_progress > self.fade_total
            || completed_fade
            || self.pan_factor < 1
            || self.count < -MOTION_BLUR_COUNT_STEP
            || self.count > count_limit
            || !(-1..=1).contains(&self.fade_direction)
        {
            return Err("invalid viewport filter continuation".into());
        }
        Ok(())
    }
}
