//! A read-only spatial index for one movement pass. Local battles use
//! counting sort to store consecutive cell ranges in one array. A lone unit
//! on the other side of the map must never force a map-sized allocation.
use super::{Body, FxHashMap, cell};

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

    /// Cap the prediction work of impossible spawns. Rotate by mover ID so
    /// neighboring ranks do not all see the same subset. Exact contact tests
    /// use the world partition and remain independent of this limit.
    pub(super) fn nearby(&self, lo: Key, hi: Key, seed: usize) -> impl Iterator<Item = usize> + '_ {
        const WINDOW: usize = 64;
        (lo.1..=hi.1)
            .flat_map(move |y| (lo.0..=hi.0).map(move |x| (x, y)))
            .flat_map(move |key| {
                let rows = self.get(key);
                let start = if rows.len() > WINDOW {
                    seed % rows.len()
                } else {
                    0
                };
                rows[start..].iter().chain(&rows[..start]).take(WINDOW)
            })
            .map(|&i| i as usize)
    }
}

#[test]
fn packed_and_sparse_visits_keep_local_order_and_rotate_dense_windows() {
    use super::{CELL, ObjectId, Vec2};
    let actor = |x, z| Body {
        id: ObjectId(1),
        at: Vec2::new(x, z) * CELL,
        axis: Vec2::X,
        going: Vec2::ZERO,
        speed: 0.,
        course: Vec2::X,
        half: 0.,
        radius: 2.,
        layer: 0,
        owner: None,
        man: false,
        moving: true,
        obliging: false,
    };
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
