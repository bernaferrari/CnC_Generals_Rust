//! Object death phase decisions that are independent of object storage.
//!
//! Concrete object lookup, partition storage, interpreter loans, script
//! execution, damage, FX, and every object mutation remain host effects. This
//! module owns portable `Object::onDie` admission and ordering chains so the
//! receiving world decides phase entry and selection without sharing object
//! state across instances.

use crate::team::TeamID;
use crate::GameLogicResult;
use generals_game_domain::primitives::ObjectID;

mod booby_trap;
mod cleanup_and_spawn;
mod die_modules;
mod notifications;
mod partition_maintenance;

pub use self::booby_trap::{
    execute_object_death_booby_trap, ObjectDeathBoobyTrapCandidate, ObjectDeathBoobyTrapHost,
    ObjectDeathBoobyTrapOutcome, ObjectDeathBoobyTrapTargetFacts, BOOBY_TRAP_SCAN_RANGE,
};
pub use self::cleanup_and_spawn::{
    execute_object_death_radar_and_terrain_decal, execute_object_death_spawn_notification,
    ObjectDeathRadarDecalFacts, ObjectDeathRadarDecalHost, ObjectDeathRadarDecalOutcome,
    ObjectDeathSpawnFacts, ObjectDeathSpawnNotificationHost,
    ObjectDeathSpawnNotificationOutcome, ObjectDeathSpawnerFacts,
    OBJECT_DEATH_TERRAIN_DECAL_FADE_RATE, OBJECT_DEATH_TERRAIN_DECAL_FADE_TARGET,
};
pub use self::die_modules::{
    admit_object_death_die_module, execute_object_death_die_modules, object_death_type_flag,
    object_death_veterancy_level_flag, select_weighted_slow_death, ObjectDeathDieModuleAdmission,
    ObjectDeathDieModuleFacts, ObjectDeathDieModuleHost, ObjectDeathDieModuleInterface,
    ObjectDeathDieMux, OBJECT_DEATH_VETERANCY_LEVEL_FLAGS_ALL,
};
pub use self::notifications::{
    executable_team_object_death_script, execute_object_death_idle_worker_removal,
    execute_object_death_loss_notification, execute_object_death_reconstruction_restart,
    execute_object_death_team_notification, ObjectDeathIdleWorkerFacts,
    ObjectDeathIdleWorkerHost, ObjectDeathIdleWorkerOutcome, ObjectDeathLossFacts,
    ObjectDeathLossNotificationHost, ObjectDeathLossNotificationOutcome,
    ObjectDeathNotificationFacts, ObjectDeathNotificationHost, ObjectDeathReconstructionFacts,
    ObjectDeathReconstructionHoleFacts, ObjectDeathReconstructionHost,
    ObjectDeathReconstructionOutcome, TeamObjectDeathScript,
};
pub use self::partition_maintenance::{
    execute_object_death_partition_maintenance, ObjectDeathPartitionEffect,
    ObjectDeathPartitionFacts, ObjectDeathPartitionMaintenanceHost,
    ObjectDeathPartitionMaintenanceOutcome, ObjectDeathPartitionPlayer,
};
