//! Local erosion on a connected shoreline. Water sources stay authored.
//! Persist only the new bed, so load, water queries and collision all see it.
use super::*;
use crate::game_logic::pathfinding::GridPos;
use generals_sim::pathfinding::PathfindCellType;
use generals_sim::terrain::{MAP_HEIGHT_SCALE, MAP_XY_FACTOR as STEP};

#[derive(Clone, Copy)]
struct Sample {
    level: f32,
    target: i32,
    wet: bool,
}

impl GameLogic {
    pub(in crate::game_logic) fn breach_banks(
        &mut self,
        impacts: &[(Vec3, f32)],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let owner = self.services.world_services.terrain().clone();
        let mut terrain = crate::write_or_recover(&owner);
        if !terrain.has_height_map() {
            return;
        }
        let grid = &mut self.pathfinding_system.grid;
        let mut changes = Vec::new();
        for &(center, radius) in impacts {
            if !center.is_finite() || radius <= 0. {
                continue;
            }
            let map = terrain.height_map();
            let (width, height) = map.extents();
            let border = map.border_size();
            let x0 = (center.x / STEP).round() as i32;
            let y0 = (center.z / STEP).round() as i32;
            if x0 < 0 || y0 < 0 || x0 >= width || y0 >= height {
                continue;
            }
            let reach = (radius / STEP).ceil() as i32 + 1;
            let side = (2 * reach + 1) as usize;
            let mut patch = vec![None; side * side];
            let mut flood = Vec::new();
            let coords = |i: usize| {
                (
                    x0 + (i % side) as i32 - reach,
                    y0 + (i / side) as i32 - reach,
                )
            };
            // Only the inner pressure core can cut a bank. Seed from actual
            // water, never a dry low spot behind a ridge or across a road.
            for (i, entry) in patch.iter_mut().enumerate() {
                let (x, y) = coords(i);
                if x <= 0 || y <= 0 || x >= width - 2 * border - 1 || y >= height - 2 * border - 1 {
                    continue;
                }
                let (wx, wz) = (x as f32 * STEP, y as f32 * STEP);
                let Some(level) = terrain.regions().water_height_at_location(wx, wz) else {
                    continue;
                };
                let point = Vec3::new(wx, level, wz);
                if !level.is_finite() || (center.y - level).abs() > 9. {
                    continue;
                }
                let raw = map.get_raw_map_height(x, y);
                let ground = raw as f32 * MAP_HEIGHT_SCALE;
                let wet = ground < level;
                let power = 1. - center.distance_squared(point) / (radius * radius);
                let cut = 9. * power.max(0.).powi(2);
                if !wet && (cut <= ground - level || level <= MAP_HEIGHT_SCALE) {
                    continue;
                }
                if grid.is_point_on_wall(point)
                    || grid.cell_type(grid.world_to_grid(point)) == PathfindCellType::Obstacle
                    || grid.crosses_solid_span(terrain.geometry(), point + Vec3::Y * 100., point)
                {
                    continue;
                }
                let target = ((ground - cut).max(level - 4.) / MAP_HEIGHT_SCALE).floor() as i32;
                *entry = Some(Sample {
                    level,
                    target: target.max(1),
                    wet,
                });
                if wet {
                    flood.push(i);
                }
            }
            while let Some(i) = flood.pop() {
                let Some(cell) = patch[i] else { continue };
                for n in [
                    (i % side != 0).then(|| i - 1),
                    (i % side + 1 < side).then_some(i + 1),
                    i.checked_sub(side),
                    (i + side < patch.len()).then_some(i + side),
                ]
                .into_iter()
                .flatten()
                {
                    let Some(next) = patch[n].as_mut() else {
                        continue;
                    };
                    if next.wet || (next.level - cell.level).abs() > 0.01 {
                        continue;
                    }
                    next.wet = true;
                    let (nx, ny) = coords(n);
                    terrain.set_raw_map_height_with_effects(nx, ny, next.target, &mut |c| {
                        changes.push(c)
                    });
                    flood.push(n);
                }
            }
        }
        if changes.is_empty() {
            return;
        }
        // Cells sample their four corners. Preserve structures, walls and
        // bridge layers and rebuild connectivity once for the whole salvo.
        let size = grid.grid_size();
        let mut changed = false;
        for c in &changes {
            let pos = Vec3::new(c.playable_x as f32 * STEP, 0., c.playable_y as f32 * STEP);
            let lo = grid.world_to_grid(pos - Vec3::splat(STEP + size));
            let hi = grid.world_to_grid(pos + Vec3::splat(STEP));
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let at = GridPos::new(x, y);
                    if !matches!(
                        grid.cell_type(at),
                        PathfindCellType::Clear | PathfindCellType::Cliff
                    ) {
                        continue;
                    }
                    let p = grid.origin() + Vec3::new(x as f32 * size, 0., y as f32 * size);
                    if [(0., 0.), (size, 0.), (0., size), (size, size)]
                        .into_iter()
                        .any(|(dx, dz)| {
                            terrain
                                .regions()
                                .underwater_height_at(p.x + dx, p.z + dz, terrain.height_map())
                                .is_some()
                        })
                    {
                        grid.set_cell_type(at, PathfindCellType::Water);
                        changed = true;
                    }
                }
            }
        }
        // The newly opened cells feed a finite sheet of water into the local
        // solver. A higher bank downstream can still stop that sheet.
        for change in &changes {
            let p = glam::Vec2::new(change.playable_x as f32, change.playable_y as f32) * STEP;
            self.battle.environment.landscape.ground.wet(p, 0.75);
        }
        drop(terrain);
        if changed {
            grid.rebuild_terrain_zones();
            grid.rebuild_path_zones();
        }
        if let Some(receiver) = effects.terrain.as_deref_mut() {
            receiver.accepted_heights(&changes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_only_follows_the_connected_cut_and_respects_an_intact_ridge() {
        let mut world = GameLogic::new();
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        let mut map = game_engine::map_data::MapData::new();
        map.width = 24;
        map.height = 24;
        map.heightmap = (0..24 * 24)
            .map(|i| match i % 24 {
                0..=8 => 8,
                12 => 70,
                _ => 17,
            })
            .collect();
        let mut water = generals_sim::terrain::WaterGridState::default();
        water.enabled = true;
        water.set_resolution(24., 24., 10.);
        water.set_height(10.);
        {
            let mut terrain = world.services.world_services.terrain().write().unwrap();
            assert!(terrain.load_map_geometry(map).is_empty());
            terrain.regions_mut().restore_water_grid_state(water);
        }
        let bank = Vec3::new(100., 10., 100.);
        let far = bank + 30. * Vec3::X;
        assert!(!world.is_underwater_at(bank));
        let grid = &world.pathfinding_system.grid;
        let cell = grid.world_to_grid(bank);
        world.breach_banks(&[(bank, 60.)], &mut Default::default());
        assert!(world.is_underwater_at(bank));
        assert!(
            world
                .battle.environment.landscape
                .ground
                .iter()
                .any(|(_, cell)| cell.water > 0.)
        );
        assert!(!world.is_underwater_at(far));
        assert!(!world.is_underwater_at(bank + Vec3::Z * 80.));
        assert_eq!(
            world.pathfinding_system.grid.cell_type(cell),
            PathfindCellType::Water
        );
    }
}
