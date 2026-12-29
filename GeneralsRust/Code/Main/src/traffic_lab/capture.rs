//! Local movement inputs for the standalone Traffic Challenge judge. Observe
//! actual command dispatch, before integration. Never feed a recorded trajectory
//! to a planner. No object names, player identifiers or art are exported.
use super::*;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
struct Unit {
    kind: &'static str,
    group: usize,
    pos: Vec2,
    velocity: Vec2,
    heading: f32,
    half: Vec2,
    speed: f32,
    turn_rate: f32,
    acceleration: f32,
    spawn: u32,
    remove: Option<u32>,
    orders: Vec<(u32, Vec2)>,
}
#[derive(Serialize)]
pub(super) struct Capture {
    schema: &'static str,
    hz: usize,
    ticks: u32,
    width: i32,
    height: i32,
    cell: f32,
    blocked: Vec<usize>,
    changes: Vec<(u32, bool, Vec<usize>)>,
    surface: Vec<(u32, &'static str, Vec<usize>)>,
    units: BTreeMap<usize, Unit>,
    #[serde(skip)]
    mask: Vec<bool>,
    #[serde(skip)]
    previous: BTreeMap<usize, &'static str>,
}

impl Capture {
    fn new(world: &GameLogic, ticks: u32) -> Self {
        let grid = &world.pathfinding_system.grid;
        let mask = grid.export_static_block_mask();
        Self {
            schema: "traffic-trace-1",
            hz: HZ,
            ticks,
            width: grid.width(),
            height: grid.height(),
            cell: grid.grid_size(),
            blocked: mask
                .iter()
                .enumerate()
                .filter_map(|(i, b)| b.then_some(i))
                .collect(),
            mask,
            units: BTreeMap::new(),
            changes: vec![],
            surface: vec![],
            previous: BTreeMap::new(),
        }
    }

    pub(super) fn observe(
        &mut self,
        tick: u32,
        world: &GameLogic,
        scene: &Scene,
        actors: &[Actor],
    ) {
        let grid = &world.pathfinding_system.grid;
        let origin = grid.origin().xz();
        for (id, actor) in actors.iter().enumerate() {
            let Some(unit) = world.host_object(actor.id).filter(|o| o.is_alive()) else {
                if let Some(old) = self.units.get_mut(&id) {
                    old.remove.get_or_insert(tick);
                }
                continue;
            };
            let record = self.units.entry(id).or_insert_with(|| Unit {
                group: actor.squad,
                kind: if actor.man {
                    "Infantry"
                } else if scene.squads[actor.squad].0.trim_start_matches('-') == TANK {
                    "Tank"
                } else {
                    "Car"
                },
                pos: unit.get_position().xz() - origin,
                heading: -unit.get_orientation(),
                velocity: unit.physical_velocity().xz(),
                half: actor.half,
                speed: unit.effective_max_speed(),
                turn_rate: unit.effective_turn_rate(),
                acceleration: unit.effective_acceleration(),
                spawn: tick,
                remove: None,
                orders: vec![],
            });
            if let Some(goal) = actor.goal
                && record
                    .orders
                    .last()
                    .is_none_or(|(_, g)| *g != goal - origin)
            {
                record.orders.push((tick, goal - origin));
            }
        }
        // The lab samples terrain at 2 Hz. Transient effects are quantized to
        // this interval. Avoid copying a whole map on every logic step.
        if !tick.is_multiple_of(HZ as u32 / 2) {
            return;
        }
        let mask = grid.export_static_block_mask();
        for solid in [false, true] {
            let cells: Vec<_> = self
                .mask
                .iter()
                .zip(&mask)
                .enumerate()
                .filter_map(|(i, (old, new))| (old != new && *new == solid).then_some(i))
                .collect();
            if !cells.is_empty() {
                self.changes.push((tick, solid, cells));
            }
        }
        self.mask = mask;
        let mut surface = BTreeMap::new();
        for (p, c) in world.battle.environment.landscape.ground.iter() {
            let at = grid.world_to_grid(Vec3::new(p.x, 0., p.y));
            if at.x < 0 || at.y < 0 || at.x >= self.width || at.y >= self.height {
                continue;
            }
            let i = (at.y * self.width + at.x) as usize;
            if c.heat > 0.1 || c.gas + c.fallout > 0.05 {
                surface.insert(i, "Exposed");
            } else if c.ice + c.water + c.damp > 0.1 {
                surface.entry(i).or_insert("Mud");
            }
        }
        let clear: Vec<_> = self
            .previous
            .keys()
            .copied()
            .filter(|i| !surface.contains_key(i))
            .collect();
        if !clear.is_empty() {
            self.surface.push((tick, "Firm", clear));
        }
        for tag in ["Mud", "Exposed"] {
            let cells: Vec<_> = surface
                .iter()
                .filter_map(|(&i, &g)| (g == tag && self.previous.get(&i) != Some(&g)).then_some(i))
                .collect();
            if !cells.is_empty() {
                self.surface.push((tick, tag, cells));
            }
        }
        self.previous = surface;
    }
}

pub fn export(name: &str, path: &str) -> Result<String, String> {
    let scene = SCENES
        .iter()
        .chain(CROSSINGS)
        .find(|s| s.name == name)
        .ok_or("unknown traffic lab scene")?;
    let definitions =
        RetailWorldDefinitions::load_for_verification().map_err(|e| format!("{e:?}"))?;
    let mut world = field(&definitions)?;
    let (player, foe) = participants(&world)?;
    if let Some(gate) = &scene.gate {
        gate.install(&mut world);
    }
    let mut actors = spawn_squads(&mut world, scene, player, foe)?;
    let mut capture = Capture::new(&world, scene.ticks);
    simulate(
        &mut world,
        player,
        scene,
        &mut actors,
        &Diagnostics::from_env(),
        Some(&mut capture),
    )?;
    let bytes = serde_json::to_vec(&capture).map_err(|e| e.to_string())?;
    use std::io::Write;
    std::fs::File::create_new(path)
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|e| format!("{path}: {e}"))?;
    Ok(format!(
        "{} units over {} ticks saved to {path}",
        capture.units.len(),
        scene.ticks
    ))
}
