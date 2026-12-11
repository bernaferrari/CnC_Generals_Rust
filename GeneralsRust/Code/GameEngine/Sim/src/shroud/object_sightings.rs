//! Live Object::look, reveal-to-all and shroud cover applied to a world's grid.
use game_engine::common::fast_hash::FxHashMap;
use generals_game_domain::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sighting {
    /// Center in the partition grid's coordinate system.
    pub center: Vec3,
    pub range: f32,
    pub mask: u32,
}

impl Sighting {
    #[inline]
    fn covers_same_area(self, other: Self) -> bool {
        (self.center - other.center)
            .abs()
            .cmplt(Vec3::splat(1e-4))
            .all()
            && (self.range - other.range).abs() < 1e-4
            && self.mask == other.mask
    }
}

/// Sparse receipts for one kind of grid operation. A full visibility pass
/// visits current receipts and then retires any it did not visit. Individual
/// movement and death callbacks can replace a receipt between full passes.
#[derive(Debug)]
pub struct SightingLayer {
    entries: FxHashMap<ObjectId, (Sighting, u32)>,
    pass: u32,
    external_revision: u64,
}

impl Default for SightingLayer {
    fn default() -> Self {
        Self {
            entries: FxHashMap::default(),
            pass: 1,
            external_revision: 0,
        }
    }
}

impl SightingLayer {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, id: &ObjectId) -> Option<&Sighting> {
        self.entries.get(id).map(|(stamp, _)| stamp)
    }

    pub fn remove(&mut self, id: &ObjectId) -> Option<Sighting> {
        let removed = self.entries.remove(id).map(|(stamp, _)| stamp);
        if removed.is_some() {
            self.external_revision = self.external_revision.wrapping_add(1);
        }
        removed
    }

    /// Remove an entry during an incremental pass without bumping
    /// `external_revision`, invoking `undo` if it was present.
    #[inline]
    pub fn remove_incremental(&mut self, id: &ObjectId, undo: impl FnOnce(Sighting)) {
        if let Some((stamp, _)) = self.entries.remove(id) {
            undo(stamp);
        }
    }

    /// Record an unconditional grid write made between passes. The next full
    /// pass must observe it again to keep it.
    pub fn record(&mut self, id: ObjectId, stamp: Sighting) {
        self.external_revision = self.external_revision.wrapping_add(1);
        self.entries.insert(id, (stamp, 0));
    }

    /// Undo and replace a changed stamp. Keep the originally applied geometry
    /// on a sub-tolerance movement so its eventual undo is exact.
    #[inline]
    pub fn visit(&mut self, id: ObjectId, next: Sighting, apply: impl FnOnce(Option<Sighting>)) {
        use std::collections::hash_map::Entry;
        match self.entries.entry(id) {
            Entry::Occupied(mut entry) => {
                let (old, seen) = entry.get_mut();
                if !old.covers_same_area(next) {
                    apply(Some(*old));
                    *old = next;
                }
                *seen = self.pass;
            }
            Entry::Vacant(entry) => {
                apply(None);
                entry.insert((next, self.pass));
            }
        }
    }

    #[inline]
    fn begin_pass(&mut self) {
        self.pass = self.pass.wrapping_add(1);
        if self.pass == 0 {
            for (_, seen) in self.entries.values_mut() {
                *seen = 0;
            }
            self.pass = 1;
        }
    }

    #[inline]
    pub fn retire_unseen(&mut self, mut undo: impl FnMut(Sighting)) {
        if self.entries.is_empty() {
            return;
        }
        self.entries.retain(|_, (stamp, seen)| {
            let visited = *seen == self.pass;
            if !visited {
                undo(*stamp);
            }
            visited
        });
    }
}

/// Applied geometry for the counters saved with the owning world's shroud grid.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ObjectSightingsSnapshot {
    look: BTreeMap<ObjectId, Sighting>,
    reveal_all: BTreeMap<ObjectId, Sighting>,
    cover: BTreeMap<ObjectId, Sighting>,
}

impl ObjectSightingsSnapshot {
    pub fn validate(&self, has_grid: bool) -> Result<(), &'static str> {
        for layer in [&self.look, &self.reveal_all, &self.cover] {
            if !has_grid && !layer.is_empty() {
                return Err("Object sighting receipts require a shroud grid");
            }
            if layer.values().any(|stamp| {
                !stamp.center.is_finite()
                    || !stamp.range.is_finite()
                    || stamp.range <= 0.0
                    || stamp.mask == 0
            }) {
                return Err("Invalid object sighting receipt");
            }
        }
        Ok(())
    }

    pub fn restore(&self) -> ObjectSightings {
        fn restore_layer(saved: &BTreeMap<ObjectId, Sighting>) -> SightingLayer {
            let mut layer = SightingLayer::default();
            for (&id, &stamp) in saved {
                layer.record(id, stamp);
            }
            layer
        }

        ObjectSightings {
            look: restore_layer(&self.look),
            reveal_all: restore_layer(&self.reveal_all),
            cover: restore_layer(&self.cover),
        }
    }
}

#[derive(Debug, Default)]
pub struct ObjectSightings {
    pub look: SightingLayer,
    pub reveal_all: SightingLayer,
    pub cover: SightingLayer,
}

impl ObjectSightings {
    pub fn snapshot(&self) -> ObjectSightingsSnapshot {
        fn snapshot_layer(layer: &SightingLayer) -> BTreeMap<ObjectId, Sighting> {
            layer
                .entries
                .iter()
                .map(|(&id, &(stamp, _))| (id, stamp))
                .collect()
        }

        ObjectSightingsSnapshot {
            look: snapshot_layer(&self.look),
            reveal_all: snapshot_layer(&self.reveal_all),
            cover: snapshot_layer(&self.cover),
        }
    }

    #[inline]
    pub fn external_revision(&self) -> (u64, u64, u64) {
        (
            self.look.external_revision,
            self.reveal_all.external_revision,
            self.cover.external_revision,
        )
    }

    pub fn begin_pass(&mut self) {
        self.look.begin_pass();
        self.reveal_all.begin_pass();
        self.cover.begin_pass();
    }

    pub fn clear(&mut self) {
        self.look.entries.clear();
        self.look.external_revision = self.look.external_revision.wrapping_add(1);
        self.reveal_all.entries.clear();
        self.reveal_all.external_revision = self.reveal_all.external_revision.wrapping_add(1);
        self.cover.entries.clear();
        self.cover.external_revision = self.cover.external_revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_id_two_worlds_replacement_undo_and_same_frame_revisit() {
        let id = ObjectId(17);
        let original = Sighting {
            center: Vec3::ZERO,
            range: 20.0,
            mask: 1,
        };
        let moved = Sighting {
            center: Vec3::X,
            ..original
        };
        let mut a = ObjectSightings::default();
        let mut b = ObjectSightings::default();
        b.cover.record(id, moved);
        a.look.visit(id, original, |old| assert!(old.is_none()));
        a.begin_pass();
        let tiny = Sighting {
            range: 20.00001,
            ..original
        };
        a.look
            .visit(id, tiny, |_| panic!("unchanged area restamped"));
        a.look.retire_unseen(|_| panic!("active look retired"));
        a.look
            .visit(id, moved, |old| assert_eq!(old, Some(original)));
        // A boundary callback between full passes does not keep a dead looker alive.
        a.begin_pass();
        let mut retired = Vec::new();
        a.look.retire_unseen(|old| retired.push(old));
        assert_eq!(retired, [moved]);
        a.clear();
        assert_eq!(b.cover.remove(&id), Some(moved));
        assert!(a.look.is_empty());
    }
}
