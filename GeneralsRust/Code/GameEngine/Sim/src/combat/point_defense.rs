//! Object-owned PointDefenseLaserUpdate continuation.

use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};

/// Target and frame countdowns for one authored point-defense module.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointDefenseState {
    pub target: Option<ObjectId>,
    pub in_range: bool,
    pub next_scan: u32,
    pub next_shot: u32,
}
