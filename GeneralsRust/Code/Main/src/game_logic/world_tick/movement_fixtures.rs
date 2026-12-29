//! Admitted movement fixtures and route safety checks for the host tests.
use super::*;

pub(super) fn ranger_at(id: u32, pos: Vec3) -> Object {
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(id), Team::USA);
    // Retail infantry carries a current ground Locomotor (C++ "no
    // m_curLocomotor means no motion"); tests then tune its runtime values.
    crate::fixture_content::locomote(
        &mut unit,
        &[
            "Surfaces = GROUND",
            "Speed = 20",
            "TurnRate = 500",
            "Acceleration = 100",
            "Appearance = TWO_LEGS",
        ],
    );
    unit.set_position(pos);
    unit
}

/// A hand-built Object's authored current Locomotor (C++ doLocomotor runs only
/// `if (m_curLocomotor)`): the stated appearance and its surfaces, with the
/// same speed/acceleration/turn values `Object::new` starts from, so tests that
/// tune runtime fields afterwards keep their numbers.
pub(super) fn hand_locomotor(unit: &mut Object, appearance: LocomotorAppearance) {
    hand_locomotor_with(unit, appearance, &[]);
}

/// `hand_locomotor` with an authored template Lift. Lift is a Locomotor INI
/// value (Locomotor::getMaxLift); the mutable cap the tests tune is
/// `Object::max_lift` (Locomotor::setMaxLift), so the template stays above it.
pub(super) fn hand_lift_locomotor(unit: &mut Object, appearance: LocomotorAppearance) {
    hand_locomotor_with(unit, appearance, &["Lift = 1000000", "LiftDamaged = 1000000"]);
}

pub(super) fn hand_locomotor_with(unit: &mut Object, appearance: LocomotorAppearance, extra: &[&str]) {
    let (surfaces, token) = match appearance {
        LocomotorAppearance::Other => ("GROUND", "OTHER"),
        LocomotorAppearance::LegsTwo => ("GROUND", "TWO_LEGS"),
        LocomotorAppearance::WheelsFour => ("GROUND", "FOUR_WHEELS"),
        LocomotorAppearance::Treads => ("GROUND", "TREADS"),
        LocomotorAppearance::Hover => ("GROUND WATER", "HOVER"),
        LocomotorAppearance::Wings => ("AIR", "WINGS"),
        LocomotorAppearance::Thrust => ("AIR", "THRUST"),
        LocomotorAppearance::Motorcycle => ("GROUND", "MOTORCYCLE"),
        LocomotorAppearance::Climber => ("GROUND CLIFF", "CLIMBER"),
    };
    let surfaces = format!("Surfaces = {surfaces}");
    let appearance = format!("Appearance = {token}");
    let mut fields = vec![
        surfaces.as_str(),
        "Speed = 10",
        "SpeedDamaged = 5",
        "Acceleration = 5",
        "AccelerationDamaged = 2.5",
        "TurnRate = 180",
        "TurnRateDamaged = 90",
        appearance.as_str(),
    ];
    fields.extend_from_slice(extra);
    crate::fixture_content::locomote(unit, &fields);
}

// A current locomotor is required by C++ isDoingGroundMovement; appearance
// and surface flags alone do not admit a mobile unit.
pub(super) fn bind_fixture_locomotor(unit: &mut Object, name: &str) {
    use crate::game_logic::locomotor_bootstrap::{
        apply_host_locomotor_binding, fixture_locomotor_binding,
    };
    let binding = fixture_locomotor_binding(name).expect("authored fixture locomotor");
    unit.motion.locomotor.locomotor_set_names = vec![name.to_owned()];
    unit.motion.locomotor.cur_locomotor_name = Some(name.to_owned());
    apply_host_locomotor_binding(unit, &binding);
    assert_eq!(unit.motion.locomotor.cur_locomotor_name.as_deref(), Some(name));
    assert_eq!(unit.motion.locomotor.locomotor_surfaces, binding.locomotor_surfaces);
}

/// Match C++ getRadiusAndCenter/worldToCell before testing a blocked route.
pub(super) fn admitted_cell_position(logic: &GameLogic, unit: &Object, point: Vec3) -> Vec3 {
    let grid = &logic.pathfinding_system.grid;
    let (_, center) = PathfindingGrid::radius_and_center(unit.display.selection_radius, grid.grid_size());
    let cell = grid.world_to_grid(point);
    // Stay within the admitted cell, near its forward edge. This lets a
    // sub-20-unit order cross an intervening 10-unit column rather than put
    // the goal in the wall, where C++ destination adjustment may succeed.
    let position = ({
        let ground_owner = logic.services.world_services.terrain();
        let ground_loan = crate::read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            logic.scenario.map_load.map_loaded,
            logic.battle.terrain.as_ref(),
            &*grid,
        );
        grid.adjust_coord_to_ground_cell(cell, center, &ground_source)
    }) + Vec3::new(grid.grid_size() * 0.4, 0.0, 0.0);
    assert_eq!(grid.cell_for_unit_position(position, center), cell);
    assert_eq!(grid.world_to_grid(position), cell);
    position
}

pub(super) fn assert_reachable_side_of_wall(logic: &GameLogic, unit: &Object, wall_x: i32) {
    let grid = &logic.pathfinding_system.grid;
    // The request normalizes an unspecified surface mask to ground. An
    // adjusted goal may be reachable without attempting findClosestPath.
    let surfaces = if unit.motion.locomotor.locomotor_surfaces == 0 {
        generals_sim::pathfinding::SURFACE_GROUND
    } else {
        unit.motion.locomotor.locomotor_surfaces
    };
    assert!(
        !unit.movement.path.is_empty(),
        "reachable prefix must be retained"
    );
    for point in unit.movement.path.iter() {
        let cell = grid.world_to_grid(*point);
        assert!(
            cell.x < wall_x,
            "path node crossed sealed column: {point:?}"
        );
        assert!(
            grid.cell_passable_for_ignoring(cell, surfaces, false, Some(unit.id.0)),
            "path node is impassable: {cell:?}"
        );
    }
    for segment in unit.movement.path.coords().windows(2) {
        let steps = ((segment[1] - segment[0]).length() / (grid.grid_size() * 0.25))
            .ceil()
            .max(1.0) as usize;
        for step in 0..=steps {
            let point = segment[0].lerp(segment[1], step as f32 / steps as f32);
            let cell = grid.world_to_grid(point);
            assert!(cell.x < wall_x, "route crossed sealed column: {point:?}");
            assert!(
                grid.cell_passable_for_ignoring(cell, surfaces, false, Some(unit.id.0)),
                "closest route contains an impassable cell: {cell:?}"
            );
        }
    }
    if let Some(target) = unit.movement.target_position {
        assert!(
            grid.world_to_grid(target).x < wall_x,
            "direct target crosses wall"
        );
    }
}

pub(super) fn seal_column(logic: &mut GameLogic, cell_x: i32) {
    // Cover every valid row, independent of world size and grid resolution.
    for y in 0..logic.pathfinding_system.grid.height() {
        logic
            .pathfinding_system
            .grid
            .set_blocked(GridPos::new(cell_x, y), true);
    }
}
