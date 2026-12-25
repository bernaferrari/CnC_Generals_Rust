//! PartitionFilter helpers (stubbed to match external signatures).

use super::ObjectId;
use std::sync::Arc;

/// Minimal no-op stub matching the external stealth-visibility signature.
pub(crate) fn partition_target_is_hidden(
    _source: &crate::object::Object,
    _target: &crate::object::Object,
    _player_by_id: &dyn Fn(crate::common::Int) -> Option<Arc<std::sync::RwLock<crate::player::Player>>>,
    _object_by_id: &dyn Fn(ObjectId) -> Option<Arc<std::sync::RwLock<crate::object::Object>>>,
) -> Result<bool, String> {
    Ok(false)
}

