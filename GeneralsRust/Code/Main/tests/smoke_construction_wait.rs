//! The smoke worker must observe the requested scaffold completing.
#[path = "../src/executable_smoke/construction_wait.rs"]
mod construction_wait;
use construction_wait::{
    ConstructionPhase::{Building, Lost, Ready},
    ConstructionStatus, ConstructionWait, construction_timeout, construction_wait,
};
use std::time::Duration;

#[test]
fn published_status_preserves_the_scaffold_identity_and_phase() {
    for phase in [Building, Ready, Lost] {
        let status = ConstructionStatus { id: 27, phase };
        assert_eq!(ConstructionStatus::decode(&status.encode()), Some(status));
    }
    for invalid in ["", "not_an_id:ready", "1:other", "1:ready:lost"] {
        assert_eq!(ConstructionStatus::decode(invalid), None);
    }
}

#[test]
fn diagnostic_timeout_is_bounded() {
    for invalid in [None, Some("invalid"), Some("0"), Some("8"), Some("901")] {
        assert_eq!(construction_timeout(invalid), Duration::from_secs(90));
    }
    for seconds in [9, 240, 900] {
        assert_eq!(
            construction_timeout(Some(&seconds.to_string())),
            Duration::from_secs(seconds)
        );
    }
}

#[test]
fn only_the_target_scaffold_can_finish_the_wait_even_after_timeout() {
    let status = |id, phase| Some(ConstructionStatus { id, phase });
    for timeout in [construction_timeout(None), construction_timeout(Some("240"))] {
        let before = timeout - Duration::from_secs(1);
        let after = timeout + Duration::from_secs(1);
        for (target, observed) in [
            (None, None),
            (Some(1), None),
            (Some(1), status(1, Building)),
            (Some(1), status(2, Ready)),
            (Some(1), status(1, Lost)),
        ] {
            assert_eq!(
                construction_wait(target, observed, before, timeout),
                ConstructionWait::Pending
            );
            assert_eq!(
                construction_wait(target, observed, after, timeout),
                ConstructionWait::TimedOut
            );
        }
        for elapsed in [Duration::ZERO, before, after] {
            assert_eq!(
                construction_wait(Some(1), status(1, Ready), elapsed, timeout),
                ConstructionWait::Ready(1)
            );
        }
    }
}
