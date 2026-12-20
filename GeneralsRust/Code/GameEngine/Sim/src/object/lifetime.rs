//! Logic-frame lifetime scheduling and expiration state.

use crate::time::LOGIC_FRAMES_PER_SECOND;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use serde::{Deserialize, Serialize};

fn first_duration_frames(tokens: &[&str]) -> Result<u32, INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(token)
}

/// Authored module data for DeletionUpdate (`MinLifetime`, `MaxLifetime`).
#[derive(Clone, Debug, Default)]
pub struct DeletionUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub min_lifetime: u32,
    pub max_lifetime: u32,
}

impl ModuleData for DeletionUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl DeletionUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, DELETION_UPDATE_FIELDS)
    }
}

const DELETION_UPDATE_FIELDS: &[FieldParse<DeletionUpdateModuleData>] = &[
    FieldParse {
        token: "MinLifetime",
        parse: |_ini, data, tokens| {
            data.min_lifetime = first_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "MaxLifetime",
        parse: |_ini, data, tokens| {
            data.max_lifetime = first_duration_frames(tokens)?;
            Ok(())
        },
    },
];

/// Authored module data for LifetimeUpdate (`MinLifetime`, `MaxLifetime`).
#[derive(Clone, Debug, Default)]
pub struct LifetimeUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub min_frames: u32,
    pub max_frames: u32,
}

impl ModuleData for LifetimeUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl LifetimeUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, LIFETIME_UPDATE_FIELDS)
    }
}

pub const LIFETIME_UPDATE_FIELDS: &[FieldParse<LifetimeUpdateModuleData>] = &[
    FieldParse {
        token: "MinLifetime",
        parse: |_ini, data, tokens| {
            data.min_frames = first_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "MaxLifetime",
        parse: |_ini, data, tokens| {
            data.max_frames = first_duration_frames(tokens)?;
            Ok(())
        },
    },
];

/// Absolute logic frame recorded by LifetimeUpdate and DeletionUpdate.
/// The driving scheduler owns wake registration and effect dispatch.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LifecycleDeadline(u32);

impl LifecycleDeadline {
    pub fn from_frame(frame: u32) -> Self {
        Self(frame)
    }

    pub fn after(frame: u32, delay: u32) -> Self {
        Self(frame.wrapping_add(delay.max(1)))
    }

    pub fn frame(self) -> u32 {
        self.0
    }

    pub fn is_due(self, frame: u32) -> bool {
        frame >= self.0
    }
}

/// Validated authored LifetimeUpdate or DeletionUpdate bounds in logic frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LifetimeFrameRange {
    pub minimum: u32,
    pub maximum: u32,
}

impl LifetimeFrameRange {
    /// LifetimeUpdate.cpp:59–64 samples an inclusive range, clamps delay to
    /// at least one frame, and adds it to the unsigned logic frame.
    pub fn deadline(self, frame: u32, random_word: u32) -> LifecycleDeadline {
        let width = u64::from(self.maximum) - u64::from(self.minimum) + 1;
        let delay = u64::from(self.minimum) + u64::from(random_word) % width;
        LifecycleDeadline::after(frame, delay as u32)
    }
}

/// Lifetime for content without an authored update module. The durable fields
/// match the previous snapshot representation.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LifetimeTimer {
    pub expire_at_frame: u32,
    pub active: bool,
}

impl LifetimeTimer {
    pub fn from_delay_frames(frame: u32, delay: u32) -> Self {
        Self {
            expire_at_frame: frame.saturating_add(delay.max(1)),
            active: true,
        }
    }

    /// The unbound template fallback rounds millisecond ranges and receives
    /// its sampler explicitly. An owning hulk override replaces both bounds.
    pub fn from_msec_range(
        frame: u32,
        (min_msec, max_msec): (u32, u32),
        hulk_override_frames: Option<u32>,
        sample: impl FnOnce(i32, i32) -> i32,
    ) -> Self {
        let (min_msec, max_msec) = match hulk_override_frames {
            Some(frames) => {
                let msec = (frames as f32 * 1000.0 / LOGIC_FRAMES_PER_SECOND).round() as u32;
                (msec, msec)
            }
            None => (min_msec.min(max_msec), min_msec.max(max_msec)),
        };
        let frames = |msec| (msec as f32 * LOGIC_FRAMES_PER_SECOND / 1000.0).round() as u32;
        let min = frames(min_msec).max(1);
        let max = frames(max_msec).max(min);
        let delay = sample(min as i32, max as i32).max(1) as u32;
        Self::from_delay_frames(frame, delay)
    }

    pub fn take_expiration(&mut self, frame: u32) -> bool {
        if !self.active || self.expire_at_frame == 0 || frame < self.expire_at_frame {
            return false;
        }
        self.active = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_range_is_inclusive_and_deadline_wraps() {
        let range = LifetimeFrameRange {
            minimum: 3,
            maximum: 7,
        };
        assert_eq!(range.deadline(100, 0).frame(), 103);
        assert_eq!(range.deadline(100, 4).frame(), 107);
        assert_eq!(range.deadline(u32::MAX - 1, 4).frame(), 5);
        assert_eq!(
            LifetimeFrameRange::default()
                .deadline(100, u32::MAX)
                .frame(),
            101
        );
    }

    #[test]
    fn fallback_hulk_override_sets_both_bounds_and_expires_once() {
        let range = (10_000, 20_000);
        let mut timer = LifetimeTimer::from_msec_range(7, range, Some(30), |min, max| {
            assert_eq!((min, max), (30, 30));
            min
        });
        assert!(!timer.take_expiration(36));
        assert!(timer.take_expiration(37));
        assert!(!timer.take_expiration(37));
        let ordinary = LifetimeTimer::from_msec_range(7, (range.1, range.0), None, |min, max| {
            assert_eq!((min, max), (300, 600));
            max
        });
        assert_eq!(ordinary.expire_at_frame, 607);
    }
}
