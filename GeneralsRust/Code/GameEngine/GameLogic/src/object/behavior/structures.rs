// ============================================================================
// Stealth modules
// ============================================================================

pub mod grant_stealth_behavior {
    use super::*;
    pub use generals_sim::object::grant_stealth_behavior::GrantStealthBehaviorModuleData;

    stub_update!(
        GrantStealthBehavior,
        GrantStealthBehaviorFactory,
        GrantStealthBehaviorModule
    );
}

pub mod stealth_detector_update {
    use super::*;
    pub use generals_sim::stealth_detector::StealthDetectorUpdateModuleData;

    stub_update!(
        StealthDetectorUpdate,
        StealthDetectorUpdateFactory,
        StealthDetectorUpdateModule
    );
}

// ============================================================================
// Base / Building modules
// ============================================================================

pub mod base_regenerate_update {
    use super::*;
    pub use generals_sim::object::base_regenerate_update::BaseRegenerateUpdateModuleData;

    stub_behavior!(BaseRegenerateUpdate);
    impl_noop_damage!(BaseRegenerateUpdate);
    stub_factory!(BaseRegenerateUpdateFactory, BaseRegenerateUpdate);
    stub_module_wrapper!(BaseRegenerateUpdateModule, BaseRegenerateUpdate);
}

pub mod base_renerate_update {
    pub use super::base_regenerate_update::*;
}

pub mod bunker_buster_behavior {
    use super::*;
    pub use generals_sim::object::bunker_buster_behavior::BunkerBusterBehaviorModuleData;

    pub const BUNKER_BUSTER_HARM_AND_FORCE_EXIT_AMOUNT: f32 = 100.0;
    pub const BUNKER_BUSTER_DETONATION_FX_NAME: &str = "FX_BunkerBusterExplosion";

    impl crate::common::types::ModuleData for BunkerBusterBehaviorModuleData {}

    stub_update!(
        BunkerBusterBehavior,
        BunkerBusterBehaviorFactory,
        BunkerBusterBehaviorModule
    );
}

pub mod default_production_exit_behavior {
    use super::*;
    pub use generals_sim::object::production_exit::DefaultProductionExitModuleData;

    stub_behavior!(DefaultProductionExitBehavior);
    stub_module_wrapper!(
        DefaultProductionExitBehaviorModule,
        DefaultProductionExitBehavior
    );
}

pub mod overcharge_behavior {
    use super::*;
    pub use generals_sim::object::overcharge_behavior::OverchargeBehaviorModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct OverchargeBehavior;

    impl OverchargeBehavior {
        pub fn new(_object_id: ObjectID, _module_data: ModuleDataHandle) -> Self {
            Self
        }

        pub fn from_module_thing(
            _thing: Arc<dyn ModuleThing>,
            _module_data: ModuleDataHandle,
        ) -> Self {
            Self
        }

        pub fn is_overcharge_active(&self) -> Bool {
            false
        }

        pub fn on_capture(
            &mut self,
            _old_owner: Option<&Arc<RwLock<Player>>>,
            _new_owner: Option<&Arc<RwLock<Player>>>,
        ) {
        }
    }

    impl BehaviorModuleInterface for OverchargeBehavior {}
    impl UpdateModuleInterface for OverchargeBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_damage!(OverchargeBehavior);
    impl OverchargeBehaviorInterface for OverchargeBehavior {
        fn toggle(&mut self) -> Result<(), BoxErr> {
            Ok(())
        }
        fn enable(&mut self, _enable: bool) -> Result<(), BoxErr> {
            Ok(())
        }
        fn is_overcharge_active(&self) -> bool {
            false
        }
    }

    stub_module_wrapper!(OverchargeBehaviorModule, OverchargeBehavior);
}

pub mod parking_place_behavior {
    use super::*;
    pub use generals_sim::object::parking_place_behavior::ParkingPlaceBehaviorModuleData;

    stub_behavior!(ParkingPlaceBehavior);
    impl ParkingPlaceOwnerControlInterface for ParkingPlaceBehavior {
        fn defect_all_parked_units(
            &mut self,
            _new_team: Arc<RwLock<Team>>,
            _detection_time: UnsignedInt,
        ) {
        }
    }
    stub_factory!(ParkingPlaceBehaviorFactory, ParkingPlaceBehavior);
    stub_module_wrapper!(ParkingPlaceBehaviorModule, ParkingPlaceBehavior);
}

pub mod power_plant_update {
    use super::*;
    pub use generals_sim::object::power_plant_rods::PowerPlantUpdateModuleData;

    stub_behavior!(PowerPlantUpdate);
    stub_factory!(PowerPlantUpdateFactory, PowerPlantUpdate);
}

pub mod production_update {
    use super::*;
    pub use generals_sim::object::production_update::ProductionUpdateModuleData;

    #[derive(Debug, Clone)]
    pub struct ProductionQueueEntry {
        pub template_name: String,
        pub build_time: UnsignedInt,
        pub cost: Int,
    }

    #[derive(Debug, Default, Clone, Copy)]
    pub struct ProductionUpdate;

    impl ProductionUpdate {
        pub fn new(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }
    }

    impl BehaviorModuleInterface for ProductionUpdate {}
    impl UpdateModuleInterface for ProductionUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    stub_factory!(ProductionUpdateFactory, ProductionUpdate);
}

pub mod production_update_behavior {
    pub use generals_sim::object::production_update_behavior::{
        ProductionUpdateModuleData, QuantityModifier,
    };

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ProductionType {
        Invalid = 0,
        Unit = 1,
        Upgrade = 2,
    }

    pub type ProductionID = u32;
    pub const PRODUCTIONID_INVALID: ProductionID = 0;

    #[derive(Debug, Clone)]
    pub struct ProductionEntry;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum CanMakeType {
        Ok,
        QueueFull,
        ParkingPlacesFull,
        Other,
    }
}

pub mod queue_production_exit_behavior {
    use super::*;
    pub use generals_sim::object::production_exit::QueueProductionExitModuleData;

    pub type ExitDoorType = i32;
    pub const DOOR_1: ExitDoorType = 0;
    pub const DOOR_NONE_AVAILABLE: ExitDoorType = -1;

    stub_behavior!(QueueProductionExitBehavior);
    impl game_engine::common::thing::module::ProductionRallyPointBehavior
        for QueueProductionExitBehavior
    {
        fn set_production_rally_point(&mut self, _pos: &Coord3D) {}
    }
    impl ProductionRallyBehavior for QueueProductionExitBehavior {}
    impl_noop_exit!(QueueProductionExitBehavior);
    stub_module_wrapper!(
        QueueProductionExitBehaviorModule,
        QueueProductionExitBehavior
    );
}

pub mod radar_update {
    use super::*;
    use game_engine::common::thing::module::RadarUpdateConfig;
    pub use generals_sim::object::radar_extension::RadarUpdateModuleData;

    impl crate::common::types::ModuleData for RadarUpdateModuleData {
        fn get_radar_update_config(&self) -> Option<RadarUpdateConfig> {
            Some(self.to_config())
        }
    }

    #[derive(Debug, Default, Clone, Copy)]
    pub struct RadarUpdate;

    impl RadarUpdate {
        pub fn new(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }

        pub(crate) fn extended_at(&mut self, _frame: UnsignedInt) {}

        pub(crate) fn complete_at(&mut self, _frame: UnsignedInt) -> bool {
            false
        }

        pub fn is_radar_active(&self) -> Bool {
            false
        }
    }

    impl BehaviorModuleInterface for RadarUpdate {}
    impl UpdateModuleInterface for RadarUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    stub_factory!(RadarUpdateFactory, RadarUpdate);
    stub_module_wrapper!(RadarUpdateModule, RadarUpdate);

    impl RadarUpdateModule {
        pub fn new_with_module_data(
            module_name: &AsciiString,
            module_data: ModuleDataHandle,
        ) -> Self {
            Self::new(RadarUpdate, module_name, module_data)
        }
    }
}

pub mod spawn_point_production_exit_behavior {
    use super::*;
    pub use generals_sim::object::spawn_point_production_exit::SpawnPointProductionExitModuleData;

    stub_behavior!(SpawnPointProductionExitBehavior);
    impl_noop_exit!(SpawnPointProductionExitBehavior);
    stub_module_wrapper!(
        SpawnPointProductionExitBehaviorModule,
        SpawnPointProductionExitBehavior
    );
}

pub mod supply_center_production_exit_behavior {
    use super::*;
    pub use generals_sim::object::production_exit::SupplyCenterProductionExitModuleData;

    stub_behavior!(SupplyCenterProductionExitBehavior);
    stub_module_wrapper!(
        SupplyCenterProductionExitBehaviorModule,
        SupplyCenterProductionExitBehavior
    );
}
