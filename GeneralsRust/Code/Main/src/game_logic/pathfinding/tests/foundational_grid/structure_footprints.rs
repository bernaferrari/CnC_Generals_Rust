use super::*;
use crate::game_logic::pathfinding::ObstacleStamp;

/// C++ classifyObjectFootprint box raster: `numStepsX =
/// REAL_TO_INT_CEIL(2*halfsizeX/STEP_SIZE)` (AIPathfind.cpp:4201-4204). The
/// almost-one add in `fast_float_ceil` (BaseType.h:204-210) turns an integral
/// 2.0 into three samples, so a 10x10 box at (50,50) reaches cell row 4.
#[test]
fn box_footprint_steps_use_source_real_to_int_ceil() {
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(12, 12);
    let mut template = ThingTemplate::new("IntegralBox");
    template.add_kind_of(KindOf::Structure).set_health(100.0);
    template.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        authored: true,
        major_radius: 5.0,
        minor_radius: 5.0,
        ..Default::default()
    };
    let mut object = Object::new(template, ObjectId(1), Team::USA);
    object.set_position(Vec3::new(50.0, 0.0, 50.0));
    g.classify_object_footprint(
        &object,
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    )
    .expect("box footprint stamps cells");
    for x in [4, 5] {
        for y in [4, 5] {
            assert_eq!(
                g.cell_type(GridPos::new(x, y)),
                PathfindCellType::Obstacle,
                "cell ({x},{y}) is sampled by the third source step"
            );
        }
    }
    assert_eq!(g.cell_type(GridPos::new(6, 5)), PathfindCellType::Clear);
}

#[test]
fn rotated_wall_stamps_match_the_physical_hull_and_clear_on_removal() {
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut template = ThingTemplate::new("LongWall");
    template.add_kind_of(KindOf::Structure).set_health(100.0);
    template.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        authored: true,
        major_radius: 45.0,
        minor_radius: 6.0,
        ..Default::default()
    };
    let mut wall = Object::new(template, ObjectId(21), Team::USA);
    wall.set_position(Vec3::new(125.0, 0.0, 125.0));
    let ground = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
    for sign in [-1.0, 1.0] {
        wall.set_orientation(sign * std::f32::consts::FRAC_PI_4);
        let mut grid = open_grid(25, 25);
        let along = wall.unit_direction_vector_2d() * 40.0;
        let face = grid.world_to_grid(wall.get_position() + Vec3::new(along.x, 0., along.y));
        let mirrored = grid.world_to_grid(wall.get_position() + Vec3::new(along.x, 0., -along.y));
        let bounds = grid.classify_object_footprint(&wall, false, &ground).unwrap();
        assert!(grid.is_static_blocked(face));
        assert!(!grid.is_static_blocked(mirrored));
        let cells = grid.obstacle_cells_owned(wall.id.0).collect::<Vec<_>>();
        assert_eq!(
            grid.classify_object_footprint_change(&wall, false, &ground, false),
            Some(bounds),
        );
        assert!(grid.obstacle_cells_owned(wall.id.0).next().is_none());

        assert_eq!(grid.create_wall_from_object(&wall), Some(bounds));
        assert_eq!(grid.obstacle_cells_owned(wall.id.0).count(), cells.len());
        assert!(cells.iter().all(|&cell| grid.is_static_blocked(cell)));
        assert_eq!(grid.remove_wall_from_object(&wall), Some(bounds));
        assert!(cells.iter().all(|&cell| !grid.is_static_blocked(cell)));
    }
}

#[test]
fn rotated_fence_starts_at_its_authored_post_and_extends_forward() {
    let mut grid = open_grid(25, 25);
    let set_fence = |grid: &mut PathfindingGrid, insert| {
        grid.classify_fence_world(
            Vec3::new(125.0, 0.0, 125.0),
            std::f32::consts::FRAC_PI_4,
            60.0,
            0.0,
            ObstacleStamp { is_transparent: false, object_id: 22, owner_player: None, team: None, as_rubble: false },
            insert,
        )
    };
    let end = GridPos::new(15, 9);
    let bounds = set_fence(&mut grid, true).unwrap();
    assert!(grid.is_obstacle_fence(end));
    assert!(!grid.is_static_blocked(GridPos::new(15, 15)), "reflected yaw");
    assert!(!grid.is_static_blocked(GridPos::new(9, 15)), "behind the post");
    assert_eq!(set_fence(&mut grid, false), Some(bounds));
    assert!(!grid.is_static_blocked(end));
}
