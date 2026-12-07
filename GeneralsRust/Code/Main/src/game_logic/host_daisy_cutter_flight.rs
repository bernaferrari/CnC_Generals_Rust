//! Host DaisyCutter / MOAB DeliverPayload residual (jet + bomb).
//!
//! C++:
//! - `SUPERWEAPON_DaisyCutter` Transport=`AmericaJetB52` Payload=`DaisyCutterBomb`
//!   DeliveryDistance **140**
//! - `SUPERWEAPON_MOAB` Transport=`AmericaJetB3` Payload=`MOAB`
//!   DeliveryDistance **160** PreOpenDistance **160**
//!
//! Residual playability slice:
//! - Spawn transport residual toward target
//! - Drop bomb near DeliveryDistance
//! - Bomb falls and detonates (Daisy 2000/r100 or MOAB 2000/r150)
//!
//! Fail-closed: not full jet pathfinder / preferred-height locomotor.

use serde::{Deserialize, Serialize};

use crate::game_logic::special_power_strikes::{
    CRUISE_MISSILE_DAMAGE, CRUISE_MISSILE_RADIUS, DAISY_CUTTER_IMPACT_DELAY_FRAMES,
    DAISY_CUTTER_PRIMARY_DAMAGE, DAISY_CUTTER_PRIMARY_RADIUS,
};

/// Retail Daisy DeliverPayload Transport residual.
pub const DAISY_TRANSPORT: &str = "AmericaJetB52";
/// Retail Daisy Payload residual.
pub const DAISY_BOMB_OBJECT: &str = "DaisyCutterBomb";
/// Retail Daisy DeliveryDistance residual.
pub const DAISY_DELIVERY_DISTANCE: f32 = 140.0;

/// Retail MOAB DeliverPayload Transport residual.
pub const MOAB_TRANSPORT: &str = "AmericaJetB3";
/// Retail MOAB Payload residual.
pub const MOAB_BOMB_OBJECT: &str = "MOAB";
/// Retail MOAB DeliveryDistance residual.
pub const MOAB_DELIVERY_DISTANCE: f32 = 160.0;

/// Retail Daisy PreOpenDistance residual (not set → 0).
pub const DAISY_PRE_OPEN_DISTANCE: f32 = 0.0;

/// Retail MOAB PreOpenDistance residual (inbound-only band expansion).
pub const MOAB_PRE_OPEN_DISTANCE: f32 = 160.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DaisyFlightPayloadTier {
    #[default]
    DaisyCutter,
    Moab,
}

impl DaisyFlightPayloadTier {
    /// C++ `findOCL` result: `SUPERWEAPON_MOAB` vs default Daisy.
    pub fn from_ocl_name(ocl_name: &str) -> Self {
        if ocl_name.to_ascii_lowercase().contains("moab") {
            Self::Moab
        } else {
            Self::DaisyCutter
        }
    }

    pub fn transport(self) -> &'static str {
        match self {
            DaisyFlightPayloadTier::DaisyCutter => DAISY_TRANSPORT,
            DaisyFlightPayloadTier::Moab => MOAB_TRANSPORT,
        }
    }

    pub fn bomb(self) -> &'static str {
        match self {
            DaisyFlightPayloadTier::DaisyCutter => DAISY_BOMB_OBJECT,
            DaisyFlightPayloadTier::Moab => MOAB_BOMB_OBJECT,
        }
    }

    pub fn delivery_distance(self) -> f32 {
        match self {
            DaisyFlightPayloadTier::DaisyCutter => DAISY_DELIVERY_DISTANCE,
            DaisyFlightPayloadTier::Moab => MOAB_DELIVERY_DISTANCE,
        }
    }

    /// C++ DeliverPayloadData::m_preOpenDistance residual: only expands the
    /// delivery band while inbound (DeliverPayloadAIUpdate.cpp:354-365).
    pub fn pre_open_distance(self) -> f32 {
        match self {
            DaisyFlightPayloadTier::DaisyCutter => DAISY_PRE_OPEN_DISTANCE,
            DaisyFlightPayloadTier::Moab => MOAB_PRE_OPEN_DISTANCE,
        }
    }

    pub fn primary_damage(self) -> f32 {
        match self {
            DaisyFlightPayloadTier::DaisyCutter => DAISY_CUTTER_PRIMARY_DAMAGE,
            DaisyFlightPayloadTier::Moab => CRUISE_MISSILE_DAMAGE,
        }
    }

    pub fn primary_radius(self) -> f32 {
        match self {
            DaisyFlightPayloadTier::DaisyCutter => DAISY_CUTTER_PRIMARY_RADIUS,
            DaisyFlightPayloadTier::Moab => CRUISE_MISSILE_RADIUS,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostDaisyCutterFlightRegistry {
    pub transports_spawned: u32,
    pub bombs_dropped: u32,
    pub detonations: u32,
    pub moab_transports_spawned: u32,
}

impl HostDaisyCutterFlightRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn record_transport(&mut self, tier: DaisyFlightPayloadTier) {
        self.transports_spawned = self.transports_spawned.saturating_add(1);
        if tier == DaisyFlightPayloadTier::Moab {
            self.moab_transports_spawned = self.moab_transports_spawned.saturating_add(1);
        }
    }

    pub fn record_drop(&mut self) {
        self.bombs_dropped = self.bombs_dropped.saturating_add(1);
    }

    pub fn record_detonation(&mut self) {
        self.detonations = self.detonations.saturating_add(1);
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_tier_maps_ocl_to_transport() {
        assert_eq!(DaisyFlightPayloadTier::Moab.transport(), "AmericaJetB3");
        assert_eq!(DaisyFlightPayloadTier::DaisyCutter.transport(), "AmericaJetB52");
        assert_eq!(
            DaisyFlightPayloadTier::from_ocl_name("SUPERWEAPON_MOAB"),
            DaisyFlightPayloadTier::Moab
        );
        assert_eq!(
            DaisyFlightPayloadTier::from_ocl_name("SUPERWEAPON_DaisyCutter"),
            DaisyFlightPayloadTier::DaisyCutter
        );
    }
}
