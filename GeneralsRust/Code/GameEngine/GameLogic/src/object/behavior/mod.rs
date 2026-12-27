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
    CountermeasuresBehaviorInterface, DamageModuleInterface,
    DieModuleInterface, ExitInterface as ModuleExitInterface,
    PhysicsBehavior as PhysicsBehaviorTrait, ProductionRallyBehavior,
    SlowDeathBehaviorInterface as ModuleSlowDeathBehaviorInterface,
    SpecialPowerCommandOptions, SpecialPowerUpdateInterface,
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

pub use crate::object::update::{
    bone_fx_update,
    command_button_hunt_update,
    fire_spread_update,
    helicopter_slow_death_update,
    neutron_missile_update,
    slaved_update,
    spy_vision_update,
};

pub mod special_power_update_module {
    pub use crate::object::update::special_power_update::{SpecialPowerCommandOption, SpecialPowerUpdateModule, SpecialPowerUpdateModuleData};
}
pub mod update_module {
    pub use crate::modules::{
        BehaviorModule, BehaviorModuleInterface, UPDATE_SLEEP_FOREVER, UPDATE_SLEEP_NONE,
        UpdateModuleInterface, UpdateSleepTime,
    };
}

// Most compatibility updates use the standard behavior, factory and wrapper.
// Keep their shared type argument in one place. Specialized modules below
// still supply their own distinct interfaces and construction logic.
macro_rules! stub_update {
    ($behavior:ident, $factory:ident, $wrapper:ident) => {
        stub_behavior!($behavior);
        stub_factory!($factory, $behavior);
        stub_module_wrapper!($wrapper, $behavior);
    };
}

// Keep each compatibility module in the original public namespace.
include!("core_behaviors.rs");
include!("structures.rs");
include!("combat.rs");
include!("abilities_and_formations.rs");
include!("vehicle_death.rs");
include!("weapon_updates.rs");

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
pub use production_update_behavior::{CanMakeType, ProductionEntry, ProductionID, ProductionType, ProductionUpdateModuleData as ProductionUpdateBehaviorData, QuantityModifier};
pub use queue_production_exit_behavior::{QueueProductionExitBehavior, QueueProductionExitModuleData};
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
pub use crate::object::update::missile_ai_update::{MissileAIUpdateBehavior, MissileAIUpdateModuleData};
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
pub use wave_guide_update::{WaveGuideUpdate, WaveGuideUpdateFactory, WaveGuideUpdateModuleData};
pub use weapon_bonus_update::{
    WeaponBonusUpdate, WeaponBonusUpdateFactory, WeaponBonusUpdateModule,
    WeaponBonusUpdateModuleData,
};
