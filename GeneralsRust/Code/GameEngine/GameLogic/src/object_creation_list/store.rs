// FILE: store.rs - Object Creation List Store
// Author: Steven Johnson, December 2001 (C++)
// Rust Port: 2025
// Desc: ObjectCreationListStore - manages all OCL definitions
//
// Ported from GeneralsMD/Code/GameEngine/Include/GameLogic/ObjectCreationList.h
//
// The store holds all ObjectCreationList definitions loaded from INI files.
// ObjectCreationLists are immutable and shared between multiple users.

use super::nuggets::ObjectCreationNugget;
use std::collections::HashMap;
use std::sync::Arc;

/// ObjectCreationList - a collection of nuggets that create objects together
/// Matches C++ class ObjectCreationList (ObjectCreationList.h:102-157)
///
/// ObjectCreationLists are:
/// - Specified solely by name
/// - Shared between multiple units (immutable after creation)
/// - No inheritance or overriding
/// - Can't be modified by subsequent INI loads
#[derive(Clone)]
pub struct ObjectCreationList {
    /// Nuggets to execute (in order)
    /// Note: nuggets are owned by the store, this just holds references
    nuggets: Vec<Arc<dyn ObjectCreationNugget>>,
}

impl std::fmt::Debug for ObjectCreationList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObjectCreationList")
            .field("nugget_count", &self.nuggets.len())
            .finish()
    }
}

impl ObjectCreationList {
    /// Create empty OCL
    pub(crate) fn new() -> Self {
        Self {
            nuggets: Vec::new(),
        }
    }
}

impl Default for ObjectCreationList {
    fn default() -> Self {
        Self::new()
    }
}
