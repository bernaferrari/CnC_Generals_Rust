//! Shared scoped owners for integration tests that exercise legacy free-function bridges.
#![allow(dead_code)]

use gamelogic::system::engine_stores::{
    EngineStores, WorldServices, install_active, install_services, new_for_world, new_world_services,
    uninstall_active_if_current, uninstall_services,
};
use std::sync::Arc;

/// RAII publication of one receiving WorldServices owner.
///
/// Integration binaries do not compile dependency crates with `cfg(test)`, so
/// ownerless test fallbacks inside those crates are unavailable. Installing the
/// owner explicitly also publishes its CommonServices while this guard is live.
pub struct WorldServicesScope {
    services: Arc<WorldServices>,
}

impl WorldServicesScope {
    pub fn new() -> Self {
        let services = new_world_services();
        install_services(Arc::clone(&services));
        Self { services }
    }
}

impl Drop for WorldServicesScope {
    fn drop(&mut self) {
        uninstall_services(&self.services);
    }
}

/// RAII publication of one legacy Core engine owner for tests that deliberately
/// exercise pre-Main object-registry/module compatibility paths.
pub struct EngineStoresScope {
    stores: Arc<EngineStores>,
}

impl EngineStoresScope {
    pub fn new() -> Self {
        let stores = new_for_world();
        install_active(Arc::clone(&stores));
        Self { stores }
    }
}

impl Drop for EngineStoresScope {
    fn drop(&mut self) {
        uninstall_active_if_current(&self.stores);
    }
}
