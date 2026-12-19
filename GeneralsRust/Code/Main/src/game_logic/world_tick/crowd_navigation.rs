//! Crowd navigation steering for Enhanced motion rules: shared flow-field
//! turn anticipation, narrow-passage compression, and deterministic
//! chokepoint priority. Pure decision helpers live here so they can be unit
//! tested without a live `GameLogic`; `street_traffic` supplies the lane
//! scan and applies the result to the frame's `TrafficPlan`. Classic mode
//! never enters this module.

use super::super::*;
use glam::{Vec2, Vec3};

/// Blend weight of the flow-field direction into the waypoint heading as a
/// function of remaining distance to the final slot. Fades to zero inside
/// 2.5 cells so units land exactly on their assigned slots.
pub(crate) fn flow_blend_weight(dist_to_slot: f32, cell_size: f32) -> f32 {
    let near = 2.5 * cell_size;
    ((dist_to_slot - near) / near).clamp(0.0, 1.0) * 0.3
}

/// Blend the waypoint heading with the flow direction; returns `None` when
/// the blend is degenerate (zero-length result), letting the caller keep
/// the waypoint heading.
pub(crate) fn blend_heading(waypoint: Vec2, flow: Vec2, weight: f32) -> Option<Vec2> {
    let blended = waypoint * (1.0 - weight) + flow * weight;
    if blended.length_squared() < 1e-6 {
        return None;
    }
    Some(blended.normalize())
}

/// Deterministic chokepoint priority decision. When entering or inside a
/// narrow passage (clearance <= 1) a unit must yield to a moving ally ahead
/// that is closer to the goal; ties break on object id so two units never
/// deadlock face-to-face. Returns the speed cap to apply, if any.
pub(crate) struct ChokepointPeer {
    pub id: u32,
    /// True when the peer is inside the priority range ahead of us.
    pub within_range: bool,
    /// Peer's flow cost to the shared goal (`None` = off-field).
    pub flow_cost: Option<f32>,
    /// Peer's current forward speed.
    pub speed: f32,
}

pub(crate) fn chokepoint_speed_cap(
    self_id: u32,
    self_cost: f32,
    max_speed: f32,
    peers: &[ChokepointPeer],
) -> Option<f32> {
    let mut cap: Option<f32> = None;
    for peer in peers {
        if !peer.within_range || peer.speed <= 0.1 {
            continue;
        }
        let peer_cost = peer.flow_cost.unwrap_or(f32::MAX);
        // Peer wins when strictly closer to the goal, or on an exact cost
        // tie when it carries the lower id (fully deterministic ordering).
        let peer_has_priority =
            peer_cost < self_cost - 1e-3 || ((peer_cost - self_cost).abs() <= 1e-3 && peer.id < self_id);
        if peer_has_priority {
            let yield_speed = (peer.speed * 0.9).min(max_speed * 0.55);
            cap = Some(cap.map_or(yield_speed, |c: f32| c.min(yield_speed)));
        }
    }
    cap
}

/// True when the unit is entering or traversing a narrow passage, based on
/// the clearance sampled at its position and two cells ahead.
pub(crate) fn in_narrow_passage(clearance_here: u8, clearance_ahead: u8) -> bool {
    clearance_here <= 1 || clearance_ahead <= 1
}

/// Project a desired avoidance offset perpendicular to the desired course
/// so separation never pushes a unit backward against its flow direction.
pub(crate) fn lateral_only(course: Vec3, offset: Vec3) -> Vec3 {
    let backward = offset.dot(course);
    if backward < 0.0 {
        offset - course * backward
    } else {
        offset
    }
}

impl GameLogic {
    /// Enhanced-mode flow-guided turn prediction blended into the march
    /// direction BEFORE traffic planning, so avoidance steering layers on
    /// top of the anticipated course instead of being overridden by it.
    /// Fades out inside 2.5 cells of the final slot; never returns a
    /// heading that runs into an impassable cell.
    pub(super) fn crowd_flow_direction(
        &self,
        o: &crate::game_logic::object::Object,
        current_pos: Vec3,
        waypoint: Vec3,
    ) -> Option<Vec3> {
        if !self.motion_rules.enhanced() {
            return None;
        }
        let goal_cell = o.crowd_flow_goal?;
        let surfaces = if o.locomotor_surfaces != 0 {
            o.locomotor_surfaces
        } else {
            generals_sim::pathfinding::SURFACE_GROUND
        };
        let flow = self.pathfinding_system.lookup_crowd_flow(
            goal_cell,
            surfaces,
            o.crusher_level > 0,
        )?;
        let pos_xz = Vec2::new(current_pos.x, current_pos.z);
        let cell = flow.cell_size.max(1.0);
        let slot = o
            .movement
            .target_position
            .or(o.movement.current_path_position())?;
        let dist = ((slot.x - current_pos.x).powi(2) + (slot.z - current_pos.z).powi(2)).sqrt();
        let weight = flow_blend_weight(dist, cell);
        if weight <= 0.0 {
            return None;
        }
        let vel = o.movement.velocity;
        let flow_dir = flow.predict_turn_direction(pos_xz, Vec2::new(vel.x, vel.z), 0.35)?;
        let waypoint_xz = Vec2::new(waypoint.x, waypoint.z);
        let blended = blend_heading(waypoint_xz, flow_dir, weight)?;
        let heading = Vec3::new(blended.x, 0.0, blended.y);
        let ahead = current_pos + heading * cell * 1.5;
        if self
            .pathfinding_system
            .grid
            .solid_contact(current_pos, ahead, false)
            .is_some()
        {
            return None;
        }
        Some(heading)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_weight_fades_out_near_slot() {
        let cell = 10.0;
        assert_eq!(flow_blend_weight(2.5 * cell, cell), 0.0);
        assert!(flow_blend_weight(3.5 * cell, cell) > 0.0);
        assert!((flow_blend_weight(5.0 * cell, cell) - 0.3).abs() < 1e-4);
        assert!(flow_blend_weight(20.0 * cell, cell) <= 0.3);
    }

    #[test]
    fn blend_heading_rejects_degenerate_opposite_vectors() {
        assert!(blend_heading(Vec2::X, -Vec2::X, 0.5).is_none());
        let h = blend_heading(Vec2::X, Vec2::Y, 0.5).expect("blend");
        assert!(h.x > 0.0 && h.y > 0.0);
    }

    #[test]
    fn chokepoint_yields_to_closer_peer_and_breaks_ties_by_id() {
        // Peer closer to goal: yield.
        let cap = chokepoint_speed_cap(
            7,
            100.0,
            30.0,
            &[ChokepointPeer { id: 3, within_range: true, flow_cost: Some(80.0), speed: 20.0 }],
        );
        assert!(cap.is_some(), "must yield to closer peer");
        // Peer farther from goal: no yield.
        let cap = chokepoint_speed_cap(
            7,
            100.0,
            30.0,
            &[ChokepointPeer { id: 3, within_range: true, flow_cost: Some(120.0), speed: 20.0 }],
        );
        assert!(cap.is_none());
        // Exact cost tie: lower id wins, so id=7 does not yield to id=3...
        let cap = chokepoint_speed_cap(
            7,
            100.0,
            30.0,
            &[ChokepointPeer { id: 3, within_range: true, flow_cost: Some(100.0), speed: 20.0 }],
        );
        assert!(cap.is_some(), "higher id yields on tie");
        // ...and id=3 does not yield to id=7.
        let cap = chokepoint_speed_cap(
            3,
            100.0,
            30.0,
            &[ChokepointPeer { id: 7, within_range: true, flow_cost: Some(100.0), speed: 20.0 }],
        );
        assert!(cap.is_none(), "lower id keeps priority on tie");
        // Stopped peer never holds the gate.
        let cap = chokepoint_speed_cap(
            7,
            100.0,
            30.0,
            &[ChokepointPeer { id: 3, within_range: true, flow_cost: Some(80.0), speed: 0.0 }],
        );
        assert!(cap.is_none());
    }

    #[test]
    fn narrow_passage_detection() {
        assert!(in_narrow_passage(1, 3));
        assert!(in_narrow_passage(3, 1));
        assert!(!in_narrow_passage(2, 2));
        assert!(in_narrow_passage(0, 4), "inside the wall gap itself");
    }

    #[test]
    fn lateral_projection_removes_backward_push() {
        let course = Vec3::X;
        let offset = Vec3::new(-2.0, 0.0, 1.0);
        let projected = lateral_only(course, offset);
        assert!(projected.x.abs() < 1e-5, "backward component removed");
        assert!((projected.z - 1.0).abs() < 1e-5);
        // Forward components are preserved untouched.
        let forward = lateral_only(course, Vec3::new(2.0, 0.0, 1.0));
        assert!((forward.x - 2.0).abs() < 1e-5);
    }
}
