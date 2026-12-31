//! Shared approaches for parallel vehicle orders crossing several walls.
//! Detect the geometry once, before the front rank is too close to turn.
use glam::Vec2;
use traffic_challenge::{Agent, Grid, Kind};

struct Wall {
    enter: f32,
    leave: f32,
    openings: Vec<(f32, f32)>,
}

fn walls(grid: &Grid, axis: usize, lead: f32) -> Option<Vec<Wall>> {
    let size = [grid.width as i32, grid.height as i32];
    let span = size[1 - axis];
    let solid = |i, j| {
        if axis == 0 {
            grid.solid(i, j)
        } else {
            grid.solid(j, i)
        }
    };
    let mut walls = Vec::new();
    let mut i = 0;
    while i < size[axis] {
        if !(0..span).any(|j| solid(i, j)) {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < size[axis] && (0..span).all(|j| solid(i, j) == solid(start, j)) {
            i += 1;
        }
        let mut openings = Vec::new();
        let mut j = 0;
        while j < span {
            if solid(start, j) {
                j += 1;
                continue;
            }
            let low = j;
            while j < span && !solid(start, j) {
                j += 1;
            }
            openings.push((low as f32 * grid.cell, j as f32 * grid.cell));
        }
        // Leave single interior passages and perforated dividers to
        // Crossing and Router. A solid island has a road on either edge.
        let island =
            openings.len() == 2 && openings[0].0 == 0. && openings[1].1 == span as f32 * grid.cell;
        if openings.len() != 1 && !island {
            return None;
        }
        let enter = start as f32 * grid.cell - lead;
        let leave = i as f32 * grid.cell + lead;
        if walls.last().is_some_and(|w: &Wall| w.leave >= enter) {
            return None;
        }
        walls.push(Wall {
            enter,
            leave,
            openings,
        });
    }
    match walls.as_slice() {
        [] => None,
        [w] if w.openings.len() == 1 => None,
        _ => Some(walls),
    }
}

/// Each path is a stack, so the next corner can be popped in constant time.
pub(super) fn assign(grid: &Grid, actors: &[Agent], paths: &mut [Option<Vec<Vec2>>]) -> bool {
    let Some(first) = actors.first() else {
        return false;
    };
    if actors.len() > 128 || actors.len() != paths.len() {
        return false;
    }
    let Some(goal) = first.goal else { return false };
    let d = goal - first.pos;
    let x = usize::from(d.y.abs() > d.x.abs());
    let y = 1 - x;
    let mut bands = [(f32::INFINITY, f32::NEG_INFINITY); 2];
    let mut near = f32::NEG_INFINITY;
    let mut far = f32::INFINITY;
    let mut width = 0f32;
    for a in actors {
        let Some(goal) = a.goal else { return false };
        if !a.active() || a.kind == Kind::Infantry || (goal[y] - a.pos[y]).abs() > 0.01 {
            return false;
        }
        near = near.max(a.pos[x].min(goal[x]));
        far = far.min(a.pos[x].max(goal[x]));
        width = width.max(grid.half(a.kind).y);
        let band = &mut bands[usize::from(goal[x] > a.pos[x])];
        band.0 = band.0.min(a.pos[y]);
        band.1 = band.1.max(a.pos[y]);
    }

    let Some(walls) = walls(grid, x, 4. * grid.cell) else {
        return false;
    };
    if walls[0].enter <= near
        || walls.last().is_none_or(|w| w.leave >= far)
        || walls
            .iter()
            .flat_map(|w| &w.openings)
            .any(|&(l, h)| h - l <= 2. * width)
    {
        return false;
    }

    let opposed = bands.iter().all(|b| b.0.is_finite());
    let positive_high = bands[0].0 + bands[0].1 < bands[1].0 + bands[1].1;
    for (a, path) in actors.iter().zip(paths) {
        let positive = a.pos[x] <= near;
        let (min, max) = bands[usize::from(positive)];
        let (mid, radius) = ((min + max) * 0.5, (max - min) * 0.5);
        let mut lane = Vec::with_capacity(2 * walls.len());
        for wall in &walls {
            // Opposing columns pass on different sides of an island.
            // Preserve lateral order, compressing only as much as needed.
            let high = wall.openings.len() == 2
                && if opposed {
                    positive == positive_high
                } else {
                    mid > (wall.openings[0].1 + wall.openings[1].0) * 0.5
                };
            let (l, h) = wall.openings[usize::from(high)];
            let margin = (3. * grid.cell).max(width).min((h - l) * 0.5);
            let range = ((h - l) * 0.5 - margin).min(radius);
            let center = mid.clamp(
                (l + margin + range).min((l + h) * 0.5),
                (h - margin - range).max((l + h) * 0.5),
            );
            let mut point = Vec2::ZERO;
            point[y] = center + range * (a.pos[y] - mid) / radius.max(1.);
            point[x] = wall.enter;
            lane.push(point);
            point[x] = wall.leave;
            lane.push(point);
        }
        if positive {
            lane.reverse();
        }
        *path = Some(lane);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use traffic_challenge::scenarios;

    #[test]
    fn opposing_orders_split_around_an_island_on_either_axis() {
        for axis in 0..2 {
            let point = |x, y| {
                if axis == 0 {
                    Vec2::new(x, y)
                } else {
                    Vec2::new(y, x)
                }
            };
            let mut grid = Grid::new(50, 50, 10.);
            for x in 20..30 {
                for y in 20..30 {
                    grid.block(x, y);
                }
            }
            let mut a = scenarios::build("open", 0).unwrap().agents[0];
            a.pos = point(60., 240.);
            a.goal = Some(point(440., 240.));
            let mut b = a;
            b.pos = point(440., 260.);
            b.goal = Some(point(60., 260.));
            let mut paths = [None, None];
            assert!(assign(&grid, &[a, b], &mut paths));
            let first = paths[0].as_ref().unwrap().last().unwrap();
            let second = paths[1].as_ref().unwrap().last().unwrap();
            assert!(first[axis] < 200. && first[1 - axis] < 200.);
            assert!(second[axis] > 300. && second[1 - axis] > 300.);
            b.goal = Some(point(60., 150.));
            assert!(!assign(&grid, &[a, b], &mut paths));
            assert!(!assign(&Grid::new(50, 50, 10.), &[a], &mut [None]));
        }
    }
}
