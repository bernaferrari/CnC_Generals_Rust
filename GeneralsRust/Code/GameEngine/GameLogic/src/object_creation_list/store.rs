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

/// ObjectCreationListStore - manages all OCL definitions
/// Matches C++ class ObjectCreationListStore (ObjectCreationList.h:163-194)
///
/// The store:
/// - Holds all OCL definitions loaded from INI
/// - Owns all nuggets (OCLs just reference them)
/// - Provides lookup by name
/// - Is a singleton (TheObjectCreationListStore)
pub(crate) struct ObjectCreationListStore {
    /// Exact authored names own catalog identity. Numeric name keys are allocated
    /// per thread in this port and cannot identify entries in a moved catalog.
    ocls: HashMap<String, Arc<ObjectCreationList>>,

    /// All nuggets owned by the store
    /// OCLs hold Arc references to these
    nuggets: Vec<Arc<dyn ObjectCreationNugget>>,
}

impl ObjectCreationListStore {
    /// Create new empty store
    /// Matches C++ ObjectCreationListStore::ObjectCreationListStore (ObjectCreationList.cpp:1558-1560)
    pub(crate) fn new() -> Self {
        Self {
            ocls: HashMap::new(),
            nuggets: Vec::new(),
        }
    }
}

impl Default for ObjectCreationListStore {
    fn default() -> Self {
        Self::new()
    }
}

