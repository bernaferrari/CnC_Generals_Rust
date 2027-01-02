// ============================================================================
// Special Ability / Update modules
// ============================================================================

pub mod assisted_targeting_update {
    
}

pub mod auto_deposit_update {
    
    pub(crate) use generals_sim::object::auto_deposit_update::AutoDepositUpdateModuleData;
}

pub mod auto_find_healing_update {
    
    pub(crate) use generals_sim::object::auto_find_healing_update::AutoFindHealingUpdateModuleData;
}

pub mod cleanup_hazard_update {
    
    pub(crate) use generals_sim::object::cleanup_hazard_update::CleanupHazardUpdateModuleData;
}

pub mod emp_update {
    
    pub(crate) use generals_sim::object::emp_update::EMPUpdateModuleData;
}

pub mod enemy_near_update {
    
    pub(crate) use generals_sim::object::proximity_updates::EnemyNearUpdateModuleData;
}

pub mod flammable_update {
    
}

pub mod hijacker_update {
    
    pub(crate) use generals_sim::object::hijacker_update::HijackerUpdateModuleData;
}

pub mod leaflet_drop_behavior {
    
    pub(crate) use generals_sim::object::leaflet_drop_behavior::LeafletDropBehaviorModuleData;
}

pub mod physics_update {
    use super::*;
    pub(crate) use generals_sim::physics_definition::PhysicsBehaviorModuleData;
    use glam::Vec3;

    #[derive(Debug, Default, Clone, Copy)]
    struct NoopPhysicsHandle;

    impl PhysicsBehaviorTrait for NoopPhysicsHandle {

        fn get_velocity(&self) -> Vec3 {
            Vec3::ZERO
        }
    }

    #[derive(Debug, Default, Clone, Copy)]
    pub(crate) struct PhysicsBehaviorUpdate {
        handle: NoopPhysicsHandle,
    }

    impl PhysicsBehaviorUpdate {

        pub(in crate::object) fn physics_interface(&self) -> &(dyn PhysicsBehaviorTrait + 'static) {
            &self.handle
        }

        pub(in crate::object) fn physics_interface_mut(
            &mut self,
        ) -> &mut (dyn PhysicsBehaviorTrait + 'static) {
            &mut self.handle
        }

        #[cfg(test)]
        pub(in crate::object) fn set_freefall_for_test(&mut self) {}

        #[cfg(test)]
        pub(in crate::object) fn set_immune_freefall_for_test(&mut self) {}

        #[cfg(test)]
        pub(in crate::object) fn accumulated_force_acceleration(&self) -> Vec3 {
            Vec3::ZERO
        }
    }

    impl BehaviorModuleInterface for PhysicsBehaviorUpdate {}
    impl UpdateModuleInterface for PhysicsBehaviorUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
}

pub mod pilot_find_vehicle_update {
    
    pub(crate) use generals_sim::object::pilot_find_vehicle_update::PilotFindVehicleUpdateModuleData;
}

pub mod poisoned_behavior {
    
    pub(crate) use generals_sim::object::poisoned_behavior::PoisonedBehaviorModuleData;
}

pub mod special_ability_update {
    
    
pub(crate) use generals_sim::object::special_ability_update::SpecialAbilityUpdateModuleData;
}

// ============================================================================
// Horde / Formation modules
// ============================================================================

pub mod animation_steering_update {
    
}

pub mod battle_plan_update {
    
    
pub(crate) use generals_sim::object::battle_plan_update::BattlePlanUpdateModuleData;
}

pub mod horde_update {
    
    
pub(crate) use generals_sim::object::horde_update::HordeUpdateModuleData;
}

pub mod mob_member_slaved_update {
    
    pub(crate) use generals_sim::object::mob_member_slaved_update::MobMemberSlavedUpdateModuleData;
}

pub mod tensile_formation_update {
    
    pub(crate) use generals_sim::object::tensile_formation_update::TensileFormationUpdateModuleData;
}
