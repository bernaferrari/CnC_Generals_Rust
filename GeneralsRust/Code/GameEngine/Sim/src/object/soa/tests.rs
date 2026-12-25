use super::*;
use crate::object::{ObjectIdentity, ObjectRoster, RosterEntry};
use std::sync::Arc;

struct TestEntry {
    id: ObjectId,
    token: Arc<()>,
    tag: u32,
}

impl TestEntry {
    fn new(id: ObjectId, tag: u32) -> Self {
        Self {
            id,
            token: Arc::new(()),
            tag,
        }
    }
}

impl RosterEntry for TestEntry {
    fn roster_identity(&self) -> ObjectIdentity<'_> {
        ObjectIdentity {
            id: self.id,
            generation: 1,
            token: &self.token,
        }
    }
}

struct XorShift64(u64);

impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_f32(&mut self, min: f32, max: f32) -> f32 {
        let unit = (self.next_u64() >> 40) as f32 / ((1u64 << 24) as f32);
        min + unit * (max - min)
    }
}

#[allow(clippy::too_many_arguments)]
fn snap(
    pos: Vec3,
    vel: Vec3,
    health: f32,
    max_health: f32,
    radius: f32,
    team: u8,
    layer: u8,
    flags: ObjectHotFlags,
) -> ObjectHotSnapshot {
    ObjectHotSnapshot {
        position: pos,
        velocity: vel,
        orientation: 0.25,
        health,
        max_health,
        radius,
        team,
        layer,
        flags,
    }
}

fn brute_sphere_xz(
    entries: &[Option<(ObjectId, ObjectHotSnapshot)>],
    center: Vec3,
    radius: f32,
    layer_filter: Option<u8>,
    required_flags: u32,
    excluded_flags: u32,
) -> Vec<ObjectId> {
    if !(radius >= 0.0 && center.x.is_finite() && center.z.is_finite()) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for &(id, s) in entries.iter().flatten() {
        if let Some(layer) = layer_filter
            && s.layer != layer
        {
            continue;
        }
        let bits = s.flags.bits();
        if (bits & required_flags) != required_flags || (bits & excluded_flags) != 0 {
            continue;
        }
        let dx = s.position.x - center.x;
        let dz = s.position.z - center.z;
        let combined = radius + s.radius.max(0.0);
        if dx * dx + dz * dz <= combined * combined {
            out.push(id);
        }
    }
    out.sort_unstable();
    out
}

fn brute_aabb_xz(
    entries: &[Option<(ObjectId, ObjectHotSnapshot)>],
    min: Vec2,
    max: Vec2,
) -> Vec<ObjectId> {
    if !(min.x <= max.x && min.y <= max.y) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for &(id, s) in entries.iter().flatten() {
        if s.position.x >= min.x
            && s.position.x <= max.x
            && s.position.z >= min.y
            && s.position.z <= max.y
        {
            out.push(id);
        }
    }
    out.sort_unstable();
    out
}

fn brute_nearest_hostile(
    entries: &[Option<(ObjectId, ObjectHotSnapshot)>],
    origin: Vec3,
    team: u8,
    max_dist: f32,
    required_flags: u32,
    excluded_flags: u32,
) -> Option<(ObjectId, f32)> {
    if !(max_dist >= 0.0 && origin.x.is_finite() && origin.z.is_finite()) {
        return None;
    }
    let mut best: Option<(ObjectId, f32)> = None;
    let max_sq = max_dist * max_dist;
    for &(id, s) in entries.iter().flatten() {
        if s.team == team {
            continue;
        }
        let bits = s.flags.bits();
        if (bits & required_flags) != required_flags || (bits & excluded_flags) != 0 {
            continue;
        }
        let dx = s.position.x - origin.x;
        let dz = s.position.z - origin.z;
        let d_sq = dx * dx + dz * dz;
        if d_sq <= max_sq
            && best.is_none_or(|(best_id, prev_sq)| {
                d_sq < prev_sq || (d_sq == prev_sq && id < best_id)
            })
        {
            best = Some((id, d_sq));
        }
    }
    best.map(|(id, d_sq)| (id, d_sq.sqrt()))
}

fn brute_health_summary(
    entries: &[Option<(ObjectId, ObjectHotSnapshot)>],
    team: u8,
) -> (usize, f32, f32) {
    let mut count = 0usize;
    let mut hp = 0.0f32;
    let mut max_hp = 0.0f32;
    for &(_, s) in entries.iter().flatten() {
        if s.team == team {
            count += 1;
            hp += s.health;
            max_hp += s.max_health;
        }
    }
    (count, hp, max_hp)
}

