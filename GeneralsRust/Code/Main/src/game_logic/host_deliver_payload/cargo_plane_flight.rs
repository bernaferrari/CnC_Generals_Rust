//! Residual CreateAtEdge / B52 cargo-plane flight geometry and state machine.

use super::*;
use serde::{Deserialize, Serialize};

/// C++ TerrainLogic::findClosestEdgePoint residual on host XZ horizontal plane.
///
/// Returns edge point at PreferredHeight when `start_at_preferred_height` is set.
pub fn find_closest_edge_point_residual(
    target: Vec3,
    map_min_x: f32,
    map_min_z: f32,
    map_max_x: f32,
    map_max_z: f32,
    preferred_height: f32,
) -> Vec3 {
    let d_min_z = (target.z - map_min_z).abs();
    let d_max_x = (target.x - map_max_x).abs();
    let d_max_z = (target.z - map_max_z).abs();
    let d_min_x = (target.x - map_min_x).abs();
    let mut best = 0_u8;
    let mut best_d = d_min_z;
    if d_max_x < best_d {
        best = 1;
        best_d = d_max_x;
    }
    if d_max_z < best_d {
        best = 2;
        best_d = d_max_z;
    }
    if d_min_x < best_d {
        best = 3;
    }
    let mut edge = target;
    match best {
        0 => edge.z = map_min_z,
        1 => edge.x = map_max_x,
        2 => edge.z = map_max_z,
        _ => edge.x = map_min_x,
    }
    edge.y = preferred_height;
    edge.x = edge.x.clamp(map_min_x, map_max_x);
    edge.z = edge.z.clamp(map_min_z, map_max_z);
    edge
}

/// Default residual map CreateAtEdge edge spawn for a target.
pub fn create_at_edge_spawn_residual(target: Vec3) -> Vec3 {
    find_closest_edge_point_residual(
        target,
        RESIDUAL_MAP_EXTENT_MIN_X,
        RESIDUAL_MAP_EXTENT_MIN_Z,
        RESIDUAL_MAP_EXTENT_MAX_X,
        RESIDUAL_MAP_EXTENT_MAX_Z,
        if SUPPLY_DROP_START_AT_PREFERRED_HEIGHT {
            CARGO_PLANE_PREFERRED_HEIGHT
        } else {
            target.y
        },
    )
}

/// Horizontal XZ distance residual (DeliverPayload approach band).
pub fn horizontal_distance_xz(a: Vec3, b: Vec3) -> f32 {
    let dx = a.x - b.x;
    let dz = a.z - b.z;
    (dx * dx + dz * dz).sqrt()
}

/// C++ DeliverPayloadAIUpdate::isCloseEnoughToTarget residual.
pub fn is_close_enough_to_target_residual(
    current_dist: f32,
    previous_dist: f32,
    delivery_distance: f32,
    pre_open_distance: f32,
) -> bool {
    let inbound = previous_dist > current_dist;
    let allowed = if inbound {
        delivery_distance + pre_open_distance
    } else {
        delivery_distance
    };
    current_dist <= allowed
}

/// Advance cargo plane residual position toward target at B52 residual speed.
pub fn tick_cargo_plane_approach(
    current: Vec3,
    target: Vec3,
    preferred_height: f32,
    speed_per_frame: f32,
) -> (Vec3, f32) {
    let mut next = current;
    next.y = preferred_height;
    let dx = target.x - current.x;
    let dz = target.z - current.z;
    let dist = (dx * dx + dz * dz).sqrt();
    if dist <= 0.001 {
        return (next, 0.0);
    }
    let step = speed_per_frame.min(dist);
    next.x = current.x + dx / dist * step;
    next.z = current.z + dz / dist * step;
    let new_dist = horizontal_distance_xz(next, target);
    (next, new_dist)
}

/// Advance residual position along a unit direction (fly-through / head-off-map).
pub fn tick_cargo_plane_heading(
    current: Vec3,
    dir_x: f32,
    dir_z: f32,
    preferred_height: f32,
    speed_per_frame: f32,
) -> Vec3 {
    let mut next = current;
    next.y = preferred_height;
    let len = (dir_x * dir_x + dir_z * dir_z).sqrt();
    if len <= 0.001 {
        return next;
    }
    next.x = current.x + dir_x / len * speed_per_frame;
    next.z = current.z + dir_z / len * speed_per_frame;
    next
}

/// C++ `DeliverPayloadAIUpdate::calcMinTurnRadius` residual.
///
/// `minTurnRadius = maxSpeed / maxTurnRate` (both per logic frame).
/// When turn rate is 0, returns a large sentinel (C++ 999999).
pub fn calc_min_turn_radius_residual(
    max_speed_per_frame: f32,
    max_turn_rate_rad_per_frame: f32,
) -> f32 {
    if max_turn_rate_rad_per_frame > 0.0 {
        max_speed_per_frame / max_turn_rate_rad_per_frame
    } else {
        999_999.0
    }
}

/// B52 residual max speed in dist/frame (C++ `getMaxSpeedForCondition` units).
pub fn b52_max_speed_per_frame() -> f32 {
    B52_LOCOMOTOR_SPEED / DELIVER_PAYLOAD_LOGIC_FPS
}

/// B52 residual max turn rate in rads/frame
/// (`ConvertAngularVelocityInDegreesPerSecToRadsPerFrame`).
pub fn b52_max_turn_rate_rad_per_frame() -> f32 {
    B52_LOCOMOTOR_TURN_RATE * (std::f32::consts::PI / 180.0) / DELIVER_PAYLOAD_LOGIC_FPS
}

/// B52 residual calcMinTurnRadius (dist).
pub fn b52_min_turn_radius_residual() -> f32 {
    calc_min_turn_radius_residual(b52_max_speed_per_frame(), b52_max_turn_rate_rad_per_frame())
}

/// C++ ConsiderNewApproach min re-approach distance (`radius × DIST_FUDGE`).
pub fn b52_min_reapproach_dist_residual() -> f32 {
    b52_min_turn_radius_residual() * CONSIDER_NEW_APPROACH_DIST_FUDGE
}

/// C++ RecoverFromOffMap re-entry delay frames (`ceil(radius / maxSpeed)`).
pub fn b52_recover_off_map_frames_residual() -> u32 {
    let t = b52_min_turn_radius_residual() / b52_max_speed_per_frame().max(0.0001);
    t.ceil() as u32
}

/// Default residual map extent off-map check.
pub fn is_off_map_default_residual(pos: Vec3) -> bool {
    is_off_map_residual(
        pos,
        RESIDUAL_MAP_EXTENT_MIN_X,
        RESIDUAL_MAP_EXTENT_MIN_Z,
        RESIDUAL_MAP_EXTENT_MAX_X,
        RESIDUAL_MAP_EXTENT_MAX_Z,
    )
}

/// C++ ConsiderNewApproach re-approach point residual (`pos + dir * minReApproachDist`).
pub fn reapproach_point_residual(pos: Vec3, dir_x: f32, dir_z: f32, min_dist: f32) -> Vec3 {
    let len = (dir_x * dir_x + dir_z * dir_z).sqrt();
    let (ux, uz) = if len > 0.001 {
        (dir_x / len, dir_z / len)
    } else {
        (1.0, 0.0)
    };
    Vec3::new(pos.x + ux * min_dist, pos.y, pos.z + uz * min_dist)
}

/// Host residual DeliverPayloadAIUpdate flight phase presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostCargoPlaneFlightPhase {
    EdgeSpawn,
    Approaching,
    InDeliveryBand,
    DoorOpening,
    Delivering,
    /// C++ ConsiderNewApproachState residual (turn-radius fly-out then re-approach).
    ConsideringNewApproach,
    /// C++ RecoverFromOffMapState residual (hide + turn-radius delay + edge re-entry).
    RecoveringFromOffMap,
    /// C++ HeadOffMapState residual (fly straight until off-map).
    Departing,
    Complete,
}

/// Host residual AmericaJetCargoPlane flight presentation state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostCargoPlaneFlight {
    pub mission_id: u32,
    pub transport_template: String,
    pub model_name: String,
    pub door_model_name: String,
    pub exit_bone: String,
    pub phase: HostCargoPlaneFlightPhase,
    pub edge_spawn_pos: Vec3,
    pub current_pos: Vec3,
    pub target_pos: Vec3,
    pub preferred_height: f32,
    pub speed_per_frame: f32,
    pub delivery_distance: f32,
    pub pre_open_distance: f32,
    pub max_attempts: u32,
    /// Initial approach starts at 0; each ConsiderNewApproach increments (C++ m_numberEntriesToState).
    pub reapproach_count: u32,
    pub approach_attempt: u32,
    pub previous_distance: f32,
    pub start_at_preferred_height: bool,
    pub start_at_max_speed: bool,
    pub door_open: bool,
    pub door_condition: String,
    pub exit_pitch_rate: f32,
    /// Unit direction residual (XZ) for fly-through / re-approach / head-off-map.
    pub dir_x: f32,
    pub dir_z: f32,
    /// ConsiderNewApproach fly-out waypoint residual.
    pub reapproach_pos: Vec3,
    /// RecoverFromOffMap frames remaining residual.
    pub recover_frames_left: u32,
    /// C++ unRegisterObject / drawable hidden residual during off-map recover.
    pub hidden: bool,
    /// C++ friend_setAcceptingCommands(false) residual once HeadOffMap starts.
    pub accepting_commands: bool,
}

impl HostCargoPlaneFlight {
    pub fn new_supply_drop(mission_id: u32, target: Vec3) -> Self {
        let edge = create_at_edge_spawn_residual(target);
        let dist = horizontal_distance_xz(edge, target);
        let dx = target.x - edge.x;
        let dz = target.z - edge.z;
        let dlen = (dx * dx + dz * dz).sqrt().max(0.001);
        Self {
            mission_id,
            transport_template: SUPPLY_DROP_CARGO_TRANSPORT.to_string(),
            model_name: CARGO_PLANE_MODEL_NAME.to_string(),
            door_model_name: CARGO_PLANE_DOOR_MODEL_NAME.to_string(),
            exit_bone: CARGO_PLANE_EXIT_BONE.to_string(),
            phase: HostCargoPlaneFlightPhase::EdgeSpawn,
            edge_spawn_pos: edge,
            current_pos: edge,
            target_pos: target,
            preferred_height: CARGO_PLANE_PREFERRED_HEIGHT,
            speed_per_frame: if SUPPLY_DROP_START_AT_MAX_SPEED {
                B52_SPEED_PER_FRAME
            } else {
                B52_LOCOMOTOR_MIN_SPEED / DELIVER_PAYLOAD_LOGIC_FPS
            },
            delivery_distance: SUPPLY_DROP_DELIVERY_DISTANCE,
            pre_open_distance: SUPPLY_DROP_PRE_OPEN_DISTANCE,
            max_attempts: SUPPLY_DROP_MAX_ATTEMPTS,
            reapproach_count: 0,
            approach_attempt: 1,
            previous_distance: dist,
            start_at_preferred_height: SUPPLY_DROP_START_AT_PREFERRED_HEIGHT,
            start_at_max_speed: SUPPLY_DROP_START_AT_MAX_SPEED,
            door_open: false,
            door_condition: String::new(),
            exit_pitch_rate: CARGO_PLANE_EXIT_PITCH_RATE,
            dir_x: dx / dlen,
            dir_z: dz / dlen,
            reapproach_pos: edge,
            recover_frames_left: 0,
            hidden: false,
            accepting_commands: true,
        }
    }

    pub fn min_turn_radius(&self) -> f32 {
        // Prefer residual B52 constants (host flight uses B52 max speed residual).
        b52_min_turn_radius_residual()
    }

    pub fn min_reapproach_dist(&self) -> f32 {
        self.min_turn_radius() * CONSIDER_NEW_APPROACH_DIST_FUDGE
    }

    /// Enter ConsiderNewApproach residual (or HeadOffMap when MaxAttempts exceeded).
    ///
    /// Returns true when a re-approach was scheduled; false when giving up.
    pub fn begin_new_approach(&mut self) -> bool {
        self.reapproach_count = self.reapproach_count.saturating_add(1);
        self.approach_attempt = self.reapproach_count.saturating_add(1);
        if self.reapproach_count > self.max_attempts {
            self.begin_head_off_map();
            return false;
        }
        self.reapproach_pos = reapproach_point_residual(
            self.current_pos,
            self.dir_x,
            self.dir_z,
            self.min_reapproach_dist(),
        );
        self.phase = HostCargoPlaneFlightPhase::ConsideringNewApproach;
        self.door_open = false;
        self.door_condition = CARGO_PLANE_DOOR_CLOSING_CONDITION.to_string();
        true
    }

    pub fn begin_head_off_map(&mut self) {
        self.phase = HostCargoPlaneFlightPhase::Departing;
        self.door_open = false;
        self.door_condition = CARGO_PLANE_DOOR_CLOSING_CONDITION.to_string();
        self.accepting_commands = false;
    }

    pub fn begin_recover_from_off_map(&mut self) {
        self.phase = HostCargoPlaneFlightPhase::RecoveringFromOffMap;
        self.recover_frames_left = b52_recover_off_map_frames_residual().max(1);
        self.hidden = true;
        self.door_open = false;
    }

    fn face_toward_target(&mut self) {
        let dx = self.target_pos.x - self.current_pos.x;
        let dz = self.target_pos.z - self.current_pos.z;
        let dlen = (dx * dx + dz * dz).sqrt();
        if dlen > 0.001 {
            self.dir_x = dx / dlen;
            self.dir_z = dz / dlen;
        }
    }

    #[cfg(test)]
    pub fn tick(&mut self, items_dropped: u32, payload_count: u32, mission_complete: bool) {
        self.tick_on_map(items_dropped, payload_count, mission_complete, None);
    }

    pub(super) fn tick_on_map(
        &mut self, items_dropped: u32, payload_count: u32, mission_complete: bool,
        map: Option<(Vec3, Vec3)>,
    ) {
        let outside = |pos| match map {
            Some((lo, hi)) => is_off_map_residual(pos, lo.x, lo.z, hi.x, hi.z),
            None => is_off_map_default_residual(pos),
        };
        if self.phase == HostCargoPlaneFlightPhase::Complete {
            return;
        }

        // HeadOffMap residual: fly straight until off map, then Complete.
        if self.phase == HostCargoPlaneFlightPhase::Departing {
            self.current_pos = tick_cargo_plane_heading(
                self.current_pos,
                self.dir_x,
                self.dir_z,
                self.preferred_height,
                self.speed_per_frame,
            );
            self.previous_distance = horizontal_distance_xz(self.current_pos, self.target_pos);
            self.accepting_commands = false;
            self.door_open = false;
            if self.door_condition.is_empty() {
                self.door_condition = CARGO_PLANE_DOOR_CLOSING_CONDITION.to_string();
            }
            if outside(self.current_pos) {
                self.phase = HostCargoPlaneFlightPhase::Complete;
            }
            return;
        }

        // RecoverFromOffMap residual: hide, wait turn-radius time, re-enter edge.
        if self.phase == HostCargoPlaneFlightPhase::RecoveringFromOffMap {
            if self.recover_frames_left > 0 {
                self.recover_frames_left -= 1;
            }
            if self.recover_frames_left == 0 {
                let edge = map.map_or_else(|| create_at_edge_spawn_residual(self.target_pos), |(lo, hi)| {
                    find_closest_edge_point_residual(self.target_pos, lo.x, lo.z, hi.x, hi.z, self.preferred_height)
                });
                self.current_pos = edge;
                self.hidden = false;
                self.face_toward_target();
                self.previous_distance = horizontal_distance_xz(self.current_pos, self.target_pos);
                self.phase = HostCargoPlaneFlightPhase::Approaching;
            }
            return;
        }

        // ConsiderNewApproach residual: fly to re-approach waypoint, then Approach.
        if self.phase == HostCargoPlaneFlightPhase::ConsideringNewApproach {
            let (next, _) = tick_cargo_plane_approach(
                self.current_pos,
                self.reapproach_pos,
                self.preferred_height,
                self.speed_per_frame,
            );
            // Update heading toward re-approach point.
            let dx = self.reapproach_pos.x - self.current_pos.x;
            let dz = self.reapproach_pos.z - self.current_pos.z;
            let dlen = (dx * dx + dz * dz).sqrt();
            if dlen > 0.001 {
                self.dir_x = dx / dlen;
                self.dir_z = dz / dlen;
            }
            self.current_pos = next;
            if outside(self.current_pos) {
                self.begin_recover_from_off_map();
                return;
            }
            let rem = horizontal_distance_xz(self.current_pos, self.reapproach_pos);
            if rem <= self.speed_per_frame.max(1.0) {
                self.face_toward_target();
                self.previous_distance = horizontal_distance_xz(self.current_pos, self.target_pos);
                self.phase = HostCargoPlaneFlightPhase::Approaching;
            }
            return;
        }

        if self.phase == HostCargoPlaneFlightPhase::EdgeSpawn {
            self.phase = HostCargoPlaneFlightPhase::Approaching;
            self.face_toward_target();
        }

        let was_delivery = matches!(
            self.phase,
            HostCargoPlaneFlightPhase::InDeliveryBand
                | HostCargoPlaneFlightPhase::DoorOpening
                | HostCargoPlaneFlightPhase::Delivering
        );

        // Approach homes toward target; delivery phases fly through on heading
        // (C++ keeps moving past target while dropping).
        let (next, dist) = if was_delivery {
            let n = tick_cargo_plane_heading(
                self.current_pos,
                self.dir_x,
                self.dir_z,
                self.preferred_height,
                self.speed_per_frame,
            );
            let d = horizontal_distance_xz(n, self.target_pos);
            (n, d)
        } else {
            // Keep dir aligned to target during approach.
            self.face_toward_target();
            tick_cargo_plane_approach(
                self.current_pos,
                self.target_pos,
                self.preferred_height,
                self.speed_per_frame,
            )
        };
        let prev = self.previous_distance;
        self.current_pos = next;
        let close = is_close_enough_to_target_residual(
            dist,
            prev,
            self.delivery_distance,
            self.pre_open_distance,
        );
        self.previous_distance = dist;

        // Left delivery band with incomplete payload → re-approach residual.
        if was_delivery
            && !close
            && payload_count > 0
            && items_dropped < payload_count
            && !mission_complete
        {
            let _ = self.begin_new_approach();
            return;
        }

        if items_dropped > 0 && payload_count > 0 && items_dropped < payload_count {
            self.phase = HostCargoPlaneFlightPhase::Delivering;
            self.door_open = true;
            self.door_condition = CARGO_PLANE_DOOR_OPENING_CONDITION.to_string();
        } else if (items_dropped > 0 && payload_count > 0 && items_dropped >= payload_count)
            || mission_complete
        {
            self.begin_head_off_map();
            if mission_complete {
                // A finished drop still leaves a live aircraft until it crosses the rim.
                if outside(self.current_pos) {
                    self.phase = HostCargoPlaneFlightPhase::Complete;
                }
            }
        } else if close {
            if self.phase == HostCargoPlaneFlightPhase::Approaching
                || self.phase == HostCargoPlaneFlightPhase::EdgeSpawn
            {
                self.phase = HostCargoPlaneFlightPhase::InDeliveryBand;
            }
            if !self.door_open
                && matches!(
                    self.phase,
                    HostCargoPlaneFlightPhase::InDeliveryBand
                        | HostCargoPlaneFlightPhase::DoorOpening
                        | HostCargoPlaneFlightPhase::Delivering
                )
            {
                self.phase = HostCargoPlaneFlightPhase::DoorOpening;
                self.door_open = true;
                self.door_condition = CARGO_PLANE_DOOR_OPENING_CONDITION.to_string();
            }
        }

        if mission_complete && self.phase != HostCargoPlaneFlightPhase::Complete {
            // Prefer HeadOffMap residual over instant Complete when still on map.
            if self.phase != HostCargoPlaneFlightPhase::Departing {
                self.begin_head_off_map();
            }
            if is_off_map_default_residual(self.current_pos) {
                self.phase = HostCargoPlaneFlightPhase::Complete;
            }
        }
    }
}
