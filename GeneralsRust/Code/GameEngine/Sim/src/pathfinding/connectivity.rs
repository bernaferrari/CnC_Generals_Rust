//! Static connectivity shared by the host's quick tests and hierarchical A*.
//! AIPathfind.cpp calculateZones, getEffectiveZone and ZoneBlock::getEffectiveZone.
use super::{
    PathfindCellType as Cell, PathfindLayerEnum, SURFACE_AIR, SURFACE_CLIFF, SURFACE_GROUND,
    SURFACE_RUBBLE, SURFACE_WATER,
};

const BLOCK: usize = super::AStarPathfinder::ZONE_BLOCK_SIZE as usize;

/// Row-major seeds determine zone IDs. Each pending seed represents a whole
/// horizontal run, even when the run extends past the parent row on both ends.
fn label_components<const BLOCKED: bool>(
    zones: &mut [u16],
    width: usize,
    kind: impl Fn(usize) -> Cell,
) -> u16 {
    if zones.is_empty() {
        return 0;
    }
    assert!(width != 0 && zones.len().is_multiple_of(width));
    zones.fill(0);
    let height = zones.len() / width;
    let mut pending = Vec::new();
    let mut last = 0u16;
    for start in 0..zones.len() {
        if zones[start] != 0 {
            continue;
        }
        let seed = kind(start);
        let (x0, x1, y0, y1) = if BLOCKED {
            let x = start % width / BLOCK * BLOCK;
            let y = start / width / BLOCK * BLOCK;
            (x, width.min(x + BLOCK), y, height.min(y + BLOCK))
        } else {
            (0, width, 0, height)
        };
        last = last.saturating_add(1);
        pending.push((start / width, start % width));
        while let Some((row, column)) = pending.pop() {
            let offset = row * width;
            let open = |index| zones[index] == 0 && kind(index) == seed;
            if !open(offset + column) {
                continue;
            }
            let mut left = column;
            while left > x0 && open(offset + left - 1) {
                left -= 1;
            }
            let mut right = column + 1;
            while right < x1 && open(offset + right) {
                right += 1;
            }
            zones[offset + left..offset + right].fill(last);
            for neighbor in [
                row.checked_sub(1).filter(|&y| y >= y0),
                (row + 1 < y1).then_some(row + 1),
            ]
            .into_iter()
            .flatten()
            {
                let mut in_run = false;
                for x in left..right {
                    let index = neighbor * width + x;
                    let open = zones[index] == 0 && kind(index) == seed;
                    if open && !in_run {
                        pending.push((neighbor, x));
                    }
                    in_run = open;
                }
            }
        }
    }
    last
}

/// resolveZones always keeps the lowest ID. After flattening, each query
/// needs a single lookup. Unconnected elevated zones retain their own IDs.
#[derive(Clone, Debug, Default)]
struct ZoneUnion(Vec<u16>);

impl ZoneUnion {
    fn reset(&mut self, last: u16) {
        self.0.clear();
        self.0.extend(0..=last);
    }

    fn root(&mut self, mut id: u16) -> u16 {
        while self.0[id as usize] != id {
            let parent = self.0[id as usize];
            self.0[id as usize] = self.0[parent as usize];
            id = parent;
        }
        id
    }

    fn join(&mut self, a: u16, b: u16) {
        let a = self.root(a);
        let b = self.root(b);
        self.0[a.max(b) as usize] = a.min(b);
    }

    fn flatten(&mut self) {
        // Every parent is smaller than its child and already flattened.
        for i in 1..self.0.len() {
            self.0[i] = self.0[self.0[i] as usize];
        }
    }

    fn get(&self, id: u16) -> u16 {
        self.0.get(id as usize).copied().unwrap_or(id)
    }

    fn connect_layers(&mut self, last: u16, entries: impl Iterator<Item = (u8, u16)>) {
        self.0.clear();
        let mut representatives = [0; PathfindLayerEnum::LAST as usize + 1];
        for (layer, zone) in entries {
            if layer <= PathfindLayerEnum::Ground as u8 || zone == 0 {
                continue;
            }
            let Some(first) = representatives.get_mut(layer as usize) else {
                continue;
            };
            if *first == 0 {
                *first = zone;
            } else if *first != zone {
                if self.0.is_empty() {
                    self.reset(last);
                }
                self.join(*first, zone);
            }
        }
        self.flatten();
    }
}

fn merge_decks(labels: &mut [u16], last: u16, cell: impl Fn(usize) -> Cell, layers: &[u8]) -> u16 {
    let mut bridges = ZoneUnion::default();
    bridges.connect_layers(
        last,
        layers
            .iter()
            .zip(labels.iter())
            .enumerate()
            .filter_map(|(i, (&layer, &zone))| {
                (layer > PathfindLayerEnum::Ground as u8 && cell(i) == Cell::Clear)
                    .then_some((layer, zone))
            }),
    );
    if bridges.0.is_empty() {
        return last;
    }
    let mut highest = 0;
    for id in labels {
        *id = bridges.get(*id);
        highest = highest.max(*id);
    }
    highest
}

/// Static ground labels and their locomotor-specific equivalences.
#[derive(Debug, Clone, Default)]
pub struct ZoneConnectivity {
    terrain: ZoneUnion,
    ground: ZoneUnion,
    crusher: ZoneUnion,
    water: ZoneUnion,
    cliff: ZoneUnion,
    rubble: ZoneUnion,
}

/// A route may leave a block and re-enter it on the far side of a wall.
/// Only the global reachability test can use those detours and bridge links.
pub(super) struct HierarchicalZones {
    pub(super) global: ZoneConnectivity,
    pub(super) local: ZoneConnectivity,
}

impl HierarchicalZones {
    pub(super) fn build(
        labels: &mut [u16],
        width: usize,
        cell: impl Fn(usize) -> Cell,
        fence: impl Fn(usize) -> bool,
        connections: impl Iterator<Item = (usize, u8)>,
    ) -> Self {
        let last = label_components::<true>(labels, width, &cell);
        let mut global = ZoneConnectivity::default();
        let mut local = ZoneConnectivity::default();
        global.reset_surfaces(last);
        local.reset_surfaces(last);
        global.ground.connect_layers(
            last,
            connections
                .filter_map(|(i, layer)| (cell(i) == Cell::Clear).then_some((layer, labels[i]))),
        );
        if global.ground.0.is_empty() {
            global.ground.reset(last);
        }

        visit_edges(labels, width, |i, j, axis| {
            let (a, b) = (labels[i], labels[j]);
            let kinds = (cell(i), cell(j));
            if kinds.0 == kinds.1 {
                global.ground.join(a, b);
                return;
            }
            let is_fence = || fence(if kinds.0 == Cell::Obstacle { i } else { j });
            global.join_surface(a, b, kinds, is_fence);
            if !axis.is_multiple_of(BLOCK) {
                local.join_surface(a, b, kinds, is_fence);
            }
        });
        // AIPathfind.cpp flattenZones: a surface can connect to another
        // surface through several ground components, including bridge decks.
        global.ground.flatten();
        for (i, &root) in global.ground.0.iter().enumerate() {
            let id = i as u16;
            if root != id {
                for table in [
                    &mut global.water,
                    &mut global.cliff,
                    &mut global.rubble,
                    &mut global.crusher,
                ] {
                    table.join(id, root);
                }
            }
        }
        global.flatten_surfaces();
        local.flatten_surfaces();
        Self { global, local }
    }
}

/// Visit each distinct pair of adjacent labels once per edge. The third
/// argument is the edge's x or y coordinate for block boundary checks.
fn visit_edges(labels: &[u16], width: usize, mut visit: impl FnMut(usize, usize, usize)) {
    for (i, &zone) in labels.iter().enumerate() {
        if i % width != 0 && zone != labels[i - 1] {
            visit(i, i - 1, i % width);
        }
        if i >= width && zone != labels[i - width] {
            visit(i, i - width, i / width);
        }
    }
}

impl ZoneConnectivity {
    /// Reuse the grid's label storage and the previous build's table capacities.
    /// Labels and layer IDs are row-major. A nonempty grid must have complete rows.
    pub fn rebuild(
        &mut self,
        labels: &mut [u16],
        width: usize,
        cell: impl Fn(usize) -> Cell,
        fence: impl Fn(usize) -> bool,
        layers: &[u8],
    ) {
        let last = label_components::<false>(labels, width, &cell);
        // Elevated IDs start after the highest remaining ground representative.
        let last = merge_decks(labels, last, &cell, layers);
        self.terrain.reset(last);
        self.reset_surfaces(last);
        visit_edges(labels, width, |i, j, _| {
            let kinds = (cell(i), cell(j));
            self.join_surface(labels[i], labels[j], kinds, || {
                fence(if kinds.0 == Cell::Obstacle { i } else { j })
            });
        });
        self.terrain.flatten();
        self.flatten_surfaces();
    }

    fn reset_surfaces(&mut self, last: u16) {
        self.crusher.reset(last);
        self.water.reset(last);
        self.cliff.reset(last);
        self.rubble.reset(last);
    }

    fn join_surface(&mut self, a: u16, b: u16, kinds: (Cell, Cell), fence: impl FnOnce() -> bool) {
        let other = match kinds {
            (Cell::Clear, kind) | (kind, Cell::Clear) => kind,
            _ => return,
        };
        match other {
            Cell::Water => self.water.join(a, b),
            Cell::Cliff => self.cliff.join(a, b),
            Cell::Rubble => self.rubble.join(a, b),
            Cell::Obstacle => {
                if !self.terrain.0.is_empty() {
                    self.terrain.join(a, b);
                }
                if fence() {
                    self.crusher.join(a, b);
                }
            }
            _ => {}
        }
    }

    fn flatten_surfaces(&mut self) {
        self.crusher.flatten();
        self.water.flatten();
        self.cliff.flatten();
        self.rubble.flatten();
    }

    pub fn terrain(&self) -> &[u16] {
        &self.terrain.0
    }

    pub(super) fn crusher_zone(&self, zone: u16) -> u16 {
        self.crusher.get(zone)
    }

    /// C++ applies the crusher mapping before the first matching surface.
    pub fn effective_zone(&self, surfaces: u32, crusher: bool, zone: u16) -> u16 {
        let all = SURFACE_GROUND | SURFACE_WATER | SURFACE_CLIFF;
        if surfaces & SURFACE_AIR != 0 || surfaces & all == all {
            return 1;
        }
        let zone = if crusher {
            self.crusher_zone(zone)
        } else {
            zone
        };
        if surfaces & SURFACE_GROUND != 0 {
            if surfaces & SURFACE_CLIFF != 0 {
                return self.cliff.get(zone);
            }
            if surfaces & SURFACE_WATER != 0 {
                return self.water.get(zone);
            }
            if surfaces & SURFACE_RUBBLE != 0 {
                return self.rubble.get(zone);
            }
        }
        self.ground.get(zone)
    }
}

#[cfg(test)]
mod tests;
