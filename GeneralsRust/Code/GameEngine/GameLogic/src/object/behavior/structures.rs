// ============================================================================
// Stealth modules
// ============================================================================

pub mod grant_stealth_behavior {
    pub(crate) use generals_sim::object::grant_stealth_behavior::GrantStealthBehaviorModuleData;
}

// ============================================================================
// Base / Building modules
// ============================================================================

pub mod base_regenerate_update {
    pub(crate) use generals_sim::object::base_regenerate_update::BaseRegenerateUpdateModuleData;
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
    pub(crate) use generals_sim::object::overcharge_behavior::OverchargeBehaviorModuleData;
}

pub mod parking_place_behavior {
    pub(crate) use generals_sim::object::parking_place_behavior::ParkingPlaceBehaviorModuleData;
}

pub mod power_plant_update {
    pub(crate) use generals_sim::object::power_plant_rods::PowerPlantUpdateModuleData;
}

pub mod queue_production_exit_behavior {
    pub(crate) use generals_sim::object::production_exit::QueueProductionExitModuleData;
}

pub mod radar_update {
    use super::*;

    pub(crate) use generals_sim::object::radar_extension::RadarUpdateModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct RadarUpdate;

    impl UpdateModuleInterface for RadarUpdate {
    }
}

pub mod spawn_point_production_exit_behavior {
    pub(crate) use generals_sim::object::spawn_point_production_exit::SpawnPointProductionExitModuleData;
}

pub mod supply_center_production_exit_behavior {
    pub(crate) use generals_sim::object::production_exit::SupplyCenterProductionExitModuleData;
}
