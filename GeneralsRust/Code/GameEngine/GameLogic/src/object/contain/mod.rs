//! Object Containment System
//!
//! This module provides various container implementations for the Command & Conquer Generals
//! Zero Hour game logic. Each container type has specialized behavior for different gameplay
//! mechanics such as transportation, garrisoning, healing, and special abilities.
//!
//! ## Container Types
//!
//! - **OpenContain**: Base container functionality for all containment systems
//! - **TransportContain**: Standard transport functionality for moving units
//! - **GarrisonContain**: Building garrisoning with combat positioning and healing
//! - **HealContain**: Medical facilities that heal contained units over time
//! - **CaveContain**: Cave network system with distributed containment
//! - **TunnelContain**: Tunnel network transportation system
//! - **HelixContain**: Specialized Helix transport with external payload
//! - **OverlordContain**: Tank-based container with external riders
//! - **ParachuteContain**: Airborne deployment and parachute drops
//! - **RailedTransportContain**: Rail-based transportation system
//! - **RiderChangeContain**: Container that can transform rider types
//! - **InternetHackContain**: Specialized container for hacking functionality
//! - **MobNexusContain**: Mob-based containment system
//!
//! ## Architecture
//!
//! All containers inherit from OpenContain which provides the fundamental containment
//! functionality. Specialized containers override specific methods to implement their
//! unique behaviors while maintaining compatibility with the base system.
//!
//! ## Thread Safety
//!
//! All container modules use thread-safe patterns with Arc<Mutex<T>> for shared data
//! and proper synchronization mechanisms to ensure safe concurrent access in a
//! multi-threaded game environment.

// Re-export all container modules
pub mod cave_contain;
pub mod garrison_contain;
pub mod heal_contain;
pub mod helix_contain;
pub mod internet_hack_contain;
pub mod mob_nexus_contain;
pub mod open_contain;
pub mod overlord_contain;
pub mod parachute_contain;
pub mod railed_transport_contain;
pub mod rider_change_contain;
pub mod transport_contain;
pub mod tunnel_contain;

// Re-export main types for easy access
pub use cave_contain::{CaveContain, CaveContainModuleData};
pub use garrison_contain::{
    EvacDisposition, GarrisonContain, GarrisonContainModuleData, GarrisonPointCondition,
    GarrisonPointData, StationPointData, named_evac_disposition,
    record_named_evac_disposition,
};
pub use heal_contain::{HealContain, HealContainModuleData};
pub use helix_contain::{HelixContain, HelixContainModuleData};
pub use internet_hack_contain::{InternetHackContain, InternetHackContainModuleData};
pub use mob_nexus_contain::{MobNexusContain, MobNexusContainModuleData};
pub use open_contain::{
    CONTAIN_MAX_UNKNOWN,
    ObjectTemplate, OpenContain, OpenContainModuleData,
    leftover_do_load_sound, leftover_do_unload_sound,
};
pub use overlord_contain::{OverlordContain, OverlordContainModuleData};
pub use parachute_contain::{ParachuteContain, ParachuteContainModuleData};
pub use railed_transport_contain::{RailedTransportContain, RailedTransportContainModuleData};
pub use rider_change_contain::{RiderChangeContain, RiderChangeContainModuleData};
pub use transport_contain::{
    InitialPayload, TransportContain, TransportContainModuleData,
};
pub use tunnel_contain::{TunnelContain, TunnelContainModuleData};

use crate::common::{GameResult, ObjectID};
use crate::object::{Object, ObjectId};
use game_engine::common::ini::{FieldParse, INI, INIError};

pub(crate) fn should_cancel_containment_after_booby_trap(
    objects: &crate::object::registry::ObjectLookup,
    owner_id: Option<ObjectID>,
    obj_id: ObjectID,
) -> bool {
    let Some(owner_id) = owner_id else {
        return false;
    };
    if owner_id == crate::common::INVALID_ID || obj_id == crate::common::INVALID_ID {
        return false;
    }
    objects
        .with_object(owner_id, |owner_guard| {
            objects
                .with_object(obj_id, |obj_guard| {
                    owner_guard.check_and_detonate_booby_trap(Some(obj_guard))
                        && (owner_guard.is_effectively_dead() || obj_guard.is_effectively_dead())
                })
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

/// C++ TransportContain/MobNexusContain: if the rider is a special zero-slot
/// container (parachute), validate the first contained infantry instead.
pub(crate) fn unwrap_special_zero_slot_rider(obj: &Object) -> Option<ObjectID> {
    let contain = obj.get_contain()?;
    let guard = contain.lock().ok()?;
    if guard.get_max_capacity() != 0 {
        return None;
    }
    Some(*guard.get_contained_objects().first()?)
}

/// Trait for common container functionality
pub trait ContainerInterface {
    /// Check if this container can contain the given object
    fn can_contain(&self, obj: &Object) -> bool;

    /// Add object to container by ID.
    fn add_object(&mut self, obj_id: ObjectID) -> GameResult<()>;

    /// Remove object from container by ID.
    fn remove_object(&mut self, obj_id: ObjectID) -> GameResult<()>;

    /// Get current capacity usage
    fn get_usage(&self) -> (u32, u32); // (current, max)

    /// Check if container is full
    fn is_full(&self) -> bool {
        let (current, max) = self.get_usage();
        max != u32::MAX && current >= max
    }

    /// Check if container is empty
    fn is_empty(&self) -> bool {
        self.get_usage().0 == 0
    }
}

/// Container factory for creating appropriate container types
pub struct ContainerFactory;

pub trait ContainerIniParse {
    fn parse_from_config(&mut self, config: &str) -> Result<(), INIError>;
}

pub(super) fn parse_with_fields_allow_unknown<T>(
    config: &str,
    data: &mut T,
    fields: &[FieldParse<T>],
) -> Result<(), INIError> {
    let mut ini = INI::new();
    ini.with_inline_source(config, |ini| {
        ini.init_from_ini_with_fields_allow_unknown(data, fields)
    })?;
    Ok(())
}

pub(super) fn parse_duration_frames_real(token: &str) -> Result<f32, INIError> {
    INI::parse_duration_real(token)
}

/// Container manager for tracking all containers in the game
pub struct ContainerManager {
    containers: std::collections::HashMap<ObjectId, Box<dyn ContainerInterface>>,
}

impl ContainerManager {
    /// Create a new container manager
    pub fn new() -> Self {
        Self {
            containers: std::collections::HashMap::new(),
        }
    }

    /// Get container by object ID
    pub fn get_container(&self, object_id: &ObjectId) -> Option<&dyn ContainerInterface> {
        self.containers.get(object_id).map(|c| c.as_ref())
    }

    /// Update all containers (called once per frame)
    pub fn update_all(&mut self) -> GameResult<()> {
        // Implementation would update all registered containers
        Ok(())
    }

    /// Get statistics about all containers
    pub fn get_statistics(&self) -> ContainerStatistics {
        let mut stats = ContainerStatistics::default();

        for container in self.containers.values() {
            let (current, _max) = container.get_usage();
            stats.total_containers += 1;
            stats.total_contained_objects += current;

            if container.is_full() {
                stats.full_containers += 1;
            }
            if container.is_empty() {
                stats.empty_containers += 1;
            }
        }

        stats
    }
}

/// Statistics about container usage
#[derive(Debug, Default)]
pub struct ContainerStatistics {
    pub total_containers: u32,
    pub total_contained_objects: u32,
    pub full_containers: u32,
    pub empty_containers: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_container_manager_creation() {
        let manager = ContainerManager::new();
        assert_eq!(manager.containers.len(), 0);
    }

    #[test]
    fn test_container_statistics() {
        let stats = ContainerStatistics::default();
        assert_eq!(stats.total_containers, 0);
        assert_eq!(stats.total_contained_objects, 0);
    }

    #[test]
    fn test_contain_max_unknown() {
        assert_eq!(CONTAIN_MAX_UNKNOWN, -1);
    }

    #[test]
    fn parse_duration_frames_real_matches_cpp_scan_real() {
        assert_eq!(
            parse_duration_frames_real("1500ms").expect("duration"),
            45.0
        );
        // C++ INI::parseDurationReal uses scanReal ("%f"): "1.5s" scans 1.5 ms, not seconds.
        assert_eq!(
            parse_duration_frames_real("1.5s").expect("duration"),
            INI::convert_duration_msecs_to_frames(1.5)
        );
    }
}

/// Tests assemble containers outside an Object factory; bind them to the
/// world the test published, explicitly, the way assembly binds production
/// containers (OpenContain has no unbound fallback).
#[cfg(test)]
pub(crate) fn bound_to_test_world<C: crate::modules::ContainModuleInterface>(mut contain: C) -> C {
    let services = crate::system::engine_stores::active_services();
    contain.bind_owning_world(&std::sync::Arc::downgrade(&services));
    contain
}
