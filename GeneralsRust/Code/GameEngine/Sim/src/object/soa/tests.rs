use super::*;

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

#[test]
fn queries_match_full_scan_after_removing_and_reusing_slots() {
    let mut table = ObjectHotTable::new();
    let mut entries = vec![None; 97];
    for slot in 0..entries.len() {
        let id = ObjectId(200 - slot as u32);
        let snap = ObjectHotSnapshot {
            position: Vec3::new((slot % 11) as f32, slot as f32, (slot / 11) as f32),
            radius: (slot % 4) as f32,
            team: (slot % 3) as u8,
            layer: (slot % 2) as u8,
            flags: if slot % 7 == 0 {
                ObjectHotFlags::ALIVE | ObjectHotFlags::HIDDEN
            } else {
                ObjectHotFlags::ALIVE
            },
            ..Default::default()
        };
        table.sync_slot(slot, id, snap);
        entries[slot] = Some((id, snap));
    }
    for slot in (0..entries.len()).step_by(3) {
        let (_, snap) = entries[slot].take().unwrap();
        table.remove_slot(slot);
        if slot % 2 == 0 {
            let replacement = ObjectId(300 + slot as u32);
            table.sync_slot(slot, replacement, snap);
            entries[slot] = Some((replacement, snap));
        }
    }
    let required = ObjectHotFlags::ALIVE.bits();
    let excluded = ObjectHotFlags::HIDDEN.bits();
    let mut found = Vec::new();
    for layer in [None, Some(0), Some(1)] {
        for radius in [20.0, 2.0, 0.0, -1.0, f32::NAN] {
            let center = Vec3::new(5.0, 500.0, 3.0);
            table.query_sphere_xz(center, radius, layer, required, excluded, &mut found);
            assert_eq!(
                found,
                brute_sphere_xz(&entries, center, radius, layer, required, excluded)
            );
            assert_eq!(
                table.nearest_hostile(center, 1, radius, required, excluded),
                brute_nearest_hostile(&entries, center, 1, radius, required, excluded)
            );
        }
    }
}
