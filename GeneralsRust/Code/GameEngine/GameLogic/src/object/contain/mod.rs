//! Object Containment System (gutted shell; authored `*ContainModuleData` live in `generals_sim`).
//!
//! All `*ContainModuleData` types are re-exported verbatim from
//! `generals_sim::object::{open_contain, contain_data, transport_contain_data}` so their
//! `TypeId` and INI parsing stay identical. Runtime `*Contain` structs are zero-logic no-op
//! stubs implementing `ContainModuleInterface` and `ContainerInterface`.



pub mod open_contain {
    

    
    
    
    
    

    
pub(crate) use generals_sim::object::open_contain::OpenContainModuleData;
}

pub mod transport_contain {
    

    
    use crate::locomotor::SURFACE_AIR;
    use crate::modules::AIUpdateInterface;
    
    

    
pub(crate) use generals_sim::object::transport_contain_data::TransportContainModuleData;

    /// Object.cpp:3336: query the selected locomotor using the AI loan the
    /// exit operation already owns; AirborneTarget is a targeting-height status.
    pub(crate) fn selected_locomotor_is_airborne(ai: &dyn AIUpdateInterface) -> bool {
        if let Some(services) = crate::system::engine_stores::try_active_services()
            && let Some(locomotor_set) = ai.get_locomotor_set_clone() {
                services.set_reentrant_locomotor_snapshot(Some(locomotor_set));
            }
        let mut airborne = false;
        ai.with_cur_locomotor(&mut |locomotor| {
            airborne = locomotor.get_legal_surfaces() & SURFACE_AIR != 0
        });
        airborne
    }
}

pub mod garrison_contain {
    
    

    
    
    
    

    pub(crate) use generals_sim::object::contain_data::GarrisonContainModuleData;
}

pub mod cave_contain {
    

    
    
    
    

    pub(crate) use generals_sim::object::contain_data::CaveContainModuleData;
}

pub mod heal_contain {
    

    
    
    

    pub(crate) use generals_sim::object::contain_data::HealContainModuleData;
}

pub mod helix_contain {
    

    
    
    

    pub(crate) use generals_sim::object::transport_contain_data::HelixContainModuleData;
}

pub mod internet_hack_contain {
    

    
    
    

    pub(crate) use generals_sim::object::transport_contain_data::InternetHackContainModuleData;
}

pub mod mob_nexus_contain {
    

    
    
    

    
pub(crate) use generals_sim::object::contain_data::MobNexusContainModuleData;
}

pub mod overlord_contain {
    

    
    
    

    pub(crate) use generals_sim::object::transport_contain_data::OverlordContainModuleData;
}

pub mod parachute_contain {
    

    
    
    

    pub(crate) use generals_sim::object::contain_data::ParachuteContainModuleData;
}

pub mod railed_transport_contain {
    

    
    
    

    pub(crate) use generals_sim::object::transport_contain_data::RailedTransportContainModuleData;
}

pub mod rider_change_contain {
    

    
    
    

    pub(crate) use generals_sim::object::transport_contain_data::RiderChangeContainModuleData;
}

pub mod tunnel_contain {
    

    
    
    

    pub(crate) use generals_sim::object::contain_data::TunnelContainModuleData;
}

// Re-export main types for easy access.
pub(crate) use cave_contain::CaveContainModuleData;
pub(crate) use garrison_contain::GarrisonContainModuleData;
pub(crate) use heal_contain::HealContainModuleData;
pub(crate) use helix_contain::HelixContainModuleData;
pub(crate) use internet_hack_contain::InternetHackContainModuleData;
pub(crate) use mob_nexus_contain::MobNexusContainModuleData;
pub(crate) use open_contain::OpenContainModuleData;
pub(crate) use overlord_contain::OverlordContainModuleData;
pub(crate) use parachute_contain::ParachuteContainModuleData;
pub(crate) use railed_transport_contain::RailedTransportContainModuleData;
pub(crate) use rider_change_contain::RiderChangeContainModuleData;
pub(crate) use transport_contain::TransportContainModuleData;
pub(crate) use tunnel_contain::TunnelContainModuleData;





#[cfg(test)]
pub(crate) fn bound_to_test_world<C: crate::modules::ContainModuleInterface>(mut contain: C) -> C {
    let services = crate::system::engine_stores::active_services();
    contain.bind_owning_world(&std::sync::Arc::downgrade(&services));
    contain
}
