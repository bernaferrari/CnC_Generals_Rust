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
    no_upgrades: Arc<[String]>,
}

impl SnapshotLists {
    const UPGRADE_LIMIT: usize = 24;

    pub(super) fn kinds(&mut self, object: &Object) -> Arc<Vec<KindOf>> {
        let set = object.thing().template.kind_of;
        Arc::clone(
            self.kinds
                .entry(set.bits())
                .or_insert_with(|| Arc::new(set.presentation_order().collect())),
        )
    }

    pub(super) fn upgrades(
        &self,
        current: &std::collections::HashSet<String>,
        prior: Option<&Arc<[String]>>,
    ) -> Arc<[String]> {
        if current.is_empty() {
            return self.no_upgrades.clone();
        }
        if let Some(old) = prior
            && Self::upgrades_match(current, old)
        {
            return old.clone();
        }
        let mut names: Vec<_> = current.iter().collect();
        names.sort_unstable();
        names.truncate(Self::UPGRADE_LIMIT);
        names.into_iter().cloned().collect()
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

    pub(super) fn upgrades_match(
        current: &std::collections::HashSet<String>,
        old: &[String],
    ) -> bool {
        if old.len() != current.len().min(Self::UPGRADE_LIMIT)
            || !old.iter().all(|name| current.contains(name))
        {
            return false;
        }
        // A truncated sorted prefix is unchanged only if no new member
        // sorts before its last entry. No copied strings or sorted scratch.
        current.len() == old.len()
            || current.iter().filter(|name| *name <= &old[Self::UPGRADE_LIMIT - 1]).count()
                == Self::UPGRADE_LIMIT
    }

    pub(super) fn path_matches(
        old: &[Vec3],
        points: impl Iterator<Item = Vec3>,
    ) -> bool {
        let mut idx = 0usize;
        for point in points.take(16) {
            let Some(prev) = old.get(idx) else {
                return false;
            };
            if prev.to_array().map(f32::to_bits) != point.to_array().map(f32::to_bits) {
                return false;
            }
            idx += 1;
        }
        idx == old.len()
    }

    pub(super) fn retain_path_row(&mut self, row: usize, existing: &Arc<[Vec3]>) {
        if row == self.paths.len() {
            self.paths.push(Arc::clone(existing));
        } else if !Arc::ptr_eq(&self.paths[row], existing) {
            self.paths[row] = Arc::clone(existing);
        }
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
    fn upgrades_share_an_unchanged_set_and_recheck_the_truncation_boundary() {
        let cache = SnapshotLists::default();
        let mut set: std::collections::HashSet<_> = (1..=24).map(|n| format!("u{n:02}")).collect();
        let first = cache.upgrades(&set, None);
        assert!(Arc::ptr_eq(&first, &cache.upgrades(&set, Some(&first))));
        set.insert("z".into());
        assert!(Arc::ptr_eq(&first, &cache.upgrades(&set, Some(&first))));
        set.insert("a".into());
        let changed = cache.upgrades(&set, Some(&first));
        assert_eq!(changed.len(), 24);
        assert_eq!(changed[0], "a");
        assert_eq!(first[0], "u01");
        set.remove("u24");
        set.remove("a");
        set.insert("b".into());
        assert_eq!(cache.upgrades(&set, Some(&changed))[0], "b");
    }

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
