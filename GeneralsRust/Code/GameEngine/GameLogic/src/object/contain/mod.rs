//! Object Containment System (gutted shell; authored `*ContainModuleData` live in `generals_sim`).
//!
//! All `*ContainModuleData` types are re-exported verbatim from
//! `generals_sim::object::{open_contain, contain_data, transport_contain_data}` so their
//! `TypeId` and INI parsing stay identical. Runtime `*Contain` structs are zero-logic no-op
//! stubs implementing `ContainModuleInterface` and `ContainerInterface`.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::common::{GameResult, ObjectID};
use crate::object::{Object, ObjectId};
use game_engine::common::ini::INIError;

pub mod open_contain {
    use std::sync::{RwLock, Weak};

    use crate::common::{GameResult, ObjectID, UnsignedInt};
    use crate::helpers::TheAudio;
    use crate::object::Object;
    use crate::system::engine_stores::WorldServices;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::open_contain::{CONTAIN_MAX_UNKNOWN, OpenContainModuleData};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ObjectRelationship {
        Ally,
        Enemy,
        Neutral,
        Self_,
    }

    #[derive(Debug, Clone)]
    pub struct ObjectTemplate {}

    pub fn leftover_do_load_sound(
        _audio: Option<&TheAudio>,
        _enter_sound: Option<&str>,
        _object_id: ObjectID,
        _load_sounds_enabled: bool,
        _now: UnsignedInt,
        _last_load_sound_frame: &mut UnsignedInt,
    ) {
    }

    pub fn leftover_do_unload_sound(
        _audio: Option<&TheAudio>,
        _exit_sound: Option<&str>,
        _object_id: ObjectID,
        _now: UnsignedInt,
        _last_unload_sound_frame: &mut UnsignedInt,
    ) {
    }

    #[derive(Debug, Default)]
    pub struct OpenContain {}

    impl OpenContain {
        pub fn bind_owning_world(&mut self, _world: &Weak<WorldServices>) {}

        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }

        pub(crate) fn new_for_owner(
            _object_id: ObjectID,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }

        pub fn add_to_contain_list(&mut self, _obj_id: ObjectID) -> GameResult<()> {
            Ok(())
        }
    }
}

pub mod transport_contain {
    use std::sync::{RwLock, Weak};

    use crate::common::{GameResult, ObjectID};
    use crate::locomotor::{LocomotorSet, SURFACE_AIR};
    use crate::modules::AIUpdateInterface;
    use crate::object::Object;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::transport_contain_data::{
        InitialPayload, TransportContainModuleData,
    };

    /// Clone of the locomotor set selected on the unit whose chain entry already
    /// borrowed its AI in the active world. `None` when no chain entry snapshotted one.
    pub(crate) fn reentrant_locomotor_snapshot() -> Option<LocomotorSet> {
        crate::system::engine_stores::try_active_services()
            .and_then(|services| services.reentrant_locomotor_snapshot())
    }

    /// Object.cpp:3336: query the selected locomotor using the AI loan the
    /// exit operation already owns; AirborneTarget is a targeting-height status.
    pub(crate) fn selected_locomotor_is_airborne(ai: &dyn AIUpdateInterface) -> bool {
        if let Some(services) = crate::system::engine_stores::try_active_services() {
            if let Some(locomotor_set) = ai.get_locomotor_set_clone() {
                services.set_reentrant_locomotor_snapshot(Some(locomotor_set));
            }
        }
        let mut airborne = false;
        ai.with_cur_locomotor(&mut |locomotor| {
            airborne = locomotor.get_legal_surfaces() & SURFACE_AIR != 0
        });
        airborne
    }

    #[derive(Debug, Default)]
    pub struct TransportContain {
        pub base: super::open_contain::OpenContain,
    }

    impl TransportContain {
        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }

        pub(crate) fn new_for_owner(
            _object_id: ObjectID,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }
    }
}

pub mod garrison_contain {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, RwLock, Weak};

    use crate::common::{Coord3D, GameResult, INVALID_ID, ObjectID};
    use crate::object::drawable::Drawable;
    use crate::object::{Object, ObjectId};
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::contain_data::GarrisonContainModuleData;

    #[derive(Debug, Clone, Copy)]
    pub enum GarrisonPointCondition {
        Pristine = 0,
        Damaged = 1,
        ReallyDamaged = 2,
    }

    #[derive(Debug)]
    pub struct GarrisonPointData {
        pub object_id: ObjectID,
        pub target_id: ObjectID,
        pub place_frame: u32,
        pub last_effect_frame: u32,
        pub effect: Option<Arc<RwLock<Drawable>>>,
        pub effect_id: Option<u32>,
    }

    impl Default for GarrisonPointData {
        fn default() -> Self {
            Self {
                object_id: INVALID_ID,
                target_id: INVALID_ID,
                place_frame: 0,
                last_effect_frame: 0,
                effect: None,
                effect_id: None,
            }
        }
    }

    #[derive(Debug, Clone)]
    pub struct StationPointData {
        pub occupant_id: Option<ObjectId>,
        pub position: Coord3D,
    }

    #[derive(Debug, Clone, Copy)]
    pub enum EvacDisposition {
        Invalid,
        ToLeft,
        ToRight,
        BurstFromCenter,
    }

    /// C++ ScriptActions SET_EVAC_LEFT_OR_RIGHT store on the driving world's map.
    pub fn record_named_evac_disposition(
        owner: &Mutex<HashMap<String, u32>>,
        name: &str,
        disposition: u32,
    ) {
        if let Ok(mut map) = owner.lock() {
            map.insert(name.to_ascii_lowercase(), disposition);
        }
    }

    pub fn named_evac_disposition(
        owner: &Mutex<HashMap<String, u32>>,
        name: &str,
    ) -> Option<u32> {
        owner
            .lock()
            .ok()?
            .get(&name.to_ascii_lowercase())
            .copied()
    }

    #[derive(Debug, Default)]
    pub struct GarrisonContain {
        pub base: super::open_contain::OpenContain,
    }

    impl GarrisonContain {
        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }
    }
}

pub mod cave_contain {
    use std::sync::{RwLock, Weak};

    use crate::common::GameResult;
    use crate::object::{Object, ObjectWorld};
    use crate::system::cave_system::CaveSystem;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::contain_data::CaveContainModuleData;

    #[derive(Debug, Default)]
    pub struct CaveContain {
        pub base: super::open_contain::OpenContain,
    }

    impl CaveContain {
        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
            _world: ObjectWorld,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }

        pub fn on_build_complete_in(&mut self, _system: &mut CaveSystem) -> GameResult<()> {
            Ok(())
        }
    }
}

pub mod heal_contain {
    use std::sync::{RwLock, Weak};

    use crate::common::GameResult;
    use crate::object::Object;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::contain_data::HealContainModuleData;

    #[derive(Debug, Default)]
    pub struct HealContain {
        pub base: super::open_contain::OpenContain,
    }

    impl HealContain {
        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }
    }
}

pub mod helix_contain {
    use std::sync::{RwLock, Weak};

    use crate::common::GameResult;
    use crate::object::Object;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::transport_contain_data::HelixContainModuleData;

    #[derive(Debug, Default)]
    pub struct HelixContain {
        pub base: super::transport_contain::TransportContain,
    }

    impl HelixContain {
        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }
    }
}

pub mod internet_hack_contain {
    use std::sync::{RwLock, Weak};

    use crate::common::GameResult;
    use crate::object::Object;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::transport_contain_data::InternetHackContainModuleData;

    #[derive(Debug, Default)]
    pub struct InternetHackContain {
        pub base: super::transport_contain::TransportContain,
    }

    impl InternetHackContain {
        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }
    }
}

pub mod mob_nexus_contain {
    use std::sync::{RwLock, Weak};

    use crate::common::GameResult;
    use crate::object::Object;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::contain_data::{InitialPayload, MobNexusContainModuleData};

    #[derive(Debug, Default)]
    pub struct MobNexusContain {
        pub base: super::open_contain::OpenContain,
    }

    impl MobNexusContain {
        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }
    }
}

pub mod overlord_contain {
    use std::sync::{RwLock, Weak};

    use crate::common::GameResult;
    use crate::object::Object;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::transport_contain_data::OverlordContainModuleData;

    #[derive(Debug, Default)]
    pub struct OverlordContain {
        pub base: super::transport_contain::TransportContain,
    }

    impl OverlordContain {
        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }

        pub(crate) fn activate_redirected_contain(&mut self) -> GameResult<()> {
            Ok(())
        }
    }
}

pub mod parachute_contain {
    use std::sync::{RwLock, Weak};

    use crate::common::GameResult;
    use crate::object::Object;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::contain_data::ParachuteContainModuleData;

    #[derive(Debug, Default)]
    pub struct ParachuteContain {
        pub base: super::open_contain::OpenContain,
    }

    impl ParachuteContain {
        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }
    }
}

pub mod railed_transport_contain {
    use std::sync::{RwLock, Weak};

    use crate::common::GameResult;
    use crate::object::Object;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::transport_contain_data::RailedTransportContainModuleData;

    #[derive(Debug, Default)]
    pub struct RailedTransportContain {
        pub base: super::transport_contain::TransportContain,
    }

    impl RailedTransportContain {
        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }
    }
}

pub mod rider_change_contain {
    use std::sync::{RwLock, Weak};

    use crate::common::{GameResult, ObjectID};
    use crate::object::Object;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::transport_contain_data::{
        RiderChangeContainModuleData, RiderInfo,
    };

    #[derive(Debug, Default)]
    pub struct RiderChangeContain {
        pub base: super::transport_contain::TransportContain,
    }

    impl RiderChangeContain {
        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }

        pub(crate) fn new_for_owner(
            _object_id: ObjectID,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }
    }
}

pub mod tunnel_contain {
    use std::sync::{RwLock, Weak};

    use crate::common::GameResult;
    use crate::object::Object;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::contain_data::TunnelContainModuleData;

    #[derive(Debug, Default)]
    pub struct TunnelContain {
        pub base: super::open_contain::OpenContain,
    }

    impl TunnelContain {
        pub fn new(
            _object: Weak<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> GameResult<Self> {
            Ok(Self::default())
        }
    }
}

// Re-export main types for easy access.
pub use cave_contain::{CaveContain, CaveContainModuleData};
pub use garrison_contain::{
    EvacDisposition, GarrisonContain, GarrisonContainModuleData, GarrisonPointCondition,
    GarrisonPointData, StationPointData, named_evac_disposition, record_named_evac_disposition,
};
pub use heal_contain::{HealContain, HealContainModuleData};
pub use helix_contain::{HelixContain, HelixContainModuleData};
pub use internet_hack_contain::{InternetHackContain, InternetHackContainModuleData};
pub use mob_nexus_contain::{MobNexusContain, MobNexusContainModuleData};
pub use open_contain::{
    CONTAIN_MAX_UNKNOWN, ObjectTemplate, OpenContain, OpenContainModuleData,
    leftover_do_load_sound, leftover_do_unload_sound,
};
pub use overlord_contain::{OverlordContain, OverlordContainModuleData};
pub use parachute_contain::{ParachuteContain, ParachuteContainModuleData};
pub use railed_transport_contain::{RailedTransportContain, RailedTransportContainModuleData};
pub use rider_change_contain::{RiderChangeContain, RiderChangeContainModuleData};
pub use transport_contain::{InitialPayload, TransportContain, TransportContainModuleData};
pub use tunnel_contain::{TunnelContain, TunnelContainModuleData};

/// Trait for common container functionality.
pub trait ContainerInterface {
    fn can_contain(&self, obj: &Object) -> bool;
    fn add_object(&mut self, obj_id: ObjectID) -> GameResult<()>;
    fn remove_object(&mut self, obj_id: ObjectID) -> GameResult<()>;
    fn get_usage(&self) -> (u32, u32);

    fn is_full(&self) -> bool {
        let (current, max) = self.get_usage();
        max != u32::MAX && current >= max
    }

    fn is_empty(&self) -> bool {
        self.get_usage().0 == 0
    }
}

pub struct ContainerFactory;

pub trait ContainerIniParse {
    fn parse_from_config(&mut self, config: &str) -> Result<(), INIError>;
}

pub struct ContainerManager {
    containers: HashMap<ObjectId, Box<dyn ContainerInterface>>,
}

impl ContainerManager {
    pub fn new() -> Self {
        Self {
            containers: HashMap::new(),
        }
    }

    pub fn get_container(&self, object_id: &ObjectId) -> Option<&dyn ContainerInterface> {
        self.containers.get(object_id).map(|c| c.as_ref())
    }

    pub fn update_all(&mut self) -> GameResult<()> {
        Ok(())
    }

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

#[derive(Debug, Default)]
pub struct ContainerStatistics {
    pub total_containers: u32,
    pub total_contained_objects: u32,
    pub full_containers: u32,
    pub empty_containers: u32,
}

macro_rules! impl_noop_contain {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl crate::modules::ContainModuleInterface for $ty {
                fn can_contain(&self, _object_id: ObjectID) -> bool {
                    false
                }

                fn contain_object(&mut self, _object_id: ObjectID) -> Result<(), String> {
                    Ok(())
                }

                fn release_object(&mut self, _object_id: ObjectID) -> Result<(), String> {
                    Ok(())
                }

                fn get_contained_objects(&self) -> Cow<'_, [ObjectID]> {
                    Cow::Borrowed(&[])
                }

                fn get_contained_count(&self) -> usize {
                    0
                }

                fn get_max_capacity(&self) -> usize {
                    0
                }
            }

            impl ContainerInterface for $ty {
                fn can_contain(&self, _obj: &Object) -> bool {
                    false
                }

                fn add_object(&mut self, _obj_id: ObjectID) -> GameResult<()> {
                    Ok(())
                }

                fn remove_object(&mut self, _obj_id: ObjectID) -> GameResult<()> {
                    Ok(())
                }

                fn get_usage(&self) -> (u32, u32) {
                    (0, 0)
                }
            }
        )+
    };
}

macro_rules! impl_container_ini_parse {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl ContainerIniParse for $ty {
                fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
                    <$ty>::parse_from_config(self, config)
                }
            }
        )+
    };
}

impl_noop_contain!(
    OpenContain,
    TransportContain,
    GarrisonContain,
    TunnelContain,
    OverlordContain,
    HelixContain,
    ParachuteContain,
    MobNexusContain,
    RailedTransportContain,
    RiderChangeContain,
    InternetHackContain,
    HealContain,
    CaveContain,
);

impl_container_ini_parse!(
    OpenContainModuleData,
    TransportContainModuleData,
    GarrisonContainModuleData,
    TunnelContainModuleData,
    OverlordContainModuleData,
    HelixContainModuleData,
    ParachuteContainModuleData,
    MobNexusContainModuleData,
    RailedTransportContainModuleData,
    RiderChangeContainModuleData,
    InternetHackContainModuleData,
    HealContainModuleData,
    CaveContainModuleData,
);

#[cfg(test)]
pub(crate) fn bound_to_test_world<C: crate::modules::ContainModuleInterface>(mut contain: C) -> C {
    let services = crate::system::engine_stores::active_services();
    contain.bind_owning_world(&std::sync::Arc::downgrade(&services));
    contain
}
