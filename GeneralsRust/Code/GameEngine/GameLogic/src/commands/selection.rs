////////////////////////////////////////////////////////////////////////////////
//																																						//
//  (c) 2001-2003 Electronic Arts Inc.																				//
//																																						//
////////////////////////////////////////////////////////////////////////////////

//! Selection System - Unit selection and group management
//!
//! This module provides the unit selection system that manages
//! player unit selection, group hotkeys, and selection context.
//! Matches C++ SelectionInfo and ContextSensitiveTranslator functionality.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::common::{
    Coord3D, DrawableID, IRegion2D, Int, ObjectID, UnsignedInt,
};
use crate::object::registry::ObjectRegistry;

/// Maximum objects in a single selection
pub const MAX_SELECTION_SIZE: usize = 200;

/// Maximum number of control groups (hotkey groups)
pub(crate) const MAX_CONTROL_GROUPS: usize = 10;


/// Object categories for selection filtering - matches C++ KindOf system
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ObjectKind {
    Infantry,
    Vehicle,
    Aircraft,
    Building,
    Structure,
    Civilian,
    Resource,
    Crate,
    Neutral,
    Enemy,
    Ally,
    Mine,
}

/// A single selected object with metadata
#[derive(Debug, Clone)]
pub(crate) struct SelectedObject {
    pub(crate) object_id: ObjectID,
    pub(crate) drawable_id: Option<DrawableID>,
    pub(crate) object_kind: ObjectKind,
    pub(crate) owner_id: Int,
    pub(crate) position: Coord3D,
    pub(crate) is_alive: bool,
    pub(crate) is_controllable: bool,
    pub(crate) selection_time: UnsignedInt, // Frame when selected
}

/// Control group (hotkey group) for quick selection
#[derive(Debug, Clone)]
#[derive(Default)]
pub(crate) struct ControlGroup {
    /// Objects in this group
    pub(crate) objects: Vec<ObjectID>,

    /// When group was last updated
    pub(crate) last_update_frame: UnsignedInt,

    /// Whether to maintain formation when selecting group
    pub(crate) maintain_formation: bool,

    /// Group center position (for camera focusing)
    pub(crate) center_position: Option<Coord3D>,
}

/// Main selection manager for a single player
pub(crate) struct PlayerSelection {
    /// Player ID this selection belongs to
    player_id: Int,

    /// Currently selected objects
    selected_objects: HashMap<ObjectID, SelectedObject>,

    /// Control groups (0-9)
    control_groups: [ControlGroup; MAX_CONTROL_GROUPS],

    /// Selection history for undo/redo
    selection_history: Vec<Vec<ObjectID>>,
    max_history_size: usize,

    /// Current frame number
    current_frame: UnsignedInt,

    /// Selection bounds for UI display
    selection_bounds: Option<IRegion2D>,

    /// Last selection change time
    last_selection_change: UnsignedInt,

    /// Object lookup interface
    object_lookup: Option<Arc<dyn ObjectLookup>>,
}

/// Trait for object lookup and information
pub(crate) trait ObjectLookup: Send + Sync {
}

impl PlayerSelection {

    /// Set object lookup interface
    pub(crate) fn set_object_lookup(&mut self, lookup: Arc<dyn ObjectLookup>) {
        self.object_lookup = Some(lookup);
    }

    /// Get currently selected object IDs
    pub(crate) fn get_selected_objects(&self) -> Vec<ObjectID> {
        self.selected_objects.keys().copied().collect()
    }
}

/// Global selection manager - manages selection for all players
pub(crate) struct SelectionManager {
    /// Player selections
    player_selections: HashMap<Int, PlayerSelection>,

    /// Global object lookup
    object_lookup: Option<Arc<dyn ObjectLookup>>,

    /// Current frame
    current_frame: UnsignedInt,

    /// Frame when selection last changed (matches C++ InGameUI->getFrameSelectionChanged)
    last_selection_change: UnsignedInt,
}

impl SelectionManager {
    /// Create new selection manager
    pub(crate) fn new() -> Self {
        Self {
            player_selections: HashMap::new(),
            object_lookup: None,
            current_frame: 0,
            last_selection_change: 0,
        }
    }

    /// Set object lookup interface
    pub(crate) fn set_object_lookup(&mut self, lookup: Arc<dyn ObjectLookup>) {
        self.object_lookup = Some(lookup.clone());

        // Update all existing player selections
        for selection in self.player_selections.values_mut() {
            selection.set_object_lookup(lookup.clone());
        }
    }

    /// Get player selection (read-only)
    pub(crate) fn get_player_selection_ref(&self, player_id: Int) -> Option<&PlayerSelection> {
        self.player_selections.get(&player_id)
    }
}

impl Default for SelectionManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Get per-world selection manager (C++ TheInGameUI selection lives with the match).
/// Prefer [`get_selection_manager_on`] with the driving WorldServices.
pub fn get_selection_manager() -> Arc<RwLock<SelectionManager>> {
    Arc::clone(crate::system::engine_stores::active_services().selection())
}

/// Selection lookup pinned to one owning world's object registry.
///
/// C++ selection resolves against the match that owns TheInGameUI. This lookup
/// performs the same object reads as [`RegistryObjectLookup`] without asking the
/// process-active compatibility registry which world to use. Player/team
/// relationships come from the same owning world's roster and team factory.
/// Constructing it publishes nothing; misses fail closed inside the captured
/// registry.
pub(crate) struct ExactWorldObjectLookup {
    registry: Arc<ObjectRegistry>,
    players: Arc<RwLock<crate::player::PlayerList>>,
    team_factory: crate::team::TeamFactoryHandle,
}

impl ExactWorldObjectLookup {
    pub(crate) fn new(
        registry: Arc<ObjectRegistry>,
        players: Arc<RwLock<crate::player::PlayerList>>,
        team_factory: crate::team::TeamFactoryHandle,
    ) -> Self {
        Self {
            registry,
            players,
            team_factory,
        }
    }
}

impl ObjectLookup for ExactWorldObjectLookup {












}

