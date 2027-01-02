//! Shared scoped owners for integration tests that exercise legacy free-function bridges.
#![allow(dead_code)]

use gamelogic::system::engine_stores::{WorldServices, install_services, new_world_services, retire_services};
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
        retire_services(&self.services);
    }
}

/// RAII publication of one legacy Core engine owner for tests that deliberately
/// exercise pre-Main object-registry/module compatibility paths.
pub struct EngineStoresScope {
    stores: Arc<WorldServices>,
}

impl EngineStoresScope {
    pub fn new() -> Self {
        let stores = new_world_services();
        install_services(Arc::clone(&stores));
        Self { stores }
    }
}

