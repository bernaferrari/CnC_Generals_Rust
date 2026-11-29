//! GameLogic-side world access for the sim-owned `ShroudManager` passes.
//!
//! The shroud domain lives in `generals_sim::shroud` and takes the world reads
//! it needs through [`ShroudWorldQueries`]/[`ShroudStealthQueries`]. This
//! adapter supplies the same answers the original GameLogic copy produced —
//! same locks, taken in the same order — so the move changes where the code
//! lives, not when or how it observes the world.
//!
//! Lock/order parity notes:
//! - `ShroudManager::update` acquires the object scope at the original
//!   `ObjectManager` read-lock position (after per-player visible sets are
//!   cleared, before pending-reveal processing). The returned scoped view
//!   answers every remaining query while that one guard stays held, exactly
//!   like the original `&ObjectManager` borrow.
//! - `check_line_of_sight` treats a terrain-lock failure like the original:
//!   the terrain check is skipped and the sight ray stays clear.
//! - `can_see_object_with_stealth` keeps the original fail directions: a
//!   stealth-manager error reads as "not invisible"/zero strength (fails open
//!   to visible), while an unavailable detection manager reads as `None`
//!   (fails closed to not-detected). The detection lock is held while the
//!   player's unit roster is read, exactly as before.

use std::sync::{Arc, RwLock, RwLockReadGuard};

use game_engine::common::system::radar::get_radar_system;
use generals_sim::shroud::{
    ObjectID, ShroudLosObstacle, ShroudManager, ShroudObjectSight, ShroudStealthQueries,
    ShroudWorldQueries,
};

use crate::common::{Coord3D, KindOf};
use crate::object_manager::{ObjectManager, get_object_manager};
use crate::system::detection_manager::{DetectionModifier, get_detection_manager};
use crate::system::stealth_manager::get_stealth_manager;
use crate::terrain::get_terrain_logic;

/// Live `ShroudWorldQueries` bound to the driving instance's `ObjectManager`
/// — the same handle the original `update` locked.
pub struct ShroudHostQueries {
    manager_arc: Arc<RwLock<ObjectManager>>,
}

impl ShroudHostQueries {
    pub fn new() -> Self {
        Self {
            manager_arc: get_object_manager(),
        }
    }
}

impl Default for ShroudHostQueries {
    fn default() -> Self {
        Self::new()
    }
}

impl ShroudWorldQueries for ShroudHostQueries {
    fn acquire_object_scope(&self) -> Result<Box<dyn ShroudWorldQueries + '_>, String> {
        match self.manager_arc.read() {
            Ok(scope) => Ok(Box::new(ScopedObjectQueries { scope })),
            Err(_) => Err("Failed to acquire ObjectManager read lock".to_string()),
        }
    }

    // Pre-scope queries never run inside `update`; these transient reads keep
    // the trait honest for any direct caller.

    fn objects_owned_by_player(&self, player_id: u32) -> Vec<ObjectID> {
        self.manager_arc
            .read()
            .map(|mgr| mgr.get_objects_owned_by_player(player_id))
            .unwrap_or_default()
    }

    fn all_object_ids(&self) -> Vec<ObjectID> {
        self.manager_arc
            .read()
            .map(|mgr| mgr.all_object_ids())
            .unwrap_or_default()
    }

    fn is_vision_spied_by_player(&self, object_id: ObjectID, player_id: u32) -> bool {
        self.manager_arc
            .read()
            .map(|mgr| vision_spied(&mgr, object_id, player_id))
            .unwrap_or(false)
    }

    fn object_sight(&self, object_id: ObjectID) -> Option<ShroudObjectSight> {
        self.manager_arc
            .read()
            .ok()
            .and_then(|mgr| object_sight(&mgr, object_id))
    }

    fn is_terrain_los_clear(&self, from: &Coord3D, to: &Coord3D) -> bool {
        terrain_los_clear(from, to)
    }

    fn objects_in_radius(&self, center: Coord3D, radius: f32) -> Vec<ObjectID> {
        self.manager_arc
            .read()
            .map(|mgr| mgr.find_objects_in_radius(center, radius))
            .unwrap_or_default()
    }

    fn los_obstacle(&self, object_id: ObjectID) -> Option<ShroudLosObstacle> {
        self.manager_arc
            .read()
            .ok()
            .and_then(|mgr| los_obstacle(&mgr, object_id))
    }
}

/// `ObjectManager` read-scope view — holds the guard the original `update`
/// held for the whole pass and answers through it without re-locking.
struct ScopedObjectQueries<'a> {
    scope: RwLockReadGuard<'a, ObjectManager>,
}

impl ShroudWorldQueries for ScopedObjectQueries<'_> {
    fn acquire_object_scope(&self) -> Result<Box<dyn ShroudWorldQueries + '_>, String> {
        // `update` acquires once on the outer view; a scoped view is never
        // asked for a nested scope.
        Err("ShroudManager object scope already acquired".to_string())
    }

    fn objects_owned_by_player(&self, player_id: u32) -> Vec<ObjectID> {
        self.scope.get_objects_owned_by_player(player_id)
    }

    fn all_object_ids(&self) -> Vec<ObjectID> {
        self.scope.all_object_ids()
    }

    fn is_vision_spied_by_player(&self, object_id: ObjectID, player_id: u32) -> bool {
        vision_spied(&self.scope, object_id, player_id)
    }

    fn object_sight(&self, object_id: ObjectID) -> Option<ShroudObjectSight> {
        object_sight(&self.scope, object_id)
    }

    fn is_terrain_los_clear(&self, from: &Coord3D, to: &Coord3D) -> bool {
        terrain_los_clear(from, to)
    }

    fn objects_in_radius(&self, center: Coord3D, radius: f32) -> Vec<ObjectID> {
        self.scope.find_objects_in_radius(center, radius)
    }

    fn los_obstacle(&self, object_id: ObjectID) -> Option<ShroudLosObstacle> {
        los_obstacle(&self.scope, object_id)
    }
}

/// C++ SpyVision: object shares its vision with `player_id`. Any unreadable
/// record counts as not-spied, matching the original's skip-on-lock-error.
fn vision_spied(manager: &ObjectManager, object_id: ObjectID, player_id: u32) -> bool {
    let Some(slot) = manager.get_object(object_id) else {
        return false;
    };
    let Ok(instance) = slot.read() else {
        return false;
    };
    let base_arc = instance.base();
    let Ok(base) = base_arc.read() else {
        return false;
    };
    base.is_vision_spied_by_player(player_id)
}

/// Viewer/target sight fields. `None` mirrors the original `continue` on an
/// unreadable slot; a missing base read still yields the position/eye with
/// the original's `unwrap_or(0.0)` range fallback.
fn object_sight(manager: &ObjectManager, object_id: ObjectID) -> Option<ShroudObjectSight> {
    let slot = manager.get_object(object_id)?;
    let instance = slot.read().ok()?;
    let position = *instance.get_position();
    let shroud_clearing_range = instance
        .base()
        .read()
        .map(|base| base.get_shroud_clearing_range())
        .unwrap_or(0.0);
    let max_eye_height = instance.get_geometry_info().get_max_height_above_position();
    Some(ShroudObjectSight {
        position,
        max_eye_height,
        shroud_clearing_range,
    })
}

/// Opaque-sampler fields for one candidate. `None` subsumes every original
/// `continue`: unreadable slot/base, destroyed, `CanSeeThrough`, and anything
/// that is not a Structure, Bridge, or Barrier.
fn los_obstacle(manager: &ObjectManager, object_id: ObjectID) -> Option<ShroudLosObstacle> {
    let slot = manager.get_object(object_id)?;
    let instance = slot.read().ok()?;
    let base_arc = instance.base();
    let obj = base_arc.read().ok()?;

    if obj.is_destroyed() || obj.is_kind_of(KindOf::CanSeeThrough) {
        return None;
    }
    if !(obj.is_structure() || obj.is_kind_of(KindOf::Bridge) || obj.is_kind_of(KindOf::Barrier)) {
        return None;
    }

    let geom = obj.get_geometry_info();
    let bounds = geom.bounds();
    Some(ShroudLosObstacle {
        position: geom.position,
        bounding_circle_radius: geom.get_bounding_circle_radius(),
        bounds_min_z: bounds.min.z,
        bounds_max_z: bounds.max.z,
    })
}

/// Original terrain-check semantics: a lock failure skips the check entirely,
/// so the ray stays clear rather than blocking sight.
fn terrain_los_clear(from: &Coord3D, to: &Coord3D) -> bool {
    get_terrain_logic()
        .read()
        .map(|terrain| terrain.is_clear_line_of_sight(from, to))
        .unwrap_or(true)
}

/// Stealth/detection answers from the live GameLogic managers.
#[derive(Debug, Default, Clone, Copy)]
pub struct ShroudHostStealthQueries;

impl ShroudStealthQueries for ShroudHostStealthQueries {
    /// Stealth lock errors and unregistered objects count as "not invisible" —
    /// the original fails open to visible.
    fn is_invisible_to_player(&self, object_id: ObjectID, player_id: u32) -> bool {
        let hold = get_stealth_manager();
        match hold.lock() {
            Ok(mgr) => mgr
                .is_invisible_to_player(object_id, player_id as usize)
                .unwrap_or(false),
            Err(_) => false,
        }
    }

    fn stealth_strength(&self, object_id: ObjectID) -> f32 {
        let hold = get_stealth_manager();
        match hold.lock() {
            Ok(mgr) => mgr
                .get_stealth_strength(object_id)
                .map(|strength| strength.value())
                .unwrap_or(0.0),
            Err(_) => 0.0,
        }
    }

    /// The detection lock is acquired first and held while the player's unit
    /// roster is read — the original's acquisition order.
    fn any_unit_detects_stealth(&self, player_id: u32, stealth_strength: f32) -> Option<bool> {
        let hold = get_detection_manager();
        let detection_mgr = match hold.lock() {
            Ok(mgr) => mgr,
            Err(_) => return None,
        };

        let player_units = match get_object_manager().read() {
            Ok(obj_mgr) => obj_mgr.get_objects_owned_by_player(player_id),
            Err(_) => Vec::new(),
        };

        for detector_id in player_units {
            let modifier = DetectionModifier::default();
            if let Ok(true) =
                detection_mgr.can_detect_stealth(detector_id, stealth_strength, modifier)
            {
                return Some(true);
            }
        }
        Some(false)
    }
}

/// GameLogic refresh conveniences removed from the sim-owned `ShroudManager`.
///
/// These wrappers resolve the driving instance's local player, frame clock,
/// and radar — ambient handles the sim type no longer touches. The
/// parameterized originals (`refresh_shroud_for_local_player_into`,
/// `refresh_radar_shroud_for_player_into`) stay inherent; `update`,
/// `replace_state`, and `can_see_object_with_stealth` take explicit world
/// arguments at their call sites instead.
pub trait ShroudManagerHostExt {
    /// Refresh the driving instance's local-player shroud at its own clock.
    fn refresh_shroud_for_local_player(&mut self);
    /// Same refresh at an explicit frame (save/load owner borrow paths).
    fn refresh_shroud_for_local_player_at_frame(&mut self, frame: u32);
    /// C++ `PartitionManager::refreshShroudForLocalPlayer` for a host player id.
    fn refresh_radar_shroud_for_player(&mut self, player_id: u32);
}

impl ShroudManagerHostExt for ShroudManager {
    fn refresh_shroud_for_local_player(&mut self) {
        self.refresh_shroud_for_local_player_at_frame(crate::helpers::TheGameLogic::get_frame());
    }

    fn refresh_shroud_for_local_player_at_frame(&mut self, frame: u32) {
        let local_index = crate::player::player_list()
            .read()
            .map(|list| list.get_local_player_index())
            .unwrap_or(crate::player::PLAYER_INDEX_INVALID);
        // The original only takes the radar write lock when there is a local
        // player and an initialized grid to paint.
        let radar_arc = get_radar_system();
        let mut radar = if local_index != crate::player::PLAYER_INDEX_INVALID
            && self.has_shroud_grid()
        {
            radar_arc.write().ok()
        } else {
            None
        };
        self.refresh_shroud_for_local_player_into(frame, local_index, radar.as_deref_mut());
    }

    fn refresh_radar_shroud_for_player(&mut self, player_id: u32) {
        if let Ok(mut radar) = get_radar_system().write() {
            self.refresh_radar_shroud_for_player_into(
                player_id,
                crate::helpers::TheGameLogic::get_frame(),
                &mut radar,
            );
        }
    }
}
