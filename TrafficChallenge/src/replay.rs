//! Self-contained, offline replays. Recording is outside the measured tick.
//! The browser imports comparison runs as inert JSON, never as executable HTML.
use crate::{Agent, Grid, HZ, Scene, evaluation::Report};
use glam::Vec2;
use serde::Serialize;
use std::{
    io::{self, Write},
    path::Path,
};

/// Cap samples on large populations and long workloads. Positions are sampled
/// at up to 10 Hz, timing and overlaps are retained for every simulation tick.
const POSE_BUDGET: usize = 1_200_000;
// A stable slot can be vacant before spawning, during transport or after
// removal. Keep the flat pose array and never join paths across absences.
const VACANT: i32 = i32::MIN;

fn stride(actors: usize, ticks: u32) -> u32 {
    let samples = (POSE_BUDGET / actors.max(1)).max(1) as u32;
    ticks.div_ceil(samples).max(3)
}

#[derive(Default)]
pub struct Replay {
    frames: Vec<Frame>,
    measurements: Vec<[u32; 3]>,
    goals: Vec<Option<Vec2>>,
    orders: Vec<(u32, usize, Option<Vec2>)>,
    blocked: Vec<bool>,
    revision: u32,
    tiles: Vec<TerrainUpdate>,
}

// Revision tick, solid cell toggles and all currently draining cells.
#[derive(Serialize, PartialEq, Debug)]
struct TerrainUpdate(u32, Vec<usize>, Vec<usize>);

fn draining(grid: &Grid) -> Vec<usize> {
    grid.ground
        .iter()
        .enumerate()
        .filter_map(|(i, &g)| (g == crate::Ground::Draining).then_some(i))
        .collect()
}

#[derive(Serialize)]
struct Frame {
    tick: u32,
    // Flat triples of (x * 10, y * 10, heading * 1000) indexed by stable ID.
    poses: Vec<i32>,
}

impl Replay {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record(
        &mut self,
        tick: u32,
        agents: &[Agent],
        overlaps: usize,
        total: u32,
        grid: &Grid,
        tick_ms: f64,
        planner_ms: f64,
    ) {
        self.measurements.push([
            (tick_ms * 1000.).round() as u32,
            (planner_ms * 1000.).round() as u32,
            overlaps as u32,
        ]);
        if tick == 1 {
            self.blocked.clone_from(&grid.blocked);
            let closing = draining(grid);
            if !closing.is_empty() {
                self.tiles.push(TerrainUpdate(0, vec![], closing));
            }
            self.goals.extend(agents.iter().map(|a| a.goal));
            self.orders
                .extend(agents.iter().enumerate().map(|(id, a)| (0, id, a.goal)));
        } else {
            // Store actual changes. Replaying a shuttle solver from authored
            // posts alone would miss completed tasks and reassigned targets.
            for (id, (a, old)) in agents.iter().zip(&mut self.goals).enumerate() {
                if a.goal != *old {
                    self.orders.push((tick, id, a.goal));
                    *old = a.goal;
                }
            }
            if grid.revision != self.revision {
                let changed = self
                    .blocked
                    .iter()
                    .zip(&grid.blocked)
                    .enumerate()
                    .filter_map(|(i, (old, new))| (old != new).then_some(i))
                    .collect();
                self.tiles
                    .push(TerrainUpdate(tick, changed, draining(grid)));
                self.blocked.clone_from(&grid.blocked);
            }
        }
        self.revision = grid.revision;
        if tick == total || tick.is_multiple_of(stride(agents.len(), total)) {
            self.frames.push(Frame {
                tick,
                poses: agents
                    .iter()
                    .flat_map(|a| {
                        if !a.active() {
                            return [VACANT, 0, 0];
                        }
                        [
                            (a.pos.x * 10.).round() as i32,
                            (a.pos.y * 10.).round() as i32,
                            (a.heading * 1000.).round() as i32,
                        ]
                    })
                    .collect(),
            });
        }
    }

    pub fn save(mut self, path: &Path, scene: &Scene, report: &Report) -> io::Result<()> {
        // Reconstruct tick-zero terrain by undoing the recorded toggles.
        for TerrainUpdate(_, changed, _) in &self.tiles {
            for &i in changed {
                self.blocked[i] = !self.blocked[i];
            }
        }
        let initial: Vec<_> = self
            .blocked
            .iter()
            .zip(&scene.grid.blocked)
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some(i))
            .collect();
        if !initial.is_empty() {
            self.tiles.insert(0, TerrainUpdate(0, initial, vec![]));
        }
        self.orders
            .retain(|&(tick, id, goal)| tick != 0 || scene.agents[id].goal != goal);
        #[derive(Serialize)]
        struct Data<'a> {
            version: u32,
            // Preserve exact 64-bit seed and order identity in JavaScript.
            seed: String,
            order: String,
            hz: u32,
            scene: &'a Scene,
            report: &'a Report,
            frames: Vec<Frame>,
            measurements: Vec<[u32; 3]>,
            orders: Vec<(u32, usize, Option<Vec2>)>,
            tiles: Vec<TerrainUpdate>,
            // Hull axes, arrival tolerance and speed limit, in world units.
            actors: Vec<[f32; 4]>,
        }
        let data = Data {
            version: 3,
            seed: report.seed.to_string(),
            order: report.order.to_string(),
            hz: HZ,
            scene,
            report,
            frames: self.frames,
            measurements: self.measurements,
            orders: self.orders,
            tiles: self.tiles,
            actors: scene
                .agents
                .iter()
                .map(|a| {
                    let half = scene.grid.half(a.kind);
                    [half.x, half.y, a.tolerance(), scene.grid.speed(a.kind)]
                })
                .collect(),
        };
        let mut out = io::BufWriter::new(std::fs::File::create(path)?);
        let template = include_str!("player.html")
            .replace("/*STYLE*/", include_str!("replay/player.css"))
            .replace("/*MODEL*/", include_str!("replay/model.js"))
            .replace("/*DRAW*/", include_str!("replay/draw.js"))
            .replace("/*CONTROLS*/", include_str!("replay/controls.js"));
        let (before, after) = template.split_once("/*DATA*/").unwrap();
        out.write_all(before.as_bytes())?;
        embedded_json(&mut out, &data)?;
        out.write_all(after.as_bytes())?;
        out.flush()
    }
}

fn embedded_json(out: &mut impl Write, data: &impl Serialize) -> io::Result<()> {
    // A script element closes at a literal closing tag, even for inert JSON.
    let bytes = serde_json::to_vec(data)?;
    let mut parts = bytes.split(|&b| b == b'<');
    out.write_all(parts.next().unwrap_or_default())?;
    for part in parts {
        out.write_all(br"\u003c")?;
        out.write_all(part)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_orders_and_deferred_closures_between_pose_samples() {
        let mut scene = crate::scenarios::build_ordered("gate", 0, 0).unwrap();
        let mut replay = Replay::default();
        let mut capture = |tick: u32, scene: &Scene| {
            replay.record(tick, &scene.agents, 7, 4, &scene.grid, 1.234, 0.91);
        };
        capture(1, &scene);
        scene.agents[0].goal = None;
        scene.grid.ground[5] = crate::Ground::Draining;
        scene.grid.blocked[3] = !scene.grid.blocked[3];
        scene.grid.revision += 1;
        capture(2, &scene);
        capture(3, &scene);
        scene.grid.ground[5] = crate::Ground::Firm;
        scene.grid.blocked[3] = !scene.grid.blocked[3];
        scene.grid.revision += 1;
        capture(4, &scene);
        assert_eq!(replay.measurements, vec![[1234, 910, 7]; 4]);
        assert_eq!(replay.orders.last(), Some(&(2, 0, None)));
        assert_eq!(
            replay.tiles,
            vec![
                TerrainUpdate(2, vec![3], vec![5]),
                TerrainUpdate(4, vec![3], vec![])
            ]
        );
        assert_eq!(replay.frames.len(), 2);
        assert_eq!(replay.frames[0].tick, 3);
        assert_eq!(replay.frames[1].tick, 4);
    }

    #[test]
    fn large_cases_cap_pose_count_including_final_frame() {
        for (n, ticks) in [(20, 600), (432, 18_000), (100_000, 1800)] {
            let interval = stride(n, ticks);
            assert!(ticks.div_ceil(interval) as usize * n <= POSE_BUDGET);
        }
    }

    #[test]
    fn a_passenger_keeps_its_index_without_drawing_at_the_origin() {
        let mut s = crate::scenarios::build_ordered("gate", 0, 0).unwrap();
        let mut replay = Replay::default();
        let original = s.agents[1];
        for tick in 1..=9 {
            s.agents[1] = if (4..=6).contains(&tick) {
                Agent {
                    group: u16::MAX,
                    goal: None,
                    ..original
                }
            } else {
                original
            };
            replay.record(tick, &s.agents, 0, 9, &s.grid, 0., 0.);
        }
        let frames = &replay.frames;
        assert_eq!(&frames[1].poses[3..6], &[VACANT, 0, 0]);
        assert_eq!(frames[0].poses, frames[2].poses);
        assert_eq!(frames[0].poses[6..], frames[1].poses[6..]);
    }

    #[test]
    fn labels_cannot_end_embedded_data() {
        let label = "a</script> <script>alert(1)</script>";
        let mut bytes = vec![];
        embedded_json(&mut bytes, &label).unwrap();
        assert!(!bytes.contains(&b'<'));
        assert_eq!(serde_json::from_slice::<String>(&bytes).unwrap(), label);
    }
}
