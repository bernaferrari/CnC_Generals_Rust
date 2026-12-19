//! Data-oriented, contiguous Struct-of-Arrays (SoA) hot component storage.
//!
//! Each row index corresponds directly to a slot in [`super::ObjectRoster`],
//! allowing spatial queries, kinematics batches, and team aggregates to scan
//! tightly packed parallel arrays without chasing heap-allocated `Box<T>`
//! object pointers or hashing dense object IDs.

use bitflags::bitflags;
use generals_game_domain::ObjectId;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Sentinel stored in `slot_to_active` when a slot is not occupied.
const INVALID_ACTIVE_INDEX: u32 = u32::MAX;

bitflags! {
    /// Hot per-object flags packed into a `u32` for branch-tight batch filtering.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
    pub struct ObjectHotFlags: u32 {
        const ALIVE = 1 << 0;
        const SELECTABLE = 1 << 1;
        const MOBILE = 1 << 2;
        const AIRBORNE = 1 << 3;
        const STEALTHED = 1 << 4;
        const HIDDEN = 1 << 5;
        const BUILDING = 1 << 6;
        const PROJECTILE = 1 << 7;
        const DISABLED = 1 << 8;
    }
}

/// Plain-data snapshot used to publish hot component state into [`ObjectHotTable`].
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ObjectHotSnapshot {
    pub position: Vec3,
    pub velocity: Vec3,
    pub orientation: f32,
    pub health: f32,
    pub max_health: f32,
    pub radius: f32,
    pub team: u8,
    pub layer: u8,
    pub flags: ObjectHotFlags,
}

#[inline]
fn is_valid_xz_query(origin: Vec3, radius: f32) -> bool {
    radius >= 0.0 && origin.x.is_finite() && origin.z.is_finite()
}

#[inline]
fn matches_flags(flags: u32, required: u32, excluded: u32) -> bool {
    (flags & required) == required && (flags & excluded) == 0
}

#[inline]
fn dist_sq_xz(point: Vec3, x: f32, z: f32) -> f32 {
    let dx = point.x - x;
    let dz = point.z - z;
    dx * dx + dz * dz
}

/// Contiguous parallel arrays of hot object state indexed directly by roster slot.
///
/// Inactive slots remain in place when removed so live slot indices never shift.
/// `dense_active_slots` tracks occupied slot indices in O(1) via swap-remove and
/// the parallel `slot_to_active` reverse index (zero hashing).
#[derive(Debug, Clone, Default)]
pub struct ObjectHotTable {
    ids: Vec<ObjectId>,
    alive_mask: Vec<bool>,
    positions: Vec<Vec3>,
    velocities: Vec<Vec3>,
    orientations: Vec<f32>,
    health: Vec<f32>,
    max_health: Vec<f32>,
    radii: Vec<f32>,
    teams: Vec<u8>,
    layers: Vec<u8>,
    flags: Vec<u32>,
    generation: Vec<u32>,
    dense_active_slots: Vec<u32>,
    slot_to_active: Vec<u32>,
}

impl ObjectHotTable {
    /// Create an empty hot component table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create an empty hot component table with preallocated slot capacity.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            ids: Vec::with_capacity(capacity),
            alive_mask: Vec::with_capacity(capacity),
            positions: Vec::with_capacity(capacity),
            velocities: Vec::with_capacity(capacity),
            orientations: Vec::with_capacity(capacity),
            health: Vec::with_capacity(capacity),
            max_health: Vec::with_capacity(capacity),
            radii: Vec::with_capacity(capacity),
            teams: Vec::with_capacity(capacity),
            layers: Vec::with_capacity(capacity),
            flags: Vec::with_capacity(capacity),
            generation: Vec::with_capacity(capacity),
            dense_active_slots: Vec::with_capacity(capacity),
            slot_to_active: Vec::with_capacity(capacity),
        }
    }

    /// Total number of slots allocated in the parallel arrays (including free holes).
    #[inline]
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Returns `true` when no slots have been allocated.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Number of currently occupied (active) slots.
    #[inline]
    pub fn active_count(&self) -> usize {
        self.dense_active_slots.len()
    }

    /// Compact list of currently occupied slot indices.
    ///
    /// Order is unspecified across removals because deactivation uses swap-remove.
    #[inline]
    pub fn active_slots(&self) -> &[u32] {
        &self.dense_active_slots
    }

    /// Returns `true` if `slot` is in bounds and currently occupied.
    #[inline]
    pub fn is_slot_active(&self, slot: usize) -> bool {
        self.alive_mask.get(slot).copied().unwrap_or(false)
    }

    /// Returns the object ID stored in `slot` if occupied.
    #[inline]
    pub fn slot_id(&self, slot: usize) -> Option<ObjectId> {
        self.is_slot_active(slot).then(|| self.ids[slot])
    }

    /// Returns the slot reuse generation counter for `slot`, if allocated.
    #[inline]
    pub fn slot_generation(&self, slot: usize) -> Option<u32> {
        self.generation.get(slot).copied()
    }

    /// Reconstruct a snapshot from `slot` if occupied.
    #[inline]
    pub fn slot_snapshot(&self, slot: usize) -> Option<ObjectHotSnapshot> {
        self.is_slot_active(slot).then(|| ObjectHotSnapshot {
            position: self.positions[slot],
            velocity: self.velocities[slot],
            orientation: self.orientations[slot],
            health: self.health[slot],
            max_health: self.max_health[slot],
            radius: self.radii[slot],
            team: self.teams[slot],
            layer: self.layers[slot],
            flags: ObjectHotFlags::from_bits_retain(self.flags[slot]),
        })
    }

    #[inline]
    pub fn ids(&self) -> &[ObjectId] {
        &self.ids
    }

    #[inline]
    pub fn alive_mask(&self) -> &[bool] {
        &self.alive_mask
    }

    #[inline]
    pub fn positions(&self) -> &[Vec3] {
        &self.positions
    }

    #[inline]
    pub fn velocities(&self) -> &[Vec3] {
        &self.velocities
    }

    #[inline]
    pub fn orientations(&self) -> &[f32] {
        &self.orientations
    }

    #[inline]
    pub fn health(&self) -> &[f32] {
        &self.health
    }

    #[inline]
    pub fn max_health(&self) -> &[f32] {
        &self.max_health
    }

    #[inline]
    pub fn radii(&self) -> &[f32] {
        &self.radii
    }

    #[inline]
    pub fn teams(&self) -> &[u8] {
        &self.teams
    }

    #[inline]
    pub fn layers(&self) -> &[u8] {
        &self.layers
    }

    #[inline]
    pub fn flags(&self) -> &[u32] {
        &self.flags
    }

    #[inline]
    pub fn generations(&self) -> &[u32] {
        &self.generation
    }

    fn ensure_slot(&mut self, slot: usize) {
        assert!(
            slot < INVALID_ACTIVE_INDEX as usize,
            "ObjectHotTable slot index exceeds u32 capacity"
        );
        if slot >= self.ids.len() {
            let new_len = slot + 1;
            self.ids.resize(new_len, ObjectId(0));
            self.alive_mask.resize(new_len, false);
            self.positions.resize(new_len, Vec3::ZERO);
            self.velocities.resize(new_len, Vec3::ZERO);
            self.orientations.resize(new_len, 0.0);
            self.health.resize(new_len, 0.0);
            self.max_health.resize(new_len, 0.0);
            self.radii.resize(new_len, 0.0);
            self.teams.resize(new_len, 0);
            self.layers.resize(new_len, 0);
            self.flags.resize(new_len, 0);
            self.generation.resize(new_len, 0);
            self.slot_to_active.resize(new_len, INVALID_ACTIVE_INDEX);
        }
    }

    /// Write `snap` into `slot` for `id`, growing parallel arrays as needed.
    ///
    /// Increments `generation[slot]` when an inactive slot becomes occupied or
    /// when an occupied slot is reassigned to a different [`ObjectId`]. Updating
    /// the same live `(slot, id)` leaves its generation unchanged.
    pub fn sync_slot(&mut self, slot: usize, id: ObjectId, snap: ObjectHotSnapshot) {
        self.ensure_slot(slot);
        let was_active = self.alive_mask[slot];
        if !was_active || self.ids[slot] != id {
            self.generation[slot] = self.generation[slot].wrapping_add(1);
        }
        if !was_active {
            let active_idx = self.dense_active_slots.len();
            assert!(
                active_idx < INVALID_ACTIVE_INDEX as usize,
                "ObjectHotTable active count exceeds u32 capacity"
            );
            self.dense_active_slots.push(slot as u32);
            self.slot_to_active[slot] = active_idx as u32;
        }
        self.ids[slot] = id;
        self.alive_mask[slot] = true;
        self.positions[slot] = snap.position;
        self.velocities[slot] = snap.velocity;
        self.orientations[slot] = snap.orientation;
        self.health[slot] = snap.health;
        self.max_health[slot] = snap.max_health;
        self.radii[slot] = snap.radius;
        self.teams[slot] = snap.team;
        self.layers[slot] = snap.layer;
        self.flags[slot] = snap.flags.bits();
    }

    /// Clear `slot` in place without shifting any other slot indices.
    ///
    /// Calling this on an inactive or out-of-bounds slot is a no-op.
    pub fn remove_slot(&mut self, slot: usize) {
        if slot >= self.ids.len() || !self.alive_mask[slot] {
            return;
        }
        let active_idx = self.slot_to_active[slot] as usize;
        self.dense_active_slots.swap_remove(active_idx);
        if active_idx < self.dense_active_slots.len() {
            let moved_slot = self.dense_active_slots[active_idx] as usize;
            self.slot_to_active[moved_slot] = active_idx as u32;
        }
        self.slot_to_active[slot] = INVALID_ACTIVE_INDEX;
        self.ids[slot] = ObjectId(0);
        self.alive_mask[slot] = false;
        self.positions[slot] = Vec3::ZERO;
        self.velocities[slot] = Vec3::ZERO;
        self.orientations[slot] = 0.0;
        self.health[slot] = 0.0;
        self.max_health[slot] = 0.0;
        self.radii[slot] = 0.0;
        self.teams[slot] = 0;
        self.layers[slot] = 0;
        self.flags[slot] = 0;
    }

    /// Drop all slots and reset active tracking.
    pub fn clear(&mut self) {
        self.ids.clear();
        self.alive_mask.clear();
        self.positions.clear();
        self.velocities.clear();
        self.orientations.clear();
        self.health.clear();
        self.max_health.clear();
        self.radii.clear();
        self.teams.clear();
        self.layers.clear();
        self.flags.clear();
        self.generation.clear();
        self.dense_active_slots.clear();
        self.slot_to_active.clear();
    }

    /// Linear XZ-plane sphere overlap scan over contiguous arrays.
    ///
    /// Clears `out` before writing matching IDs and sorts `out` in ascending
    /// [`ObjectId`] order for deterministic results without allocating.
    /// Boundary touches (`dist == radius + obj_radius`) are inclusive; negative
    /// or NaN radii produce no matches.
    pub fn query_sphere_xz(
        &self,
        center: Vec3,
        radius: f32,
        layer_filter: Option<u8>,
        required_flags: u32,
        excluded_flags: u32,
        out: &mut Vec<ObjectId>,
    ) {
        out.clear();
        if !is_valid_xz_query(center, radius) {
            return;
        }
        for slot in 0..self.ids.len() {
            if !self.alive_mask[slot] {
                continue;
            }
            if let Some(layer) = layer_filter
                && self.layers[slot] != layer
            {
                continue;
            }
            if !matches_flags(self.flags[slot], required_flags, excluded_flags) {
                continue;
            }
            let combined = radius + self.radii[slot].max(0.0);
            if dist_sq_xz(self.positions[slot], center.x, center.z) <= combined * combined {
                out.push(self.ids[slot]);
            }
        }
        out.sort_unstable();
    }

    /// Linear XZ-plane inclusive point-in-AABB scan (`min.x <= pos.x <= max.x`
    /// and `min.y <= pos.z <= max.y`).
    ///
    /// Clears `out` before writing matching IDs and sorts `out` in ascending
    /// [`ObjectId`] order for deterministic results without allocating.
    /// Does not expand bounds by object radius.
    pub fn query_aabb_xz(&self, min: Vec2, max: Vec2, out: &mut Vec<ObjectId>) {
        out.clear();
        if !(min.x <= max.x && min.y <= max.y) {
            return;
        }
        for slot in 0..self.ids.len() {
            if !self.alive_mask[slot] {
                continue;
            }
            let p = self.positions[slot];
            if p.x >= min.x && p.x <= max.x && p.z >= min.y && p.z <= max.y {
                out.push(self.ids[slot]);
            }
        }
        out.sort_unstable();
    }

    /// Find the closest occupied object on a different team within `max_dist`
    /// on the XZ plane (inclusive), matching `required_flags` and `excluded_flags`.
    ///
    /// Exact distance ties break deterministically toward the lowest [`ObjectId`].
    pub fn nearest_hostile(
        &self,
        origin: Vec3,
        team: u8,
        max_dist: f32,
        required_flags: u32,
        excluded_flags: u32,
    ) -> Option<(ObjectId, f32)> {
        if !is_valid_xz_query(origin, max_dist) {
            return None;
        }
        let mut best_dist_sq = max_dist * max_dist;
        let mut best: Option<(ObjectId, f32)> = None;
        for slot in 0..self.ids.len() {
            if !self.alive_mask[slot] || self.teams[slot] == team {
                continue;
            }
            if !matches_flags(self.flags[slot], required_flags, excluded_flags) {
                continue;
            }
            let dist_sq = dist_sq_xz(self.positions[slot], origin.x, origin.z);
            if dist_sq <= best_dist_sq {
                let id = self.ids[slot];
                if best.is_none_or(|(best_id, prev)| {
                    dist_sq < prev || (dist_sq == prev && id < best_id)
                }) {
                    best_dist_sq = dist_sq;
                    best = Some((id, dist_sq));
                }
            }
        }
        best.map(|(id, dist_sq)| (id, dist_sq.sqrt()))
    }

    /// Integrate `positions[s] += velocities[s] * dt` across the provided slot batch.
    ///
    /// Inactive and out-of-bounds slot indices are skipped safely.
    pub fn integrate_kinematics_batch(&mut self, dt: f32, slots: &[usize]) {
        let len = self.positions.len();
        for &slot in slots {
            if slot < len && self.alive_mask[slot] {
                self.positions[slot] += self.velocities[slot] * dt;
            }
        }
    }

    /// Aggregate `(count, total_hp, total_max_hp)` across all occupied slots for `team`.
    ///
    /// Iterates in slot order so floating-point summation is independent of
    /// swap-remove ordering in `dense_active_slots`.
    pub fn health_summary(&self, team: u8) -> (usize, f32, f32) {
        let mut count = 0usize;
        let mut total_hp = 0.0f32;
        let mut total_max_hp = 0.0f32;
        for slot in 0..self.ids.len() {
            if self.alive_mask[slot] && self.teams[slot] == team {
                count += 1;
                total_hp += self.health[slot];
                total_max_hp += self.max_health[slot];
            }
        }
        (count, total_hp, total_max_hp)
    }
}

#[cfg(test)]
mod tests;
