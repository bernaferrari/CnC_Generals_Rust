//! Object Update Modules (gutted shell; authored `*ModuleData` live in `generals_sim`/`game_engine`).
//!
//! All `*ModuleData` types are re-exported verbatim so their `TypeId` and INI
//! parsing stay identical. Heavyweight runtime structs are minimal zero-logic
//! no-op stubs matching every externally referenced type, enum, constant,
//! constructor, field, method, and trait implementation.

#![allow(ambiguous_glob_reexports)]

// ---------------------------------------------------------------------------
// Thin re-export shims (forwarded from `object::behavior` / `modules`)
// ---------------------------------------------------------------------------

pub mod assisted_targeting_update {
    pub use crate::object::behavior::assisted_targeting_update::*;
}

pub mod auto_deposit_update {
    pub use crate::object::behavior::auto_deposit_update::*;
}

pub mod auto_find_healing_update {
    pub use crate::object::behavior::auto_find_healing_update::*;
}

pub mod base_renerate_update {
    pub use crate::object::behavior::base_regenerate_update::{
        BaseRegenerateUpdate as BaseRenerateUpdate,
        BaseRegenerateUpdateModule as BaseRenerateUpdateModule,
        BaseRegenerateUpdateModuleData as BaseRenerateUpdateModuleData,
    };
}

pub mod checkpoint_update {
    pub use crate::object::behavior::checkpoint_update::*;
}

pub mod cleanup_hazard_update {
    pub use crate::object::behavior::cleanup_hazard_update::*;
}

pub mod demo_trap_update {
    pub use crate::object::behavior::demo_trap_update::*;
}

pub mod dynamic_geometry_info_update {
    pub use crate::object::behavior::dynamic_geometry_info_update::*;
}

pub mod dynamic_shroud_clearing_range_update {
    pub use crate::object::behavior::dynamic_shroud_clearing_range_update::*;
}

pub mod emp_update {
    pub use crate::object::behavior::emp_update::*;
}

pub mod enemy_near_update {
    pub use crate::object::behavior::enemy_near_update::*;
}

pub mod fire_ocl_after_weapon_cooldown_update {
    pub use crate::object::behavior::fire_ocl_after_weapon_cooldown_update::*;
}

pub mod firestorm_dynamic_geometry_info_update {
    pub use crate::object::behavior::firestorm_dynamic_geometry_info_update::*;
}

pub mod float_update {
    pub use crate::object::behavior::float_update::*;
}

pub mod height_die_update {
    pub use crate::object::behavior::height_die_update::*;
}

pub mod hijacker_update {
    pub use crate::object::behavior::hijacker_update::*;
}

pub mod horde_update {
    pub use crate::object::behavior::horde_update::*;
}

pub mod missile_launcher_building_update {
    pub use crate::object::behavior::missile_launcher_building_update::*;
}

pub mod mob_member_slaved_update {
    pub use crate::object::behavior::mob_member_slaved_update::*;
}

pub mod neutron_missile_slow_death_update {
    pub use crate::object::behavior::neutron_missile_slow_death_update::*;
}

pub mod particle_uplink_cannon_update {
    pub use crate::object::behavior::particle_uplink_cannon_update::*;
}

pub mod physics_update {
    pub use crate::object::behavior::physics_update::*;
}

pub mod pilot_find_vehicle_update {
    pub use crate::object::behavior::pilot_find_vehicle_update::*;
}

pub mod point_defense_laser_update {
    pub use crate::object::behavior::point_defense_laser_update::*;
}

pub mod power_plant_update {
    pub use crate::object::behavior::power_plant_update::*;
}

pub mod projectile_stream_update {
    pub use crate::object::behavior::projectile_stream_update::*;
}

pub mod prone_update {
    pub use crate::object::behavior::prone_update::*;
}

pub mod radius_decal_update {
    pub use crate::object::behavior::radius_decal_update::*;
}

pub mod smart_bomb_target_homing_update {
    pub use crate::object::behavior::smart_bomb_target_homing_update::*;
}

pub mod special_ability_update {
    pub use crate::object::behavior::special_ability_update::*;
}

pub mod special_power_update_module {
    pub use super::special_power_update::{SpecialPowerCommandOption, SpecialPowerUpdateModule, SpecialPowerUpdateModuleData};
}

pub mod spectre_gunship_deployment_update {
    pub use crate::object::behavior::spectre_gunship_deployment_update::*;
}

pub mod spectre_gunship_update {
    pub use crate::object::behavior::spectre_gunship_update::*;
}

pub mod sticky_bomb_update {
    pub use crate::object::behavior::sticky_bomb_update::*;
}

pub mod structure_collapse_update {
    pub use crate::object::behavior::structure_collapse_update::*;
}

pub mod structure_topple_update {
    pub use crate::object::behavior::structure_topple_update::*;
}

pub mod tensile_formation_update {
    pub use crate::object::behavior::tensile_formation_update::*;
}

pub mod topple_update {
    pub use crate::object::behavior::topple_update::*;
}

pub mod update_module {
    pub use crate::modules::{
        BehaviorModule, BehaviorModuleInterface, UPDATE_SLEEP_FOREVER, UPDATE_SLEEP_NONE,
        UpdateModuleInterface, UpdateSleepTime,
    };
}

pub mod wave_guide_update {
    pub use crate::object::behavior::wave_guide_update::*;
}

pub mod weapon_bonus_update {
    pub use crate::object::behavior::weapon_bonus_update::*;
}

pub mod production_exit_update {
    pub mod default_production_exit_update {
        pub use crate::object::behavior::default_production_exit_behavior::{
            DefaultProductionExitBehavior as DefaultProductionExitUpdate,
            DefaultProductionExitBehaviorModule as DefaultProductionExitUpdateModule,
            DefaultProductionExitModuleData as DefaultProductionExitUpdateModuleData,
        };
    }

    pub mod queue_production_exit_update {
        pub use crate::object::behavior::queue_production_exit_behavior::{QueueProductionExitBehavior as QueueProductionExitUpdate, QueueProductionExitModuleData as QueueProductionExitUpdateModuleData};
    }

    pub mod spawn_point_production_exit_update {
        pub use crate::object::behavior::spawn_point_production_exit_behavior::{
            SpawnPointProductionExitBehavior as SpawnPointProductionExitUpdate,
            SpawnPointProductionExitBehaviorModule as SpawnPointProductionExitUpdateModule,
            SpawnPointProductionExitModuleData as SpawnPointProductionExitUpdateModuleData,
        };
    }

    pub mod supply_center_production_exit_update {
        pub use crate::object::behavior::supply_center_production_exit_behavior::{
            SupplyCenterProductionExitBehavior as SupplyCenterProductionExitUpdate,
            SupplyCenterProductionExitBehaviorModule as SupplyCenterProductionExitUpdateModule,
            SupplyCenterProductionExitModuleData as SupplyCenterProductionExitUpdateModuleData,
        };
    }

    pub use default_production_exit_update::*;
    pub use queue_production_exit_update::*;
    pub use spawn_point_production_exit_update::*;
    pub use supply_center_production_exit_update::*;
}

// ---------------------------------------------------------------------------
// Gutted runtime modules (real `*ModuleData` re-exports + zero-logic stubs)
// ---------------------------------------------------------------------------

pub mod ai_update_interface {
    use std::any::Any;
    use std::sync::{Arc, Mutex};

    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    use crate::common::Real;

    pub const MAX_WAYPOINTS: usize = 16;
    pub const MAX_TURRETS: usize = 2;

    pub use game_engine::common::thing::ai_update_data::{
        AI_UPDATE_FIELDS, AIUpdateModuleData, AUTO_ACQUIRE_IDLE,
        AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS, AUTO_ACQUIRE_IDLE_NO,
        AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING, AUTO_ACQUIRE_IDLE_STEALTHED, TurretAIData,
    };

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    #[repr(u8)]
    pub enum LocoGoalType {
        #[default]
        None = 0,
        PositionOnPath = 1,
        PositionExplicit = 2,
        Angle = 3,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    #[repr(u8)]
    pub enum GuardTargetType {
        Location = 0,
        Object = 1,
        Area = 2,
        #[default]
        None_ = 3,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    #[repr(u8)]
    pub enum GuardMode {
        #[default]
        Normal = 0,
        GuardNormal = 1,
    }

    #[derive(Debug)]
    pub struct AIUpdateInterfaceModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
        runtime_ai: Option<Arc<Mutex<dyn crate::modules::AIUpdateInterface>>>,
        next_call_frame_and_phase: u32,
    }

    impl AIUpdateInterfaceModule {

        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            Self {
                module_name_key,
                data,
                runtime_ai: None,
                next_call_frame_and_phase: 0,
            }
        }

        #[cfg(test)]
        pub(crate) fn runtime_ai_for_test(
            &self,
        ) -> Option<&Arc<Mutex<dyn crate::modules::AIUpdateInterface>>> {
            self.runtime_ai.as_ref()
        }

        pub fn set_runtime_ai(
            &mut self,
            runtime_ai: Arc<Mutex<dyn crate::modules::AIUpdateInterface>>,
        ) {
            self.runtime_ai = Some(runtime_ai);
        }
    }

    impl Module for AIUpdateInterfaceModule {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }

        fn get_initial_wake_frame(&mut self) -> Option<u32> {
            Some(self.next_call_frame_and_phase >> 2)
        }

        fn record_scheduled_wake(
            &mut self,
            frame: u32,
            phase: game_engine::common::thing::update_module::SleepyUpdatePhase,
        ) {
            self.next_call_frame_and_phase = (frame.min(0x3fff_ffff) << 2) | phase as u32;
        }

        fn get_module_name_key(&self) -> NameKeyType {
            self.module_name_key
        }

        fn get_module_tag_name_key(&self) -> NameKeyType {
            self.data.read().get_module_tag_name_key()
        }

        fn get_module_data(&self) -> ModuleDataRead<'_> {
            ModuleDataRead::shared(&self.data)
        }
    }
}

pub mod bone_fx_update {
    use std::any::Any;

    use crate::common::{AsciiString, BodyDamageType, ObjectID};
    use crate::modules::{BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime};
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::{
        BoneFxControlInterface, Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use generals_sim::object::bone_fx::{BONE_FX_UPDATE_FIELDS, BoneFXUpdateModuleData};

    #[derive(Debug, Clone)]
    pub struct BoneFXUpdate {
        module_data: ModuleDataHandle,
    }

    impl BoneFXUpdate {
        pub fn new(_object_id: ObjectID, module_data: ModuleDataHandle) -> Self {
            Self { module_data }
        }

        pub fn change_body_damage_state(
            &mut self,
            _old_state: BodyDamageType,
            _new_state: BodyDamageType,
        ) {
        }

    }

    impl UpdateModuleInterface for BoneFXUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    impl BehaviorModuleInterface for BoneFXUpdate {
        fn get_module_name(&self) -> &'static str {
            "BoneFXUpdate"
        }

        fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
            Some(self)
        }

        fn get_bone_fx_control_interface(&mut self) -> Option<&mut dyn BoneFxControlInterface> {
            Some(self)
        }
    }

    impl BoneFxControlInterface for BoneFXUpdate {
        fn change_body_damage_state(&mut self, _old_state: u32, _new_state: u32) {}

        fn stop_all_bone_fx(&mut self) {}
    }

    pub struct BoneFXUpdateModule {
        behavior: BoneFXUpdate,
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
    }

    impl BoneFXUpdateModule {
        pub fn new(
            mut behavior: BoneFXUpdate,
            module_name: &AsciiString,
            module_data: ModuleDataHandle,
        ) -> Self {
            let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
            behavior.module_data = module_data.clone();
            Self {
                behavior,
                module_name_key,
                module_data,
            }
        }

        pub fn behavior_mut(&mut self) -> &mut BoneFXUpdate {
            &mut self.behavior
        }
    }

    impl Module for BoneFXUpdateModule {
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

        fn get_bone_fx_control_interface(&mut self) -> Option<&mut dyn BoneFxControlInterface> {
            Some(self)
        }

        fn get_update_module_interface(
            &mut self,
        ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface>
        {
            Some(self.behavior_mut())
        }
    }

    impl BoneFxControlInterface for BoneFXUpdateModule {
        fn change_body_damage_state(&mut self, _old_state: u32, _new_state: u32) {}

        fn stop_all_bone_fx(&mut self) {}
    }
}

pub mod command_button_hunt_update {
    use std::any::Any;

    use crate::common::{AsciiString, ObjectID, UnsignedInt};
    use crate::modules::{BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime};
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::{
        CommandButtonHuntControlInterface, Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use generals_sim::object::misc_update_data::CommandButtonHuntUpdateModuleData;

    #[derive(Debug)]
    pub struct CommandButtonHuntUpdate {
        module_data: ModuleDataHandle,
        next_call_frame_and_phase: UnsignedInt,
    }

    impl CommandButtonHuntUpdate {
        pub fn new(_object_id: ObjectID, module_data: ModuleDataHandle) -> Self {
            Self {
                module_data,
                next_call_frame_and_phase: UpdateSleepTime::Forever.to_u32(),
            }
        }

        pub fn on_object_created(&mut self) {}

        pub fn set_command_button(&mut self, _button_name: String) {}

        pub fn update(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    impl UpdateModuleInterface for CommandButtonHuntUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    impl BehaviorModuleInterface for CommandButtonHuntUpdate {
        fn get_module_name(&self) -> &'static str {
            "CommandButtonHuntUpdate"
        }

        fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
            Some(self)
        }
    }

    pub struct CommandButtonHuntUpdateModule {
        behavior: CommandButtonHuntUpdate,
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
    }

    impl CommandButtonHuntUpdateModule {
        pub fn initial_wake_frame(&self) -> UnsignedInt {
            self.behavior.next_call_frame_and_phase
        }

        pub fn new(
            mut behavior: CommandButtonHuntUpdate,
            module_name: &AsciiString,
            module_data: ModuleDataHandle,
        ) -> Self {
            let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
            behavior.module_data = module_data.clone();
            Self {
                behavior,
                module_name_key,
                module_data,
            }
        }

        pub fn behavior_mut(&mut self) -> &mut CommandButtonHuntUpdate {
            &mut self.behavior
        }
    }

    impl Module for CommandButtonHuntUpdateModule {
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

        fn get_command_button_hunt_control_interface(
            &mut self,
        ) -> Option<&mut dyn CommandButtonHuntControlInterface> {
            Some(self)
        }

        fn get_update_module_interface(
            &mut self,
        ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface>
        {
            Some(self.behavior_mut())
        }

        fn get_initial_wake_frame(&mut self) -> Option<u32> {
            Some(self.initial_wake_frame())
        }
    }

    impl CommandButtonHuntControlInterface for CommandButtonHuntUpdateModule {
        fn set_command_button(&mut self, _button_name: String) {}
    }
}

pub mod fire_spread_update {
    use std::any::Any;

    use crate::prelude::*;
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::{
        FireSpreadControlInterface, Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };
    use generals_sim::fire_spread::FireSpreadUpdateModuleData;

    #[derive(Debug, Clone)]
    pub struct FireSpreadUpdate {
        module_data: ModuleDataHandle,
        next_call_frame_and_phase: UnsignedInt,
    }

    impl FireSpreadUpdate {
        pub fn new(_thing: ThingId, module_data: FireSpreadUpdateModuleData) -> Self {
            Self {
                module_data: ModuleDataHandle::new(module_data),
                next_call_frame_and_phase: UpdateSleepTime::Forever.to_u32(),
            }
        }

        pub fn with_module_data(_thing: ThingId, module_data: ModuleDataHandle) -> Self {
            Self {
                module_data,
                next_call_frame_and_phase: UpdateSleepTime::Forever.to_u32(),
            }
        }

        pub fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }

        pub fn record_scheduled_wake(
            &mut self,
            frame: u32,
            phase: crate::modules::SleepyUpdatePhase,
        ) {
            self.next_call_frame_and_phase = (frame.min(0x3fff_ffff) << 2) | phase as u32;
        }
    }

    impl game_engine::common::thing::update_module::UpdateModuleInterface for FireSpreadUpdate {
        fn update_simple(&mut self) -> game_engine::common::thing::update_module::UpdateSleepTime {
            UpdateSleepTime::Forever
        }

        fn update_scheduled(
            &mut self,
            _context: &mut dyn game_engine::common::thing::update_module::UpdateScheduleContext,
        ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
            Ok(UpdateSleepTime::Forever)
        }
    }

    pub struct FireSpreadUpdateModule {
        behavior: FireSpreadUpdate,
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
    }

    impl FireSpreadUpdateModule {
        pub fn new(
            mut behavior: FireSpreadUpdate,
            module_name: &AsciiString,
            module_data: ModuleDataHandle,
        ) -> Self {
            let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
            behavior.module_data = module_data.clone();
            Self {
                behavior,
                module_name_key,
                module_data,
            }
        }

        pub fn behavior_mut(&mut self) -> &mut FireSpreadUpdate {
            &mut self.behavior
        }
    }

    impl Module for FireSpreadUpdateModule {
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

        fn get_fire_spread_control_interface(
            &mut self,
        ) -> Option<&mut dyn FireSpreadControlInterface> {
            Some(self)
        }

        fn get_update_module_interface(
            &mut self,
        ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface>
        {
            Some(&mut self.behavior)
        }

        fn get_initial_wake_frame(&mut self) -> Option<u32> {
            Some(self.behavior.next_call_frame_and_phase >> 2)
        }

        fn record_scheduled_wake(
            &mut self,
            frame: u32,
            phase: crate::modules::SleepyUpdatePhase,
        ) {
            self.behavior.record_scheduled_wake(frame, phase);
        }
    }

    impl FireSpreadControlInterface for FireSpreadUpdateModule {
        fn wake_delay_if_aflame(&mut self, _is_aflame: bool) -> Option<u32> {
            None
        }

        fn wake_delay_if_aflame_with_random(
            &mut self,
            _is_aflame: bool,
            _random: &mut dyn game_engine::common::common_services::LogicRandom,
        ) -> Result<Option<u32>, String> {
            Ok(None)
        }
    }
}

pub mod helicopter_slow_death_update {
    use crate::prelude::*;

    pub use generals_sim::object::misc_update_data::HelicopterSlowDeathUpdateModuleData;

    #[derive(Debug, Clone, Default)]
    pub struct HelicopterSlowDeathUpdate;

    impl HelicopterSlowDeathUpdate {
        pub fn new(
            _thing: ThingId,
            _module_data: HelicopterSlowDeathUpdateModuleData,
            _ctx: &GameLogicContext<'_>,
        ) -> Self {
            Self
        }

        pub fn update(&mut self, _ctx: &mut UpdateContext<'_>) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
}

pub mod missile_ai_update {
    use std::sync::{Arc, RwLock, Weak};

    use crate::GameLogicResult;
    use crate::common::{Coord3D, INVALID_ID, ObjectID, Real, UnsignedInt};
    use crate::modules::{
        BehaviorModuleInterface, ProjectileUpdateInterface, UPDATE_SLEEP_FOREVER,
        UpdateModuleInterface, UpdateSleepTime,
    };
    use crate::object::Object;
    use crate::weapon::{WeaponSlotType, WeaponTemplate};
    use game_engine::common::ini::ini_particle_sys::ParticleSystemTemplate;
    use game_engine::common::thing::module::ModuleDataHandle;

    pub use generals_sim::object::missile_ai_update::MissileAIUpdateModuleData;

    #[derive(Debug, Clone, Default)]
    pub struct MissileAIUpdate;

    impl MissileAIUpdate {
        pub fn new(_data: ModuleDataHandle, _current_frame: UnsignedInt) -> Self {
            Self
        }

        pub fn projectile_handle_collision(&mut self, _other: Option<ObjectID>) -> bool {
            false
        }

        pub fn update(
            &mut self,
            _current_frame: UnsignedInt,
            _current_pos: Coord3D,
        ) -> GameLogicResult<()> {
            Ok(())
        }

        pub fn set_frames_till_countermeasure_diversion_occurs(
            &mut self,
            _frames: UnsignedInt,
            _current_frame: UnsignedInt,
        ) {
        }

        pub fn projectile_now_jammed(&mut self) {}

        pub fn projectile_get_launcher_id(&self) -> ObjectID {
            INVALID_ID
        }
    }

    pub struct MissileAIUpdateBehavior {
        update: MissileAIUpdate,
    }

    impl MissileAIUpdateBehavior {
        pub fn new(
            _object: Arc<RwLock<Object>>,
            module_data: ModuleDataHandle,
        ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
            if !module_data.is::<MissileAIUpdateModuleData>() {
                return Err("Invalid MissileAIUpdateModuleData".into());
            }
            Ok(Self {
                update: MissileAIUpdate::new(module_data, 0),
            })
        }

        pub fn update_mut(&mut self) -> &mut MissileAIUpdate {
            &mut self.update
        }

        pub fn set_frames_till_countermeasure_diversion_occurs(
            &mut self,
            _frames: UnsignedInt,
            _current_frame: UnsignedInt,
        ) {
        }

    }

    impl UpdateModuleInterface for MissileAIUpdateBehavior {
        fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
            Ok(UPDATE_SLEEP_FOREVER)
        }
    }

    impl ProjectileUpdateInterface for MissileAIUpdateBehavior {
        fn projectile_update(&mut self, _object_id: ObjectID, _delta_time: Real) {}

        fn projectile_get_launcher_id(&self) -> ObjectID {
            INVALID_ID
        }

        fn projectile_now_jammed(&mut self) {}

        fn set_frames_till_countermeasure_diversion_occurs(
            &mut self,
            _frames: UnsignedInt,
            _current_frame: UnsignedInt,
        ) {
        }
    }

    impl BehaviorModuleInterface for MissileAIUpdateBehavior {
        fn get_module_name(&self) -> &'static str {
            "MissileAIUpdate"
        }

        fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
            Some(self)
        }

        fn get_projectile_update_interface(&mut self) -> Option<&mut dyn ProjectileUpdateInterface> {
            Some(self)
        }
    }

}

pub mod neutron_missile_update {
    use std::any::Any;
    use std::sync::Arc;

    use crate::prelude::*;
    use game_engine::common::ini::INI;
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::{
        Module, ModuleData as EngineModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType,
        Object as ModuleObject, Thing as ModuleThing,
    };
    use log::warn;

    pub use generals_sim::object::neutron_missile_update::NeutronMissileUpdateModuleData;

    #[derive(Debug, Clone)]
    pub struct NeutronMissileUpdate {
        module_data: ModuleDataHandle,
        module_name_key: NameKeyType,
    }

    impl NeutronMissileUpdate {
        pub fn new(
            _thing: ThingId,
            module_data: ModuleDataHandle,
            module_name: &AsciiString,
        ) -> Self {
            Self {
                module_data,
                module_name_key: NameKeyGenerator::name_to_key(module_name.as_str()),
            }
        }

        pub fn projectile_handle_collision(
            &mut self,
            _other: Option<ObjectId>,
            _ctx: &mut UpdateContext<'_>,
        ) -> bool {
            false
        }

        pub fn on_die(&mut self, _damage_info: &DamageInfo) {}

        pub fn update(&mut self, _ctx: &mut UpdateContext<'_>) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    impl Module for NeutronMissileUpdate {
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

    pub fn neutron_missile_update_data_factory(ini: Option<&mut INI>) -> Box<dyn EngineModuleData> {
        let mut data = NeutronMissileUpdateModuleData::default();
        if let Some(ini) = ini {
            if let Err(err) = data.parse_from_ini(ini) {
                warn!(
                    "Failed to parse NeutronMissileUpdate data at line {}: {}",
                    ini.get_line_num(),
                    err
                );
            }
        }
        Box::new(data)
    }

    pub fn neutron_missile_update_module_factory(
        thing: Arc<dyn ModuleThing>,
        module_data: ModuleDataHandle,
    ) -> Box<dyn Module> {
        assert!(
            module_data.is::<NeutronMissileUpdateModuleData>(),
            "NeutronMissileUpdateModuleData expected"
        );
        let object_id = thing
            .as_object()
            .map(ModuleObject::get_object_id)
            .unwrap_or(INVALID_OBJECT_ID);
        Box::new(NeutronMissileUpdate::new(
            object_id,
            module_data,
            &AsciiString::from("NeutronMissileUpdate"),
        ))
    }
}

pub mod ocl_update {
    use std::any::Any;
    use std::sync::Arc;

    use crate::common::{ObjectID, UnsignedInt};
    use crate::modules::{
        OCLUpdateInterface, UPDATE_SLEEP_FOREVER, UpdateModuleInterface, UpdateSleepTime,
    };
    use game_engine::common::ini::INI;
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::{
        Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType,
        Object as ModuleObject, OclUpdateControlInterface, Thing as ModuleThing,
    };
    use log::warn;

    pub use generals_sim::object::ocl_update::{FactionOCLInfo, OCLUpdateModuleData};

    #[derive(Debug, Clone)]
    pub struct OCLUpdate;

    impl OCLUpdate {
        pub fn new(_object_id: ObjectID, _module_data: ModuleDataHandle) -> Self {
            Self
        }

        pub fn tick(&mut self) -> UpdateSleepTime {
            UPDATE_SLEEP_FOREVER
        }

        pub fn reset_timer(&mut self) {}

        pub fn get_countdown_percent(&self) -> f32 {
            0.0
        }

        pub fn get_remaining_frames(&self) -> UnsignedInt {
            0
        }
    }

    impl UpdateModuleInterface for OCLUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UPDATE_SLEEP_FOREVER
        }
    }

    impl OCLUpdateInterface for OCLUpdate {
        fn reset_timer(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }

        fn get_remaining_frames(&self) -> Option<UnsignedInt> {
            Some(0)
        }

        fn get_countdown_percent(&self) -> Option<f32> {
            Some(0.0)
        }
    }

    pub struct OCLUpdateModule {
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
        update: OCLUpdate,
    }

    impl OCLUpdateModule {
        pub fn new(
            module_name_key: NameKeyType,
            module_data: ModuleDataHandle,
            owner_id: ObjectID,
        ) -> Self {
            let update = OCLUpdate::new(owner_id, module_data.clone());
            Self {
                module_name_key,
                module_data,
                update,
            }
        }

        pub fn update(&mut self) -> UpdateSleepTime {
            UPDATE_SLEEP_FOREVER
        }

        pub fn reset_timer(&mut self) {}

        pub fn remaining_frames(&mut self) -> UnsignedInt {
            0
        }

        pub fn countdown_percent(&mut self) -> f32 {
            0.0
        }
    }

    impl Module for OCLUpdateModule {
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

        fn get_ocl_update_control_interface(
            &mut self,
        ) -> Option<&mut dyn OclUpdateControlInterface> {
            Some(self)
        }

        fn get_update_module_interface(
            &mut self,
        ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface>
        {
            Some(&mut self.update)
        }

        fn get_sleepy_update_interface(
            &mut self,
        ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface>
        {
            Some(&mut self.update)
        }
    }

    impl OclUpdateControlInterface for OCLUpdateModule {
        fn reset_timer(&mut self) {}

        fn tick_ocl_update(&mut self) {}

        fn remaining_frames(&mut self) -> u32 {
            0
        }

        fn countdown_percent(&mut self) -> f32 {
            0.0
        }
    }

    pub fn ocl_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
        let mut data = OCLUpdateModuleData::default();
        if let Some(ini) = ini {
            if let Err(err) = data.parse_from_ini(ini) {
                warn!(
                    "Failed to parse OCLUpdate module data at line {}: {}",
                    ini.get_line_num(),
                    err
                );
            }
        }
        Box::new(data)
    }

    pub fn ocl_update_module_factory(
        thing: Arc<dyn ModuleThing>,
        module_data: ModuleDataHandle,
    ) -> Box<dyn Module> {
        assert!(
            module_data.is::<OCLUpdateModuleData>(),
            "OCLUpdateModuleData expected"
        );
        let owner_id = thing
            .as_object()
            .map(ModuleObject::get_object_id)
            .unwrap_or(crate::common::INVALID_ID);
        let module_name_key = NameKeyGenerator::name_to_key("OCLUpdate");
        Box::new(OCLUpdateModule::new(module_name_key, module_data, owner_id))
    }
}

pub mod production_update {
    use crate::prelude::*;

    pub use generals_sim::object::misc_update_data::{ProductionUpdateModuleData, QuantityModifier};

    pub type ProductionID = u32;
    pub const PRODUCTIONID_INVALID: ProductionID = 0;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ProductionType {
        Invalid,
        Unit,
        Upgrade,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum CanMakeType {
        Ok,
        QueueFull,
        ParkingPlacesFull,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ExitDoorType {
        NoneAvailable,
        NoneNeeded,
        Door(u32),
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum UpgradeStatus {
        InProduction,
        Complete,
    }

    #[derive(Debug, Clone)]
    pub struct ProductionEntry {
        pub production_type: ProductionType,
        pub object_to_produce: Option<ThingTemplateId>,
        pub upgrade_to_research: Option<UpgradeTemplateId>,
        pub production_id: ProductionID,
        pub percent_complete: f32,
        pub frames_under_construction: i32,
        pub production_quantity_total: i32,
        pub production_quantity_produced: i32,
        pub exit_door: ExitDoorType,
    }

    impl Default for ProductionEntry {
        fn default() -> Self {
            Self::new()
        }
    }

    impl ProductionEntry {
        pub fn new() -> Self {
            Self {
                production_type: ProductionType::Invalid,
                object_to_produce: None,
                upgrade_to_research: None,
                production_id: PRODUCTIONID_INVALID,
                percent_complete: 0.0,
                frames_under_construction: 0,
                production_quantity_total: 1,
                production_quantity_produced: 0,
                exit_door: ExitDoorType::NoneAvailable,
            }
        }

        pub fn one_production_successful(&mut self) {
            self.production_quantity_produced += 1;
        }
    }

    #[derive(Debug, Clone, Default)]
    pub struct ProductionUpdate;

    impl ProductionUpdate {
        pub fn new(_thing: ThingId, _module_data: ProductionUpdateModuleData) -> Self {
            Self
        }

        pub fn can_queue_create_unit(
            &self,
            _unit_type: &dyn ThingTemplate,
            _ctx: &UpdateContext<'_>,
        ) -> CanMakeType {
            CanMakeType::Ok
        }

        pub fn queue_upgrade(
            &mut self,
            _upgrade: &UpgradeTemplate,
            _ctx: &mut UpdateContext<'_>,
        ) -> bool {
            false
        }

        pub fn cancel_upgrade(&mut self, _upgrade: &UpgradeTemplate, _ctx: &mut UpdateContext<'_>) {}

        pub fn queue_create_unit(
            &mut self,
            _unit_type: &dyn ThingTemplate,
            _production_id: ProductionID,
            _ctx: &mut UpdateContext<'_>,
        ) -> bool {
            false
        }

        pub fn update(&mut self, _ctx: &mut UpdateContext<'_>) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }

        pub fn on_die(&mut self, _damage_info: &DamageInfo, _ctx: &mut UpdateContext<'_>) {}

        pub fn set_hold_door_open(
            &mut self,
            _exit_door: ExitDoorType,
            _hold_it: bool,
            _ctx: &UpdateContext<'_>,
        ) {
        }
    }
}

pub mod slaved_update {
    use std::any::Any;

    use crate::common::{AsciiString, ObjectID, Real};
    use crate::damage::DamageInfo;
    use crate::modules::{
        BehaviorModuleInterface, SlavedUpdateInterface, UpdateModuleInterface, UpdateSleepTime,
    };
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use generals_sim::object::slaved_update::SlavedUpdateModuleData;

    impl crate::common::types::ModuleData for SlavedUpdateModuleData {}

    #[derive(Debug)]
    pub struct SlavedUpdate {
        module_data: ModuleDataHandle,
    }

    impl SlavedUpdate {
        pub fn new(
            _object_id: ObjectID,
            module_data: ModuleDataHandle,
        ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
            Ok(Self { module_data })
        }
    }

    impl UpdateModuleInterface for SlavedUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    impl BehaviorModuleInterface for SlavedUpdate {
        fn get_module_name(&self) -> &'static str {
            "SlavedUpdate"
        }

        fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
            Some(self)
        }
    }

    impl SlavedUpdateInterface for SlavedUpdate {
        fn slaved_update(&mut self, _object_id: ObjectID, _delta_time: Real) {}

        fn slaver_id(&self) -> Option<ObjectID> {
            None
        }

        fn on_enslave(
            &mut self,
            _master_id: ObjectID,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }

        fn is_self_tasking(&self) -> bool {
            false
        }

        fn on_slaver_die(
            &mut self,
            _damage_info: Option<&DamageInfo>,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }

        fn on_slaver_damage(
            &mut self,
            _damage_info: &mut DamageInfo,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
    }

    pub struct SlavedUpdateModule {
        behavior: SlavedUpdate,
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
    }

    impl SlavedUpdateModule {
        pub fn new(
            mut behavior: SlavedUpdate,
            module_name: &AsciiString,
            module_data: ModuleDataHandle,
        ) -> Self {
            let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
            behavior.module_data = module_data.clone();
            Self {
                behavior,
                module_name_key,
                module_data,
            }
        }

        pub fn behavior_mut(&mut self) -> &mut SlavedUpdate {
            &mut self.behavior
        }
    }

    impl Module for SlavedUpdateModule {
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

        fn get_update_module_interface(
            &mut self,
        ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface>
        {
            Some(self.behavior_mut())
        }
    }
}

pub mod special_power_update {
    use std::any::Any;
    use std::sync::{RwLock, Weak};

    use crate::common::science::{SCIENCE_INVALID, ScienceType};
    use crate::common::{Coord3D, ObjectID};
    use crate::modules::{
        BehaviorModuleInterface, SpecialPowerUpdateInterface, UPDATE_SLEEP_FOREVER,
        UpdateModuleInterface, UpdateSleepTime,
    };
    use crate::object::Object as GameObject;
    use crate::object::special_power_module::Waypoint;
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use generals_game_domain::command_options::SpecialPowerCommandOption;
    pub use generals_sim::object::special_power_update::SpecialPowerUpdateModuleData;

    #[derive(Debug, Clone)]
    pub struct SpecialPowerUpdateModule {
        owner_object_id: u32,
        module_data: ModuleDataHandle,
    }

    impl SpecialPowerUpdateModule {
        pub fn new(owner_object_id: u32, _object: Weak<RwLock<GameObject>>) -> Self {
            Self {
                owner_object_id,
                module_data: ModuleDataHandle::new(SpecialPowerUpdateModuleData::default()),
            }
        }

        pub fn does_special_power_update_pass_science_test(&self) -> bool {
            true
        }

        pub fn get_extra_required_science(&self) -> ScienceType {
            SCIENCE_INVALID
        }

        pub fn load_post_process(&mut self) {}
    }

    impl SpecialPowerUpdateInterface for SpecialPowerUpdateModule {
        fn does_special_power_update_pass_science_test(&self) -> bool {
            true
        }

        fn get_extra_required_science(&self) -> ScienceType {
            SCIENCE_INVALID
        }

        fn initiate_intent_to_do_special_power(
            &mut self,
            _special_power_template: &crate::object::SpecialPowerTemplate,
            _target_obj: Option<ObjectID>,
            _target_pos: Option<&Coord3D>,
            _waypoint: Option<&Waypoint>,
            _command_options: SpecialPowerCommandOption,
        ) -> bool {
            false
        }

        fn is_special_ability(&self) -> bool {
            false
        }

        fn is_special_power(&self) -> bool {
            true
        }

        fn is_active(&self) -> bool {
            false
        }

        fn get_command_option(&self) -> SpecialPowerCommandOption {
            SpecialPowerCommandOption::NONE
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

    impl UpdateModuleInterface for SpecialPowerUpdateModule {
        fn update(
            &mut self,
        ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
            Ok(UPDATE_SLEEP_FOREVER)
        }
    }

    impl BehaviorModuleInterface for SpecialPowerUpdateModule {
        fn get_module_name(&self) -> &'static str {
            "SpecialPowerUpdateModule"
        }

        fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
            Some(self)
        }

        fn get_special_power_update_interface(
            &mut self,
        ) -> Option<&mut dyn SpecialPowerUpdateInterface> {
            Some(self)
        }
    }

    impl Module for SpecialPowerUpdateModule {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }

        fn get_module_name_key(&self) -> NameKeyType {
            NameKeyGenerator::name_to_key("SpecialPowerUpdate")
        }

        fn get_module_tag_name_key(&self) -> NameKeyType {
            self.module_data.read().get_module_tag_name_key()
        }

        fn get_module_data(&self) -> ModuleDataRead<'_> {
            ModuleDataRead::shared(&self.module_data)
        }
    }

}

pub mod spy_vision_update {
    use std::any::Any;
    use std::sync::{Arc, RwLock};

    use crate::common::*;
    use crate::modules::{BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime};
    use crate::player::Player;
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType, SpyVisionControlInterface,
    };

    pub use generals_sim::object::misc_update_data::SpyVisionUpdateModuleData;

    #[derive(Debug)]
    pub struct SpyVisionController;

    impl SpyVisionController {
        pub fn new(_data: ModuleDataHandle, _object_id: ObjectID) -> Self {
            Self
        }

        pub fn activate_spy_vision(&mut self, _duration: UnsignedInt) {}

        pub fn on_capture(
            &mut self,
            _old_owner: Option<&Arc<RwLock<Player>>>,
            _new_owner: Option<&Arc<RwLock<Player>>>,
        ) {
        }

        pub fn set_disabled_until_frame(&mut self, _frame: UnsignedInt) {}

        pub fn update(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    #[derive(Debug)]
    pub struct SpyVisionUpdate {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    }

    impl SpyVisionUpdate {
        pub fn new(
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
            _object_id: ObjectID,
        ) -> Self {
            Self {
                module_name_key,
                data,
            }
        }

        pub fn activate_spy_vision(&mut self, _duration: UnsignedInt) {}

        pub(crate) fn bind_update_proxy(&mut self, _proxy: crate::object::UpdateModulePtr) {}

        pub fn upgrade_implementation(&mut self) {}

        pub fn set_disabled_until_frame(&mut self, _frame: UnsignedInt) {}

        pub fn initial_wake_frame(&self) -> UnsignedInt {
            0x3fff_ffff
        }
    }

    impl Module for SpyVisionUpdate {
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
            self.data.read().get_module_tag_name_key()
        }

        fn get_module_data(&self) -> ModuleDataRead<'_> {
            ModuleDataRead::shared(&self.data)
        }
    }

    pub struct SpyVisionUpdateModule {
        behavior: SpyVisionUpdate,
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
    }

    impl SpyVisionUpdateModule {
        pub fn new(
            mut behavior: SpyVisionUpdate,
            module_name: &AsciiString,
            module_data: ModuleDataHandle,
        ) -> Self {
            let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
            behavior.data = module_data.clone();
            Self {
                behavior,
                module_name_key,
                module_data,
            }
        }

        pub fn behavior_mut(&mut self) -> &mut SpyVisionUpdate {
            &mut self.behavior
        }
    }

    impl Module for SpyVisionUpdateModule {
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

        fn get_spy_vision_control_interface(
            &mut self,
        ) -> Option<&mut dyn SpyVisionControlInterface> {
            Some(self.behavior_mut())
        }

        fn get_update_module_interface(
            &mut self,
        ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface>
        {
            Some(self.behavior_mut())
        }
    }

    impl UpdateModuleInterface for SpyVisionUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }

        fn update_scheduled(
            &mut self,
            _context: &mut dyn game_engine::common::thing::update_module::UpdateScheduleContext,
        ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
            Ok(UpdateSleepTime::Forever)
        }

        fn update(
            &mut self,
        ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
            Ok(UpdateSleepTime::Forever)
        }
    }

    impl BehaviorModuleInterface for SpyVisionUpdate {
        fn get_module_name(&self) -> &'static str {
            "SpyVisionUpdate"
        }

        fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
            Some(self)
        }

        fn get_spy_vision_update(
            &mut self,
        ) -> Option<&mut dyn crate::object::behavior::behavior_module::SpyVisionUpdate> {
            Some(self)
        }

        fn get_spy_vision_control_interface(
            &mut self,
        ) -> Option<&mut dyn SpyVisionControlInterface> {
            Some(self)
        }
    }

    impl crate::object::behavior::behavior_module::SpyVisionUpdate for SpyVisionUpdate {
        fn activate_spy_vision(&mut self, _duration: UnsignedInt) {}

        fn set_disabled_until_frame(
            &mut self,
            _frame: UnsignedInt,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
    }

    impl SpyVisionControlInterface for SpyVisionUpdate {
        fn set_disabled_until_frame(&mut self, _frame: u32) {}
    }
}

pub mod ai_update {
    pub mod assault_transport_ai_update {
        use crate::ai::AiCommandParams;
        use crate::common::ObjectID;
        use crate::modules::{AIUpdateInterface, AssaultTransportAIUpdateInterface};
        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
        };

        pub use generals_sim::object::ai_subclass_data::AssaultTransportAIUpdateModuleData;

        #[derive(Debug)]
        pub struct AssaultTransportAIUpdateModule {
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
        }

        impl AssaultTransportAIUpdateModule {
            pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
                Self {
                    module_name_key,
                    data,
                }
            }
        }

        impl Module for AssaultTransportAIUpdateModule {
            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.data)
            }
        }

        #[derive(Debug, Default)]
        pub struct AssaultTransportAIUpdate;

        impl AssaultTransportAIUpdate {
            pub fn new(_data: ModuleDataHandle, _owner_id: ObjectID) -> Self {
                Self
            }

            pub fn handle_command(&mut self, _command: &AiCommandParams) {}

            pub fn update(
                &mut self,
                _ai: &mut dyn AIUpdateInterface,
            ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
                Ok(())
            }
        }

        impl AssaultTransportAIUpdateInterface for AssaultTransportAIUpdate {
            fn begin_assault(&mut self, _designated_target: Option<ObjectID>) {}
        }
    }

    pub mod chinook_ai_update {
        use std::sync::{Arc, RwLock};

        use crate::ai::AiCommandParams;
        use crate::ai::states::AIStateMachineDriver;
        use crate::common::{CommandSourceType, Coord3D, ObjectID, Real};
        use crate::modules::ai_state_runtime::AiStateRuntime;
        use crate::modules::{AIUpdateInterface, SupplyTruckAIInterface};
        use crate::object::Object;
        use crate::object::production::AIFreeToExitType;
        use crate::object::unit::UnitAiStateLoan;
        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
        };

        pub use generals_sim::object::ai_subclass_data::ChinookAIUpdateModuleData;

        #[derive(Debug, Default)]
        pub struct ChinookAIUpdate;

        impl ChinookAIUpdate {
            pub fn new(_data: ModuleDataHandle, _object_id: ObjectID, _player_index: i32) -> Self {
                Self
            }

            pub fn record_original_position(&mut self, _pos: Coord3D) {}

            pub fn is_doing_combat_drop(&self) -> bool {
                false
            }

            pub fn handle_command(
                &mut self,
                _params: &AiCommandParams,
                _ai: &mut dyn AIUpdateInterface,
            ) -> bool {
                false
            }

            pub fn private_idle(&mut self, _cmd_source: CommandSourceType) {}

            pub fn private_attack_object(
                &self,
                _victim_id: ObjectID,
                _max_shots_to_fire: i32,
                _cmd_source: CommandSourceType,
            ) {
            }

            pub fn is_idle(&self) -> bool {
                true
            }

            pub fn is_currently_ferrying_supplies(&self) -> bool {
                false
            }

            pub fn is_available_for_supplying(&self) -> bool {
                false
            }

            pub fn is_allowed_to_adjust_destination(&self) -> bool {
                true
            }

            pub fn get_ai_free_to_exit(&self, _exiter: &Object) -> AIFreeToExitType {
                AIFreeToExitType::FreeToExit
            }

            pub fn get_upgraded_supply_boost(&self) -> u32 {
                0
            }

            pub fn update(
                &mut self,
                _ai: &mut dyn AIUpdateInterface,
            ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
                Ok(())
            }
        }

        impl SupplyTruckAIInterface for ChinookAIUpdate {
            fn get_supplies_count(&self) -> Result<i32, Box<dyn std::error::Error + Send + Sync>> {
                Ok(0)
            }

            fn get_number_boxes(&self) -> i32 {
                0
            }

            fn get_action_delay_for_dock(
                &self,
                _dock_id: ObjectID,
            ) -> Result<u32, Box<dyn std::error::Error + Send + Sync>> {
                Ok(0)
            }

            fn set_force_wanting_state(&mut self, _enabled: bool) {}

            fn is_forced_into_wanting_state(&self) -> bool {
                false
            }

            fn set_force_busy_state(&mut self, _enabled: bool) {}

            fn is_forced_into_busy_state(&self) -> bool {
                false
            }

            fn get_preferred_dock_id(&self) -> Option<ObjectID> {
                None
            }

            fn get_warehouse_scan_distance(&self, _is_ai_player: bool) -> Option<Real> {
                Some(0.0)
            }

            fn is_available_for_supplying(&self) -> bool {
                false
            }

            fn is_currently_ferrying_supplies(&self) -> bool {
                false
            }

            fn lose_one_box(&mut self) -> bool {
                false
            }

            fn gain_one_box(&mut self, _remaining_stock: i32) -> bool {
                false
            }

            fn get_upgraded_supply_boost(&self) -> u32 {
                0
            }
        }

        #[derive(Debug)]
        pub struct ChinookAIUpdateModule {
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
        }

        impl ChinookAIUpdateModule {
            pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
                Self {
                    module_name_key,
                    data,
                }
            }
        }

        impl Module for ChinookAIUpdateModule {
            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.data)
            }
        }
    }

    pub mod deliver_payload_data {
        use std::sync::Arc;

        use crate::effects::FXList;
        use crate::weapon::WeaponTemplate;

        pub type DeliverPayloadData =
            generals_sim::object_creation_list::DeliverPayloadData<FXList, Arc<WeaponTemplate>>;
    }

    pub mod deliver_payload_ai_update {
        use crate::common::{Bool, Coord3D, ObjectID};
        use crate::modules::{AIUpdateInterface, DeliverPayloadAIUpdateInterface};
        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
        };

        pub use game_engine::common::thing::deliver_payload_ai_data::DeliverPayloadAIUpdateModuleData;

        #[derive(Debug)]
        pub struct DeliverPayloadAIUpdateModule {
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
        }

        impl DeliverPayloadAIUpdateModule {
            pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
                Self {
                    module_name_key,
                    data,
                }
            }
        }

        impl Module for DeliverPayloadAIUpdateModule {
            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.data)
            }
        }

        #[derive(Debug, Default)]
        pub struct DeliverPayloadAIUpdate;

        impl DeliverPayloadAIUpdate {
            pub fn new(_module_data: ModuleDataHandle, _owner_id: ObjectID) -> Self {
                Self
            }

            pub fn update(
                &mut self,
                _ai: &mut dyn AIUpdateInterface,
            ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
                Ok(())
            }

            pub fn is_delivering_payload(&self) -> bool {
                false
            }

            pub fn get_target_pos(&self) -> &Coord3D {
                &Coord3D::ZERO
            }

            pub fn get_move_to_pos(&self) -> &Coord3D {
                &Coord3D::ZERO
            }

            pub fn is_allowed_to_respond_to_ai_commands(&self) -> bool {
                true
            }

        }

        impl DeliverPayloadAIUpdateInterface for DeliverPayloadAIUpdate {
            fn get_target_pos(&self) -> &Coord3D {
                &Coord3D::ZERO
            }

            fn get_move_to_pos(&self) -> &Coord3D {
                &Coord3D::ZERO
            }

            fn is_delivering_payload(&self) -> Bool {
                false
            }

            fn is_allowed_to_respond_to_ai_commands(&self) -> Bool {
                true
            }
        }
    }

    pub mod deploy_style_ai_update {
        use crate::common::ObjectID;
        use crate::modules::AIUpdateInterface;
        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
        };

        pub use generals_sim::object::ai_subclass_data::DeployStyleAIUpdateModuleData;

        #[derive(Debug)]
        pub struct DeployStyleAIUpdateModule {
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
        }

        impl DeployStyleAIUpdateModule {
            pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
                Self {
                    module_name_key,
                    data,
                }
            }
        }

        impl Module for DeployStyleAIUpdateModule {
            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.data)
            }
        }

        #[derive(Debug, Default)]
        pub struct DeployStyleAIUpdate;

        impl DeployStyleAIUpdate {
            pub(crate) fn bind_audio(&mut self, _audio: Option<crate::helpers::TheAudio>) {}

            pub fn new(_data: ModuleDataHandle, _owner_id: ObjectID) -> Self {
                Self
            }

            pub fn update(
                &mut self,
                _ai: &mut dyn AIUpdateInterface,
            ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
                Ok(())
            }
        }
    }

    pub mod dozer_ai_update {
        use std::any::Any;
        use std::sync::{Arc, Mutex, RwLock};

        use crate::common::{CommandSourceType, Coord3D, INVALID_ID, ObjectID, Real};
        use crate::helpers::{FindPositionOptions, TheAudio};
        use crate::modules::AIUpdateInterface;
        use crate::object::Object;
        use crate::state_machine::StateReturnType;
        use game_engine::common::audio::AudioEventRts;
        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
        };
        use generals_sim::dozer::DOZER_NUM_TASKS;

        pub use game_engine::common::thing::builder_ai_data::DozerAIUpdateModuleData;
        pub use generals_sim::dozer::{
            DozerBuildSubTask, DozerDockPoint, DozerDockPointInfo, DozerTask,
        };

        pub mod owned_state {
            use super::{Coord3D, DozerTask, ObjectID};

            #[cfg(test)]
            #[derive(Debug, Clone, Copy, PartialEq)]
            pub(crate) struct DozerOwnedObservation {
                pub primary: u32,
                pub action: u32,
                pub goal: ObjectID,
                pub position: Coord3D,
                pub current_task: DozerTask,
                pub idle_marked: bool,
                pub enter_frame: Option<u32>,
            }
        }

        #[cfg(test)]
        pub mod construction_callback_tests {
            use std::sync::{Arc, RwLock};

            use crate::object::Object;

            pub(crate) fn complete_dozer_for_test(
                _builder: &Arc<RwLock<Object>>,
                _structure: &Arc<RwLock<Object>>,
                _rebuild: bool,
            ) {
            }
        }

        #[derive(Debug, Default)]
        pub struct DozerAIUpdate;

        impl DozerAIUpdate {
            pub(crate) fn bind_audio(&mut self, _audio: Option<TheAudio>) {}

            pub fn new(_data: ModuleDataHandle, _object_id: ObjectID) -> Self {
                Self
            }

            pub fn get_current_task(&self) -> DozerTask {
                DozerTask::Invalid
            }

            pub fn is_task_pending(&self, _task: DozerTask) -> bool {
                false
            }

            pub fn is_any_task_pending(&self) -> bool {
                false
            }

            pub fn cancel_task(&mut self, _task: DozerTask) {}

            pub(crate) fn cancel_task_bookkeeping_owned(
                &mut self,
                _task: DozerTask,
            ) -> Result<(), String> {
                Ok(())
            }

            pub(crate) fn finish_cancelled_task_on_idle_owned(
                &mut self,
                _task: DozerTask,
            ) -> Result<(), String> {
                Ok(())
            }

            pub fn on_delete(&mut self) {}

            pub fn set_build_task(
                &mut self,
                _building_id: ObjectID,
                _total_build_frames: u32,
                _max_health: f32,
                _is_rebuild: bool,
                _owner_airborne: bool,
            ) {
            }

            pub fn start_building_sound(
                &mut self,
                _sound: &AudioEventRts,
                _construction_site_id: ObjectID,
            ) {
            }

            pub fn finish_building_sound(&mut self) {}

            pub fn update(&mut self) -> StateReturnType {
                StateReturnType::Continue
            }

            pub(crate) fn update_with_ai(
                &mut self,
                _parent: &mut dyn AIUpdateInterface,
                _owner: Option<&Arc<RwLock<Object>>>,
            ) -> StateReturnType {
                StateReturnType::Continue
            }

            pub fn find_good_build_or_repair_position(
                _me: &Object,
                _target: &Object,
                _position_out: &mut Coord3D,
            ) -> bool {
                false
            }

            #[cfg(test)]
            pub(crate) fn owned_state_observation_for_test(
                &self,
            ) -> owned_state::DozerOwnedObservation {
                owned_state::DozerOwnedObservation {
                    primary: 0,
                    action: 0,
                    goal: INVALID_ID,
                    position: Coord3D::ZERO,
                    current_task: DozerTask::Invalid,
                    idle_marked: false,
                    enter_frame: None,
                }
            }

            pub(crate) fn finish_cancelled_task_with_world(
                &mut self,
                _task: DozerTask,
                _world: &mut dyn crate::modules::ai_world::AiWorld,
            ) -> Result<(), String> {
                Ok(())
            }

            pub(crate) fn validate_owned_snapshot(&self) -> Result<(), String> {
                Ok(())
            }
        }

        impl crate::modules::DozerAIUpdateInterface for DozerAIUpdate {
            fn admit_placed_build(
                &mut self,
                _scaffold: &Object,
                _dock: Coord3D,
                _total_build_frames: u32,
                _max_health: f32,
                _frame: u32,
            ) -> Result<(), String> {
                Ok(())
            }

            fn active_build_target(&self) -> Option<ObjectID> {
                None
            }

            #[cfg(test)]
            fn owned_state_observation_for_test(
                &self,
            ) -> Option<owned_state::DozerOwnedObservation> {
                Some(DozerAIUpdate::owned_state_observation_for_test(self))
            }

            #[cfg(test)]
            fn construction_move_for_test(&self) -> Option<(Coord3D, bool)> {
                None
            }

            #[cfg(test)]
            fn build_dock_sub_task_for_test(&self) -> DozerBuildSubTask {
                DozerBuildSubTask::SelectBuildDockLocation
            }

            #[cfg(test)]
            fn build_end_dock_for_test(&self) -> Option<Coord3D> {
                None
            }

            fn validate_owned_snapshot(&self) -> Result<(), String> {
                Ok(())
            }

            fn finish_cancelled_task_with_world(
                &mut self,
                _task: DozerTask,
                _world: &mut dyn crate::modules::ai_world::AiWorld,
            ) -> Result<(), String> {
                Ok(())
            }

            fn set_build_task(
                &mut self,
                _building_id: ObjectID,
                _total_build_frames: u32,
                _max_health: f32,
                _is_rebuild: bool,
                _owner_airborne: bool,
            ) {
            }

            fn cancel_task(&mut self, _task: DozerTask) {}

            fn supports_owned_task_cancel(&self) -> bool {
                false
            }

            fn cancel_task_bookkeeping_owned(&mut self, _task: DozerTask) -> Result<(), String> {
                Ok(())
            }

            fn finish_cancelled_task_on_idle_owned(
                &mut self,
                _task: DozerTask,
            ) -> Result<(), String> {
                Ok(())
            }

            fn get_current_task(&self) -> DozerTask {
                DozerTask::Invalid
            }

            fn is_task_pending(&self, _task: DozerTask) -> bool {
                false
            }

            fn is_any_task_pending(&self) -> bool {
                false
            }
        }

        #[derive(Debug)]
        pub struct DozerAIUpdateModule {
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
            inherited: crate::object::update::AIUpdateInterfaceModule,
        }

        impl DozerAIUpdateModule {
            pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
                let inherited = crate::object::update::AIUpdateInterfaceModule::new(
                    module_name_key,
                    data.clone(),
                );
                Self {
                    module_name_key,
                    data,
                    inherited,
                }
            }

            pub(crate) fn set_runtime_ai(
                &mut self,
                runtime: Arc<Mutex<dyn AIUpdateInterface>>,
            ) {
                self.inherited.set_runtime_ai(runtime);
            }

        }

        impl Module for DozerAIUpdateModule {
            fn as_any(&self) -> &dyn Any {
                self
            }

            fn as_any_mut(&mut self) -> &mut dyn Any {
                self
            }

            fn get_initial_wake_frame(&mut self) -> Option<u32> {
                self.inherited.get_initial_wake_frame()
            }

            fn record_scheduled_wake(
                &mut self,
                frame: u32,
                phase: game_engine::common::thing::update_module::SleepyUpdatePhase,
            ) {
                self.inherited.record_scheduled_wake(frame, phase);
            }

            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.data)
            }
        }
    }

    pub mod hack_internet_ai_update {
        use crate::ai::AiCommandParams;
        use crate::ai::states::AIStateMachineDriver;
        use crate::common::ObjectID;
        use crate::modules::{AIUpdateInterface, HackInternetAIUpdateInterface};
        use crate::object::unit::UnitAiStateLoan;
        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
        };

        pub use generals_sim::object::ai_subclass_data::HackInternetAIUpdateModuleData;

        #[derive(Debug)]
        pub struct HackInternetAIUpdateModule {
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
        }

        impl HackInternetAIUpdateModule {
            pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
                Self {
                    module_name_key,
                    data,
                }
            }
        }

        impl Module for HackInternetAIUpdateModule {
            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.data)
            }
        }

        #[derive(Debug, Default)]
        pub struct HackInternetAIUpdate;

        impl HackInternetAIUpdate {
            pub(crate) fn bind_audio(&mut self, _audio: Option<crate::helpers::TheAudio>) {}

            pub fn new(_data: ModuleDataHandle, _owner_id: ObjectID) -> Self {
                Self
            }

            pub fn has_pending_command(&self) -> bool {
                false
            }

            pub fn handle_command(
                &mut self,
                _params: &AiCommandParams,
                _ai: &mut dyn AIUpdateInterface,
            ) -> bool {
                false
            }

            pub fn hack_internet(&mut self) {}

            pub fn update(
                &mut self,
                _ai: &mut dyn AIUpdateInterface,
            ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
                Ok(())
            }
        }

        impl HackInternetAIUpdateInterface for HackInternetAIUpdate {
            fn is_hacking(&self) -> bool {
                false
            }

            fn is_hacking_packing_or_unpacking(&self) -> bool {
                false
            }
        }
    }

    pub mod jet_ai_update {
        use crate::ai::states::AIStateMachineDriver;
        use crate::ai::{AiCommandParams, AiCommandType};
        use crate::common::{
            Bool, CommandSourceType, Coord3D, LocomotorSetType, ObjectID, Real,
        };
        use crate::object::unit::UnitAiStateLoan;
        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
        };

        pub use game_engine::common::thing::jet_ai_data::JetAIUpdateModuleData;

        #[derive(Debug, Default)]
        pub struct JetAIUpdate;

        impl JetAIUpdate {
            pub(crate) fn bind_audio(&mut self, _audio: Option<crate::helpers::TheAudio>) {}

            pub fn new(_data: ModuleDataHandle, _object_id: ObjectID) -> Self {
                Self
            }

            pub fn on_object_created(&mut self, _ai: &mut UnitAiStateLoan<'_, '_>) {}

            pub fn allow_air_loco(&self) -> bool {
                false
            }

            pub fn has_pending_command(&self) -> bool {
                false
            }

            pub fn is_takeoff_or_landing_in_progress(&self) -> bool {
                false
            }

            pub fn is_taxiing_to_parking(&self) -> bool {
                false
            }

            pub fn parking_offset(&self) -> Real {
                0.0
            }

            pub fn needs_runway(&self) -> Bool {
                false
            }

            pub fn keeps_parking_space_when_airborne(&self) -> Bool {
                false
            }

            pub fn is_out_of_special_reload_ammo(&self) -> bool {
                false
            }

            pub fn is_allowed_to_move_away_from_unit(&self) -> bool {
                true
            }

            pub fn is_doing_ground_movement(&self) -> bool {
                false
            }

            pub fn get_treat_as_aircraft_for_loco_dist_to_goal(&self) -> bool {
                false
            }

            pub fn desired_locomotor_set(&self) -> Option<LocomotorSetType> {
                None
            }

            pub fn is_reloading(&self) -> bool {
                false
            }

            pub fn handle_command(
                &mut self,
                _params: &AiCommandParams,
                _ai: &mut UnitAiStateLoan<'_, '_>,
                _driver: &mut AIStateMachineDriver<'_>,
            ) -> bool {
                false
            }

            pub fn get_sneaky_targeting_offset(&self, _offset: &mut Coord3D) -> bool {
                false
            }

            pub fn add_targeter(&mut self, _id: ObjectID, _add: bool) {}

            pub fn is_temporarily_preventing_aim_success(&self) -> bool {
                false
            }

            pub fn update_with_ai(
                &mut self,
                _ai: &mut UnitAiStateLoan<'_, '_>,
                _driver: &mut AIStateMachineDriver<'_>,
                _inherited_is_moving: bool,
            ) {
            }

            pub fn notify_victim_is_dead(&mut self) {}

            pub fn update(&mut self) {}
        }

        #[derive(Debug)]
        pub struct JetAIUpdateModule {
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
        }

        impl JetAIUpdateModule {
            pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
                Self {
                    module_name_key,
                    data,
                }
            }
        }

        impl Module for JetAIUpdateModule {
            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.data)
            }
        }
    }

    pub mod missile_ai_update {
        pub use crate::object::update::missile_ai_update::*;
    }

    pub mod railed_transport_ai_update {
        use std::sync::{Arc, RwLock};

        use crate::ai::states::AIStateMachineDriver;
        use crate::common::{CommandSourceType, Int, ObjectID};
        use crate::modules::AIUpdateInterface;
        use crate::object::Object;
        use crate::object::unit::UnitAiStateLoan;
        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
        };

        pub use generals_sim::object::ai_subclass_data::RailedTransportAIUpdateModuleData;

        #[derive(Debug)]
        pub struct RailedTransportAIUpdateModule {
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
        }

        impl RailedTransportAIUpdateModule {
            pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
                Self {
                    module_name_key,
                    data,
                }
            }
        }

        impl Module for RailedTransportAIUpdateModule {
            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.data)
            }
        }

        #[derive(Debug, Default)]
        pub struct RailedTransportAIUpdate;

        impl RailedTransportAIUpdate {
            pub fn new(_data: ModuleDataHandle, _owner_id: ObjectID) -> Self {
                Self
            }

            pub fn update(
                &mut self,
                _ai: &mut dyn AIUpdateInterface,
            ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
                Ok(())
            }

        }
    }

    pub mod railroad_guide_ai_update {
        use std::any::Any;
        use std::sync::{Arc, RwLock};

        use crate::common::Bool;
        use crate::modules::{
            BehaviorModuleInterface, CollideModuleInterface, UPDATE_SLEEP_FOREVER,
            UpdateModuleInterface, UpdateSleepTime,
        };
        use crate::object::Object as GameObject;
        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType, TrainControlInterface,
            TrainPullInfo,
        };

        pub use generals_sim::object::railroad_guide_ai_update::RailroadBehaviorModuleData;

        #[derive(Debug, Default)]
        pub struct RailroadBehavior;

        impl RailroadBehavior {
            pub fn new(
                _object: Arc<RwLock<GameObject>>,
                _module_data: ModuleDataHandle,
            ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
                Ok(Self)
            }

            pub fn set_held(&mut self, _held: Bool) {}
        }

        impl UpdateModuleInterface for RailroadBehavior {
            fn update(
                &mut self,
            ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
                Ok(UPDATE_SLEEP_FOREVER)
            }
        }

        impl BehaviorModuleInterface for RailroadBehavior {
            fn get_module_name(&self) -> &'static str {
                "RailroadBehavior"
            }

            fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
                Some(self)
            }
        }

        impl CollideModuleInterface for RailroadBehavior {
            fn on_collision(
                &mut self,
                _object_id: crate::common::ObjectID,
                _other_id: crate::common::ObjectID,
            ) {}
        }

        pub struct RailroadBehaviorModule {
            module_name_key: NameKeyType,
            module_data: ModuleDataHandle,
            behavior: RailroadBehavior,
        }

        impl RailroadBehaviorModule {
            pub fn new(
                module_name_key: NameKeyType,
                data: ModuleDataHandle,
                object: Arc<RwLock<GameObject>>,
            ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
                let behavior = RailroadBehavior::new(object, data.clone())?;
                Ok(Self {
                    module_name_key,
                    module_data: data,
                    behavior,
                })
            }

            pub fn behavior(&self) -> &RailroadBehavior {
                &self.behavior
            }

            pub fn behavior_mut(&mut self) -> &mut RailroadBehavior {
                &mut self.behavior
            }
        }

        impl Module for RailroadBehaviorModule {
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

            fn get_train_control_interface(&mut self) -> Option<&mut dyn TrainControlInterface> {
                Some(self)
            }

            fn get_update_module_interface(
                &mut self,
            ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface>
            {
                Some(self.behavior_mut())
            }

            fn get_sleepy_update_interface(
                &mut self,
            ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface>
            {
                Some(self.behavior_mut())
            }
        }

        impl TrainControlInterface for RailroadBehaviorModule {
            fn has_ever_been_hitched(&self) -> bool {
                false
            }

            fn get_pulled(&mut self, _info: &mut TrainPullInfo) {}

            fn set_held(&mut self, _held: Bool) {}

            fn set_train_wall(&mut self, _on: bool) {}

            fn disembark_passengers(&mut self) {}

            fn destroy_whole_train_now(&mut self) {}
        }
    }

    pub mod supply_truck_ai_update {
        pub use crate::ai::modules::SupplyTruckAIUpdate;
        pub use generals_sim::object::ai_subclass_data::SupplyTruckAIUpdateModuleData;

        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
        };

        #[derive(Debug)]
        pub struct SupplyTruckAIUpdateModule {
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
        }

        impl SupplyTruckAIUpdateModule {
            pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
                Self {
                    module_name_key,
                    data,
                }
            }
        }

        impl Module for SupplyTruckAIUpdateModule {
            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.data)
            }
        }
    }

    pub mod transport_ai_update {
        use crate::common::{CommandSourceType, Coord3D, ObjectID};
        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
        };

        pub use generals_sim::object::ai_subclass_data::TransportAIUpdateModuleData;

        #[derive(Debug)]
        pub struct TransportAIUpdateModule {
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
        }

        impl TransportAIUpdateModule {
            pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
                Self {
                    module_name_key,
                    data,
                }
            }
        }

        impl Module for TransportAIUpdateModule {
            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.data)
            }
        }

        #[derive(Debug, Default)]
        pub struct TransportAIUpdate;

        impl TransportAIUpdate {
            pub fn new(_owner_id: ObjectID) -> Self {
                Self
            }

            pub fn private_attack_object(
                &self,
                _victim_id: ObjectID,
                _max_shots_to_fire: i32,
                _cmd_source: CommandSourceType,
            ) {
            }

        }
    }

    pub mod wander_ai_update {
        use crate::common::ObjectID;
        use crate::modules::AIUpdateInterface;
        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
        };

        pub use generals_sim::object::ai_subclass_data::WanderAIUpdateModuleData;

        #[derive(Debug)]
        pub struct WanderAIUpdateModule {
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
        }

        impl WanderAIUpdateModule {
            pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
                Self {
                    module_name_key,
                    data,
                }
            }
        }

        impl Module for WanderAIUpdateModule {
            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.data)
            }
        }

        #[derive(Debug, Default)]
        pub struct WanderAIUpdate;

        impl WanderAIUpdate {
            pub fn new(_owner_id: ObjectID) -> Self {
                Self
            }

            pub fn update(
                &mut self,
                _ai: &mut dyn AIUpdateInterface,
            ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
                Ok(())
            }
        }
    }

    pub mod worker_ai_update {
        pub use crate::ai::modules::WorkerAIUpdate;
        pub use game_engine::common::thing::builder_ai_data::WorkerAIUpdateModuleData;

        use game_engine::common::thing::module::{
            Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
        };

        #[derive(Debug)]
        pub struct WorkerAIUpdateModule {
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
        }

        impl WorkerAIUpdateModule {
            pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
                Self {
                    module_name_key,
                    data,
                }
            }
        }

        impl Module for WorkerAIUpdateModule {
            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.data)
            }
        }
    }

    pub use assault_transport_ai_update::*;
    pub use chinook_ai_update::*;
    pub use deliver_payload_ai_update::*;
    pub use deliver_payload_data::*;
    pub use deploy_style_ai_update::*;
    pub use dozer_ai_update::*;
    pub use hack_internet_ai_update::*;
    pub use jet_ai_update::*;
    pub use missile_ai_update::*;
    pub use railed_transport_ai_update::*;
    pub use railroad_guide_ai_update::*;
    pub use supply_truck_ai_update::*;
    pub use transport_ai_update::*;
    pub use wander_ai_update::*;
    pub use worker_ai_update::*;
}

pub use ai_update::*;
pub use ai_update_interface::*;
pub use assisted_targeting_update::*;
pub use auto_deposit_update::*;
pub use auto_find_healing_update::*;
pub use base_renerate_update::*;
pub use bone_fx_update::*;
pub use checkpoint_update::*;
pub use cleanup_hazard_update::*;
pub use command_button_hunt_update::*;
pub use demo_trap_update::*;
pub use dynamic_geometry_info_update::*;
pub use dynamic_shroud_clearing_range_update::*;
pub use emp_update::*;
pub use enemy_near_update::*;
pub use fire_ocl_after_weapon_cooldown_update::*;
pub use fire_spread_update::*;
pub use firestorm_dynamic_geometry_info_update::*;
pub use float_update::*;
pub use height_die_update::*;
pub use helicopter_slow_death_update::*;
pub use hijacker_update::*;
pub use horde_update::*;
pub use missile_ai_update::*;
pub use missile_launcher_building_update::*;
pub use mob_member_slaved_update::*;
pub use neutron_missile_slow_death_update::*;
pub use neutron_missile_update::*;
pub use ocl_update::*;
pub use particle_uplink_cannon_update::*;
pub use physics_update::*;
pub use pilot_find_vehicle_update::*;
pub use point_defense_laser_update::*;
pub use power_plant_update::*;
pub use production_exit_update::*;
pub use production_update::*;
pub use projectile_stream_update::*;
pub use prone_update::*;
pub use radius_decal_update::*;
pub use slaved_update::*;
pub use smart_bomb_target_homing_update::*;
pub use special_ability_update::*;
pub use special_power_update::*;
pub use special_power_update_module::*;
pub use spectre_gunship_deployment_update::*;
pub use spectre_gunship_update::*;
pub use spy_vision_update::*;
pub use sticky_bomb_update::*;
pub use structure_collapse_update::*;
pub use structure_topple_update::*;
pub use tensile_formation_update::*;
pub use topple_update::*;
pub use update_module::*;
pub use wave_guide_update::*;
pub use weapon_bonus_update::*;
