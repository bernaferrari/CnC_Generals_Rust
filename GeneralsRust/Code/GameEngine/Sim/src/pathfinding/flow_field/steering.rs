//! Deterministic local crowd steering with separation, CPA avoidance, and wall-slide clamping.

use std::collections::BTreeMap;

use glam::Vec2;

use super::cost_map::CostField;
use super::field::{FlowField, TurnLookahead};
use super::step_allowed;

/// Kinematic state of a unit participating in crowd steering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrowdUnitState {
    pub id: u32,
    pub pos: Vec2,
    pub vel: Vec2,
    pub radius: f32,
    pub max_speed: f32,
}

/// Tunable parameters for deterministic crowd steering and collision avoidance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteeringConfig {
    pub neighbor_radius: f32,
    pub max_neighbors: usize,
    pub flow_weight: f32,
    pub separation_weight: f32,
    pub avoidance_weight: f32,
    pub lookahead_dist: f32,
    pub arrival_radius: f32,
    pub dt: f32,
}

impl Default for SteeringConfig {
    fn default() -> Self {
        Self {
            neighbor_radius: 16.0,
            max_neighbors: 12,
            flow_weight: 1.0,
            separation_weight: 1.6,
            avoidance_weight: 1.2,
            lookahead_dist: 24.0,
            arrival_radius: 1.5,
            dt: 1.0 / 30.0,
        }
    }
}

/// Deterministic steering output for one unit simulation step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteeringOutput {
    pub unit_id: u32,
    pub desired_vel: Vec2,
    pub next_pos: Vec2,
    pub lookahead: TurnLookahead,
    pub neighbor_count: usize,
    pub wall_clamped: bool,
}

#[inline]
fn sanitize_vec2(v: Vec2, fallback: Vec2) -> Vec2 {
    if v.is_finite() { v } else { fallback }
}

#[inline]
fn bucket_coord(pos: Vec2, bucket_size: f32) -> (i32, i32) {
    (
        (pos.x / bucket_size).floor() as i32,
        (pos.y / bucket_size).floor() as i32,
    )
}

/// Steers a single crowd unit using the shared flow field, turn lookahead, bounded
/// pairwise separation and relative-velocity avoidance, and walkability slide clamping.
pub fn steer_crowd_unit(
    unit: &CrowdUnitState,
    neighbors: &[CrowdUnitState],
    field: &FlowField,
    grid: &impl CostField,
    goal_override: Option<Vec2>,
    config: &SteeringConfig,
) -> SteeringOutput {
    let dt = config.dt.max(0.0);
    let max_speed = unit.max_speed.max(0.0);
    let lookahead = field.sample_lookahead_turn(grid, unit.pos, max_speed, config.lookahead_dist);

    let flow_vel = compute_flow_velocity(unit, grid, goal_override, &lookahead, max_speed, config);

    let search_r = config.neighbor_radius.max(unit.radius * 2.5).max(0.0);
    let search_r_sq = search_r * search_r;

    let mut candidates: Vec<(f32, u32, usize)> = Vec::new();
    for (idx, other) in neighbors.iter().enumerate() {
        if other.id == unit.id {
            continue;
        }
        let d_sq = (other.pos - unit.pos).length_squared();
        if d_sq.is_finite() && d_sq <= search_r_sq {
            candidates.push((d_sq, other.id, idx));
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    candidates.truncate(config.max_neighbors);

    let (sep_force, avoid_force) =
        compute_neighbor_forces(unit, neighbors, &candidates, flow_vel, max_speed);

    let mut desired = sanitize_vec2(
        flow_vel * config.flow_weight
            + sep_force * config.separation_weight
            + avoid_force * config.avoidance_weight,
        Vec2::ZERO,
    );
    let desired_len = desired.length();
    if desired_len > max_speed && desired_len > 0.0 {
        desired *= max_speed / desired_len;
    }

    // Hard walkability slide clamping prevents clipping into walls or cutting corners.
    let (next_pos, actual_vel, wall_clamped) = clamp_move_with_slide(grid, unit.pos, desired, dt);

    SteeringOutput {
        unit_id: unit.id,
        desired_vel: sanitize_vec2(actual_vel, Vec2::ZERO),
        next_pos: sanitize_vec2(next_pos, unit.pos),
        lookahead,
        neighbor_count: candidates.len(),
        wall_clamped,
    }
}

fn compute_flow_velocity(
    unit: &CrowdUnitState,
    grid: &impl CostField,
    goal_override: Option<Vec2>,
    lookahead: &TurnLookahead,
    max_speed: f32,
    config: &SteeringConfig,
) -> Vec2 {
    let raw = match goal_override {
        Some(target) => {
            let to_target = target - unit.pos;
            let dist = to_target.length();
            if dist <= config.arrival_radius {
                Vec2::ZERO
            } else if dist <= grid.cell_size() * 2.5
                && direct_segment_passable(grid, unit.pos, target)
            {
                let speed_scale = (dist / (config.arrival_radius * 2.0).max(1.0)).clamp(0.25, 1.0);
                to_target.normalize_or_zero() * (max_speed * speed_scale)
            } else {
                lookahead.current_dir * (max_speed * lookahead.recommended_speed_scale)
            }
        }
        None => lookahead.current_dir * (max_speed * lookahead.recommended_speed_scale),
    };
    sanitize_vec2(raw, Vec2::ZERO)
}

fn compute_neighbor_forces(
    unit: &CrowdUnitState,
    neighbors: &[CrowdUnitState],
    candidates: &[(f32, u32, usize)],
    flow_vel: Vec2,
    max_speed: f32,
) -> (Vec2, Vec2) {
    let mut sep_force = Vec2::ZERO;
    let mut avoid_force = Vec2::ZERO;

    for &(dist_sq, _, idx) in candidates {
        let other = &neighbors[idx];
        let delta = unit.pos - other.pos;
        let dist = dist_sq.sqrt();
        let min_sep = (unit.radius + other.radius).max(0.1);
        let soft_sep = min_sep * 1.5;

        // Separation force (with deterministic ID-based symmetry breaking on exact overlap).
        if dist < soft_sep {
            let push_dir = if dist <= 1e-4 {
                deterministic_pair_escape_dir(unit.id, other.id)
            } else {
                delta / dist
            };
            let urgency = if dist < min_sep {
                1.0 + (min_sep - dist) / min_sep
            } else {
                (soft_sep - dist) / (soft_sep - min_sep)
            };
            sep_force += push_dir * (max_speed * urgency);
        }

        // Relative-velocity closest-point-of-approach avoidance.
        let rel_pos = other.pos - unit.pos;
        let rel_vel = flow_vel - other.vel;
        let rel_vel_sq = rel_vel.length_squared();
        if rel_vel_sq > 1e-4 {
            let t_cpa = (rel_pos.dot(rel_vel) / rel_vel_sq).clamp(0.0, 1.5);
            let sep_at_cpa = rel_pos - rel_vel * t_cpa;
            let miss_dist = sep_at_cpa.length();
            if miss_dist < min_sep {
                let avoid_dir = if miss_dist <= 1e-4 {
                    let perp = Vec2::new(-rel_vel.y, rel_vel.x).normalize_or_zero();
                    let sign = if unit.id < other.id { 1.0 } else { -1.0 };
                    if perp == Vec2::ZERO {
                        deterministic_pair_escape_dir(unit.id, other.id)
                    } else {
                        perp * sign
                    }
                } else {
                    -(sep_at_cpa / miss_dist)
                };
                let weight = ((min_sep - miss_dist) / min_sep) / (t_cpa + 0.25);
                avoid_force += avoid_dir * (max_speed * weight);
            }
        }
    }

    (sep_force, avoid_force)
}

/// Steers a batch of crowd units deterministically using a local spatial grid bucket index,
/// returning outputs ordered by `unit_id`.
pub fn steer_crowd_batch(
    units: &[CrowdUnitState],
    field: &FlowField,
    grid: &impl CostField,
    goal_overrides: &BTreeMap<u32, Vec2>,
    config: &SteeringConfig,
) -> Vec<SteeringOutput> {
    if units.is_empty() {
        return Vec::new();
    }
    let mut sorted_units: Vec<CrowdUnitState> = units.to_vec();
    sorted_units.sort_by_key(|u| u.id);

    let max_r = sorted_units
        .iter()
        .fold(config.neighbor_radius, |acc, u| acc.max(u.radius * 2.5))
        .max(1.0);
    let mut buckets: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    for (idx, u) in sorted_units.iter().enumerate() {
        buckets
            .entry(bucket_coord(u.pos, max_r))
            .or_default()
            .push(idx);
    }

    let mut local_neighbors: Vec<CrowdUnitState> = Vec::new();
    let mut out = Vec::with_capacity(sorted_units.len());
    for u in &sorted_units {
        local_neighbors.clear();
        let (bx, by) = bucket_coord(u.pos, max_r);
        for dy in -1..=1 {
            for dx in -1..=1 {
                if let Some(list) = buckets.get(&(bx + dx, by + dy)) {
                    for &ni in list {
                        local_neighbors.push(sorted_units[ni]);
                    }
                }
            }
        }
        let goal_override = goal_overrides.get(&u.id).copied();
        out.push(steer_crowd_unit(
            u,
            &local_neighbors,
            field,
            grid,
            goal_override,
            config,
        ));
    }
    out
}

fn deterministic_pair_escape_dir(id_a: u32, id_b: u32) -> Vec2 {
    let lo = id_a.min(id_b);
    let hi = id_a.max(id_b);
    let hash = lo.wrapping_mul(2_654_435_761) ^ hi.wrapping_mul(2_246_822_519);
    let angle = (hash & 0xFFFF) as f32 / 65_536.0 * std::f32::consts::TAU;
    let dir = Vec2::new(angle.cos(), angle.sin()).normalize_or_zero();
    let sign = if id_a < id_b { 1.0 } else { -1.0 };
    if dir == Vec2::ZERO {
        Vec2::new(sign, 0.0)
    } else {
        dir * sign
    }
}

fn direct_segment_passable(grid: &impl CostField, from: Vec2, to: Vec2) -> bool {
    let dist = (to - from).length();
    let step = (grid.cell_size() * 0.5).max(0.25);
    let steps = (dist / step).ceil().max(1.0) as usize;
    let mut prev_cell = grid.world_to_cell(from);
    for i in 1..=steps {
        let p = from.lerp(to, i as f32 / steps as f32);
        let c = grid.world_to_cell(p);
        if !step_allowed(grid, prev_cell, c) {
            return false;
        }
        prev_cell = c;
    }
    true
}

fn clamp_move_with_slide(
    grid: &impl CostField,
    pos: Vec2,
    vel: Vec2,
    dt: f32,
) -> (Vec2, Vec2, bool) {
    if dt <= 0.0 || vel == Vec2::ZERO {
        return (pos, vel, false);
    }
    let from_cell = grid.world_to_cell(pos);
    let candidate = pos + vel * dt;
    if step_allowed(grid, from_cell, grid.world_to_cell(candidate)) {
        return (candidate, vel, false);
    }
    let slide_x = Vec2::new(candidate.x, pos.y);
    if step_allowed(grid, from_cell, grid.world_to_cell(slide_x)) {
        return (slide_x, (slide_x - pos) / dt, true);
    }
    let slide_y = Vec2::new(pos.x, candidate.y);
    if step_allowed(grid, from_cell, grid.world_to_cell(slide_y)) {
        return (slide_y, (slide_y - pos) / dt, true);
    }
    (pos, Vec2::ZERO, true)
}
