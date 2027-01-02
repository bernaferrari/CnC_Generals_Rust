//! Audio system utilities

use serde::{Deserialize, Serialize};

/// Audio handle type
pub(crate) type AudioHandle = u32;

/// Time of day enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum TimeOfDay {
    Morning,
    Day,
    Evening,
    Night,
}
