//! Module-override factories split by family from the former
//! `contain_module_overrides.rs` dump. Public factory function names are unchanged.

use std::any::Any;

use game_engine::common::thing::module::{
    BaseModuleData, DeletionLifetimeInterface,
    Module, ModuleData, ModuleDataHandle, ModuleDataRead, ModuleType, NameKeyType,
};
use generals_sim::fire_spread::{FireSpreadUpdateModuleData, FlammableUpdateModuleData};
use generals_sim::object::animation_steering::AnimationSteeringUpdateModuleData;
use generals_sim::object::float_update::FloatUpdateModuleData;
use generals_sim::object::prone_update::ProneUpdateModuleData;
use generals_sim::stealth_detector::StealthDetectorUpdateModuleData;
use generals_sim::weapon::AssistedTargetingUpdateModuleData;

use crate::modules::BehaviorModuleInterface;
use crate::object::behavior::auto_deposit_update::{ AutoDepositUpdateModuleData,
};
use crate::object::behavior::auto_find_healing_update::{ AutoFindHealingUpdateModuleData,
};
use crate::object::behavior::auto_heal_behavior::AutoHealBehaviorModuleData;
use crate::object::behavior::base_regenerate_update::{ BaseRegenerateUpdateModuleData,
};
use crate::object::behavior::battle_plan_update::{ BattlePlanUpdateModuleData,
};
use crate::object::behavior::bridge_behavior::{ BridgeBehaviorModuleData,
};
use crate::object::behavior::bridge_scaffold_behavior::{ BridgeScaffoldBehaviorModuleData,
};
use crate::object::behavior::bridge_tower_behavior::{ BridgeTowerBehaviorModuleData,
};
use crate::object::behavior::bunker_buster_behavior::{ BunkerBusterBehaviorModuleData,
};
use crate::object::behavior::checkpoint_update::{ CheckpointUpdateModuleData};
use crate::object::behavior::cleanup_hazard_update::{ CleanupHazardUpdateModuleData,
};
use crate::object::behavior::countermeasures_behavior::{ CountermeasuresBehaviorModuleData,
};
use crate::object::behavior::default_production_exit_behavior::{
    DefaultProductionExitModuleData,
};
use crate::object::behavior::deletion_update::{ DeletionUpdateModuleData};
use crate::object::behavior::dumb_projectile_behavior::{ DumbProjectileBehaviorModuleData,
};
use crate::object::behavior::dynamic_geometry_info_update::{ DynamicGeometryInfoUpdateModuleData,
};
use crate::object::behavior::dynamic_shroud_clearing_range_update::{ DynamicShroudClearingRangeUpdateModuleData,
};
use crate::object::behavior::emp_update::{ EMPUpdateModuleData};
use crate::object::behavior::enemy_near_update::{ EnemyNearUpdateModuleData};
use crate::object::behavior::fire_ocl_after_weapon_cooldown_update::{ FireOCLAfterWeaponCooldownUpdateModuleData,
};
use crate::object::behavior::fire_weapon_update::{ FireWeaponUpdateModuleData};
use crate::object::behavior::fire_weapon_when_damaged_behavior_new::{ FireWeaponWhenDamagedBehaviorModuleData,
};
use crate::object::behavior::fire_weapon_when_dead_behavior::{ FireWeaponWhenDeadBehaviorModuleData,
};

use crate::object::behavior::firestorm_dynamic_geometry_info_update::{ FirestormDynamicGeometryInfoUpdateModuleData,
};
use crate::object::behavior::flight_deck_behavior::{ FlightDeckBehaviorModuleData,
};
use crate::object::behavior::generate_minefield_behavior::GenerateMinefieldBehaviorModuleData;
use crate::object::behavior::grant_stealth_behavior::{ GrantStealthBehaviorModuleData,
};
use crate::object::behavior::height_die_update::{ HeightDieUpdateModuleData};
use crate::object::behavior::helicopter_slow_death_behavior::{
    HelicopterSlowDeathBehaviorModuleData,
};
use crate::object::behavior::hijacker_update::{ HijackerUpdateModuleData};
use crate::object::behavior::horde_update::{ HordeUpdateModuleData};
use crate::object::behavior::instant_death_behavior::{ InstantDeathBehaviorModuleData,
};
use crate::object::behavior::jet_slow_death_behavior::{ JetSlowDeathBehaviorModuleData,
};
use crate::object::behavior::leaflet_drop_behavior::{ LeafletDropBehaviorModuleData,
};
use crate::object::behavior::minefield_behavior::MinefieldBehaviorModuleData;
use crate::object::behavior::missile_launcher_building_update::{
    MissileLauncherBuildingUpdateModuleData,
};
use crate::object::behavior::mob_member_slaved_update::{ MobMemberSlavedUpdateModuleData,
};
use crate::object::behavior::neutron_blast_behavior::{ NeutronBlastBehaviorModuleData,
};
use crate::object::behavior::overcharge_behavior::OverchargeBehaviorModuleData;
use crate::object::behavior::parking_place_behavior::{ ParkingPlaceBehaviorModuleData,
};
use crate::object::behavior::particle_uplink_cannon_update::{
    ParticleUplinkCannonUpdateModuleData,
};
use crate::object::behavior::physics_update::PhysicsBehaviorModuleData;
use crate::object::behavior::pilot_find_vehicle_update::{ PilotFindVehicleUpdateModuleData,
};
use crate::object::behavior::poisoned_behavior::{ PoisonedBehaviorModuleData,
};
use crate::object::behavior::power_plant_update::{ PowerPlantUpdateModuleData};

use crate::object::behavior::propaganda_tower_behavior::{ PropagandaTowerBehaviorModuleData,
};
use crate::object::behavior::queue_production_exit_behavior::{ QueueProductionExitModuleData,
};
use crate::object::behavior::radar_update::RadarUpdateModuleData;
use crate::object::behavior::rebuild_hole_behavior::{ RebuildHoleBehaviorModuleData,
};
use crate::object::behavior::slow_death_behavior::{ SlowDeathBehaviorModuleData,
};
use crate::object::behavior::spawn_behavior::{ SpawnBehaviorModuleData,
};
use crate::object::behavior::spawn_point_production_exit_behavior::{
    SpawnPointProductionExitModuleData,
};
use crate::object::behavior::special_ability_update::{ SpecialAbilityUpdateModuleData,
};
use crate::object::behavior::spectre_gunship_deployment_update::{ SpectreGunshipDeploymentUpdateModuleData,
};
use crate::object::behavior::spectre_gunship_update::{ SpectreGunshipUpdateModuleData,
};
use crate::object::behavior::structure_collapse_update::{ StructureCollapseUpdateModuleData,
};
use crate::object::behavior::structure_topple_update::{ StructureToppleUpdateModuleData,
};
use crate::object::behavior::supply_center_production_exit_behavior::{
    SupplyCenterProductionExitModuleData,
};
use crate::object::behavior::supply_warehouse_crippling_behavior::{ SupplyWarehouseCripplingBehaviorModuleData,
};
use crate::object::behavior::tech_building_behavior::{ TechBuildingBehaviorModuleData,
};
use crate::object::behavior::wave_guide_update::{ WaveGuideUpdateModuleData};
use crate::object::behavior::weapon_bonus_update::{ WeaponBonusUpdateModuleData,
};
use crate::object::body::active_body::ActiveBodyModuleData;
use crate::object::body::body_module::BodyModuleData;
use crate::object::body::hive_structure_body::{ HiveStructureBodyModuleData};
use crate::object::body::structure_body::{ StructureBodyModuleData};
use crate::object::body::undead_body::{ UndeadBodyModuleData};
use generals_sim::crate_pickup::power_plant_sabotage::SabotagePowerPlantCrateCollideModuleData;
use generals_sim::crate_pickup::{MoneyCrateCollideModuleData, SalvageCrateCollideModuleData};
use generals_sim::object::collide_data::{
    ConvertToCarBombCrateCollideModuleData, ConvertToHijackedVehicleCrateCollideModuleData,
    HealCrateCollideModuleData, SabotageCommandCenterCrateCollideModuleData,
    SabotageFakeBuildingCrateCollideModuleData, SabotageInternetCenterCrateCollideModuleData,
    SabotageMilitaryFactoryCrateCollideModuleData, SabotageSuperweaponCrateCollideModuleData,
    SabotageSupplyCenterCrateCollideModuleData, SabotageSupplyDropzoneCrateCollideModuleData,
    ShroudCrateCollideModuleData, UnitCrateCollideModuleData, VeterancyCrateCollideModuleData,
};
use crate::object::collide::fire_weapon_collide::{ FireWeaponCollideModuleData};
use crate::object::collide::squish_collide::{ SquishCollideModuleData};
use crate::object::contain::{ CaveContainModuleData, GarrisonContainModuleData,
    HealContainModuleData, HelixContainModuleData,
    InternetHackContainModuleData, MobNexusContainModuleData,
    OpenContainModuleData, OverlordContainModuleData,
    ParachuteContainModuleData, RailedTransportContainModuleData, RiderChangeContainModuleData, TransportContainModuleData, TunnelContainModuleData,
};
use game_engine::common::thing::module_data::create_die::{
    CreateModuleData, LockWeaponCreateModuleData,
};
use generals_sim::object::create_module_data::{
    GrantUpgradeCreateModuleData, VeterancyGainCreateModuleData,
};
use crate::object::damage::DamageModuleData;
use crate::object::damage::transition_damage_fx::{ TransitionDamageFXModuleData,
};
use generals_sim::object::die_module_data::{
    CreateCrateDieModuleData, DamDieModuleData, DieModuleData, UpgradeDieModuleData,
};
use generals_sim::object::die_name_data::{
    CreateObjectDieModuleData, CrushDieModuleData, EjectPilotDieModuleData, FXListDieModuleData,
    SpecialPowerCompletionDieModuleData,
};
use generals_sim::object::rebuild_hole_expose_die::RebuildHoleExposeDieModuleData;
use crate::object::draw::*;
use crate::object::production::{
    ProductionUpdateModuleData, RailedTransportDockUpdateData, RepairDockUpdateData, SupplyCenterDockUpdateData, SupplyWarehouseDockUpdateData,
};
use generals_sim::object::special_power_data::{
    BaikonurLaunchPowerModuleData, CashBountyPowerModuleData, CashHackSpecialPowerModuleData,
    CleanupAreaPowerModuleData, DefectorSpecialPowerModuleData, FireWeaponPowerModuleData,
    OclSpecialPowerModuleData, SpecialAbilityModuleData, SpyVisionSpecialPowerModuleData,
};
use crate::object::update::ai_update::railroad_guide_ai_update::{ RailroadBehaviorModuleData,
};
use crate::object::update::ai_update::{ AssaultTransportAIUpdateModuleData,
    ChinookAIUpdateModuleData, DeliverPayloadAIUpdateModuleData, DeployStyleAIUpdateModuleData,
    DozerAIUpdateModuleData, HackInternetAIUpdateModuleData, JetAIUpdateModuleData,
    RailedTransportAIUpdateModuleData, SupplyTruckAIUpdateModuleData, TransportAIUpdateModuleData,
    WanderAIUpdateModuleData, WorkerAIUpdateModuleData,
};
use crate::object::update::ai_update_interface::{ AIUpdateModuleData};
use crate::object::update::bone_fx_update::{ BoneFXUpdateModuleData,
};
use crate::object::update::command_button_hunt_update::{ CommandButtonHuntUpdateModuleData,
};
use crate::object::update::missile_ai_update::{ MissileAIUpdateModuleData,
};
use crate::object::update::slaved_update::{ SlavedUpdateModuleData,
};
use crate::object::update::spy_vision_update::{ SpyVisionUpdateModuleData,
};
use game_engine::common::system::upgrade::{
    ActiveShroudUpgradeModuleData, ExperienceScalarUpgradeModuleData,
    GrantScienceUpgradeModuleData,
};
use generals_sim::object::locomotor_set_upgrade::LocomotorSetUpgradeModuleData;
use generals_sim::object::unpause_special_power_upgrade::UnpauseSpecialPowerUpgradeModuleData;
use generals_sim::object::upgrade_module_data::ObjectCreationUpgradeModuleData;

use game_engine::common::thing::stealth_update_data::StealthUpdateModuleData;

#[macro_use]
mod helpers;
mod body;
pub(crate) mod collide_crates;
mod contain;
mod death;
mod draw_client;
mod install;
mod leftover;
mod receiving_registration_keys;
mod strict_module_data;

#[cfg(test)]
pub(crate) use body::with_active as with_active_body_binding_for_test;
pub use contain::ContainModuleDataKind;
pub(crate) use helpers::ActiveBehaviorModule;
pub use install::register_native_module_data_catalog;


