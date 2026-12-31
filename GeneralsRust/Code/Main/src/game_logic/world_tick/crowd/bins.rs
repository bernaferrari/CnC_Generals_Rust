//! Movement-specific traversal over the frozen survey, including the
//! rotating prediction window and the uncapped contact sweep.
use super::{Body, CELL, Vec2, cell};
use generals_sim::spatial_index::FrozenCellGrid;

type Key = (i32, i32);

#[derive(Default)]
pub(super) struct Bins(FrozenCellGrid);

impl Bins {
    pub(super) fn build(bodies: &[Body]) -> Self {
        Self(FrozenCellGrid::build(
            bodies.iter().map(|body| cell(body.at)),
        ))
    }

    #[inline]
    pub(super) fn get(&self, key: Key) -> &[u32] {
        self.0.get(key)
    }

    /// The rotating prediction window is one contiguous run unless it
    /// wraps around the cell. The contact sweep has no such limit.
    #[inline]
    fn runs(&self, key: Key, seed: usize) -> [&[u32]; 2] {
        const WINDOW: usize = 64;
        let rows = self.get(key);
        if rows.len() <= WINDOW {
            return [rows, &[]];
        }
        let start = seed % rows.len();
        let first = WINDOW.min(rows.len() - start);
        [&rows[start..start + first], &rows[..WINDOW - first]]
    }

    pub(super) fn nearby(&self, lo: Key, hi: Key, seed: usize) -> impl Iterator<Item = usize> + '_ {
        cells(lo, hi)
            .flat_map(move |key| self.runs(key, seed))
            .flatten()
            .map(|&i| i as usize)
    }

    /// Keep rows contiguous through the hot steering loop. A whole cell
    /// can be rejected when even its furthest forward corner lies behind
    /// the driver, or its enclosing circle misses the search radius.
    pub(super) fn forward_rows(
        &self,
        me: &Body,
        at: Vec2,
        forward: Vec2,
        reach: f32,
    ) -> impl Iterator<Item = &[u32]> + '_ {
        let seed = me.id.0 as usize;
        let rear = me.rear_allowance();
        // Allow for rounding where converting a world coordinate to a
        // cell and reconstructing its center meet at an exact boundary.
        let guard = 0.01 + (at.abs().max_element() + reach) * (8. * f32::EPSILON);
        let half = CELL * 0.5;
        let projection = half * (forward.x.abs() + forward.y.abs()) + rear + guard;
        let radius = reach + half * std::f32::consts::SQRT_2 + guard;
        cells(cell(me.at - reach), cell(me.at + reach))
            .filter(move |&(x, z)| {
                let offset = Vec2::new(x as f32, z as f32) * CELL + half - at;
                offset.dot(forward) >= -projection && offset.length_squared() <= radius * radius
            })
            .flat_map(move |key| self.runs(key, seed))
            .filter(|row| !row.is_empty())
    }
}

pub(super) fn cells(lo: Key, hi: Key) -> impl Iterator<Item = Key> {
    (lo.1..=hi.1).flat_map(move |z| (lo.0..=hi.0).map(move |x| (x, z)))
}

#[cfg(test)]
fn actor(x: f32, z: f32) -> Body {
    Body {
        id: super::ObjectId(1),
        at: Vec2::new(x, z) * CELL,
        axis: Vec2::X,
        velocity: Vec2::ZERO,
        speed: 0.,
        course: Vec2::X,
        disc_offset: 0.,
        radius: 2.,
        layer: 0,
        owner: None,
        is_walker: false,
        moving: true,
        may_yield: false,
    }
}

#[test]
fn packed_and_sparse_visits_keep_local_order_and_rotate_dense_windows() {
    let mut bodies = vec![actor(-1., 1.), actor(1., -1.), actor(-1., 1.)];
    bodies.extend([actor(0., 0.); 67]);
    for sparse in [false, true] {
        if sparse {
            bodies.push(actor(90_000., -90_000.));
        }
        let bins = Bins::build(&bodies);
        assert_eq!(bins.0.is_sparse(), sparse);
        assert_eq!(bins.get((-1, 1)), &[0, 2]);
        assert!(bins.get((2, 0)).is_empty());
        assert!(bins.get((0, 2)).is_empty());
        assert!(bins.get((0, -2)).is_empty());
        let found: Vec<_> = bins.nearby((-2, -2), (2, 2), 66).collect();
        assert_eq!(found.len(), 67);
        assert_eq!(&found[..4], &[1, 69, 3, 4]);
        assert_eq!(&found[65..], &[0, 2]);
    }
}

#[test]
fn forward_cells_preserve_every_candidate_and_the_rotating_window() {
    let mut bodies: Vec<_> = (-10..=10)
        .flat_map(|z| (-10..=10).map(move |x| actor(x as f32 * 0.5, z as f32 * 0.5)))
        .collect();
    bodies.extend([actor(0., 0.); 100]);
    let mut me = actor(-0.002, 0.001);
    me.disc_offset = 10.;
    me.id = super::ObjectId(83);
    for sparse in [false, true] {
        if sparse {
            bodies.push(actor(-90000., 90000.));
        }
        let bins = Bins::build(&bodies);
        let reach = CELL * 4.;
        let all: Vec<_> = bins
            .nearby(cell(me.at - reach), cell(me.at + reach), me.id.0 as usize)
            .collect();
        for forward in [
            Vec2::X,
            -Vec2::Y,
            Vec2::new(-0.6, 0.8),
            Vec2::new(0.8, -0.6),
        ] {
            for at in [me.at, Vec2::ZERO, Vec2::new(3., 0.)] {
                let eligible = |&index: &usize| {
                    let offset = bodies[index].at - at;
                    offset.dot(forward) >= -me.rear_allowance()
                        && offset.length_squared() <= reach * reach
                };
                let found: Vec<_> = bins
                    .forward_rows(&me, at, forward, reach)
                    .flatten()
                    .map(|&index| index as usize)
                    .collect();
                assert!(found.len() < all.len());
                assert!(
                    found
                        .into_iter()
                        .filter(eligible)
                        .eq(all.iter().copied().filter(eligible))
                );
            }
        }
    }
}
