//! Crowd navigation integration through a live CommandExecutor group move:
//! shared flow-field stamping, cost-based slot assignment, zero-crossing
//! formation goals, and the Classic-mode opt-out.

fn crowd_fixture(
    count: usize,
    spacing: f32,
) -> (
    crate::game_logic::GameLogic,
    Vec<crate::game_logic::ObjectId>,
) {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("CrowdInf");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("CrowdInf".to_string(), tpl);
    let ids: Vec<_> = (0..count)
        .map(|i| {
            logic
                .create_object(
                    "CrowdInf",
                    Team::USA,
                    Vec3::new((i as f32 - count as f32 / 2.0) * spacing, 0.0, 0.0),
                )
                .unwrap()
        })
        .collect();
    (logic, ids)
}

fn segments_cross_2d(a0: glam::Vec3, a1: glam::Vec3, b0: glam::Vec3, b1: glam::Vec3) -> bool {
    let d = |x0: f32, y0: f32, x1: f32, y1: f32, x2: f32, y2: f32| {
        (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0)
    };
    let d1 = d(b0.x, b0.z, b1.x, b1.z, a0.x, a0.z);
    let d2 = d(b0.x, b0.z, b1.x, b1.z, a1.x, a1.z);
    let d3 = d(a0.x, a0.z, a1.x, a1.z, b0.x, b0.z);
    let d4 = d(a0.x, a0.z, a1.x, a1.z, b1.x, b1.z);
    ((d1 > 0.0) != (d2 > 0.0))
        && ((d3 > 0.0) != (d4 > 0.0))
        && d1.abs() > 1e-6
        && d2.abs() > 1e-6
        && d3.abs() > 1e-6
        && d4.abs() > 1e-6
}

#[test]
fn enhanced_group_move_stamps_shared_flow_hint_and_zero_crossing_slots() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use generals_sim::world_rules::MotionRules;
    use glam::Vec3;

    // Spacing 12 > the 10-unit pathing cell so distinct slots never
    // quantize onto the same cell-center path node.
    let (mut logic, ids) = crowd_fixture(8, 12.0);
    logic.motion_rules = MotionRules::Enhanced;
    // Long move: rigid translation cannot preserve spacing over this
    // distance, so the cost-based slot assignment path runs.
    let starts: Vec<_> = ids
        .iter()
        .map(|id| logic.host_object(*id).unwrap().get_position())
        .collect();
    let dest = Vec3::new(0.0, 0.0, 200.0);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(matches!(exec.execute_move(&ids, dest), Ok(CommandResult::Success)));
    }
    let hint = logic.host_object(ids[0]).unwrap().crowd_flow_goal;
    assert!(hint.is_some(), "enhanced crowd move stamps the flow hint");
    let mut slots = Vec::new();
    for id in &ids {
        let unit = logic.host_object(*id).unwrap();
        assert_eq!(unit.crowd_flow_goal, hint, "one shared field per group");
        assert!(!unit.movement.path.is_empty(), "unit {id:?} has a path");
        // The assigned formation slot is the unit's requested destination;
        // path end nodes are cell-quantized by design and unsuitable for
        // slot identity.
        slots.push(unit.requested_destination.expect("assigned slot"));
    }
    // Unique slots.
    for i in 0..slots.len() {
        for j in (i + 1)..slots.len() {
            let d = (slots[i] - slots[j]).length();
            assert!(d > 0.5, "slots {i}/{j} overlap ({d})");
        }
    }
    // Zero crossing travel segments.
    let mut crossings = 0;
    for i in 0..ids.len() {
        for j in (i + 1)..ids.len() {
            if segments_cross_2d(starts[i], slots[i], starts[j], slots[j]) {
                crossings += 1;
            }
        }
    }
    assert_eq!(crossings, 0, "no crossing member-to-slot segments");
}

#[test]
fn classic_group_move_never_stamps_flow_hint() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use generals_sim::world_rules::MotionRules;
    use glam::Vec3;

    let (mut logic, ids) = crowd_fixture(8, 8.0);
    logic.motion_rules = MotionRules::Classic;
    let dest = Vec3::new(0.0, 0.0, 200.0);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(matches!(exec.execute_move(&ids, dest), Ok(CommandResult::Success)));
    }
    for id in &ids {
        assert_eq!(
            logic.host_object(*id).unwrap().crowd_flow_goal,
            None,
            "Classic stays C++ identical: no crowd-flow hints"
        );
    }
}

#[test]
fn obstructed_group_move_skips_blocked_slots_without_failing() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use generals_sim::pathfinding::PathfindCellType;
    use generals_sim::world_rules::MotionRules;
    use glam::Vec3;

    let (mut logic, ids) = crowd_fixture(6, 8.0);
    logic.motion_rules = MotionRules::Enhanced;
    // Wall across the straight lines of more than half the group forces the
    // rigid translation to give up; a gap at the far right keeps the goal
    // reachable. A blocked cell right at the destination must be skipped
    // individually without failing the whole group move.
    let dest = Vec3::new(0.0, 0.0, 150.0);
    {
        let grid = &mut logic.pathfinding_system.grid;
        for wx in (-60..=60).step_by(10) {
            for wz in [60.0, 70.0] {
                if wx == 60 {
                    continue; // gap at the far right edge
                }
                let cell = grid.world_to_grid(Vec3::new(wx as f32 + 5.0, 0.0, wz));
                grid.set_cell_type(cell, PathfindCellType::Impassable);
            }
        }
        let cell = grid.world_to_grid(dest);
        grid.set_cell_type(cell, PathfindCellType::Impassable);
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        let result = exec.execute_move(&ids, dest);
        assert!(
            matches!(result, Ok(CommandResult::Success)),
            "one blocked destination cell never fails the whole group: {result:?}"
        );
    }
    let mut any_path = false;
    for id in &ids {
        let unit = logic.host_object(*id).unwrap();
        if !unit.movement.path.is_empty() {
            any_path = true;
        }
        assert!(unit.crowd_flow_goal.is_some());
    }
    assert!(any_path, "at least some members received paths around the wall");
}
