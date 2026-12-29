//! The ground a group can settle on: what can be reached on foot from where
//! the player clicked, without a long way round. The other side of a cliff or
//! a wall may be close by, but it is not the same place.
use super::*;
use glam::Vec2;

const FAR: u32 = u32::MAX;

pub(crate) struct Camp {
    low: Vec2,
    cell: f32,
    side: i32,
    /// For every cell the nearest one to stand on, for men and for hulls.
    men: Vec<u32>,
    hulls: Vec<u32>,
}

impl PathfindingGrid {
    /// `None` when nobody could stand anywhere near `click`.
    pub(crate) fn camp(
        &self,
        click: Vec2,
        from: Vec2,
        radius: f32,
        surfaces: u32,
        parking_area: Option<f32>,
    ) -> Option<Camp> {
        let cell = self.grid_size;
        let reach = (radius / cell).ceil().clamp(4., 90.) as i32;
        let side = 2 * reach + 1;
        let middle = self.world_to_grid(Vec3::new(click.x, 0., click.y));
        let low = self.cell_corner_xz(GridPos::new(middle.x - reach, middle.y - reach));
        let centre = |i: u32| {
            low + (Vec2::new((i as i32 % side) as f32, (i as i32 / side) as f32) + 0.5) * cell
        };
        let open: Vec<bool> = (0..side * side)
            .map(|i| {
                let pos = GridPos::new(middle.x - reach + i % side, middle.y - reach + i / side);
                self.is_valid_pos(pos) && self.cell_passable_for(pos, surfaces, false)
            })
            .collect();
        // A click on a cliff or a roof means the ground next to it, rather on
        // the side the group comes from.
        let start = (0..open.len() as u32)
            .filter(|&i| open[i as usize])
            .min_by(|&a, &b| {
                let cost = |i| {
                    if i as i32 == reach * side + reach {
                        0.
                    } else {
                        centre(i).distance(click) + 0.3 * centre(i).distance(from)
                    }
                };
                cost(a).total_cmp(&cost(b))
            })?;
        let around = |i: u32| {
            let (x, y) = (i as i32 % side, i as i32 / side);
            [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (-1, 1),
                (1, -1),
                (-1, -1),
            ]
            .into_iter()
            .filter_map(move |(dx, dy)| {
                let (x, y) = (x + dx, y + dy);
                (x >= 0 && y >= 0 && x < side && y < side)
                    .then_some((y * side + x) as u32)
                    .map(|k| (k, if dx * dy == 0 { 10 } else { 14 }))
            })
        };
        // Walking distance from there.
        let mut walk = vec![FAR; open.len()];
        let mut edge = BinaryHeap::new();
        walk[start as usize] = 0;
        edge.push(std::cmp::Reverse((0u32, start)));
        while let Some(std::cmp::Reverse((d, i))) = edge.pop() {
            if d > walk[i as usize] {
                continue;
            }
            for (k, step) in around(i) {
                if open[k as usize] && d + step < walk[k as usize] {
                    walk[k as usize] = d + step;
                    edge.push(std::cmp::Reverse((d + step, k)));
                }
            }
        }
        let mut good: Vec<bool> = (0..open.len() as u32)
            .map(|i| {
                let straight = centre(i).distance(centre(start)) / cell * 10.;
                walk[i as usize] != FAR && walk[i as usize] as f32 <= straight * 1.4 + 40.
            })
            .collect();
        if let Some(area) = parking_area {
            // Only leave narrow connectors empty. A constrained site can
            // still use the entire footprint if the ranks need the space.
            const PASSAGE_WIDTH: f32 = 160.;
            reserve_passages(&open, &mut good, side, cell, PASSAGE_WIDTH, area);
        }
        let nearest = |fit: &dyn Fn(u32) -> bool| {
            let mut next: Vec<u32> = (0..good.len() as u32)
                .map(|i| if fit(i) { i } else { FAR })
                .collect();
            let mut queue: std::collections::VecDeque<u32> =
                next.iter().copied().filter(|&i| i != FAR).collect();
            while let Some(i) = queue.pop_front() {
                for (k, _) in around(i) {
                    if next[k as usize] == FAR {
                        next[k as usize] = next[i as usize];
                        queue.push_back(k);
                    }
                }
            }
            next
        };
        let men = nearest(&|i| good[i as usize]);
        let roomy = nearest(&|i| {
            good[i as usize] && around(i).count() == 8 && around(i).all(|(k, _)| open[k as usize])
        });
        let hulls = if roomy[start as usize] == FAR {
            men.clone()
        } else {
            roomy
        };
        Some(Camp {
            low,
            cell,
            side,
            men,
            hulls,
        })
    }
}

impl Camp {
    /// `p` itself if one can stand there, else the nearest such place.
    pub(crate) fn settle(&self, p: Vec2, hull: bool) -> Vec2 {
        let c = ((p - self.low) / self.cell)
            .floor()
            .clamp(Vec2::ZERO, Vec2::splat((self.side - 1) as f32));
        let i = (c.y as i32 * self.side + c.x as i32) as u32;
        let to = if hull { &self.hulls } else { &self.men }[i as usize];
        if to == i || to == FAR {
            return p.clamp(self.low, self.low + self.side as f32 * self.cell);
        }
        let corner = self.low
            + Vec2::new(
                (to as i32 % self.side) as f32,
                (to as i32 / self.side) as f32,
            ) * self.cell;
        p.clamp(corner + 1., corner + self.cell - 1.)
    }

    pub(crate) fn holds(&self, p: Vec2, hull: bool) -> bool {
        self.settle(p, hull).distance_squared(p) < 0.01
    }
}

/// Keep a through lane clear of formation posts without blocking travel.
/// Scan each row, column and diagonal once. Only a run with an obstacle at
/// both ends counts, so the edge of this local sample cannot create a wall.
fn reserve_passages(
    open: &[bool],
    good: &mut [bool],
    side: i32,
    cell: f32,
    width: f32,
    formation_area: f32,
) {
    let mut constrained = vec![0u8; open.len()];
    for (axis, (dx, dy)) in [(1, 0), (0, 1), (1, 1), (-1, 1)].into_iter().enumerate() {
        let step = cell
            * if axis < 2 {
                1.
            } else {
                std::f32::consts::SQRT_2
            };
        let limit = (width / step).floor() as i32;
        for (i, &free) in open.iter().enumerate() {
            if free {
                continue;
            }
            let (x, y) = (i as i32 % side, i as i32 / side);
            for d in 1..=limit + 1 {
                let (column, row) = (x + dx * d, y + dy * d);
                if !(0..side).contains(&column) || row >= side {
                    break;
                }
                if !open[(column + row * side) as usize] {
                    for k in 1..d {
                        constrained[(i as i32 + k * (dx + dy * side)) as usize] |= 1 << axis;
                    }
                    break;
                }
            }
        }
    }
    // A small courtyard is a destination. A through road is pinched across
    // its width but remains open along its length.
    let through = |mask: u8| (mask ^ (mask >> 1)) & 0b0101 != 0;
    let space = good
        .iter()
        .zip(&constrained)
        .filter(|&(&ok, &mask)| ok && !through(mask))
        .count();
    if space as f32 * cell * cell >= formation_area {
        for (ok, mask) in good.iter_mut().zip(constrained) {
            *ok &= !through(mask);
        }
    }
}

#[test]
fn mass_parking_keeps_connectors_open_but_preserves_constrained_orders() {
    let side = 21;
    let at = |x: usize, z: usize| z * side + x;
    let mut open = vec![true; side * side];
    for x in 5..16 {
        for z in [8, 12] {
            open[at(x, z)] = false;
        }
    }
    let mut good = open.clone();
    reserve_passages(&open, &mut good, side as i32, 10., 30., 1000.);
    assert!(!good[at(10, 10)]);
    assert!(good[at(10, 7)] && good[at(10, 13)]);
    assert!(good[at(1, 10)] && good[at(19, 10)]);
    let mut tight = open.clone();
    reserve_passages(&open, &mut tight, side as i32, 10., 30., 41000.);
    assert_eq!(tight, open);
}
