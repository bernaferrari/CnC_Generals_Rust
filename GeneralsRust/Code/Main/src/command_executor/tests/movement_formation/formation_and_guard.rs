use crate::game_logic::TeamFactoryFixture as _;
use super::*;

#[test]
fn service_executor_revalidates_authored_kindof_matrix_not_building_names() {
    use super::super::CommandExecutor;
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
    infantry.transport.transport_slot_count = Some(1);
    let mut repair_pad = ThingTemplate::new("SourceTaggedGroundDestination");
    repair_pad.docking.repair_dock_frames_for_full_heal = Some(150.0);
    repair_pad
        .add_kind_of(KindOf::RepairPad)
        .set_health(1_000.0);
    let mut airfield = ThingTemplate::new("SourceTaggedAirDestination");
    airfield.add_kind_of(KindOf::FSAirfield).set_health(1_000.0);
    let mut heal_pad = ThingTemplate::new("SourceTaggedInfantryDestination");
    heal_pad.add_kind_of(KindOf::HealPad).set_health(1_000.0);
    heal_pad.transport.contain_module = crate::game_logic::ContainModuleMetadata {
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
        logic.definitions.templates.insert(template.name.clone(), template);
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
        logic.host_object_mut(id).expect("source").active_body_ledger.health.current = 10.0;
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
    use super::super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // Minimal mobile templates.
    for name in ["GM_A", "GM_B"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("GM_A", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("a");
    let b = logic
        .create_object("GM_B", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("b");
    {
        let oa = logic./* Wave 950 */ host_object_mut(a).unwrap();
        oa.display.selection_radius = 10.0;
        oa.set_geometry_radius(10.0);
        oa.set_geometry_bounds_min(Vec3::new(-10.0, 0.0, -10.0));
        oa.set_geometry_bounds_max(Vec3::new(10.0, 0.0, 10.0));
    }
    {
        let ob = logic.host_object_mut(b).unwrap();
        ob.display.selection_radius = 10.0;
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
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["SC_A", "SC_B"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("SC_A", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("SC_B", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    for id in [a, b] {
        logic.host_object_mut(id).unwrap().display.selection_radius = 10.0;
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
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("CH_A");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("CH_A".to_string(), tpl);
    let a = logic.create_object("CH_A", Team::USA, Vec3::ZERO).unwrap();
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_cheer(&[a]) == CommandResult::Success);
    let u = logic.host_object(a).unwrap();
    assert!(
        (u.display.appearance.cheer_timer - 3.0).abs() < 0.01,
        "C++ cheer is 3s (90 frames@30), got {}",
        u.display.appearance.cheer_timer
    );
}

#[test]
fn create_formation_stamps_offsets_not_guard() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["FM_A", "FM_B"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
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
    assert_ne!(ua.motion.navigation.formation_id, 0);
    assert_eq!(ua.motion.navigation.formation_id, ub.motion.navigation.formation_id);
    // Center at x=20 → offsets -20 and +20
    assert!(
        (ua.motion.navigation.formation_offset.x + 20.0).abs() < 0.1,
        "{:?}",
        ua.motion.navigation.formation_offset
    );
    assert!(
        (ub.motion.navigation.formation_offset.x - 20.0).abs() < 0.1,
        "{:?}",
        ub.motion.navigation.formation_offset
    );
    assert_ne!(ua.ai_state(), AIState::GuardingArea);

    // Second call dissolves formation (C++ toggle when already formation).
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        exec.execute_create_formation(&[a, b]) == CommandResult::Success);
    assert_eq!(logic.host_object(a).unwrap().motion.navigation.formation_id, 0);
    assert_eq!(logic.host_object(b).unwrap().motion.navigation.formation_id, 0);
}

#[test]
fn formation_move_uses_stamped_offsets() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["FM_C", "FM_D"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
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
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["FM_FAST", "FM_SLOW"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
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
        f.active_body_ledger.health.current = 100.0;
        f.active_body_ledger.health.maximum = 100.0;
        f.refresh_model_condition_bits();
    }
    {
        let s = logic.host_object_mut(slow).unwrap();
        s.movement.max_speed = 20.0;
        s.active_body_ledger.health.current = 100.0;
        s.active_body_ledger.health.maximum = 100.0;
        s.refresh_model_condition_bits();
    }
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_create_formation(&[fast, slow]) == CommandResult::Success);
    assert!(exec.execute_move_formation_to_position(&[fast, slow], Vec3::new(200.0, 0.0, 0.0)).unwrap() == CommandResult::Success);
    let ff = logic.host_object(fast).unwrap().motion.locomotor.group_speed_factor;
    let sf = logic.host_object(slow).unwrap().motion.locomotor.group_speed_factor;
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
    use super::super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["INF_A", "INF_B", "INF_C", "INF_D"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Infantry);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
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
        logic.host_object_mut(id).unwrap().display.selection_radius = 10.0;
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
    use super::super::CommandExecutor;
    use crate::command_system::{CommandResult, GuardTarget};
    use crate::game_logic::{GameLogic, GuardMode, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GM_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("GM_V".to_string(), tpl);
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
    assert_eq!(logic.host_object(a).unwrap().orders.guard_mode,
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
    assert_eq!(logic.host_object(b).unwrap().orders.guard_mode,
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
    use super::super::CommandExecutor;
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
        logic.definitions.templates.insert(name.to_string(), tpl);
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
        u.sensors.vision.vision_range = 120.0;
        u.display.selection_radius = 10.0;
    }
    {
        let turret = logic.host_object_mut(t).unwrap();
        turret.sensors.vision.vision_range = 200.0;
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
        (u.orders.guard_radius - 120.0).abs() < 0.1,
        "guard radius should track vision, got {}",
        u.orders.guard_radius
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
    use super::super::CommandExecutor;
    use crate::command_system::{CommandResult, GuardTarget};
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GD_STUN");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("GD_STUN".to_string(), tpl);
    let id = logic
        .create_object("GD_STUN", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let u = logic.host_object_mut(id).unwrap();
        u.motion.shock.stun_frames = 40;
        u.sensors.vision.vision_range = 100.0;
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
        logic.definitions.templates.insert(name.to_string(), tpl);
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
            o.identity.team_instance_name = "W29GuardTeam".into();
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
        u.motion.shock.stun_frames = 40;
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
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("PT_A");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("PT_A".to_string(), tpl);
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
    use super::super::CommandExecutor;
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
    logic.definitions.templates.insert("SleepScout".into(), tpl);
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
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("SpectreLike");
    tpl.add_kind_of(KindOf::Aircraft);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("SpectreLike".into(), tpl);
    let id = logic
        .create_object("SpectreLike", Team::USA, Vec3::ZERO)
        .unwrap();
    logic.host_object_mut(id).unwrap().orders.forbid_player_commands = true;
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_patrol(&[id]) == CommandResult::InvalidCommand);
    assert_eq!(logic.host_object(id).unwrap().ai_state(), AIState::Idle);
}
