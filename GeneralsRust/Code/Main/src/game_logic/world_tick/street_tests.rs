//! Ground traffic exercised through the authored locomotor and live tick.
use super::contact_geometry::Hull;
use crate::game_logic::{GameLogic, Player, Team};
use generals_sim::{pathfinding::PathfindCellType, world_rules::MotionRules};
use glam::Vec3;

fn street(gate: bool, appearance: &str) -> GameLogic {
    let mut world = GameLogic::new();
    world.override_world_size(800., 800.);
    world.motion_rules = MotionRules::Enhanced;
    world.add_player(Player::new(0, Team::USA, "Drivers", true));
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors
        .apply_source(
            &r#"
Locomotor StreetDrive
  Surfaces = GROUND
  Speed = 30
  SpeedDamaged = 30
  Acceleration = 60
  AccelerationDamaged = 60
  Braking = 60
  TurnRate = 180
  Appearance = TREADS
End
"#
            .replace("TREADS", appearance),
        )
        .unwrap();
    world.admit_locomotor_definitions(locomotors).unwrap();
    world
        .admit_object_ini_sources([(
            "street.ini".into(),
            r#"
Object StreetVehicle
  KindOf = PRELOAD SELECTABLE VEHICLE
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Geometry = BOX
  GeometryMajorRadius = 8
  GeometryMinorRadius = 5
  GeometryHeight = 6
  GeometryIsSmall = No
  Behavior = AIUpdateInterface ModuleTag_AI
  End
  Locomotor = SET_NORMAL StreetDrive
End
"#
            .into(),
        )])
        .unwrap();
    let grid = &mut world.pathfinding_system.grid;
    for x in 0..40 {
        for z in [170., 220.] {
            let cell = grid.world_to_grid(Vec3::new(10. * x as f32 + 5., 0., z + 5.));
            grid.set_cell_type(cell, PathfindCellType::Impassable);
        }
    }
    if gate {
        for x in [195., 205.] {
            for z in [185., 215.] {
                let cell = grid.world_to_grid(Vec3::new(x, 0., z));
                grid.set_cell_type(cell, PathfindCellType::Impassable);
            }
        }
    }
    world
}

#[test]
fn world_stress_synthetic_opposing_street_traffic() {
    super::heli_motion_tests::isolated_at(
        module_path!(),
        "world_stress_synthetic_opposing_street_traffic",
        || crossing(false, "TREADS", false),
    );
}

#[test]
fn world_stress_synthetic_opposing_street_gate() {
    super::heli_motion_tests::isolated_at(
        module_path!(),
        "world_stress_synthetic_opposing_street_gate",
        || {
            crossing(true, "TREADS", false);
            crossing(true, "TREADS", true);
        },
    );
}

#[test]
fn world_stress_synthetic_opposing_street_wheels() {
    super::heli_motion_tests::isolated_at(
        module_path!(),
        "world_stress_synthetic_opposing_street_wheels",
        || {
            crossing(true, "FOUR_WHEELS", false);
            crossing(true, "FOUR_WHEELS", true);
        },
    );
}

fn crossing(gate: bool, appearance: &str, mirrored: bool) {
    let mut world = street(gate, appearance);
    let mut start = [Vec3::new(60., 0., 200.), Vec3::new(340., 0., 200.)];
    if mirrored {
        start.reverse();
    }
    let ids = start.map(|p| world.create_object("StreetVehicle", Team::USA, p).unwrap());
    if appearance == "FOUR_WHEELS" {
        let (driver, _) = world.host_object_and_partition_mut(ids[0]).unwrap();
        let default = driver.min_turn_speed;
        assert_eq!(
            driver.wheeled_turn_speed_floor_for(MotionRules::Classic),
            99999.
        );
        assert_eq!(
            driver.wheeled_turn_speed_floor_for(MotionRules::Enhanced),
            7.5
        );
        driver.min_turn_speed = 12.;
        for rules in [MotionRules::Classic, MotionRules::Enhanced] {
            assert_eq!(driver.wheeled_turn_speed_floor_for(rules), 12.);
        }
        driver.min_turn_speed = default;
    }
    let (b, partition) = world
        .host_object_and_partition_mut(ids[usize::from(!mirrored)])
        .unwrap();
    b.set_orientation_with_partition_owner(std::f32::consts::PI, partition);
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    for i in 0..2 {
        world.move_object_with_pathfinding_for_test(ids[i], start[1 - i], None);
    }
    let mut worst = (0., 0);
    let mut reached = [false; 2];
    let mut margin = f32::MAX;
    let mut replay = None;
    let mut waited = false;
    let mut drift = 0f32;
    let save_tick = if mirrored { 148 } else { 122 };
    for tick in 0..600 {
        if tick == save_tick {
            let dir = tempfile::TempDir::new().unwrap();
            let mut saves = crate::save_load::SaveFileManager::with_save_directory(dir.path());
            saves.init().unwrap();
            saves.quick_save(&world).unwrap();
            let save = saves.load_game_snapshot("quicksave").unwrap();
            let mut loaded = street(gate, appearance);
            saves
                .restore_game_snapshot(&save.snapshot, &mut loaded)
                .unwrap();
            replay = Some(loaded);
        }
        if let Some(loaded) = replay.as_mut() {
            loaded.update_with_dt(1. / 30.);
        }
        world.update_with_dt(1. / 30.);
        let pair = ids.map(|id| Hull::of(world.host_object(id).unwrap()));
        for i in 0..2 {
            let p = pair[i].center.with_y(0.);
            if let Some(loaded) = replay.as_ref() {
                let q = Hull::of(loaded.host_object(ids[i]).unwrap());
                drift = drift.max(q.center.distance(pair[i].center));
            }
            reached[i] |= p.distance(start[1 - i]) < 12.;
            if gate && (p.x - 200.).abs() < 10. + pair[i].span(Vec3::X) {
                margin = margin.min(10. - (p.z - 200.).abs() - pair[i].span(Vec3::Z));
            }
            margin = margin.min(20. - (p.z - 200.).abs() - pair[i].span(Vec3::Z));
        }
        if gate && (pair[1].center.x - 200.).abs() < 10. {
            let waiting = world.host_object(ids[0]).unwrap();
            waited |=
                (pair[0].center.x - 200.).abs() > 18. && waiting.movement.velocity.length() < 1.;
        }
        let penetration = pair[0]
            .separation(pair[1], pair[1].center - pair[0].center)
            .length();
        if penetration > worst.0 {
            worst = (penetration, tick);
        }
    }
    assert!(
        (!gate || waited)
            && reached == [true, true]
            && drift < 0.01
            && margin >= -0.01
            && worst.0 < 0.02,
        "street arrivals {reached:?} {appearance} mirrored {mirrored} waited {waited} drift {drift} margin {margin} overlap {worst:?}"
    );
}
