//! Host CarpetBomb OCL DeliverPayload residual (B52 + contained payload).
//!
//! C++: `SUPERWEAPON_CarpetBomb` DeliverPayload Transport=AmericaJetB52,
//! Payload=CarpetBomb ×15, DropDelay 300ms, DropVariance X:30 Y:40 Z:0,
//! DropOffset X:0 Y:0 Z:-2, DoorDelay 500ms, DeliveryDistance 400.
//!
//! C++ lifecycle (DeliverPayloadAIUpdate.cpp / ObjectCreationList.cpp):
//! - The OCL pre-creates every payload object with the transport owner, sets
//!   the transport as producer, and contains it on the transport. Ownership is
//!   fixed at launch; it is never re-read at drop time.
//! - DeliveringState opens the door (DoorDelay 500ms → 15 frames @ 30 FPS),
//!   then releases one contained item every DropDelay, at the item/transport
//!   current position plus one logic-RNG draw per nonzero DropVariance axis
//!   in x/y/z order (Z is 0 in retail data, so no vertical draw), plus the
//!   authored DropOffset.
//! - Each released payload is a real object whose own PhysicsBehavior,
//!   HeightDieUpdate (TargetHeight 1) and FireWeaponWhenDeadBehavior
//!   (DeathWeapon=CarpetBombWeapon / ChinaCarpetBombWeapon) handle the fall,
//!   the kill and the authored warhead. There is no manual radius damage.
//!
//! Fail-closed: not full AmericaJetB52 pathfinder / preferred-height locomotor,
//! and C++ STATE_FAILURE re-approach is residual (a straight-flight transport
//! that leaves the band stops releasing; remaining payload stays contained).

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::game_logic::special_power_strikes::CarpetBombFactionTier;

/// Retail DeliverPayloadAIUpdate DoorDelay 500ms → 15 frames @ 30 FPS
/// (parseDurationUnsignedInt: ms × 30 / 1000).
pub const CARPET_BOMB_DOOR_DELAY_FRAMES: u32 = 15;

/// C++ DeliveringState machine phase for one carpet-bomb transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CarpetBombDeliveryPhase {
    /// Flying toward the target; waiting to enter the DeliveryDistance band.
    Approach,
    /// Door open / dropping one contained payload per DropDelay.
    Delivering { frames_left: u32 },
    /// Payload exhausted (or delivery aborted); transport heads off map.
    Done,
}

/// Per-transport continuation of the authored DeliverPayload order.
///
/// The payload objects are pre-created at launch and contained on the
/// transport (`contained_by`); `payload_ids` retains them in release order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CarpetBombTransportDelivery {
    pub transport_id: u32,
    pub source_id: u32,
    /// Launch faction only; ownership of the pre-created payloads is fixed on
    /// the objects themselves at launch and never re-read here.
    pub faction: crate::game_logic::Team,
    pub target: Vec3,
    pub tier: CarpetBombFactionTier,
    pub payload_ids: Vec<u32>,
    pub next_payload: u32,
    pub phase: CarpetBombDeliveryPhase,
}

impl CarpetBombTransportDelivery {
    pub fn new(
        transport_id: u32,
        source_id: u32,
        faction: crate::game_logic::Team,
        target: Vec3,
        tier: CarpetBombFactionTier,
        payload_ids: Vec<u32>,
    ) -> Self {
        Self {
            transport_id,
            source_id,
            faction,
            target,
            tier,
            payload_ids,
            next_payload: 0,
            phase: CarpetBombDeliveryPhase::Approach,
        }
    }

    pub fn is_done(&self) -> bool {
        matches!(self.phase, CarpetBombDeliveryPhase::Done)
    }

    pub fn payloads_remaining(&self) -> usize {
        self.payload_ids
            .len()
            .saturating_sub(self.next_payload as usize)
    }

    /// C++ `isCloseEnoughToTarget` residual: 2D distance strictly inside the
    /// authored DeliveryDistance band (no PreOpenDistance on carpet-bomb OCLs,
    /// DeliverPayloadAIUpdate.cpp:365 `allowedDistanceSqr > currentDistanceSqr`).
    pub fn in_delivery_band(&self, position: Vec3) -> bool {
        let dx = self.target.x - position.x;
        let dz = self.target.z - position.z;
        let dist_sq = dx * dx + dz * dz;
        let band = self.tier.delivery_distance();
        dist_sq < band * band
    }

    /// C++ DeliveringState::update residual (DeliverPayloadAIUpdate.cpp:667-768).
    ///
    /// `in_band` is evaluated by the caller at the transport's current
    /// position. Returns the payload object to release this frame, if any.
    /// On entering the band the first release is delayed by DoorDelay; each
    /// later release is spaced by the tier DropDelay. Delay counts down before
    /// `isCloseEnoughToTarget` is re-checked, matching C++ lines 669-688.
    /// Leaving the band at a release opportunity is C++ STATE_FAILURE: residual
    /// stops the release schedule (the straight flight does not re-approach)
    /// and remaining payload stays contained.
    pub fn advance(&mut self, in_band: bool) -> Option<u32> {
        match self.phase {
            CarpetBombDeliveryPhase::Approach => {
                if in_band {
                    self.phase = CarpetBombDeliveryPhase::Delivering {
                        frames_left: CARPET_BOMB_DOOR_DELAY_FRAMES,
                    };
                }
                None
            }
            CarpetBombDeliveryPhase::Delivering { frames_left } => {
                if frames_left > 0 {
                    self.phase = CarpetBombDeliveryPhase::Delivering {
                        frames_left: frames_left - 1,
                    };
                    return None;
                }
                if !in_band {
                    // C++ STATE_FAILURE → re-approach residual: fail closed.
                    self.phase = CarpetBombDeliveryPhase::Done;
                    return None;
                }
                let index = self.next_payload as usize;
                if index >= self.payload_ids.len() {
                    self.phase = CarpetBombDeliveryPhase::Done;
                    return None;
                }
                self.next_payload = self.next_payload.saturating_add(1);
                self.phase = CarpetBombDeliveryPhase::Delivering {
                    frames_left: self.tier.drop_delay_frames(),
                };
                if self.next_payload as usize >= self.payload_ids.len() {
                    // Last item released; the state machine completes after
                    // this release (C++ STATE_SUCCESS on the next update).
                    self.phase = CarpetBombDeliveryPhase::Done;
                }
                Some(self.payload_ids[index])
            }
            CarpetBombDeliveryPhase::Done => None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostCarpetBombFlightRegistry {
    pub transports_spawned: u32,
    pub bombs_scheduled: u32,
    pub bombs_dropped: u32,
    pub impacts: u32,
    pub deliveries: Vec<CarpetBombTransportDelivery>,
    /// Released payload object ids whose death already recorded an impact
    /// (HeightDie kill completion residual).
    #[serde(default)]
    pub impact_counted: Vec<u32>,
}

impl HostCarpetBombFlightRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn register_delivery(&mut self, delivery: CarpetBombTransportDelivery) {
        self.bombs_scheduled = self
            .bombs_scheduled
            .saturating_add(delivery.payload_ids.len() as u32);
        self.deliveries.push(delivery);
    }
    pub fn record_transport(&mut self) {
        self.transports_spawned = self.transports_spawned.saturating_add(1);
    }
    pub fn record_drop(&mut self) {
        self.bombs_dropped = self.bombs_dropped.saturating_add(1);
    }
    pub fn record_impact(&mut self) {
        self.impacts = self.impacts.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delivery(count: u32) -> CarpetBombTransportDelivery {
        CarpetBombTransportDelivery::new(
            42,
            1,
            crate::game_logic::Team::USA,
            Vec3::new(100.0, 0.0, 0.0),
            CarpetBombFactionTier::America,
            (0..count).map(|i| 100 + i).collect(),
        )
    }

    #[test]
    fn door_delay_then_drop_delay_stagger_releases_in_order() {
        let mut d = delivery(15);
        assert_eq!(d.payloads_remaining(), 15);
        // Approach: outside the band nothing happens.
        assert_eq!(d.advance(false), None);
        assert!(matches!(d.phase, CarpetBombDeliveryPhase::Approach));
        // Entering the band starts the door countdown; no release that frame.
        assert_eq!(d.advance(true), None);
        assert!(matches!(
            d.phase,
            CarpetBombDeliveryPhase::Delivering {
                frames_left: CARPET_BOMB_DOOR_DELAY_FRAMES
            }
        ));
        // DoorDelay 15 frames count down before the first release.
        for expected_left in (0..CARPET_BOMB_DOOR_DELAY_FRAMES).rev() {
            assert_eq!(d.advance(true), None);
            assert!(matches!(
                d.phase,
                CarpetBombDeliveryPhase::Delivering { frames_left } if frames_left == expected_left
            ));
        }
        // First release, then one per DropDelay (9 frames America).
        assert_eq!(d.advance(true), Some(100));
        for released in 1..15u32 {
            for _ in 0..9 {
                assert_eq!(d.advance(true), None);
            }
            if released < 15 {
                assert_eq!(d.advance(true), Some(100 + released));
            }
        }
        assert!(d.is_done());
    }

    #[test]
    fn leaving_the_band_aborts_remaining_drops() {
        let mut d = delivery(15);
        assert_eq!(d.advance(true), None);
        for _ in 0..CARPET_BOMB_DOOR_DELAY_FRAMES {
            d.advance(true);
        }
        assert_eq!(d.advance(true), Some(100));
        // C++ DeliveringState::update decrements DropDelay before checking
        // isCloseEnoughToTarget on the next release opportunity.
        for _ in 0..CarpetBombFactionTier::America.drop_delay_frames() {
            assert_eq!(d.advance(false), None);
            assert!(!d.is_done());
        }
        assert_eq!(d.advance(false), None);
        assert!(d.is_done());
        assert_eq!(d.payloads_remaining(), 14);
    }
}
