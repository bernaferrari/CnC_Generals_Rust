//! Ground traffic exercised through the authored locomotor and live tick.
use super::contact_geometry::Hull;
use crate::game_logic::{GameLogic, Player, Team};
use generals_sim::{pathfinding::PathfindCellType, world_rules::MotionRules};
use glam::Vec3;

fn street() -> GameLogic {
    let mut world = GameLogic::new();
    world.override_world_size(800., 800.);
    world.motion_rules = MotionRules::Enhanced;
    world.add_player(Player::new(0, Team::USA, "Drivers", true));
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors
        .apply_source(
            r#"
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
"#,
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
    world
}

#[test]
fn world_stress_synthetic_opposing_street_traffic() {
    super::heli_motion_tests::isolated_at(
        module_path!(),
        "world_stress_synthetic_opposing_street_traffic",
        || {
            let mut world = street();
            let start = [Vec3::new(60., 0., 200.), Vec3::new(340., 0., 200.)];
            let ids = start.map(|p| world.create_object("StreetVehicle", Team::USA, p).unwrap());
            let (b, partition) = world.host_object_and_partition_mut(ids[1]).unwrap();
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
            let mut drift = 0f32;
            for tick in 0..600 {
                if tick == 122 {
                    let dir = tempfile::TempDir::new().unwrap();
                    let mut saves =
                        crate::save_load::SaveFileManager::with_save_directory(dir.path());
                    saves.init().unwrap();
                    saves.quick_save(&world).unwrap();
                    let save = saves.load_game_snapshot("quicksave").unwrap();
                    let mut loaded = street();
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
                    margin = margin.min(20. - (p.z - 200.).abs() - pair[i].span(Vec3::Z));
                }
                let penetration = pair[0]
                    .separation(pair[1], pair[1].center - pair[0].center)
                    .length();
                if penetration > worst.0 {
                    worst = (penetration, tick);
                }
            }
            assert!(
                reached == [true, true] && drift < 0.01 && margin >= -0.01 && worst.0 < 0.02,
                "street arrivals {reached:?} drift {drift} margin {margin} overlap {worst:?}"
            );
        },
    );
}
