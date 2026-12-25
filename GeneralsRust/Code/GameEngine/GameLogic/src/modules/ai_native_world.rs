//! Compatibility stub for the removed non-authoritative `ai_native_world/` tree.
//!
//! Preserves the public, `pub(crate)`, and `#[cfg(test)]` signatures imported
//! outside `modules/ai_native_world*` (including `AiWorld` impl and `can_enter`
//! for `object::unmanned_enter_admission_tests`).

use super::ai_world::AiWorld;
use crate::common::{Coord3D, Int, ObjectID, PathfindLayerEnum, Relationship};
use crate::object::Object;
use crate::object::object_factory::ObjectFactory;
use crate::player::{PlayerList, PlayerType};
use std::sync::{Arc, RwLock};

/// Compatibility stub for disposal state and final deletion helper.
pub(crate) mod owned_disposal {
    use crate::object::object_factory::ObjectFactory;
    use crate::player::PlayerList;

}

