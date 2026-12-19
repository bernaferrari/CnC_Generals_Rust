//! Static, world-space index shared by terrain shading and rooted grass.
//! Entries are contiguous per bucket. Hash collisions add candidates only,
//! so even a dense town never drops a wall when the camera moves.
use generals_sim::airflow::AirObstacle;
use glam::Vec3Swizzles;

const SIDE: usize = 32;
const CELL: f32 = 64.;
const MARGIN: f32 = 7.;

pub(super) fn pack(walls: &[AirObstacle]) -> Vec<u32> {
    if walls.is_empty() {
        return vec![0];
    }
    let mut buckets = vec![Vec::new(); SIDE * SIDE];
    for wall in walls {
        let p = wall.center.xz();
        let reach = wall.half.xz().length() + MARGIN;
        let lo = ((p - reach) / CELL).floor().as_ivec2();
        let hi = ((p + reach) / CELL).floor().as_ivec2();
        let depth = if wall.round {
            -wall.half.x
        } else {
            wall.half.z
        };
        let record = [
            wall.center.extend(wall.half.y).to_array(),
            [wall.axis.x, wall.axis.y, wall.half.x, depth],
        ];
        for z in lo.y..=hi.y.min(lo.y.saturating_add(SIDE as i32 - 1)) {
            for x in lo.x..=hi.x.min(lo.x.saturating_add(SIDE as i32 - 1)) {
                buckets[(z as usize % SIDE) * SIDE + x as usize % SIDE].push(record);
            }
        }
    }
    // Absolute word offsets, including a sentinel after the last bucket.
    let mut words = vec![0u32; buckets.len() + 1];
    for (i, records) in buckets.iter().enumerate() {
        words[i] = words.len() as u32;
        words.extend_from_slice(bytemuck::cast_slice(records));
    }
    words[buckets.len()] = words.len() as u32;
    words
}
