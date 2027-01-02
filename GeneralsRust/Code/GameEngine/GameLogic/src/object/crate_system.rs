//! Crate System Module
//!
//! FILE: crate_system.rs
//! Author: Graham Smallwood Feb 2002 (C++), converted to Rust
//! Desc: System responsible for Crates as code objects - ini, new/delete etc
//!
//! This module manages crate templates that define the conditions and types of crates
//! that can be created in the game. It matches the C++ CrateSystem implementation.
//!
//! C++ locations:
//!   - Include/GameLogic/CrateSystem.h
//!   - Source/GameLogic/System/CrateSystem.cpp

use std::collections::HashMap;

use generals_sim::crate_drop::CrateTemplate;

// ---------------------------------------------------------------------------
// CrateSystem
// ---------------------------------------------------------------------------

/// Crate System - subsystem responsible for managing crate templates.
/// Matches C++ `CrateSystem` class (SubsystemInterface).
///
/// The C++ CrateSystem is a singleton (`TheCrateSystem`) registered as a
/// subsystem.  The Rust version exposes the same lookup / registration API
/// behind a lazy-static global.
pub(crate) struct CrateSystem {
    /// Map of template name -> template (fast lookup).
    templates: HashMap<String, CrateTemplate>,

    /// Ordered list of template names, mirroring C++ `m_crateTemplateVector`.
    /// Used for iteration in the same order templates were registered.
    template_order: Vec<String>,
}

impl CrateSystem {
    /// Create a new crate system.
    /// Matches C++ `CrateSystem::CrateSystem()`
    pub(crate) fn new() -> Self {
        Self {
            templates: HashMap::new(),
            template_order: Vec::new(),
        }
    }

    // ---- Lookup -----------------------------------------------------------

    // ---- Registration ------------------------------------------------------

    // ---- Utilities ---------------------------------------------------------
}

impl Default for CrateSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for CrateSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrateSystem")
            .field("template_count", &self.templates.len())
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Global singleton
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// INI Field Parsing
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
