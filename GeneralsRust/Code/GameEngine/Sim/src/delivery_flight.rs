//! Cargo delivery flight state and shared DeliverPayload approach and departure rules.

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Retail SUPERWEAPON_ClusterMines DeliveryDistance residual.
pub const CLUSTER_MINES_DELIVERY_DISTANCE: f32 = 140.0;

/// Retail DeliverPayload DropOffset residual (X/Y/Z).
const CLUSTER_MINES_DROP_OFFSET: (f32, f32, f32) = (0.0, 0.0, -2.0);

/// The retail Cluster Mines transport does not specify a pre-open distance.
pub const CLUSTER_MINES_PRE_OPEN_DISTANCE: f32 = 0.0;

/// C++ HeadOffMapState extent diagonal multiplier for HUGE_DIST.
pub const HEAD_OFF_MAP_EXTENT_FUDGE: f32 = 1.2;

/// Residual map extent for CreateAtEdge closest-edge residual (host default when
/// no TerrainLogic extent is available). Horizontal XZ; Y is height.
pub const RESIDUAL_MAP_EXTENT_MIN_X: f32 = 0.0;
pub const RESIDUAL_MAP_EXTENT_MIN_Z: f32 = 0.0;
pub const RESIDUAL_MAP_EXTENT_MAX_X: f32 = 500.0;
pub const RESIDUAL_MAP_EXTENT_MAX_Z: f32 = 500.0;

/// C++ `DeliverPayloadAIUpdate::isCloseEnoughToTarget` squared-distance residual
/// (DeliverPayloadAIUpdate.cpp:348-370): while the transport is inbound
/// (previous dist² > current), the allowed band expands to
/// DeliveryDistance + PreOpenDistance; the boundary is strict (C++ `>`).
pub fn is_close_enough_to_target_squared_residual(
    current_dist_sq: f32,
    previous_dist_sq: f32,
    delivery_distance: f32,
    pre_open_distance: f32,
) -> bool {
    let inbound = previous_dist_sq > current_dist_sq;
    let allowed = if inbound {
        delivery_distance + pre_open_distance
    } else {
        delivery_distance
    };
    allowed * allowed > current_dist_sq
}

/// C++ `DeliverPayloadAIUpdate::isOffMap` residual (XZ vs map extent, no Z).
pub fn is_off_map_residual(
    pos: Vec3,
    map_min_x: f32,
    map_min_z: f32,
    map_max_x: f32,
    map_max_z: f32,
) -> bool {
    pos.x < map_min_x || pos.x > map_max_x || pos.z < map_min_z || pos.z > map_max_z
}

/// C++ HeadOffMap HUGE_DIST exit point residual (straight ahead past map diagonal).
pub fn head_off_map_exit_point_residual(
    pos: Vec3,
    dir_x: f32,
    dir_z: f32,
    map_min_x: f32,
    map_min_z: f32,
    map_max_x: f32,
    map_max_z: f32,
) -> Vec3 {
    let len = (dir_x * dir_x + dir_z * dir_z).sqrt();
    let (ux, uz) = if len > 0.001 {
        (dir_x / len, dir_z / len)
    } else {
        (1.0, 0.0)
    };
    let dx = map_max_x - map_min_x;
    let dz = map_max_z - map_min_z;
    let huge = HEAD_OFF_MAP_EXTENT_FUDGE * (dx * dx + dz * dz).sqrt();
    Vec3::new(pos.x + ux * huge, pos.y, pos.z + uz * huge)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryFlight {
    pub target: Vec3,
    pub launch: Vec3,
    /// C++ DeliveringState finished → HeadOffMapState.
    #[serde(default)]
    delivery_complete: bool,
    /// Previous 2D dist² for C++ isCloseEnoughToTarget inbound tracking
    /// (DeliverPayloadAIUpdate.cpp:99,356-357; starts at 0 like m_previousDistanceSqr).
    #[serde(default)]
    previous_distance_squared: f32,
    /// Map extent for C++ `isOffMap` / HeadOffMap HUGE_DIST (world_min/max).
    #[serde(default)]
    map_min: Vec3,
    #[serde(default)]
    map_max: Vec3,
}

#[derive(Clone, Copy)]
pub enum DeliveryTrigger {
    Scheduled,
    Within(f32),
    Inbound {
        distance: f32,
        pre_open_distance: f32,
    },
}

#[derive(Clone, Copy)]
pub struct DeliveryFlightProfile {
    pub altitude_floor: f32,
    pub speed: f32,
    pub trigger: DeliveryTrigger,
}

pub struct DeliveryFlightStep {
    pub position: Vec3,
    pub velocity: Vec3,
    pub drop_payload: bool,
    pub off_map: bool,
}

impl DeliveryFlight {
    pub fn start(launch: Vec3, target: Vec3, map_min: Vec3, map_max: Vec3) -> Self {
        Self {
            target,
            launch,
            delivery_complete: false,
            previous_distance_squared: 0.0,
            map_min,
            map_max,
        }
    }

    fn map_extent_ok(&self) -> bool {
        self.map_max.x > self.map_min.x && self.map_max.z > self.map_min.z
    }

    pub fn fill_missing_bounds(&mut self, min: Vec3, max: Vec3) {
        if !self.map_extent_ok() {
            self.map_min = min;
            self.map_max = max;
        }
    }

    pub fn finish_delivery(&mut self) {
        self.delivery_complete = true;
    }

    pub fn delivery_complete(&self) -> bool {
        self.delivery_complete
    }

    pub fn previous_distance_squared(&self) -> f32 {
        self.previous_distance_squared
    }

    fn in_delivery_band(&mut self, pos: Vec3, trigger: DeliveryTrigger) -> bool {
        let dx = self.target.x - pos.x;
        let dz = self.target.z - pos.z;
        let distance_squared = dx * dx + dz * dz;
        match trigger {
            DeliveryTrigger::Scheduled => false,
            DeliveryTrigger::Within(distance) => distance_squared.sqrt() <= distance,
            DeliveryTrigger::Inbound {
                distance,
                pre_open_distance,
            } => {
                let previous =
                    std::mem::replace(&mut self.previous_distance_squared, distance_squared);
                is_close_enough_to_target_squared_residual(
                    distance_squared,
                    previous,
                    distance,
                    pre_open_distance,
                )
            }
        }
    }

    /// Check the drop at the entry position. A drop begins departure on this tick.
    pub fn advance(
        &mut self,
        position: Vec3,
        profile: DeliveryFlightProfile,
    ) -> DeliveryFlightStep {
        let drop_payload =
            !self.delivery_complete && self.in_delivery_band(position, profile.trigger);
        if drop_payload {
            self.finish_delivery();
        }
        let (position, velocity, off_map) = self.tick_transport(position, profile);
        DeliveryFlightStep {
            position,
            velocity,
            drop_payload,
            off_map,
        }
    }

    /// C++ Approach/Delivering toward moveToPos, then HeadOffMap HUGE_DIST.
    /// Returns (new_pos, vel, off_map / CLEAN_UP).
    fn tick_transport(&self, pos: Vec3, profile: DeliveryFlightProfile) -> (Vec3, Vec3, bool) {
        let hx = self.target.x - self.launch.x;
        let hz = self.target.z - self.launch.z;
        let (min_x, min_z, max_x, max_z) = if self.map_extent_ok() {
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
        };
        let dest = if self.delivery_complete {
            head_off_map_exit_point_residual(pos, hx, hz, min_x, min_z, max_x, max_z)
        } else {
            self.target
        };
        let dx = dest.x - pos.x;
        let dz = dest.z - pos.z;
        let dist = (dx * dx + dz * dz).sqrt();
        let mut new_pos = pos;
        new_pos.y = new_pos.y.max(profile.altitude_floor);
        let vel = if dist >= 1.0 {
            let step = profile.speed.min(dist);
            new_pos.x += dx / dist * step;
            new_pos.z += dz / dist * step;
            new_pos - pos
        } else {
            Vec3::ZERO
        };
        let at_exit =
            self.delivery_complete && is_off_map_residual(new_pos, min_x, min_z, max_x, max_z);
        (new_pos, vel, at_exit)
    }
}

/// C++ contained ClusterMinesBomb exits at the transport pose + DropOffset.
pub fn cluster_mines_payload_drop_pos(plane_pos: Vec3) -> Vec3 {
    Vec3::new(
        plane_pos.x + CLUSTER_MINES_DROP_OFFSET.0,
        plane_pos.y + CLUSTER_MINES_DROP_OFFSET.2,
        plane_pos.z + CLUSTER_MINES_DROP_OFFSET.1,
    )
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClusterMinesFlightRegistry {
    pub transports_spawned: u32,
    pub bombs_dropped: u32,
    pub minefields_placed: u32,
    pub mines_spawned: u32,
}

impl ClusterMinesFlightRegistry {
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

    pub fn record_minefield(&mut self, mine_count: u32) {
        self.minefields_placed = self.minefields_placed.saturating_add(1);
        self.mines_spawned = self.mines_spawned.saturating_add(mine_count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flight(target: Vec3) -> DeliveryFlight {
        DeliveryFlight::start(Vec3::ZERO, target, Vec3::ZERO, Vec3::splat(500.0))
    }

    #[test]
    fn delivery_boundaries_and_one_shot_release() {
        for (trigger, distance, drop_at_boundary) in [
            (
                DeliveryTrigger::Inbound {
                    distance: 140.0,
                    pre_open_distance: 0.0,
                },
                140.0,
                false,
            ),
            (DeliveryTrigger::Within(140.0), 140.0, true),
            (DeliveryTrigger::Within(70.0), 70.0, true),
            (DeliveryTrigger::Within(80.0), 80.0, true),
            (DeliveryTrigger::Within(75.0), 75.0, true),
        ] {
            let profile = DeliveryFlightProfile {
                altitude_floor: 150.0,
                speed: 18.0,
                trigger,
            };
            let mut flight = flight(Vec3::new(200.0, 0.0, 0.0));
            let boundary = Vec3::new(200.0 - distance, 150.0, 0.0);
            assert!(!flight.advance(boundary - Vec3::X, profile).drop_payload);
            assert_eq!(
                flight.advance(boundary, profile).drop_payload,
                drop_at_boundary
            );
            assert_eq!(
                flight.advance(boundary + Vec3::X, profile).drop_payload,
                !drop_at_boundary
            );
            assert!(
                !flight
                    .advance(boundary + 2.0 * Vec3::X, profile)
                    .drop_payload
            );
        }
        let plane = Vec3::new(60.0, 150.0, 0.0);
        assert_eq!(
            cluster_mines_payload_drop_pos(plane),
            Vec3::new(60.0, 148.0, 0.0)
        );
    }

    #[test]
    fn scheduled_transport_holds_until_delivery_finishes_then_leaves() {
        let profile = DeliveryFlightProfile {
            altitude_floor: 120.0,
            speed: 18.0,
            trigger: DeliveryTrigger::Scheduled,
        };
        let mut flight = flight(Vec3::new(100.0, 0.0, 0.0));
        let step = flight.advance(Vec3::new(98.0, 110.0, 0.0), profile);
        assert_eq!(step.position, Vec3::new(100.0, 120.0, 0.0));
        assert_eq!(step.velocity, Vec3::new(2.0, 10.0, 0.0));
        let held = flight.advance(step.position, profile);
        assert_eq!(held.position, step.position);
        assert!(!held.off_map && !held.drop_payload);
        flight.finish_delivery();
        let mut pos = held.position;
        for _ in 0..32 {
            let step = flight.advance(pos, profile);
            assert_eq!(step.velocity, Vec3::new(18.0, 0.0, 0.0));
            assert!(!step.drop_payload);
            pos = step.position;
            assert_eq!(step.off_map, pos.x > 500.0);
            if step.off_map {
                return;
            }
        }
        panic!("scheduled transport did not depart the map");
    }
}
