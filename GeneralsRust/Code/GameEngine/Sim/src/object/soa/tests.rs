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

#[test]
fn slot_sync_remove_reuse_and_generation_increments() {
    let mut table = ObjectHotTable::new();
    assert!(table.is_empty());
    assert_eq!(table.active_count(), 0);

    let s0 = snap(
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(4.0, 0.0, -5.0),
        80.0,
        100.0,
        2.5,
        1,
        2,
        ObjectHotFlags::ALIVE | ObjectHotFlags::MOBILE,
    );
    table.sync_slot(0, ObjectId(10), s0);
    assert_eq!(table.len(), 1);
    assert_eq!(table.active_count(), 1);
    assert_eq!(table.slot_id(0), Some(ObjectId(10)));
    assert_eq!(table.slot_generation(0), Some(1));
    assert_eq!(table.slot_snapshot(0), Some(s0));

    // Updating the same live (slot, id) preserves generation and active count.
    let s0_updated = snap(
        Vec3::new(9.0, 8.0, 7.0),
        Vec3::ZERO,
        50.0,
        100.0,
        2.5,
        1,
        2,
        ObjectHotFlags::ALIVE | ObjectHotFlags::DISABLED,
    );
    table.sync_slot(0, ObjectId(10), s0_updated);
    assert_eq!(table.active_count(), 1);
    assert_eq!(table.slot_generation(0), Some(1));
    assert_eq!(table.slot_snapshot(0), Some(s0_updated));

    // Growing to a sparse slot leaves intermediate holes inactive with generation 0.
    let s5 = snap(
        Vec3::new(20.0, 0.0, 30.0),
        Vec3::ZERO,
        120.0,
        120.0,
        4.0,
        2,
        0,
        ObjectHotFlags::ALIVE | ObjectHotFlags::BUILDING,
    );
    table.sync_slot(5, ObjectId(50), s5);
    assert_eq!(table.len(), 6);
    assert_eq!(table.active_count(), 2);
    for hole in 1..5 {
        assert!(!table.is_slot_active(hole));
        assert_eq!(table.slot_id(hole), None);
        assert_eq!(table.slot_generation(hole), Some(0));
        assert_eq!(table.slot_snapshot(hole), None);
    }

    // Reassigning an occupied slot to a different ID increments generation.
    table.sync_slot(5, ObjectId(55), s5);
    assert_eq!(table.active_count(), 2);
    assert_eq!(table.slot_id(5), Some(ObjectId(55)));
    assert_eq!(table.slot_generation(5), Some(2));

    // Removing slot 0 clears it without shifting slot 5.
    table.remove_slot(0);
    assert_eq!(table.active_count(), 1);
    assert!(!table.is_slot_active(0));
    assert_eq!(table.ids()[0], ObjectId(0));
    assert_eq!(table.positions()[0], Vec3::ZERO);
    assert_eq!(table.velocities()[0], Vec3::ZERO);
    assert_eq!(table.flags()[0], 0);
    assert_eq!(table.slot_generation(0), Some(1));
    assert_eq!(table.slot_id(5), Some(ObjectId(55)));
    assert_eq!(table.slot_snapshot(5), Some(s5));
    assert_eq!(table.active_slots(), &[5]);

    // Double removal and out-of-bounds removal are safe no-ops.
    table.remove_slot(0);
    table.remove_slot(999);
    assert_eq!(table.active_count(), 1);
    assert_eq!(table.slot_id(5), Some(ObjectId(55)));

    // Reusing slot 0 increments generation even with the same numeric ObjectId.
    table.sync_slot(0, ObjectId(10), s0);
    assert_eq!(table.active_count(), 2);
    assert_eq!(table.slot_generation(0), Some(2));
    assert_eq!(table.slot_id(0), Some(ObjectId(10)));
    assert_eq!(table.slot_snapshot(0), Some(s0));

    // Clear resets all arrays and active tracking.
    table.clear();
    assert!(table.is_empty());
    assert_eq!(table.active_count(), 0);
    assert!(table.active_slots().is_empty());
}

#[test]
fn queries_match_brute_force_reference_across_mixed_filters_and_boundaries() {
    let mut rng = XorShift64(0x5EED_CAFE_1234_ABCD);
    let mut table = ObjectHotTable::new();
    let mut reference: Vec<Option<(ObjectId, ObjectHotSnapshot)>> = Vec::new();

    let all_flags = [
        ObjectHotFlags::ALIVE,
        ObjectHotFlags::SELECTABLE,
        ObjectHotFlags::MOBILE,
        ObjectHotFlags::AIRBORNE,
        ObjectHotFlags::STEALTHED,
        ObjectHotFlags::HIDDEN,
        ObjectHotFlags::BUILDING,
        ObjectHotFlags::PROJECTILE,
        ObjectHotFlags::DISABLED,
    ];

    for slot in 0..256usize {
        let id = ObjectId(1000 - slot as u32 * 3);
        let mut flags = ObjectHotFlags::empty();
        for &bit in &all_flags {
            if rng.next_u64() & 1 != 0 {
                flags |= bit;
            }
        }
        let s = snap(
            Vec3::new(
                rng.next_f32(-100.0, 100.0),
                rng.next_f32(-50.0, 250.0),
                rng.next_f32(-100.0, 100.0),
            ),
            Vec3::new(rng.next_f32(-5.0, 5.0), 0.0, rng.next_f32(-5.0, 5.0)),
            rng.next_f32(0.0, 200.0),
            200.0,
            if slot % 11 == 0 {
                0.0
            } else {
                rng.next_f32(0.5, 12.0)
            },
            (rng.next_u64() % 4) as u8,
            (rng.next_u64() % 3) as u8,
            flags,
        );
        table.sync_slot(slot, id, s);
        reference.push(Some((id, s)));
    }

    // Remove a spread of slots to create holes and exercise swap-remove.
    for slot in (0..256).step_by(7) {
        table.remove_slot(slot);
        reference[slot] = None;
    }
    // Reuse a few freed slots with new IDs out of slot order.
    for &slot in &[0usize, 14, 70] {
        let id = ObjectId(5000 + slot as u32);
        let s = snap(
            Vec3::new(slot as f32, 99.0, -(slot as f32)),
            Vec3::ZERO,
            42.0,
            100.0,
            3.0,
            2,
            1,
            ObjectHotFlags::ALIVE | ObjectHotFlags::SELECTABLE,
        );
        table.sync_slot(slot, id, s);
        reference[slot] = Some((id, s));
    }

    // Compare sphere queries across mixed layers, flags, and radii.
    let mut out = vec![ObjectId(999_999)];
    for q in 0..40 {
        let center = Vec3::new(
            rng.next_f32(-120.0, 120.0),
            rng.next_f32(-200.0, 200.0),
            rng.next_f32(-120.0, 120.0),
        );
        let radius = match q {
            0 => 0.0,
            1 => -5.0,
            2 => f32::NAN,
            _ => rng.next_f32(1.0, 80.0),
        };
        let layer_filter = match q % 4 {
            0 => None,
            1 => Some(0),
            2 => Some(1),
            _ => Some(2),
        };
        let required = if q % 3 == 0 {
            ObjectHotFlags::ALIVE.bits()
        } else if q % 3 == 1 {
            (ObjectHotFlags::ALIVE | ObjectHotFlags::MOBILE).bits()
        } else {
            0
        };
        let excluded = if q % 2 == 0 {
            (ObjectHotFlags::STEALTHED | ObjectHotFlags::HIDDEN).bits()
        } else {
            ObjectHotFlags::DISABLED.bits()
        };

        table.query_sphere_xz(center, radius, layer_filter, required, excluded, &mut out);
        let expected =
            brute_sphere_xz(&reference, center, radius, layer_filter, required, excluded);
        assert_eq!(out, expected, "sphere mismatch on query {q}");
    }

    // Compare AABB queries including inverted bounds and degenerate point box.
    for q in 0..20 {
        let (min, max) = match q {
            0 => (Vec2::new(10.0, 10.0), Vec2::new(-10.0, -10.0)),
            1 => (Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0)),
            2 => (Vec2::new(f32::NAN, 0.0), Vec2::new(10.0, 10.0)),
            _ => {
                let x0 = rng.next_f32(-100.0, 50.0);
                let z0 = rng.next_f32(-100.0, 50.0);
                (
                    Vec2::new(x0, z0),
                    Vec2::new(x0 + rng.next_f32(0.0, 80.0), z0 + rng.next_f32(0.0, 80.0)),
                )
            }
        };
        table.query_aabb_xz(min, max, &mut out);
        let expected = brute_aabb_xz(&reference, min, max);
        assert_eq!(out, expected, "aabb mismatch on query {q}");
    }

    // Compare nearest_hostile across teams, max distances, and flag masks.
    for q in 0..32 {
        let origin = Vec3::new(
            rng.next_f32(-100.0, 100.0),
            rng.next_f32(-100.0, 100.0),
            rng.next_f32(-100.0, 100.0),
        );
        let team = (q % 4) as u8;
        let max_dist = match q {
            0 => 0.0,
            1 => -1.0,
            2 => f32::NAN,
            _ => rng.next_f32(5.0, 200.0),
        };
        let required = if q % 2 == 0 {
            ObjectHotFlags::ALIVE.bits()
        } else {
            0
        };
        let excluded = if q % 3 == 0 {
            ObjectHotFlags::STEALTHED.bits()
        } else {
            0
        };
        assert_eq!(
            table.nearest_hostile(origin, team, max_dist, required, excluded),
            brute_nearest_hostile(&reference, origin, team, max_dist, required, excluded),
            "nearest_hostile mismatch on query {q}"
        );
    }

    // Compare health summaries for populated and empty teams.
    for team in 0..=5u8 {
        assert_eq!(
            table.health_summary(team),
            brute_health_summary(&reference, team)
        );
    }

    // Explicit exact-tangent, zero-radius, negative-radius, and tie-break checks.
    table.clear();
    table.sync_slot(
        0,
        ObjectId(20),
        snap(
            Vec3::new(10.0, 50.0, 0.0),
            Vec3::ZERO,
            10.0,
            10.0,
            5.0,
            1,
            0,
            ObjectHotFlags::ALIVE,
        ),
    );
    table.sync_slot(
        1,
        ObjectId(10),
        snap(
            Vec3::new(-10.0, -50.0, 0.0),
            Vec3::ZERO,
            10.0,
            10.0,
            5.0,
            1,
            0,
            ObjectHotFlags::ALIVE,
        ),
    );
    table.sync_slot(
        2,
        ObjectId(30),
        snap(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::ZERO,
            10.0,
            10.0,
            0.0,
            1,
            0,
            ObjectHotFlags::ALIVE,
        ),
    );

    // Exact tangent radius = 5.0 reaches both units at x = +/-10.0 with radius = 5.0.
    table.query_sphere_xz(Vec3::ZERO, 5.0, None, 0, 0, &mut out);
    assert_eq!(out, vec![ObjectId(10), ObjectId(20), ObjectId(30)]);

    // Zero query radius only hits the zero-radius unit exactly at origin.
    table.query_sphere_xz(Vec3::ZERO, 0.0, None, 0, 0, &mut out);
    assert_eq!(out, vec![ObjectId(30)]);

    // Zero query radius at (5, 0, 0) tangentially touches ObjectId(20) (center 10, r=5).
    table.query_sphere_xz(Vec3::new(5.0, 0.0, 0.0), 0.0, None, 0, 0, &mut out);
    assert_eq!(out, vec![ObjectId(20)]);

    // Negative query radius returns empty even when objects have large radii.
    table.query_sphere_xz(Vec3::ZERO, -0.01, None, 0, 0, &mut out);
    assert!(out.is_empty());

    // Equal-distance tie breaks deterministically toward lowest ObjectId (10 < 20).
    assert_eq!(
        table.nearest_hostile(
            Vec3::ZERO,
            0,
            10.0,
            ObjectHotFlags::ALIVE.bits(),
            ObjectHotFlags::empty().bits(),
        ),
        Some((ObjectId(30), 0.0))
    );
    table.remove_slot(2);
    assert_eq!(
        table.nearest_hostile(Vec3::ZERO, 0, 10.0, ObjectHotFlags::ALIVE.bits(), 0),
        Some((ObjectId(10), 10.0))
    );
    // Slightly short of boundary excludes both.
    assert_eq!(
        table.nearest_hostile(Vec3::ZERO, 0, 9.999, ObjectHotFlags::ALIVE.bits(), 0),
        None
    );
}

#[test]
fn kinematics_and_sphere_query_4096_units_synced_with_roster() {
    const UNIT_COUNT: usize = 4096;
    const TICKS: usize = 10;
    const DT: f32 = 1.0 / 30.0;

    let build_world = || {
        let mut roster = ObjectRoster::new();
        let mut initial_positions = Vec::with_capacity(UNIT_COUNT);
        let mut velocities = Vec::with_capacity(UNIT_COUNT);
        for i in 0..UNIT_COUNT {
            let id = ObjectId((i + 1) as u32);
            roster.admit(id, TestEntry::new(id, i as u32));
            let row = (i / 64) as f32;
            let col = (i % 64) as f32;
            let pos = Vec3::new(col * 10.0, (i % 5) as f32, row * 10.0);
            let vel = Vec3::new(
                ((i % 7) as f32 - 3.0) * 1.5,
                0.0,
                ((i % 5) as f32 - 2.0) * 2.0,
            );
            let flags = ObjectHotFlags::ALIVE
                | ObjectHotFlags::MOBILE
                | if i % 4 == 0 {
                    ObjectHotFlags::AIRBORNE
                } else {
                    ObjectHotFlags::SELECTABLE
                };
            let s = snap(
                pos,
                vel,
                100.0,
                100.0,
                2.0,
                (i % 2) as u8,
                (i % 2) as u8,
                flags,
            );
            assert!(roster.sync_hot_state(id, s));
            initial_positions.push(pos);
            velocities.push(vel);
        }
        (roster, initial_positions, velocities)
    };

    let (mut roster_a, init_pos, vels) = build_world();
    let (mut roster_b, _, _) = build_world();
    assert!(!roster_a.sync_hot_state(ObjectId(999_999), ObjectHotSnapshot::default()));
    assert_eq!(roster_a.hot().len(), UNIT_COUNT);
    assert_eq!(roster_a.hot().active_count(), UNIT_COUNT);

    // Verify Box<T> pointer stability across hot syncs and kinematic updates.
    let sample_ids = [ObjectId(1), ObjectId(2048), ObjectId(4096)];
    let sample_ptrs: Vec<*const TestEntry> = sample_ids
        .iter()
        .map(|id| std::ptr::from_ref(roster_a.get(id).unwrap()))
        .collect();

    let slots: Vec<usize> = (0..UNIT_COUNT).collect();
    let mut expected_positions = init_pos;
    for _ in 0..TICKS {
        roster_a.hot_mut().integrate_kinematics_batch(DT, &slots);
        roster_b.hot_mut().integrate_kinematics_batch(DT, &slots);
        for (pos, vel) in expected_positions.iter_mut().zip(vels.iter()) {
            *pos += *vel * DT;
        }
    }

    assert_eq!(roster_a.hot().positions(), expected_positions.as_slice());
    assert_eq!(roster_a.hot().positions(), roster_b.hot().positions());
    for (id, expected_ptr) in sample_ids.iter().zip(sample_ptrs.iter()) {
        assert_eq!(std::ptr::from_ref(roster_a.get(id).unwrap()), *expected_ptr);
    }

    // Sphere query must produce identical deterministic IDs across both worlds.
    let mut hits_a = Vec::new();
    let mut hits_b = Vec::new();
    let center = Vec3::new(320.0, 0.0, 320.0);
    roster_a.hot().query_sphere_xz(
        center,
        75.0,
        Some(0),
        (ObjectHotFlags::ALIVE | ObjectHotFlags::MOBILE).bits(),
        ObjectHotFlags::AIRBORNE.bits(),
        &mut hits_a,
    );
    roster_b.hot().query_sphere_xz(
        center,
        75.0,
        Some(0),
        (ObjectHotFlags::ALIVE | ObjectHotFlags::MOBILE).bits(),
        ObjectHotFlags::AIRBORNE.bits(),
        &mut hits_b,
    );
    assert!(!hits_a.is_empty());
    assert_eq!(hits_a, hits_b);
    assert!(hits_a.windows(2).all(|w| w[0] < w[1]));

    // Remove every 3rd object and verify roster/hot synchronization & slot reuse.
    let mut removed_count = 0usize;
    for i in (0..UNIT_COUNT).step_by(3) {
        let id = ObjectId((i + 1) as u32);
        let removed = roster_a.remove_owned(&id).unwrap();
        assert_eq!(removed.tag, i as u32);
        removed_count += 1;
        assert!(!roster_a.hot().is_slot_active(i));
    }
    assert_eq!(roster_a.hot().len(), UNIT_COUNT);
    assert_eq!(roster_a.hot().active_count(), UNIT_COUNT - removed_count);
    assert_eq!(roster_a.registered_len(), UNIT_COUNT - removed_count);

    // Surviving sample unit (ObjectId(2048), i = 2047, not divisible by 3) keeps its Box address.
    assert_eq!(
        std::ptr::from_ref(roster_a.get(&ObjectId(2048)).unwrap()),
        sample_ptrs[1]
    );

    // Re-query must exclude every removed object.
    roster_a.hot().query_sphere_xz(
        center,
        75.0,
        Some(0),
        (ObjectHotFlags::ALIVE | ObjectHotFlags::MOBILE).bits(),
        ObjectHotFlags::AIRBORNE.bits(),
        &mut hits_a,
    );
    for id in &hits_a {
        let idx = (id.0 - 1) as usize;
        assert_ne!(idx % 3, 0);
    }

    // Health summary matches surviving team counts (team 0 had even i).
    let (t0_count, t0_hp, t0_max) = roster_a.hot().health_summary(0);
    let expected_t0 = (0..UNIT_COUNT)
        .filter(|&i| i % 3 != 0 && i % 2 == 0)
        .count();
    assert_eq!(t0_count, expected_t0);
    assert_eq!(t0_hp, expected_t0 as f32 * 100.0);
    assert_eq!(t0_max, expected_t0 as f32 * 100.0);

    // Re-admitting reuses a freed slot with incremented generation and default snapshot
    // (team 0, zero health until synced).
    let new_id = ObjectId(9001);
    roster_a.admit(new_id, TestEntry::new(new_id, 9001));
    assert_eq!(roster_a.hot().len(), UNIT_COUNT);
    assert_eq!(
        roster_a.hot().active_count(),
        UNIT_COUNT - removed_count + 1
    );
    let reused_slot = roster_a
        .hot()
        .ids()
        .iter()
        .position(|&id| id == new_id)
        .unwrap();
    assert_eq!(roster_a.hot().slot_generation(reused_slot), Some(2));
    assert_eq!(
        roster_a.hot().slot_snapshot(reused_slot),
        Some(ObjectHotSnapshot::default())
    );
    let (t0_count_after, t0_hp_after, t0_max_after) = roster_a.hot().health_summary(0);
    assert_eq!(t0_count_after, expected_t0 + 1);
    assert_eq!(t0_hp_after, expected_t0 as f32 * 100.0);
    assert_eq!(t0_max_after, expected_t0 as f32 * 100.0);

    // Clearing roster clears the hot table as well.
    roster_a.clear();
    assert!(roster_a.hot().is_empty());
    assert_eq!(roster_a.hot().active_count(), 0);
}
