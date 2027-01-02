//! Per-world logic subsystem managers.
//!
//! Formerly process `OnceLock` / `Lazy` singletons under `system/` and
//! `commands/command_queue`. Each `WorldServices` owns a fresh bundle so
//! parallel instances never share beacon or command-queue state. Cave networks
//! belong to each driving GameLogic.

use crate::commands::command_queue::CommandQueueManager;
use crate::common::{Int, MAX_PLAYER_COUNT};
use crate::system::beacon_manager::BeaconManager;
use std::sync::{Arc, Mutex, RwLock};

/// Bundle of GameLogic subsystem managers owned by one world/session.
pub(crate) struct WorldLogicManagers {
    /// C++ `ThePartitionManager` cell grid for this world.
    pub(crate) partition: Arc<RwLock<crate::object::collide::partition_manager::PartitionManager>>,
}

impl WorldLogicManagers {
    fn new() -> Self {
        // C++ `ThePartitionManager`: one manager, shared by the collision system.
        let partition = Arc::new(RwLock::new(
            crate::object::collide::partition_manager::PartitionManager::new(),
        ));
        Self {
            partition,
        }
    }
}

impl Default for WorldLogicManagers {
    fn default() -> Self {
        Self::new()
    }
}
