//! Stubbed Object Behavior Modules (Wave 23 zero-conflict gut).
//!
//! Runtime bodies and test/fixture files were removed while preserving:
//! - `behavior_module.rs` intact (core `BehaviorModule` / `BehaviorModuleData` and interfaces)
//! - Every `generals_sim::...` `*ModuleData` re-export and `ModuleData` trait impl
//! - Every `*_data_factory` / `*_module_factory` INI parser + stub constructor
//! - Every externally referenced runtime struct, `*Module` wrapper, trait, const, enum, and method signature

#![allow(dead_code, unused_imports, unused_variables)]

use std::any::Any;
use std::sync::{Arc, RwLock, Weak};

use game_engine::common::audio::AudioEventRts;
use game_engine::common::ini::INI;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module as EngineModule, ModuleData as EngineModuleData, ModuleDataHandle, ModuleDataRead,
    NameKeyType, OverchargeBehaviorInterface, Thing as ModuleThing,
};

use generals_sim::weapon::CanAttackResult;
use crate::common::{
    AbleToAttackType, AsciiString, Bool, CommandSourceType, Coord3D, DisabledType,
    INVALID_ID, Int, ObjectID, ObjectTemplate, Player, Real, Team, UnsignedInt,
};
use crate::damage::{BodyDamageType, DamageInfo};
use crate::modules::{
    BehaviorModuleInterface, CountermeasuresBehaviorInterface, DamageModuleInterface,
    DieModuleInterface, ExitInterface as ModuleExitInterface,
    PhysicsBehavior as PhysicsBehaviorTrait, ProductionRallyBehavior,
    SlowDeathBehaviorInterface as ModuleSlowDeathBehaviorInterface,
    SpecialPowerCommandOption, SpecialPowerCommandOptions, SpecialPowerUpdateInterface,
    UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::Object;
use crate::object::behavior::behavior_module::{
    BridgeBehaviorInterface, BridgeScaffoldBehaviorInterface, BridgeTowerBehaviorInterface,
    BridgeTowerType, LandMineInterface, PPInfo, ParkingPlaceBehaviorInterface,
    ParkingPlaceOwnerControlInterface, RebuildHoleBehaviorInterface, RunwayReservationType,
    ScaffoldTargetMotion,
};

type BoxErr = Box<dyn std::error::Error + Send + Sync>;

pub mod behavior_module;

macro_rules! stub_behavior {
    ($name:ident) => {
        #[derive(Debug, Default, Clone, Copy)]
        pub struct $name;

        impl $name {
            pub fn new(
                _object: Arc<RwLock<Object>>,
                _module_data: ModuleDataHandle,
            ) -> Result<Self, BoxErr> {
                Ok(Self)
            }

            pub fn new_with_data(
                _object: Arc<RwLock<Object>>,
                _module_data: ModuleDataHandle,
            ) -> Result<Self, BoxErr> {
                Ok(Self)
            }

            pub fn new_with_module_data(
                _object: Arc<RwLock<Object>>,
                _module_data: ModuleDataHandle,
            ) -> Result<Self, BoxErr> {
                Ok(Self)
            }

            pub fn from_module_thing(
                _thing: Arc<dyn ModuleThing>,
                _module_data: ModuleDataHandle,
            ) -> Result<Self, BoxErr> {
                Ok(Self)
            }
        }

        impl BehaviorModuleInterface for $name {}

        impl UpdateModuleInterface for $name {
            fn update_simple(&mut self) -> UpdateSleepTime {
                UpdateSleepTime::Forever
            }
        }
    };
}

macro_rules! stub_factory {
    ($factory:ident, $beh:ident) => {
        #[derive(Debug, Default, Clone, Copy)]
        pub struct $factory;

        impl $factory {
            pub fn create_behavior(
                _thing: Arc<RwLock<Object>>,
                _module_data: ModuleDataHandle,
            ) -> Result<Box<dyn BehaviorModuleInterface>, BoxErr> {
                Ok(Box::new($beh::default()))
            }
        }
    };
}

macro_rules! stub_module_wrapper {
    ($mod_ty:ident, $beh_ty:ident) => {
        #[derive(Debug)]
        pub struct $mod_ty {
            behavior: $beh_ty,
            module_name_key: NameKeyType,
            module_data: ModuleDataHandle,
        }

        impl $mod_ty {
            pub fn new(
                behavior: $beh_ty,
                module_name: &AsciiString,
                module_data: ModuleDataHandle,
            ) -> Self {
                Self {
                    behavior,
                    module_name_key: NameKeyGenerator::name_to_key(module_name.as_str()),
                    module_data,
                }
            }

            pub fn behavior(&self) -> &$beh_ty {
                &self.behavior
            }

            pub fn behavior_mut(&mut self) -> &mut $beh_ty {
                &mut self.behavior
            }
        }

        impl EngineModule for $mod_ty {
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
    };
}

macro_rules! stub_parsed_data_factory {
    ($fn_name:ident, $data_ty:ty) => {
        pub fn $fn_name(ini: Option<&mut INI>) -> Box<dyn EngineModuleData> {
            let mut data = <$data_ty>::default();
            if let Some(ini) = ini {
                let _ = data.parse_from_ini(ini);
            }
            Box::new(data)
        }
    };
}

macro_rules! stub_module_factory {
    ($fn_name:ident, $mod_ty:ty, $beh_ty:ty, $name:literal) => {
        pub fn $fn_name(
            _thing: Arc<dyn ModuleThing>,
            module_data: ModuleDataHandle,
        ) -> Box<dyn EngineModule> {
            Box::new(<$mod_ty>::new(
                <$beh_ty>::default(),
                &AsciiString::from($name),
                module_data,
            ))
        }
    };
}

macro_rules! impl_noop_special_power_update {
    ($beh_ty:ty) => {
        impl SpecialPowerUpdateInterface for $beh_ty {
            fn initiate_intent_to_do_special_power(
                &mut self,
                _special_power_template: &crate::object::SpecialPowerTemplate,
                _target_obj: Option<ObjectID>,
                _target_pos: Option<&Coord3D>,
                _waypoint: Option<&crate::object::special_power_module::Waypoint>,
                _command_options: SpecialPowerCommandOptions,
            ) -> bool {
                false
            }

            fn is_special_ability(&self) -> bool {
                false
            }

            fn is_special_power(&self) -> bool {
                false
            }

            fn is_active(&self) -> bool {
                false
            }

            fn get_command_option(&self) -> SpecialPowerCommandOption {
                SpecialPowerCommandOptions::NONE
            }

            fn does_special_power_have_overridable_destination_active(&self) -> bool {
                false
            }

            fn does_special_power_have_overridable_destination(&self) -> bool {
                false
            }

            fn set_special_power_overridable_destination(&mut self, _location: &Coord3D) {}

            fn is_power_currently_in_use(
                &self,
                _command: Option<&crate::command_button::CommandButton>,
            ) -> bool {
                false
            }
        }
    };
}

macro_rules! impl_noop_slow_death {
    ($beh_ty:ty) => {
        impl ModuleSlowDeathBehaviorInterface for $beh_ty {
            fn is_slow_death_active(&self) -> bool {
                false
            }

            fn begin_slow_death(&mut self, _damage_info: &DamageInfo) -> Result<(), BoxErr> {
                Ok(())
            }

            fn get_probability_modifier(&self, _damage_info: &DamageInfo) -> Int {
                0
            }

            fn is_die_applicable(&self, _damage_info: &DamageInfo) -> bool {
                false
            }

            fn get_slow_death_phase(&self) -> u32 {
                0
            }
        }
    };
}

macro_rules! impl_noop_die {
    ($ty:ty) => {
        impl DieModuleInterface for $ty {
            fn on_die(&mut self, _damage: &DamageInfo) -> Result<(), BoxErr> {
                Ok(())
            }
        }
    };
}

macro_rules! impl_noop_damage {
    ($ty:ty) => {
        impl DamageModuleInterface for $ty {
            fn receive_damage(&mut self, _object_id: ObjectID, _damage: &DamageInfo) -> Real {
                0.0
            }
        }
    };
}

macro_rules! impl_noop_exit {
    ($ty:ty) => {
        impl ModuleExitInterface for $ty {
            fn can_exit(&self, _object_id: ObjectID) -> bool {
                false
            }

            fn exit(&mut self, _object_id: ObjectID) -> bool {
                false
            }
        }
    };
}

// ============================================================================
// Re-export shims pointing to `object::update::*`
// ============================================================================

pub mod bone_fx_update {
    pub use crate::object::update::bone_fx_update::*;
}
pub mod command_button_hunt_update {
    pub use crate::object::update::command_button_hunt_update::*;
}
pub mod fire_spread_update {
    pub use crate::object::update::fire_spread_update::*;
}
pub mod helicopter_slow_death_update {
    pub use crate::object::update::helicopter_slow_death_update::*;
}
pub mod neutron_missile_update {
    pub use crate::object::update::neutron_missile_update::*;
}
pub mod slaved_update {
    pub use crate::object::update::slaved_update::*;
}
pub mod spy_vision_update {
    pub use crate::object::update::spy_vision_update::*;
}
pub mod special_power_update_module {
    pub use crate::object::update::special_power_update::{
        SpecialPowerCommandOption, SpecialPowerUpdateModule, SpecialPowerUpdateModuleData,
        SpecialPowerUpdateModuleFactory,
    };
}
pub mod update_module {
    pub use crate::modules::{
        BehaviorModule, BehaviorModuleInterface, UPDATE_SLEEP_FOREVER, UPDATE_SLEEP_NONE,
        UpdateModuleInterface, UpdateSleepTime,
    };
}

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

        pub fn new_from_object_handle(
            _object: Arc<RwLock<Object>>,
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

        pub(crate) fn validate_owned_damage_callback(&self) -> Result<(), String> {
            Ok(())
        }

        pub(crate) fn admit_owned_birth(
            &mut self,
            _frame: u32,
            _random: &mut dyn game_engine::common::common_services::LogicRandom,
        ) -> Result<u32, String> {
            Ok(0x3fff_ffff)
        }

        pub(crate) fn is_owned_birth_admitted(&self) -> bool {
            false
        }

        pub(crate) fn damage_wake_at(&self, _frame: u32) -> Option<UpdateSleepTime> {
            None
        }

        pub(crate) fn on_damage_at_owned(&mut self, _frame: u32) -> Option<u32> {
            None
        }

        pub(crate) fn validate_delete_owned(&self) -> Result<(), String> {
            Ok(())
        }

        pub(crate) fn stop_healing_owned(&mut self) {}

        pub(crate) fn delete_owned(&mut self) -> Result<(), String> {
            Ok(())
        }

        pub fn undo_upgrade(&mut self) {}
        pub fn stop_healing(&mut self) {}
        pub fn give_self_upgrade(&mut self) {}
        pub fn is_upgrade_active(&self) -> Bool {
            false
        }
        pub fn last_wake_sleep(&self) -> Option<UpdateSleepTime> {
            None
        }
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
        fn set_tower(&mut self, _tower_type: BridgeTowerType, _tower: Option<Arc<RwLock<Object>>>) {}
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
        fn set_positions(&mut self, _create_pos: &Coord3D, _rise_to_pos: &Coord3D, _build_pos: &Coord3D) {}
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
    impl DumbProjectileBehavior {
        pub fn projectile_launch_at_object_or_position(
            &mut self,
            _victim: Option<ObjectID>,
            _victim_pos: &Coord3D,
            _launcher: ObjectID,
            _weapon_slot: crate::weapon::WeaponSlotType,
            _specific_barrel_to_use: i32,
            _detonation_weapon: Option<Arc<crate::weapon::WeaponTemplate>>,
        ) {
        }
    }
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

    stub_behavior!(FireWeaponUpdate);
    stub_factory!(FireWeaponUpdateFactory, FireWeaponUpdate);
    stub_module_wrapper!(FireWeaponUpdateModule, FireWeaponUpdate);
}

pub mod fire_weapon_when_damaged_behavior_new {
    use super::*;
    pub use generals_sim::object::fire_weapon_when_damaged_behavior_new::FireWeaponWhenDamagedBehaviorModuleData;

    stub_behavior!(FireWeaponWhenDamagedBehavior);
    impl_noop_damage!(FireWeaponWhenDamagedBehavior);
    stub_factory!(FireWeaponWhenDamagedBehaviorFactory, FireWeaponWhenDamagedBehavior);
    stub_module_wrapper!(FireWeaponWhenDamagedBehaviorModule, FireWeaponWhenDamagedBehavior);
}

pub mod fire_weapon_when_dead_behavior {
    use super::*;
    pub use generals_sim::object::fire_weapon_when_dead_behavior::FireWeaponWhenDeadBehaviorModuleData;

    stub_behavior!(FireWeaponWhenDeadBehavior);
    stub_factory!(FireWeaponWhenDeadBehaviorFactory, FireWeaponWhenDeadBehavior);
    stub_module_wrapper!(FireWeaponWhenDeadBehaviorModule, FireWeaponWhenDeadBehavior);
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

    pub(crate) enum OwnedSlowBegin {
        AlreadyActive,
        Destroy,
        Wake(UpdateSleepTime),
    }

    #[derive(Debug)]
    pub struct SlowDeathBehavior {
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
    }

    impl SlowDeathBehavior {
        pub fn new(_thing: Arc<RwLock<Object>>, module_data: ModuleDataHandle) -> Result<Self, BoxErr> {
            Ok(Self {
                module_name_key: NameKeyGenerator::name_to_key("SlowDeathBehavior"),
                module_data,
            })
        }

        pub(crate) fn new_with_object_id(
            _object_id: ObjectID,
            module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self {
                module_name_key: NameKeyGenerator::name_to_key("SlowDeathBehavior"),
                module_data,
            })
        }

        pub(crate) fn bind_update_proxy(&mut self, _proxy: crate::modules::UpdateModulePtr) {}

        pub(crate) fn validate_owned_die(&self, _owner: &Object, _scale: f32) -> Result<(), String> {
            Ok(())
        }

        pub(crate) fn is_applicable_owned(&self, _owner: &Object, _damage: &DamageInfo) -> bool {
            false
        }

        pub(crate) fn probability_owned(&self, _damage: &DamageInfo, _max_health: f32) -> Int {
            1
        }

        pub(crate) fn begin_owned(
            &mut self,
            _now: u32,
            _scale: f32,
            _random: &mut dyn game_engine::common::common_services::LogicRandom,
        ) -> OwnedSlowBegin {
            OwnedSlowBegin::Destroy
        }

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
        fn on_spawn_death(&mut self, dead_spawn: ObjectID, damage_info: &mut DamageInfo) -> Result<(), BoxErr>;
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
        fn order_slaves_disabled_until(&mut self, disabled_type: DisabledType, frame: UnsignedInt) -> Result<(), BoxErr>;
        fn order_slaves_to_clear_disabled(&mut self, disabled_type: DisabledType) -> Result<(), BoxErr>;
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
        fn order_slaves_to_attack_target(&mut self, _t: &Object, _m: Int, _c: CommandSourceType) -> Result<(), BoxErr> {
            Ok(())
        }
        fn order_slaves_to_attack_position(&mut self, _p: &Coord3D, _m: Int, _c: CommandSourceType) -> Result<(), BoxErr> {
            Ok(())
        }
        fn get_can_any_slaves_attack_specific_target(&self, _a: AbleToAttackType, _t: &Object, _c: CommandSourceType) -> CanAttackResult {
            CanAttackResult::NotPossible
        }
        fn get_can_any_slaves_use_weapon_against_target(&self, _a: AbleToAttackType, _v: &Object, _p: &Coord3D, _c: CommandSourceType) -> CanAttackResult {
            CanAttackResult::NotPossible
        }
        fn can_any_slaves_attack(&self) -> bool {
            false
        }
        fn order_slaves_to_go_idle(&mut self, _c: CommandSourceType) -> Result<(), BoxErr> {
            Ok(())
        }
        fn order_slaves_disabled_until(&mut self, _d: DisabledType, _f: UnsignedInt) -> Result<(), BoxErr> {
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

// ============================================================================
// Stealth modules
// ============================================================================

pub mod grant_stealth_behavior {
    use super::*;
    pub use generals_sim::object::grant_stealth_behavior::GrantStealthBehaviorModuleData;

    stub_behavior!(GrantStealthBehavior);
    stub_factory!(GrantStealthBehaviorFactory, GrantStealthBehavior);
    stub_module_wrapper!(GrantStealthBehaviorModule, GrantStealthBehavior);
}

pub mod stealth_detector_update {
    use super::*;
    pub use generals_sim::stealth_detector::StealthDetectorUpdateModuleData;

    stub_behavior!(StealthDetectorUpdate);
    stub_factory!(StealthDetectorUpdateFactory, StealthDetectorUpdate);
    stub_module_wrapper!(StealthDetectorUpdateModule, StealthDetectorUpdate);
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

    stub_behavior!(BunkerBusterBehavior);
    stub_factory!(BunkerBusterBehaviorFactory, BunkerBusterBehavior);
    stub_module_wrapper!(BunkerBusterBehaviorModule, BunkerBusterBehavior);
}

pub mod default_production_exit_behavior {
    use super::*;
    pub use generals_sim::object::production_exit::DefaultProductionExitModuleData;

    stub_behavior!(DefaultProductionExitBehavior);
    stub_module_wrapper!(DefaultProductionExitBehaviorModule, DefaultProductionExitBehavior);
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

        pub fn queue_production(&mut self, _entry: ProductionQueueEntry) -> Bool {
            true
        }

        pub fn cancel_production_entry(&mut self, _index: usize) -> Bool {
            false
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

    #[derive(Debug, Default, Clone, Copy)]
    pub struct ProductionUpdateBehavior;
}

pub mod queue_production_exit_behavior {
    use super::*;
    pub use generals_sim::object::production_exit::QueueProductionExitModuleData;

    pub type ExitDoorType = i32;
    pub const DOOR_1: ExitDoorType = 0;
    pub const DOOR_NONE_AVAILABLE: ExitDoorType = -1;

    #[derive(Debug, Clone)]
    pub struct ExitResult {
        pub exit_position: Coord3D,
        pub exit_orientation: f32,
        pub rally_point: Coord3D,
        pub creation_in_air: bool,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum UpdateResult {
        Continue,
    }

    stub_behavior!(QueueProductionExitBehavior);
    impl game_engine::common::thing::module::ProductionRallyPointBehavior
        for QueueProductionExitBehavior
    {
        fn set_production_rally_point(&mut self, _pos: &Coord3D) {}
    }
    impl ProductionRallyBehavior for QueueProductionExitBehavior {}
    impl_noop_exit!(QueueProductionExitBehavior);
    stub_module_wrapper!(QueueProductionExitBehaviorModule, QueueProductionExitBehavior);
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

        pub fn from_config(_config: RadarUpdateConfig) -> Self {
            Self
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

// ============================================================================
// Combat / Weapon behaviors
// ============================================================================

pub mod countermeasures_behavior {
    use super::*;
    pub use generals_sim::object::countermeasures_behavior::CountermeasuresBehaviorModuleData;

    pub type ObjectId = ObjectID;
    pub const INVALID_OBJECT_ID: ObjectId = INVALID_ID;

    stub_behavior!(CountermeasuresBehavior);
    impl CountermeasuresBehaviorInterface for CountermeasuresBehavior {}
    stub_factory!(CountermeasuresBehaviorFactory, CountermeasuresBehavior);
    stub_module_wrapper!(CountermeasuresBehaviorModule, CountermeasuresBehavior);
}

pub mod flight_deck_behavior {
    use super::*;
    pub use generals_sim::object::flight_deck_behavior::{
        FlightDeckBehaviorModuleData, MAX_RUNWAYS, RunwayDefinition,
    };

    pub const INVALID_OBJECT_ID: ObjectID = INVALID_ID;

    stub_behavior!(FlightDeckBehavior);
    impl FlightDeckBehavior {
        pub fn ai_do_command(
            &mut self,
            _cmd: crate::ai::AiCommandType,
            _pos: Option<Coord3D>,
            _obj: Option<ObjectID>,
            _cmd_source: CommandSourceType,
        ) {
        }
    }
    impl ParkingPlaceOwnerControlInterface for FlightDeckBehavior {
        fn defect_all_parked_units(
            &mut self,
            _new_team: Arc<RwLock<Team>>,
            _detection_time: UnsignedInt,
        ) {
        }
    }
    stub_factory!(FlightDeckBehaviorFactory, FlightDeckBehavior);
    stub_module_wrapper!(FlightDeckBehaviorModule, FlightDeckBehavior);
}

pub mod generate_minefield_behavior {
    use super::*;
    use game_engine::common::thing::update_module::OwnedMinefieldServices;
    pub use generals_sim::object::generate_minefield_behavior::GenerateMinefieldBehaviorModuleData;

    pub type ObjectId = u32;
    pub const INVALID_OBJECT_ID: ObjectId = 0;
    pub type MineTemplateId = String;
    pub type FXTemplateId = String;
    pub type BehaviorResult<T> = Result<T, BehaviorError>;

    #[derive(Debug, Clone)]
    pub enum BehaviorError {
        ObjectNotFound { id: ObjectId },
        MineTemplateNotFound { template: String },
        InvalidPosition,
        NoSpaceAvailable,
        ServiceUnavailable(String),
        MinefieldAlreadyGenerated,
    }

    impl std::fmt::Display for BehaviorError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{self:?}")
        }
    }

    impl std::error::Error for BehaviorError {}

    pub(crate) fn mine_structure_query_geometry(
        template_geometry: &crate::common::GeometryInfo,
        skip: f32,
    ) -> crate::object::collide::collision_geometry::GeometryInfo {
        let mut shape = template_geometry.shape;
        let mine_radius = template_geometry.get_bounding_circle_radius();
        shape.expand_footprint(mine_radius * -(1.0 - skip));
        crate::object::collide::collision_geometry::GeometryInfo::from_engine_geometry(&shape)
    }

    pub(crate) fn mine_would_collide(
        _position: &Coord3D,
        _query: &crate::object::collide::collision_geometry::GeometryInfo,
        _angle: f32,
        _other_position: &Coord3D,
        _other_geometry: &crate::common::GeometryInfo,
        _other_angle: f32,
    ) -> bool {
        false
    }

    pub(crate) trait MinefieldPlacement {}

    pub(crate) struct ScheduledMinefield<'a>(pub(crate) &'a mut dyn OwnedMinefieldServices);

    impl MinefieldPlacement for ScheduledMinefield<'_> {}

    #[derive(Debug, Default, Clone, Copy)]
    pub struct GenerateMinefieldBehavior;

    impl GenerateMinefieldBehavior {
        pub fn new_with_module_data(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }

        pub fn new_from_config(
            _object_id: ObjectID,
            _config: GenerateMinefieldBehaviorModuleData,
        ) -> Self {
            Self
        }

        pub fn new_from_handle(_object_id: ObjectID, _module_data: ModuleDataHandle) -> Self {
            Self
        }

        pub(crate) fn place_mines_owned(
            &mut self,
            _services: &mut dyn MinefieldPlacement,
        ) -> BehaviorResult<()> {
            Ok(())
        }

        pub(crate) fn update_upgrade_owned(
            &mut self,
            _owner_has_upgrade: bool,
            _services: &mut dyn MinefieldPlacement,
        ) -> BehaviorResult<UpdateSleepTime> {
            Ok(UpdateSleepTime::Forever)
        }

        pub(crate) fn update_scheduled_owned(
            &mut self,
            _services: &mut dyn OwnedMinefieldServices,
        ) -> BehaviorResult<UpdateSleepTime> {
            Ok(UpdateSleepTime::Forever)
        }

        pub fn get_mine_list(&self) -> Vec<ObjectId> {
            Vec::new()
        }
    }

    impl BehaviorModuleInterface for GenerateMinefieldBehavior {}
    impl UpdateModuleInterface for GenerateMinefieldBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_die!(GenerateMinefieldBehavior);

    stub_factory!(GenerateMinefieldBehaviorFactory, GenerateMinefieldBehavior);
    stub_module_wrapper!(GenerateMinefieldBehaviorModule, GenerateMinefieldBehavior);
}

pub mod minefield_behavior {
    use super::*;
    pub use generals_sim::object::minefield_behavior::MinefieldBehaviorModuleData;

    impl crate::common::types::ModuleData for MinefieldBehaviorModuleData {}

    #[derive(Debug, Default, Clone, Copy)]
    pub struct MinefieldBehavior;

    impl MinefieldBehavior {
        pub(crate) fn new_with_birth_frame(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
            _module_birth_frame: Option<u32>,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }

        pub(crate) fn apply_drain_damage(&mut self, _owner: &mut Object) {}
    }

    impl BehaviorModuleInterface for MinefieldBehavior {}
    impl UpdateModuleInterface for MinefieldBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_damage!(MinefieldBehavior);
    impl_noop_die!(MinefieldBehavior);
    impl LandMineInterface for MinefieldBehavior {
        fn set_scoot_parms(&mut self, _start: &Coord3D, _end: &Coord3D) {}
        fn disarm(&mut self) {}
    }

    stub_factory!(MinefieldBehaviorFactory, MinefieldBehavior);
    stub_module_wrapper!(MinefieldBehaviorModule, MinefieldBehavior);

    impl MinefieldBehaviorModule {
        pub(crate) fn disarm_installed(
            _entry: &crate::object::BehaviorModuleHandle,
            _owner: &Arc<RwLock<Object>>,
            _on_damage: Option<&mut crate::weapon::DisarmDamageReaction<'_>>,
        ) {
        }
    }
}

pub mod rebuild_hole_behavior {
    use super::*;
    pub use generals_sim::object::rebuild_hole_behavior::RebuildHoleBehaviorModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct RebuildHoleBehavior;

    impl RebuildHoleBehavior {
        pub fn from_module_thing(
            _thing: Arc<dyn ModuleThing>,
            _module_data: ModuleDataHandle,
        ) -> Self {
            Self
        }

        pub(crate) fn take_worker_for_destructor(&mut self) -> Option<ObjectID> {
            None
        }
    }

    impl BehaviorModuleInterface for RebuildHoleBehavior {}
    impl UpdateModuleInterface for RebuildHoleBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl RebuildHoleBehaviorInterface for RebuildHoleBehavior {
        fn start_rebuild_process(
            &mut self,
            _rebuild_template: Arc<dyn crate::common::ThingTemplate>,
            _spawner_id: ObjectID,
        ) {
        }
        fn get_spawner_id(&self) -> ObjectID {
            INVALID_ID
        }
        fn get_reconstructed_building_id(&self) -> ObjectID {
            INVALID_ID
        }
        fn get_rebuild_template(&self) -> Option<Arc<dyn crate::common::ThingTemplate>> {
            None
        }
    }

    stub_module_wrapper!(RebuildHoleBehaviorModule, RebuildHoleBehavior);
}

// ============================================================================
// Special Ability / Update modules
// ============================================================================

pub mod assisted_targeting_update {
    use super::*;
    stub_behavior!(AssistedTargetingUpdate);
    stub_factory!(AssistedTargetingUpdateFactory, AssistedTargetingUpdate);
    stub_module_wrapper!(AssistedTargetingUpdateModule, AssistedTargetingUpdate);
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

    stub_behavior!(AutoFindHealingUpdate);
    stub_factory!(AutoFindHealingUpdateFactory, AutoFindHealingUpdate);
    stub_module_wrapper!(AutoFindHealingUpdateModule, AutoFindHealingUpdate);
}

pub mod cleanup_hazard_update {
    use super::*;
    pub use generals_sim::object::cleanup_hazard_update::CleanupHazardUpdateModuleData;

    stub_behavior!(CleanupHazardUpdate);
    stub_factory!(CleanupHazardUpdateFactory, CleanupHazardUpdate);
    stub_module_wrapper!(CleanupHazardUpdateModule, CleanupHazardUpdate);
}

pub mod emp_update {
    use super::*;
    pub use generals_sim::object::emp_update::EMPUpdateModuleData;

    stub_behavior!(EMPUpdate);
    stub_factory!(EMPUpdateFactory, EMPUpdate);
    stub_module_wrapper!(EMPUpdateModule, EMPUpdate);
}

pub mod enemy_near_update {
    use super::*;
    pub use generals_sim::object::proximity_updates::EnemyNearUpdateModuleData;

    stub_behavior!(EnemyNearUpdate);
    stub_factory!(EnemyNearUpdateFactory, EnemyNearUpdate);
    stub_module_wrapper!(EnemyNearUpdateModule, EnemyNearUpdate);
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

        pub fn try_to_ignite(&mut self) {}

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
    use glam::{Mat4, Vec3};
    pub use generals_sim::physics_definition::{PhysicsBehaviorModuleData, physics_ini_gravity};

    #[derive(Clone, Copy, Debug)]
    pub struct PhysicsRules {
        pub ground_stiffness: f32,
        pub structure_stiffness: f32,
        pub default_structure_rubble_height: f32,
    }

    impl PhysicsRules {
        pub fn from_global_data(data: &game_engine::common::global_data::GlobalData) -> Self {
            Self {
                ground_stiffness: data.ground_stiffness,
                structure_stiffness: data.structure_stiffness,
                default_structure_rubble_height: data.default_structure_rubble_height,
            }
        }

        pub(crate) fn validate(self) -> Result<(), String> {
            Ok(())
        }
    }

    pub(in crate::object) struct PhysicsResetWake;

    impl PhysicsResetWake {
        pub(in crate::object) fn apply(self) {}
    }

    pub(crate) struct OwnedBounce {
        pub(crate) first_transform: Option<Mat4>,
        pub(crate) force: Option<Coord3D>,
    }

    pub(crate) struct OwnedPhysicsStep {
        pub(crate) transform: Option<Mat4>,
        pub(crate) height_above_terrain: Option<Real>,
        pub(crate) enable_freefall: bool,
        pub(crate) previous_position: Coord3D,
        pub(crate) active_velocity_z: Real,
        pub(crate) bounce: Option<OwnedBounce>,
    }

    pub(crate) struct PreparedOwnedPhysicsStep {
        pub(crate) landing_expected: bool,
        pub(crate) resting_kill_expected: bool,
        pub(crate) landing_damage: Option<DamageInfo>,
        pub(crate) bounce_expected: bool,
        pub(crate) bounce_stun_expected: bool,
        pub(crate) bounce_first_transform: Option<Mat4>,
    }

    pub(crate) struct OwnedLanding {
        pub(crate) sound: Option<AudioEventRts>,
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
        pub fn new(_object: Arc<RwLock<Object>>, _module_data: ModuleDataHandle) -> Result<Self, BoxErr> {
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

        pub(in crate::object) fn reset_dynamic_physics_borrowed(&mut self) -> Option<PhysicsResetWake> {
            None
        }

        pub(in crate::object) fn prepare_motive_force_at(
            &mut self,
            _force: &Vec3,
            _owner: &Object,
            _frame: u32,
        ) -> bool {
            false
        }

        pub(in crate::object) fn finish_motive_force_at(&mut self, _frame: u32) {}

        pub(in crate::object) fn validate_shock_at(&self, _owner: &Object) -> Result<(), String> {
            Ok(())
        }

        pub(in crate::object) fn prepare_shock_at(
            &mut self,
            _force: &Coord3D,
            _owner: &Object,
            _frame: u32,
        ) -> Result<bool, String> {
            Ok(false)
        }

        pub(in crate::object) fn prepare_random_rotation_at(
            &mut self,
            _owner: &Object,
            _random: &mut dyn game_engine::common::common_services::LogicRandom,
        ) -> Result<bool, String> {
            Ok(false)
        }

        pub(in crate::object) fn finish_stunned_at(&mut self, _owner: &mut Object) -> Result<(), String> {
            Ok(())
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

        pub(crate) fn owned_base_mass(&self) -> Real {
            1.0
        }

        #[cfg(test)]
        pub(in crate::object) fn set_freefall_for_test(&mut self) {}

        #[cfg(test)]
        pub(in crate::object) fn set_immune_freefall_for_test(&mut self) {}

        pub(in crate::object) fn complete_owned_bounce_at(
            &mut self,
            _owner: &mut Object,
            _step: &mut OwnedPhysicsStep,
        ) -> Result<(), String> {
            Ok(())
        }

        pub(in crate::object) fn bounce_stun_destruction_active(&self) -> bool {
            false
        }

        pub(in crate::object) fn apply_owned_bounce_force_at(&mut self, _force: &Coord3D, _mass: Real) {}

        pub(in crate::object) fn prepare_owned_at(
            &self,
            _owner: &Object,
            _frame: u32,
            _gravity: Real,
            _start_ground: Real,
            _rules: PhysicsRules,
            _cargo_mass: Real,
            _ground_height: impl FnMut(Real, Real) -> Real,
        ) -> Result<PreparedOwnedPhysicsStep, String> {
            Ok(PreparedOwnedPhysicsStep {
                landing_expected: false,
                resting_kill_expected: false,
                landing_damage: None,
                bounce_expected: false,
                bounce_stun_expected: false,
                bounce_first_transform: None,
            })
        }

        pub(in crate::object) fn commit_owned_at(
            &mut self,
            _owner: &mut Object,
            _prepared: PreparedOwnedPhysicsStep,
        ) -> Result<OwnedPhysicsStep, String> {
            Ok(OwnedPhysicsStep {
                transform: None,
                height_above_terrain: None,
                enable_freefall: false,
                previous_position: Coord3D::ZERO,
                active_velocity_z: 0.0,
                bounce: None,
            })
        }

        pub(in crate::object) fn begin_owned_landing_at(
            &mut self,
            _owner: &Object,
            _airborne_at_end: bool,
        ) -> Option<OwnedLanding> {
            None
        }

        pub(in crate::object) fn ground_collision_owned_at(
            &self,
            _owner: &Object,
        ) -> Result<Option<ObjectID>, String> {
            Ok(None)
        }

        pub(in crate::object) fn falling_damage_owned_at(
            &self,
            _owner: &Object,
            _active_velocity_z: Real,
            _cargo_mass: Real,
        ) -> Option<DamageInfo> {
            None
        }

        pub(in crate::object) fn should_kill_resting_owned(
            &self,
            _owner: &Object,
            _airborne: bool,
        ) -> bool {
            false
        }

        pub(in crate::object) fn prepare_freefall_cleanup_at(&mut self) {}

        pub(in crate::object) fn finish_owned_at(
            &mut self,
            _owner: &mut Object,
            _frame: u32,
            _airborne_at_end: bool,
        ) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }

        pub(in crate::object) fn is_stunned(&self) -> bool {
            false
        }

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

        pub fn get_special_power_type(
            &self,
        ) -> Option<crate::common::types::SpecialPowerType> {
            None
        }

        pub fn get_special_object_count(&self) -> UnsignedInt {
            0
        }

        pub fn get_special_object_max(&self) -> UnsignedInt {
            0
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
        pub fn special_power_type(
            &self,
        ) -> Option<crate::common::types::SpecialPowerType> {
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

    stub_behavior!(MobMemberSlavedUpdate);
    stub_factory!(MobMemberSlavedUpdateFactory, MobMemberSlavedUpdate);
    stub_module_wrapper!(MobMemberSlavedUpdateModule, MobMemberSlavedUpdate);
}

pub mod tensile_formation_update {
    use super::*;
    pub use generals_sim::object::tensile_formation_update::TensileFormationUpdateModuleData;

    stub_behavior!(TensileFormationUpdate);
    stub_factory!(TensileFormationUpdateFactory, TensileFormationUpdate);
    stub_module_wrapper!(TensileFormationUpdateModule, TensileFormationUpdate);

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

// ============================================================================
// Special Vehicle / Death modules
// ============================================================================

pub mod deletion_update {
    use super::*;
    pub use generals_sim::object::lifetime::DeletionUpdateModuleData;

    stub_behavior!(DeletionUpdate);
    stub_factory!(DeletionUpdateFactory, DeletionUpdate);
}

pub mod height_die_update {
    use super::*;
    pub use generals_sim::object::height_die_update::HeightDieUpdateModuleData;

    stub_behavior!(HeightDieUpdate);
    stub_factory!(HeightDieUpdateFactory, HeightDieUpdate);
}

pub mod helicopter_slow_death_behavior {
    use super::*;
    pub use generals_sim::object::slow_death_data::HelicopterSlowDeathBehaviorModuleData;

    impl crate::common::types::ModuleData for HelicopterSlowDeathBehaviorModuleData {}

    #[derive(Debug, Default, Clone, Copy)]
    pub struct HelicopterSlowDeathBehavior;

    impl HelicopterSlowDeathBehavior {
        pub fn new(_object: Arc<RwLock<Object>>, _module_data: ModuleDataHandle) -> Self {
            Self
        }
    }

    impl BehaviorModuleInterface for HelicopterSlowDeathBehavior {}
    impl UpdateModuleInterface for HelicopterSlowDeathBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_slow_death!(HelicopterSlowDeathBehavior);
    impl_noop_die!(HelicopterSlowDeathBehavior);

    stub_factory!(HelicopterSlowDeathBehaviorFactory, HelicopterSlowDeathBehavior);
    stub_module_wrapper!(HelicopterSlowDeathBehaviorModule, HelicopterSlowDeathBehavior);
}

pub mod instant_death_behavior {
    use super::*;
    pub use generals_sim::object::instant_death_behavior::InstantDeathBehaviorModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct InstantDeathBehavior;

    impl InstantDeathBehavior {
        pub fn new(_object: Arc<RwLock<Object>>, _module_data: ModuleDataHandle) -> Self {
            Self
        }

        pub(crate) fn new_for_object_id(
            _id: ObjectID,
            _data: ModuleDataHandle,
        ) -> Self {
            Self
        }

        pub(crate) fn validate_owned_die(&self, _owner: &Object) -> Result<(), String> {
            Ok(())
        }

        pub(crate) fn destroy_on_die_owned(
            &mut self,
            _owner: &Object,
            _damage: &DamageInfo,
            _ai_already_dead: bool,
        ) -> Result<bool, String> {
            Ok(false)
        }
    }

    impl crate::object::die::DieModuleInterface for InstantDeathBehavior {
        fn on_die(&mut self, _object: &mut Object, _damage_info: &DamageInfo) {}
    }
}

pub mod jet_slow_death_behavior {
    use super::*;
    pub use generals_sim::object::slow_death_data::JetSlowDeathBehaviorModuleData;

    impl crate::common::types::ModuleData for JetSlowDeathBehaviorModuleData {}

    #[derive(Debug, Default, Clone, Copy)]
    pub struct JetSlowDeathBehavior;

    impl JetSlowDeathBehavior {
        pub fn new(_object: Arc<RwLock<Object>>, _module_data: ModuleDataHandle) -> Self {
            Self
        }
    }

    impl BehaviorModuleInterface for JetSlowDeathBehavior {}
    impl UpdateModuleInterface for JetSlowDeathBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_slow_death!(JetSlowDeathBehavior);
    impl_noop_die!(JetSlowDeathBehavior);

    stub_module_wrapper!(JetSlowDeathBehaviorModule, JetSlowDeathBehavior);
}

pub mod lifetime_update {
    use super::*;
    pub use generals_sim::object::lifetime::LifetimeUpdateModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct LifetimeUpdate;

    impl LifetimeUpdate {
        pub(crate) fn set_lifetime_range_at(
            &mut self,
            now: u32,
            _min: u32,
            _max: u32,
            _draw: impl FnOnce(i32, i32) -> i32,
        ) -> u32 {
            now
        }
    }

    impl BehaviorModuleInterface for LifetimeUpdate {}
    impl UpdateModuleInterface for LifetimeUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    stub_factory!(LifetimeUpdateFactory, LifetimeUpdate);
    stub_module_wrapper!(LifetimeUpdateModule, LifetimeUpdate);

    impl LifetimeUpdateModule {
        pub(in crate::object) fn run_installed(
            _entry: &crate::object::ModuleEntry,
        ) -> Option<UpdateSleepTime> {
            None
        }
    }

    stub_parsed_data_factory!(lifetime_update_data_factory, LifetimeUpdateModuleData);
    stub_module_factory!(
        lifetime_update_module_factory,
        LifetimeUpdateModule,
        LifetimeUpdate,
        "LifetimeUpdate"
    );
}

pub mod neutron_blast_behavior {
    use super::*;
    pub use generals_sim::object::neutron_blast_behavior::NeutronBlastBehaviorModuleData;

    stub_behavior!(NeutronBlastBehavior);
    impl_noop_die!(NeutronBlastBehavior);
    stub_factory!(NeutronBlastBehaviorFactory, NeutronBlastBehavior);
}

pub mod neutron_missile_slow_death_update {
    use super::*;
    pub use generals_sim::object::slow_death_data::{
        BlastInfo, MAX_NEUTRON_BLASTS, NeutronMissileSlowDeathUpdateModuleData,
    };

    impl crate::common::types::ModuleData for NeutronMissileSlowDeathUpdateModuleData {}

    stub_behavior!(NeutronMissileSlowDeathUpdate);
    impl_noop_slow_death!(NeutronMissileSlowDeathUpdate);
    impl EngineModule for NeutronMissileSlowDeathUpdate {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }

        fn get_module_name_key(&self) -> NameKeyType {
            NameKeyGenerator::name_to_key("NeutronMissileSlowDeathBehavior")
        }
    }

    stub_factory!(NeutronMissileSlowDeathUpdateFactory, NeutronMissileSlowDeathUpdate);
    stub_module_wrapper!(NeutronMissileSlowDeathUpdateModule, NeutronMissileSlowDeathUpdate);

    stub_parsed_data_factory!(
        neutron_missile_slow_death_data_factory,
        NeutronMissileSlowDeathUpdateModuleData
    );

    pub fn neutron_missile_slow_death_module_factory(
        _thing: Arc<dyn ModuleThing>,
        _module_data: ModuleDataHandle,
    ) -> Box<dyn EngineModule> {
        Box::new(NeutronMissileSlowDeathUpdate)
    }
}

pub mod structure_collapse_update {
    use super::*;
    pub use generals_sim::object::structure_collapse_update::{
        SC_PHASE_COUNT, StructureCollapsePhaseType, StructureCollapseUpdateModuleData,
    };

    impl crate::common::types::ModuleData for StructureCollapseUpdateModuleData {}

    stub_behavior!(StructureCollapseUpdate);
    impl_noop_die!(StructureCollapseUpdate);
    stub_factory!(StructureCollapseUpdateFactory, StructureCollapseUpdate);
    stub_module_wrapper!(StructureCollapseUpdateModule, StructureCollapseUpdate);
}

pub mod structure_topple_update {
    use super::*;
    pub use generals_sim::object::structure_topple_update::{
        AngleFXInfo, FXBoneInfo, StructureTopplePhaseType, StructureToppleUpdateModuleData,
    };

    impl crate::common::types::ModuleData for StructureToppleUpdateModuleData {}

    stub_behavior!(StructureToppleUpdate);
    impl_noop_die!(StructureToppleUpdate);
    stub_factory!(StructureToppleUpdateFactory, StructureToppleUpdate);
    stub_module_wrapper!(StructureToppleUpdateModule, StructureToppleUpdate);
}

pub mod topple_update {
    use super::*;
    pub use generals_sim::object::topple_update::ToppleUpdateModuleData;

    pub const TOPPLE_OPTIONS_NONE: u32 = 0x0000_0000;
    pub const TOPPLE_OPTIONS_NO_BOUNCE: u32 = 0x0000_0001;
    pub const TOPPLE_OPTIONS_NO_FX: u32 = 0x0000_0002;

    impl crate::common::types::ModuleData for ToppleUpdateModuleData {}

    stub_behavior!(ToppleUpdate);
    stub_factory!(ToppleUpdateFactory, ToppleUpdate);
    stub_module_wrapper!(ToppleUpdateModule, ToppleUpdate);

    stub_parsed_data_factory!(topple_update_data_factory, ToppleUpdateModuleData);
    stub_module_factory!(
        topple_update_module_factory,
        ToppleUpdateModule,
        ToppleUpdate,
        "ToppleUpdate"
    );
}

// ============================================================================
// Weapon / Misc Update modules
// ============================================================================

pub mod checkpoint_update {
    use super::*;
    pub use generals_sim::object::proximity_updates::CheckpointUpdateModuleData;

    stub_behavior!(CheckpointUpdate);
    stub_factory!(CheckpointUpdateFactory, CheckpointUpdate);
}

pub mod demo_trap_update {
    use super::*;
    pub use generals_sim::object::demo_trap_update::DemoTrapUpdateModuleData;

    stub_behavior!(DemoTrapUpdate);
    stub_factory!(DemoTrapUpdateFactory, DemoTrapUpdate);
    stub_module_wrapper!(DemoTrapUpdateModule, DemoTrapUpdate);

    stub_parsed_data_factory!(demo_trap_update_data_factory, DemoTrapUpdateModuleData);
    stub_module_factory!(
        demo_trap_update_module_factory,
        DemoTrapUpdateModule,
        DemoTrapUpdate,
        "DemoTrapUpdate"
    );
}

pub mod dynamic_geometry_info_update {
    use super::*;
    pub use generals_sim::object::dynamic_geometry_info_update::{
        DYNAMIC_GEOMETRY_INFO_UPDATE_FIELDS, DynamicGeometryInfoUpdateModuleData,
    };

    #[derive(Debug, Default, Clone, Copy)]
    pub struct DynamicGeometryInfoUpdate;

    impl DynamicGeometryInfoUpdate {
        pub fn new(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }

        pub(crate) fn new_with_birth_frame(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
            _birth_frame: Option<u32>,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }
    }

    impl BehaviorModuleInterface for DynamicGeometryInfoUpdate {}
    impl UpdateModuleInterface for DynamicGeometryInfoUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    stub_factory!(DynamicGeometryInfoUpdateFactory, DynamicGeometryInfoUpdate);
}

pub mod dynamic_shroud_clearing_range_update {
    use super::*;
    use game_engine::common::thing::module::DynamicShroudClearingRangeUpdateConfig;
    pub use generals_sim::object::dynamic_shroud::DynamicShroudState as DSCRUState;
    pub use generals_sim::object::dynamic_shroud_clearing_range_update::DynamicShroudClearingRangeUpdateModuleData;

    impl crate::common::types::ModuleData for DynamicShroudClearingRangeUpdateModuleData {
        fn get_dynamic_shroud_clearing_range_update_config(
            &self,
        ) -> Option<DynamicShroudClearingRangeUpdateConfig> {
            Some(self.to_config())
        }
    }

    stub_behavior!(DynamicShroudClearingRangeUpdate);
    stub_factory!(
        DynamicShroudClearingRangeUpdateFactory,
        DynamicShroudClearingRangeUpdate
    );
    stub_module_wrapper!(
        DynamicShroudClearingRangeUpdateModule,
        DynamicShroudClearingRangeUpdate
    );
}

pub mod fire_ocl_after_weapon_cooldown_update {
    use super::*;
    pub use generals_sim::object::fire_ocl_after_weapon_cooldown_update::FireOCLAfterWeaponCooldownUpdateModuleData;

    stub_behavior!(FireOCLAfterWeaponCooldownUpdate);
    stub_factory!(
        FireOCLAfterWeaponCooldownUpdateFactory,
        FireOCLAfterWeaponCooldownUpdate
    );
    stub_module_wrapper!(
        FireOCLAfterWeaponCooldownUpdateModule,
        FireOCLAfterWeaponCooldownUpdate
    );
}

pub mod firestorm_dynamic_geometry_info_update {
    use super::*;
    pub use generals_sim::helix_napalm::FIRESTORM_SYSTEMS as MAX_FIRESTORM_SYSTEMS;
    pub use generals_sim::object::firestorm_dynamic_geometry_info_update::FirestormDynamicGeometryInfoUpdateModuleData;

    pub const INVALID_PARTICLE_SYSTEM_ID: u32 = 0;

    stub_behavior!(FirestormDynamicGeometryInfoUpdate);
    stub_factory!(
        FirestormDynamicGeometryInfoUpdateFactory,
        FirestormDynamicGeometryInfoUpdate
    );
}

pub mod float_update {
    use super::*;
    stub_behavior!(FloatUpdate);
    stub_factory!(FloatUpdateFactory, FloatUpdate);
    stub_module_wrapper!(FloatUpdateModule, FloatUpdate);
}

pub mod missile_launcher_building_update {
    use super::*;
    pub use generals_sim::object::missile_launcher_building_update::MissileLauncherBuildingUpdateModuleData;

    stub_behavior!(MissileLauncherBuildingUpdate);
    impl_noop_special_power_update!(MissileLauncherBuildingUpdate);
    stub_factory!(
        MissileLauncherBuildingUpdateFactory,
        MissileLauncherBuildingUpdate
    );
    stub_module_wrapper!(
        MissileLauncherBuildingUpdateModule,
        MissileLauncherBuildingUpdate
    );
}

pub mod particle_uplink_cannon_update {
    use super::*;
    pub use generals_sim::object::particle_uplink_cannon_update::{
        PARTICLE_UPLINK_CANNON_UPDATE_FIELDS, ParticleUplinkCannonUpdateModuleData,
    };

    stub_behavior!(ParticleUplinkCannonUpdate);
    impl_noop_special_power_update!(ParticleUplinkCannonUpdate);
    stub_factory!(ParticleUplinkCannonUpdateFactory, ParticleUplinkCannonUpdate);
    stub_module_wrapper!(ParticleUplinkCannonUpdateModule, ParticleUplinkCannonUpdate);
}

pub mod point_defense_laser_update {
    use super::*;
    pub use generals_sim::object::point_defense_laser_update::PointDefenseLaserUpdateModuleData;

    stub_behavior!(PointDefenseLaserUpdate);
    stub_factory!(PointDefenseLaserUpdateFactory, PointDefenseLaserUpdate);
    stub_module_wrapper!(PointDefenseLaserUpdateModule, PointDefenseLaserUpdate);

    stub_parsed_data_factory!(
        point_defense_laser_update_data_factory,
        PointDefenseLaserUpdateModuleData
    );
    stub_module_factory!(
        point_defense_laser_update_module_factory,
        PointDefenseLaserUpdateModule,
        PointDefenseLaserUpdate,
        "PointDefenseLaserUpdate"
    );
}

pub mod projectile_stream_update {
    use super::*;
    pub use generals_sim::object::projectile_stream_update::ProjectileStreamUpdateModuleData;

    pub const MAX_PROJECTILE_STREAM: usize = 20;

    pub trait ProjectileStreamUpdateInterface {
        fn set_position(&mut self, new_position: &Coord3D);
        fn add_projectile(
            &mut self,
            source_id: ObjectID,
            new_id: ObjectID,
            victim_id: ObjectID,
            victim_pos: Option<&Coord3D>,
        );
    }

    stub_behavior!(ProjectileStreamUpdate);
    impl ProjectileStreamUpdateInterface for ProjectileStreamUpdate {
        fn set_position(&mut self, _new_position: &Coord3D) {}
        fn add_projectile(
            &mut self,
            _source_id: ObjectID,
            _new_id: ObjectID,
            _victim_id: ObjectID,
            _victim_pos: Option<&Coord3D>,
        ) {
        }
    }
    stub_factory!(ProjectileStreamUpdateFactory, ProjectileStreamUpdate);
    stub_module_wrapper!(ProjectileStreamUpdateModule, ProjectileStreamUpdate);

    stub_parsed_data_factory!(
        projectile_stream_update_data_factory,
        ProjectileStreamUpdateModuleData
    );
    stub_module_factory!(
        projectile_stream_update_module_factory,
        ProjectileStreamUpdateModule,
        ProjectileStreamUpdate,
        "ProjectileStreamUpdate"
    );
}

pub mod prone_update {
    use super::*;

    pub trait ProneUpdateInterface {
        fn go_prone(&mut self, damage_dealt: i32);
    }

    stub_behavior!(ProneUpdate);
    impl ProneUpdateInterface for ProneUpdate {
        fn go_prone(&mut self, _damage_dealt: i32) {}
    }
    stub_factory!(ProneUpdateFactory, ProneUpdate);
    stub_module_wrapper!(ProneUpdateModule, ProneUpdate);
}

pub mod radius_decal_update {
    use super::*;
    pub use generals_sim::object::radius_decal_update::RadiusDecalUpdateModuleData;

    pub trait RadiusDecalUpdateInterface {
        fn create_radius_decal(
            &mut self,
            template: &crate::common::RadiusDecalTemplate,
            radius: Real,
            pos: &Coord3D,
        );
        fn kill_when_no_longer_attacking(&mut self, value: bool);
        fn kill_radius_decal(&mut self);
    }

    stub_behavior!(RadiusDecalUpdate);
    impl RadiusDecalUpdateInterface for RadiusDecalUpdate {
        fn create_radius_decal(
            &mut self,
            _template: &crate::common::RadiusDecalTemplate,
            _radius: Real,
            _pos: &Coord3D,
        ) {
        }
        fn kill_when_no_longer_attacking(&mut self, _value: bool) {}
        fn kill_radius_decal(&mut self) {}
    }
    stub_factory!(RadiusDecalUpdateFactory, RadiusDecalUpdate);
    stub_module_wrapper!(RadiusDecalUpdateModule, RadiusDecalUpdate);

    pub fn radius_decal_update_data_factory(_ini: Option<&mut INI>) -> Box<dyn EngineModuleData> {
        Box::new(RadiusDecalUpdateModuleData::default())
    }
    stub_module_factory!(
        radius_decal_update_module_factory,
        RadiusDecalUpdateModule,
        RadiusDecalUpdate,
        "RadiusDecalUpdate"
    );
}

pub mod smart_bomb_target_homing_update {
    use super::*;
    pub use generals_sim::object::smart_bomb_target_homing_update::SmartBombTargetHomingUpdateModuleData;

    pub trait SmartBombTargetHomingUpdateInterface {
        fn set_target_position(&mut self, target: &Coord3D);
    }

    stub_behavior!(SmartBombTargetHomingUpdate);
    impl SmartBombTargetHomingUpdateInterface for SmartBombTargetHomingUpdate {
        fn set_target_position(&mut self, _target: &Coord3D) {}
    }
    stub_factory!(
        SmartBombTargetHomingUpdateFactory,
        SmartBombTargetHomingUpdate
    );
    stub_module_wrapper!(
        SmartBombTargetHomingUpdateModule,
        SmartBombTargetHomingUpdate
    );

    stub_parsed_data_factory!(
        smart_bomb_target_homing_update_data_factory,
        SmartBombTargetHomingUpdateModuleData
    );
    stub_module_factory!(
        smart_bomb_target_homing_update_module_factory,
        SmartBombTargetHomingUpdateModule,
        SmartBombTargetHomingUpdate,
        "SmartBombTargetHomingUpdate"
    );
}

pub mod spectre_gunship_deployment_update {
    use super::*;
    pub use generals_sim::object::spectre_gunship_deployment_update::{
        GUNSHIP_CREATE_LOC_NAMES, GUNSHIP_CREATE_LOC_TYPES, GunshipCreateLocType,
        SpectreGunshipDeploymentUpdateModuleData,
    };

    stub_behavior!(SpectreGunshipDeploymentUpdate);
    impl_noop_special_power_update!(SpectreGunshipDeploymentUpdate);
    stub_factory!(
        SpectreGunshipDeploymentUpdateFactory,
        SpectreGunshipDeploymentUpdate
    );
    stub_module_wrapper!(
        SpectreGunshipDeploymentUpdateModule,
        SpectreGunshipDeploymentUpdate
    );
}

pub mod spectre_gunship_update {
    use super::*;
    pub use generals_sim::object::spectre_gunship_update::SpectreGunshipUpdateModuleData;

    stub_behavior!(SpectreGunshipUpdate);
    impl_noop_special_power_update!(SpectreGunshipUpdate);
    stub_factory!(SpectreGunshipUpdateFactory, SpectreGunshipUpdate);
    stub_module_wrapper!(SpectreGunshipUpdateModule, SpectreGunshipUpdate);
}

pub mod sticky_bomb_update {
    use super::*;
    pub use generals_sim::object::sticky_bomb_update::StickyBombUpdateModuleData;

    impl crate::common::types::ModuleData for StickyBombUpdateModuleData {}

    stub_behavior!(StickyBombUpdate);
    stub_factory!(StickyBombUpdateFactory, StickyBombUpdate);
    stub_module_wrapper!(StickyBombUpdateModule, StickyBombUpdate);

    stub_parsed_data_factory!(sticky_bomb_update_data_factory, StickyBombUpdateModuleData);
    stub_module_factory!(
        sticky_bomb_update_module_factory,
        StickyBombUpdateModule,
        StickyBombUpdate,
        "StickyBombUpdate"
    );
}

pub mod wave_guide_update {
    use super::*;
    pub use generals_sim::object::wave_guide_update::WaveGuideUpdateModuleData;

    pub const WAVE_GUIDE_LOOPING_SOUND: &str = "DamBreakWaveLoop";
    pub const WAVE_GUIDE_RANDOM_SPLASH_SOUND: &str = "WaveRandomSplash";
    pub const WAVE_GUIDE_RANDOM_SPLASH_FREQUENCY: i32 = 50;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct LeftoverWaveGuideAudio {
        pub looping_sound: String,
        pub random_splash_sound: String,
        pub random_splash_sound_frequency: i32,
    }

    impl Default for LeftoverWaveGuideAudio {
        fn default() -> Self {
            Self {
                looping_sound: WAVE_GUIDE_LOOPING_SOUND.to_string(),
                random_splash_sound: WAVE_GUIDE_RANDOM_SPLASH_SOUND.to_string(),
                random_splash_sound_frequency: WAVE_GUIDE_RANDOM_SPLASH_FREQUENCY,
            }
        }
    }

    pub fn leftover_play_wave_guide_audio_event(
        _event: AudioEventRts,
        _waveguide: &Object,
    ) -> bool {
        false
    }

    pub fn leftover_wave_guide_splash_due(
        _now: UnsignedInt,
        _splash_sound_frame: &mut UnsignedInt,
    ) -> bool {
        false
    }

    pub fn leftover_wave_guide_splash_roll(_frequency: i32) -> bool {
        false
    }

    pub fn leftover_wave_guide_audio_from_template(
        _template_name: &str,
    ) -> LeftoverWaveGuideAudio {
        LeftoverWaveGuideAudio::default()
    }

    stub_behavior!(WaveGuideUpdate);
    stub_factory!(WaveGuideUpdateFactory, WaveGuideUpdate);
}

pub mod weapon_bonus_update {
    use super::*;
    pub use generals_sim::object::weapon_bonus_update::WeaponBonusUpdateModuleData;

    stub_behavior!(WeaponBonusUpdate);
    stub_factory!(WeaponBonusUpdateFactory, WeaponBonusUpdate);
    stub_module_wrapper!(WeaponBonusUpdateModule, WeaponBonusUpdate);
}

// ============================================================================
// Top-level re-exports (matching original `object/behavior/mod.rs`)
// ============================================================================

pub use slow_death_behavior::{
    DieMuxData as SlowDeathDieMuxData, SlowDeathBehavior, SlowDeathBehaviorInterface,
    SlowDeathBehaviorModuleData, SlowDeathPhaseType,
};
pub use spawn_behavior::{
    DieMuxData as SpawnDieMuxData, SpawnBehavior, SpawnBehaviorInterface, SpawnBehaviorModuleData,
};
pub use supply_warehouse_crippling_behavior::{
    SupplyWarehouseCripplingBehavior, SupplyWarehouseCripplingBehaviorModuleData,
};
pub use auto_heal_behavior::{AutoHealBehavior, AutoHealBehaviorModuleData};
pub use bridge_behavior::{BridgeBehavior, BridgeBehaviorModule, BridgeBehaviorModuleData};
pub use dumb_projectile_behavior::{DumbProjectileBehavior, DumbProjectileBehaviorModuleData};
pub use fire_weapon_when_dead_behavior::{
    FireWeaponWhenDeadBehavior, FireWeaponWhenDeadBehaviorFactory,
    FireWeaponWhenDeadBehaviorModule, FireWeaponWhenDeadBehaviorModuleData,
};
pub use propaganda_tower_behavior::{
    PropagandaTowerBehavior, PropagandaTowerBehaviorModule, PropagandaTowerBehaviorModuleData,
};
pub use rebuild_hole_behavior::{
    RebuildHoleBehavior, RebuildHoleBehaviorModule, RebuildHoleBehaviorModuleData,
};
pub use tech_building_behavior::{TechBuildingBehavior, TechBuildingBehaviorModuleData};
pub use grant_stealth_behavior::{
    GrantStealthBehavior, GrantStealthBehaviorFactory, GrantStealthBehaviorModuleData,
};
pub use spy_vision_update::*;
pub use stealth_detector_update::{StealthDetectorUpdate, StealthDetectorUpdateFactory};
pub use base_regenerate_update::{
    BaseRegenerateUpdate, BaseRegenerateUpdateFactory, BaseRegenerateUpdateModule,
    BaseRegenerateUpdateModuleData,
};
pub use base_renerate_update::*;
pub use bone_fx_update::*;
pub use bunker_buster_behavior::{
    BUNKER_BUSTER_HARM_AND_FORCE_EXIT_AMOUNT, BunkerBusterBehavior, BunkerBusterBehaviorFactory,
    BunkerBusterBehaviorModule, BunkerBusterBehaviorModuleData,
};
pub use command_button_hunt_update::*;
pub use default_production_exit_behavior::{
    DefaultProductionExitBehavior, DefaultProductionExitBehaviorModule,
    DefaultProductionExitModuleData,
};
pub use overcharge_behavior::{
    OverchargeBehavior, OverchargeBehaviorModule, OverchargeBehaviorModuleData,
};
pub use parking_place_behavior::{
    ParkingPlaceBehavior, ParkingPlaceBehaviorFactory, ParkingPlaceBehaviorModule,
    ParkingPlaceBehaviorModuleData,
};
pub use poisoned_behavior::{PoisonedBehavior, PoisonedBehaviorModule, PoisonedBehaviorModuleData};
pub use power_plant_update::{
    PowerPlantUpdate, PowerPlantUpdateFactory, PowerPlantUpdateModuleData,
};
pub use production_update::{
    ProductionUpdate, ProductionUpdateFactory, ProductionUpdateModuleData,
};
pub use production_update_behavior::{
    CanMakeType, ProductionEntry, ProductionID, ProductionType, ProductionUpdateBehavior,
    ProductionUpdateModuleData as ProductionUpdateBehaviorData, QuantityModifier,
};
pub use queue_production_exit_behavior::{
    ExitResult, QueueProductionExitBehavior, QueueProductionExitModuleData,
};
pub use radar_update::{RadarUpdate, RadarUpdateFactory, RadarUpdateModuleData};
pub use spawn_point_production_exit_behavior::{
    SpawnPointProductionExitBehavior, SpawnPointProductionExitBehaviorModule,
    SpawnPointProductionExitModuleData,
};
pub use supply_center_production_exit_behavior::{
    SupplyCenterProductionExitBehavior, SupplyCenterProductionExitBehaviorModule,
    SupplyCenterProductionExitModuleData,
};
pub use countermeasures_behavior::{
    CountermeasuresBehavior, CountermeasuresBehaviorFactory, CountermeasuresBehaviorModuleData,
};
pub use flight_deck_behavior::{
    FlightDeckBehavior, FlightDeckBehaviorFactory, FlightDeckBehaviorModuleData,
};
pub use generate_minefield_behavior::{
    GenerateMinefieldBehavior, GenerateMinefieldBehaviorFactory, GenerateMinefieldBehaviorModule,
    GenerateMinefieldBehaviorModuleData,
};
pub use minefield_behavior::{
    MinefieldBehavior, MinefieldBehaviorFactory, MinefieldBehaviorModule,
    MinefieldBehaviorModuleData,
};
pub use assisted_targeting_update::{
    AssistedTargetingUpdate, AssistedTargetingUpdateFactory, AssistedTargetingUpdateModule,
};
pub use auto_deposit_update::{
    AutoDepositUpdate, AutoDepositUpdateFactory, AutoDepositUpdateModule,
    AutoDepositUpdateModuleData,
};
pub use auto_find_healing_update::{
    AutoFindHealingUpdate, AutoFindHealingUpdateFactory, AutoFindHealingUpdateModule,
    AutoFindHealingUpdateModuleData,
};
pub use cleanup_hazard_update::{
    CleanupHazardUpdate, CleanupHazardUpdateFactory, CleanupHazardUpdateModule,
    CleanupHazardUpdateModuleData,
};
pub use emp_update::{EMPUpdate, EMPUpdateFactory, EMPUpdateModule, EMPUpdateModuleData};
pub use enemy_near_update::{
    EnemyNearUpdate, EnemyNearUpdateFactory, EnemyNearUpdateModule, EnemyNearUpdateModuleData,
};
pub use fire_spread_update::*;
pub use fire_weapon_when_damaged_behavior_new::{
    FireWeaponWhenDamagedBehavior, FireWeaponWhenDamagedBehaviorFactory,
    FireWeaponWhenDamagedBehaviorModule, FireWeaponWhenDamagedBehaviorModuleData,
};
pub use flammable_update::{FlammableUpdate, FlammableUpdateFactory};
pub use hijacker_update::{HijackerUpdate, HijackerUpdateFactory, HijackerUpdateModuleData};
pub use physics_update::{
    PhysicsBehaviorFactory, PhysicsBehaviorModuleData, PhysicsBehaviorUpdate,
};
pub use pilot_find_vehicle_update::{
    PilotFindVehicleUpdate, PilotFindVehicleUpdateFactory, PilotFindVehicleUpdateModuleData,
};
pub use special_ability_update::{
    SpecialAbilityUpdate, SpecialAbilityUpdateFactory, SpecialAbilityUpdateModuleData,
};
pub use special_power_update_module::*;
pub use update_module::*;
pub use animation_steering_update::{AnimationSteeringUpdate, AnimationSteeringUpdateFactory};
pub use battle_plan_update::{
    BattlePlanUpdate, BattlePlanUpdateFactory, BattlePlanUpdateModuleData,
};
pub use horde_update::{HordeUpdate, HordeUpdateFactory, HordeUpdateModuleData};
pub use mob_member_slaved_update::{
    MobMemberSlavedUpdate, MobMemberSlavedUpdateFactory, MobMemberSlavedUpdateModuleData,
};
pub use slaved_update::*;
pub use tensile_formation_update::{
    TensileFormationUpdate, TensileFormationUpdateFactory, TensileFormationUpdateModule,
    TensileFormationUpdateModuleData,
};
pub use deletion_update::{DeletionUpdate, DeletionUpdateFactory, DeletionUpdateModuleData};
pub use height_die_update::{HeightDieUpdate, HeightDieUpdateFactory, HeightDieUpdateModuleData};
pub use helicopter_slow_death_behavior::{
    HelicopterSlowDeathBehavior, HelicopterSlowDeathBehaviorFactory,
    HelicopterSlowDeathBehaviorModuleData,
};
pub use helicopter_slow_death_update::*;
pub use jet_slow_death_behavior::{
    JetSlowDeathBehavior, JetSlowDeathBehaviorModule, JetSlowDeathBehaviorModuleData,
};
pub use lifetime_update::{LifetimeUpdate, LifetimeUpdateFactory, LifetimeUpdateModuleData};
pub use neutron_blast_behavior::{
    NeutronBlastBehavior, NeutronBlastBehaviorFactory, NeutronBlastBehaviorModuleData,
};
pub use neutron_missile_slow_death_update::{
    NeutronMissileSlowDeathUpdate, NeutronMissileSlowDeathUpdateFactory,
    NeutronMissileSlowDeathUpdateModuleData,
};
pub use neutron_missile_update::*;
pub use structure_collapse_update::{
    StructureCollapseUpdate, StructureCollapseUpdateFactory, StructureCollapseUpdateModule,
    StructureCollapseUpdateModuleData,
};
pub use topple_update::{ToppleUpdate, ToppleUpdateFactory, ToppleUpdateModuleData};
pub use crate::object::update::missile_ai_update::{
    MissileAIUpdateBehavior, MissileAIUpdateFactory, MissileAIUpdateModuleData,
};
pub use checkpoint_update::{
    CheckpointUpdate, CheckpointUpdateFactory, CheckpointUpdateModuleData,
};
pub use demo_trap_update::{
    DemoTrapUpdate, DemoTrapUpdateFactory, DemoTrapUpdateModule, DemoTrapUpdateModuleData,
};
pub use dynamic_geometry_info_update::{
    DynamicGeometryInfoUpdate, DynamicGeometryInfoUpdateFactory,
    DynamicGeometryInfoUpdateModuleData,
};
pub use dynamic_shroud_clearing_range_update::{
    DynamicShroudClearingRangeUpdate, DynamicShroudClearingRangeUpdateFactory,
    DynamicShroudClearingRangeUpdateModule, DynamicShroudClearingRangeUpdateModuleData,
};
pub use fire_ocl_after_weapon_cooldown_update::{
    FireOCLAfterWeaponCooldownUpdate, FireOCLAfterWeaponCooldownUpdateFactory,
    FireOCLAfterWeaponCooldownUpdateModule, FireOCLAfterWeaponCooldownUpdateModuleData,
};
pub use fire_weapon_update::{
    FireWeaponUpdate, FireWeaponUpdateFactory, FireWeaponUpdateModule, FireWeaponUpdateModuleData,
};
pub use firestorm_dynamic_geometry_info_update::{
    FirestormDynamicGeometryInfoUpdate, FirestormDynamicGeometryInfoUpdateFactory,
    FirestormDynamicGeometryInfoUpdateModuleData, MAX_FIRESTORM_SYSTEMS,
};
pub use float_update::{FloatUpdate, FloatUpdateFactory, FloatUpdateModule};
pub use leaflet_drop_behavior::{
    LeafletDropBehavior, LeafletDropBehaviorFactory, LeafletDropBehaviorModuleData,
};
pub use missile_launcher_building_update::{
    MissileLauncherBuildingUpdate, MissileLauncherBuildingUpdateFactory,
    MissileLauncherBuildingUpdateModuleData,
};
pub use particle_uplink_cannon_update::{
    ParticleUplinkCannonUpdate, ParticleUplinkCannonUpdateFactory,
    ParticleUplinkCannonUpdateModuleData,
};
pub use point_defense_laser_update::{
    PointDefenseLaserUpdate, PointDefenseLaserUpdateFactory, PointDefenseLaserUpdateModule,
    PointDefenseLaserUpdateModuleData,
};
pub use projectile_stream_update::{
    ProjectileStreamUpdate, ProjectileStreamUpdateFactory, ProjectileStreamUpdateModule,
    ProjectileStreamUpdateModuleData,
};
pub use prone_update::{ProneUpdate, ProneUpdateFactory, ProneUpdateInterface, ProneUpdateModule};
pub use radius_decal_update::{
    RadiusDecalUpdate, RadiusDecalUpdateFactory, RadiusDecalUpdateInterface,
    RadiusDecalUpdateModuleData,
};
pub use smart_bomb_target_homing_update::{
    SmartBombTargetHomingUpdate, SmartBombTargetHomingUpdateFactory,
    SmartBombTargetHomingUpdateInterface, SmartBombTargetHomingUpdateModule,
    SmartBombTargetHomingUpdateModuleData,
};
pub use spectre_gunship_deployment_update::{
    SpectreGunshipDeploymentUpdate, SpectreGunshipDeploymentUpdateFactory,
    SpectreGunshipDeploymentUpdateModuleData,
};
pub use spectre_gunship_update::{
    SpectreGunshipUpdate, SpectreGunshipUpdateFactory, SpectreGunshipUpdateModuleData,
};
pub use sticky_bomb_update::{
    StickyBombUpdate, StickyBombUpdateFactory, StickyBombUpdateModule, StickyBombUpdateModuleData,
};
pub use structure_topple_update::{
    StructureToppleUpdate, StructureToppleUpdateFactory, StructureToppleUpdateModuleData,
};
pub use wave_guide_update::{
    LeftoverWaveGuideAudio, WAVE_GUIDE_LOOPING_SOUND, WAVE_GUIDE_RANDOM_SPLASH_FREQUENCY,
    WAVE_GUIDE_RANDOM_SPLASH_SOUND, WaveGuideUpdate, WaveGuideUpdateFactory,
    WaveGuideUpdateModuleData, leftover_play_wave_guide_audio_event,
    leftover_wave_guide_audio_from_template, leftover_wave_guide_splash_due,
    leftover_wave_guide_splash_roll,
};
pub use weapon_bonus_update::{
    WeaponBonusUpdate, WeaponBonusUpdateFactory, WeaponBonusUpdateModule,
    WeaponBonusUpdateModuleData,
};
