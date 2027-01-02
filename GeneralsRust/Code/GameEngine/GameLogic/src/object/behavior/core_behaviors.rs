// ============================================================================
// Core behavior module stubs
// ============================================================================

pub mod auto_heal_behavior {
    use super::*;
    pub(crate) use generals_sim::object::auto_heal_behavior::AutoHealBehaviorModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub(crate) struct AutoHealBehavior;
    impl crate::modules::UpgradeModuleInterface for AutoHealBehavior {}

    impl AutoHealBehavior {

        pub(crate) fn undo_upgrade(&mut self) {}
    }

    impl BehaviorModuleInterface for AutoHealBehavior {}
    impl UpdateModuleInterface for AutoHealBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
}

pub mod battle_bus_slow_death_behavior {
    
    pub(crate) use generals_sim::object::slow_death_data::BattleBusSlowDeathBehaviorModuleData;
}

pub mod bridge_behavior {
    
    pub(crate) use generals_sim::object::bridge_behavior::BridgeBehaviorModuleData;
}

pub mod bridge_scaffold_behavior {
    
    pub(crate) use generals_sim::object::bridge_behavior::BridgeScaffoldBehaviorModuleData;
}

pub mod bridge_tower_behavior {
    
    pub(crate) use generals_sim::object::bridge_behavior::BridgeTowerBehaviorModuleData;
}

pub mod dumb_projectile_behavior {
    
    
    pub(crate) use generals_sim::object::dumb_projectile_behavior::DumbProjectileBehaviorModuleData;
}

pub mod fire_weapon_update {
    
    pub(crate) use generals_sim::object::fire_weapon_update::FireWeaponUpdateModuleData;
}

pub mod fire_weapon_when_damaged_behavior_new {
    
    pub(crate) use generals_sim::object::fire_weapon_when_damaged_behavior_new::FireWeaponWhenDamagedBehaviorModuleData;
}

pub mod fire_weapon_when_dead_behavior {
    
    pub(crate) use generals_sim::object::fire_weapon_when_dead_behavior::FireWeaponWhenDeadBehaviorModuleData;
}

pub mod propaganda_tower_behavior {
    
    pub(crate) use generals_sim::object::propaganda_tower_behavior::PropagandaTowerBehaviorModuleData;
}

pub mod slow_death_behavior {
    
    
pub(crate) use generals_sim::object::slow_death_data::SlowDeathBehaviorModuleData;
}

pub mod spawn_behavior {
    
    pub(crate) use generals_sim::object::spawn_behavior::SpawnBehaviorModuleData;
}

pub mod supply_warehouse_crippling_behavior {
    
    pub(crate) use generals_sim::object::supply_warehouse_crippling_behavior::SupplyWarehouseCripplingBehaviorModuleData;
}

pub mod tech_building_behavior {
    
    pub(crate) use generals_sim::object::tech_building_behavior::TechBuildingBehaviorModuleData;
}
