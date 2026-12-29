//! Local, data-only movement trace import. Imported runs are never accepted
//! as a published seed pack or mixed into the synthetic reference standings.
use crate::{
    Agent, Grid, Ground, HZ, Kind, Profile, Scene,
    scenarios::{GroundChange, Lifetime, TerrainChange},
};
use glam::Vec2;
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Capture {
    schema: String,
    hz: u32,
    ticks: u32,
    width: usize,
    height: usize,
    cell: f32,
    blocked: Vec<usize>,
    changes: Vec<(u32, bool, Vec<usize>)>,
    surface: Vec<(u32, Ground, Vec<usize>)>,
    units: BTreeMap<usize, Unit>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unit {
    kind: Kind,
    group: u16,
    pos: Vec2,
    velocity: Vec2,
    heading: f32,
    half: Vec2,
    speed: f32,
    acceleration: f32,
    turn_rate: f32,
    spawn: u32,
    remove: Option<u32>,
    orders: Vec<(u32, Vec2)>,
}

pub fn load(path: &Path) -> Result<Scene, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
        return Err("trace exceeds 32 MiB".into());
    }
    let capture: Capture = serde_json::from_reader(std::io::BufReader::new(file))
        .map_err(|e| format!("invalid trace: {e}"))?;
    capture.validate()
}

impl Capture {
    fn validate(self) -> Result<Scene, String> {
        if self.schema != "traffic-trace-1"
            || self.hz != HZ
            || !(HZ / 2..=54000).contains(&self.ticks)
            || !(1..=1024).contains(&self.width)
            || !(1..=1024).contains(&self.height)
            || !(2.0..=32.).contains(&self.cell)
            || self.units.is_empty()
            || self.units.len() > 10000
        {
            return Err("unsupported trace header or dimensions".into());
        }
        let mut scene = Scene {
            name: "game-trace",
            grid: Grid::new(self.width, self.height, self.cell),
            rules: Default::default(),
            redirect: None,
            agents: Vec::new(),
            ticks: self.ticks,
        };
        let limit = Vec2::new(self.width as f32, self.height as f32) * self.cell;
        let inside = |p: Vec2| p.cmpge(Vec2::ZERO).all() && p.cmplt(limit).all();
        let valid = |t: u32, cells: &[usize]| {
            t < self.ticks && cells.iter().all(|&i| i < self.width * self.height)
        };
        if !valid(0, &self.blocked) {
            return Err("invalid terrain index".into());
        }
        for i in self.blocked {
            scene.grid.blocked[i] = true;
        }
        for (tick, blocked, cells) in self.changes {
            if !valid(tick, &cells) {
                return Err("invalid terrain revision".into());
            }
            scene.rules.changes.push(TerrainChange {
                tick,
                cells,
                blocked,
            });
        }
        for (tick, ground, cells) in self.surface {
            if !valid(tick, &cells) || ground == Ground::Draining {
                return Err("invalid surface change".into());
            }
            if tick == 0 {
                for i in cells {
                    scene.grid.ground[i] = ground;
                }
            } else {
                scene.rules.ground_changes.push(GroundChange {
                    tick,
                    cells,
                    ground,
                });
            }
        }
        // A recorded squad can lose one member before another. Split only
        // actors with distinct lifetimes or release times into separate cohorts.
        let mut groups = BTreeMap::new();
        for (source, u) in self.units {
            let id = scene.agents.len();
            let remove = u.remove.unwrap_or(u32::MAX);
            let start = u.orders.first().map_or(u.spawn, |o| o.0);
            if u.spawn >= self.ticks
                || remove <= u.spawn
                || !inside(u.pos)
                || !u.heading.is_finite()
                || u.velocity.length() > 1000.
                || u.half.min_element() < 1.
                || u.half.max_element() > 100.
                || !(0.01..=1000.).contains(&u.speed)
                || !(0.0..=10000.).contains(&u.acceleration)
                || !(0.0..=100.).contains(&u.turn_rate)
                || u.orders
                    .iter()
                    .any(|&(t, g)| t < u.spawn || t >= remove || t >= self.ticks || !inside(g))
                || u.orders.windows(2).any(|w| w[0].0 >= w[1].0)
            {
                return Err(format!(
                    "invalid pose, profile, or order for trace actor {source}"
                ));
            }
            let profile = Profile {
                half: u.half,
                speed: u.speed,
                acceleration: u.acceleration,
                turn_rate: u.turn_rate,
            };
            let slot = scene
                .grid
                .objective
                .profiles
                .get_mut(u.kind as usize)
                .ok_or("unsupported trace unit class")?;
            if slot.is_some_and(|prior| prior != profile) {
                return Err("use one initial movement profile per unit class".into());
            }
            *slot = Some(profile);
            let next = groups.len() as u16;
            let group = *groups
                .entry((u.group, u.spawn, remove, start))
                .or_insert_with(|| {
                    if u.spawn > 0 || remove < self.ticks {
                        scene.rules.lifetimes.push(Lifetime {
                            group: next,
                            spawn: u.spawn,
                            remove,
                        });
                    }
                    if start > u.spawn {
                        scene.rules.releases.push((next, start));
                    }
                    next
                });
            let goal = u.orders.last().map(|e| e.1);
            for (t, p) in u.orders {
                scene.rules.trace_orders.push((t, id, p));
            }
            let a = Agent {
                kind: u.kind,
                group,
                pos: u.pos,
                velocity: u.velocity,
                heading: u.heading,
                goal,
            };
            if u.spawn == 0 && crate::physics::hits_wall(&scene.grid, &a) {
                return Err(format!(
                    "trace actor {source} starts inside blocked terrain"
                ));
            }
            scene.agents.push(a);
        }
        scene.rules.trace_orders.sort_by_key(|e| e.0);
        if !scene.agents.iter().any(|a| {
            a.goal.is_some()
                && !scene
                    .rules
                    .lifetimes
                    .iter()
                    .any(|e| e.group == a.group && e.remove < scene.ticks)
        }) {
            return Err("trace needs a surviving movement order".into());
        }
        Ok(scene)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn sample() -> Value {
        json!({"schema":"traffic-trace-1","hz":30,"width":40,"height":20,"cell":10,"ticks":90,
            "blocked":[12],"changes":[[55,true,[120]]],"surface":[[2,"Exposed",[70]],[31,"Firm",[70]]],
            "units":{"42":{"kind":"Car","group":1,"pos":[45,70],"velocity":[0,0],"heading":0,
                "half":[14,7],"speed":60,"acceleration":1000,"turn_rate":3.2,
                "spawn":0,"remove":null,"orders":[[5,[210,70]],[50,[300,90]]]}}})
    }
    fn parse(v: Value) -> Result<Scene, String> {
        serde_json::from_value::<Capture>(v)
            .map_err(|e| e.to_string())?
            .validate()
    }

    #[test]
    fn current_orders_and_surfaces_are_visible_on_the_exact_recorded_tick() {
        let s = parse(sample()).unwrap();
        crate::evaluation::run(
            &s,
            0,
            |tick, g, a, _| {
                assert_eq!(g.half(Kind::Car), Vec2::new(14., 7.));
                assert_eq!(g.speed(Kind::Car), 60.);
                assert_eq!(
                    a[0].goal,
                    match tick {
                        0..5 => None,
                        5..50 => Some(Vec2::new(210., 70.)),
                        _ => Some(Vec2::new(300., 90.)),
                    }
                );
                assert_eq!(g.ground[70] == Ground::Exposed, (2..31).contains(&tick));
                assert_eq!(g.blocked[120], tick >= 55);
            },
            None,
        )
        .unwrap();
    }

    #[test]
    fn malformed_traces_cannot_address_missing_tiles_or_reorder_commands() {
        for (pointer, value) in [
            ("/width", json!(1000000)),
            ("/hz", json!(24)),
            ("/changes/0/2/0", json!(800)),
            ("/units/42/orders/1/0", json!(4)),
            ("/units/42/speed", json!(0)),
            ("/units/42/pos", json!([-1, 0])),
        ] {
            let mut input = sample();
            *input.pointer_mut(pointer).unwrap() = value;
            assert!(parse(input).is_err(), "{pointer}");
        }
    }
    #[test]
    fn late_spawns_receive_only_orders_already_issued() {
        let mut input = sample();
        input["units"]["42"]["spawn"] = json!(3);
        let s = parse(input).unwrap();
        crate::evaluation::run(
            &s,
            0,
            |tick, _, a, _| {
                assert_eq!(a[0].active(), tick >= 3);
                assert_eq!(a[0].goal.is_none(), tick < 5);
            },
            None,
        )
        .unwrap();
    }
}
