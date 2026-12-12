//! Windowed GPU submission ceiling. Never used to schedule a simulation step.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) const RATES: &[u32] = &[0, 15, 20, 24, 30, 45, 60, 90, 120, 144, 165, 240];

pub(super) struct RenderLimit {
    path: PathBuf,
    rate: u32,
    pub(super) pending: u32,
    next: Option<Instant>,
}

impl RenderLimit {
    pub(super) fn load(root: &Path) -> Self {
        // Keep the extension separate from Options.ini, which the WND writer replaces.
        let path = root.join("RenderLimit.txt");
        let rate = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .filter(|rate| RATES.contains(rate))
            .unwrap_or_default();
        Self {
            path,
            rate,
            pending: rate,
            next: None,
        }
    }

    pub(super) fn cancel(&mut self) {
        self.pending = self.rate;
    }

    pub(super) fn accept(&mut self) -> std::io::Result<()> {
        if self.pending != self.rate {
            std::fs::write(&self.path, self.pending.to_string())?;
            self.rate = self.pending;
            self.next = None;
        }
        Ok(())
    }

    pub(super) fn due(&mut self, now: Instant) -> bool {
        if self.rate == 0 {
            return true;
        }
        let deadline = self.next.unwrap_or(now);
        if now < deadline {
            return false;
        }
        let period = Duration::from_secs_f64(1. / f64::from(self.rate));
        // Retain fractional phase (e.g. 24 draws across 30 updates), but
        // discard missed deadlines after a stall instead of bursting.
        self.next = Some(if now.duration_since(deadline) >= period {
            now + period
        } else {
            deadline + period
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cap_only_filters_available_draws() {
        for (updates, rate, draws) in [(30, 24, 24), (60, 30, 30), (15, 60, 15), (60, 0, 60)] {
            let mut limit = RenderLimit::load(Path::new("."));
            limit.rate = rate;
            let start = Instant::now();
            let actual = (0..updates)
                .filter(|i| limit.due(start + Duration::from_secs_f64(*i as f64 / updates as f64)))
                .count();
            assert_eq!(actual, draws);
            assert!(limit.due(start + Duration::from_secs(5)));
            assert_eq!(limit.due(start + Duration::from_secs(5)), rate == 0);
        }
    }

    #[test]
    fn settings_are_staged_and_profile_local() {
        let root = std::env::temp_dir().join(format!("generals-cap-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut limit = RenderLimit::load(&root);
        limit.pending = 24;
        limit.cancel();
        assert_eq!(limit.pending, 0);
        limit.pending = 45;
        limit.accept().unwrap();
        assert_eq!(RenderLimit::load(&root).pending, 45);
        std::fs::write(&limit.path, "999").unwrap();
        assert_eq!(RenderLimit::load(&root).pending, 0);
        std::fs::remove_file(limit.path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
