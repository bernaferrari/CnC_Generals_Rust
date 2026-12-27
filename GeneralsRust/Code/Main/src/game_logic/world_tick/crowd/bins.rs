//! A read-only spatial index for one movement pass. Local battles use
//! counting sort to store consecutive cell ranges in one array. A lone unit
//! on the other side of the map must never force a map-sized allocation.
use super::{Body, CELL, FxHashMap, Vec2, cell};

type Key = (i32, i32);

#[derive(Default)]
pub(super) struct Bins {
    origin: Key,
    width: usize,
    height: usize,
    offsets: Vec<u32>,
    rows: Vec<u32>,
    sparse: FxHashMap<Key, Vec<u32>>,
}

impl Bins {
    pub(super) fn build(bodies: &[Body]) -> Self {
        let Some(first) = bodies.first() else {
            return Self::default();
        };
        let mut low = cell(first.at);
        let mut high = low;
        for b in &bodies[1..] {
            let (x, z) = cell(b.at);
            low = (low.0.min(x), low.1.min(z));
            high = (high.0.max(x), high.1.max(z));
        }
        let width = high.0.abs_diff(low.0) as usize + 1;
        let height = high.1.abs_diff(low.1) as usize + 1;
        let area = width.saturating_mul(height);
        if area > bodies.len().saturating_mul(8).min(65536) {
            let mut bins = Self::default();
            for (index, body) in bodies.iter().enumerate() {
                bins.sparse
                    .entry(cell(body.at))
                    .or_default()
                    .push(index as u32);
            }
            return bins;
        }
        let index = |b: &Body| {
            let (x, z) = cell(b.at);
            (z - low.1) as usize * width + (x - low.0) as usize
        };
        let mut offsets = vec![0u32; area + 1];
        for b in bodies {
            offsets[index(b)] += 1;
        }
        for i in 1..offsets.len() {
            offsets[i] += offsets[i - 1];
        }
        // Consume each end offset backwards. This preserves survey order
        // inside each cell and leaves the start offsets ready for queries.
        let mut rows = vec![0; bodies.len()];
        for (i, b) in bodies.iter().enumerate().rev() {
            let next = &mut offsets[index(b)];
            *next -= 1;
            rows[*next as usize] = i as u32;
        }
        Self {
            origin: low,
            width,
            height,
            offsets,
            rows,
            sparse: FxHashMap::default(),
        }
    }

    #[inline]
    pub(super) fn get(&self, key: Key) -> &[u32] {
        if self.width == 0 {
            return self.sparse.get(&key).map_or(&[], Vec::as_slice);
        }
        let x = key.0.wrapping_sub(self.origin.0) as u32 as usize;
        if x >= self.width {
            return &[];
        }
        let z = key.1.wrapping_sub(self.origin.1) as u32 as usize;
        if z >= self.height {
            return &[];
        }
        let i = z * self.width + x;
        &self.rows[self.offsets[i] as usize..self.offsets[i + 1] as usize]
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
        assert_eq!(bins.width == 0, sparse);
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
