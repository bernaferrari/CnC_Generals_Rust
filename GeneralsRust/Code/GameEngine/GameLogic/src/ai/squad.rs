use crate::common::*;


/// Squad represents a collection of objects for AI targeting and management
///
/// Squads are different from Teams and AIGroups:
/// - Teams are for high-level organization and scripting
/// - AIGroups are for movement and pathfinding coordination
/// - Squads are for targeting and tactical operations
///
/// Membership is ID-first. Object handles are resolved for the duration of an op.
pub(crate) struct Squad {
    /// Object IDs in this squad
    object_ids: Vec<ObjectID>,
}

impl std::fmt::Debug for Squad {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Squad")
            .field("object_ids_len", &self.object_ids.len())
            .finish()
    }
}

impl Squad {
    /// Create a new empty squad
    pub(crate) fn new() -> Self {
        Self {
            object_ids: Vec::new(),
        }
    }
}

impl Default for Squad {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for Squad {
    fn clone(&self) -> Self {
        Self {
            object_ids: self.object_ids.clone(),
        }
    }
}

