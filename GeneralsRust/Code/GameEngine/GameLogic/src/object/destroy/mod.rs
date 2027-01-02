//! Destroy Modules - Rust conversion of C++ DestroyModule classes
//!
//! This module contains all destroy modules that handle object destruction behaviors.
//! Destroy modules control what happens when an object is explicitly destroyed - whether it
//! remains in the world, how it's removed, and what cleanup actions occur.
//!
//! Original C++ location: GameLogic/Module/DestroyModule.h and Object/Destroy/
//! Original C++ Author: Colin Day, September 2001
//! Rust conversion: 2025

pub mod destroy_module;
pub mod keep_object_die;

// Re-export all destroy modules for convenience


