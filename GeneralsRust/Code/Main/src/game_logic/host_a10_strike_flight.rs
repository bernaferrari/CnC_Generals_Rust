//! Host A10 Thunderbolt DeliverPayload residual (jet + missiles).
//!
//! C++: `SUPERWEAPON_A10ThunderboltMissileStrike1/2/3` DeliverPayload
//! Transport=`AmericaJetA10Thunderbolt`, Payload=`A10ThunderboltMissile`,
//! FormationSize 1/2/3, FormationSpacing 35, DropDelay 500ms,
//! VisibleItemsDroppedPerInterval 2, VisibleNumBones 6.
//!
//! Residual playability slice:
//! - Spawn jet transport residual toward target
//! - Schedule missile drops along formation line with DropDelay stagger
//! - Missiles dive and apply A10ThunderboltMissileWeapon residual
//!
//! Fail-closed: not full AmericaJetA10 pathfinder / preferred-height locomotor.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::game_logic::host_deliver_payload::is_close_enough_to_target_squared_residual;
use crate::game_logic::special_power_strikes::{
    A10_DELIVERY_DISTANCE, A10_DIVE_END_DISTANCE, A10_DIVE_START_DISTANCE,
    A10_FORMATIONION_SPACING, A10_MISSILE_PRIMARY_DAMAGE, A10_MISSILE_PRIMARY_RADIUS,
    A10_PAYLOAD_TEMPLATE, A10_PRE_OPEN_DISTANCE, A10_TRANSPORT, A10StrikeScienceTier,
};

/// C++ DeliverPayloadAIUpdate `DIVESTATE_PREDIVE`.
pub const A10_DIVE_PREDIVE: u8 = 0;
/// C++ DeliverPayloadAIUpdate `DIVESTATE_DIVING`.
pub const A10_DIVE_DIVING: u8 = 1;
/// C++ DeliverPayloadAIUpdate `DIVESTATE_POSTDIVE`.
pub const A10_DIVE_POSTDIVE: u8 = 2;
/// Host residual preferred-height cruise (precise-Z off).
pub const A10_CRUISE_HEIGHT: f32 = 140.0;
/// C++ `ThingTemplate::getPerUnitSound("StartDive")`.
pub const A10_START_DIVE_SOUND: &str = "StartDive";
/// C++ A10ThunderboltVulcan DelayBetweenShots 60ms → 2 frames @ 30 FPS.
pub const A10_VULCAN_DELAY_FRAMES: u32 = 2;

/// One tick of C++ DeliverPayloadAIUpdate dive + StrafingWeaponSlot (cpp:155-220).
#[derive(Debug, Clone, Copy)]
pub struct A10DiveTick {
    pub new_y: f32,
    pub start_dive: bool,
    pub should_strafe: bool,
    pub strafe_point: Vec3,
}

/// Live Y-up residual of leftover `DeliverPayloadAIUpdate::update_dive_logic`.
/// C++ `velocity.z` (up) is `vel.y` here. PREDIVE uses 2D start 500; DIVING
/// ends on 3D 300; vulcan fires while diving and `vel.y < 5`.
pub fn tick_a10_dive(
    dive_state: &mut u8,
    pos: Vec3,
    target: Vec3,
    vel: Vec3,
    speed: f32,
) -> A10DiveTick {
    let mut out = A10DiveTick {
        new_y: pos.y,
        start_dive: false,
        should_strafe: false,
        strafe_point: Vec3::new(target.x, 0.0, target.z),
    };
    if *dive_state == A10_DIVE_POSTDIVE {
        if pos.y < A10_CRUISE_HEIGHT {
            out.new_y = (pos.y + speed).min(A10_CRUISE_HEIGHT);
        } else {
            out.new_y = pos.y.max(A10_CRUISE_HEIGHT);
        }
        return out;
    }
    let dx = pos.x - target.x;
    let dz = pos.z - target.z;
    let dy = pos.y - target.y;
    let dist2_sq = dx * dx + dz * dz;
    if *dive_state == A10_DIVE_PREDIVE {
        out.new_y = pos.y.max(A10_CRUISE_HEIGHT);
        if dist2_sq <= A10_DIVE_START_DISTANCE * A10_DIVE_START_DISTANCE {
            *dive_state = A10_DIVE_DIVING;
            out.start_dive = true;
        }
        return out;
    }
    let dist3_sq = dist2_sq + dy * dy;
    if dist3_sq <= A10_DIVE_END_DISTANCE * A10_DIVE_END_DISTANCE {
        *dive_state = A10_DIVE_POSTDIVE;
    } else {
        let dist3 = dist3_sq.sqrt();
        if dist3 > 1e-4 {
            let step = speed.min(dist3);
            out.new_y = pos.y + (target.y - pos.y) / dist3 * step;
        }
    }
    if vel.y < 5.0 {
        let current = dist3_sq.sqrt();
        let denom = (A10_DIVE_START_DISTANCE - A10_DIVE_END_DISTANCE).max(0.001);
        let dive_ratio = (A10_DIVE_START_DISTANCE - current) / denom;
        let mut v = Vec3::new(vel.x, 0.0, vel.z);
        let len = v.length();
        if len > 1e-6 {
            v /= len;
        }
        v *= dive_ratio * 100.0;
        let backwards = v * 0.33;
        let mut strafe = target - backwards + v;
        strafe.y = 0.0;
        out.strafe_point = strafe;
        out.should_strafe = true;
    }
    out
}

/// Retail DropDelay residual (ms) for A10 payload sets.
pub const A10_DROP_DELAY_MS: u32 = 500;
/// DropDelay frames @ 30 FPS.
pub const A10_DROP_DELAY_FRAMES: u32 = 15;
/// Retail VisibleItemsDroppedPerInterval residual.
pub const A10_ITEMS_PER_DROP: u32 = 2;
/// Retail VisibleNumBones residual (max missiles per jet).
pub const A10_NUM_BONES: u32 = 6;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostA10StrikeFlightData {
    pub target: Vec3,
    pub launch: Vec3,
    #[serde(default)]
    pub exit: Vec3,
    pub tier: A10StrikeScienceTier,
    pub transport_alive: bool,
    #[serde(default)]
    pub passed_target: bool,
    #[serde(default)]
    pub last_vulcan_frame: u32,
    /// C++ DeliverPayloadAIUpdate `m_diveState`.
    #[serde(default)]
    pub dive_state: u8,
    /// C++ DeliverPayload visible bones still to drop (VisibleNumBones 6).
    #[serde(default)]
    pub missiles_remaining: u32,
    /// Next frame a visible-payload pair may drop (DropDelay 15).
    #[serde(default)]
    pub next_drop_frame: u32,
    /// Previous 2D dist² for inbound DeliverPayload::isCloseEnoughToTarget.
    #[serde(default = "host_a10_prev_dist_sq_default")]
    pub prev_dist_sq: f32,
    /// Map extent for C++ `isOffMap` / HeadOffMap HUGE_DIST (world_min/max).
    #[serde(default)]
    pub map_min: Vec3,
    #[serde(default)]
    pub map_max: Vec3,
    /// DeliverPayloadAIUpdate holds course and weapon target separately.
    pub move_to: Vec3,
    pub delivery_distance: f32,
    pub pre_open_distance: f32,
    pub delay_until: Option<u32>,
}

fn host_a10_prev_dist_sq_default() -> f32 {
    f32::MAX
}

impl HostA10StrikeFlightData {
    pub fn start(launch: Vec3, target: Vec3, tier: A10StrikeScienceTier) -> Self {
        Self::start_with_exit(launch, target, Vec3::ZERO, tier)
    }

    pub fn start_with_exit(
        launch: Vec3,
        target: Vec3,
        exit: Vec3,
        tier: A10StrikeScienceTier,
    ) -> Self {
        Self {
            target,
            launch,
            exit,
            tier,
            transport_alive: true,
            passed_target: false,
            last_vulcan_frame: 0,
            dive_state: A10_DIVE_PREDIVE,
            missiles_remaining: A10_NUM_BONES,
            next_drop_frame: 0,
            prev_dist_sq: f32::MAX,
            map_min: Vec3::ZERO,
            map_max: Vec3::ZERO,
            move_to: target,
            delivery_distance: A10_DELIVERY_DISTANCE,
            pre_open_distance: A10_PRE_OPEN_DISTANCE,
            delay_until: None,
        }
    }

    fn map_extent_ok(&self) -> bool {
        self.map_max.x > self.map_min.x && self.map_max.z > self.map_min.z
    }

    /// C++ HeadOffMapState: after the target, dest is HUGE_DIST ahead.
    /// Returns (new_pos, vel, off_map / CLEAN_UP).
    pub fn tick_transport(&mut self, pos: Vec3) -> (Vec3, Vec3, bool) {
        use crate::game_logic::host_deliver_payload::{
            head_off_map_exit_point_residual, is_off_map_residual,
        };
        let hx = self.move_to.x - self.launch.x;
        let hz = self.move_to.z - self.launch.z;
        if !self.passed_target {
            let dx = self.move_to.x - pos.x;
            let dz = self.move_to.z - pos.z;
            if dx * dx + dz * dz <= 25.0
                || (pos.x - self.move_to.x) * hx + (pos.z - self.move_to.z) * hz > 0.0
            {
                self.passed_target = true;
            }
        }
        let dest = if self.passed_target {
            if self.map_extent_ok() {
                head_off_map_exit_point_residual(
                    pos,
                    hx,
                    hz,
                    self.map_min.x,
                    self.map_min.z,
                    self.map_max.x,
                    self.map_max.z,
                )
            } else if self.exit.length_squared() > 1.0 {
                self.exit
            } else {
                self.move_to
            }
        } else {
            self.move_to
        };
        let dx = dest.x - pos.x;
        let dz = dest.z - pos.z;
        let dist = (dx * dx + dz * dz).sqrt();
        let speed = 22.0_f32;
        let mut new_pos = pos;
        new_pos.y = new_pos.y.max(140.0);
        let vel = if dist >= 1.0 {
            let step = speed.min(dist);
            new_pos.x += dx / dist * step;
            new_pos.z += dz / dist * step;
            new_pos - pos
        } else {
            Vec3::ZERO
        };
        let at_exit = self.passed_target
            && if self.map_extent_ok() {
                is_off_map_residual(
                    new_pos,
                    self.map_min.x,
                    self.map_min.z,
                    self.map_max.x,
                    self.map_max.z,
                )
            } else {
                self.exit.length_squared() > 1.0
                    && (new_pos.x - self.exit.x).abs() < 8.0
                    && (new_pos.z - self.exit.z).abs() < 8.0
            };
        (new_pos, vel, at_exit)
    }

    /// C++ `DeliverPayloadAIUpdate::isCloseEnoughToTarget` (DeliveryDistance 450,
    /// PreOpenDistance 0): inbound expands the allowed band to the sum.
    pub fn is_close_enough_to_target(&mut self, pos: Vec3) -> bool {
        let dx = pos.x - self.target.x;
        let dz = pos.z - self.target.z;
        let current = dx * dx + dz * dz;
        let previous = self.prev_dist_sq;
        self.prev_dist_sq = current;
        is_close_enough_to_target_squared_residual(
            current,
            previous,
            self.delivery_distance,
            self.pre_open_distance,
        )
    }

    /// C++ DeliveringState first decrements a positive delay and returns.
    /// A delivery at N with a 15-frame delay is next attempted at N+16.
    /// The initial six-item/zero-deadline state is the only unscheduled state;
    /// a later wrapped zero is a real absolute deadline.
    pub(crate) fn visible_payload_attempt_due(&self, now: u32) -> bool {
        self.missiles_remaining != 0
            && ((self.missiles_remaining == A10_NUM_BONES && self.next_drop_frame == 0)
                || now.wrapping_sub(self.next_drop_frame) < (1_u32 << 31))
    }

    /// Admit an interval without advancing delivered-item observations across
    /// synchronous constructors. Call complete only after each attempt returns.
    pub(crate) fn begin_visible_payload_interval(&mut self, now: u32) -> u32 {
        if !self.visible_payload_attempt_due(now) {
            return 0;
        }
        self.next_drop_frame = now.wrapping_add(A10_DROP_DELAY_FRAMES + 1);
        self.missiles_remaining.min(A10_ITEMS_PER_DROP)
    }

    pub(crate) fn complete_visible_payload_attempt(&mut self) {
        self.missiles_remaining = self.missiles_remaining.saturating_sub(1);
    }

    /// Value-level adapter retained for existing non-callback consumers.
    pub fn take_visible_payload_drops(&mut self, now: u32) -> u32 {
        let attempts = self.begin_visible_payload_interval(now);
        for _ in 0..attempts {
            self.complete_visible_payload_attempt();
        }
        attempts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;
    use generals_sim::a10_delivery::A10DeliveryRegistry;

    #[test]
    fn close_enough_matches_cpp_delivery_distance() {
        // C++ DeliverPayloadAIUpdate.cpp:348-368 — 2D DeliveryDistance 450.
        let mut data = HostA10StrikeFlightData::start(
            Vec3::new(0.0, 160.0, 0.0),
            Vec3::new(1000.0, 0.0, 0.0),
            A10StrikeScienceTier::Level1,
        );
        assert!(
            !data.is_close_enough_to_target(Vec3::new(0.0, 160.0, 0.0)),
            "1000wu from target must not deliver"
        );
        assert!(
            data.is_close_enough_to_target(Vec3::new(600.0, 160.0, 0.0)),
            "400wu inbound must deliver"
        );
        // C++ strict boundary: exactly DeliveryDistance is outside the band.
        assert!(
            !data.is_close_enough_to_target(Vec3::new(550.0, 160.0, 0.0)),
            "exactly 450wu is outside the strict C++ band"
        );
        assert_eq!(data.take_visible_payload_drops(0), 2);
        assert_eq!(data.take_visible_payload_drops(1), 0);
        assert_eq!(data.take_visible_payload_drops(A10_DROP_DELAY_FRAMES), 0);
        assert_eq!(
            data.take_visible_payload_drops(A10_DROP_DELAY_FRAMES + 1),
            2
        );
    }

    #[test]
    fn head_off_map_flies_past_target_then_destroys() {
        // C++ HeadOffMapState + CleanUpState: fly HUGE_DIST, destroy when isOffMap.
        let mut data = HostA10StrikeFlightData::start_with_exit(
            Vec3::new(0.0, 160.0, 0.0),
            Vec3::new(100.0, 0.0, 0.0),
            Vec3::ZERO,
            A10StrikeScienceTier::Level1,
        );
        data.map_min = Vec3::new(0.0, 0.0, 0.0);
        data.map_max = Vec3::new(200.0, 0.0, 200.0);
        let mut pos = Vec3::new(98.0, 160.0, 0.0);
        let mut left = false;
        let mut destroyed = false;
        for _ in 0..80 {
            let (next, vel, at_exit) = data.tick_transport(pos);
            assert!(
                vel.x > 0.0 || at_exit,
                "must keep flying past the target, pos={next:?}"
            );
            pos = next;
            if pos.x > 100.0 {
                left = true;
            }
            if at_exit {
                destroyed = true;
                break;
            }
        }
        assert!(left, "jet must leave the target, pos={pos:?}");
        assert!(
            destroyed,
            "C++ isOffMap must destroy the transport, pos={pos:?}"
        );
        assert!(pos.x > 200.0 || pos.x < 0.0 || pos.z < 0.0 || pos.z > 200.0);
    }

    #[test]
    fn per_delivery_bindings_survive_actor_retirement_and_wire_roundtrip() {
        let mut registry = A10DeliveryRegistry::new();
        let delivery = registry
            .begin_delivery(ObjectId(10), A10StrikeScienceTier::Level1, Some(44))
            .unwrap();
        assert!(registry.bind_transport(delivery, ObjectId(20)));
        assert!(registry.finish_delivery_launch(delivery));
        assert!(registry.bind_missile(delivery, ObjectId(20), ObjectId(30)));
        assert!(registry.note_transport_exit(delivery, ObjectId(20)));
        assert_eq!(registry.delivery_for_missile(ObjectId(30)), Some(delivery));
        assert_eq!(registry.delivery_strike_id(delivery), Some(44));
        assert!(!registry.delivery_is_final(delivery));

        let bytes = bincode_legacy::serialize(&registry).unwrap();
        let mut restored: A10DeliveryRegistry =
            bincode_legacy::deserialize(&bytes).unwrap();
        assert_eq!(
            restored.delivery_for_transport(ObjectId(20)),
            Some(delivery)
        );
        assert_eq!(restored.delivery_for_missile(ObjectId(30)), Some(delivery));
        assert!(restored.note_missile_impact(delivery, ObjectId(30)));
        assert!(!restored.note_missile_impact(delivery, ObjectId(30)));
        assert_eq!(
            restored.complete_delivery_if_final(delivery),
            Some(Some(44))
        );
        assert_eq!(restored.complete_delivery_if_final(delivery), None);
    }

    #[test]
    fn deliveries_do_not_share_completion_or_strike_identity() {
        let mut registry = A10DeliveryRegistry::new();
        let first = registry
            .begin_delivery(ObjectId(1), A10StrikeScienceTier::Level1, Some(70))
            .unwrap();
        let second = registry
            .begin_delivery(ObjectId(2), A10StrikeScienceTier::Level2, Some(71))
            .unwrap();
        assert!(registry.bind_transport(first, ObjectId(11)));
        assert!(registry.bind_transport(second, ObjectId(12)));
        assert!(registry.finish_delivery_launch(first));
        assert!(registry.finish_delivery_launch(second));
        assert!(registry.bind_missile(first, ObjectId(11), ObjectId(21)));
        assert!(registry.bind_missile(second, ObjectId(12), ObjectId(22)));
        assert!(registry.note_transport_exit(first, ObjectId(11)));
        assert!(registry.note_transport_exit(second, ObjectId(12)));
        assert!(registry.note_missile_impact(first, ObjectId(21)));
        assert!(registry.delivery_is_final(first));
        assert!(!registry.delivery_is_final(second));
        assert_eq!(registry.delivery_strike_id(first), Some(70));
        assert_eq!(registry.delivery_strike_id(second), Some(71));
    }
}
