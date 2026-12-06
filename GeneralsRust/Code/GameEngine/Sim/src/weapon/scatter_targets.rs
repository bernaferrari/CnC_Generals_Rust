//! Unused entries in one Weapon's authored ScatterTarget table.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScatterTargets {
    remaining: Vec<i32>,
}

impl ScatterTargets {
    pub fn from_remaining(remaining: Vec<i32>) -> Self {
        Self { remaining }
    }

    pub fn remaining(&self) -> &[i32] {
        &self.remaining
    }

    /// Weapon.cpp:1864–1873 repopulates the sequence in declaration order.
    pub fn rebuild(&mut self, count: usize) {
        self.remaining.clear();
        self.remaining.extend((0..count).filter_map(|index| i32::try_from(index).ok()));
    }

    /// Weapon.cpp:2584–2609 draws even for the last entry and fills the
    /// selected position with the last unused index. The caller resolves the
    /// selected index before committing removal.
    pub fn take<T>(
        &mut self,
        pick: impl FnOnce(i32) -> usize,
        resolve: impl FnOnce(usize) -> Option<T>,
    ) -> Option<T> {
        let last = self.remaining.len().checked_sub(1)? as i32;
        let position = pick(last);
        let index = *self.remaining.get(position)? as usize;
        let result = resolve(index)?;
        self.remaining.swap_remove(position);
        Some(result)
    }
}
