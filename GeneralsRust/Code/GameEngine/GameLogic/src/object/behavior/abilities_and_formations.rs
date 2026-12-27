// ============================================================================
// Special Ability / Update modules
// ============================================================================

pub mod assisted_targeting_update {
    use super::*;
    stub_update!(
        AssistedTargetingUpdate,
        AssistedTargetingUpdateFactory,
        AssistedTargetingUpdateModule
    );
}

pub mod auto_deposit_update {
    use super::*;
    pub use generals_sim::object::auto_deposit_update::{AutoDepositUpdateModuleData, UpgradePair};

    #[derive(Debug, Default, Clone, Copy)]
    pub struct AutoDepositUpdate;

    impl AutoDepositUpdate {
        pub fn new_with_module_data(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }

        pub fn award_initial_capture_bonus(&mut self, _player: Option<Arc<RwLock<Player>>>) {}
    }

    impl BehaviorModuleInterface for AutoDepositUpdate {}
    impl UpdateModuleInterface for AutoDepositUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    stub_factory!(AutoDepositUpdateFactory, AutoDepositUpdate);
    stub_module_wrapper!(AutoDepositUpdateModule, AutoDepositUpdate);
}

pub mod auto_find_healing_update {
    use super::*;
    pub use generals_sim::object::auto_find_healing_update::AutoFindHealingUpdateModuleData;

    stub_update!(
        AutoFindHealingUpdate,
        AutoFindHealingUpdateFactory,
        AutoFindHealingUpdateModule
    );
}

pub mod cleanup_hazard_update {
    use super::*;
    pub use generals_sim::object::cleanup_hazard_update::CleanupHazardUpdateModuleData;

    stub_update!(
        CleanupHazardUpdate,
        CleanupHazardUpdateFactory,
        CleanupHazardUpdateModule
    );
}

pub mod emp_update {
    use super::*;
    pub use generals_sim::object::emp_update::EMPUpdateModuleData;

    stub_update!(EMPUpdate, EMPUpdateFactory, EMPUpdateModule);
}

pub mod enemy_near_update {
    use super::*;
    pub use generals_sim::object::proximity_updates::EnemyNearUpdateModuleData;

    stub_update!(
        EnemyNearUpdate,
        EnemyNearUpdateFactory,
        EnemyNearUpdateModule
    );
}

pub mod flammable_update {
    use super::*;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct FlammableUpdate;

    impl FlammableUpdate {
        pub fn new_with_module_data(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }

        pub fn would_ignite(&self) -> Bool {
            false
        }

        pub fn is_burned(&self) -> Bool {
            false
        }

        pub fn on_damage(&mut self, _damage_amount: Real, _damage_type: u32) {}
    }

    impl BehaviorModuleInterface for FlammableUpdate {}
    impl UpdateModuleInterface for FlammableUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_damage!(FlammableUpdate);

    stub_factory!(FlammableUpdateFactory, FlammableUpdate);

    pub(crate) fn ignite_fire_spread_target(
        _owner: &Arc<RwLock<Object>>,
        _random: &mut dyn game_engine::common::common_services::LogicRandom,
        _context: &mut dyn game_engine::common::thing::update_module::UpdateScheduleContext,
    ) -> Result<(), String> {
        Ok(())
    }
}

pub mod hijacker_update {
    use super::*;
    pub use generals_sim::object::hijacker_update::HijackerUpdateModuleData;

    stub_behavior!(HijackerUpdate);
    stub_factory!(HijackerUpdateFactory, HijackerUpdate);
}

pub mod leaflet_drop_behavior {
    use super::*;
    pub use generals_sim::object::leaflet_drop_behavior::LeafletDropBehaviorModuleData;

    stub_behavior!(LeafletDropBehavior);
    impl_noop_die!(LeafletDropBehavior);
    stub_factory!(LeafletDropBehaviorFactory, LeafletDropBehavior);
}

pub mod physics_update {
    use super::*;
    pub use generals_sim::physics_definition::{PhysicsBehaviorModuleData, physics_ini_gravity};
    use glam::{Mat4, Vec3};

    pub(in crate::object) struct PhysicsResetWake;

    impl PhysicsResetWake {
        pub(in crate::object) fn apply(self) {}
    }

    #[derive(Debug, Default, Clone, Copy)]
    struct NoopPhysicsHandle;

    impl PhysicsBehaviorTrait for NoopPhysicsHandle {
        fn update(&mut self, _dt: f32) -> Result<(), BoxErr> {
            Ok(())
        }

        fn get_velocity(&self) -> Vec3 {
            Vec3::ZERO
        }

        fn set_velocity(&mut self, _velocity: &Vec3) {}

        fn is_on_ground(&self) -> bool {
            true
        }
    }

    #[derive(Debug, Default, Clone, Copy)]
    pub struct PhysicsBehaviorUpdate {
        handle: NoopPhysicsHandle,
    }

    impl PhysicsBehaviorUpdate {
        pub fn new(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self::default())
        }

        pub(crate) fn new_for_owner_id(
            _object_id: ObjectID,
            _module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self::default())
        }

        pub(in crate::object) fn bind_construction_owner(
            &mut self,
            _object: &Arc<RwLock<Object>>,
            _object_id: ObjectID,
        ) {
        }

        pub(in crate::object) fn physics_interface(&self) -> &(dyn PhysicsBehaviorTrait + 'static) {
            &self.handle
        }

        pub(in crate::object) fn physics_interface_mut(
            &mut self,
        ) -> &mut (dyn PhysicsBehaviorTrait + 'static) {
            &mut self.handle
        }

        pub(in crate::object) fn reset_dynamic_physics_borrowed(
            &mut self,
        ) -> Option<PhysicsResetWake> {
            None
        }

        pub(crate) fn ground_obstacle_contact(
            &mut self,
            _owner: &Object,
            _other: &Object,
            _frame: u32,
            _stiffness: Real,
        ) -> bool {
            false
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

    stub_factory!(PhysicsBehaviorFactory, PhysicsBehaviorUpdate);
}

pub mod pilot_find_vehicle_update {
    use super::*;
    pub use generals_sim::object::pilot_find_vehicle_update::PilotFindVehicleUpdateModuleData;

    stub_behavior!(PilotFindVehicleUpdate);
    stub_factory!(PilotFindVehicleUpdateFactory, PilotFindVehicleUpdate);
}

pub mod poisoned_behavior {
    use super::*;
    pub use generals_sim::object::poisoned_behavior::PoisonedBehaviorModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct PoisonedBehavior;

    impl PoisonedBehavior {
        pub fn new(_object: Arc<RwLock<Object>>, _module_data: ModuleDataHandle) -> Self {
            Self
        }
    }

    impl BehaviorModuleInterface for PoisonedBehavior {}
    impl UpdateModuleInterface for PoisonedBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_damage!(PoisonedBehavior);

    stub_module_wrapper!(PoisonedBehaviorModule, PoisonedBehavior);
}

pub mod special_ability_update {
    use super::*;
    pub use generals_sim::object::special_ability_update::{
        SPECIAL_ABILITY_HUGE_DISTANCE, SpecialAbilityUpdateModuleData,
    };

    #[derive(Debug, Default, Clone, Copy)]
    pub struct SpecialAbilityUpdate;

    impl SpecialAbilityUpdate {
        pub fn new(_object_ptr: Weak<RwLock<Object>>, _module_data: ModuleDataHandle) -> Self {
            Self
        }

        pub fn get_special_power_type(&self) -> Option<crate::common::types::SpecialPowerType> {
            None
        }
    }

    impl BehaviorModuleInterface for SpecialAbilityUpdate {}
    impl UpdateModuleInterface for SpecialAbilityUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_special_power_update!(SpecialAbilityUpdate);

    stub_factory!(SpecialAbilityUpdateFactory, SpecialAbilityUpdate);
    stub_module_wrapper!(SpecialAbilityUpdateModule, SpecialAbilityUpdate);

    impl SpecialAbilityUpdateModule {
        pub fn special_power_type(&self) -> Option<crate::common::types::SpecialPowerType> {
            None
        }
    }
}

// ============================================================================
// Horde / Formation modules
// ============================================================================

pub mod animation_steering_update {
    use super::*;
    stub_behavior!(AnimationSteeringUpdate);
    stub_factory!(AnimationSteeringUpdateFactory, AnimationSteeringUpdate);
}

pub mod battle_plan_update {
    use super::*;
    pub use generals_sim::object::battle_plan_update::{
        BATTLE_PLAN_UPDATE_FIELDS, BattlePlanUpdateModuleData,
    };

    #[repr(i32)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum BattlePlanStatus {
        None = 0,
        Bombardment = 1,
        HoldTheLine = 2,
        SearchAndDestroy = 3,
    }

    #[repr(i32)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum TransitionStatus {
        Idle = 0,
        Unpacking = 1,
        Active = 2,
    }

    stub_behavior!(BattlePlanUpdate);
    impl_noop_special_power_update!(BattlePlanUpdate);
    stub_factory!(BattlePlanUpdateFactory, BattlePlanUpdate);
    stub_module_wrapper!(BattlePlanUpdateModule, BattlePlanUpdate);

    impl BattlePlanUpdateModule {
        pub fn active_battle_plan(&self) -> BattlePlanStatus {
            BattlePlanStatus::None
        }

        pub fn battle_plan_command_option(&self) -> SpecialPowerCommandOptions {
            SpecialPowerCommandOptions::NONE
        }

        pub(crate) fn on_delete_with_owner(
            &mut self,
            _owner: &mut Object,
            _services: Option<&mut (dyn crate::object::ObjectDeletionServices + '_)>,
        ) {
        }
    }
}

pub mod horde_update {
    use super::*;
    pub use generals_sim::object::horde_update::{HordeActionType, HordeUpdateModuleData};

    stub_behavior!(HordeUpdate);
    stub_factory!(HordeUpdateFactory, HordeUpdate);
}

pub mod mob_member_slaved_update {
    use super::*;
    pub use generals_sim::object::mob_member_slaved_update::MobMemberSlavedUpdateModuleData;

    stub_update!(
        MobMemberSlavedUpdate,
        MobMemberSlavedUpdateFactory,
        MobMemberSlavedUpdateModule
    );
}

pub mod tensile_formation_update {
    use super::*;
    pub use generals_sim::object::tensile_formation_update::TensileFormationUpdateModuleData;

    stub_update!(
        TensileFormationUpdate,
        TensileFormationUpdateFactory,
        TensileFormationUpdateModule
    );

    stub_parsed_data_factory!(
        tensile_formation_update_data_factory,
        TensileFormationUpdateModuleData
    );
    stub_module_factory!(
        tensile_formation_update_module_factory,
        TensileFormationUpdateModule,
        TensileFormationUpdate,
        "TensileFormationUpdate"
    );
}
