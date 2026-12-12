//! Independent windowed simulation and presentation deadlines.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) const DEFAULT_RATE: u32 = 60;
pub(super) const RATES: &[u32] = &[0, 15, 20, 24, 30, 45, 60, 90, 120, 144, 165, 240];

pub(super) struct RenderLimit {
    path: PathBuf,
    rate: u32,
    pub(super) pending: u32,
    next: Option<Instant>,
    cadence: Option<(u64, Duration)>,
    next_tick: Option<Instant>,
    last_draw: Option<Instant>,
    draw_delta: Option<Duration>,
    alpha: Option<f32>,
}

impl RenderLimit {
    pub(super) fn load(root: &Path) -> Self {
        // Keep the extension separate from Options.ini, which the WND writer replaces.
        let path = root.join("RenderLimit.txt");
        let rate = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .filter(|rate| RATES.contains(rate))
            .unwrap_or(DEFAULT_RATE);
        Self {
            path,
            rate,
            pending: rate,
            next: None,
            cadence: None,
            next_tick: None,
            last_draw: None,
            draw_delta: None,
            alpha: None,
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

    pub(super) fn period(&self) -> Option<Duration> {
        (self.rate != 0).then(|| Duration::from_secs_f64(1. / f64::from(self.rate)))
    }

    // Advance from the previous deadline so timer jitter doesn't reduce the
    // target rate. A stalled host drops backlog instead of bursting updates.
    fn advance(deadline: Instant, now: Instant, period: Duration) -> Instant {
        if now.saturating_duration_since(deadline) >= period {
            now + period
        } else {
            deadline + period
        }
    }

    pub(super) fn begin(&mut self, now: Instant, cadence: Option<(u64, Duration)>) -> bool {
        if self.cadence != cadence {
            self.cadence = cadence;
            self.next = None;
            self.next_tick = None;
            self.last_draw = None;
            self.draw_delta = None;
            self.alpha = None;
        }
        let Some((_, period)) = cadence else {
            return true;
        };
        let deadline = self.next_tick.unwrap_or(now);
        // Coalesce rounding differences between e.g. 2 x 16,666,667 ns
        // and 33,333,333 ns, without an extra host wake.
        if now + Duration::from_micros(20) < deadline {
            return false;
        }
        self.next_tick = Some(Self::advance(deadline, now, period));
        true
    }

    pub(super) fn paced(&self) -> bool {
        self.cadence.is_some()
    }

    pub(super) fn wake(&self) -> Option<Instant> {
        let tick = self.next_tick?;
        Some(self.next.map_or_else(Instant::now, |draw| tick.min(draw)))
    }

    pub(super) fn alpha(&self) -> Option<f32> {
        self.alpha
    }
    pub(super) fn draw_delta(&self) -> Option<Duration> {
        self.draw_delta
    }

    pub(super) fn due(&mut self, now: Instant) -> bool {
        let period = self.period();
        if let Some(period) = period {
            let deadline = self.next.unwrap_or(now);
            if now + Duration::from_micros(20) < deadline {
                return false;
            }
            self.next = Some(Self::advance(deadline, now, period));
        }
        if let (Some((_, tick)), Some(next)) = (self.cadence, self.next_tick) {
            self.alpha = Some(if period.is_none_or(|draw| draw < tick) {
                (1. - next.saturating_duration_since(now).as_secs_f32() / tick.as_secs_f32())
                    .clamp(0., 1.)
            } else {
                1.
            });
            self.draw_delta = Some(self.last_draw.replace(now).map_or_else(
                || period.unwrap_or(tick),
                |last| now.saturating_duration_since(last),
            ));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_deadlines_and_blends() {
        for hz in [15, 30, 45, 60] {
            for &fps in &RATES[1..] {
                let mut limit = RenderLimit::load(Path::new("."));
                limit.rate = fps;
                let tick = Duration::from_secs_f64(1. / hz as f64);
                let start = Instant::now();
                let mut now = start;
                let (mut ticks, mut draws) = (0, 0);
                let mut total = Duration::ZERO;
                while now < start + Duration::from_millis(999) {
                    if limit.begin(now, Some((1, tick))) {
                        ticks += 1;
                    }
                    if limit.due(now) {
                        if fps % hz == 0 && fps > hz {
                            let frames = fps / hz;
                            let expected = (draws % frames) as f32 / frames as f32;
                            assert!((limit.alpha().unwrap() - expected).abs() < 0.001);
                        }
                        total += limit.draw_delta().unwrap();
                        draws += 1;
                    }
                    let next = limit.wake().unwrap();
                    assert!(next > now);
                    now = next;
                }
                assert_eq!((ticks, draws), (hz, fps));
                assert!(total.abs_diff(Duration::from_secs(1)) < Duration::from_micros(50));
                assert!(limit.begin(now, None));
                assert!(limit.wake().is_none() && limit.alpha().is_none());
            }
        }
    }

    #[test]
    fn unbounded_draws_do_not_drive_ticks_or_carry_across_worlds() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 0;
        let start = Instant::now();
        let tick = Duration::from_secs_f64(1. / 30.);
        assert!(limit.begin(start, Some((1, tick))));
        assert!(limit.due(start));
        for n in 1..8 {
            let now = start + tick * n / 8;
            assert!(!limit.begin(now, Some((1, tick))));
            assert!(limit.due(now));
            assert!((limit.alpha().unwrap() - n as f32 / 8.).abs() < 0.001);
        }
        let stalled = start + Duration::from_secs(3);
        assert!(limit.begin(stalled, Some((1, tick))));
        assert!(!limit.begin(stalled, Some((1, tick))));
        assert!(limit.begin(stalled, Some((2, tick))));
        assert!(limit.alpha().is_none());
    }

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
        assert_eq!(limit.pending, DEFAULT_RATE);
        limit.pending = 45;
        limit.accept().unwrap();
        assert_eq!(RenderLimit::load(&root).pending, 45);
        std::fs::write(&limit.path, "999").unwrap();
        assert_eq!(RenderLimit::load(&root).pending, DEFAULT_RATE);
        std::fs::remove_file(limit.path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
