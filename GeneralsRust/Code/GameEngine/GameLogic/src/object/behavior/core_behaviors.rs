// ============================================================================
// Core behavior module stubs
// ============================================================================

pub mod auto_heal_behavior {
    use super::*;
    pub use generals_sim::object::auto_heal_behavior::AutoHealBehaviorModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct AutoHealBehavior;
    impl crate::modules::UpgradeModuleInterface for AutoHealBehavior {}

    impl AutoHealBehavior {
        pub fn new() -> Self {
            Self
        }

        pub fn from_module_thing(
            _thing: Arc<dyn ModuleThing>,
            _module_data: ModuleDataHandle,
        ) -> Self {
            Self
        }

        pub(crate) fn construct_inert_with_object_id(
            _object_id: ObjectID,
            _module_data: ModuleDataHandle,
        ) -> Self {
            Self
        }

        pub(crate) fn with_mounted_owner(self, _thing: &dyn ModuleThing) -> Self {
            self
        }

        pub fn undo_upgrade(&mut self) {}
        pub fn give_self_upgrade(&mut self) {}
    }

    impl BehaviorModuleInterface for AutoHealBehavior {}
    impl UpdateModuleInterface for AutoHealBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_damage!(AutoHealBehavior);

    stub_module_wrapper!(AutoHealBehaviorModule, AutoHealBehavior);

    impl AutoHealBehaviorModule {
        pub(crate) fn run_scheduled_self_heal(
            _entry: &crate::object::ModuleEntry,
            _frame: u32,
            _loading_map: Option<bool>,
        ) -> Option<UpdateSleepTime> {
            None
        }
    }
}

pub mod battle_bus_slow_death_behavior {
    use super::*;
    pub use generals_sim::object::slow_death_data::BattleBusSlowDeathBehaviorModuleData;

    stub_behavior!(BattleBusSlowDeathBehavior);
    impl_noop_slow_death!(BattleBusSlowDeathBehavior);
    impl_noop_die!(BattleBusSlowDeathBehavior);
    stub_module_wrapper!(BattleBusSlowDeathBehaviorModule, BattleBusSlowDeathBehavior);

    stub_parsed_data_factory!(
        battle_bus_slow_death_data_factory,
        BattleBusSlowDeathBehaviorModuleData
    );
    stub_module_factory!(
        battle_bus_slow_death_module_factory,
        BattleBusSlowDeathBehaviorModule,
        BattleBusSlowDeathBehavior,
        "BattleBusSlowDeathBehavior"
    );
}

pub mod bridge_behavior {
    use super::*;
    pub use generals_sim::object::bridge_behavior::{
        BridgeBehaviorModuleData, BridgeFXInfo, BridgeOCLInfo, TimeAndLocationInfo,
    };

    stub_behavior!(BridgeBehavior);
    impl_noop_damage!(BridgeBehavior);
    impl_noop_die!(BridgeBehavior);
    impl BridgeBehaviorInterface for BridgeBehavior {
        fn set_tower(&mut self, _tower_type: BridgeTowerType, _tower: Option<Arc<RwLock<Object>>>) {
        }
        fn get_tower_id(&self, _tower_type: BridgeTowerType) -> ObjectID {
            INVALID_ID
        }
        fn create_scaffolding(&mut self) {}
        fn remove_scaffolding(&mut self) {}
        fn is_scaffold_in_motion(&self) -> Bool {
            false
        }
        fn is_scaffold_present(&self) -> Bool {
            false
        }
    }

    stub_module_wrapper!(BridgeBehaviorModule, BridgeBehavior);
    impl_noop_damage!(BridgeBehaviorModule);
    impl_noop_die!(BridgeBehaviorModule);
}

pub mod bridge_scaffold_behavior {
    use super::*;
    pub use generals_sim::object::bridge_behavior::BridgeScaffoldBehaviorModuleData;

    stub_behavior!(BridgeScaffoldBehavior);
    impl BridgeScaffoldBehaviorInterface for BridgeScaffoldBehavior {
        fn set_positions(
            &mut self,
            _create_pos: &Coord3D,
            _rise_to_pos: &Coord3D,
            _build_pos: &Coord3D,
        ) {
        }
        fn set_motion(&mut self, _target_motion: ScaffoldTargetMotion) {}
        fn get_current_motion(&self) -> ScaffoldTargetMotion {
            ScaffoldTargetMotion::Still
        }
        fn reverse_motion(&mut self) {}
        fn set_lateral_speed(&mut self, _lateral_speed: Real) {}
        fn set_vertical_speed(&mut self, _vertical_speed: Real) {}
    }

    stub_module_wrapper!(BridgeScaffoldBehaviorModule, BridgeScaffoldBehavior);
}

pub mod bridge_tower_behavior {
    use super::*;
    pub use generals_sim::object::bridge_behavior::BridgeTowerBehaviorModuleData;

    stub_behavior!(BridgeTowerBehavior);
    impl_noop_damage!(BridgeTowerBehavior);
    impl_noop_die!(BridgeTowerBehavior);
    impl BridgeTowerBehaviorInterface for BridgeTowerBehavior {
        fn set_bridge(&mut self, _bridge: Option<Arc<RwLock<Object>>>) {}
        fn get_bridge_id(&self) -> ObjectID {
            INVALID_ID
        }
        fn set_tower_type(&mut self, _tower_type: BridgeTowerType) {}
    }

    stub_module_wrapper!(BridgeTowerBehaviorModule, BridgeTowerBehavior);
    impl_noop_damage!(BridgeTowerBehaviorModule);
    impl_noop_die!(BridgeTowerBehaviorModule);
}

pub mod dumb_projectile_behavior {
    use super::*;
    pub use generals_sim::combat::bezier::calc_dumb_projectile_bezier_points;
    pub use generals_sim::object::dumb_projectile_behavior::DumbProjectileBehaviorModuleData;

    stub_behavior!(DumbProjectileBehavior);
    impl crate::modules::ProjectileUpdateInterface for DumbProjectileBehavior {
        fn projectile_update(&mut self, _object_id: ObjectID, _delta_time: Real) {}
    }
    stub_module_wrapper!(DumbProjectileBehaviorModule, DumbProjectileBehavior);

    stub_parsed_data_factory!(
        dumb_projectile_behavior_module_data_factory,
        DumbProjectileBehaviorModuleData
    );
    stub_module_factory!(
        dumb_projectile_behavior_module_factory,
        DumbProjectileBehaviorModule,
        DumbProjectileBehavior,
        "DumbProjectileBehavior"
    );
}

pub mod fire_weapon_update {
    use super::*;
    pub use generals_sim::object::fire_weapon_update::FireWeaponUpdateModuleData;

    stub_update!(
        FireWeaponUpdate,
        FireWeaponUpdateFactory,
        FireWeaponUpdateModule
    );
}

pub mod fire_weapon_when_damaged_behavior_new {
    use super::*;
    pub use generals_sim::object::fire_weapon_when_damaged_behavior_new::FireWeaponWhenDamagedBehaviorModuleData;

    stub_behavior!(FireWeaponWhenDamagedBehavior);
    impl_noop_damage!(FireWeaponWhenDamagedBehavior);
    stub_factory!(
        FireWeaponWhenDamagedBehaviorFactory,
        FireWeaponWhenDamagedBehavior
    );
    stub_module_wrapper!(
        FireWeaponWhenDamagedBehaviorModule,
        FireWeaponWhenDamagedBehavior
    );
}

pub mod fire_weapon_when_dead_behavior {
    use super::*;
    pub use generals_sim::object::fire_weapon_when_dead_behavior::FireWeaponWhenDeadBehaviorModuleData;

    stub_update!(
        FireWeaponWhenDeadBehavior,
        FireWeaponWhenDeadBehaviorFactory,
        FireWeaponWhenDeadBehaviorModule
    );
}

pub mod propaganda_tower_behavior {
    use super::*;
    pub use generals_sim::object::propaganda_tower_behavior::PropagandaTowerBehaviorModuleData;

    impl crate::common::types::ModuleData for PropagandaTowerBehaviorModuleData {}

    stub_behavior!(PropagandaTowerBehavior);
    impl_noop_die!(PropagandaTowerBehavior);
    stub_module_wrapper!(PropagandaTowerBehaviorModule, PropagandaTowerBehavior);
}

pub mod slow_death_behavior {
    use super::*;
    pub type DieMuxData = crate::object::die::DieMuxData;
    pub use generals_sim::object::slow_death_data::{
        SLOW_DEATH_BEHAVIOR_FIELDS, SlowDeathBehaviorModuleData, SlowDeathPhaseType,
    };

    impl crate::common::types::ModuleData for SlowDeathBehaviorModuleData {}

    pub trait SlowDeathBehaviorInterface: Send + Sync {
        fn begin_slow_death(&mut self, damage_info: &DamageInfo) -> Result<(), BoxErr>;
        fn get_probability_modifier(&self, damage_info: &DamageInfo) -> Int;
        fn is_die_applicable(&self, damage_info: &DamageInfo) -> bool;
    }

    #[derive(Debug)]
    pub struct SlowDeathBehavior {
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
    }

    impl SlowDeathBehavior {
        pub fn new(
            _thing: Arc<RwLock<Object>>,
            module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self {
                module_name_key: NameKeyGenerator::name_to_key("SlowDeathBehavior"),
                module_data,
            })
        }

        pub(crate) fn bind_update_proxy(&mut self, _proxy: crate::modules::UpdateModulePtr) {}

        pub(crate) fn update_owned(&mut self, _now: u32, _scale: f32) -> bool {
            true
        }
    }

    impl EngineModule for SlowDeathBehavior {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }

        fn get_module_name_key(&self) -> NameKeyType {
            self.module_name_key
        }

        fn get_module_tag_name_key(&self) -> NameKeyType {
            self.module_data.read().get_module_tag_name_key()
        }

        fn get_module_data(&self) -> ModuleDataRead<'_> {
            ModuleDataRead::shared(&self.module_data)
        }
    }

    impl BehaviorModuleInterface for SlowDeathBehavior {}
    impl UpdateModuleInterface for SlowDeathBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_die!(SlowDeathBehavior);
    impl_noop_slow_death!(SlowDeathBehavior);

    impl SlowDeathBehaviorInterface for SlowDeathBehavior {
        fn begin_slow_death(&mut self, _damage_info: &DamageInfo) -> Result<(), BoxErr> {
            Ok(())
        }

        fn get_probability_modifier(&self, _damage_info: &DamageInfo) -> Int {
            0
        }

        fn is_die_applicable(&self, _damage_info: &DamageInfo) -> bool {
            false
        }
    }
}

pub mod spawn_behavior {
    use super::*;
    pub type DieMuxData = crate::object::die::DieMuxData;
    pub use generals_sim::object::spawn_behavior::{
        SpawnBehaviorModuleData, initial_burst_replacement_times, orphan_template_scan_is_skipped,
        orphan_template_scan_mask,
    };

    pub trait SpawnBehaviorInterface: Send + Sync {
        fn may_spawn_self_task_ai(&self, max_self_taskers_ratio: Real) -> bool;
        fn on_spawn_death(
            &mut self,
            dead_spawn: ObjectID,
            damage_info: &mut DamageInfo,
        ) -> Result<(), BoxErr>;
        fn get_closest_slave(&self, pos: &Coord3D) -> Option<Arc<RwLock<Object>>>;
        fn order_slaves_to_attack_target(
            &mut self,
            target: &Object,
            max_shots_to_fire: Int,
            cmd_source: CommandSourceType,
        ) -> Result<(), BoxErr>;
        fn order_slaves_to_attack_position(
            &mut self,
            pos: &Coord3D,
            max_shots_to_fire: Int,
            cmd_source: CommandSourceType,
        ) -> Result<(), BoxErr>;
        fn get_can_any_slaves_attack_specific_target(
            &self,
            attack_type: AbleToAttackType,
            target: &Object,
            cmd_source: CommandSourceType,
        ) -> CanAttackResult;
        fn get_can_any_slaves_use_weapon_against_target(
            &self,
            attack_type: AbleToAttackType,
            victim: &Object,
            pos: &Coord3D,
            cmd_source: CommandSourceType,
        ) -> CanAttackResult;
        fn can_any_slaves_attack(&self) -> bool;
        fn order_slaves_to_go_idle(&mut self, cmd_source: CommandSourceType) -> Result<(), BoxErr>;
        fn order_slaves_disabled_until(
            &mut self,
            disabled_type: DisabledType,
            frame: UnsignedInt,
        ) -> Result<(), BoxErr>;
        fn order_slaves_to_clear_disabled(
            &mut self,
            disabled_type: DisabledType,
        ) -> Result<(), BoxErr>;
        fn give_slaves_stealth_upgrade(&mut self, grant_stealth: Bool) -> Result<(), BoxErr>;
        fn are_all_slaves_stealthed(&self) -> bool;
        fn reveal_slaves(&mut self) -> Result<(), BoxErr>;
        fn do_slaves_have_freedom(&self) -> bool;
        fn slave_ids(&self) -> Vec<ObjectID> {
            Vec::new()
        }
        #[cfg(test)]
        fn push_slave_for_test(&mut self, _id: ObjectID) {}
    }

    #[derive(Debug, Default, Clone, Copy)]
    pub struct SpawnBehavior;
    impl SpawnBehavior {
        pub fn new_with_data(
            _object_id: ObjectID,
            _handle: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }
    }
    impl_noop_die!(SpawnBehavior);
    impl_noop_damage!(SpawnBehavior);

    impl SpawnBehaviorInterface for SpawnBehavior {
        fn may_spawn_self_task_ai(&self, _r: Real) -> bool {
            false
        }
        fn on_spawn_death(&mut self, _d: ObjectID, _i: &mut DamageInfo) -> Result<(), BoxErr> {
            Ok(())
        }
        fn get_closest_slave(&self, _pos: &Coord3D) -> Option<Arc<RwLock<Object>>> {
            None
        }
        fn order_slaves_to_attack_target(
            &mut self,
            _t: &Object,
            _m: Int,
            _c: CommandSourceType,
        ) -> Result<(), BoxErr> {
            Ok(())
        }
        fn order_slaves_to_attack_position(
            &mut self,
            _p: &Coord3D,
            _m: Int,
            _c: CommandSourceType,
        ) -> Result<(), BoxErr> {
            Ok(())
        }
        fn get_can_any_slaves_attack_specific_target(
            &self,
            _a: AbleToAttackType,
            _t: &Object,
            _c: CommandSourceType,
        ) -> CanAttackResult {
            CanAttackResult::NotPossible
        }
        fn get_can_any_slaves_use_weapon_against_target(
            &self,
            _a: AbleToAttackType,
            _v: &Object,
            _p: &Coord3D,
            _c: CommandSourceType,
        ) -> CanAttackResult {
            CanAttackResult::NotPossible
        }
        fn can_any_slaves_attack(&self) -> bool {
            false
        }
        fn order_slaves_to_go_idle(&mut self, _c: CommandSourceType) -> Result<(), BoxErr> {
            Ok(())
        }
        fn order_slaves_disabled_until(
            &mut self,
            _d: DisabledType,
            _f: UnsignedInt,
        ) -> Result<(), BoxErr> {
            Ok(())
        }
        fn order_slaves_to_clear_disabled(&mut self, _d: DisabledType) -> Result<(), BoxErr> {
            Ok(())
        }
        fn give_slaves_stealth_upgrade(&mut self, _g: Bool) -> Result<(), BoxErr> {
            Ok(())
        }
        fn are_all_slaves_stealthed(&self) -> bool {
            false
        }
        fn reveal_slaves(&mut self) -> Result<(), BoxErr> {
            Ok(())
        }
        fn do_slaves_have_freedom(&self) -> bool {
            false
        }
    }

    stub_module_wrapper!(SpawnBehaviorModule, SpawnBehavior);
}

pub mod supply_warehouse_crippling_behavior {
    use super::*;
    pub use generals_sim::object::supply_warehouse_crippling_behavior::SupplyWarehouseCripplingBehaviorModuleData;

    stub_behavior!(SupplyWarehouseCripplingBehavior);
    impl_noop_damage!(SupplyWarehouseCripplingBehavior);
}

pub mod tech_building_behavior {
    use super::*;
    pub use generals_sim::object::tech_building_behavior::TechBuildingBehaviorModuleData;

    impl crate::common::types::ModuleData for TechBuildingBehaviorModuleData {}

    #[derive(Debug, Default, Clone, Copy)]
    pub struct TechBuildingBehavior;

    impl TechBuildingBehavior {
        pub fn new_with_module_data(
            _thing: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }

        pub fn on_capture(
            &mut self,
            _old_owner: Option<&Player>,
            _new_owner: Option<&Player>,
        ) -> Result<(), BoxErr> {
            Ok(())
        }
    }

    impl BehaviorModuleInterface for TechBuildingBehavior {}
    impl UpdateModuleInterface for TechBuildingBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_die!(TechBuildingBehavior);

    stub_module_wrapper!(TechBuildingBehaviorModule, TechBuildingBehavior);
}
