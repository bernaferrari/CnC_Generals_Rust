// ============================================================================
// Stealth modules
// ============================================================================

pub mod grant_stealth_behavior {
    
    pub(crate) use generals_sim::object::grant_stealth_behavior::GrantStealthBehaviorModuleData;
}

pub mod stealth_detector_update {
    
    
}

// ============================================================================
// Base / Building modules
// ============================================================================

pub mod base_regenerate_update {
    
    pub(crate) use generals_sim::object::base_regenerate_update::BaseRegenerateUpdateModuleData;
}

pub mod base_renerate_update {
    
}

pub mod bunker_buster_behavior {
    
    pub(crate) use generals_sim::object::bunker_buster_behavior::BunkerBusterBehaviorModuleData;

    pub const BUNKER_BUSTER_HARM_AND_FORCE_EXIT_AMOUNT: f32 = 100.0;
    pub const BUNKER_BUSTER_DETONATION_FX_NAME: &str = "FX_BunkerBusterExplosion";
}

pub mod default_production_exit_behavior {
    
    pub(crate) use generals_sim::object::production_exit::DefaultProductionExitModuleData;
}

pub mod overcharge_behavior {
    use super::*;
    pub(crate) use generals_sim::object::overcharge_behavior::OverchargeBehaviorModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub(crate) struct OverchargeBehavior;

    impl OverchargeBehavior {

        pub(crate) fn is_overcharge_active(&self) -> Bool {
            false
        }
    }

    impl BehaviorModuleInterface for OverchargeBehavior {}
    impl UpdateModuleInterface for OverchargeBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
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
}

pub mod parking_place_behavior {
    
    pub(crate) use generals_sim::object::parking_place_behavior::ParkingPlaceBehaviorModuleData;
}

pub mod power_plant_update {
    
    pub(crate) use generals_sim::object::power_plant_rods::PowerPlantUpdateModuleData;
}

pub mod production_update {
    
    
}

pub mod production_update_behavior {
    
}

pub mod queue_production_exit_behavior {
    
    pub(crate) use generals_sim::object::production_exit::QueueProductionExitModuleData;
}

pub mod radar_update {
    use super::*;
    
    pub(crate) use generals_sim::object::radar_extension::RadarUpdateModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct RadarUpdate;

    impl RadarUpdate {
    }

    impl BehaviorModuleInterface for RadarUpdate {}
    impl UpdateModuleInterface for RadarUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
}

pub mod spawn_point_production_exit_behavior {
    
    pub(crate) use generals_sim::object::spawn_point_production_exit::SpawnPointProductionExitModuleData;
}

pub mod supply_center_production_exit_behavior {
    
    pub(crate) use generals_sim::object::production_exit::SupplyCenterProductionExitModuleData;
}
