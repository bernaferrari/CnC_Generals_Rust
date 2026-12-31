//! Ordered point rows for a read-only pass. Each row belongs to exactly one
//! cell. Multiple readers can walk the same survey without query stamps.
use rustc_hash::FxHashMap;

type Cell = (i32, i32);

/// An immutable mapping from XZ cells to row numbers in the caller's survey.
/// The caller retains the bodies and chooses cell size and traversal order.
pub struct FrozenCellGrid(Storage);

enum Storage {
    Packed {
        origin: Cell,
        width: usize,
        height: usize,
        offsets: Vec<u32>,
        rows: Vec<u32>,
    },
    Sparse(FxHashMap<Cell, Vec<u32>>),
}

impl Default for FrozenCellGrid {
    fn default() -> Self {
        Self(Storage::Sparse(FxHashMap::default()))
    }
}

impl FrozenCellGrid {
    /// Consume one cell per row in survey order. Dense regions use counting
    /// sort, while widely separated points never require map-sized storage.
    ///
    /// # Panics
    /// Panics if the survey contains more than `u32::MAX` rows.
    pub fn build(cells: impl ExactSizeIterator<Item = (i32, i32)>) -> Self {
        let len = cells.len();
        assert!(u32::try_from(len).is_ok(), "too many spatial rows");
        if len == 0 {
            return Self::default();
        }
        let mut low = (i32::MAX, i32::MAX);
        let mut high = (i32::MIN, i32::MIN);
        let mut keys = Vec::with_capacity(len);
        for (x, z) in cells {
            low = (low.0.min(x), low.1.min(z));
            high = (high.0.max(x), high.1.max(z));
            keys.push((x, z));
        }
        // The inclusive span MIN..=MAX exceeds usize on wasm32. Saturation
        // still forces sparse storage well before any index arithmetic.
        let width = (high.0.abs_diff(low.0) as usize).saturating_add(1);
        let height = (high.1.abs_diff(low.1) as usize).saturating_add(1);
        let area = width.saturating_mul(height);
        if area > len.saturating_mul(8).min(65_536) {
            let mut sparse = FxHashMap::<Cell, Vec<u32>>::default();
            for (row, key) in keys.into_iter().enumerate() {
                sparse.entry(key).or_default().push(row as u32);
            }
            return Self(Storage::Sparse(sparse));
        }
        let index = |(x, z): Cell| (z - low.1) as usize * width + (x - low.0) as usize;
        let mut offsets = vec![0u32; area + 1];
        for &key in &keys {
            offsets[index(key)] += 1;
        }
        for i in 1..offsets.len() {
            offsets[i] += offsets[i - 1];
        }
        // Fill from each end backwards. The remaining offsets are the cell
        // starts, and rows in a cell have their original relative order.
        let mut rows = vec![0; len];
        for (row, key) in keys.into_iter().enumerate().rev() {
            let next = &mut offsets[index(key)];
            *next -= 1;
            rows[*next as usize] = row as u32;
        }
        Self(Storage::Packed {
            origin: low,
            width,
            height,
            offsets,
            rows,
        })
    }

    /// Returns all row numbers in this cell, in ascending survey order.
    #[inline]
    pub fn get(&self, key: (i32, i32)) -> &[u32] {
        match &self.0 {
            Storage::Sparse(cells) => cells.get(&key).map_or(&[], Vec::as_slice),
            Storage::Packed {
                origin,
                width,
                height,
                offsets,
                rows,
            } => {
                let x = key.0.wrapping_sub(origin.0) as u32 as usize;
                let z = key.1.wrapping_sub(origin.1) as u32 as usize;
                if x >= *width || z >= *height {
                    return &[];
                }
                let i = z * width + x;
                &rows[offsets[i] as usize..offsets[i + 1] as usize]
            }
        }
    }

    /// Whether the survey uses separate lists for occupied cells.
    pub fn is_sparse(&self) -> bool {
        matches!(self.0, Storage::Sparse(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_and_sparse_cells_match_a_linear_survey() {
        let mut keys: Vec<_> = (0..1024)
            .map(|i| (i * 7 % 13 - 6, i * 11 % 9 - 4))
            .collect();
        for sparse in [false, true] {
            if sparse {
                keys.push((80_000, -90_000));
            }
            let mut sampled = 0;
            let grid = FrozenCellGrid::build(keys.iter().copied().inspect(|_| sampled += 1));
            assert_eq!(sampled, keys.len());
            assert_eq!(grid.is_sparse(), sparse);
            let local = (-5..=5).flat_map(|z| (-7..=7).map(move |x| (x, z)));
            for key in local.chain([(80_000, -90_000)]) {
                let expected: Vec<_> = keys
                    .iter()
                    .enumerate()
                    .filter_map(|(row, &cell)| (cell == key).then_some(row as u32))
                    .collect();
                assert_eq!(grid.get(key), expected, "{key:?}");
            }
        }
    }

    #[test]
    fn full_signed_spans_and_packed_edges_never_alias() {
        let (lo, hi) = (i32::MIN, i32::MAX);
        for far in [(hi, lo), (lo, hi), (hi, hi)] {
            let grid = FrozenCellGrid::build([(lo, lo), far, (lo, lo)].into_iter());
            assert!(grid.is_sparse());
            assert_eq!(grid.get((lo, lo)), [0, 2]);
            assert_eq!(grid.get(far), [1]);
            assert!(grid.get((0, 0)).is_empty());
        }
        let grid = FrozenCellGrid::build([(hi, lo), (hi - 1, lo + 1)].into_iter());
        assert!(!grid.is_sparse());
        assert_eq!(grid.get((hi, lo)), [0]);
        assert_eq!(grid.get((hi - 1, lo + 1)), [1]);
        assert!(grid.get((lo, lo)).is_empty());
        assert!(grid.get((hi, hi)).is_empty());
        assert!(
            FrozenCellGrid::build(std::iter::empty())
                .get((0, 0))
                .is_empty()
        );
    }
}
