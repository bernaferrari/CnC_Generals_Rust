//! C++ `PartitionData` (`PartitionManager.cpp:1582-1688`).
//!
//! Walks the object's COI cells on the 40wu partition shroud grid and mixes
//! SHROUDED / FOGGED / CLEAR into object shroud, including fogged-enemy,
//! mine, neutral-mobile, and PARTIAL_CLEAR rules.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::common::{KindOf, MAX_PLAYER_COUNT, ObjectShroudStatus, Relationship};
use crate::object::Object;
use crate::object::collide::partition_coi::{do_circle_fill, do_rect_fill, do_small_fill};
use crate::object::collide::partition_manager::{CellCoord, world_partition_manager, PartitionManager};
use crate::object::collide::partition_shroud::PartitionCellShroudCounts;
use crate::player::player_list;
use game_engine::common::system::radar::CellShroudStatus;

/// Per-object seen history and C++ COI visibility rules.
///
/// Visibility is recomputed until cell invalidation is fully wired. Seen history
/// is retained through shared Object queries; the outer Object handle currently
/// requires Sync, so this history remains atomic. It is not a concurrency design
/// for the simulation. No write-only status cache is maintained here.
#[derive(Debug)]
pub(crate) struct PartitionData {
    ever_seen_by_player: [AtomicBool; MAX_PLAYER_COUNT],
}

impl Default for PartitionData {
    fn default() -> Self {
        Self::new()
    }
}

impl PartitionData {
    pub(crate) fn new() -> Self {
        Self {
            ever_seen_by_player: std::array::from_fn(|_| AtomicBool::new(false)),
        }
    }

    /// C++ `PartitionData::getShroudedStatus`.
    pub(crate) fn get_shrouded_status(&self, player_index: i32, object: &Object) -> ObjectShroudStatus {
        if player_index < 0 || player_index as usize >= MAX_PLAYER_COUNT {
            return ObjectShroudStatus::Clear;
        }
        let Some(counts) = object_cell_shroud_counts(player_index, object) else {
            // C++: shroud remains invalid until update. We recompute on every
            // query, so no cached status can survive reset.
            return ObjectShroudStatus::Invalid;
        };

        self.status_from_counts(
            player_index as usize,
            counts,
            object.is_kind_of(KindOf::Immobile),
            object.is_kind_of(KindOf::Mine),
            || viewer_relationship_to_object(player_index, object),
        )
    }

    fn status_from_counts(
        &self,
        idx: usize,
        counts: PartitionCellShroudCounts,
        immobile: bool,
        mine: bool,
        relationship: impl FnOnce() -> Option<Relationship>,
    ) -> ObjectShroudStatus {
        let coi_count = counts.total;
        let shrouded_cells = counts.shrouded;
        let fogged_cells = counts.fogged;
        if coi_count == 0 || shrouded_cells == coi_count {
            self.ever_seen_by_player[idx].store(false, Ordering::Relaxed);
            ObjectShroudStatus::Shrouded
        } else if shrouded_cells + fogged_cells == coi_count {
            let mut fogged = ObjectShroudStatus::Fogged;
            match relationship() {
                Some(Relationship::Neutral) => {
                    if !immobile {
                        fogged = ObjectShroudStatus::Shrouded;
                    }
                }
                _ => {
                    if !(immobile && self.ever_seen_by_player[idx].load(Ordering::Relaxed)) || mine
                    {
                        fogged = ObjectShroudStatus::Shrouded;
                    }
                }
            }
            fogged
        } else if shrouded_cells == 0 && fogged_cells == 0 {
            self.ever_seen_by_player[idx].store(true, Ordering::Relaxed);
            ObjectShroudStatus::Clear
        } else {
            self.ever_seen_by_player[idx].store(true, Ordering::Relaxed);
            ObjectShroudStatus::PartialClear
        }
    }
}

// One world partition manager (C++ `ThePartitionManager`): the shroud grid,
// COI registrations and `m_updatedSinceLastReset` all live in it, so a cell
// walk takes a single read guard and consults nothing else. Cells the grid has
// never seen are shrouded (C++ cells default to zero looker counts).
fn sample_partition_cells(
    primary: Option<&PartitionManager>,
    player_index: i32,
    cells: impl IntoIterator<Item = (i32, i32)>,
) -> PartitionCellShroudCounts {
    match primary {
        Some(pm) => pm.shroud.count_cells(player_index, cells),
        None => PartitionCellShroudCounts::sample(cells, |_, _| CellShroudStatus::Shrouded),
    }
}

fn object_cell_shroud_counts(
    player_index: i32,
    object: &Object,
) -> Option<PartitionCellShroudCounts> {
    let partition = world_partition_manager();
    let primary = partition.read().ok();
    if !primary
        .as_ref()
        .is_some_and(|pm| pm.updated_since_last_reset())
    {
        return None;
    }
    // Borrow registered COIs instead of cloning the array on every query.
    let generated;
    let cells = match primary
        .as_ref()
        .and_then(|pm| pm.object_coi_cells(object.get_id()))
    {
        Some(cells) => cells,
        None => {
            generated = geometry_cells_for_object(object);
            &generated
        }
    };
    Some(sample_partition_cells(
        primary.as_deref(),
        player_index,
        cells.iter().map(|cell| (cell.x, cell.y)),
    ))
}

fn geometry_cells_for_object(object: &Object) -> Vec<CellCoord> {
    let pos = *object.get_position();
    let geom = object.get_geometry_info();
    if geom.get_is_small() {
        do_small_fill(pos.x, pos.y, geom.get_major_radius())
    } else if geom.get_minor_radius() + 0.5 < geom.get_major_radius() {
        do_rect_fill(
            pos.x,
            pos.y,
            geom.get_major_radius(),
            geom.get_minor_radius(),
            object.get_orientation(),
        )
    } else {
        do_circle_fill(pos.x, pos.y, geom.get_major_radius())
    }
}

fn viewer_relationship_to_object(player_index: i32, object: &Object) -> Option<Relationship> {
    let __player_list_arc = player_list();
        let list = __player_list_arc.read().ok()?;
    let player_arc = list.get_player(player_index)?.clone();
    drop(list);
    let player = player_arc.read().ok()?;
    let team_arc = object.get_team()?;
    let team = team_arc.read().ok()?;
    Some(player.get_relationship_with_team(&team))
}
