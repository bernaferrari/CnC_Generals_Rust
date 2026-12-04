//! OpenContain exit-door timing shared by the simulation drivers.

use serde::{Deserialize, Serialize};

/// C++ OpenContainModuleData defaults DoorOpenTime to one logic frame.
pub const DEFAULT_DOOR_OPEN_TIME: u32 = 1;

/// INI::parseDurationUnsignedInt scans the unsigned millisecond prefix,
/// then rounds up to 30 Hz logic frames.
pub fn parse_door_open_time(value: &str) -> Option<u32> {
    let value = value.trim_start();
    let digits = value.bytes().take_while(u8::is_ascii_digit).count();
    let milliseconds = value.get(..digits)?.parse::<u64>().ok()?;
    let frames = milliseconds.checked_mul(30)?.div_ceil(1_000);
    u32::try_from(frames).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoorMotion {
    Opening,
    Closing,
}

/// C++ OpenContain::m_doorCloseCountdown, updated only when the container wakes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OpenContainDoor(u32);

impl OpenContainDoor {
    pub const fn from_countdown(countdown: u32) -> Self {
        Self(countdown)
    }

    pub const fn remaining(&self) -> u32 {
        self.0
    }

    pub fn open(&mut self, duration: u32) -> Option<DoorMotion> {
        self.0 = duration;
        (duration != 0).then_some(DoorMotion::Opening)
    }

    pub fn tick(&mut self) -> Option<DoorMotion> {
        if self.0 == 0 {
            return None;
        }
        self.0 -= 1;
        (self.0 == 0).then_some(DoorMotion::Closing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_open_time_uses_cpp_millisecond_prefix() {
        for (token, expected) in [("0", 0), ("1s", 1), ("33ms", 1), ("34", 2), ("100", 3)] {
            assert_eq!(parse_door_open_time(token), Some(expected));
        }
        assert_eq!(parse_door_open_time("invalid"), None);
    }

    #[test]
    fn door_opens_only_for_a_duration_and_closes_once() {
        let mut door = OpenContainDoor::default();
        assert_eq!(door.tick(), None);
        assert_eq!(door.open(2), Some(DoorMotion::Opening));
        assert_eq!(door.remaining(), 2);
        assert_eq!(door.tick(), None);
        assert_eq!(door.remaining(), 1);
        assert_eq!(door.tick(), Some(DoorMotion::Closing));
        assert_eq!(door.remaining(), 0);
        assert_eq!(door.tick(), None);
        assert_eq!(door.open(0), None);
        assert_eq!(door.tick(), None);
        door.open(2);
        assert_eq!(door.open(0), None);
        assert_eq!(door.remaining(), 0);
    }
}
