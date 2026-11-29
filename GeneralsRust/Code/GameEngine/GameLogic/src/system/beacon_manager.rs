//! Beacon Manager facade.
//!
//! The manager implementation now lives in `generals-sim`; this module keeps
//! the original import surface plus the per-instance singleton accessor and
//! convenience helpers bound to it.

pub use generals_sim::beacon::*;

/// Access the per-instance BeaconManager. The UI layer consumes entries from
/// this registry to display and synchronize strategic markers.
pub fn get_beacon_manager() -> std::sync::Arc<std::sync::Mutex<BeaconManager>> {
    std::sync::Arc::clone(
        &crate::system::engine_stores::active_services()
            .logic_managers()
            .beacon,
    )
}

/// Convenience helper that drains all beacon updates since the previous call.
pub fn drain_beacon_updates() -> Vec<BeaconUpdate> {
    let manager_arc = get_beacon_manager();
    match manager_arc.lock() {
        Ok(mut manager) => manager.drain_updates(),
        Err(_) => Vec::new(),
    }
}

/// Snapshot all active beacons for UI layers that want immediate state.
pub fn snapshot_beacons() -> Vec<BeaconEntry> {
    let manager_arc = get_beacon_manager();
    match manager_arc.lock() {
        Ok(manager) => manager.snapshot(),
        Err(_) => Vec::new(),
    }
}
