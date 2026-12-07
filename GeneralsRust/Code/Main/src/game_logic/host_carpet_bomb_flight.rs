//! Host CarpetBomb OCL DeliverPayload residual (B52 + line drops).
//!
//! C++: `SUPERWEAPON_CarpetBomb` DeliverPayload Transport=AmericaJetB52,
//! Payload=CarpetBomb ×15, DropDelay 300ms, DropVariance, DeliveryDistance 400.
//!
//! Residual playability slice:
//! - Spawn transport at edge residual toward target line
//! - Schedule bomb drop points along launch→target (C++ flight path) + DropDelay stagger
//! - Spawn CarpetBomb payload objects that HeightDie / explode
//! - Impact damage residual at each drop
//!
//! Pending drops retain their launch faction if the launcher dies or the bomber
//! changes faction. Exact player ownership is read from the still-alive
//! transport at drop time; the C++ pre-created contained payload residual
//! (owner fixed at launch, not at each drop) is not yet implemented.
//! Release timing and positions are still synthesized, and the residual
//! impact path is not a replacement for the authored HeightDie/death-weapon
//! lifecycle. In particular, authored death callbacks must be integrated
//! before removing the manual radius-damage path or claiming single firing.
//!
//! Fail-closed: not full AmericaJetB52 pathfinder / preferred-height locomotor.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::game_logic::special_power_strikes::{
    CARPET_BOMB_DAMAGE, CARPET_BOMB_DROP_VARIANCE_X, CARPET_BOMB_PAYLOAD_OBJECT,
    CARPET_BOMB_RADIUS, CARPET_BOMB_TRANSPORT, CarpetBombFactionTier,
    carpet_bomb_impact_frame_for_tier, carpet_bomb_points_for_tier,
    carpet_bomb_points_for_tier_along,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingCarpetBombDrop {
    pub drop_frame: u32,
    pub target: Vec3,
    pub source_id: u32,
    /// Launch faction only; this does not identify the controlling player or Team instance.
    pub faction: crate::game_logic::Team,
    pub bomb_index: u32,
    /// Transport that still carries this payload (C++ contain). 0 = unbound.
    #[serde(default)]
    pub transport_id: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostCarpetBombFlightRegistry {
    pub transports_spawned: u32,
    pub bombs_scheduled: u32,
    pub bombs_dropped: u32,
    pub impacts: u32,
    pub pending_drops: Vec<PendingCarpetBombDrop>,
}

impl HostCarpetBombFlightRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn schedule_drops(
        &mut self,
        activate_frame: u32,
        source_id: u32,
        faction: crate::game_logic::Team,
        target: Vec3,
        launch: Vec3,
        tier: CarpetBombFactionTier,
        transport_id: u32,
    ) {
        let points = carpet_bomb_points_for_tier_along(target, tier, launch);
        for (i, pt) in points.into_iter().enumerate() {
            let drop_frame = carpet_bomb_impact_frame_for_tier(activate_frame, i as u32, tier);
            // Drop slightly before strike residual impact (approach residual).
            let drop_frame = drop_frame.saturating_sub(tier.drop_delay_frames().min(3));
            self.pending_drops.push(PendingCarpetBombDrop {
                drop_frame,
                target: pt,
                source_id,
                faction,
                bomb_index: i as u32,
                transport_id,
            });
            self.bombs_scheduled = self.bombs_scheduled.saturating_add(1);
        }
    }
    /// C++ payload is contained on the transport. Dead bomber cancels remaining drops.
    pub fn take_due_drops(
        &mut self,
        frame: u32,
        alive_transports: &[u32],
    ) -> Vec<PendingCarpetBombDrop> {
        let mut due = Vec::new();
        let mut keep = Vec::new();
        for p in self.pending_drops.drain(..) {
            let transport_alive =
                p.transport_id != 0 && alive_transports.contains(&p.transport_id);
            if !transport_alive {
                continue;
            }
            if p.drop_frame <= frame {
                due.push(p);
            } else {
                keep.push(p);
            }
        }
        self.pending_drops = keep;
        due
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

    #[test]
    fn schedules_staggered_usa_payload() {
        let mut reg = HostCarpetBombFlightRegistry::new();
        reg.schedule_drops(
            0,
            1,
            crate::game_logic::Team::USA,
            Vec3::new(100.0, 0.0, 0.0),
            Vec3::ZERO,
            CarpetBombFactionTier::America,
            42,
        );
        assert_eq!(reg.bombs_scheduled, 15);
        assert!(reg.pending_drops[0].drop_frame < reg.pending_drops[14].drop_frame);

        let along_z = carpet_bomb_points_for_tier_along(
            Vec3::ZERO,
            CarpetBombFactionTier::America,
            Vec3::new(0.0, 0.0, -1.0),
        );
        assert!(along_z[0].z < along_z[14].z);
        assert!(along_z[0].x.abs() <= CARPET_BOMB_DROP_VARIANCE_X + 0.1);

        let killed = reg.take_due_drops(u32::MAX, &[]);
        assert!(killed.is_empty());
        assert!(reg.pending_drops.is_empty());
    }

    #[test]
    fn unbound_or_missing_transport_cannot_borrow_another_bombers_delivery() {
        let mut reg = HostCarpetBombFlightRegistry::new();
        for transport_id in [0, 42, 43] {
            reg.schedule_drops(
                0,
                1,
                crate::game_logic::Team::USA,
                Vec3::new(100.0, 0.0, 0.0),
                Vec3::ZERO,
                CarpetBombFactionTier::America,
                transport_id,
            );
        }
        let due = reg.take_due_drops(u32::MAX, &[0, 43]);
        assert_eq!(due.len(), 15);
        assert!(due.iter().all(|drop| drop.transport_id == 43));
        assert!(reg.pending_drops.is_empty());
    }}
