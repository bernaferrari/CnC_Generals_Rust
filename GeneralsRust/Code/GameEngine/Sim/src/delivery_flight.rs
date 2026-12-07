//! Cargo delivery flight state and shared DeliverPayload approach and departure rules.

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Retail SUPERWEAPON_ClusterMines DeliveryDistance residual.
pub const CLUSTER_MINES_DELIVERY_DISTANCE: f32 = 140.0;

/// Retail DeliverPayload DropOffset residual (X/Y/Z).
const CLUSTER_MINES_DROP_OFFSET: (f32, f32, f32) = (0.0, 0.0, -2.0);

/// The retail Cluster Mines transport does not specify a pre-open distance.
const CLUSTER_MINES_PRE_OPEN_DISTANCE: f32 = 0.0;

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
pub struct ClusterMinesFlight {
    pub target: Vec3,
    pub launch: Vec3,
    /// C++ DeliveringState finished → HeadOffMapState.
    #[serde(default)]
    pub delivery_complete: bool,
    /// Previous 2D dist² for C++ isCloseEnoughToTarget inbound tracking
    /// (DeliverPayloadAIUpdate.cpp:99,356-357; starts at 0 like m_previousDistanceSqr).
    #[serde(default)]
    pub prev_dist_sq: f32,
    /// Map extent for C++ `isOffMap` / HeadOffMap HUGE_DIST (world_min/max).
    #[serde(default)]
    pub map_min: Vec3,
    #[serde(default)]
    pub map_max: Vec3,
}

pub struct ClusterMinesFlightStep {
    pub position: Vec3,
    pub velocity: Vec3,
    pub drop_payload: bool,
    pub off_map: bool,
}

impl ClusterMinesFlight {
    pub fn start(launch: Vec3, target: Vec3) -> Self {
        Self {
            target,
            launch,
            delivery_complete: false,
            prev_dist_sq: 0.0,
            map_min: Vec3::ZERO,
            map_max: Vec3::ZERO,
        }
    }

    pub fn map_extent_ok(&self) -> bool {
        self.map_max.x > self.map_min.x && self.map_max.z > self.map_min.z
    }

    /// C++ DeliverPayloadAIUpdate::isCloseEnoughToTarget (DeliveryDistance 140,
    /// PreOpenDistance 0): inbound expands the allowed band to the sum.
    fn in_delivery_band(&mut self, pos: Vec3) -> bool {
        let dx = self.target.x - pos.x;
        let dz = self.target.z - pos.z;
        let current = dx * dx + dz * dz;
        let previous = self.prev_dist_sq;
        self.prev_dist_sq = current;
        is_close_enough_to_target_squared_residual(
            current,
            previous,
            CLUSTER_MINES_DELIVERY_DISTANCE,
            CLUSTER_MINES_PRE_OPEN_DISTANCE,
        )
    }

    /// Choose the drop from the entry position, then move the plane for this tick.
    pub fn advance(&mut self, position: Vec3) -> ClusterMinesFlightStep {
        let drop_payload = !self.delivery_complete && self.in_delivery_band(position);
        if drop_payload {
            self.delivery_complete = true;
        }
        let (position, velocity, off_map) = self.tick_transport(position);
        ClusterMinesFlightStep {
            position,
            velocity,
            drop_payload,
            off_map,
        }
    }

    /// C++ Approach/Delivering toward moveToPos, then HeadOffMap HUGE_DIST.
    /// Returns (new_pos, vel, off_map / CLEAN_UP).
    fn tick_transport(&mut self, pos: Vec3) -> (Vec3, Vec3, bool) {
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
        let speed = 18.0_f32;
        let mut new_pos = pos;
        new_pos.y = new_pos.y.max(150.0);
        let vel = if dist >= 1.0 {
            let step = speed.min(dist);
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

    #[test]
    fn delivery_band_is_full_140_not_half() {
        let mut data =
            ClusterMinesFlight::start(Vec3::new(0.0, 150.0, 0.0), Vec3::new(200.0, 0.0, 0.0));
        // C++ strict boundary: exactly DeliveryDistance is outside the band.
        assert!(!data.advance(Vec3::new(60.0, 150.0, 0.0)).drop_payload);
        // Inbound approach inside the full 140 band.
        assert!(data.advance(Vec3::new(61.0, 150.0, 0.0)).drop_payload);
        assert!(!data.advance(Vec3::new(62.0, 150.0, 0.0)).drop_payload);
        assert!(!data.in_delivery_band(Vec3::new(200.0 - 141.0, 150.0, 0.0)));
        let plane = Vec3::new(60.0, 150.0, 0.0);
        let drop = cluster_mines_payload_drop_pos(plane);
        assert!((drop.x - plane.x).abs() < 0.01);
        assert!((drop.y - (plane.y - 2.0)).abs() < 0.01);
        assert_ne!(drop.x, data.target.x);
    }

    #[test]
    fn head_off_map_flies_past_target_then_destroys() {
        let mut data =
            ClusterMinesFlight::start(Vec3::new(0.0, 150.0, 0.0), Vec3::new(100.0, 0.0, 0.0));
        data.map_min = Vec3::new(0.0, 0.0, 0.0);
        data.map_max = Vec3::new(200.0, 0.0, 200.0);
        data.delivery_complete = true;
        let mut pos = Vec3::new(98.0, 150.0, 0.0);
        let mut left = false;
        let mut destroyed = false;
        for _ in 0..80 {
            let (next, vel, at_exit) = data.tick_transport(pos);
            assert!(vel.x > 0.0 || at_exit, "must keep flying past the target");
            pos = next;
            if pos.x > 100.0 {
                left = true;
            }
            if at_exit {
                destroyed = true;
                break;
            }
        }
        assert!(
            left && destroyed,
            "C++ HeadOffMap+CleanUp after delivery, pos={pos:?}"
        );
    }
}
