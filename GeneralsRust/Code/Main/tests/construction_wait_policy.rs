//! Slow diagnostics wait for the real scaffold; they never synthesize success.
#[path = "../src/executable_smoke/construction_wait.rs"]
mod construction_wait;
use construction_wait::{
    ConstructionPhase, ConstructionStatus, ConstructionWait, construction_timeout,
    construction_wait,
};
use std::time::Duration;

fn status(id: u32, phase: ConstructionPhase) -> ConstructionStatus {
    ConstructionStatus { id, phase }
}

#[test]
fn extended_wait_requires_a_seen_and_completed_scaffold() {
    let default = construction_timeout(None);
    let extended = construction_timeout(Some("240"));
    assert_eq!(default, Duration::from_secs(90));
    assert_eq!(extended, Duration::from_secs(240));
    assert_eq!(construction_timeout(Some("0")), default);
    assert_eq!(construction_timeout(Some("901")), default);
    assert_eq!(construction_timeout(Some("invalid")), default);
    let elapsed = Duration::from_secs(120);
    // Scaffold seen but still building past the default timeout: timed out.
    assert_eq!(
        construction_wait(
            Some(1),
            Some(status(1, ConstructionPhase::Building)),
            elapsed,
            default
        ),
        ConstructionWait::TimedOut
    );
    // Same scaffold with the extended timeout: keep waiting.
    assert_eq!(
        construction_wait(
            Some(1),
            Some(status(1, ConstructionPhase::Building)),
            elapsed,
            extended
        ),
        ConstructionWait::Pending
    );
    // Construction commanded but no scaffold status published yet: pending.
    assert_eq!(
        construction_wait(Some(1), None, elapsed, extended),
        ConstructionWait::Pending
    );
    // No construction target at all: a stray ready status never counts.
    assert_eq!(
        construction_wait(
            None,
            Some(status(1, ConstructionPhase::Ready)),
            elapsed,
            extended
        ),
        ConstructionWait::Pending
    );
    // Scaffold seen and completed for the target id: ready, carrying that id.
    assert_eq!(
        construction_wait(
            Some(1),
            Some(status(1, ConstructionPhase::Ready)),
            elapsed,
            extended
        ),
        ConstructionWait::Ready(1)
    );
    // Completion is signaled by the published phase, not a minimum delay:
    // a building scaffold early in the wait is still pending.
    assert_eq!(
        construction_wait(
            Some(1),
            Some(status(1, ConstructionPhase::Building)),
            Duration::from_secs(8),
            extended
        ),
        ConstructionWait::Pending
    );
    // A ready status for a different id never satisfies the target.
    assert_eq!(
        construction_wait(
            Some(1),
            Some(status(2, ConstructionPhase::Ready)),
            elapsed,
            extended
        ),
        ConstructionWait::Pending
    );
    // Still incomplete beyond even the extended timeout: timed out.
    assert_eq!(
        construction_wait(
            Some(1),
            Some(status(1, ConstructionPhase::Building)),
            Duration::from_secs(241),
            extended
        ),
        ConstructionWait::TimedOut
    );
    // Readiness wins over the timeout: a completed scaffold is ready even
    // when it finishes after the timeout has already passed.
    assert_eq!(
        construction_wait(
            Some(1),
            Some(status(1, ConstructionPhase::Ready)),
            Duration::from_secs(241),
            extended
        ),
        ConstructionWait::Ready(1)
    );
}
