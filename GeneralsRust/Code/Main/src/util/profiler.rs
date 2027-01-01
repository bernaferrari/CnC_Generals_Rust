use log::info;
use game_engine::common::clock::Instant;
use std::time::Duration;

/// RAII helper for logging initialization durations that mirrors the C++ profiling prints.
pub struct InitTimer {
    label: &'static str,
    start: Instant,
    log_on_drop: bool,
}

impl InitTimer {
    pub fn new(label: &'static str) -> Self {
        Self {
            label,
            start: Instant::now(),
            log_on_drop: true,
        }
    }

    pub fn finish(mut self) -> Duration {
        self.log_on_drop = false;
        let duration = self.start.elapsed();
        info!("{} completed in {:.2}s", self.label, duration.as_secs_f32());
        duration
    }
}

impl Drop for InitTimer {
    fn drop(&mut self) {
        if self.log_on_drop {
            info!("{} completed in {:.2}s", self.label, self.start.elapsed().as_secs_f32());
        }
    }
}
