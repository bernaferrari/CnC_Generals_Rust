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
    pub(crate) beacon: Arc<Mutex<BeaconManager>>,
    pub(crate) command_queue: Arc<Mutex<CommandQueueManager>>,
    /// C++ `TheThingFactory` object-creation side (`ObjectFactory`).
    pub(crate) object_factory: Arc<RwLock<crate::object::object_factory::ObjectFactory>>,
    /// Construction progress tracking for this world's buildings.
    pub(crate) construction: RwLock<crate::object::production::construction::ConstructionManager>,
    /// C++ `TheCrateSystem` runtime templates.
    pub(crate) crates: Arc<RwLock<crate::object::crate_system::CrateSystem>>,
    /// Collision broadphase for this world's objects.
    pub(crate) collision: Arc<RwLock<crate::object::collide::CollisionSystem>>,
    /// Skirmish AI player integration (C++ `TheAI` player list side).
    pub(crate) ai_integration: Arc<RwLock<Option<crate::ai::integration::AiIntegrationManager>>>,
    /// C++ `ThePartitionManager` cell grid for this world.
    pub(crate) partition: Arc<RwLock<crate::object::collide::partition_manager::PartitionManager>>,
    /// Collide-module dispatch table for this world's objects.
    pub(crate) collision_manager: Arc<crate::object::collide::CollisionManager>,
}

impl WorldLogicManagers {
    /// Construct the manager bundle bound to its owning world's CommonServices.
    /// In particular, object births receive the module catalog being populated
    /// for that same content owner rather than resolving a catalog ambiently.
    pub(crate) fn for_common(
        common: &game_engine::common::common_services::CommonServices,
    ) -> Self {
        Self::with_module_factory_slot(Arc::clone(&common.module_factory))
    }

    fn with_module_factory_slot(
        module_factory_slot: Arc<parking_lot::Mutex<Option<game_engine::common::thing::module_factory::ModuleFactory>>>,
    ) -> Self {
        // C++ `ThePartitionManager`: one manager, shared by the collision system.
        let partition = Arc::new(RwLock::new(
            crate::object::collide::partition_manager::PartitionManager::new(),
        ));
        Self {
            beacon: Arc::new(Mutex::new(BeaconManager::new())),
            command_queue: Arc::new(Mutex::new(CommandQueueManager::new(
                MAX_PLAYER_COUNT as Int,
            ))),
            object_factory: Arc::new(RwLock::new(
                crate::object::object_factory::ObjectFactory::with_module_factory_slot(
                    module_factory_slot,
                ),
            )),
            construction: RwLock::new(
                crate::object::production::construction::ConstructionManager::new(),
            ),
            crates: Arc::new(RwLock::new(crate::object::crate_system::CrateSystem::new())),
            collision: Arc::new(RwLock::new(
                crate::object::collide::CollisionSystem::with_partition(Arc::clone(&partition)),
            )),
            ai_integration: Arc::new(RwLock::new(None)),
            partition,
            collision_manager: Arc::new(crate::object::collide::CollisionManager::new()),
        }
    }
}

impl Default for WorldLogicManagers {
    fn default() -> Self {
        Self::with_module_factory_slot(Arc::new(parking_lot::Mutex::new(None)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::engine_stores::new_world_services;

    /// Factory, construction, crate and AI-integration state belongs to the
    /// published world rather than a process singleton.
    #[test]
    fn published_worlds_resolve_their_own_factory_crate_and_ai_slots() {
        use crate::system::engine_stores::with_world_services;
        let a = new_world_services();
        let b = new_world_services();
        let pick = |s: &Arc<crate::system::engine_stores::WorldServices>| {
            with_world_services(s, || {
                (
                    crate::object::object_factory::get_object_factory(),
                    s.logic_managers().construction.read().unwrap().active_tasks().len(),
                    crate::object::crate_system::get_crate_system(),
                )
            })
        };
        let (fa, ca, ka) = pick(&a);
        let (fb, cb, kb) = pick(&b);
        assert!(!Arc::ptr_eq(&fa, &fb));
        assert_eq!((ca, cb), (0, 0));
        a.logic_managers().construction.write().unwrap()
            .start_construction(1, 2, 100.0, 4, false).unwrap();
        assert_eq!(pick(&a).1, 1);
        assert_eq!(pick(&b).1, 0);
        assert!(!Arc::ptr_eq(&ka, &kb));
        with_world_services(&a, || {
            *a.logic_managers().ai_integration.write().unwrap() =
                Some(crate::ai::integration::AiIntegrationManager::new());
        });
        let has_ai = |s: &Arc<crate::system::engine_stores::WorldServices>| {
            with_world_services(s, || crate::ai::integration::with_ai_integration(|_| ()).is_some())
        };
        assert!(has_ai(&a));
        assert!(!has_ai(&b));
    }
}
