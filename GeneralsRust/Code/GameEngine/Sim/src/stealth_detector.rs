//! Live StealthDetectorUpdate state and wake rules.

use game_engine::common::random_value::SessionRandom;
use game_engine::common::system::kind_of::KindOfMask;
use serde::{Deserialize, Serialize};

mod authored;
pub use authored::StealthDetectorUpdateModuleData;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct DetectorState {
    pub enabled: bool,
    /// A nonpositive override uses the Object's vision range.
    pub range: f32,
    /// Zero denotes a continuous scanner.
    pub rate_frames: u32,
    pub required_kinds: u128,
    pub forbidden_kinds: u128,
    /// A zero deadline makes the next scan immediately eligible.
    pub next_scan_frame: u32,
}

impl DetectorState {
    /// C++ StealthDetectorUpdate construction applies the authored settings.
    /// The host supplies the deadline before staggering the first scan.
    pub fn from_authored(settings: &StealthDetectorUpdateModuleData, next_scan_frame: u32) -> Self {
        Self {
            enabled: !settings.initially_disabled,
            range: settings.detection_range.max(0.0),
            rate_frames: settings.update_rate,
            required_kinds: settings.extra_detect_kindof,
            forbidden_kinds: settings.extra_detect_kindof_not,
            next_scan_frame,
        }
    }

    pub fn configure(&mut self, enabled: bool, range: f32, rate_frames: u32) {
        let range = range.max(0.0);
        if self.enabled != enabled
            || (self.range - range).abs() > 1e-5
            || self.rate_frames != rate_frames
        {
            self.enabled = enabled;
            self.range = range;
            self.rate_frames = rate_frames;
        }
    }

    pub fn stagger_first_scan(&mut self, frame: u32, random: &SessionRandom) {
        if self.enabled {
            self.next_scan_frame =
                first_scan_frame(frame, self.rate_frames, |lo, hi| random.next_int(lo, hi));
        }
    }

    pub fn scan_due(&self, frame: u32) -> bool {
        self.rate_frames == 0 || frame >= self.next_scan_frame
    }

    /// Returns whether the detector slept for its configured interval.
    pub fn complete_scan(&mut self, frame: u32) -> bool {
        if self.rate_frames == 0 {
            return false;
        }
        self.next_scan_frame = frame.saturating_add(self.rate_frames);
        true
    }
}

/// C++ StealthDetectorUpdate construction consumes an inclusive
/// GameLogicRandomValue(1, updateRate) draw for an enabled detector.
pub fn first_scan_frame(frame: u32, rate_frames: u32, draw: impl FnOnce(i32, i32) -> i32) -> u32 {
    let delay = (draw(1, rate_frames.max(1) as i32) as u32).max(1);
    frame.saturating_add(delay)
}

/// C++ markAsDetected(updateRate + 1). A continuous scanner uses a 30-frame
/// reveal hold in the native runtime.
pub fn detection_hold_frames(rate_frames: u32) -> u32 {
    if rate_frames == 0 {
        30
    } else {
        rate_frames.saturating_add(1)
    }
}

pub fn effective_detection_range(range: f32, vision_range: f32) -> f32 {
    if range > 0.0 { range } else { vision_range }
}

/// C++ PartitionFilterAcceptByKindOf delegates to Thing::isKindOfMulti.
pub fn detector_accepts_kindof(target: u128, required: u128, forbidden: u128) -> bool {
    KindOfMask::from_bits_truncate(target).test_multi(
        KindOfMask::from_bits_truncate(required),
        KindOfMask::from_bits_truncate(forbidden),
    )
}

/// StealthUpdate and StealthDetectorUpdate remain eligible when HELD is set.
pub fn stealth_update_allowed(any_disabled: bool, held: bool) -> bool {
    !any_disabled || held
}

/// C++ StealthDetectorUpdate uses the container's garrisonability to select
/// the corresponding authored permission.
pub fn detector_can_scan_while_contained(
    is_contained: bool,
    container_is_garrisonable: bool,
    can_detect_while_garrisoned: bool,
    can_detect_while_transported: bool,
) -> bool {
    !is_contained
        || if container_is_garrisonable {
            can_detect_while_garrisoned
        } else {
            can_detect_while_transported
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detector_scan_deadline_and_reveal_hold_follow_the_configured_rate() {
        let mut detector = DetectorState {
            rate_frames: 15,
            ..Default::default()
        };
        assert!(detector.scan_due(0));
        assert!(detector.complete_scan(10));
        assert_eq!(detector.next_scan_frame, 25);
        assert!(!detector.scan_due(24));
        assert!(detector.scan_due(25));
        assert!(detector.scan_due(26));
        assert_eq!(detection_hold_frames(15), 16);

        detector.rate_frames = 0;
        assert!(detector.scan_due(0));
        assert!(!detector.complete_scan(10));
        assert_eq!(detector.next_scan_frame, 25);
        assert_eq!(detection_hold_frames(0), 30);
    }

    #[test]
    fn canonical_detector_requires_all_kindof_bits_and_rejects_any_forbidden_bit() {
        let required = KindOfMask::INFANTRY | KindOfMask::VEHICLE;
        let forbidden = KindOfMask::AIRCRAFT;
        assert!(detector_accepts_kindof(0, 0, 0));
        assert!(!detector_accepts_kindof(
            KindOfMask::INFANTRY.bits(),
            required.bits(),
            forbidden.bits()
        ));
        assert!(detector_accepts_kindof(
            required.bits(),
            required.bits(),
            forbidden.bits()
        ));
        assert!(!detector_accepts_kindof(
            (required | forbidden).bits(),
            required.bits(),
            forbidden.bits()
        ));
    }
}
