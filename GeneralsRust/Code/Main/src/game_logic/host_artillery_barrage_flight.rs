//! Per-carrier continuation for the artillery DeliverPayload order.

use generals_game_domain::math::PortableMath as _;
use game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL;
use generals_game_domain::primitives::Region3D;
use glam::Vec3 as Coord3D;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::game_logic::host_deliver_payload::{
    RESIDUAL_MAP_EXTENT_MAX_X, RESIDUAL_MAP_EXTENT_MAX_Z, RESIDUAL_MAP_EXTENT_MIN_X,
    RESIDUAL_MAP_EXTENT_MIN_Z, head_off_map_exit_point_residual,
    is_close_enough_to_target_squared_residual, is_off_map_residual,
};
use crate::game_logic::special_power_strikes::{
    ARTILLERY_BARRAGE_DAMAGE, ARTILLERY_BARRAGE_DELIVERY_DISTANCE,
    ARTILLERY_BARRAGE_PRE_OPEN_DISTANCE, ARTILLERY_BARRAGE_RADIUS, ARTILLERY_BARRAGE_SHELL_OBJECT,
    ARTILLERY_BARRAGE_TRANSPORT, ArtilleryBarrageScienceTier, artillery_barrage_points_for_tier,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct VisibleArtilleryPayload {
    pub object: String,
    pub weapon: String,
    pub bone: String,
    pub subobject: String,
    pub inherit_velocity: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum ArtilleryPayload {
    Visible(VisibleArtilleryPayload),
    TemplateOnly,
    /// Scripted reinforcements unload already-contained passengers one at a
    /// time instead of firing or spawning a visible artillery payload.
    ReinforcementPassengers,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
enum ArtilleryDeliveryPhase {
    Approach,
    Delivering {
        frames_left: u32,
    },
    Reapproach {
        destination: Vec3,
    },
    RecoveringOffMap {
        reentry_frame: u32,
    },
    HeadOffMap {
        destination: Vec3,
        entry_forward: Vec3,
    },
}

/// The visible-payload delivery state is owned and saved by its carrier.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct AuthoredArtilleryDelivery {
    phase: ArtilleryDeliveryPhase,
    door_delay: u32,
    drop_delay: u32,
    attempts_left: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArtilleryDeliveryEvent {
    Continue,
    OpenDoor,
    Release,
    Retry { close_door: bool },
    ResumeApproach,
    BeginRecovery { close_door: bool },
    Reenter,
    Depart { close_door: bool },
    FinishDeparture,
    KillStalledDeparture,
}

/// Original TerrainLogic queries for the active and border-inclusive extents.
#[derive(Clone, Copy)]
pub(crate) struct ArtilleryMapExtents {
    pub playable: Region3D,
    pub with_border: Region3D,
}

impl ArtilleryMapExtents {
    fn is_off_map(self, position: Vec3) -> bool {
        !self
            .with_border
            .is_in_region_no_z(&Coord3D::new(position.x, position.z, position.y))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ArtilleryFlightFrame {
    pub frame: u32,
    pub position: Vec3,
    pub heading: f32,
    pub forward: Vec3,
    pub turning: bool,
    /// Receiving locomotor limits in distance and radians per second.
    pub maximum_speed: f32,
    pub maximum_turn_rate: f32,
    pub move_finished: bool,
    pub map: Option<ArtilleryMapExtents>,
}

impl ArtilleryFlightFrame {
    fn is_off_map(self) -> bool {
        self.map.is_some_and(|map| map.is_off_map(self.position))
    }

    fn turn_radius(self) -> f32 {
        if self.maximum_turn_rate > 0.0 {
            let speed = self.maximum_speed * SECONDS_PER_LOGICFRAME_REAL;
            let turn = self.maximum_turn_rate * SECONDS_PER_LOGICFRAME_REAL;
            speed / turn
        } else {
            999_999.0
        }
    }

    fn reentry_frame(self) -> u32 {
        // C++ calcMinTurnRadius supplies the travel time in logic frames.
        let speed = self.maximum_speed * SECONDS_PER_LOGICFRAME_REAL;
        let delay = if speed > 0.0 {
            (self.turn_radius() / speed).ceil() as u32
        } else {
            0
        };
        self.frame.wrapping_add(delay)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostArtilleryBarrageFlightData {
    pub target: Vec3,
    pub launch: Vec3,
    pub tier: ArtilleryBarrageScienceTier,
    pub(crate) aim: Vec3,
    /// The one visible payload is consumed on its release attempt.
    pub(crate) payload: Option<ArtilleryPayload>,
    pub(crate) strike_id: Option<u32>,
    pub(crate) delivery_distance: f32,
    pub(crate) pre_open_distance: f32,
    pub(crate) speed_per_frame: f32,
    pub(crate) self_destruct_on_departure: bool,
    /// Scripted reinforcement DropOffset, converted to host X/height/Z axes.
    #[serde(default)]
    pub(crate) reinforcement_drop_offset: Vec3,
    /// Scripted reinforcement DropVariance, converted to host X/height/Z axes.
    #[serde(default)]
    pub(crate) reinforcement_drop_variance: Vec3,
    /// Previous 2D dist² for C++ isCloseEnoughToTarget inbound tracking
    /// (DeliverPayloadAIUpdate.cpp:99,356-357; starts at 0 like m_previousDistanceSqr).
    #[serde(default)]
    pub prev_dist_sq: f32,
    /// Map extent for C++ `isOffMap` / HeadOffMap HUGE_DIST (world_min/max).
    #[serde(default)]
    pub map_min: Vec3,
    #[serde(default)]
    pub map_max: Vec3,
    /// C++ setDisabledUntil(DISABLED_DEFAULT, now + GameLogicRandomValue(0, DelayDeliveryMax)).
    #[serde(default)]
    pub delay_until_frame: u32,
    authored: Option<AuthoredArtilleryDelivery>,
    wing_physics: bool,
}

impl HostArtilleryBarrageFlightData {
    pub fn start(launch: Vec3, target: Vec3, tier: ArtilleryBarrageScienceTier) -> Self {
        Self {
            target,
            launch,
            tier,
            aim: target,
            payload: Some(ArtilleryPayload::TemplateOnly),
            strike_id: None,
            delivery_distance: ARTILLERY_BARRAGE_DELIVERY_DISTANCE,
            pre_open_distance: ARTILLERY_BARRAGE_PRE_OPEN_DISTANCE,
            speed_per_frame: 14.0,
            self_destruct_on_departure: false,
            reinforcement_drop_offset: Vec3::ZERO,
            reinforcement_drop_variance: Vec3::ZERO,
            prev_dist_sq: 0.0,
            map_min: Vec3::ZERO,
            map_max: Vec3::ZERO,
            delay_until_frame: 0,
            authored: None,
            wing_physics: false,
        }
    }

    /// C++ DISABLED_DEFAULT hold until DelayDeliveryMax elapses.
    pub fn is_hold_for_delay(&self, frame: u32) -> bool {
        self.delay_until_frame > frame
    }

    pub(crate) fn start_authored_delivery(
        &mut self,
        door_delay: u32,
        drop_delay: u32,
        max_attempts: i32,
    ) {
        self.authored = Some(AuthoredArtilleryDelivery {
            phase: ArtilleryDeliveryPhase::Approach,
            door_delay,
            drop_delay,
            attempts_left: max_attempts.max(0),
        });
    }

    pub(crate) fn is_authored_delivery(&self) -> bool {
        self.authored.is_some()
    }

    pub(crate) fn enable_wing_physics(&mut self) {
        self.wing_physics = true;
    }

    pub(crate) fn uses_wing_physics(&self) -> bool {
        self.wing_physics
    }

    pub fn map_extent_ok(&self) -> bool {
        self.map_max.x > self.map_min.x && self.map_max.z > self.map_min.z
    }

    /// C++ DeliveringState `isCloseEnoughToTarget` (live band):
    /// authored DeliveryDistance 250, PreOpenDistance 0; inbound expands the
    /// allowed band to the sum.
    pub fn in_delivery_band(&mut self, pos: Vec3) -> bool {
        let dx = self.aim.x - pos.x;
        let dz = self.aim.z - pos.z;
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

    /// DeliverPayloadAIUpdate.cpp:581–703, 893–985, 1115–1203.
    /// State entry runs on the transition frame. Its first update runs on the
    /// next frame, and a nonzero countdown consumes that whole update.
    pub(crate) fn advance_delivery(
        &mut self,
        flight: ArtilleryFlightFrame,
    ) -> ArtilleryDeliveryEvent {
        use ArtilleryDeliveryEvent as Event;
        let Some(mut delivery) = self.authored.take() else {
            return if self.payload.is_none() && self.self_destruct_on_departure {
                Event::Depart { close_door: false }
            } else if self.payload.is_some() && self.in_delivery_band(flight.position) {
                Event::Release
            } else {
                Event::Continue
            };
        };
        let event = delivery.advance(self, flight);
        self.authored = Some(delivery);
        event
    }

    pub(crate) fn may_release_payload(&self) -> bool {
        self.payload.is_some() && !self.is_departing()
    }

    pub(crate) fn is_departing(&self) -> bool {
        self.authored
            .as_ref()
            .is_some_and(|state| matches!(state.phase, ArtilleryDeliveryPhase::HeadOffMap { .. }))
    }

    pub(crate) fn is_recovering_off_map(&self) -> bool {
        self.authored.as_ref().is_some_and(|state| {
            matches!(state.phase, ArtilleryDeliveryPhase::RecoveringOffMap { .. })
        })
    }

    fn map_edges(&self, map: Option<ArtilleryMapExtents>) -> (f32, f32, f32, f32) {
        if let Some(ArtilleryMapExtents { playable, .. }) = map {
            (playable.lo.x, playable.lo.y, playable.hi.x, playable.hi.y)
        } else if self.map_extent_ok() {
            (
                self.map_min.x,
                self.map_min.z,
                self.map_max.x,
                self.map_max.z,
            )
        } else {
            (
                RESIDUAL_MAP_EXTENT_MIN_X,
                RESIDUAL_MAP_EXTENT_MIN_Z,
                RESIDUAL_MAP_EXTENT_MAX_X,
                RESIDUAL_MAP_EXTENT_MAX_Z,
            )
        }
    }

    /// Current move order and whether a template-only carrier has already left.
    pub(crate) fn course(&self, pos: Vec3) -> (Vec3, bool) {
        match self.authored.as_ref().map(|state| state.phase) {
            Some(ArtilleryDeliveryPhase::Reapproach { destination })
            | Some(ArtilleryDeliveryPhase::HeadOffMap { destination, .. }) => (destination, false),
            None if self.payload.is_none() => {
                let (min_x, min_z, max_x, max_z) = self.map_edges(None);
                let direction = self.target - self.launch;
                (
                    head_off_map_exit_point_residual(
                        pos,
                        direction.x,
                        direction.z,
                        min_x,
                        min_z,
                        max_x,
                        max_z,
                    ),
                    is_off_map_residual(pos, min_x, min_z, max_x, max_z),
                )
            }
            _ => (self.target, false),
        }
    }

    /// Movement for deliveries whose template has no receiving wing physics.
    pub(crate) fn planar_step(&self, pos: Vec3, destination: Vec3) -> Vec3 {
        let offset = (destination - pos).with_y(0.0);
        let distance = offset.length();
        if distance >= 1.0 {
            pos + offset * (self.speed_per_frame.min(distance) / distance)
        } else {
            pos
        }
    }
}

impl AuthoredArtilleryDelivery {
    fn advance(
        &mut self,
        carrier: &mut HostArtilleryBarrageFlightData,
        flight: ArtilleryFlightFrame,
    ) -> ArtilleryDeliveryEvent {
        use ArtilleryDeliveryEvent as Event;
        use ArtilleryDeliveryPhase as Phase;
        let pos = flight.position;
        match self.phase {
            Phase::Approach => {
                if carrier.in_delivery_band(pos) {
                    self.phase = Phase::Delivering {
                        frames_left: self.door_delay,
                    };
                    Event::OpenDoor
                } else if carrier.wing_physics && flight.move_finished {
                    self.consider_new_approach(carrier, flight, false)
                } else {
                    Event::Continue
                }
            }
            Phase::Delivering { frames_left } if frames_left > 0 => {
                self.phase = Phase::Delivering {
                    frames_left: frames_left - 1,
                };
                Event::Continue
            }
            Phase::Delivering { .. } => {
                if !carrier.in_delivery_band(pos) {
                    return self.consider_new_approach(carrier, flight, true);
                }
                if carrier.payload.is_some() {
                    self.phase = Phase::Delivering {
                        frames_left: self.drop_delay,
                    };
                    return Event::Release;
                }
                self.depart(carrier, flight, true)
            }
            Phase::Reapproach { destination } => {
                let arrived = if carrier.wing_physics {
                    flight.move_finished
                } else {
                    (destination - pos).with_y(0.0).length_squared() < 1.0
                };
                if arrived {
                    self.phase = Phase::Approach;
                    Event::ResumeApproach
                } else if flight.is_off_map() {
                    self.begin_recovery(flight, false)
                } else {
                    Event::Continue
                }
            }
            Phase::RecoveringOffMap { reentry_frame } if flight.frame >= reentry_frame => {
                self.phase = Phase::Approach;
                Event::Reenter
            }
            Phase::RecoveringOffMap { .. } => Event::Continue,
            Phase::HeadOffMap { entry_forward, .. } => {
                let outside = flight.map.map_or_else(
                    || {
                        let (min_x, min_z, max_x, max_z) = carrier.map_edges(None);
                        is_off_map_residual(pos, min_x, min_z, max_x, max_z)
                    },
                    |extent| extent.is_off_map(pos),
                );
                if outside {
                    Event::FinishDeparture
                } else if flight.turning
                    && entry_forward.dot(flight.forward.normalize_or_zero()) < 0.3
                {
                    Event::KillStalledDeparture
                } else {
                    Event::Continue
                }
            }
        }
    }

    fn consider_new_approach(
        &mut self,
        carrier: &HostArtilleryBarrageFlightData,
        flight: ArtilleryFlightFrame,
        close_door: bool,
    ) -> ArtilleryDeliveryEvent {
        if self.attempts_left == 0 {
            return self.depart(carrier, flight, close_door);
        }
        self.attempts_left -= 1;
        // The off-map condition runs as soon as ConsiderNewApproach enters.
        if flight.is_off_map() {
            return self.begin_recovery(flight, close_door);
        }
        let (sin, cos) = flight.heading.p_sin_cos();
        let destination =
            flight.position.with_y(0.0) + Vec3::new(cos, 0.0, sin) * (2.2 * flight.turn_radius());
        self.phase = ArtilleryDeliveryPhase::Reapproach { destination };
        ArtilleryDeliveryEvent::Retry { close_door }
    }

    fn begin_recovery(
        &mut self,
        flight: ArtilleryFlightFrame,
        close_door: bool,
    ) -> ArtilleryDeliveryEvent {
        self.phase = ArtilleryDeliveryPhase::RecoveringOffMap {
            reentry_frame: flight.reentry_frame(),
        };
        ArtilleryDeliveryEvent::BeginRecovery { close_door }
    }

    fn depart(
        &mut self,
        carrier: &HostArtilleryBarrageFlightData,
        flight: ArtilleryFlightFrame,
        close_door: bool,
    ) -> ArtilleryDeliveryEvent {
        let (min_x, min_z, max_x, max_z) = carrier.map_edges(flight.map);
        let (sin, cos) = flight.heading.p_sin_cos();
        let destination =
            head_off_map_exit_point_residual(flight.position, cos, sin, min_x, min_z, max_x, max_z);
        self.phase = ArtilleryDeliveryPhase::HeadOffMap {
            destination,
            entry_forward: flight.forward.normalize_or_zero(),
        };
        ArtilleryDeliveryEvent::Depart { close_door }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostArtilleryBarrageFlightRegistry {
    pub transports_spawned: u32,
    pub shells_dropped: u32,
    pub impacts: u32,
}

impl HostArtilleryBarrageFlightRegistry {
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
        self.shells_dropped = self.shells_dropped.saturating_add(1);
    }

    pub fn record_impact(&mut self) {
        self.impacts = self.impacts.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivery_band_is_authored_250_not_80() {
        // C++ DeliveringState isCloseEnoughToTarget uses the authored
        // DeliveryDistance 250 (SUPERWEAPON_ArtilleryBarrage1), not the
        // mis-ported 80; exactly 250 is outside the strict band.
        let mut data = HostArtilleryBarrageFlightData::start(
            Vec3::new(0.0, 130.0, 0.0),
            Vec3::new(500.0, 0.0, 0.0),
            ArtilleryBarrageScienceTier::Level1,
        );
        assert!(
            data.in_delivery_band(Vec3::new(400.0, 130.0, 0.0)),
            "100wu inside the authored 250 DeliveryDistance band must deliver"
        );
        assert!(
            data.in_delivery_band(Vec3::new(251.0, 130.0, 0.0)),
            "249wu inside the authored 250 DeliveryDistance band must deliver"
        );
        assert!(
            !data.in_delivery_band(Vec3::new(500.0 - 251.0, 130.0, 0.0)),
            "251wu outside the authored 250 DeliveryDistance band must not deliver"
        );
    }
    #[test]
    fn a_missed_delivery_reopens_once_before_leaving_with_its_payload() {
        use ArtilleryDeliveryEvent as Event;

        let mut flight = HostArtilleryBarrageFlightData::start(
            Vec3::ZERO,
            Vec3::ZERO,
            ArtilleryBarrageScienceTier::Level1,
        );
        flight.delivery_distance = 100.0;
        flight.pre_open_distance = 0.0;
        flight.start_authored_delivery(0, 0, 1);
        let in_range = Vec3::new(40.0, 0.0, 0.0);
        let outside = Vec3::new(101.0, 0.0, 0.0);
        let retry_point = outside + Vec3::X * 22.0;
        let frame_at = |position| ArtilleryFlightFrame {
            frame: 0,
            position,
            heading: 0.0,
            forward: Vec3::X,
            turning: false,
            maximum_speed: 10.0,
            maximum_turn_rate: 1.0,
            move_finished: false,
            map: None,
        };
        assert_eq!(flight.advance_delivery(frame_at(in_range)), Event::OpenDoor);
        assert_eq!(
            flight.advance_delivery(frame_at(outside)),
            Event::Retry { close_door: true }
        );
        assert!(flight.may_release_payload());
        let (goal, _) = flight.course(outside);
        let next = flight.planar_step(outside, goal);
        assert!(
            next.x > outside.x,
            "retry moves forward to make room to turn"
        );
        assert_eq!(
            flight.advance_delivery(frame_at(retry_point)),
            Event::ResumeApproach
        );
        assert_eq!(flight.advance_delivery(frame_at(in_range)), Event::OpenDoor);
        assert_eq!(
            flight.advance_delivery(frame_at(outside)),
            Event::Depart { close_door: true }
        );
        assert!(!flight.may_release_payload());
    }
}
