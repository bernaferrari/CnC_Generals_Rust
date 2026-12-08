#[path = "../src/executable_smoke/construction_wait.rs"]
mod construction_wait;

use construction_wait::{ConstructionPhase, ConstructionStatus, ConstructionWait, construction_wait};
use std::time::Duration;

fn status(id: u32, phase: ConstructionPhase) -> Option<ConstructionStatus> {
    Some(ConstructionStatus { id, phase })
}

#[test]
fn waits_for_an_observed_scaffold_to_finish_before_training() {
    // The target scaffold is still building: never ready, even past timeout.
    assert_eq!(
        construction_wait(Some(1), status(1, ConstructionPhase::Building), Duration::from_secs(89), Duration::from_secs(90)),
        ConstructionWait::Pending
    );
    // No scaffold target yet: still pending inside the timeout.
    assert_eq!(
        construction_wait(None, None, Duration::from_secs(8), Duration::from_secs(90)),
        ConstructionWait::Pending
    );
    // Once the observed scaffold reports ready, the wait completes immediately.
    assert_eq!(
        construction_wait(Some(1), status(1, ConstructionPhase::Ready), Duration::from_secs(9), Duration::from_secs(90)),
        ConstructionWait::Ready(1)
    );
    assert_eq!(
        construction_wait(Some(1), status(1, ConstructionPhase::Ready), Duration::from_secs(91), Duration::from_secs(90)),
        ConstructionWait::Ready(1)
    );
}

#[test]
fn timeout_does_not_treat_an_unfinished_or_unobserved_build_as_ready() {
    for (target, st) in [
        (Some(1), status(1, ConstructionPhase::Building)),
        (Some(1), status(2, ConstructionPhase::Ready)),
        (Some(1), None),
        (None, None),
    ] {
        assert_eq!(
            construction_wait(target, st, Duration::from_secs(91), Duration::from_secs(90)),
            ConstructionWait::TimedOut
        );
    }
    // A lost scaffold never readies the wait either.
    assert_eq!(
        construction_wait(Some(1), status(1, ConstructionPhase::Lost), Duration::from_secs(91), Duration::from_secs(90)),
        ConstructionWait::TimedOut
    );
}
