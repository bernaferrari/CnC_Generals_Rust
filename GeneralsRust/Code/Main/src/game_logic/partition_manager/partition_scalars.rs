use super::{HostPartitionAffectStamp, PartitionManager};
use generals_sim::shroud::ShroudManager;
use std::sync::{Arc, Mutex};

/// A dependency handle to the existing service, not another scalar store.
pub(super) struct ScalarOwner(Arc<Mutex<ShroudManager>>);
impl std::fmt::Debug for ScalarOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReceivingScalarOwner")
    }
}

impl PartitionManager {
    fn scalar_grid(&self) -> Option<std::sync::MutexGuard<'_, ShroudManager>> {
        self.scalar_owner
            .as_ref()
            .map(|owner| crate::lock_or_recover(&owner.0))
    }

    /// Consume the visibility history for this PartitionData lifetime. The
    /// original unregister exception applies only to fogged objects seen
    /// before, even when the local client never captured a render snapshot.
    pub(in crate::game_logic) fn retire_object_shroud_history(
        &self,
        id: u32,
        has_ghost: bool,
    ) -> bool {
        use generals_sim::object::ObjectShroudStatus;

        let Some(mut shroud) = self.scalar_grid() else {
            return false;
        };
        let retain = has_ghost
            && (0..game_engine::common::game_common::MAX_PLAYER_COUNT).any(|player| {
                shroud.host_object_ever_seen(player as u32, id)
                    && shroud.get_host_object_shroud_status(player as u32, id)
                        == Some(ObjectShroudStatus::Fogged)
            });
        shroud.forget_host_object(id);
        retain
    }

    /// Explicit service dependency on the existing driving world's scalar grid.
    /// Construction only retains identity; it does not stamp or initialize cells.
    pub(crate) fn with_scalar_owner(owner: &Arc<Mutex<ShroudManager>>) -> Self {
        Self {
            scalar_owner: Some(ScalarOwner(Arc::clone(owner))),
            ..Self::new()
        }
    }

    pub(crate) fn capture_scalar_grid(
        &self,
    ) -> Result<Option<generals_sim::shroud::HostScalarGridSnapshot>, String> {
        self.scalar_grid()
            .ok_or("partition snapshot requires a scalar owner")?
            .capture_host_scalar_grid()
    }
    pub(crate) fn restore_scalar_grid(
        &mut self,
        snapshot: &generals_sim::shroud::HostScalarGridSnapshot,
    ) -> Result<(), String> {
        self.scalar_grid()
            .ok_or("partition snapshot requires a scalar owner")?
            .restore_host_scalar_grid(snapshot)
    }

    pub(crate) fn apply_scalar_stamp(
        &mut self,
        stamp: &HostPartitionAffectStamp,
        add: bool,
    ) -> bool {
        let Some(mut grid) = self.scalar_grid() else {
            return false;
        };
        if !grid.has_shroud_grid() {
            return false;
        }
        let center = glam::Vec3::new(stamp.x, stamp.z, 0.0);
        if add {
            grid.do_value_affect(&center, stamp.range, stamp.value, stamp.mask);
            grid.do_threat_affect(&center, stamp.range, stamp.threat, stamp.mask);
        } else {
            grid.undo_value_affect(&center, stamp.range, stamp.value, stamp.mask);
            grid.undo_threat_affect(&center, stamp.range, stamp.threat, stamp.mask);
        }
        // The guard ends before the Object operation resumes any authored callback.
        true
    }

    /// Only record a transition after the actor has updated its receipts.
    pub(in crate::game_logic) fn maintain_scalar_cell(
        &mut self,
        id: u32,
        position: glam::Vec3,
        maintain: impl FnOnce(&mut Self),
    ) {
        let (x, z) = self.receiving_cell_coords(position.x, position.z);
        let cell = (self.grid.is_none() || self.dense_slot(x, z).is_some()).then_some((x, z));
        if self
            .object_cells
            .get(&id)
            .is_some_and(|module| module.last_cell != cell)
        {
            maintain(self);
            if let Some(module) = self.object_cells.get_mut(&id) {
                module.last_cell = cell;
            }
        }
    }
}

#[test]
fn standalone_partition_has_no_scalar_receipts_or_snapshot_owner() {
    let mut partition = PartitionManager::new();
    assert!(!partition.apply_scalar_stamp(&HostPartitionAffectStamp::default(), true));
    assert!(partition.capture_scalar_grid().is_err());
}

impl crate::game_logic::GameLogic {
    #[cfg(test)]
    pub(crate) fn maintain_owned_partition_scalars(&mut self, id: crate::game_logic::ObjectId) {
        if let Some(object) = self.objects.get_mut(&id) {
            object.handle_partition_cell_maintenance_with_partition_owner(
                &mut self.partition_manager,
            );
        }
    }
}

#[test]
fn scalar_transitions_observe_the_prior_cell_once_including_grid_exit() {
    let mut shroud = ShroudManager::new();
    shroud
        .init_shroud_grid_at_origin_with_cell_size([0., 0.], 160., 160., 40.)
        .unwrap();
    let mut partition = PartitionManager::new();
    partition.configure_grid_from_shroud(&shroud);
    let birth = Arc::new(());
    partition.attach_receiving_identity_for_test(7, &birth);

    let mut prior = Vec::new();
    for x in [1., 39., 40., 41., -1., -2., 10.] {
        partition.maintain_scalar_cell(7, glam::Vec3::new(x, 0., 12.), |owner| {
            prior.push(owner.object_cells[&7].last_cell);
        });
    }
    assert_eq!(prior, [None, Some((0, 0)), Some((1, 0)), None]);
    assert_eq!(partition.object_cells[&7].last_cell, Some((0, 0)));
}
