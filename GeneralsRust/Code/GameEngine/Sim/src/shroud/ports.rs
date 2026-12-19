//! Player-mask helpers, delayed sighting entries, and narrow world-owned shroud ports.

use super::{ObjectID, PLAYER_INDEX_INVALID, PlayerIndex, PlayerMask, ShroudManager, ShroudState};
use crate::object::ObjectShroudStatus;
use game_engine::common::system::radar::RadarSystem;
use glam::Vec3 as Coord3D;
use std::sync::{Arc, Mutex, RwLock};

/// Helper function to check if a player is in a player mask
pub(super) fn is_player_in_mask(player_id: u32, mask: PlayerMask) -> bool {
    (mask & (1 << player_id)) != 0
}

/// Sighting information for temporary shroud reveals
/// Matches C++ SightingInfo from PartitionManager.cpp
#[derive(Debug, Clone)]
pub(super) struct SightingInfo {
    pub(super) object_look: bool,
    /// World position of the reveal center
    pub(super) where_pos: Coord3D,
    /// Reveal radius in world units
    pub(super) how_far: f32,
    /// Player mask (which players can see)
    pub(super) for_whom: PlayerMask,
    /// Frame when this reveal expires
    pub(super) expiration_frame: u32,
}

/// A lock acquisition failure while crossing into the world-owned shroud state.
/// Callers keep their existing fail-open/fail-closed policy; this type only
/// reports that the explicit owner could not be observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShroudAccessError {
    LockPoisoned,
}

impl std::fmt::Display for ShroudAccessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LockPoisoned => f.write_str("world shroud lock is poisoned"),
        }
    }
}

impl std::error::Error for ShroudAccessError {}

fn lock_shroud_manager(
    manager: &Arc<Mutex<ShroudManager>>,
) -> Result<std::sync::MutexGuard<'_, ShroudManager>, ShroudAccessError> {
    manager.lock().map_err(|_| ShroudAccessError::LockPoisoned)
}

/// Read-only visibility port for one world-owned shroud manager.
///
/// The handle is captured from the driving world (or constructed directly by
/// an isolated fixture). Cloning it never selects an ambient or active world;
/// every query remains pinned to the same instance.
#[derive(Clone)]
pub struct ShroudVisibility {
    manager: Arc<Mutex<ShroudManager>>,
}

impl ShroudVisibility {
    pub fn new(manager: Arc<Mutex<ShroudManager>>) -> Self {
        Self { manager }
    }

    /// C++ PartitionManager cell query for one player/position.
    pub fn cell_state(
        &self,
        player_id: u32,
        position: &Coord3D,
    ) -> Result<ShroudState, ShroudAccessError> {
        Ok(lock_shroud_manager(&self.manager)?.get_shroud_state(player_id, position))
    }

    /// Cached host-object shroud state for one player/object pair.
    pub fn host_object_status(
        &self,
        player_id: u32,
        object_id: ObjectID,
    ) -> Result<Option<ObjectShroudStatus>, ShroudAccessError> {
        Ok(lock_shroud_manager(&self.manager)?.get_host_object_shroud_status(player_id, object_id))
    }

    pub fn has_grid(&self) -> Result<bool, ShroudAccessError> {
        Ok(lock_shroud_manager(&self.manager)?.has_shroud_grid())
    }
}

/// Narrow mutation port for client-issued shroud operations.
///
/// This is deliberately limited to the operations the client/test fixtures
/// already perform; it is not a general mutable re-export of ShroudManager.
#[derive(Clone)]
pub struct ShroudControl {
    manager: Arc<Mutex<ShroudManager>>,
}

impl ShroudControl {
    pub fn new(manager: Arc<Mutex<ShroudManager>>) -> Self {
        Self { manager }
    }

    /// Replace this instance's match-local shroud state with a fresh manager,
    /// matching the test/new-game reset idiom `*manager = ShroudManager::new()`.
    pub fn reset(&self) -> Result<(), ShroudAccessError> {
        *lock_shroud_manager(&self.manager)? = ShroudManager::new();
        Ok(())
    }

    pub fn init_grid(&self, map_width: f32, map_height: f32) -> Result<(), ShroudAccessError> {
        lock_shroud_manager(&self.manager)?.init_shroud_grid(map_width, map_height);
        Ok(())
    }

    pub fn reveal(
        &self,
        center: &Coord3D,
        radius: f32,
        player_mask: PlayerMask,
    ) -> Result<(), ShroudAccessError> {
        lock_shroud_manager(&self.manager)?.do_shroud_reveal(center, radius, player_mask);
        Ok(())
    }

    pub fn undo_reveal(
        &self,
        center: &Coord3D,
        radius: f32,
        player_mask: PlayerMask,
    ) -> Result<(), ShroudAccessError> {
        lock_shroud_manager(&self.manager)?.undo_shroud_reveal(center, radius, player_mask);
        Ok(())
    }

    /// CHEAT_DESHROUD / local observer reveal. Domain rejection is ignored at
    /// the same point as the legacy caller; only lock failure is reported.
    pub fn reveal_map_for_player_permanently(
        &self,
        player_id: u32,
    ) -> Result<(), ShroudAccessError> {
        let _ = lock_shroud_manager(&self.manager)?
            .reveal_map_for_player_permanently(player_id);
        Ok(())
    }

    /// CHEAT_ENSHROUD applies undo-then-shroud while holding one world lock,
    /// preserving the legacy mutation order exactly.
    pub fn undo_reveal_and_shroud_map_for_player(
        &self,
        player_id: u32,
    ) -> Result<(), ShroudAccessError> {
        let mut shroud = lock_shroud_manager(&self.manager)?;
        let _ = shroud.undo_reveal_map_for_player_permanently(player_id);
        let _ = shroud.shroud_map_for_player(player_id);
        Ok(())
    }

    /// Refresh the local player's radar/frame bookkeeping with explicit frame,
    /// player index, and radar owner. The radar write lock is taken inside the
    /// shroud lock only when the original refresh would paint a grid.
    pub fn refresh_local_player(
        &self,
        frame: u32,
        local_index: PlayerIndex,
        radar: &Arc<RwLock<RadarSystem>>,
    ) -> Result<(), ShroudAccessError> {
        let mut shroud = lock_shroud_manager(&self.manager)?;
        let mut radar_guard = if local_index != PLAYER_INDEX_INVALID && shroud.has_shroud_grid() {
            radar.write().ok()
        } else {
            None
        };
        shroud.refresh_shroud_for_local_player_into(
            frame,
            local_index,
            radar_guard.as_deref_mut(),
        );
        Ok(())
    }

    pub fn set_host_object_status(
        &self,
        player_id: u32,
        object_id: ObjectID,
        status: ObjectShroudStatus,
    ) -> Result<(), ShroudAccessError> {
        lock_shroud_manager(&self.manager)?
            .set_host_object_shroud_status(player_id, object_id, status);
        Ok(())
    }
}
