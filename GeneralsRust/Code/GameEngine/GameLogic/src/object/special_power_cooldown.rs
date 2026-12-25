// FILE: special_power_cooldown.rs
// Port of Special Power cooldown management
// Author: Rust Port
// Desc: Per-power and shared cooldown group management

use crate::object::special_power_module::FrameCount;
use crate::object::special_power_types::SpecialPowerType;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

