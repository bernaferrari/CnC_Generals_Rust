//! A transient index over a batch of hulls. Parking partitions by layer,
//! formation exchanges by order. Each member is inserted once per pass.
use game_engine::common::fast_hash::FxHashMap;
use glam::Vec2;
use std::hash::Hash;

#[derive(Default)]
pub(super) struct NeighborGrid<K> {
    span: f32,
    heads: FxHashMap<(i32, i32, K), usize>,
    previous: Vec<usize>,
}

impl<K: Copy + Eq + Hash> NeighborGrid<K> {
    /// A cell must span the longest search radius in this batch. Keeping
    /// links in one array avoids allocating a vector for every occupied cell.
    pub(super) fn reset(&mut self, count: usize, span: f32) {
        self.span = span;
        self.heads.clear();
        self.previous.resize(count, usize::MAX);
    }

    fn cell(&self, at: Vec2) -> (i32, i32) {
        let scaled = (at / self.span).floor();
        (scaled.x as i32, scaled.y as i32)
    }

    pub(super) fn insert(&mut self, i: usize, at: Vec2, group: K) {
        let (x, z) = self.cell(at);
        self.previous[i] = self.heads.insert((x, z, group), i).unwrap_or(usize::MAX);
    }

    /// Visit newest first in each cell, in row order across the neighborhood.
    pub(super) fn nearby(
        &self,
        at: Vec2,
        group: K,
        per_cell: usize,
    ) -> impl Iterator<Item = usize> + '_ {
        let (x, z) = self.cell(at);
        (z.saturating_sub(1)..=z.saturating_add(1)).flat_map(move |row| {
            (x.saturating_sub(1)..=x.saturating_add(1)).flat_map(move |col| {
                let head = self.heads.get(&(col, row, group)).copied();
                std::iter::successors(head, |&i| {
                    let next = self.previous[i];
                    (next != usize::MAX).then_some(next)
                })
                .take(per_cell)
            })
        })
    }
}

#[test]
fn local_search_matches_full_scan_across_orders_and_cell_edges() {
    let mut grid = NeighborGrid::default();
    let points: Vec<_> = (0..512)
        .map(|i| {
            let at = Vec2::new((i % 7) as f32 - 3., (i % 63) as f32 - 31.) * 3.1;
            (at, i % 4)
        })
        .collect();
    let reach = 14.;
    grid.reset(points.len(), reach);
    for (i, &(at, order)) in points.iter().enumerate() {
        grid.insert(i, at, order);
    }
    for &(at, order) in &points {
        let close = |&i: &usize| at.distance(points[i].0) < reach;
        let mut nearby: Vec<_> = grid.nearby(at, order, usize::MAX).filter(close).collect();
        nearby.sort_unstable();
        let all: Vec<_> = (0..points.len())
            .filter(|&i| points[i].1 == order)
            .filter(close)
            .collect();
        assert_eq!(nearby, all);
    }
}
