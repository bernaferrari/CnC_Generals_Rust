//! Original attached PartitionData identity and first-dirty scheduling.
//! This metadata augments the existing object->COI map; it is not an Object owner.
use generals_sim::w3d_ghost::W3DGhostSceneId;
use std::sync::{Arc, Weak};

/// One 16-byte lookup covers both the pending bit and the latest circle.
/// A resize invalidates that circle. The collision pass must then recheck
/// the object even when the old partition row is far outside the sweep.
#[derive(Clone, Copy, Debug, Default)]
enum PendingBound {
    #[default]
    Clean,
    Unknown,
    Moved { x: f32, z: f32, radius: f32 },
}

#[derive(Debug, Default)]
pub(super) struct PendingCells {
    dense: Vec<PendingBound>,
    dense_count: usize,
    sparse: super::FxHashSet<u32>,
}

impl PendingCells {
    const DENSE_LIMIT: u32 = 1 << 16;

    #[inline]
    pub(super) fn is_empty(&self) -> bool {
        self.dense_count == 0 && self.sparse.is_empty()
    }

    #[inline]
    fn bound(&self, id: u32) -> PendingBound {
        if let Some(bound) = self.dense.get(id as usize) {
            *bound
        } else if id >= Self::DENSE_LIMIT && self.sparse.contains(&id) {
            PendingBound::Unknown
        } else {
            PendingBound::Clean
        }
    }

    #[inline]
    pub(super) fn contains(&self, id: u32) -> bool {
        !matches!(self.bound(id), PendingBound::Clean)
    }

    #[inline]
    pub(super) fn may_reach(&self, id: u32, center: glam::Vec3, radius: f32) -> bool {
        match self.bound(id) {
            PendingBound::Clean => false,
            PendingBound::Unknown => true,
            PendingBound::Moved { x, z, radius: contact_radius } => {
                !super::PartitionManager::disjoint(
                    center, radius, &super::CellOccupant { id, x, z, contact_radius },
                )
            }
        }
    }

    fn record_move(&mut self, pose: super::CellOccupant) {
        // queue_dirty registered this identity. Sparse savegame IDs keep
        // the conservative unknown bound without sizing a vector to the ID.
        if let Some(bound) = self.dense.get_mut(pose.id as usize) {
            *bound = PendingBound::Moved {
                x: pose.x,
                z: pose.z,
                radius: pose.contact_radius,
            };
        }
    }

    pub(super) fn insert(&mut self, id: u32) {
        if id >= Self::DENSE_LIMIT {
            self.sparse.insert(id);
            return;
        }
        let index = id as usize;
        if index >= self.dense.len() {
            self.dense.resize(index + 1, PendingBound::Clean);
        }
        self.dense_count += usize::from(matches!(self.dense[index], PendingBound::Clean));
        self.dense[index] = PendingBound::Unknown;
    }

    fn remove(&mut self, id: u32) {
        if let Some(bound) = self.dense.get_mut(id as usize) {
            self.dense_count -= usize::from(!matches!(bound, PendingBound::Clean));
            *bound = PendingBound::Clean;
        } else if id >= Self::DENSE_LIMIT {
            self.sparse.remove(&id);
        }
    }

    pub(super) fn clear(&mut self) {
        self.dense_count = 0;
        self.dense.clear();
        self.sparse.clear();
    }
}

#[test]
fn pending_cells_keep_sparse_and_dense_ids_independent() {
    let mut pending = PendingCells::default();
    let ids = [u32::MAX, 0, 63, 64, 65535, 65536];
    for id in ids {
        assert!(!pending.contains(id));
        pending.insert(id);
        pending.insert(id);
    }
    assert_eq!(pending.dense.len(), PendingCells::DENSE_LIMIT as usize);
    for id in [0, 64, 65536] {
        pending.remove(id);
    }
    for id in ids {
        assert_eq!(pending.contains(id), matches!(id, u32::MAX | 63 | 65535));
    }
    pending.clear();
    assert!(ids.into_iter().all(|id| !pending.contains(id)));
}

#[derive(Debug, Default)]
pub(super) struct PartitionObject {
    pub(super) cells: Vec<(i32, i32)>,
    /// `[min_x, min_z, max_x, max_z]` of `cells`, kept beside every live
    /// registration so wide queries can skip a module without reading its
    /// cells. `None` exactly when `cells` is empty; `bounds_by_id` mirrors it.
    pub(super) cell_bounds: Option<[i32; 4]>,
    // Stable until popped. Cancellation never shifts later entries.
    pub(super) pending_index: Option<usize>,
    pub(super) footprint_stamp: Option<super::PartitionFootprintStamp>,
    pub(super) birth: Option<Weak<()>>,
    pub(super) identity: Arc<()>,
    pub(super) ghost: Option<W3DGhostSceneId>,
    /// C++ m_lastCell; advanced only after original cell-maintenance callback.
    pub(super) last_cell: Option<(i32, i32)>,
}

impl PartitionObject {
    pub(super) fn matches(&self, birth: &Arc<()>) -> bool {
        self.birth.as_ref().is_some_and(|old| std::ptr::eq(old.as_ptr(), Arc::as_ptr(birth)))
    }
}

#[derive(Debug)]
pub(in crate::game_logic) struct PartitionDirty {
    pub(in crate::game_logic) object_id: u32,
    pub(in crate::game_logic) update_cells: bool,
    pub(in crate::game_logic) check_collisions: bool,
    pub(super) birth: Weak<()>,
}

#[derive(Debug)]
pub(super) enum PartitionWork {
    Cancelled,
    Object(PartitionDirty),
    Ghost(W3DGhostSceneId),
}

impl PartitionDirty {
    pub(in crate::game_logic) fn matches(&self, birth: &Arc<()>) -> bool {
        std::ptr::eq(self.birth.as_ptr(), Arc::as_ptr(birth))
    }
}
impl super::PartitionManager {
    /// ThingFactory.cpp317: after all onCreate, before initObject/Drawable.
    /// Allocation attaches a module and marks it dirty, but does not fill cells.
    pub(in crate::game_logic) fn namespace(&self) -> &Arc<()> {
        &self.namespace
    }

    pub(in crate::game_logic) fn attach_receiving_object(
        &mut self,
        object: &mut crate::game_logic::Object,
    ) {
        // Reject an observation clone/foreign attachment before mutating cells.
        object.validate_partition_namespace(&self.namespace);
        let id = object.id.0;
        self.attach_receiving_identity(id, &object.display.visual_draw_identity_token, |partition| {
            // Contained objects report visible without consulting PartitionData.
            // A new partition must start with fresh visibility history.
            if object.transit.contained_by.is_some() {
                partition.retire_object_shroud_history(id, false);
            }
            partition.create_object_ghost(object)
        });
        object.bind_partition_namespace(&self.namespace);
    }

    #[cfg(test)]
    pub(super) fn attach_receiving_identity_for_test(&mut self, id: u32, birth: &Arc<()>) {
        self.attach_receiving_identity(id, birth, |_| None);
    }

    fn attach_receiving_identity(
        &mut self,
        id: u32,
        birth: &Arc<()>,
        create_ghost: impl FnOnce(&mut Self) -> Option<W3DGhostSceneId>,
    ) {
        if let Some(module) = self.object_cells.get(&id) {
            assert!(
                module.matches(birth),
                "partition attachment cannot retarget an existing Object lifetime"
            );
            return;
        }
        let ghost = create_ghost(self);
        self.object_cells.insert(id, PartitionObject {
            birth: Some(Arc::downgrade(birth)),
            ghost,
            ..Default::default()
        });
        self.mark_receiving_object_dirty(id, birth, true);
    }

    pub(in crate::game_logic) fn receiving_object_is_attached(
        &self,
        id: u32,
        birth: &Arc<()>,
    ) -> bool {
        self.object_cells
            .get(&id)
            .is_some_and(|module| module.matches(birth))
    }
    /// First dirty request prepends; subsequent requests upgrade flags in place.
    /// A detached Object has no PartitionData and cannot dirty this owner.
    pub(in crate::game_logic) fn mark_receiving_object_dirty(
        &mut self,
        id: u32,
        birth: &Arc<()>,
        cells: bool,
    ) {
        self.queue_dirty(id, birth, cells, true);
    }

    /// Restore can queue cell maintenance without a collision pass. A live
    /// request always enables collisions and keeps the first queue position.
    pub(super) fn queue_dirty(
        &mut self, id: u32, birth: &Arc<()>, cells: bool, check_collisions: bool,
    ) -> bool {
        let Some(module) = self.object_cells.get_mut(&id) else { return false };
        if !module.matches(birth) {
            return false;
        }
        if let Some(at) = module.pending_index {
            let PartitionWork::Object(dirty) = &mut self.dirty[at] else { unreachable!() };
            assert!(
                dirty.object_id == id && dirty.matches(birth),
                "pending partition dirty lifetime mismatch"
            );
            dirty.update_cells |= cells;
            dirty.check_collisions |= check_collisions;
        } else {
            module.pending_index = Some(self.dirty.len());
            self.dirty.push(PartitionWork::Object(PartitionDirty {
                object_id: id,
                update_cells: cells,
                check_collisions,
                birth: Arc::downgrade(birth),
            }));
        }
        if cells {
            self.pending_cell_updates.insert(id);
        }
        true
    }

    /// Unregister cancels contacts. A retained ghost inherits an already
    /// queued COI refresh at the old module's place in the dirty list.
    pub(super) fn detach_dirty_partition(&mut self, id: u32, at: usize, ghost: Option<W3DGhostSceneId>) {
        self.pending_cell_updates.remove(id);
        let PartitionWork::Object(dirty) = &self.dirty[at] else { unreachable!() };
        assert_eq!(dirty.object_id, id);
        if let Some(ghost) = ghost.filter(|_| dirty.update_cells) {
            self.dirty[at] = PartitionWork::Ghost(ghost);
        } else {
            if let Some(module) = ghost.and_then(|g| self.ghost_cells.get_mut(&g)) {
                module.pending_index = None;
            }
            self.dirty[at] = PartitionWork::Cancelled;
            self.trim_cancelled();
        }
    }

    // Each cancelled entry is popped once, including during mass retirement.
    // The tail is always live, so the empty check remains constant time.
    pub(super) fn trim_cancelled(&mut self) {
        while matches!(self.dirty.last(), Some(PartitionWork::Cancelled)) {
            self.dirty.pop();
        }
    }

    pub(super) fn dirty_objects(&self) -> impl DoubleEndedIterator<Item = &PartitionDirty> {
        self.dirty.iter().filter_map(|work| match work {
            PartitionWork::Object(object) => Some(object),
            PartitionWork::Ghost(_) | PartitionWork::Cancelled => None,
        })
    }

    #[inline]
    pub(in crate::game_logic) fn has_receiving_dirty(&self) -> bool {
        !self.dirty.is_empty()
    }

    /// Null-parent PartitionData has no Object callbacks or collision pass.
    /// Finish its cell work in order before returning the next live module.
    pub(in crate::game_logic) fn take_next_receiving_dirty(&mut self) -> Option<PartitionDirty> {
        loop {
            let work = self.dirty.pop()?;
            self.trim_cancelled();
            match work {
                PartitionWork::Cancelled => continue,
                PartitionWork::Object(dirty) => {
                    if dirty.update_cells {
                        self.pending_cell_updates.remove(dirty.object_id);
                    }
                    if let Some(module) = self.object_cells.get_mut(&dirty.object_id) {
                        module.pending_index = None;
                    }
                    return Some(dirty);
                }
                PartitionWork::Ghost(ghost) => {
                    if let Some(module) = self.ghost_cells.get_mut(&ghost) {
                        module.pending_index = None;
                    }
                    self.refresh_orphan_footprint(ghost);
                }
            }
        }
    }
    pub(in crate::game_logic) fn receiving_transform_changed(
        &mut self,
        object: &mut crate::game_logic::Object,
        old: glam::Vec3,
        old_angle: f32,
    ) {
        let current = object.get_position();
        let moved = (old - current).abs().cmpgt(glam::Vec3::splat(0.01)).any();
        if moved {
            self.refresh_object_map_status(object);
        }
        let id = object.id.0;
        let birth = &object.display.visual_draw_identity_token;
        let attached = if moved || (old_angle - object.get_orientation()).abs() > 0.01 {
            self.queue_dirty(id, birth, true, true)
        } else {
            // Even tiny steps can accumulate while waiting for a restamp.
            self.is_pending_cell_update(id) && self.receiving_object_is_attached(id, birth)
        };
        if attached {
            let fp = crate::game_logic::game_logic::host_object_footprint(object);
            self.pending_cell_updates.record_move(super::CellOccupant::of(
                id, current.x, current.z, fp,
            ));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_and_reuse_forget_the_previous_motion_bound() {
        let mut owner = super::super::PartitionManager::new();
        let birth = Arc::new(());
        let moved = super::super::CellOccupant {
            id: 7, x: 80., z: 90., contact_radius: 4.,
        };
        owner.attach_receiving_identity_for_test(7, &birth);
        owner.pending_cell_updates.record_move(moved);
        owner.mark_receiving_object_dirty(7, &birth, false);
        owner.mark_receiving_object_dirty(7, &Arc::new(()), true);
        assert!(!owner.pending_cell_updates.may_reach(7, glam::Vec3::ZERO, 1.));
        assert!(owner.pending_cell_updates.may_reach(7, glam::Vec3::new(80., 0., 90.), 1.));
        owner.mark_receiving_object_dirty(7, &birth, true);
        assert!(owner.pending_cell_updates.may_reach(7, glam::Vec3::ZERO, 1.));
        owner.pending_cell_updates.record_move(moved);
        owner.unregister_object(7);
        owner.attach_receiving_identity_for_test(7, &Arc::new(()));
        assert!(owner.pending_cell_updates.may_reach(7, glam::Vec3::ZERO, 1.));
    }

    #[test]
    fn mass_retirement_keeps_order_and_does_not_shift_other_pending_indices() {
        let mut owner = super::super::PartitionManager::new();
        let birth = Arc::new(());
        for id in 1..=1024 {
            owner.attach_receiving_identity_for_test(id, &birth);
        }
        for id in (1..=1024).step_by(2) {
            assert!(owner.unregister_object(id));
        }
        assert_eq!(owner.dirty_objects().count(), 512);
        for id in (2..=1024).step_by(2) {
            assert_eq!(owner.object_cells[&id].pending_index, Some(id as usize - 1));
            owner.mark_receiving_object_dirty(id, &birth, true);
        }
        let replacement = Arc::new(());
        owner.attach_receiving_identity_for_test(1, &replacement);
        assert!(owner.take_next_receiving_dirty().unwrap().matches(&replacement));
        for id in (2..=1024).rev().step_by(2) {
            assert_eq!(owner.take_next_receiving_dirty().unwrap().object_id, id);
        }
        assert!(!owner.has_receiving_dirty());
    }

    #[test]
    fn restored_cell_only_work_preserves_order_and_upgrades_in_place() {
        let mut owner = super::super::PartitionManager::new();
        let birth = Arc::new(());
        for id in 1..=2 {
            owner.attach_receiving_identity_for_test(id, &birth);
        }
        while owner.take_next_receiving_dirty().is_some() {}
        assert!(owner.queue_dirty(1, &birth, true, false));
        assert!(owner.queue_dirty(2, &birth, true, false));
        assert!(!owner.queue_dirty(2, &Arc::new(()), true, true));
        owner.mark_receiving_object_dirty(1, &birth, false);
        assert_eq!(
            owner.dirty_objects()
                .map(|work| (work.object_id, work.update_cells, work.check_collisions))
                .collect::<Vec<_>>(),
            [(1, true, true), (2, true, false)]
        );
        assert!(owner.is_pending_cell_update(2));
        assert_eq!(owner.take_next_receiving_dirty().map(|work| work.object_id), Some(2));
        assert!(!owner.is_pending_cell_update(2));
        assert!(owner.is_pending_cell_update(1));
    }

    #[test]
    fn dirty_upgrade_survives_removal_of_an_earlier_entry() {
        let mut owner = super::super::PartitionManager::new();
        let birth = Arc::new(());
        for id in 1..=3 {
            owner.attach_receiving_identity_for_test(id, &birth);
        }
        assert!(owner.unregister_object(1));
        owner.mark_receiving_object_dirty(2, &birth, true);
        assert_eq!(owner.take_next_receiving_dirty().unwrap().object_id, 3);
        assert_eq!(owner.take_next_receiving_dirty().unwrap().object_id, 2);
        assert!(!owner.has_receiving_dirty());
    }

    #[test]
    fn actual_partition_owner_preserves_first_dirty_upgrade_and_birth_identity() {
        let mut owner = super::super::PartitionManager::new();
        let a = Arc::new(());
        let b = Arc::new(());
        owner.attach_receiving_identity_for_test(1, &a);
        owner.attach_receiving_identity_for_test(2, &b);
        owner.mark_receiving_object_dirty(1, &a, true);
        assert_eq!(owner.take_next_receiving_dirty().unwrap().object_id, 2);
        assert_eq!(owner.take_next_receiving_dirty().unwrap().object_id, 1);
        assert!(owner.take_next_receiving_dirty().is_none());
        owner.mark_receiving_object_dirty(1, &a, false);
        owner.mark_receiving_object_dirty(2, &b, false);
        owner.mark_receiving_object_dirty(1, &a, true);
        assert_eq!(owner.take_next_receiving_dirty().unwrap().object_id, 2);
        let first = owner.take_next_receiving_dirty().unwrap();
        assert_eq!(first.object_id, 1);
        assert!(first.update_cells);
        let mut peer = super::super::PartitionManager::new();
        peer.attach_receiving_identity_for_test(1, &Arc::new(()));
        owner.unregister_object(1);
        assert!(owner.take_next_receiving_dirty().is_none());
        assert_eq!(peer.take_next_receiving_dirty().unwrap().object_id, 1);
    }
}
