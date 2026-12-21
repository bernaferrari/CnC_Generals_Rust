//! Retain immutable list payloads across publications of one game. No object
//! state is inferred from an ID or tick. A row changing owners is safe because
//! the content is checked before sharing, including the sign of zero.
use super::{KindOf, Vec3};
use crate::game_logic::Object;
use game_engine::common::fast_hash::FxHashMap;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct SnapshotLists {
    kinds: FxHashMap<u128, Arc<Vec<KindOf>>>,
    paths: Vec<Arc<[Vec3]>>,
    empty: Arc<[Vec3]>,
}

impl SnapshotLists {
    pub(super) fn kinds(&mut self, object: &Object) -> Arc<Vec<KindOf>> {
        let set = object.thing().template.kind_of;
        Arc::clone(
            self.kinds
                .entry(set.bits())
                .or_insert_with(|| Arc::new(set.presentation_order().collect())),
        )
    }

    pub(super) fn path(&mut self, row: usize, points: impl Iterator<Item = Vec3>) -> Arc<[Vec3]> {
        let mut prefix = [Vec3::ZERO; 16];
        let mut count = 0;
        for point in points.take(prefix.len()) {
            prefix[count] = point;
            count += 1;
        }
        let path = &prefix[..count];
        if row == self.paths.len() {
            self.paths.push(Arc::clone(&self.empty));
        }
        let old = &mut self.paths[row];
        if old.len() != path.len()
            || !old
                .iter()
                .zip(path)
                .all(|(a, b)| a.to_array().map(f32::to_bits) == b.to_array().map(f32::to_bits))
        {
            *old = if path.is_empty() {
                Arc::clone(&self.empty)
            } else {
                Arc::from(path)
            };
        }
        Arc::clone(old)
    }

    pub(super) fn finish(&mut self, count: usize) {
        self.paths.truncate(count);
        if self.kinds.len() > 512 {
            self.kinds.retain(|_, kinds| Arc::strong_count(kinds) > 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_share_exact_visible_prefix_and_detach_on_change() {
        let mut cache = SnapshotLists::default();
        let mut points = [Vec3::X; 17];
        let first = cache.path(0, points.into_iter());
        points[16] = Vec3::Z;
        assert!(Arc::ptr_eq(&first, &cache.path(0, points.into_iter())));
        points[1].y = -0.0;
        let changed = cache.path(0, points.into_iter());
        assert!(!Arc::ptr_eq(&first, &changed));
        assert_eq!(first[1].y.to_bits(), 0);
        assert!(cache.path(0, std::iter::empty()).is_empty());
        cache.finish(0);
        assert!(cache.paths.is_empty());
    }
}
