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

#[test]
fn world_stress_synthetic_opposing_street_queue() {
    super::heli_motion_tests::isolated_at(
        module_path!(),
        "world_stress_synthetic_opposing_street_queue",
        || {
            for appearance in ["TREADS", "FOUR_WHEELS"] {
                for mirrored in [false, true] {
                    drive(
                        true,
                        appearance,
                        mirrored,
                        [90., 60., 30., 310.],
                        [345., 315., 285., 55.],
                    );
                    drive(
                        true,
                        appearance,
                        mirrored,
                        [90., 60., 30., 310., 340.],
                        [345., 315., 285., 55., 85.],
                    );
                }
            }
        },
    );
}

fn crossing(gate: bool, appearance: &str, mirrored: bool) {
    drive(gate, appearance, mirrored, [60., 340.], [340., 60.]);
}

fn drive<const N: usize>(
    gate: bool,
    appearance: &str,
    mirrored: bool,
    from: [f32; N],
    to: [f32; N],
) {
    let mut world = street(gate, appearance);
    let point = |x| Vec3::new(if mirrored { 400. - x } else { x }, 0., 200.);
    let start = from.map(point);
    let targets = to.map(point);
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
    for i in 0..N {
        if targets[i].x < start[i].x {
            let (driver, partition) = world.host_object_and_partition_mut(ids[i]).unwrap();
            driver.set_orientation_with_partition_owner(std::f32::consts::PI, partition);
        }
    }
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    for i in 0..N {
        world.move_object_with_pathfinding_for_test(ids[i], targets[i], None);
    }
    let mut worst = (0., 0, 0, 0);
    let mut reached = [false; N];
    let mut margin = f32::MAX;
    let mut replay = None;
    let mut waited = false;
    let mut entered_before_clear = false;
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
        let hulls = ids.map(|id| Hull::of(world.host_object(id).unwrap()));
        for i in 0..N {
            let p = hulls[i].center.with_y(0.);
            if let Some(loaded) = replay.as_ref() {
                let q = Hull::of(loaded.host_object(ids[i]).unwrap());
                drift = drift.max(q.center.distance(hulls[i].center));
            }
            reached[i] |= p.distance(targets[i]) < 12.;
            if gate && (p.x - 200.).abs() < 10. + hulls[i].span(Vec3::X) {
                margin = margin.min(10. - (p.z - 200.).abs() - hulls[i].span(Vec3::Z));
            }
            margin = margin.min(20. - (p.z - 200.).abs() - hulls[i].span(Vec3::Z));
        }
        if gate && (hulls[0].center.x - 200.).abs() < 10. + hulls[0].span(Vec3::X) {
            let last = hulls[N - 1];
            let exit = (last.center.x - 200.) * if mirrored { 1. } else { -1. };
            entered_before_clear |= exit < 10. + last.span(Vec3::X);
        }
        if gate && (hulls[N - 1].center.x - 200.).abs() < 10. {
            let waiting = world.host_object(ids[0]).unwrap();
            waited |=
                (hulls[0].center.x - 200.).abs() > 18. && waiting.movement.velocity.length() < 1.;
        }
        for (i, body) in hulls.iter().enumerate() {
            for (j, other) in hulls.iter().enumerate().skip(i + 1) {
                if (to[i] - from[i]).signum() == (to[j] - from[j]).signum() {
                    assert!(
                        (start[i].x - start[j].x) * (body.center.x - other.center.x) > 0.,
                        "drivers {i} and {j} exchanged places at tick {tick}"
                    );
                }
                let penetration = body.separation(*other, other.center - body.center).length();
                if penetration > worst.0 {
                    worst = (penetration, tick, i, j);
                }
            }
        }
    }
    assert!(
        !entered_before_clear
            && (!gate || waited)
            && reached == [true; N]
            && drift < 0.01
            && margin >= -0.01
            && worst.0 < 0.02,
        "street arrivals {reached:?} {appearance} mirrored {mirrored} waited {waited} early {entered_before_clear} drift {drift} margin {margin} overlap {worst:?}"
    );
}
