#![allow(clippy::too_many_arguments)]
#![allow(clippy::type_complexity)]
#![allow(clippy::module_inception)]
#![allow(dead_code)]
#![allow(unused_imports)]
#![allow(unused_variables)]
#![allow(unused_mut)]
#![allow(unused_assignments)]
#![allow(deprecated)]
#![allow(nonstandard_style)]
#![allow(mismatched_lifetime_syntaxes)]
#![allow(unexpected_cfgs)]
#![allow(private_interfaces)]
#![allow(unused_parens)]
#![allow(unreachable_patterns)]

//! Game Logic System - Rust Implementation
//!
//! This crate provides the core game logic systems for Command & Conquer Generals Zero Hour,
//! converted from the original C++ implementation to idiomatic Rust.
//!
//! The main systems include:
//! - AI system with pathfinding and group management (`ai/`; C++ `AI.cpp`)
//! - Damage and weapon systems
//! - Behavior and update systems
//! - Scripting engine integration
//! - Object management and lifecycle
//!

// Public modules
pub mod action_manager;
pub mod ai;
pub mod error;
pub mod helpers;
pub mod system;

pub mod contain_module_overrides;
pub mod game_logic;
pub mod modules;
pub mod object;
pub mod scripting;
pub mod weapon;

pub mod attack;
pub mod build_list_info;
pub mod command_button;
pub mod commands;
pub mod control_bar;
pub mod damage;
pub mod drawable;
pub mod economy;
pub mod effects;
pub mod experience;
pub mod formation;
pub mod locomotor;
pub mod messages;
pub mod path;
pub mod physics;
pub mod player;
pub mod polygon_trigger;
pub mod resource;
pub mod special_power;
pub mod squad;
pub mod stealth_update;
pub mod supply_system;
pub mod waypoint;
pub use player::PlayerArcExt;
pub mod object_creation_list;
pub mod object_manager;
pub mod pow_truck_ai_update;
pub mod special_power_module;
pub mod state_machine;
pub mod team;
pub mod template;
pub mod terrain;
pub mod terrain_bridge;

pub mod thing_template;
pub mod tunnel_tracker;
pub mod upgrade;

// Internal/common modules
pub mod common;
pub mod prelude;


// Integration tests (disabled - needs API updates)
// #[cfg(test)]
// mod integration_tests;

// Legacy performance suites use APIs that are not part of the active port.
// Keep them opt-in so normal focused lib tests compile.
#[cfg(all(test, feature = "legacy_perf_tests"))]
mod benchmarks;

#[cfg(all(test, feature = "legacy_perf_tests"))]
mod stress_tests;

#[cfg(all(test, feature = "legacy_perf_tests"))]
mod stability_tests;

#[inline]
pub(crate) fn lock_or_recover<T: ?Sized>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[inline]
pub(crate) fn read_or_recover<T: ?Sized>(lock: &std::sync::RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[inline]
pub(crate) fn write_or_recover<T: ?Sized>(lock: &std::sync::RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[inline]
pub(crate) fn unwrap_lock_result<T>(result: std::sync::LockResult<T>) -> T {
    result.unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[inline]
pub(crate) fn try_lock_result_or_recover<T>(result: std::sync::TryLockResult<T>) -> Option<T> {
    match result {
        Ok(guard) => Some(guard),
        Err(std::sync::TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}

#[cfg(test)]
pub mod test_sync {
    use std::sync::{Mutex, MutexGuard};

    static GLOBAL_TEST_LOCK: Mutex<()> = Mutex::new(());

    pub fn lock() -> MutexGuard<'static, ()> {
        crate::lock_or_recover(&GLOBAL_TEST_LOCK)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod test_process;

// Re-export commonly used types from the AI module
pub use ai::{
    AI, AiCommandInterface, AiCommandParams, AiCommandType, AiData, AiError, AiGroup, AttitudeType,
    CommandSourceType, the_ai,
};

pub use common::GeometryInfo;
pub use object::{Object, ObjectId, ObjectTemplate};

pub use modules::{ModuleInterface, UpdateModule, UpdateModulePtr};

pub use weapon::{
    DamageType, DeathType, VeterancyLevel, Weapon, WeaponAffectsMask, WeaponAntiMask, WeaponBonus,
    WeaponBonusConditionFlags, WeaponBonusSet, WeaponCollideMask, WeaponPrefireType,
    WeaponReloadType, WeaponSlotType, WeaponStatus, WeaponStore, WeaponTemplate,
    initialize_weapon_store, with_weapon_store, with_weapon_store_mut,
};

pub use system::game_logic::{BuildableStatus, CrcMode, GameLogic, GameMode, MAX_SLOTS, SubsystemInterface, get_game_logic, init_game_logic, reset_game_logic, update_game_logic, update_game_logic_with_load_screen_hooks};

pub use common::INVALID_ID;
pub use player::{GameDifficulty, player_list};
#[cfg(feature = "network")]
pub use system::network_bridge::{BridgeStatistics, NetworkCommandBridge};
#[cfg(not(feature = "network"))]
pub use system::network_bridge_stub::{BridgeStatistics, NetworkCommandBridge};

pub use scripting::{
    EventFilter, EventManager, GameEvent, GameEventType,
    ScriptPriority, ScriptValue, get_script_engine,
};

pub use team::get_team_factory;

// Re-export singleton stubs from helpers for gameplay systems
pub use helpers::{
    TheInGameUI, TheParticleSystemManager, ThePartitionManager, TheRadar,
    attach_particle_system_to_object,
};

// Re-export ModuleFactory from game_engine for convenient access
pub use game_engine::common::thing::module_factory::get_module_factory;

pub use generals_sim::{GameLogicError, GameLogicResult};

/// Initialize the game logic systems
///
/// This function should be called once at the start of the program to initialize
/// all game logic subsystems.
pub fn initialize() -> GameLogicResult<()> {
    // Initialize core GameLogic system
    init_game_logic().map_err(|e| {
        GameLogicError::SystemNotInitialized(format!("GameLogic init failed: {}", e))
    })?;

    // Initialize AI system
    #[cfg(feature = "legacy_port")]
    {
        the_ai()
            .write()
            .map_err(|e| GameLogicError::Threading(format!("Failed to acquire AI lock: {}", e)))?
            .init();
    }

    // Initialize weapon system
    initialize_weapon_store()?;

    // Register terrain height provider for Common layer's Thing trait
    game_engine::common::thing::register_terrain_height_provider(|x, y| {
        let terrain = crate::terrain::get_terrain_logic();
        terrain
            .read()
            .ok()
            .map(|guard| guard.get_ground_height(x, y, None))
            .unwrap_or(0.0)
    });
    game_engine::common::thing::register_underwater_provider(|x, y| {
        let terrain = crate::terrain::get_terrain_logic();
        terrain
            .read()
            .ok()
            .map(|guard| {
                let mut water_z = 0.0f32;
                let underwater = guard.is_underwater(x, y, Some(&mut water_z), None);
                (underwater, water_z)
            })
            .unwrap_or((false, 0.0))
    });
    game_engine::common::thing::register_align_on_terrain(|angle, pos, stick_to_ground, mtx| {
        let terrain = crate::terrain::get_terrain_logic();
        let Ok(guard) = terrain.read() else {
            return;
        };
        let logic_pos = crate::common::Coord3D::new(pos.x, pos.y, pos.z);
        let mut logic_mtx = crate::common::Matrix3D::IDENTITY;
        let _ = guard.align_on_terrain(angle, &logic_pos, stick_to_ground, &mut logic_mtx);
        let cols = logic_mtx.to_cols_array_2d();
        for r in 0..4 {
            for c in 0..4 {
                mtx.m[r][c] = cols[c][r];
            }
        }
    });

    log::info!("Game Logic systems initialized successfully");
    Ok(())
}

/// Reset all game logic systems
///
/// This function should be called when loading a new map or restarting the game
/// to reset all subsystems to their initial state.
pub fn reset() -> GameLogicResult<()> {
    // Reset core GameLogic system
    reset_game_logic().map_err(|e| {
        GameLogicError::SystemNotInitialized(format!("GameLogic reset failed: {}", e))
    })?;

    // Reset AI system
    the_ai()
        .write()
        .map_err(|e| GameLogicError::Threading(format!("Failed to acquire AI lock: {}", e)))?
        .reset();

    // Reset weapon system
    with_weapon_store_mut(|store| store.reset())??;

    log::info!("Game Logic systems reset successfully");
    Ok(())
}

/// Update all game logic systems for one frame.
pub fn update(
    observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
) -> GameLogicResult<()> {
    update_with_optional_load_screen_hooks(None, observe_camera)
}

/// Update with the receiving client's load-screen callback borrowed for the
/// synchronous deferred-start/map-load path.
pub fn update_with_load_screen_hooks(
    hooks: &mut dyn helpers::LoadScreenHooks,
    observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
) -> GameLogicResult<()> {
    update_with_optional_load_screen_hooks(Some(hooks), observe_camera)
}

fn update_with_optional_load_screen_hooks(
    mut hooks: Option<&mut dyn helpers::LoadScreenHooks>,
    observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
) -> GameLogicResult<()> {
    // Update core GameLogic system (this handles the main game loop). The
    // callback remains borrowed and cannot outlive this synchronous call.
    let update_result = if let Some(hooks) = hooks.as_deref_mut() {
        update_game_logic_with_load_screen_hooks(hooks, observe_camera)
    } else {
        update_game_logic(observe_camera)
    };
    update_result.map_err(|e| {
        GameLogicError::SystemNotInitialized(format!("GameLogic update failed: {}", e))
    })?;

    // Get current frame for AI update
    let frame = {
        let mutex = get_game_logic();
        let logic = mutex.lock().map_err(|e| {
            GameLogicError::Threading(format!("Failed to acquire GameLogic lock: {}", e))
        })?;
        logic.get_frame()
    };

    // Update AI system
    the_ai()
        .write()
        .map_err(|e| GameLogicError::Threading(format!("Failed to acquire AI lock: {}", e)))?
        .update(frame)
        .map_err(GameLogicError::Ai)?;

    // Update weapon system. Fire after the store lock drops.
    let due = with_weapon_store_mut(|store| store.take_due_delayed_damage())?;
    for info in due {
        crate::weapon::WeaponStore::apply_delayed_damage(info)?;
    }

    Ok(())
}

/// Get the current version of the game logic system
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_initialization() {
        assert!(initialize().is_ok());
    }

    #[test]
    fn test_reset() {
        initialize().unwrap();
        assert!(reset().is_ok());
    }

    #[test]
    fn test_version() {
        let version = version();
        assert!(!version.is_empty());
    }

    #[test]
    fn test_ai_singleton() {
        // Test that the_ai() resolves to a lockable AI store
        let ai = the_ai();
        assert!(ai.read().is_ok());
    }

    /// C++ `W3DModuleFactory.cpp:39-48` registers `W3DModelDraw` /
    /// `W3DProjectileStreamDraw`. There is no `W3DProjectileDraw` in GeneralsMD.

    /// C++ `W3DModuleFactory.cpp:56` `addModule(W3DPropDraw)`.
    /// Live `contain_module_overrides::install` must register the implemented
    /// `W3DPropDraw` factory, not leave props as an unregistered 19th module.
    #[test]
    fn live_factory_registers_w3d_prop_draw() {
        let mut factory = game_engine::common::thing::module_factory::ModuleFactory::new();
        crate::contain_module_overrides::register_module_overrides(&mut factory)
            .expect("configure owned factory");
        factory.add_module_internal(
            None,
            None,
            crate::common::ModuleType::Draw,
            "W3DPropDraw",
            game_engine::common::thing::module::ModuleInterfaceType::DRAW,
        );
        assert!(
            factory.has_module_data_proc("W3DPropDraw", crate::common::ModuleType::Draw),
            "registered W3DPropDraw override must supply create_data_proc"
        );
    }
}
