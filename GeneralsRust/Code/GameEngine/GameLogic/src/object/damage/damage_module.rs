//! DamageModule - Base class for damage processing modules
//!
//! Original C++ location: GameLogic/Module/DamageModule.h/.cpp
//! Original C++ Author: Colin Day, September 2002
//! Rust conversion: 2025
//!
//! The C++ DamageModule base class only extends BehaviorModule and adds
//! version-tracked xfer.  No damage-specific virtuals exist at this level;
//! derived modules (like SlowDeathBehaviorModule) override xfer/loadPostProcess.


pub(crate) use generals_sim::object::damage_module::DamageModuleData;

