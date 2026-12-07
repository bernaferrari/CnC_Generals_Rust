//! Host EMP Pulse DeliverPayload residual (China cargo plane + bomb).
//!
//! C++: `SUPERWEAPON_EMPPulse` DeliverPayload
//! Transport=`ChinaJetCargoPlane`, Payload=`EMPPulseBomb` ×1,
//! DeliveryDistance **150**, DropVariance X:20 Y:20 Z:0.
//! Bomb → EMPPulseEffectSpheroid EMPUpdate disable residual.
//!
//! Residual playability slice:
//! - Spawn ChinaJetCargoPlane transport residual toward target
//! - Drop EMPPulseBomb near DeliveryDistance
//! - Bomb falls; on ground impact triggers host EMP disable field
//!
//! Fail-closed: not full pathfinder / spheroid GPU scale-tint residual.


/// Retail SUPERWEAPON_EMPPulse does not set PreOpenDistance → 0 residual
/// (C++ DeliverPayloadData::m_preOpenDistance; inbound-only band expansion).
pub const EMP_PULSE_PRE_OPEN_DISTANCE: f32 = 0.0;
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostEmpPulseFlightRegistry {
    pub transports_spawned: u32,
    pub bombs_dropped: u32,
    pub spheroids_spawned: u32,
    pub detonations: u32,
}

impl HostEmpPulseFlightRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn record_transport(&mut self) {
        self.transports_spawned = self.transports_spawned.saturating_add(1);
    }

    pub fn record_drop(&mut self) {
        self.bombs_dropped = self.bombs_dropped.saturating_add(1);
    }

    pub fn record_spheroid(&mut self) {
        self.spheroids_spawned = self.spheroids_spawned.saturating_add(1);
    }

    pub fn record_detonation(&mut self) {
        self.detonations = self.detonations.saturating_add(1);
    }
}
