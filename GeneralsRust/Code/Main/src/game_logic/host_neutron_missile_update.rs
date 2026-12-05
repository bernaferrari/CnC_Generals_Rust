//! Host diagnostics for authored neutron and cruise missile flights.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostNeutronMissileUpdateRegistry {
    pub launched: u32,
    pub intermediate_reached: u32,
    pub grounded: u32,
}

impl HostNeutronMissileUpdateRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn record_launch(&mut self) {
        self.launched = self.launched.saturating_add(1);
    }
    pub fn record_intermediate(&mut self) {
        self.intermediate_reached = self.intermediate_reached.saturating_add(1);
    }
    pub fn record_ground(&mut self) {
        self.grounded = self.grounded.saturating_add(1);
    }
}
