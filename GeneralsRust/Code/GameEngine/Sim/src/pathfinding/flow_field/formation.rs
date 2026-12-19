//! Formation slot generation and deterministic cost-minimizing unit-to-slot assignment.

use glam::Vec2;

use crate::pathfinding::cell::GridCoord;

use super::UNREACHABLE_COST;
use super::cost_map::CostField;
use super::field::FlowField;

/// Maximum `max(units, slots)` solved with exact integer Hungarian assignment.
const HUNGARIAN_MAX_SIZE: usize = 96;
/// Neighbor window for deterministic 2-opt refinement on large crowds.
const LARGE_CROWD_TWO_OPT_WINDOW: usize = 64;
/// Maximum number of 2-opt refinement passes for large crowds.
const LARGE_CROWD_TWO_OPT_PASSES: usize = 4;

/// Unit input record for formation slot assignment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitRequest {
    pub id: u32,
    pub pos: Vec2,
}

/// Geometric layout pattern for destination formation slots.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FormationLayout {
    Grid { columns: usize },
    Wedge,
    Line,
    Arc { sweep_angle_rad: f32 },
}

/// A passable destination slot in a squad formation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormationSlot {
    pub index: usize,
    pub pos: Vec2,
    pub cell: GridCoord,
    pub facing: Vec2,
}

/// Deterministic assignment pairing a unit with a destination formation slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotAssignment {
    pub unit_id: u32,
    pub slot_index: usize,
    pub cost: u32,
    pub slot_cell: GridCoord,
}

/// Generates up to `count` deterministic, passable formation slots around `center`.
pub fn generate_formation_slots(
    grid: &impl CostField,
    center: Vec2,
    facing: Vec2,
    count: usize,
    spacing: f32,
    layout: FormationLayout,
) -> Vec<FormationSlot> {
    if count == 0 {
        return Vec::new();
    }
    let fwd = facing.normalize_or_zero();
    let fwd = if fwd == Vec2::ZERO { Vec2::X } else { fwd };
    let right = Vec2::new(fwd.y, -fwd.x);
    let step = spacing.max(0.5);

    let mut slots = Vec::with_capacity(count);
    let max_attempts = count.saturating_mul(16).saturating_add(256);

    for k in 0..max_attempts {
        if slots.len() >= count {
            break;
        }
        let local = layout_local_offset(layout, k, count, step);
        push_slot_if_passable(&mut slots, grid, center + fwd * local.x + right * local.y, fwd);
    }

    // Fallback deterministic ring expansion if the chosen pattern hit obstacles.
    if slots.len() < count {
        let max_ring = ((count as f32).sqrt().ceil() as i32) + 16;
        'rings: for ring in 1..=max_ring {
            for ry in -ring..=ring {
                for rx in -ring..=ring {
                    if rx.abs() != ring && ry.abs() != ring {
                        continue;
                    }
                    let pos = center + Vec2::new(rx as f32 * step, ry as f32 * step);
                    push_slot_if_passable(&mut slots, grid, pos, fwd);
                    if slots.len() >= count {
                        break 'rings;
                    }
                }
            }
        }
    }

    slots
}

#[inline]
fn push_slot_if_passable(
    slots: &mut Vec<FormationSlot>,
    grid: &impl CostField,
    pos: Vec2,
    facing: Vec2,
) {
    let cell = grid.world_to_cell(pos);
    if grid.is_passable(cell) {
        slots.push(FormationSlot {
            index: slots.len(),
            pos,
            cell,
            facing,
        });
    }
}

fn layout_local_offset(layout: FormationLayout, k: usize, total: usize, spacing: f32) -> Vec2 {
    match layout {
        FormationLayout::Grid { columns } => {
            let cols = columns.max(1);
            let row = k / cols;
            let col = k % cols;
            let half_cols = (cols as f32 - 1.0) * 0.5;
            let rows = total.div_ceil(cols);
            let half_rows = (rows as f32 - 1.0) * 0.5;
            Vec2::new(
                (half_rows - row as f32) * spacing,
                (col as f32 - half_cols) * spacing,
            )
        }
        FormationLayout::Wedge => {
            if k == 0 {
                return Vec2::ZERO;
            }
            let row = (k - 1) / 2 + 1;
            let side = if (k - 1).is_multiple_of(2) {
                -1.0
            } else {
                1.0
            };
            Vec2::new(-(row as f32) * spacing, side * row as f32 * spacing * 0.85)
        }
        FormationLayout::Line => {
            let half = (total.saturating_sub(1) as f32) * 0.5;
            let idx = if k < total {
                k as f32 - half
            } else {
                let extra = k - total;
                let row = extra / total.max(1) + 1;
                let col = extra % total.max(1);
                return Vec2::new(-(row as f32) * spacing, (col as f32 - half) * spacing);
            };
            Vec2::new(0.0, idx * spacing)
        }
        FormationLayout::Arc { sweep_angle_rad } => {
            let sweep = sweep_angle_rad.abs().clamp(0.1, std::f32::consts::TAU);
            let per_ring = total.max(1);
            let ring = k / per_ring;
            let slot_in_ring = k % per_ring;
            let base_radius = ((per_ring as f32 * spacing) / sweep).max(spacing * 1.5);
            let radius = base_radius + ring as f32 * spacing;
            let frac = if per_ring <= 1 {
                0.5
            } else {
                slot_in_ring as f32 / (per_ring - 1) as f32
            };
            let angle = (frac - 0.5) * sweep;
            Vec2::new((angle.cos() - 1.0) * radius, angle.sin() * radius)
        }
    }
}

/// Deterministic integer square root for exact quantized cost calculation.
fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

pub(super) fn quantized_pair_cost(
    unit: &UnitRequest,
    slot: &FormationSlot,
    field: Option<&FlowField>,
) -> u64 {
    let ux = (unit.pos.x as f64 * 16.0).round() as i128;
    let uy = (unit.pos.y as f64 * 16.0).round() as i128;
    let sx = (slot.pos.x as f64 * 16.0).round() as i128;
    let sy = (slot.pos.y as f64 * 16.0).round() as i128;
    let dx = ux.abs_diff(sx);
    let dy = uy.abs_diff(sy);
    let dist_q = isqrt_u128(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))) as u64;

    if let Some(f) = field {
        let u_int = f.integration_cost(f.world_to_cell(unit.pos));
        let s_int = f.integration_cost(slot.cell);
        if u_int == UNREACHABLE_COST || s_int == UNREACHABLE_COST {
            return dist_q.saturating_add(UNREACHABLE_COST as u64 / 4);
        }
        return dist_q.saturating_add(u_int.abs_diff(s_int) as u64);
    }
    dist_q
}

/// Assigns `units` to `slots` minimizing travel cost with deterministic `id` tie-breaking.
///
/// Uses exact integer Hungarian assignment for small/medium squads (`max(N, M) <= 96`)
/// and deterministic centroid-aligned axis pairing followed by bounded 2-opt swap
/// refinement for large crowds (e.g. 1,024+ units).
///
/// Returns assignments sorted by `unit_id`.
pub fn assign_formation_slots(
    units: &[UnitRequest],
    slots: &[FormationSlot],
    field: Option<&FlowField>,
) -> Vec<SlotAssignment> {
    if units.is_empty() || slots.is_empty() {
        return Vec::new();
    }

    let mut sorted_units: Vec<UnitRequest> = units.to_vec();
    sorted_units.sort_by_key(|u| u.id);
    let mut sorted_slots: Vec<FormationSlot> = slots.to_vec();
    sorted_slots.sort_by_key(|s| s.index);

    let pairs = if sorted_units.len().max(sorted_slots.len()) <= HUNGARIAN_MAX_SIZE {
        hungarian_assign(&sorted_units, &sorted_slots, field)
    } else {
        large_crowd_assign(&sorted_units, &sorted_slots, field)
    };

    let mut out: Vec<SlotAssignment> = pairs
        .into_iter()
        .map(|(ui, si)| {
            let u = &sorted_units[ui];
            let s = &sorted_slots[si];
            let cost = quantized_pair_cost(u, s, field).min(u32::MAX as u64) as u32;
            SlotAssignment {
                unit_id: u.id,
                slot_index: s.index,
                cost,
                slot_cell: s.cell,
            }
        })
        .collect();
    out.sort_by_key(|a| a.unit_id);
    out
}

fn hungarian_assign(
    units: &[UnitRequest],
    slots: &[FormationSlot],
    field: Option<&FlowField>,
) -> Vec<(usize, usize)> {
    let n = units.len();
    let m = slots.len();
    let transposed = n > m;
    let (rows, cols) = if transposed { (m, n) } else { (n, m) };

    let cost_at = |r: usize, c: usize| -> i128 {
        let (ui, si) = if transposed { (c, r) } else { (r, c) };
        quantized_pair_cost(&units[ui], &slots[si], field) as i128
    };

    let mut u = vec![0i128; rows + 1];
    let mut v = vec![0i128; cols + 1];
    let mut p = vec![0usize; cols + 1];
    let mut way = vec![0usize; cols + 1];

    for i in 1..=rows {
        p[0] = i;
        let mut j0 = 0usize;
        let mut minv = vec![i128::MAX; cols + 1];
        let mut used = vec![false; cols + 1];

        loop {
            used[j0] = true;
            let i0 = p[j0];
            let mut delta = i128::MAX;
            let mut j1 = 0usize;
            for j in 1..=cols {
                if !used[j] {
                    let cur = cost_at(i0 - 1, j - 1)
                        .saturating_sub(u[i0])
                        .saturating_sub(v[j]);
                    if cur < minv[j] {
                        minv[j] = cur;
                        way[j] = j0;
                    }
                    if minv[j] < delta {
                        delta = minv[j];
                        j1 = j;
                    }
                }
            }
            if j1 == 0 {
                break;
            }
            for j in 0..=cols {
                if used[j] {
                    u[p[j]] = u[p[j]].saturating_add(delta);
                    v[j] = v[j].saturating_sub(delta);
                } else {
                    minv[j] = minv[j].saturating_sub(delta);
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }

        loop {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }

    let mut pairs = Vec::with_capacity(rows);
    for (j, &row_1based) in p.iter().enumerate().skip(1) {
        if row_1based == 0 {
            continue;
        }
        let (r, c) = (row_1based - 1, j - 1);
        pairs.push(if transposed { (c, r) } else { (r, c) });
    }
    pairs
}

fn bounds_2d(pts: impl Iterator<Item = Vec2>) -> (Vec2, Vec2) {
    let mut lo = Vec2::splat(f32::MAX);
    let mut hi = Vec2::splat(f32::MIN);
    for p in pts {
        lo = lo.min(p);
        hi = hi.max(p);
    }
    (lo, hi)
}

fn large_crowd_assign(
    units: &[UnitRequest],
    slots: &[FormationSlot],
    field: Option<&FlowField>,
) -> Vec<(usize, usize)> {
    let unit_centroid = units.iter().fold(Vec2::ZERO, |acc, u| acc + u.pos) / units.len() as f32;
    let slot_centroid = slots.iter().fold(Vec2::ZERO, |acc, s| acc + s.pos) / slots.len() as f32;

    let (s_min, s_max) = bounds_2d(slots.iter().map(|s| s.pos));
    let (u_min, u_max) = bounds_2d(units.iter().map(|u| u.pos));
    let s_extent = s_max - s_min;
    let u_extent = u_max - u_min;
    let y_major = s_extent.y >= s_extent.x;
    let (u_span_major, s_span_major) = if y_major {
        (u_extent.y, s_extent.y)
    } else {
        (u_extent.x, s_extent.x)
    };
    let bands = ((units.len().min(slots.len()) as f32).sqrt().ceil() as i64).max(1);

    let key_for = |offset: Vec2, tie: u64, span_major: f32| -> (i64, i64, u64) {
        let (major, minor) = if y_major {
            (offset.y, offset.x)
        } else {
            (offset.x, offset.y)
        };
        let norm_major = if span_major > f32::EPSILON {
            (major / span_major + 0.5).clamp(0.0, 0.999_999)
        } else {
            0.0
        };
        let band = (norm_major * bands as f32) as i64;
        let minor_q = (minor as f64 * 16.0).round() as i64;
        (band, minor_q, tie)
    };

    let mut unit_order: Vec<usize> = (0..units.len()).collect();
    unit_order.sort_by_key(|&i| key_for(units[i].pos - unit_centroid, units[i].id as u64, u_span_major));

    let mut slot_order: Vec<usize> = (0..slots.len()).collect();
    slot_order.sort_by_key(|&i| key_for(slots[i].pos - slot_centroid, slots[i].index as u64, s_span_major));

    let count = unit_order.len().min(slot_order.len());
    let mut pairs: Vec<(usize, usize)> = (0..count)
        .map(|k| (unit_order[k], slot_order[k]))
        .collect();

    // Deterministic bounded 2-opt pass eliminates local crossings and lowers total cost.
    let window = LARGE_CROWD_TWO_OPT_WINDOW.min(count);
    for _pass in 0..LARGE_CROWD_TWO_OPT_PASSES {
        let mut swapped = false;
        for i in 0..count {
            let end = (i + window).min(count);
            for j in (i + 1)..end {
                let (ui, si) = pairs[i];
                let (uj, sj) = pairs[j];
                let cur = quantized_pair_cost(&units[ui], &slots[si], field)
                    .saturating_add(quantized_pair_cost(&units[uj], &slots[sj], field));
                let alt = quantized_pair_cost(&units[ui], &slots[sj], field)
                    .saturating_add(quantized_pair_cost(&units[uj], &slots[si], field));
                if alt < cur {
                    pairs[i].1 = sj;
                    pairs[j].1 = si;
                    swapped = true;
                }
            }
        }
        if !swapped {
            break;
        }
    }
    pairs
}
