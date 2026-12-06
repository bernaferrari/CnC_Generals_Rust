//! LifetimeUpdate continuation for admitted laser beam objects.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaserBeamKind {
    Weapon,
    MissileDefender,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaserBeamLifetime {
    pub kind: LaserBeamKind,
    pub expires_at: u32,
}
