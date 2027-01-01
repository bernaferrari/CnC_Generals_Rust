////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// PerfTimer.rs ////////////////////////////////////////////////////////////////////////////////////
// John McDonald
// July 2002

#[cfg(feature = "perf_timers")]
use std::cell::RefCell;
use std::collections::HashMap;
#[cfg(feature = "perf_timers")]
use std::fs::File;
#[cfg(feature = "perf_timers")]
use std::io::Write;
#[cfg(feature = "perf_timers")]
use std::sync::Arc;
use std::sync::OnceLock;
use crate::common::clock::Instant;
use std::time::Duration;
#[cfg(feature = "perf_timers")]
use tracing::span::EnteredSpan;

use crate::common::time;
#[cfg(feature = "perf_timers")]
use tracing::{Level, event};

/// High precision timer type
pub type PrecisionTime = u64;

static PRECISION_TIMER_ORIGIN: OnceLock<Instant> = OnceLock::new();

/// Precision timer utilities
pub struct PrecisionTimer;

impl PrecisionTimer {
    /// Initialize precision timer
    pub fn init() {
        let _ = PRECISION_TIMER_ORIGIN.get_or_init(Instant::now);
    }

    /// Get high precision time
    pub fn get_time() -> PrecisionTime {
        PRECISION_TIMER_ORIGIN
            .get_or_init(Instant::now)
            .elapsed()
            .as_nanos() as PrecisionTime
    }

}

#[cfg(feature = "perf_timers")]
#[derive(Default)]
struct PerfGatherState {
    running_time_gross: PrecisionTime,
    running_time_net: PrecisionTime,
    call_count: u32,
}

#[cfg(feature = "perf_timers")]
impl PerfGatherState {
    /// Fold a finished sample into the running totals (mirrors the C++
    /// `PerfGather::finalizeSample` accumulation order).
    fn finalize(&mut self, elapsed: PrecisionTime, ignored: bool) -> PerfSample {
        let mut sample = PerfSample {
            elapsed_ns: elapsed,
            running_time_gross: self.running_time_gross,
            running_time_net: self.running_time_net,
            call_count: self.call_count,
            ignored,
        };

        if !ignored {
            self.running_time_gross = self.running_time_gross.saturating_add(elapsed);
            self.running_time_net = self.running_time_net.saturating_add(elapsed);
            self.call_count = self.call_count.saturating_add(1);

            sample.running_time_gross = self.running_time_gross;
            sample.running_time_net = self.running_time_net;
            sample.call_count = self.call_count;
        }

        sample
    }
}

#[cfg(feature = "perf_timers")]
#[derive(Clone, Debug)]
struct PerfSample {
    elapsed_ns: PrecisionTime,
    running_time_gross: PrecisionTime,
    running_time_net: PrecisionTime,
    call_count: u32,
    ignored: bool,
}

#[cfg(feature = "perf_timers")]
#[derive(Default, Clone, Debug)]
struct PerfSnapshot {
    identifier: Arc<str>,
    running_time_gross: PrecisionTime,
    running_time_net: PrecisionTime,
    call_count: u32,
}

#[cfg(feature = "perf_timers")]
/// Performance data gathering
pub struct PerfGather {
    identifier: Arc<str>,
    net_time_only: bool,
    state: RefCell<PerfGatherState>,
}

#[cfg(feature = "perf_timers")]
impl PerfGather {

    /// Create a new performance gatherer backed by an `Arc`
    pub fn new(identifier: &str, net_only: bool) -> Arc<Self> {
        assert!(
            !identifier.contains(','),
            "PerfGather names must not contain commas"
        );

        Arc::new(Self {
            identifier: Arc::<str>::from(identifier),
            net_time_only: net_only,
            state: RefCell::new(PerfGatherState::default()),
        })
    }

    /// Get identifier
    pub fn identifier(&self) -> &str {
        &self.identifier
    }

    fn start_sample(&self) -> PrecisionTime {
        PrecisionTimer::get_time()
    }

    fn finalize_sample(&self, start_time: PrecisionTime, ignored: bool) -> PerfSample {
        let end_time = PrecisionTimer::get_time();
        let elapsed = end_time.saturating_sub(start_time);

        self.state.borrow_mut().finalize(elapsed, ignored)
    }

    fn emit_tracing_sample(&self, sample: &PerfSample) {
        let elapsed_ms = sample.elapsed_ns as f64 / 1_000_000.0;
        event!(
            target: "perf_timers",
            Level::TRACE,
            timer = %self.identifier,
            elapsed_ns = sample.elapsed_ns,
            elapsed_ms,
            total_gross_ns = sample.running_time_gross,
            total_net_ns = sample.running_time_net,
            call_count = sample.call_count,
            ignored = sample.ignored,
            "perf_timer_sample"
        );
    }

    fn snapshot(&self) -> PerfSnapshot {
        let state = self.state.borrow();
        PerfSnapshot {
            identifier: self.identifier.clone(),
            running_time_gross: state.running_time_gross,
            running_time_net: state.running_time_net,
            call_count: state.call_count,
        }
    }

    fn reset(&self) {
        *self.state.borrow_mut() = PerfGatherState::default();
    }

    /// Reset all registered PerfGather instances
    pub fn reset_all() {
        with_perf_registry(|registry| registry.reset_all());
    }

}

#[cfg(feature = "perf_timers")]
/// Automatic performance gathering RAII guard
pub struct AutoPerfGather {
    gather: Arc<PerfGather>,
    start_time: PrecisionTime,
    ignored: bool,
    span: Option<EnteredSpan>,
}

#[cfg(feature = "perf_timers")]
impl AutoPerfGather {
    pub fn new(gather: Arc<PerfGather>, ignored: bool) -> Self {
        let span = tracing::trace_span!("perf_timer", timer = %gather.identifier());
        let start_time = gather.start_sample();

        Self {
            gather,
            start_time,
            ignored,
            span: Some(span.entered()),
        }
    }
}

#[cfg(feature = "perf_timers")]
impl Drop for AutoPerfGather {
    fn drop(&mut self) {
        let sample = self.gather.finalize_sample(self.start_time, self.ignored);
        self.gather.emit_tracing_sample(&sample);

        if let Some(span) = self.span.take() {
            drop(span);
        }
    }
}

#[cfg(feature = "perf_timers")]
#[derive(Default)]
struct PerfGatherRegistry {
    timers: RefCell<Vec<Arc<PerfGather>>>,
}

#[cfg(feature = "perf_timers")]
impl PerfGatherRegistry {
    fn register(&self, gather: Arc<PerfGather>) -> Arc<PerfGather> {
        let mut timers = self.timers.borrow_mut();
        if timers
            .iter()
            .any(|existing| existing.identifier().eq(gather.identifier()))
        {
            return gather;
        }

        timers.push(gather.clone());
        gather
    }

    fn reset_all(&self) {
        for timer in self.timers.borrow().iter() {
            timer.reset();
        }
        event!(target: "perf_timers", Level::DEBUG, "reset_all_perf_timers");
    }

    fn snapshot(&self) -> Vec<Arc<PerfGather>> {
        self.timers.borrow().clone()
    }

}

#[cfg(feature = "perf_timers")]
static PERF_GATHER_REGISTRY: std::sync::LazyLock<std::sync::Mutex<PerfGatherRegistry>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(PerfGatherRegistry::default()));

#[cfg(feature = "perf_timers")]
fn with_perf_registry<R>(f: impl FnOnce(&PerfGatherRegistry) -> R) -> R {
    f(&PERF_GATHER_REGISTRY.lock().unwrap_or_else(|p| p.into_inner()))
}

#[cfg(feature = "perf_timers")]
pub fn register_perf_timer(identifier: &str, net_only: bool) -> Arc<PerfGather> {
    let gather = PerfGather::new(identifier, net_only);
    with_perf_registry(|registry| registry.register(gather.clone()))
}

/// Macros for performance timing (enabled only with perf_timers feature)
#[macro_export]
macro_rules! declare_perf_timer {
    ($id:ident) => {
        #[cfg(feature = "perf_timers")]
        fn get_perf_timer_handle() -> std::sync::Arc<$crate::common::perf_timer::PerfGather> {
            static INSTANCE: std::sync::OnceLock<
                std::sync::Arc<$crate::common::perf_timer::PerfGather>,
            > = std::sync::OnceLock::new();

            INSTANCE
                .get_or_init(|| {
                    $crate::common::perf_timer::register_perf_timer(stringify!($id), true)
                })
                .clone()
        }
    };
}

#[macro_export]
macro_rules! declare_total_perf_timer {
    ($id:ident) => {
        #[cfg(feature = "perf_timers")]
        fn get_total_perf_timer_handle() -> std::sync::Arc<$crate::common::perf_timer::PerfGather> {
            static INSTANCE: std::sync::OnceLock<
                std::sync::Arc<$crate::common::perf_timer::PerfGather>,
            > = std::sync::OnceLock::new();

            INSTANCE
                .get_or_init(|| {
                    $crate::common::perf_timer::register_perf_timer(stringify!($id), false)
                })
                .clone()
        }
    };
}

#[macro_export]
macro_rules! use_perf_timer {
    ($id:ident) => {
        #[cfg(feature = "perf_timers")]
        let _auto_perf =
            $crate::common::perf_timer::AutoPerfGather::new(get_perf_timer_handle(), false);
    };
}

#[macro_export]
macro_rules! ignore_perf_timer {
    ($id:ident) => {
        #[cfg(feature = "perf_timers")]
        let _auto_perf =
            $crate::common::perf_timer::AutoPerfGather::new(get_perf_timer_handle(), true);
    };
}

/// No-op versions when performance timers are disabled
#[cfg(not(feature = "perf_timers"))]
pub struct PerfGather;

#[cfg(not(feature = "perf_timers"))]
impl PerfGather {
    pub fn new(_identifier: &str, _net_only: bool) -> Self {
        Self
    }
    pub fn start_timer(&mut self) {}
    pub fn stop_timer(&mut self) {}
    pub fn reset(&mut self) {}
    pub fn reset_all() {}
}

#[cfg(not(feature = "perf_timers"))]
pub struct AutoPerfGather;

#[cfg(not(feature = "perf_timers"))]
impl AutoPerfGather {
    pub fn new<T>(_guard: T, _ignored: bool) -> Self {
        Self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::sleep;
    use std::time::Duration;

    #[test]
    fn test_precision_timer() {
        PrecisionTimer::init();
        let time1 = PrecisionTimer::get_time();
        sleep(Duration::from_millis(1));
        let time2 = PrecisionTimer::get_time();

        assert!(time2 > time1);
    }

    #[cfg(feature = "perf_timers")]
    #[test]
    fn perf_gather_records_samples() {
        let gather = super::register_perf_timer("perf_gather_records_samples", true);
        super::PerfGather::reset_all();

        {
            let _guard = super::AutoPerfGather::new(gather.clone(), false);
            sleep(Duration::from_millis(1));
        }

        let snapshot = gather.snapshot();
        assert_eq!(snapshot.call_count, 1);
        assert!(snapshot.running_time_gross > 0);
    }

    #[cfg(feature = "perf_timers")]
    #[test]
    fn perf_gather_ignores_samples() {
        let gather = super::register_perf_timer("perf_gather_ignores_samples", true);
        super::PerfGather::reset_all();

        {
            let _guard = super::AutoPerfGather::new(gather.clone(), true);
            sleep(Duration::from_millis(1));
        }

        let snapshot = gather.snapshot();
        assert_eq!(snapshot.call_count, 0);
        assert_eq!(snapshot.running_time_gross, 0);
    }

}
