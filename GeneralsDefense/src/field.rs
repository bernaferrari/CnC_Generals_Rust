//! Survey the real map, preserving its original heights and surface textures.
use crate::wire::WireWorld;
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use glam::Vec2;
use switchback::campaign::{Mission, Spawn};

pub type Point = [f32; 2];
pub const REBEL: usize = 8;
pub const APPROACH: u32 = 60;

// The last waypoint is the breach line. Keep the structure behind the
// infantry and leave the gap between the two revetments open.
pub fn headquarters([x, z]: Point) -> Point {
    [x + 2.15, z]
}
pub fn sentries([x, z]: Point) -> [Point; 2] {
    [[x - 0.8, z - 1.85], [x - 0.8, z + 1.85]]
}
pub const SCALE: f32 = 25.;
pub const BONUS: f32 = 1.55;
pub const SEPARATION: f32 = 1.92;

pub struct Field {
    pub roads: Vec<Vec<Point>>,
    pub origin: Point,
    pub sites: Vec<[f32; 3]>,
    pub landmarks: Vec<Point>,
    width: usize,
    border: f32,
    step: f32,
    heights: Vec<f32>,
}

pub fn nearest(roads: &[Vec<Point>], point: Point) -> (Vec2, Vec2, f32) {
    let p = Vec2::from(point);
    let mut best = (Vec2::ZERO, Vec2::X, f32::MAX);
    for segment in roads.iter().flat_map(|r| r.windows(2)) {
        let a = Vec2::from(segment[0]);
        let delta = Vec2::from(segment[1]) - a;
        let q = a + delta * ((p - a).dot(delta) / delta.length_squared()).clamp(0., 1.);
        let d = p.distance_squared(q);
        if d < best.2 {
            best = (q, delta, d);
        }
    }
    (best.0, best.1.normalize_or_zero(), best.2.sqrt())
}

// Rate the approaches against the original height field, including both
// shoulders. The road must fit the landscape. No terrain samples are written.
impl Field {
    pub fn survey_map(world: &WireWorld, mission: &Mission) -> Result<Self> {
        let hm = world.heightmap.as_ref().unwrap();
        let width = hm.width as usize;
        let heights: Vec<_> = STANDARD
            .decode(&hm.heights_b64)?
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()) * hm.max_height)
            .collect();
        ensure!(heights.len() == width * hm.height as usize);
        let mut f = Self {
            roads: mission.roads.clone(),
            origin: [0., 0.],
            sites: vec![],
            landmarks: vec![],
            width,
            border: hm.border_size as f32,
            step: hm.scale,
            heights,
        };
        let mut trail = vec![];
        for segment in f.roads.iter().flat_map(|r| r.windows(2)) {
            let a = Vec2::from(segment[0]);
            let v = Vec2::from(segment[1]) - a;
            let count = v.length().ceil().max(1.) as usize;
            for i in 0..count {
                trail.push((a + v * (i as f32 / count as f32), v.normalize_or_zero()));
            }
        }
        let span = Vec2::new(world.world_max[0], world.world_max[2]) - Vec2::new(32., 18.) * SCALE;
        let mut best = (f32::NEG_INFINITY, [0.; 2], 0.);
        // Copper Bend is hand surveyed on the south spur of Barren Badlands.
        // Other missions retain their authored junctions and search for a
        // pass with accessible upland terraces, limiting crossfall on turns.
        let side = if mission.id == 0 { 1 } else { 25 };
        for i in 0..side {
            for j in 0..side {
                f.origin = if mission.id == 0 {
                    [870., 1460.]
                } else {
                    (span * Vec2::new(i as f32 + 1., j as f32 + 1.) / (side + 1) as f32).to_array()
                };
                let mut grade = 0.;
                let mut worst = 0f32;
                let mut mean = 0.;
                let mut low = f32::MAX;
                for &(p, d) in &trail {
                    let h = f.at(p);
                    let slope = (f.at(p + d) - h)
                        .abs()
                        .max((f.at(p + d.perp()) - h).abs())
                        .max((f.at(p - d.perp()) - h).abs());
                    grade += slope;
                    worst = worst.max(slope);
                    mean += h;
                    low = low.min(h);
                }
                mean /= trail.len() as f32;
                let mut ridge = 0f32;
                let mut relief = 0.;
                for x in 1..16 {
                    for z in 1..9 {
                        let p = Vec2::new(x as f32, z as f32) * 2.;
                        let h = f.at(p);
                        relief += (h - mean).clamp(-15., 55.).abs();
                        if h > mean + 15.
                            && (f.at(p + Vec2::X) - h).abs() + (f.at(p + Vec2::Y) - h).abs() < 10.
                        {
                            ridge += 1.;
                        }
                    }
                }
                let variation = ((i * 97 + j * 53 + mission.id * 101) % 89) as f32 * 0.035;
                let score = relief / 120. + ridge.min(22.) * 0.72
                    - grade / trail.len() as f32 * 1.6
                    - worst * 0.56
                    - (8. - low).max(0.) * 5.
                    + variation;
                if score > best.0 {
                    best = (score, f.origin, mean);
                }
            }
        }
        f.origin = best.1;
        let floor = best.2;
        for ix in 2..=62 {
            for iz in 2..=34 {
                let p = Vec2::new(ix as f32, iz as f32) * 0.5;
                let hq = Vec2::from(headquarters(*f.roads[0].last().unwrap()));
                if ((p.x - hq.x).abs() < 3.9 && (p.y - hq.y).abs() < 4.05)
                    || nearest(&f.roads, p.to_array()).2 < 2.14
                    || f.roads.iter().any(|r| {
                        p.distance(r[0].into()) < 2.55
                            || p.distance((*r.last().unwrap()).into()) < 3.1
                            || (p.x < r[0][0] && (p.y - r[0][1]).abs() < 2.14)
                    })
                {
                    continue;
                }
                let h = f.at(p);
                let range = [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y]
                    .into_iter()
                    .map(|v| (f.at(p + v * 0.68) - h).abs())
                    .fold(0., f32::max);
                if range <= 8.5 {
                    f.sites
                        .push([p.x, p.y, if h > floor + 17. { BONUS } else { 0. }]);
                }
            }
        }
        // A derrick, two settlements and support structures. Pick
        // them before publishing the survey so nothing can be built through
        // scenery. Leave the lip of each terrace open for the player's guns.
        let targets = if mission.id == 0 {
            [[16., 12.], [7., 9.], [23., 15.], [27., 3.], [4., 1.5]]
        } else {
            [[15., 9.], [6., 6.], [23., 13.], [27., 4.], [5., 15.]]
        };
        for (k, goal) in targets.into_iter().enumerate() {
            let mut choice = None;
            let mut best = f32::NEG_INFINITY;
            for &[x, z, b] in &f.sites {
                let p = Vec2::new(x, z);
                if f.landmarks.iter().any(|&l| p.distance(l.into()) < 5.5) {
                    continue;
                }
                let score = b * (if k == 0 { 9. } else { 2. }) - p.distance(goal.into())
                    + nearest(&f.roads, p.to_array()).2.min(5.) * 0.6;
                if score > best {
                    best = score;
                    choice = Some(p);
                }
            }
            if let Some(p) = choice {
                let radius = if k == 0 { 2.3 } else { 1.85 };
                f.landmarks.push(p.to_array());
                f.sites
                    .retain(|s| p.distance(Vec2::new(s[0], s[1])) >= radius);
            }
        }
        ensure!(!f.sites.is_empty(), "No buildable terrain");
        Ok(f)
    }

    pub fn at(&self, p: Vec2) -> f32 {
        let v = (Vec2::from(self.origin) + p * SCALE) / self.step + Vec2::splat(self.border);
        let i = v.y as usize * self.width + v.x as usize;
        let h = |j| self.heights.get(j).copied().unwrap_or_default();
        let row = |j| h(j) + (h(j + 1) - h(j)) * v.x.fract();
        row(i) + (row(i + self.width) - row(i)) * v.y.fract()
    }

    pub fn bonus(&self, p: Point) -> Option<f32> {
        self.sites.iter().find(|s| s[..2] == p).map(|s| s[2])
    }

    pub fn survey(&self, p: Point, used: &[Point]) -> Option<Point> {
        self.sites
            .iter()
            .filter(|s| {
                used.iter()
                    .all(|q| Vec2::new(s[0], s[1]).distance((*q).into()) >= SEPARATION)
            })
            .min_by_key(|s| (Vec2::new(s[0], s[1]).distance_squared(p.into()) * 1000.) as u32)
            .map(|s| [s[0], s[1]])
    }
}

// Parallel tracks are simulation paths, so area damage, aim and leakage
// all follow the vehicles the player actually sees.
pub fn formations(mut m: Mission) -> Mission {
    let count = m.roads.len();
    tracks(&mut m, count, 0.92);
    for (w, wave) in m.waves.iter_mut().enumerate() {
        let mut parade = Vec::new();
        for (i, mut s) in wave.spawns.drain(..).enumerate() {
            let lane = s.lane;
            // The tutorial used to feed one pair of trucks every two seconds.
            // Attack in groups, while keeping the pauses between later platoons.
            if m.id == 0 {
                s.tick = s.tick * 2 / 3;
            }
            let wing = if i % 2 == 0 { 1 } else { 2 };
            let escort = if (i + w) % 5 == 3 && w >= 2 { 1 } else { 0 };
            if s.kind != 7 && (i + w) % 3 != 2 {
                s.lane += wing * count;
                parade.push(Spawn {
                    kind: escort,
                    lane: lane + (3 - wing) * count,
                    tick: s.tick,
                });
            } else if s.kind == 7 || i % 4 == 2 {
                for side in 1..=2 {
                    parade.push(Spawn {
                        kind: escort,
                        lane: lane + side * count,
                        tick: s.tick + 4,
                    });
                }
            }
            parade.push(s);
        }
        parade.sort_by_key(|s| s.tick);
        wave.spawns = parade;
    }
    m.cash += 160;
    m
}

fn tracks(m: &mut Mission, count: usize, distance: f32) {
    for offset in [-distance, distance] {
        for i in 0..count {
            let r = &m.roads[i];
            let track = r
                .iter()
                .enumerate()
                .map(|(k, &a)| {
                    let p = Vec2::from(a);
                    let before = (p - Vec2::from(r[k.saturating_sub(1)])).normalize_or_zero();
                    let after = (Vec2::from(r[(k + 1).min(r.len() - 1)]) - p).normalize_or_zero();
                    (p + (before + after).normalize_or_zero().perp() * offset).to_array()
                })
                .collect();
            m.roads.push(track);
        }
    }
}

pub fn battle(mission: Mission, mode: usize) -> switchback::Battle {
    let count = mission.roads.len();
    let tutorial = mission.id == 0;
    switchback::Battle::with_reinforcements(formations(mission), mode, |m| {
        tracks(m, count, 1.53);
        for wave in &mut m.waves {
            let mut parade = Vec::new();
            let mut next_team = vec![0u32; count];
            for s in &mut wave.spawns {
                let lane = s.lane % count;
                s.tick += APPROACH;
                // March on both shoulders, leaving all three vehicle tracks free.
                // Form a new fire team at the head of each assault, including
                // when a previously quiet approach opens up.
                if s.tick >= next_team[lane] {
                    next_team[lane] = s.tick + if tutorial { 96 } else { 145 };
                    for rank in 0..3 {
                        for side in 3..=4 {
                            parade.push(Spawn {
                                kind: REBEL,
                                lane: lane + side * count,
                                tick: s.tick + 8 + rank * 13 + (side as u32 - 3) * 4,
                            });
                        }
                    }
                }
            }
            wave.spawns.extend(parade);
            wave.spawns.sort_by_key(|s| s.tick);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reinforcements_respect_the_entry_and_vehicle_tracks_in_every_mode() {
        for mission in crate::routes::operations() {
            let roads = mission.roads.len();
            for mode in 0..=2 {
                let trial = battle(mission.clone(), mode);
                assert_eq!(trial.map().roads.len(), 5 * roads);
                for wave in &trial.map().waves {
                    assert!(wave.spawns.is_sorted_by_key(|s| s.tick));
                    assert!(wave.spawns[0].tick >= APPROACH);
                    for s in &wave.spawns {
                        assert!(s.lane < 5 * roads);
                        assert_eq!(s.kind == REBEL, s.lane >= 3 * roads);
                    }
                    for lane in 0..roads {
                        let active = wave.spawns.iter().any(|s| s.lane % roads == lane);
                        for side in 3..=4 {
                            let count = wave
                                .spawns
                                .iter()
                                .filter(|s| s.lane == lane + side * roads)
                                .count();
                            assert_eq!(count > 0, active);
                            assert_eq!(count % 3, 0);
                        }
                    }
                }
            }
        }
    }
}
