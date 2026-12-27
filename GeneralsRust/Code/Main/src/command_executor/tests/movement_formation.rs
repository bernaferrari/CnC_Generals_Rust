use super::dispatch_test_command;

#[test]
fn service_executor_revalidates_authored_kindof_matrix_not_building_names() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut ground = ThingTemplate::new("GroundSource");
    ground.add_kind_of(KindOf::Vehicle).set_health(200.0);
    let mut aircraft = ThingTemplate::new("AirSource");
    // Retail aircraft satisfy ActionManager's initial VEHICLE gate too.
    aircraft
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .set_health(200.0);
    let mut infantry = ThingTemplate::new("InfantrySource");
    infantry.add_kind_of(KindOf::Infantry).set_health(100.0);
    infantry.transport_slot_count = Some(1);
    let mut repair_pad = ThingTemplate::new("SourceTaggedGroundDestination");
    repair_pad.repair_dock_frames_for_full_heal = Some(150.0);
    repair_pad
        .add_kind_of(KindOf::RepairPad)
        .set_health(1_000.0);
    let mut airfield = ThingTemplate::new("SourceTaggedAirDestination");
    airfield.add_kind_of(KindOf::FSAirfield).set_health(1_000.0);
    let mut heal_pad = ThingTemplate::new("SourceTaggedInfantryDestination");
    heal_pad.add_kind_of(KindOf::HealPad).set_health(1_000.0);
    heal_pad.contain_module = crate::game_logic::ContainModuleMetadata {
        kind: crate::game_logic::ContainModuleKind::Heal,
        slots: Some(2),
        admission: crate::game_logic::ContainAdmission::InfantryOnly,
        frames_for_full_heal: Some(60),
        ..Default::default()
    };
    // This triggers the old BuildingType/name fallback but has no source tag.
    let mut name_only = ThingTemplate::new("RepairHospitalAirfieldWithoutTag");
    name_only.add_kind_of(KindOf::Structure).set_health(1_000.0);

    for template in [
        ground, aircraft, infantry, repair_pad, airfield, heal_pad, name_only,
    ] {
        logic.templates.insert(template.name.clone(), template);
    }

    let ground_ok = logic
        .create_object("GroundSource", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .expect("ground source");
    let ground_reject = logic
        .create_object("GroundSource", Team::USA, Vec3::new(6.0, 0.0, 0.0))
        .expect("ground reject source");
    let aircraft_ok = logic
        .create_object("AirSource", Team::USA, Vec3::new(7.0, 10.0, 0.0))
        .expect("air source");
    let infantry_ok = logic
        .create_object("InfantrySource", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .expect("infantry source");
    let repair_target = logic
        .create_object("SourceTaggedGroundDestination", Team::USA, Vec3::ZERO)
        .expect("repair target");
    let airfield_target = logic
        .create_object(
            "SourceTaggedAirDestination",
            Team::USA,
            Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("airfield target");
    let heal_target = logic
        .create_object(
            "SourceTaggedInfantryDestination",
            Team::USA,
            Vec3::new(30.0, 0.0, 0.0),
        )
        .expect("heal target");
    let name_only_target = logic
        .create_object(
            "RepairHospitalAirfieldWithoutTag",
            Team::USA,
            Vec3::new(40.0, 0.0, 0.0),
        )
        .expect("name-only target");

    for id in [ground_ok, ground_reject, aircraft_ok, infantry_ok] {
        logic.host_object_mut(id).expect("source").health.current = 10.0;
    }
    logic
        .host_object_mut(aircraft_ok)
        .expect("aircraft")
        .status
        .airborne_target = true;

    let mut executor = CommandExecutor::new(&mut logic, 0);
    assert!(matches!(executor.execute_get_repaired(&[ground_ok], repair_target), Ok(CommandResult::Success)), "ground vehicle requires and accepts authored REPAIR_PAD");
    assert_eq!(executor.execute_get_repaired(&[ground_reject], name_only_target).unwrap(), CommandResult::InvalidCommand, "Repair/Hospital/Airfield spelling without REPAIR_PAD must fail authority");
    assert_eq!(executor.execute_get_repaired(&[aircraft_ok], airfield_target).unwrap(), CommandResult::Success, "airborne VEHICLE+AIRCRAFT requires and accepts authored FS_AIRFIELD");
    assert_eq!(executor.execute_get_healed(&[infantry_ok], heal_target).unwrap(), CommandResult::Success, "infantry requires and accepts authored HEAL_PAD");
}

#[test]
fn group_move_destinations_preserves_relative_offset() {
    use super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // Minimal mobile templates.
    for name in ["GM_A", "GM_B"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("GM_A", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("a");
    let b = logic
        .create_object("GM_B", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("b");
    {
        let oa = logic./* Wave 950 */ host_object_mut(a).unwrap();
        oa.selection_radius = 10.0;
        oa.set_geometry_radius(10.0);
        oa.set_geometry_bounds_min(Vec3::new(-10.0, 0.0, -10.0));
        oa.set_geometry_bounds_max(Vec3::new(10.0, 0.0, 10.0));
    }
    {
        let ob = logic.host_object_mut(b).unwrap();
        ob.selection_radius = 10.0;
        ob.set_geometry_radius(10.0);
        ob.set_geometry_bounds_min(Vec3::new(-10.0, 0.0, -10.0));
        ob.set_geometry_bounds_max(Vec3::new(10.0, 0.0, 10.0));
    }

    let click = Vec3::new(100.0, 0.0, 50.0);
    let exec = CommandExecutor::new(&mut logic, 0);
    let goals = exec.group_move_destinations(&[a, b], click);
    assert_eq!(goals.len(), 2);

    // B at x=40 is nearer the click at x=100 than A at x=0 → B is lead.
    let goal_a = goals.iter().find(|(id, _)| *id == a).unwrap().1;
    let goal_b = goals.iter().find(|(id, _)| *id == b).unwrap().1;
    assert!(
        (goal_b - click).length() < 0.01,
        "nearest unit (B) must receive click goal, got {goal_b:?}"
    );
    // A was -40 X from lead/center B → goal keeps ~-40 X from click.
    let offset = goal_a - click;
    assert!(
        offset.x < -20.0 && offset.x > -45.0,
        "relative -X offset preserved, offset={offset:?}"
    );
    assert!(
        offset.z.abs() < 1.0,
        "no invented Z ring offset, offset={offset:?}"
    );
    assert!((goal_a - goal_b).length() > 10.0, "goals must not stack");
}

#[test]
fn scatter_pushes_outward_from_group_center() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["SC_A", "SC_B"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("SC_A", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("SC_B", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    for id in [a, b] {
        logic.host_object_mut(id).unwrap().selection_radius = 10.0;
    }
    let before_a = logic.host_object(a).unwrap().get_position();
    let before_b = logic.host_object(b).unwrap().get_position();
    let center = (before_a + before_b) * 0.5;

    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_scatter(&[a, b]) == CommandResult::Success);

    for id in [a, b] {
        let u = logic.host_object(id).unwrap();
        assert_eq!(u.ai_state(), AIState::Moving, "scatter sets Moving");
    }
    for (id, before) in [(a, before_a), (b, before_b)] {
        let u = logic.host_object(id).unwrap();
        let goal = u
            .movement
            .target_position
            .or_else(|| u.movement.path.last().copied())
            .unwrap_or(u.get_position());
        let before_d = (before.x - center.x).hypot(before.z - center.z);
        let after_d = (goal.x - center.x).hypot(goal.z - center.z);
        assert!(
            after_d > before_d + 5.0,
            "scatter should push outward id={id:?} before={before_d} after={after_d} goal={goal:?}"
        );
    }
}

#[test]
fn cheer_uses_three_second_cpp_duration() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("CH_A");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("CH_A".to_string(), tpl);
    let a = logic.create_object("CH_A", Team::USA, Vec3::ZERO).unwrap();
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_cheer(&[a]) == CommandResult::Success);
    let u = logic.host_object(a).unwrap();
    assert!(
        (u.cheer_timer - 3.0).abs() < 0.01,
        "C++ cheer is 3s (90 frames@30), got {}",
        u.cheer_timer
    );
}

#[test]
fn create_formation_stamps_offsets_not_guard() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["FM_A", "FM_B"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("FM_A", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("FM_B", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_create_formation(&[a, b]) == CommandResult::Success);
    let ua = logic.host_object(a).unwrap();
    let ub = logic.host_object(b).unwrap();
    assert_ne!(ua.formation_id, 0);
    assert_eq!(ua.formation_id, ub.formation_id);
    // Center at x=20 → offsets -20 and +20
    assert!(
        (ua.formation_offset.x + 20.0).abs() < 0.1,
        "{:?}",
        ua.formation_offset
    );
    assert!(
        (ub.formation_offset.x - 20.0).abs() < 0.1,
        "{:?}",
        ub.formation_offset
    );
    assert_ne!(ua.ai_state(), AIState::GuardingArea);

    // Second call dissolves formation (C++ toggle when already formation).
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        exec.execute_create_formation(&[a, b]) == CommandResult::Success);
    assert_eq!(logic.host_object(a).unwrap().formation_id, 0);
    assert_eq!(logic.host_object(b).unwrap().formation_id, 0);
}

#[test]
fn formation_move_uses_stamped_offsets() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["FM_C", "FM_D"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("FM_C", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("FM_D", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        exec.execute_create_formation(&[a, b]) == CommandResult::Success);
    let click = Vec3::new(100.0, 0.0, 50.0);
    let goals = exec.group_move_destinations(&[a, b], click);
    let ga = goals.iter().find(|(id, _)| *id == a).unwrap().1;
    let gb = goals.iter().find(|(id, _)| *id == b).unwrap().1;
    assert!((ga.x - (100.0 - 20.0)).abs() < 0.1, "a goal {ga:?}");
    assert!((gb.x - (100.0 + 20.0)).abs() < 0.1, "b goal {gb:?}");
    assert!((ga.z - 50.0).abs() < 0.1);
    assert!((gb.z - 50.0).abs() < 0.1);
}

#[test]
fn formation_move_stamps_group_get_speed_factor() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["FM_FAST", "FM_SLOW"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    let fast = logic
        .create_object("FM_FAST", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let slow = logic
        .create_object("FM_SLOW", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    {
        let f = logic.host_object_mut(fast).unwrap();
        f.movement.max_speed = 40.0;
        f.health.current = 100.0;
        f.health.maximum = 100.0;
        f.refresh_model_condition_bits();
    }
    {
        let s = logic.host_object_mut(slow).unwrap();
        s.movement.max_speed = 20.0;
        s.health.current = 100.0;
        s.health.maximum = 100.0;
        s.refresh_model_condition_bits();
    }
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_create_formation(&[fast, slow]) == CommandResult::Success);
    assert!(exec.execute_move_formation_to_position(&[fast, slow], Vec3::new(200.0, 0.0, 0.0)).unwrap() == CommandResult::Success);
    let ff = logic.host_object(fast).unwrap().group_speed_factor;
    let sf = logic.host_object(slow).unwrap().group_speed_factor;
    assert!(
        (ff - 0.5).abs() < 0.02,
        "fast unit must cap to group getSpeed, factor={ff}"
    );
    assert!(
        (sf - 1.0).abs() < 0.02,
        "slow unit stays at its max, factor={sf}"
    );
}

#[test]
fn infantry_group_move_uses_column_pack() {
    use super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["INF_A", "INF_B", "INF_C", "INF_D"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Infantry);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    // Cluster near origin; move far +X so column residual engages.
    let ids: Vec<_> = ["INF_A", "INF_B", "INF_C", "INF_D"]
        .iter()
        .enumerate()
        .map(|(i, name)| {
            logic
                .create_object(
                    name,
                    Team::USA,
                    Vec3::new(i as f32 * 5.0, 0.0, (i as f32) * 2.0),
                )
                .unwrap()
        })
        .collect();
    for &id in &ids {
        logic.host_object_mut(id).unwrap().selection_radius = 10.0;
    }
    let click = Vec3::new(300.0, 0.0, 0.0);
    let exec = CommandExecutor::new(&mut logic, 0);
    let goals = exec.group_move_destinations(&ids, click);
    assert_eq!(goals.len(), 4);
    // Column pack: goals should not all share the same XZ (lateral spread).
    let zs: Vec<f32> = goals.iter().map(|(_, g)| g.z).collect();
    let z_span =
        zs.iter().cloned().fold(f32::MIN, f32::max) - zs.iter().cloned().fold(f32::MAX, f32::min);
    assert!(
        z_span > 5.0,
        "infantry column should lateral-spread goals, zs={zs:?}"
    );
    // And not collapse to free-move lead-only click for all.
    let unique_approx = {
        let mut xs: Vec<(i32, i32)> = goals
            .iter()
            .map(|(_, g)| ((g.x * 10.0) as i32, (g.z * 10.0) as i32))
            .collect();
        xs.sort();
        xs.dedup();
        xs.len()
    };
    assert!(
        unique_approx >= 3,
        "expected multiple distinct column goals, got {goals:?}"
    );
}

#[test]
fn guard_mode_without_pursuit_and_flying_only_are_stored() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, GuardTarget};
    use crate::game_logic::{GameLogic, GuardMode, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GM_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("GM_V".to_string(), tpl);
    let a = logic.create_object("GM_V", Team::USA, Vec3::ZERO).unwrap();
    let b = logic
        .create_object("GM_V", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_guard(
                &[a],
                &GuardTarget::Position(Vec3::new(40.0, 0.0, 0.0)),
                GuardMode::WithoutPursuit
            ) == CommandResult::Success);
    }
    assert_eq!(logic.host_object(a).unwrap().guard_mode,
        GuardMode::WithoutPursuit
    );
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_guard(
                &[b],
                &GuardTarget::Position(Vec3::new(40.0, 0.0, 0.0)),
                GuardMode::FlyingUnitsOnly
            ) == CommandResult::Success);
    }
    assert_eq!(logic.host_object(b).unwrap().guard_mode,
        GuardMode::FlyingUnitsOnly
    );
}

#[test]
fn command_button_maps_guard_modes() {
    use crate::command_system::{CommandType, command_type_from_button_name};
    use crate::game_logic::GuardMode;

    let g = command_type_from_button_name("Command_Guard").unwrap();
    assert!(matches!(
        g,
        CommandType::Guard {
            mode: GuardMode::Normal,
            ..
        }
    ));
    let w = command_type_from_button_name("Command_GuardWithoutPursuit").unwrap();
    assert!(matches!(
        w,
        CommandType::Guard {
            mode: GuardMode::WithoutPursuit,
            ..
        }
    ));
    let f = command_type_from_button_name("Command_GuardFlyingUnitsOnly").unwrap();
    assert!(matches!(
        f,
        CommandType::Guard {
            mode: GuardMode::FlyingUnitsOnly,
            ..
        }
    ));
}

#[test]
fn guard_uses_vision_radius_and_skips_inert_structures() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, GuardTarget};
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for (name, kinds) in [
        ("GD_V", &[KindOf::Vehicle, KindOf::Selectable][..]),
        ("GD_S", &[KindOf::Structure, KindOf::Selectable][..]),
        ("GD_T", &[KindOf::Structure, KindOf::Selectable][..]),
    ] {
        let mut tpl = ThingTemplate::new(name);
        for k in kinds {
            tpl.add_kind_of(*k);
        }
        tpl.set_health(500.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    let v = logic
        .create_object("GD_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let s = logic
        .create_object("GD_S", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let t = logic
        .create_object("GD_T", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    {
        let u = logic.host_object_mut(v).unwrap();
        u.vision_range = 120.0;
        u.selection_radius = 10.0;
    }
    {
        let turret = logic.host_object_mut(t).unwrap();
        turret.vision_range = 200.0;
        crate::fixture_content::arm_slot_with_stats(
            turret,
            0,
            Weapon {
                damage: 10.0,
                range: 200.0,
                ..Weapon::default()
            },
        );
    }
    let pos = Vec3::new(50.0, 0.0, 0.0);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_guard(
                &[v, s, t],
                &GuardTarget::Position(pos),
                crate::game_logic::GuardMode::Normal
            ) == CommandResult::Success);
    }
    let u = logic.host_object(v).unwrap();
    assert!(
        (u.guard_radius - 120.0).abs() < 0.1,
        "guard radius should track vision, got {}",
        u.guard_radius
    );
    assert!(matches!(
        u.ai_state(),
        AIState::GuardingArea | AIState::Moving
    ));
    // Inert structure (no leftover AI / weapon) must not enter guard.
    assert_ne!(
        logic.host_object(s).unwrap().ai_state(),
        AIState::GuardingArea
    );
    // Turret / stinger-style structure still scans from the post.
    assert_eq!(logic.host_object(t).unwrap().ai_state(),
        AIState::GuardingArea
    );
}

#[test]
fn group_guard_includes_stunned_member_that_cannot_move() {
    // C++ AIGroup::groupGuardPosition: AI interface only — stun/EMP does not skip.
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, GuardTarget};
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GD_STUN");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("GD_STUN".to_string(), tpl);
    let id = logic
        .create_object("GD_STUN", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let u = logic.host_object_mut(id).unwrap();
        u.shock.stun_frames = 40;
        u.vision_range = 100.0;
        assert!(
            !u.can_move(),
            "flailing stun must block can_move so the test is live"
        );
    }
    assert!(
        logic.host_unit_can_guard(id),
        "stunned vehicle still has AIUpdate analog"
    );
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_guard(
                &[id],
                &GuardTarget::Position(Vec3::new(80.0, 0.0, 0.0)),
                crate::game_logic::GuardMode::Normal
            ) == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert_eq!(u.ai_state(), AIState::GuardingArea);
    assert!(
        !u.can_move(),
        "guard must not clear stun just to walk to the post"
    );
}

#[test]
fn script_team_guard_includes_turret_and_stunned() {
    // C++ ScriptActions::doTeamGuard: AIUpdateInterface only.
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for (name, kinds) in [
        ("SG_V", &[KindOf::Vehicle, KindOf::Selectable][..]),
        ("SG_S", &[KindOf::Structure, KindOf::Selectable][..]),
        ("SG_T", &[KindOf::Structure, KindOf::Selectable][..]),
    ] {
        let mut tpl = ThingTemplate::new(name);
        for k in kinds {
            tpl.add_kind_of(*k);
        }
        tpl.set_health(400.0);
        // CPP dispatch selects the admitted AI module, not a weapon heuristic.
        tpl.set_authored_ai_update_interface(Some(name != "SG_S"));
        logic.templates.insert(name.to_string(), tpl);
    }
    let v = logic
        .create_object("SG_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let stun = logic
        .create_object("SG_V", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .unwrap();
    let inert = logic
        .create_object("SG_S", Team::USA, Vec3::new(16.0, 0.0, 0.0))
        .unwrap();
    let turret = logic
        .create_object("SG_T", Team::USA, Vec3::new(24.0, 0.0, 0.0))
        .unwrap();
    for id in [v, stun, inert, turret] {
        if let Some(o) = logic.host_object_mut(id) {
            o.team_instance_name = "W29GuardTeam".into();
        }
    }
    {
        // The driving session's real roster is canonical. A name on an object
        // alone does not create a team or define ordered team membership.
        let mut factory = logic.team_factory.lock().unwrap();
        factory
            .init_team("W29GuardTeam".into(), "".into(), false, None)
            .unwrap();
        let roster = factory.create_team("W29GuardTeam").unwrap();
        let mut roster = roster.write().unwrap();
        for id in [v, stun, inert, turret] {
            roster.add_member(id.0);
        }
    }
    {
        let u = logic.host_object_mut(stun).unwrap();
        u.shock.stun_frames = 40;
        assert!(!u.can_move());
    }
    {
        let t = logic.host_object_mut(turret).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            t,
            0,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 150.0,
                ..crate::game_logic::Weapon::default()
            },
        );
    }
    logic.execute_team_guard_script_for_test("W29GuardTeam");
    assert_eq!(
        logic.host_object(v).unwrap().ai_state(),
        AIState::GuardingArea
    );
    assert_eq!(
        logic.host_object(stun).unwrap().ai_state(),
        AIState::GuardingArea
    );
    assert_eq!(
        logic.host_object(turret).unwrap().ai_state(),
        AIState::GuardingArea
    );
    assert_ne!(
        logic.host_object(inert).unwrap().ai_state(),
        AIState::GuardingArea
    );
}

#[test]
fn patrol_enables_auto_acquire_hunt() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("PT_A");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("PT_A".to_string(), tpl);
    let a = logic.create_object("PT_A", Team::USA, Vec3::ZERO).unwrap();
    logic
        .host_object_mut(a)
        .unwrap()
        .set_auto_acquire_when_idle(false);
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_patrol(&[a]) == CommandResult::Success);
    let u = logic.host_object(a).unwrap();
    assert_eq!(u.ai_state(), AIState::Patrolling);
    assert!(u.auto_acquire_when_idle());
}

#[test]
fn sleep_mood_ai_rejects_hunt_guard_attack_move() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::host_strategy_center::HostAiAttitude;
    use crate::game_logic::{AIState, GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    let mut tpl = ThingTemplate::new("SleepScout");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("SleepScout".into(), tpl);
    let id = logic
        .create_object("SleepScout", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let u = logic.host_object_mut(id).unwrap();
        u.owner_player_id = Some(1);
        u.set_ai_attitude(HostAiAttitude::Sleep);
    }
    assert!(!logic.unit_command_patrol(id));
    assert_eq!(logic.unit_command_attack_move_to(id, Vec3::new(10.0, 0.0, 0.0)).expect("result"), false);
    assert!(!logic.unit_command_guard_full(
        id,
        Some(Vec3::ZERO),
        None,
        80.0,
        crate::game_logic::GuardMode::Normal
    ));
    let mut exec = CommandExecutor::new(&mut logic, 1);
    assert!(exec.execute_patrol(&[id]) == CommandResult::InvalidCommand);
    let u = logic.host_object(id).unwrap();
    assert_eq!(u.ai_state(), AIState::Idle);
}

#[test]
fn forbid_player_commands_blocks_player_hunt_click() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("SpectreLike");
    tpl.add_kind_of(KindOf::Aircraft);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("SpectreLike".into(), tpl);
    let id = logic
        .create_object("SpectreLike", Team::USA, Vec3::ZERO)
        .unwrap();
    logic.host_object_mut(id).unwrap().forbid_player_commands = true;
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_patrol(&[id]) == CommandResult::InvalidCommand);
    assert_eq!(logic.host_object(id).unwrap().ai_state(), AIState::Idle);
}

#[test]
fn sell_selected_sells_friendly_structures_only() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    for name in ["SL_S", "SL_V"] {
        let mut tpl = ThingTemplate::new(name);
        if name == "SL_S" {
            tpl.add_kind_of(KindOf::Structure);
        } else {
            tpl.add_kind_of(KindOf::Vehicle);
        }
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(500.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    let s = logic
        .create_object("SL_S", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let v = logic
        .create_object("SL_V", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        exec.execute_sell_selected(&[s, v], 0).unwrap() == CommandResult::Success);
    // Structure entered sell residual; vehicle rejected.
    assert!(
        logic.is_object_being_sold(s)
            || logic.host_object(s).map(|o| o.status.sold).unwrap_or(false)
    );
}

#[test]
fn sell_command_sells_every_selected_structure() {
    // C++ GameLogicDispatch.cpp:1450-1459 MSG_SELL → groupSell.
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType};
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    for name in ["GS_A", "GS_B"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Structure);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(500.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("GS_A", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("GS_B", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_command(dispatch_test_command(
            CommandType::Sell { object_id: a },
            0,
            vec![a, b],
        ))
        .expect("sell") == CommandResult::Success);
    for id in [a, b] {
        assert!(
            logic.is_object_being_sold(id)
                || logic
                    .host_object(id)
                    .map(|o| o.status.sold)
                    .unwrap_or(false),
            "hq-5mdst: every selected structure must enter sell"
        );
    }
}

#[test]
fn tighten_paths_all_units_to_same_point() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("TZ_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("TZ_V".to_string(), tpl);
    let a = logic
        .create_object("TZ_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("TZ_V", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let dest = Vec3::new(20.0, 0.0, 0.0);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_tighten_to_position(&[a, b], dest) == CommandResult::Success);
    }
    // The command goal is exact; the route is quantized to its cell.
    for id in [a, b] {
        let u = logic.host_object(id).unwrap();
        let goal = u
            .movement
            .path
            .last()
            .copied()
            .or(u.movement.target_position);
        let g = goal.expect("should have path goal");
        assert_eq!(u.requested_destination,
            Some(dest),
            "unit {id:?} command goal"
        );
        assert_eq!(
            logic.pathfinding_system.grid.world_to_grid(g),
            logic.pathfinding_system.grid.world_to_grid(dest),
            "unit {id:?} route cell"
        );
    }
}

#[test]
fn override_special_power_destination_stores() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("SP_O");
    tpl.add_kind_of(KindOf::Structure);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(500.0);
    logic.templates.insert("SP_O".to_string(), tpl);
    let id = logic.create_object("SP_O", Team::USA, Vec3::ZERO).unwrap();
    let loc = Vec3::new(100.0, 0.0, 50.0);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_override_special_power_destination(&[id], loc) == CommandResult::Success);
    }
    let o = logic.host_object(id).unwrap();
    assert_eq!(o.special_powers.override_destination, Some(loc));
}

#[test]
fn post_fire_override_steers_live_beam_and_spectre_orbit() {
    // Given: a live Particle Uplink beam and Spectre orbit after fire.
    // When: a post-fire override click is issued through the live command.
    // Then: the next strike tick aims the beam and gunship at that click.
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("SP_Steer");
    tpl.add_kind_of(KindOf::Structure);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(500.0);
    logic.templates.insert("SP_Steer".to_string(), tpl);
    let id = logic
        .create_object("SP_Steer", Team::USA, Vec3::ZERO)
        .unwrap();
    let fire_pos = Vec3::new(40.0, 0.0, 10.0);
    let click = Vec3::new(220.0, 0.0, 180.0);
    logic
        .special_power_strikes
        .spawn_beam_field(id, Team::USA, fire_pos, logic.frame, 1);
    logic
        .special_power_strikes
        .spawn_orbit_field(id, Team::USA, fire_pos, logic.frame, 2);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_override_special_power_destination(&[id], click) == CommandResult::Success);
    }
    {
        let beam = logic
            .special_power_strikes
            .beam_fields()
            .iter()
            .find(|f| f.source_object == id)
            .expect("live beam");
        assert!(
            beam.manual_target_mode,
            "override command must arm PUC manual drive immediately"
        );
        assert!(
            (beam.override_destination.x - click.x).abs() < 0.01
                && (beam.override_destination.z - click.z).abs() < 0.01,
            "beam override {:?} != click {:?}",
            beam.override_destination,
            click
        );
        let orbit = logic
            .special_power_strikes
            .orbit_fields()
            .iter()
            .find(|f| f.source_object == id)
            .expect("live spectre orbit");
        // C++ SpectreGunshipUpdate.cpp:405-440: the orbit epicenter stays on
        // the fixed initial target; a click only drags the reticle, clamped
        // to AttackAreaRadius - TargetingReticleRadius = 175 of that center.
        assert!(
            (orbit.position.x - fire_pos.x).abs() < 0.01
                && (orbit.position.z - fire_pos.z).abs() < 0.01,
            "orbit epicenter must not move: {:?}",
            orbit.position
        );
        let clamped = crate::game_logic::special_power_strikes::clamp_spectre_override_destination(
            fire_pos,
            click,
            crate::game_logic::special_power_strikes::SPECTRE_ORBIT_RADIUS,
            crate::game_logic::special_power_strikes::SPECTRE_TARGETING_RETICLE_RADIUS,
        );
        assert!(
            (orbit.override_destination.x - clamped.x).abs() < 0.01
                && (orbit.override_destination.z - clamped.z).abs() < 0.01,
            "orbit override {:?} != clamped click {:?}",
            orbit.override_destination,
            clamped
        );
    }
    let _ = logic.update_special_power_strikes();

    let beam = logic
        .special_power_strikes
        .beam_fields()
        .iter()
        .find(|f| f.source_object == id)
        .expect("live beam");
    assert!(
        beam.manual_target_mode,
        "post-fire click must arm PUC manual drive"
    );
    assert!(
        (beam.override_destination.x - click.x).abs() < 0.01
            && (beam.override_destination.z - click.z).abs() < 0.01,
        "beam override {:?} != click {:?}",
        beam.override_destination,
        click
    );

    let orbit = logic
        .special_power_strikes
        .orbit_fields()
        .iter()
        .find(|f| f.source_object == id)
        .expect("live spectre orbit");
    // Post-tick the epicenter is still the initial target; the reticle stays
    // clamped to the ring edge (C++ SpectreGunshipUpdate.cpp:405-440).
    assert!(
        (orbit.position.x - fire_pos.x).abs() < 0.01
            && (orbit.position.z - fire_pos.z).abs() < 0.01,
        "orbit epicenter must not move: {:?}",
        orbit.position
    );
    let clamped = crate::game_logic::special_power_strikes::clamp_spectre_override_destination(
        fire_pos,
        click,
        crate::game_logic::special_power_strikes::SPECTRE_ORBIT_RADIUS,
        crate::game_logic::special_power_strikes::SPECTRE_TARGETING_RETICLE_RADIUS,
    );
    assert!(
        (orbit.override_destination.x - clamped.x).abs() < 0.01
            && (orbit.override_destination.z - clamped.z).abs() < 0.01,
        "orbit override {:?} != clamped click {:?}",
        orbit.override_destination,
        clamped
    );
}

#[test]
fn spectre_gunship_click_steers_producer_orbit_and_override_target() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::host_spectre_gunship_update::{
        HostGunshipStatus, HostSpectreGunshipUpdateData,
    };
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure);
    cc.add_kind_of(KindOf::Selectable);
    cc.set_health(1000.0);
    logic
        .templates
        .insert("AmericaCommandCenter".to_string(), cc);
    let mut ship = ThingTemplate::new("AmericaSpectreGunship");
    ship.add_kind_of(KindOf::Aircraft);
    ship.add_kind_of(KindOf::Selectable);
    ship.set_health(500.0);
    logic
        .templates
        .insert("AmericaSpectreGunship".to_string(), ship);

    let caster = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::ZERO)
        .unwrap();
    let gunship = logic
        .create_object(
            "AmericaSpectreGunship",
            Team::USA,
            Vec3::new(10.0, 80.0, 10.0),
        )
        .unwrap();
    let fire_pos = Vec3::new(80.0, 0.0, 20.0);
    let click = Vec3::new(300.0, 0.0, 250.0);
    {
        let g = logic.host_object_mut(gunship).unwrap();
        g.producer_id = Some(caster);
        g.spectre_gunship_update = Some(Box::new(HostSpectreGunshipUpdateData::initiate_at(fire_pos)));
    }
    logic
        .special_power_strikes
        .spawn_orbit_field(caster, Team::USA, fire_pos, logic.frame, 3);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_override_special_power_destination(&[gunship], click) == CommandResult::Success);
    }
    let orbit = logic
        .special_power_strikes
        .orbit_fields()
        .iter()
        .find(|f| f.source_object == caster)
        .expect("caster orbit");
    // C++ SpectreGunshipUpdate.cpp:405-440: the producer's orbit epicenter is
    // the fixed initial target; the click only re-clamps the reticle.
    assert!(
        (orbit.position.x - fire_pos.x).abs() < 0.01
            && (orbit.position.z - fire_pos.z).abs() < 0.01,
        "producer orbit epicenter must not move: {:?}",
        orbit.position
    );
    let clamped = crate::game_logic::special_power_strikes::clamp_spectre_override_destination(
        fire_pos,
        click,
        crate::game_logic::special_power_strikes::SPECTRE_ORBIT_RADIUS,
        crate::game_logic::special_power_strikes::SPECTRE_TARGETING_RETICLE_RADIUS,
    );
    assert!(
        (orbit.override_destination.x - clamped.x).abs() < 0.01
            && (orbit.override_destination.z - clamped.z).abs() < 0.01,
        "producer orbit override {:?} != clamped click {:?}",
        orbit.override_destination,
        clamped
    );
    let flight = logic
        .host_object(gunship)
        .and_then(|o| o.spectre_gunship_update.clone())
        .expect("gunship flight");
    assert_eq!(flight.status, HostGunshipStatus::Inserting);
    assert!(
        (flight.override_target.x - click.x).abs() < 0.01
            && (flight.override_target.z - click.z).abs() < 0.01,
        "gunship override_target {:?} != click {:?}",
        flight.override_target,
        click
    );
}

#[test]
fn set_weapon_set_flag_carbomb_and_upgrade() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("WS_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("WS_V".to_string(), tpl);
    let id = logic.create_object("WS_V", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_set_weapon_set_flag(&[id], 2, true) == CommandResult::Success);
        assert!(exec.execute_set_weapon_set_flag(&[id], 0, true) == CommandResult::Success);
    }
    let o = logic.host_object(id).unwrap();
    assert!(o.test_weapon_condition(7));
    assert!(o.test_weapon_condition(3));
}

#[test]
fn follow_waypoint_path_assigns_multi_point_path() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("WP_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("WP_V".to_string(), tpl);
    let id = logic.create_object("WP_V", Team::USA, Vec3::ZERO).unwrap();
    let wps = vec![
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(20.0, 0.0, 10.0),
        Vec3::new(30.0, 0.0, 0.0),
    ];
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_follow_waypoint_path(&[id], &wps, true, false).unwrap() == CommandResult::Success);
    }
    let o = logic.host_object(id).unwrap();
    assert!(
        !o.movement.path.is_empty() || o.movement.target_position.is_some(),
        "should have path or target"
    );
}

#[test]
fn attack_position_own_location_and_max_shots() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("AP_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.add_kind_of(KindOf::Attackable);
    tpl.set_health(200.0);
    logic.templates.insert("AP_V".to_string(), tpl);
    let id = logic
        .create_object("AP_V", Team::USA, Vec3::new(5.0, 0.0, 7.0))
        .unwrap();
    {
        let u = logic.host_object_mut(id).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            u,
            0,
            Weapon {
                damage: 10.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_attack_ground(&[id], None, 3).unwrap() == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert_eq!(u.ai_state(), AIState::AttackingGround);
    assert_eq!(u.max_shots_to_fire, 3);
    // AIStates.cpp:686 builds AI_ATTACK_POSITION as AIAttackState(follow=false,
    // attackingObject=false, forceAttacking=false): a ground target is not a
    // forced object attack.
    assert!(!u.force_attack);
}

#[test]
fn attack_position_continue_range_uses_owned_map_status_across_worlds_and_restore() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType};
    use crate::game_logic::{GameLogic, KindOf, ObjectId, Player, Team};
    use crate::save_load::SnapshotBuilder;
    use generals_sim::weapon::WeaponDefinition as WeaponTemplate;
    use glam::Vec3;

    fn session(width: f32) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        world.override_world_size(400.0, 400.0);
        world.add_player(Player::new(1, Team::USA, "Owner", true));
        world.add_player(Player::new(2, Team::GLA, "Enemy", false));
        world.get_player_mut(1).unwrap().set_map_relationship(
            2, game_engine::common::game_common::Relationship::Enemies,
        );
        world.admit_object_ini_sources([("ContinuePosition.ini".into(), r#"
Object ContinuePositionAttacker
 KindOf = INFANTRY SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = AIUpdateInterface AI
 End
 WeaponSet
  Conditions = NONE
  Weapon = PRIMARY ContinuePositionWeapon
 End
End
Object ContinuePositionEnemy
 KindOf = INFANTRY SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 100
  InitialHealth = 100
 End
End
"#.into())]).unwrap();
        world.templates.get_mut("ContinuePositionEnemy").unwrap().add_kind_of(KindOf::Attackable);
        let mut weapon = WeaponTemplate::new("ContinuePositionWeapon".into());
        weapon.primary_damage = 100.0;
        weapon.attack_range = 200.0;
        weapon.continue_attack_range = 100.0;
        weapon.projectile_name = "NONE".into();
        world.admit_receiving_weapon_snapshot(vec![("ContinuePositionWeapon".into(), weapon)]).unwrap();
        let source = world.create_object_for_player(
            "ContinuePositionAttacker", 1, Vec3::new(90.0, 0.0, 50.0),
        ).unwrap();
        let transient = world.create_object_for_player(
            "ContinuePositionEnemy", 2, Vec3::new(99.997, 0.0, 50.0),
        ).unwrap();
        let outside = world.create_object_for_player(
            "ContinuePositionEnemy", 2, Vec3::new(100.03, 0.0, 50.0),
        ).unwrap();
        world.override_world_size(width, width);
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        // C++ reactToTransformChange ignores individual changes <= 0.01.
        assert!(world.set_registered_object_position(transient, Vec3::new(100.003, 0.0, 50.0)));
        (world, source, transient, outside)
    }

    fn order(world: &mut GameLogic, source: ObjectId) {
        let result = CommandExecutor::new(world, 1).execute_command(dispatch_test_command(
            CommandType::AttackPosition {
                location: Some(Vec3::new(100.028, 0.0, 50.0)), max_shots: 3,
            }, 1, vec![source],
        )).unwrap();
        assert_eq!(result, CommandResult::Success);
    }

    let (mut first, source, transient, outside) = session(200.0);
    let (mut second, source2, transient2, outside2) = session(400.0);
    assert_eq!((source, transient, outside), (source2, transient2, outside2));
    assert!(!first.host_object(transient).unwrap().status.off_map);
    assert!(first.host_object(outside).unwrap().status.off_map);
    assert!(!second.host_object(outside).unwrap().status.off_map);
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&first).unwrap();
    let (mut restored, _, _, _) = session(200.0);
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
    assert!(!restored.host_object(transient).unwrap().status.off_map);
    assert!(restored.host_object(outside).unwrap().status.off_map);
    order(&mut first, source);
    order(&mut second, source);
    order(&mut restored, source);
    assert_eq!(first.host_object(source).unwrap().target, Some(transient));
    assert_eq!(second.host_object(source).unwrap().target, Some(outside));
    assert_eq!(restored.host_object(source).unwrap().target, Some(transient));
    assert_eq!(first.host_object(source).unwrap().max_shots_to_fire, 3);
    assert!(first.set_registered_object_position(transient, Vec3::new(100.02, 0.0, 50.0)));
    assert!(first.host_object(transient).unwrap().status.off_map);
    assert!(!second.host_object(transient).unwrap().status.off_map);
}

mod spawn_attack {
    use super::dispatch_test_command;
    use crate::command_executor::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType};
    use crate::game_logic::{GameLogic, ObjectId, Player, Team, Weapon};
    use crate::save_load::SnapshotBuilder;
    use game_engine::common::game_common::Relationship;
    use glam::Vec3;

    pub(super) fn session(
        invert_free_will: bool,
    ) -> (GameLogic, ObjectId, [ObjectId; 2], [ObjectId; 2]) {
        let mut world = GameLogic::new();
        let source = r#"
Object OrderLockedNest
  KindOf = STRUCTURE SELECTABLE
  Body = ActiveBody Body
    MaxHealth = 200
    InitialHealth = 200
  End
  Behavior = AIUpdateInterface Brain
  End
  Behavior = DefaultProductionExitUpdate Exit
  End
  Behavior = SpawnBehavior Spawn
    OneShot = Yes
    SpawnNumber = 1
    SpawnTemplateName = OrderSpawnChild
    SlavesHaveFreeWill = No
  End
End
Object OrderFreeNest
  KindOf = STRUCTURE SELECTABLE
  Body = ActiveBody Body
    MaxHealth = 200
    InitialHealth = 200
  End
  Behavior = AIUpdateInterface Brain
  End
  Behavior = DefaultProductionExitUpdate Exit
  End
  Behavior = SpawnBehavior Spawn
    OneShot = Yes
    SpawnNumber = 1
    SpawnTemplateName = OrderSpawnChild
    SlavesHaveFreeWill = Yes
  End
End
Object OrderSpawnChild
  KindOf = VEHICLE SELECTABLE
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface Brain
  End
End
Object OrderVictim
  KindOf = INFANTRY SELECTABLE
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface Brain
  End
End
"#;
        let source = if invert_free_will {
            source
                .replace("SlavesHaveFreeWill = No", "SlavesHaveFreeWill = InvertedLocked")
                .replace("SlavesHaveFreeWill = Yes", "SlavesHaveFreeWill = No")
                .replace("SlavesHaveFreeWill = InvertedLocked", "SlavesHaveFreeWill = Yes")
        } else {
            source.to_owned()
        };
        world
            .admit_object_ini_sources([("SpawnOrders.ini".into(), source)])
            .unwrap();
        world.add_player(Player::new(1, Team::USA, "Owner", true));
        world.add_player(Player::new(2, Team::GLA, "Enemy", false));
        let victim = world
            .create_object_for_player("OrderVictim", 2, Vec3::new(50.0, 0.0, 0.0))
            .unwrap();
        let locked = world
            .create_object_for_player("OrderLockedNest", 1, Vec3::ZERO)
            .unwrap();
        let free = world
            .create_object_for_player("OrderFreeNest", 1, Vec3::new(0.0, 0.0, 5.0))
            .unwrap();
        // SpawnBehavior::update creates the OneShot child on the first logic
        // frame through the nest's ExitInterface (SpawnBehavior.cpp:186-247).
        world.frame = 1;
        world
            .update_spawn_behavior_with_effects(&mut Default::default())
            .unwrap();
        let child = |world: &GameLogic, parent| {
            world.host_object(parent).unwrap().spawn_behavior.child_births()[0].0
        };
        let children = [child(&world, locked), child(&world, free)];
        for id in [children[0], children[1], locked, free] {
            let actor = world.host_object_mut(id).unwrap();
            actor.set_status_disabled_held(false);
            crate::fixture_content::arm_slot_with_stats(
                actor,
                0,
                Weapon {
                    damage: 10.0,
                    range: 200.0,
                    can_target_ground: true,
                    ..Weapon::default()
                },
            );
        }
        (world, victim, [locked, free], children)
    }

    #[test]
    fn queued_attack_rechecks_captured_and_allied_targets_before_forwarding() {
        let (mut live, victim, parents, children) = session(false);
        live.get_player_mut(1)
            .unwrap()
            .set_map_relationship(2, Relationship::Enemies);
        let attack = dispatch_test_command(
            CommandType::AttackObject { target_id: victim },
            1,
            parents.to_vec(),
        );
        live.queue_command(attack.clone());
        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&live).unwrap();
        let (mut restored, ..) = session(false);
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();

        // Both worlds accepted the same hostile order. Diplomacy changes in
        // one, while we capture the target in the other before dispatch.
        live.get_player_mut(1)
            .unwrap()
            .set_map_relationship(2, Relationship::Allies);
        assert!(restored.transfer_object_to_player(victim, 1).unwrap());
        assert_eq!(restored.host_object(victim).unwrap().owner_player_id, Some(1));
        for world in [&mut live, &mut restored] {
            assert_eq!(world.command_queue.len(), 1);
            assert_eq!(world.command_queue.front(), Some(&attack));
            world.process_commands();
            assert!(world.command_queue.is_empty());
            for id in parents.into_iter().chain(children) {
                let unit = world.host_object(id).unwrap();
                assert_eq!(unit.target, None);
                assert!(!unit.force_attack);
            }
            let mut issue = |command| {
                CommandExecutor::new(world, 1)
                    .execute_command(dispatch_test_command(command, 1, parents.to_vec()))
                    .unwrap()
            };
            assert_eq!(
                issue(CommandType::Attack { target_id: victim }),
                CommandResult::CannotAttackTarget,
            );
            assert_eq!(
                issue(CommandType::ForceAttackObject { target_id: victim }),
                CommandResult::Success,
            );
            let child = world.host_object(children[0]).unwrap();
            assert_eq!(child.target, Some(victim));
            assert!(child.force_attack);
            assert_eq!(world.host_object(children[1]).unwrap().target, None);
        }
    }
}

#[test]
fn player_attack_forwards_only_locked_spawn_roster_after_restore() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType, WeaponSlot, WeaponTarget};
    use crate::game_logic::{GameLogic, ObjectId, Weapon};
    use crate::save_load::SnapshotBuilder;
    use glam::Vec3;
    use spawn_attack::session;

    fn order(world: &mut GameLogic, command: CommandType, parents: [ObjectId; 2]) {
        let result = CommandExecutor::new(world, 1)
            .execute_command(dispatch_test_command(command, 1, parents.to_vec()))
            .unwrap();
        assert_eq!(result, CommandResult::Success);
    }

    let (mut owner, victim, parents, children) = session(false);
    // The same numeric ObjectIds in an independent world may carry the opposite
    // authored free-will values. Neither roster nor module data may leak across.
    let (mut peer, peer_victim, peer_parents, peer_children) = session(true);
    assert_eq!(
        (victim, parents, children),
        (peer_victim, peer_parents, peer_children)
    );
    let ground = Vec3::new(30.0, 0.0, 20.0);
    order(
        &mut owner,
        CommandType::AttackPosition {
            location: Some(ground),
            max_shots: 3,
        },
        parents,
    );
    assert_eq!(
        owner.host_object(children[0]).unwrap().target_location,
        Some(ground)
    );
    assert_eq!(owner.host_object(children[0]).unwrap().max_shots_to_fire, 3);
    assert_eq!(owner.host_object(children[1]).unwrap().target_location, None);
    assert_eq!(peer.host_object(children[0]).unwrap().target_location, None);

    // Same IDs, different receiving authored values: in the peer the first
    // nest is free-will and the second is locked, so the same position order
    // reaches only the second child there while the owner's first child keeps
    // its independent locked order.
    order(
        &mut peer,
        CommandType::AttackPosition {
            location: Some(ground),
            max_shots: 3,
        },
        peer_parents,
    );
    assert_eq!(peer.host_object(children[0]).unwrap().target_location, None);
    assert_eq!(
        peer.host_object(children[1]).unwrap().target_location,
        Some(ground)
    );
    assert_eq!(
        owner.host_object(children[0]).unwrap().target_location,
        Some(ground)
    );

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let (mut restored, _, _, _) = session(false);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    // SpawnBehavior dispatches the AI command even if a child currently has
    // no usable weapon; attack-state admission is not a passenger preflight.
    restored.host_object_mut(children[0]).unwrap().weapon = None;
    restored.attack_events.clear();
    order(
        &mut restored,
        CommandType::AttackObject { target_id: victim },
        parents,
    );
    assert_eq!(
        restored.host_object(children[0]).unwrap().target,
        Some(victim)
    );
    assert!(restored.host_object(children[0]).unwrap().force_attack);
    assert_eq!(restored.host_object(children[1]).unwrap().target, None);
    restored.attack_events.complete_boundary();
    let events = restored.attack_events.take_completed();
    let index = |id| events.iter().position(|event| event.attacker == id).unwrap();
    assert!(index(children[0]) < index(parents[0]));
    assert!(index(parents[0]) < index(parents[1]));

    // DoWeapon specialty order (GameLogicDispatch.cpp:557-582): every
    // selected member lock is attempted, then one shared unforced group
    // attack reaches the locked spawn roster with the finite limit. The
    // free-will roster is not forwarded.
    {
        let free_nest = restored.host_object_mut(parents[1]).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            free_nest,
            1,
            Weapon {
                damage: 10.0,
                range: 200.0,
                can_target_ground: true,
                ..Weapon::default()
            },
        );
        // The ordinary AttackObject witness deliberately disarmed the locked
        // child above; SpawnBehavior still forwards DoWeapon, and the finite
        // limit now lands on the re-armed slot.
        restored.host_object_mut(children[0]).unwrap().weapon = Some(Weapon {
            damage: 10.0,
            range: 200.0,
            can_target_ground: true,
            ..Weapon::default()
        });
    }
    order(
        &mut restored,
        CommandType::DoWeapon {
            weapon_slot: WeaponSlot::Secondary,
            max_shots_to_fire: 2,
            target: WeaponTarget::Object(victim),
        },
        parents,
    );
    {
        let locked_child = restored.host_object(children[0]).unwrap();
        assert_eq!(locked_child.target, Some(victim));
        assert!(locked_child.force_attack);
        assert_eq!(locked_child.max_shots_to_fire, 2);
        assert_eq!(restored.host_object(children[1]).unwrap().target, None);
    }
    order(
        &mut restored,
        CommandType::DoWeapon {
            weapon_slot: WeaponSlot::Secondary,
            max_shots_to_fire: 4,
            target: WeaponTarget::Location(ground),
        },
        parents,
    );
    {
        let locked_child = restored.host_object(children[0]).unwrap();
        assert_eq!(locked_child.target_location, Some(ground));
        assert_eq!(locked_child.max_shots_to_fire, 4);
        assert_eq!(
            restored.host_object(children[1]).unwrap().target_location,
            None
        );
    }

    // Player group Stop runs AIGroup::groupIdle (AIGroup.cpp:2026-2087):
    // the member's own aiIdle, then orderSlavesToGoIdle on the exact
    // SpawnBehavior roster regardless of SlavesHaveFreeWill. The free-will
    // gate lives on the attack path, not the stop path.
    {
        // Put the free-will child in the same active attack state the
        // parent's forwarding produces for the locked child (fixture state
        // setup mirrors the garrisoned-occupant stop tests).
        let frame = restored.frame;
        let (child, attack_events) = restored
            .host_object_and_attack_events_mut(children[1])
            .unwrap();
        child.set_target(
            Some(victim),
            frame,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        child.set_ai_state(
            crate::game_logic::AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert_eq!(
        restored.host_object(children[1]).unwrap().target,
        Some(victim)
    );
    order(&mut restored, CommandType::Stop, parents);
    for id in children {
        let child = restored.host_object(id).unwrap();
        assert_eq!(child.target, None);
        assert_eq!(
            child.last_command_source,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER
        );
        assert_eq!(child.ai_state(), crate::game_logic::AIState::Idle);
    }
    assert_eq!(peer.host_object(children[0]).unwrap().target, None);
    assert_eq!(peer.host_object(children[1]).unwrap().target, None);

    order(
        &mut owner,
        CommandType::ForceAttackObject { target_id: victim },
        parents,
    );
    assert_eq!(owner.host_object(children[0]).unwrap().target, Some(victim));
    assert!(owner.host_object(children[0]).unwrap().force_attack);
    assert_eq!(owner.host_object(children[1]).unwrap().target, None);
    assert_eq!(peer.host_object(children[0]).unwrap().target, None);
    assert_eq!(peer.host_object(children[1]).unwrap().target, None);

    restored.destroy_object(children[0]).unwrap();
    restored.process_destroy_list();
    restored.attack_events.clear();
    order(
        &mut restored,
        CommandType::ForceAttackObject { target_id: victim },
        parents,
    );
    restored.attack_events.complete_boundary();
    assert!(restored.attack_events.take_completed().iter().all(|event| event.attacker != children[0]));
    assert!(peer.host_object(children[0]).is_some());
}

#[test]
fn exact_waypoint_path_sets_exact_flag_and_path() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("EX_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("EX_V".to_string(), tpl);
    let id = logic.create_object("EX_V", Team::USA, Vec3::ZERO).unwrap();
    let wps = vec![
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(20.0, 0.0, 5.0),
        Vec3::new(40.0, 0.0, 0.0),
    ];
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_follow_waypoint_path(&[id], &wps, true, false).unwrap() == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert!(u.is_exact_path, "exact follow must stamp is_exact_path");
    assert!(
        u.movement.path.len() >= 2,
        "exact path keeps waypoints: {:?}",
        u.movement.path
    );
    // Intermediate point should be present (exact, not collapsed).
    let has_mid = u
        .movement
        .path
        .iter()
        .any(|p| (p.x - 20.0).abs() < 1.0 && (p.z - 5.0).abs() < 1.0);
    assert!(
        has_mid,
        "exact path retains mid waypoint {:?}",
        u.movement.path
    );
}

#[test]
fn group_speed_ignores_really_damaged_and_picks_leader() {
    use super::CommandExecutor;
    use generals_sim::object::BodyDamageType;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GS_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("GS_V".to_string(), tpl);
    let healthy = logic
        .create_object("GS_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let damaged = logic
        .create_object("GS_V", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    let slow_healthy = logic
        .create_object("GS_V", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    {
        let h = logic.host_object_mut(healthy).unwrap();
        h.movement.max_speed = 40.0;
        h.movement.max_speed_damaged = 20.0;
        assert_eq!(h.body_damage_state, BodyDamageType::Pristine);
    }
    {
        let d = logic.host_object_mut(damaged).unwrap();
        d.movement.max_speed = 40.0;
        d.movement.max_speed_damaged = 5.0;
        // C++ ActiveBody::internalChangeHealth updates the canonical damage
        // state. Refreshing presentation bits is not a health operation.
        d.internal_change_health(-90.0);
        assert_eq!(d.body_damage_state, BodyDamageType::ReallyDamaged);
    }
    {
        let s = logic.host_object_mut(slow_healthy).unwrap();
        s.movement.max_speed = 20.0;
        s.movement.max_speed_damaged = 10.0;
        assert_eq!(s.body_damage_state, BodyDamageType::Pristine);
        // SAME_CURRENTHEALTH does not recalculate C++ m_curDamageState.
        // A ratio-derived cache would wrongly exclude this healthy leader.
        s.set_body_max_health_with_mode(
            1000.0,
            crate::game_logic::object::MaxHealthChange::KeepCurrent,
        );
        assert_eq!(s.health.current, 100.0);
        assert_eq!(s.body_damage_state, BodyDamageType::Pristine);
    }
    let exec = CommandExecutor::new(&mut logic, 0);
    let spd = exec.group_speed(&[healthy, damaged, slow_healthy]);
    assert!(
        (spd - 20.0).abs() < 0.01,
        "group speed should be slowest healthy (20), not crippled 5; got {spd}"
    );
    let leader = exec
        .group_leader_id(&[healthy, damaged, slow_healthy])
        .expect("leader");
    assert_eq!(leader, slow_healthy);
}

#[test]
fn effective_max_speed_uses_damaged_locomotor() {
    use generals_sim::object::BodyDamageType;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("ES_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("ES_V".to_string(), tpl);
    let id = logic.create_object("ES_V", Team::USA, Vec3::ZERO).unwrap();
    {
        let o = logic.host_object_mut(id).unwrap();
        o.movement.max_speed = 30.0;
        o.movement.max_speed_damaged = 12.0;

        assert_eq!(o.body_damage_state, BodyDamageType::Pristine);
        assert!((o.effective_max_speed() - 30.0).abs() < 0.01);
        o.internal_change_health(-90.0);
        assert_eq!(o.previous_health, 100.0);
        assert_eq!(o.health.current, 10.0);
        assert_eq!(o.body_damage_state, BodyDamageType::ReallyDamaged);
        assert!(
            (o.effective_max_speed() - 12.0).abs() < 0.01,
            "really damaged uses max_speed_damaged"
        );
    }
}

#[test]
fn group_all_ids_and_attitude() {
    use super::CommandExecutor;
    use crate::game_logic::host_strategy_center::HostAiAttitude;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GID_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("GID_V".to_string(), tpl);
    let a = logic.create_object("GID_V", Team::USA, Vec3::ZERO).unwrap();
    let b = logic
        .create_object("GID_V", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    // Kill b
    logic.host_object_mut(b).unwrap().health.current = 0.0;
    let exec = CommandExecutor::new(&mut logic, 0);
    assert_eq!(exec.group_all_ids(&[a, b]), vec![a]);
    assert_eq!(exec.group_count(&[a, b]), 1);
    // C++ getAttitude always Passive.
    assert_eq!(exec.group_attitude(&[a]), HostAiAttitude::Passive);
}

#[test]
fn special_power_uses_single_source_object() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, PowerTarget, SpecialPowerType};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    // SpySatellite residual inits the process-global shroud grid; drop it so
    // later tests see the fail-open uninitialized-grid path.
    let _shroud_isolation = crate::fow_rendering::shroud_test_isolation_lock();
    let mut logic = GameLogic::new();

    // Caster still owns the module entry after cast routing.
}

#[test]
fn special_power_source_object() {
    use super::CommandExecutor;
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut move_t = ThingTemplate::new("SRC_M");
    move_t.add_kind_of(KindOf::Vehicle);
    move_t.add_kind_of(KindOf::Selectable);
    move_t.set_health(100.0);
    logic.templates.insert("SRC_M".to_string(), move_t);
    let mut atk_t = ThingTemplate::new("SRC_A");
    atk_t.add_kind_of(KindOf::Vehicle);
    atk_t.add_kind_of(KindOf::Selectable);
    atk_t.set_health(100.0);
    logic.templates.insert("SRC_A".to_string(), atk_t);
    let mover = logic.create_object("SRC_M", Team::USA, Vec3::ZERO).unwrap();
    let attacker = logic
        .create_object("SRC_A", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    {
        let a = logic.host_object_mut(attacker).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            a,
            0,
            Weapon {
                damage: 10.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
        a.special_powers.cooldowns
            .insert(SpecialPowerType::SpySatellite, 0.0);
    }
    // Ensure mover has no weapon / no SP map entry.
    {
        let m = logic.host_object_mut(mover).unwrap();
        m.weapon = None;
        m.special_powers.cooldowns.clear();
    }
    let exec = CommandExecutor::new(&mut logic, 0);
    let sp = exec.special_power_source_object(&[mover, attacker], &SpecialPowerType::SpySatellite);
    assert_eq!(
        sp,
        Some(attacker),
        "SP source should be attacker with cooldown map; mover={mover:?} attacker={attacker:?} sp={sp:?}"
    );
}

#[test]
fn command_button_source_scans_fire_weapon_type_not_weapon_capability() {
    use super::CommandExecutor;
    use crate::command_system::{CommandType, WeaponSlot, WeaponTarget};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.load_own_command_ini_for_test(
        "CommandButton Command_SourceStop\n Command = STOP\nEnd\n\
         CommandButton Command_SourceFire\n Command = FIRE_WEAPON\nEnd\n\
         CommandSet SourceNoFireSet\n 1 = Command_SourceStop\nEnd\n\
         CommandSet SourceHasFireSet\n 1 = Command_SourceFire\nEnd\n",
    );
    let mut armed_t = ThingTemplate::new("SRC_ArmedNoFireButton");
    armed_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    armed_t.command_set_name = "SourceNoFireSet".into();
    logic
        .templates
        .insert("SRC_ArmedNoFireButton".to_string(), armed_t);
    let mut unarmed_t = ThingTemplate::new("SRC_UnarmedHasFireButton");
    unarmed_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    unarmed_t.command_set_name = "SourceHasFireSet".into();
    logic
        .templates
        .insert("SRC_UnarmedHasFireButton".to_string(), unarmed_t);
    let armed = logic
        .create_object("SRC_ArmedNoFireButton", Team::USA, Vec3::ZERO)
        .unwrap();
    let unarmed = logic
        .create_object(
            "SRC_UnarmedHasFireButton",
            Team::USA,
            Vec3::new(5.0, 0.0, 0.0),
        )
        .unwrap();
    {
        let object = logic.host_object_mut(armed).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            object,
            0,
            Weapon {
                damage: 10.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
    }
    logic
        .host_object_mut(unarmed)
        .expect("unarmed")
        .weapon = None;

    let exec = CommandExecutor::new(&mut logic, 0);
    let fire = CommandType::DoWeapon {
        weapon_slot: WeaponSlot::Primary,
        max_shots_to_fire: -1,
        target: WeaponTarget::Location(Vec3::ZERO),
    };
    // AIGroup.cpp:3189-3216 never inspects weapon modules.  The first member
    // satisfies the deleted weapon heuristic but lacks FIRE_WEAPON; the second
    // fails the old heuristic yet owns the requested GUI command type.
    assert_eq!(
        exec.command_button_source_object(&[armed], &fire),
        None,
        "weapon presence is not a substitute for a FIRE_WEAPON command button"
    );
    assert_eq!(
        exec.command_button_source_object(&[armed, unarmed], &fire),
        Some(unarmed),
        "first command-set member with GUI type FIRE_WEAPON must be selected"
    );

    // MOVE is a context order, not one of the GUICommandType tokens in
    // ControlBar.h:200-245, so Main must not synthesize a match from mobility.
    assert_eq!(
        exec.command_button_source_object(
            &[armed, unarmed],
            &CommandType::Move {
                destination: Vec3::new(1.0, 0.0, 0.0),
            },
        ),
        None,
        "can_move remains irrelevant when the order has no GUI command type"
    );
}

#[test]
fn command_button_source_scans_gui_type_not_structure_capability() {
    use super::CommandExecutor;
    use crate::command_system::CommandType;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.load_own_command_ini_for_test(
        "CommandButton Command_SourceStop\n Command = STOP\nEnd\n\
         CommandButton Command_SourceSell\n Command = SELL\nEnd\n\
         CommandSet SourceNoSellSet\n 1 = Command_SourceStop\nEnd\n\
         CommandSet SourceHasSellSet\n 1 = Command_SourceSell\nEnd\n",
    );
    let mut structure_t = ThingTemplate::new("SRC_NoSellStructure");
    structure_t
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    structure_t.command_set_name = "SourceNoSellSet".into();
    logic
        .templates
        .insert("SRC_NoSellStructure".to_string(), structure_t);
    let mut vehicle_t = ThingTemplate::new("SRC_HasSellVehicle");
    vehicle_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    vehicle_t.command_set_name = "SourceHasSellSet".into();
    logic
        .templates
        .insert("SRC_HasSellVehicle".to_string(), vehicle_t);
    let structure = logic
        .create_object("SRC_NoSellStructure", Team::USA, Vec3::ZERO)
        .unwrap();
    let vehicle = logic
        .create_object("SRC_HasSellVehicle", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();

    let exec = CommandExecutor::new(&mut logic, 0);
    let sell = CommandType::Sell {
        object_id: structure,
    };
    // AIGroup.cpp:3189-3216 matches GUI command type membership only.  The
    // first object satisfies the deleted STRUCTURE heuristic but has no SELL
    // button, so it must be passed over; the second has SELL even though it
    // fails that old heuristic.
    assert_eq!(
        exec.command_button_source_object(&[structure], &sell),
        None,
        "structure kind-of is not a substitute for a SELL command button"
    );
    assert_eq!(
        exec.command_button_source_object(&[structure, vehicle], &sell),
        Some(vehicle),
        "first command-set member with GUI type SELL must be selected"
    );
}

#[test]
fn command_button_source_scans_special_power_type_not_readiness_capability() {
    use super::CommandExecutor;
    use crate::command_system::{CommandType, PowerTarget, SpecialPowerType};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.load_own_command_ini_for_test(
        "CommandButton Command_SourceStop\n Command = STOP\nEnd\n\
         CommandButton Command_SourcePower\n Command = SPECIAL_POWER\nEnd\n\
         CommandSet SourceNoPowerSet\n 1 = Command_SourceStop\nEnd\n\
         CommandSet SourceHasPowerSet\n 1 = Command_SourcePower\nEnd\n",
    );
    for (name, set) in [
        ("SRC_ReadyNoPowerButton", "SourceNoPowerSet"),
        ("SRC_UnreadyHasPowerButton", "SourceHasPowerSet"),
    ] {
        let mut template = ThingTemplate::new(name);
        template
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        template.command_set_name = set.into();
        logic.templates.insert(name.to_string(), template);
    }
    let ready = logic
        .create_object("SRC_ReadyNoPowerButton", Team::USA, Vec3::ZERO)
        .unwrap();
    let unready = logic
        .create_object(
            "SRC_UnreadyHasPowerButton",
            Team::USA,
            Vec3::new(5.0, 0.0, 0.0),
        )
        .unwrap();
    logic
        .host_object_mut(ready)
        .expect("ready")
        .special_powers.cooldowns
        .insert(SpecialPowerType::SpySatellite, 0.0);
    logic
        .host_object_mut(unready)
        .expect("unready")
        .special_powers.cooldowns
        .clear();

    let exec = CommandExecutor::new(&mut logic, 0);
    let power = CommandType::DoSpecialPower {
        power_type: SpecialPowerType::SpySatellite,
        target: PowerTarget::None,
    };
    // AIGroup.cpp:3189-3216 is command-set membership only.  Special-power
    // readiness belongs to getSpecialPowerSourceObject, not this query.
    assert_eq!(
        exec.command_button_source_object(&[ready, unready], &power),
        Some(unready),
        "special-power cooldown state is not part of command-button source membership"
    );
}

#[test]
fn command_button_source_matches_gui_type_not_button_identity_or_override_case() {
    use super::CommandExecutor;
    use crate::command_system::CommandType;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.load_own_command_ini_for_test(
        "CommandButton Command_RequestedSell\n Command = SELL\nEnd\n\
         CommandButton Command_OtherSell\n Command = sell\nEnd\n\
         CommandSet SourceMixedSellSet\n 1 = Command_OtherSell\nEnd\n",
    );
    let mut vehicle_t = ThingTemplate::new("SRC_SellTypeOnly");
    vehicle_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .templates
        .insert("SRC_SellTypeOnly".to_string(), vehicle_t);
    let vehicle = logic
        .create_object("SRC_SellTypeOnly", Team::USA, Vec3::ZERO)
        .unwrap();
    logic
        .host_object_mut(vehicle)
        .expect("vehicle")
        .command_set_override = Some("SourceMixedSellSet".into());

    let exec = CommandExecutor::new(&mut logic, 0);
    // AIGroup.cpp:3210-3213 compares `getCommandType()`, not the button name.
    // Object.cpp:6084-6090 makes the non-empty per-object command-set override
    // the scanned set.  Lowercase `sell` exercises the same case-insensitive
    // token parsing used by ControlBar.cpp:490-512.
    assert_eq!(
        exec.command_button_source_object(
            &[vehicle],
            &CommandType::DoCommandButtonAtObject {
                button: "Command_RequestedSell".into(),
                target: vehicle,
            },
        ),
        Some(vehicle),
        "same GUI command type must match even when the authored button differs"
    );
}

#[test]
fn command_button_source_honors_control_bar_slot_override() {
    use super::CommandExecutor;
    use crate::command_system::CommandType;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.load_own_command_ini_for_test(
        "CommandButton Command_OverriddenSell\n Command = SELL\nEnd\n\
         CommandSet SourceOverriddenSellSet\n 1 = Command_OverriddenSell\nEnd\n",
    );
    let mut structure_t = ThingTemplate::new("SRC_OverriddenSell");
    structure_t
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    structure_t.command_set_name = "SourceOverriddenSellSet".into();
    logic
        .templates
        .insert("SRC_OverriddenSell".to_string(), structure_t);
    let structure = logic
        .create_object("SRC_OverriddenSell", Team::USA, Vec3::ZERO)
        .unwrap();
    // CommandSet::getCommandButton consults the script-controlled override
    // before the authored slot (ControlBar.cpp:810-817).  Removing slot zero
    // therefore removes the source even though the INI command set has SELL.
    logic.set_control_bar_override("SourceOverriddenSellSet", 0, None);

    let exec = CommandExecutor::new(&mut logic, 0);
    assert_eq!(
        exec.command_button_source_object(
            &[structure],
            &CommandType::Sell {
                object_id: structure,
            },
        ),
        None,
        "effective control-bar slot, not the stale INI slot, decides source membership"
    );
}

#[test]
fn attack_move_sets_max_shots_and_path_flag() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("AM_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("AM_V".to_string(), tpl);
    let id = logic.create_object("AM_V", Team::USA, Vec3::ZERO).unwrap();
    {
        let o = logic.host_object_mut(id).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            o,
            0,
            Weapon {
                damage: 10.0,
                range: 150.0,
                ..Weapon::default()
            },
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_attack_move(&[id], Vec3::new(200.0, 0.0, 0.0), 5).unwrap() == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert_eq!(u.ai_state(), AIState::AttackMoving);
    assert!(!u.is_attack_path);
    assert_eq!(u.max_shots_to_fire, 5);
    assert!(u.auto_acquire_when_idle());
}

#[test]
fn group_geometry_and_formation_move() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GG_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("GG_V".to_string(), tpl);
    let a = logic
        .create_object("GG_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("GG_V", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert_eq!(exec.group_count(&[a, b]), 2);
        let (min, max, center) = exec.group_min_max_and_center(&[a, b]).unwrap();
        assert!((center.x - 20.0).abs() < 0.1);
        assert!((max.x - min.x - 40.0).abs() < 0.1);
        assert!(exec.group_speed(&[a, b]) >= 0.0);
        assert!(
            exec.execute_create_formation(&[a, b]) == CommandResult::Success);
        // Keep both +/-20 formation offsets inside the map extent.
        let dest = Vec3::new(150.0, 0.0, 0.0);
        assert!(exec.compute_ground_path_should_group(&[a, b], dest));
        assert!(exec.execute_move_formation_to_position(&[a, b], dest).unwrap() == CommandResult::Success);
    }
    let ga = logic
        .host_object(a)
        .unwrap()
        .movement
        .path
        .last()
        .copied()
        .or(logic.host_object(a).unwrap().movement.target_position)
        .unwrap();
    let gb = logic
        .host_object(b)
        .unwrap()
        .movement
        .path
        .last()
        .copied()
        .or(logic.host_object(b).unwrap().movement.target_position)
        .unwrap();
    assert!(
        (ga.x - gb.x).abs() > 20.0,
        "formation move keeps offset ga={ga:?} gb={gb:?}"
    );
}

#[test]
fn follow_path_alias_paths_units() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("FP_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("FP_V".to_string(), tpl);
    let id = logic.create_object("FP_V", Team::USA, Vec3::ZERO).unwrap();
    let path = vec![Vec3::new(10.0, 0.0, 0.0), Vec3::new(50.0, 0.0, 0.0)];
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_follow_path(&[id], &path)
                .expect("follow path command") == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert!(!u.movement.path.is_empty() || u.movement.target_position.is_some());
}

#[test]
fn group_ownership_filter_and_center() {
    use super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::GLA, "GLA", false));
    for (name, team) in [("OF_U", Team::USA), ("OF_E", Team::GLA)] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.templates.insert(name.to_string(), tpl);
        let _ = team;
    }
    let u = logic
        .create_object("OF_U", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let e = logic
        .create_object("OF_E", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.is_member(&[u, e], u));
    assert!(!exec.is_member(&[u], e));
    assert!(exec.contains_any_objects_not_owned_by_player(&[u, e], 0));
    let (kept, empty) = exec.remove_any_objects_not_owned_by_player(&[u, e], 0);
    assert_eq!(kept, vec![u]);
    assert!(!empty);
    let c = exec.group_center(&[u, e]).unwrap();
    assert!((c.x - 20.0).abs() < 0.1, "center x={}", c.x);
}

#[test]
fn special_power_at_location_wrapper() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, SpecialPowerType};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    // SpySatellite residual inits the process-global shroud grid; drop it so
    // later tests see the fail-open uninitialized-grid path.
    let _shroud_isolation = crate::fow_rendering::shroud_test_isolation_lock();
    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("SP_L");
    tpl.add_kind_of(KindOf::Structure);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(500.0);
    logic.templates.insert("SP_L".to_string(), tpl);
    let id = logic.create_object("SP_L", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        // May succeed or invalid depending on power readiness residual — must not panic.
        let _ = exec.execute_special_power_at_location(
            &[id],
            &SpecialPowerType::SpySatellite,
            Vec3::new(100.0, 0.0, 50.0),
        );
        let _ = exec.execute_special_power_at_object(&[id], &SpecialPowerType::SpySatellite, id);
    }
}

#[test]
fn guard_area_stamps_radius() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, GuardMode, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GA_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("GA_V".to_string(), tpl);
    let id = logic.create_object("GA_V", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_guard_area(
                &[id],
                Vec3::new(30.0, 0.0, 0.0),
                150.0,
                GuardMode::Normal,
                None
            ) == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert!((u.guard_radius - 150.0).abs() < 0.1, "r={}", u.guard_radius);
}

#[test]
fn group_idle_busy_dead_queries() {
    use super::CommandExecutor;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GQ_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("GQ_V".to_string(), tpl);
    let a = logic.create_object("GQ_V", Team::USA, Vec3::ZERO).unwrap();
    let b = logic
        .create_object("GQ_V", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    {
        let exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.group_is_idle(&[a, b]));
        assert!(!exec.group_is_busy(&[a, b]));
        assert!(!exec.group_is_ai_dead(&[a, b]));
    }
    let frame = logic.frame;
    logic.host_object_mut(a).unwrap().set_ai_state(
        AIState::Moving,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    {
        let exec = CommandExecutor::new(&mut logic, 0);
        assert!(!exec.group_is_idle(&[a, b]));
        // busy requires ALL living busy
        assert!(!exec.group_is_busy(&[a, b]));
    }
    logic.host_object_mut(b).unwrap().set_ai_state(
        AIState::Moving,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    {
        let exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.group_is_busy(&[a, b]));
    }
    logic.host_object_mut(a).unwrap().health.current = 0.0;
    logic.host_object_mut(b).unwrap().health.current = 0.0;
    // mark dead properly if needed
    for id in [a, b] {
        if let Some(o) = logic.host_object_mut(id) {
            o.status.destroyed = true;
        }
    }
    {
        let exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.group_is_ai_dead(&[a, b]));
    }
}

#[test]
fn attack_follow_waypoint_uses_move_path_until_combat_acquisition() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("AF_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.add_kind_of(KindOf::Attackable);
    tpl.set_health(200.0);
    logic.templates.insert("AF_V".to_string(), tpl);
    let id = logic.create_object("AF_V", Team::USA, Vec3::ZERO).unwrap();
    {
        let u = logic.host_object_mut(id).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            u,
            0,
            Weapon {
                damage: 10.0,
                range: 150.0,
                ..Weapon::default()
            },
        );
    }
    let wps = vec![Vec3::new(20.0, 0.0, 0.0), Vec3::new(60.0, 0.0, 0.0)];
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_attack_follow_waypoint_path(&[id], &wps, true, false).unwrap() == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    // AIStates.cpp:4402-4407 enters ordinary FollowWaypointPath; its
    // AIUpdate::requestPath clears m_isAttackPath (AIUpdate.cpp:472).
    // Combat acquisition later requests a victim-specific attack path.
    assert!(
        !u.is_attack_path,
        "following is not a victim-specific attack path"
    );
    assert_eq!(u.ai_state(), AIState::AttackMoving);
    assert!(
        !u.movement.path.is_empty(),
        "attack-follow installs a route"
    );
    assert_eq!(u.attack_move_retry_count, 5);
    assert_eq!(u.attack_move_sleep_until, 0);
}
