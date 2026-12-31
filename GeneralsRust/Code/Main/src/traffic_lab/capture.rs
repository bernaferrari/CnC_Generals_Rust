//! Local movement inputs for the standalone Traffic Challenge judge. Observe
//! actual command dispatch, before integration. Never feed a recorded trajectory
//! to a planner. No object names, player identifiers or art are exported.
use super::*;
use crate::game_logic::pathfinding::{GridPos, PathfindingGrid};
use generals_sim::pathfinding::SURFACE_GROUND;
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

/// Traffic Challenge has one solid layer and tests each hull against it.
/// Match rank_routes::open_ground, without inflating walls or baking moving
/// units into the terrain. The save mask alone omits surface restrictions
/// and the playable boundary (AIPathfind.cpp:4734–4756, 5189–5192).
fn ground_block_mask(grid: &PathfindingGrid) -> Vec<bool> {
    let mut mask = Vec::with_capacity((grid.width() * grid.height()) as usize);
    for y in 0..grid.height() {
        for x in 0..grid.width() {
            let cell = GridPos::new(x, y);
            mask.push(
                !grid.in_logical_extent(cell)
                    || grid.is_static_blocked(cell)
                    || !grid.cell_passable_for(cell, SURFACE_GROUND, false),
            );
        }
    }
    mask
}

impl Capture {
    fn new(world: &GameLogic, ticks: u32) -> Self {
        let grid = &world.pathfinding_system.grid;
        let mask = ground_block_mask(grid);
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
        let mask = ground_block_mask(grid);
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
    let scene = scenes::all()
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

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::pathfinding::PathfindCellType;

    #[test]
    fn trace_blocks_ground_barriers_in_row_order_without_changing_the_save_mask() {
        let mut world = GameLogic::new();
        let grid = &mut world.pathfinding_system.grid;
        *grid = PathfindingGrid::new_with_origin(Vec3::new(-20., 0., 10.), 50., 20., 10.);
        grid.set_logical_extent(GridPos::new(1, 0), GridPos::new(4, 1));
        grid.set_cell_type(GridPos::new(1, 0), PathfindCellType::Cliff);
        grid.set_cell_type(GridPos::new(2, 0), PathfindCellType::Water);
        grid.set_cell_type(GridPos::new(3, 0), PathfindCellType::Rubble);
        grid.set_cell_obstacle(GridPos::new(1, 1), true, false);
        grid.set_cell_type(GridPos::new(2, 1), PathfindCellType::BridgeImpassable);
        grid.set_cell_type(GridPos::new(3, 1), PathfindCellType::Impassable);
        grid.set_dynamic_blocked(GridPos::new(4, 1), true);

        let trace = Capture::new(&world, 60);
        assert_eq!(trace.blocked, [0, 1, 2, 3, 5, 6, 7, 8]);
        // Save data preserves cell types separately. Only hard obstacles
        // belong in its original boolean mask, even after recording.
        assert_eq!(
            world.pathfinding_system.grid.export_static_block_mask(),
            [false, false, false, false, false, false, true, true, true, false]
        );
    }

    #[test]
    fn trace_revisions_sample_ground_and_extent_changes_at_two_hz() {
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(30., 20., 10.);
        let mut trace = Capture::new(&world, 60);
        assert!(trace.blocked.is_empty());
        let grid = &mut world.pathfinding_system.grid;
        grid.set_cell_type(GridPos::new(1, 0), PathfindCellType::Water);
        grid.set_logical_extent(GridPos::new(0, 0), GridPos::new(1, 1));
        trace.observe(1, &world, &SCENES[0], &[]);
        assert!(trace.changes.is_empty());
        trace.observe(15, &world, &SCENES[0], &[]);
        let grid = &mut world.pathfinding_system.grid;
        grid.set_cell_type(GridPos::new(1, 0), PathfindCellType::Cliff);
        grid.set_logical_extent(GridPos::new(0, 0), GridPos::new(2, 1));
        grid.set_cell_type(GridPos::new(0, 1), PathfindCellType::Cliff);
        trace.observe(30, &world, &SCENES[0], &[]);
        trace.observe(45, &world, &SCENES[0], &[]);
        let json = serde_json::to_value(trace).unwrap();
        assert_eq!(json["schema"], "traffic-trace-1");
        assert_eq!(
            json["changes"],
            serde_json::json!([[15, true, [1, 2, 5]], [30, false, [2, 5]], [30, true, [3]]])
        );
    }
}
