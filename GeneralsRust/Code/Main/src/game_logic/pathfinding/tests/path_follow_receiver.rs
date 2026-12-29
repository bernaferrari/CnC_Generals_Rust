//! CPP AIPathfind.cpp:5007 receiver occupancy exemption on path following.
use super::super::*;
use crate::game_logic::pathfinding::LineProbe;

fn grid() -> PathfindingGrid {
    PathfindingGrid::new(100.0, 100.0, 10.0)
}

fn stamp(grid: &mut PathfindingGrid, cell: GridPos, receiver: u32, moving: bool) {
    if !moving {
        grid.mark_occupancy(cell, true, receiver, PathfindLayerEnum::Ground);
    }
    grid.mark_occupancy(cell, false, receiver, PathfindLayerEnum::Ground);
}

/// Both stamped actors belong to one player, so each considers the other an
/// ally (C++ `getRelationship == ALLIES` -> `allyFixedCount`).
fn actors() -> crate::game_logic::HostObjectStore {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut objects = crate::game_logic::HostObjectStore::new();
    for id in [7, 8] {
        let mut template = ThingTemplate::new("PathFollowActor");
        template.add_kind_of(KindOf::Vehicle);
        let mut actor = Object::new(template, ObjectId(id), Team::USA);
        actor.owner_player_id = Some(1);
        objects.admit(actor.id, actor);
    }
    objects
}

fn lead(grid: &PathfindingGrid, receiver: Option<u32>, from: GridPos, to: GridPos) -> Vec3 {
    let start = grid.grid_to_world(
        from,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let next = grid.grid_to_world(
        to,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let objects = actors();
    let receiver = receiver.map(|id| LineReceiver {
        mover: objects.read().lookup(&crate::game_logic::ObjectId(id)).unwrap(),
        objects: objects.read(),
    });
    PathfindingSystem::compute_point_on_path_for(
        start,
        &[start, next],
        Some(grid),
        SURFACE_GROUND,
        false,
        None,
        receiver,
    )
}

/// The path-follow line query (`isLinePassable(obj, ..., FALSE, TRUE)`).
fn passable(grid: &PathfindingGrid, receiver: Option<u32>, from: GridPos, to: GridPos) -> bool {
    let objects = actors();
    let receiver = receiver.map(|id| LineReceiver {
        mover: objects.read().lookup(&crate::game_logic::ObjectId(id)).unwrap(),
        objects: objects.read(),
    });
    grid.line_passable_for_receiver(
        from,
        to,
        LineProbe {
            surfaces: SURFACE_GROUND,
            is_crusher: false,
            ignore_obstacle: None,
            receiver,
        },
        true,
    )
}

#[test]
fn path_follow_skips_only_own_fixed_and_moving_footprint() {
    let from = GridPos::new(2, 2);
    let next = GridPos::new(5, 2);
    for moving in [false, true] {
        let mut grid = grid();
        // A two-cell receiver footprint must not block its own line query,
        // including a fixed stamp retained from the path-admission phase.
        stamp(&mut grid, from, 7, moving);
        stamp(&mut grid, GridPos::new(3, 2), 7, moving);
        assert_eq!(
            lead(&grid, Some(7), from, next),
            grid.grid_to_world(
                next,
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
            )
        );
        // isLinePassable without an object runs checkForMovement(NULL), which
        // never reports occupants (AIPathfind.cpp:4982).
        assert_eq!(
            lead(&grid, None, from, next),
            grid.grid_to_world(
                next,
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
            )
        );
    }
}

#[test]
fn path_follow_foreign_fixed_footprint_still_blocks() {
    let mut grid = grid();
    let from = GridPos::new(2, 2);
    let next = GridPos::new(5, 2);
    stamp(&mut grid, from, 7, false);
    stamp(&mut grid, GridPos::new(3, 2), 8, false);
    assert!(!passable(&grid, Some(7), from, next));
    // Even a stale search identifying the blocker cannot admit the caller.
    grid.set_query_seeker_id(8);
    assert!(!passable(&grid, Some(7), from, next));
}

#[test]
fn departing_vehicles_are_exempt_only_for_the_current_enhanced_order() {
    let mut grid = grid();
    let objects = actors();
    let from = GridPos::new(2, 2);
    let to = GridPos::new(5, 2);
    stamp(&mut grid, GridPos::new(3, 2), 8, false);
    let group = [ObjectId(7), ObjectId(8), ObjectId(8)];
    for (enhanced, units, clear) in [
        (false, &group[..], false),
        (true, &group[..], true),
        (true, &group[..1], false),
        (true, &group[..], true),
        (true, &[], false),
    ] {
        grid.courtesy = enhanced;
        grid.set_departing(units);
        grid.bind_query_occupants(objects.read(), Some(ObjectId(7)));
        assert_eq!(grid.position_occupant_facts(8, 7).is_none(), clear);
        assert_eq!(passable(&grid, Some(7), from, to), clear);
    }
}

#[test]
fn path_follow_receiver_is_independent_of_interleaved_search_identity() {
    let mut grid = grid();
    let first = GridPos::new(2, 2);
    let second = GridPos::new(2, 6);
    let first_next = GridPos::new(5, 2);
    let second_next = GridPos::new(5, 6);
    stamp(&mut grid, first, 7, false);
    stamp(&mut grid, second, 8, false);
    for stale_search in [8, 7, 0, 8] {
        grid.set_query_seeker_id(stale_search);
        assert_eq!(
            lead(&grid, Some(7), first, first_next),
            grid.grid_to_world(
                first_next,
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
            )
        );
        assert_eq!(
            lead(&grid, Some(8), second, second_next),
            grid.grid_to_world(
                second_next,
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
            )
        );
        assert!(!passable(&grid, Some(8), first, first_next));
        assert!(!passable(&grid, Some(7), second, second_next));
    }
}

#[test]
fn path_follow_own_occupancy_does_not_open_terrain_or_pinched_gate() {
    let mut grid = grid();
    let from = GridPos::new(2, 2);
    let next = GridPos::new(5, 2);
    stamp(&mut grid, from, 7, false);
    grid.set_cell_type(from, PathfindCellType::Impassable);
    assert!(!passable(&grid, Some(7), from, next));
    grid.set_cell_type(from, PathfindCellType::Clear);
    grid.set_pinched(from, true);
    assert!(!grid.line_passable_for_receiver(
        from,
        next,
        LineProbe { surfaces: SURFACE_GROUND, is_crusher: false, ignore_obstacle: None, receiver: None },
        false,
    ));
    // The path-follow route deliberately allows pinched cells, as C++ does.
    assert_eq!(
        lead(&grid, Some(7), from, next),
        grid.grid_to_world(
            next,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        )
    );
}

fn flat(grid: &PathfindingGrid, cell: GridPos) -> Vec3 {
    grid.grid_to_world(
        cell,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    )
}

#[test]
fn blocked_lead_on_the_path_still_heads_for_the_next_node() {
    // C++ AIPathfind.cpp:969-993: with neither passable probe, k == 0 moves
    // alongPathDist to the segment end, so the goal is the next node rather
    // than the actor's own projected position (which would never move it).
    let mut grid = grid();
    let from = GridPos::new(2, 2);
    let next = GridPos::new(5, 2);
    grid.set_cell_type(GridPos::new(3, 2), PathfindCellType::Impassable);
    assert!(!passable(&grid, Some(7), from, next));
    assert_eq!(lead(&grid, Some(7), from, next), flat(&grid, next));
}

#[test]
fn blocked_lead_far_off_the_path_heads_for_its_projection() {
    // k == 1 (offset >= 3 cells) leaves alongPathDist at the projection.
    let mut grid = grid();
    let a = flat(&grid, GridPos::new(1, 2));
    let b = flat(&grid, GridPos::new(8, 2));
    let pos = flat(&grid, GridPos::new(4, 6));
    for y in 2..=6 {
        grid.set_cell_type(GridPos::new(4, y), PathfindCellType::Impassable);
        grid.set_cell_type(GridPos::new(6, y), PathfindCellType::Impassable);
    }
    let got = PathfindingSystem::compute_point_on_path_for(
        pos,
        &[a, b],
        Some(&grid),
        SURFACE_GROUND,
        false,
        None,
        None,
    );
    assert_eq!(got, Vec3::new(pos.x, a.y, a.z));
}
