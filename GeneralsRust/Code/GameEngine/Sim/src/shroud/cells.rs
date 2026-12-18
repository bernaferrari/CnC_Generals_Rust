//! Conservative write tracking for the row-major partition checksum.
//! A clear flag proves every counter in the block still has its native
//! initial value. It never means "currently invisible".
use super::{CellShroudLevel, MAX_PLAYER_COUNT, PartitionCell};
use game_engine::common::crc::WordCrc;
use std::ops::{Deref, DerefMut};

const BLOCK: usize = 64;

#[derive(Debug, Clone)]
pub(super) struct Cells {
    data: Vec<PartitionCell>,
    touched: Vec<bool>,
}

impl Cells {
    pub(super) fn new(data: Vec<PartitionCell>) -> Self {
        let touched = vec![false; data.len().div_ceil(BLOCK)];
        Self { data, touched }
    }

    pub(super) fn restored(data: Vec<PartitionCell>) -> Self {
        let touched = data
            .chunks(BLOCK)
            .map(|block| {
                block.iter().any(|cell| {
                    cell.shroud_levels != [CellShroudLevel::default(); MAX_PLAYER_COUNT]
                })
            })
            .collect();
        Self { data, touched }
    }

    pub(super) fn edit(&mut self, index: usize) -> &mut PartitionCell {
        self.touched[index / BLOCK] = true;
        &mut self.data[index]
    }

    pub(super) fn span(&mut self, start: usize, end: usize) -> &mut [PartitionCell] {
        self.touched[start / BLOCK..=end / BLOCK].fill(true);
        &mut self.data[start..=end]
    }

    // AI influence maps are rebuilt on load and never enter the CRC.
    pub(super) fn clear_scalars(&mut self) {
        for cell in &mut self.data {
            cell.cash_values.fill(0);
            cell.threat_values.fill(0);
        }
    }

    pub(super) fn restore_scalars(
        &mut self,
        index: usize,
        cash: [u32; MAX_PLAYER_COUNT],
        threat: [u32; MAX_PLAYER_COUNT],
    ) {
        let cell = &mut self.data[index];
        cell.cash_values = cash;
        cell.threat_values = threat;
    }

    pub(super) fn write_crc(&self, width: usize, crc: &mut WordCrc) {
        let initial = [CellShroudLevel::default(); MAX_PLAYER_COUNT];
        let mut x = 0;
        let mut y = 0;
        for (cells, &touched) in self.data.chunks(BLOCK).zip(&self.touched) {
            for cell in cells {
                let levels = if touched {
                    &cell.shroud_levels
                } else {
                    &initial
                };
                // Keep the two short coordinate transfers separate. Only the
                // source of the sixteen player words changes for pristine blocks.
                macro_rules! players {
                    ($($slot:literal),*) => {$({
                        let level = levels[$slot];
                        let lo = level.current_shroud as u16 as u32;
                        let hi = level.active_shroud_level as u16 as u32;
                        crc.write_ne_u32_word(if cfg!(target_endian = "little") {
                            lo | (hi << 16)
                        } else {
                            (lo << 16) | hi
                        });
                    })*};
                }
                const { assert!(MAX_PLAYER_COUNT == 16) }
                players!(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15);
                crc.write_i16(x as i16);
                crc.write_i16(y as i16);
                x += 1;
                if x == width {
                    x = 0;
                    y += 1;
                }
            }
        }
    }
}

impl Deref for Cells {
    type Target = [PartitionCell];
    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

// Unrestricted mutable access (including whole-map reveals) must always
// invalidate first. Local edits use edit/span to retain untouched blocks.
impl DerefMut for Cells {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.touched.fill(true);
        &mut self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compare(cells: &Cells) {
        let mut expected = WordCrc::new();
        let mut actual = WordCrc::new();
        for seed in [0, 0x7fff_ffff, 0xff00_00ff, u32::MAX] {
            expected.write_u32(seed);
            actual.write_u32(seed);
            for (i, cell) in cells.iter().enumerate() {
                for level in cell.shroud_levels {
                    let mut bytes = [0; 4];
                    bytes[..2].copy_from_slice(&(level.current_shroud as i16).to_ne_bytes());
                    bytes[2..].copy_from_slice(&(level.active_shroud_level as i16).to_ne_bytes());
                    expected.update(&bytes);
                }
                expected.update(&((i % 23) as i16).to_ne_bytes());
                expected.update(&((i / 23) as i16).to_ne_bytes());
            }
            cells.write_crc(23, &mut actual);
            assert_eq!(actual.digest(), expected.digest());
        }
    }

    #[test]
    fn sparse_checksum_handles_partial_blocks_clone_restore_and_hidden_shrouders() {
        let mut cells = Cells::new(vec![PartitionCell::default(); 23 * 15]);
        let pristine = cells.clone();
        compare(&cells);
        cells.edit(344).add_shrouder(15);
        for cell in cells.span(63, 65) {
            cell.add_looker(7);
        }
        compare(&cells);
        compare(&pristine);
        let mut loaded = Cells::restored(cells.data.clone());
        assert_eq!(loaded.touched, [true, true, false, false, false, true]);
        loaded.clear_scalars();
        compare(&loaded);
        loaded[190].remove_looker(0);
        compare(&loaded);
    }
}
