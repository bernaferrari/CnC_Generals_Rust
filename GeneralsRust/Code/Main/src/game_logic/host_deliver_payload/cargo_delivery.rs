//! Transport payload rules, drop variance scatter, and VisiblePayload bomb-rack bookkeeping.

use super::*;
use serde::{Deserialize, Serialize};

/// The contained payload determines the transport's delivery rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum CargoPayload {
    CarpetBombs,
    Anthrax(super::super::host_anthrax_bomb_flight::AnthraxBombPayloadTier),
    DaisyCutter(super::super::host_daisy_cutter_flight::DaisyFlightPayloadTier),
    ClusterMines,
    EmpPulse { player_id: u32, caster_id: u32 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CargoDelivery {
    pub flight: generals_sim::delivery_flight::DeliveryFlight,
    pub payload: CargoPayload,
}

impl CargoDelivery {
    pub fn start(
        launch: Vec3,
        target: Vec3,
        map_min: Vec3,
        map_max: Vec3,
        payload: CargoPayload,
    ) -> Self {
        Self {
            flight: generals_sim::delivery_flight::DeliveryFlight::start(
                launch, target, map_min, map_max,
            ),
            payload,
        }
    }

    pub fn advance(&mut self, position: Vec3) -> generals_sim::delivery_flight::DeliveryFlightStep {
        use generals_sim::delivery_flight::{
            CLUSTER_MINES_DELIVERY_DISTANCE, CLUSTER_MINES_PRE_OPEN_DISTANCE,
            DeliveryFlightProfile, DeliveryTrigger,
        };

        let (altitude_floor, speed, trigger) = match self.payload {
            CargoPayload::CarpetBombs => (120.0, 18.0, DeliveryTrigger::Scheduled),
            CargoPayload::Anthrax(_) => (
                150.0,
                18.0,
                DeliveryTrigger::Within(super::super::host_anthrax_bomb_flight::ANTHRAX_DELIVERY_DISTANCE),
            ),
            CargoPayload::DaisyCutter(tier) => (
                150.0,
                20.0,
                // C++ DeliverPayloadAIUpdate.cpp:354-365: full DeliveryDistance,
                // expanded by PreOpenDistance only while inbound (MOAB 160/160).
                DeliveryTrigger::Inbound {
                    distance: tier.delivery_distance(),
                    pre_open_distance: tier.pre_open_distance(),
                },
            ),
            CargoPayload::ClusterMines => (
                150.0,
                18.0,
                DeliveryTrigger::Inbound {
                    distance: CLUSTER_MINES_DELIVERY_DISTANCE,
                    pre_open_distance: CLUSTER_MINES_PRE_OPEN_DISTANCE,
                },
            ),
            CargoPayload::EmpPulse { .. } => (
                150.0,
                18.0,
                // C++: full EMP DeliveryDistance (150), no 0.5 factor;
                // retail EMP Pulse sets no PreOpenDistance (0).
                DeliveryTrigger::Inbound {
                    distance: crate::game_logic::host_emp_pulse::EMP_PULSE_DELIVERY_DISTANCE,
                    pre_open_distance:
                        crate::game_logic::host_emp_pulse_flight::EMP_PULSE_PRE_OPEN_DISTANCE,
                },
            ),
        };
        self.flight.advance(
            position,
            DeliveryFlightProfile {
                altitude_floor,
                speed,
                trigger,
            },
        )
    }
}

impl crate::game_logic::Object {
    pub(crate) fn cargo_payload(&self) -> Option<CargoPayload> {
        self.cargo_delivery
            .as_ref()
            .map(|delivery| delivery.payload)
    }
}

/// C++ DeliverPayload drop-position DropVariance residual.
///
/// For each axis with variance **> 0**, adds `sample * variance` where
/// `sample` is clamped to **[-1, 1]** (stand-in for
/// `GameLogicRandomValueReal(-var, +var)`). Zero variance axes are unchanged
/// (Supply Drop Zone OCL residual honesty).
pub fn apply_drop_variance_residual(
    pos: Vec3,
    variance: (f32, f32, f32),
    sample_x: f32,
    sample_y: f32,
    sample_z: f32,
) -> Vec3 {
    let sx = sample_x.clamp(-1.0, 1.0);
    let sy = sample_y.clamp(-1.0, 1.0);
    let sz = sample_z.clamp(-1.0, 1.0);
    let mut out = pos;
    if variance.0 > 0.0 {
        out.x += sx * variance.0;
    }
    if variance.1 > 0.0 {
        out.y += sy * variance.1;
    }
    if variance.2 > 0.0 {
        out.z += sz * variance.2;
    }
    out
}

/// C++ `AsciiString::format("%s%02d", base, index1)` residual for VisiblePayload bones.
///
/// Index is **1-based** (first delivered item → `WeaponA01` / `Missile01`).
pub fn visible_payload_indexed_name(base: &str, index_1based: u32) -> String {
    format!("{base}{index_1based:02}")
}

/// One residual VisiblePayload drop event (hide subobject + spawn template honesty).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostVisiblePayloadDropEvent {
    /// 0-based delivered index before this drop (C++ getVisibleItemsDelivered).
    pub delivered_index: u32,
    /// 1-based rack slot (delivered_index + 1).
    pub slot_1based: u32,
    /// Residual drop bone name (`WeaponA01`…).
    pub drop_bone_name: String,
    /// Residual subobject name to hide (`Missile01`…).
    pub subobject_name: String,
    /// Residual payload template spawned at bone.
    pub payload_template: String,
    /// Residual weapon template attached to payload.
    pub weapon_template: String,
}

/// Host residual VisiblePayload bomb-rack bookkeeping (A10 / ArtilleryBarrage family).
///
/// Fail-closed vs full Drawable showSubObject / pristine bone extract / ThingFactory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostVisiblePayloadRack {
    pub drop_bone_base: String,
    pub subobject_base: String,
    pub num_bones: u32,
    pub items_per_interval: u32,
    pub payload_template: String,
    pub weapon_template: String,
    /// C++ `m_visibleItemsDelivered` residual.
    pub items_delivered: u32,
}

impl HostVisiblePayloadRack {
    /// Retail SUPERWEAPON_A10ThunderboltMissileStrike* VisiblePayload residual.
    pub fn a10_thunderbolt() -> Self {
        Self {
            drop_bone_base: A10_VISIBLE_DROP_BONE_BASE.to_string(),
            subobject_base: A10_VISIBLE_SUBOBJECT_BASE.to_string(),
            num_bones: A10_VISIBLE_NUM_BONES,
            items_per_interval: A10_VISIBLE_ITEMS_DROPPED_PER_INTERVAL,
            payload_template: A10_VISIBLE_PAYLOAD_TEMPLATE.to_string(),
            weapon_template: A10_VISIBLE_PAYLOAD_WEAPON.to_string(),
            items_delivered: 0,
        }
    }

    /// Whether residual rack still has undropped visible slots.
    pub fn can_drop_more(&self) -> bool {
        self.items_delivered < self.num_bones
    }

    /// Drop up to `items_per_interval` residual rack items (one delivery tick).
    ///
    /// Mirrors C++ DeliveringState VisiblePayload loop: hide subobject, spawn
    /// payload template honesty, advance delivered count.
    pub fn drop_interval(&mut self) -> Vec<HostVisiblePayloadDropEvent> {
        let mut events = Vec::new();
        let mut remaining = self.items_per_interval;
        while remaining > 0 && self.can_drop_more() {
            let slot = self.items_delivered + 1;
            events.push(HostVisiblePayloadDropEvent {
                delivered_index: self.items_delivered,
                slot_1based: slot,
                drop_bone_name: visible_payload_indexed_name(&self.drop_bone_base, slot),
                subobject_name: visible_payload_indexed_name(&self.subobject_base, slot),
                payload_template: self.payload_template.clone(),
                weapon_template: self.weapon_template.clone(),
            });
            self.items_delivered = self.items_delivered.saturating_add(1);
            remaining = remaining.saturating_sub(1);
        }
        events
    }

}
