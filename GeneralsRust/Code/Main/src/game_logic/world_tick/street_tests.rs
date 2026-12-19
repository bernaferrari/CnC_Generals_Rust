//! Ground traffic exercised through the authored locomotor and live tick.
use super::contact_geometry::Hull;
use crate::game_logic::{GameLogic, Player, Team};
use generals_sim::{pathfinding::PathfindCellType, world_rules::MotionRules};
use glam::Vec3;

#[derive(Clone, Copy, Debug)]
enum Street {
    Open,
    Gate,
    Tunnel,
    Confined,
}

impl Street {
    fn half_length(self) -> f32 {
        match self {
            Self::Open => 0.,
            Self::Gate => 10.,
            Self::Tunnel => 40.,
            Self::Confined => 200.,
        }
    }

    fn shoulders(self, world: &mut GameLogic, kind: PathfindCellType) {
        let grid = &mut world.pathfinding_system.grid;
        for x in 0..40 {
            let x = x as f32 * 10. + 5.;
            if (x - 200.).abs() < self.half_length() {
                for z in [185., 215.] {
                    let cell = grid.world_to_grid(Vec3::new(x, 0., z));
                    grid.set_cell_type(cell, kind);
                }
            }
        }
    }
}

fn street(layout: Street, appearance: &str) -> GameLogic {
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
Locomotor StreetWalk
  Surfaces = GROUND
  Speed = 30
  Acceleration = 60
  Braking = 60
  TurnRate = 360
  Appearance = TWO_LEGS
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
Object StreetWalker
  KindOf = PRELOAD SELECTABLE INFANTRY
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Geometry = CYLINDER
  GeometryMajorRadius = 2
  GeometryHeight = 6
  Behavior = AIUpdateInterface ModuleTag_AI
  End
  Locomotor = SET_NORMAL StreetWalk
End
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
    layout.shoulders(&mut world, PathfindCellType::Impassable);
    world
}

#[test]
fn world_stress_synthetic_opposing_street_traffic() {
    super::heli_motion_tests::isolated_at(
        module_path!(),
        "world_stress_synthetic_opposing_street_traffic",
        || crossing(Street::Open, "TREADS", false),
    );
}

#[test]
fn world_stress_synthetic_opposing_street_gate() {
    super::heli_motion_tests::isolated_at(
        module_path!(),
        "world_stress_synthetic_opposing_street_gate",
        || {
            crossing(Street::Gate, "TREADS", false);
            crossing(Street::Gate, "TREADS", true);
        },
    );
}

#[test]
fn world_stress_synthetic_opposing_street_wheels() {
    super::heli_motion_tests::isolated_at(
        module_path!(),
        "world_stress_synthetic_opposing_street_wheels",
        || {
            crossing(Street::Gate, "FOUR_WHEELS", false);
            crossing(Street::Gate, "FOUR_WHEELS", true);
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
                        Street::Gate,
                        appearance,
                        mirrored,
                        [90., 60., 30., 310.],
                        [345., 315., 285., 55.],
                    );
                    drive(
                        Street::Gate,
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

#[test]
fn world_stress_synthetic_opposing_street_no_shoulder() {
    super::heli_motion_tests::isolated_at(
        module_path!(),
        "world_stress_synthetic_opposing_street_no_shoulder",
        || {
            for appearance in ["TREADS", "FOUR_WHEELS"] {
                for mirrored in [false, true] {
                    crossing(Street::Confined, appearance, mirrored);
                    crossing(Street::Tunnel, appearance, mirrored);
                }
            }
        },
    );
}

fn crossing(layout: Street, appearance: &str, mirrored: bool) {
    drive(layout, appearance, mirrored, [60., 340.], [340., 60.]);
}

fn drive<const N: usize>(
    layout: Street,
    appearance: &str,
    mirrored: bool,
    from: [f32; N],
    to: [f32; N],
) {
    let mut world = street(layout, appearance);
    let gate = matches!(layout, Street::Gate | Street::Tunnel);
    let confined = matches!(layout, Street::Confined);
    let mut stopped = true;
    let mut min_gap = f32::MAX;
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
            let mut loaded = street(layout, appearance);
            saves
                .restore_game_snapshot(&save.snapshot, &mut loaded)
                .unwrap();
            replay = Some(loaded);
        }
        if confined && tick == 240 {
            layout.shoulders(&mut world, PathfindCellType::Clear);
            layout.shoulders(replay.as_mut().unwrap(), PathfindCellType::Clear);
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
            if confined && (180..240).contains(&tick) {
                stopped &= world
                    .host_object(ids[i])
                    .unwrap()
                    .movement
                    .velocity
                    .length()
                    < 0.1;
            }
            if (gate || (confined && tick < 240))
                && (p.x - 200.).abs() < layout.half_length() + hulls[i].span(Vec3::X)
            {
                margin = margin.min(10. - (p.z - 200.).abs() - hulls[i].span(Vec3::Z));
            }
            margin = margin.min(20. - (p.z - 200.).abs() - hulls[i].span(Vec3::Z));
        }
        if confined && tick < 240 {
            min_gap = min_gap.min(
                (hulls[1].center.x - hulls[0].center.x).abs()
                    - hulls[0].span(Vec3::X)
                    - hulls[1].span(Vec3::X),
            );
        }
        if gate && (hulls[0].center.x - 200.).abs() < layout.half_length() + hulls[0].span(Vec3::X)
        {
            let last = hulls[N - 1];
            let exit = (last.center.x - 200.) * if mirrored { 1. } else { -1. };
            entered_before_clear |= exit < layout.half_length() + last.span(Vec3::X);
        }
        if gate && (hulls[N - 1].center.x - 200.).abs() < 10. {
            let waiting = world.host_object(ids[0]).unwrap();
            waited |= (hulls[0].center.x - 200.).abs() > layout.half_length() + 8.
                && waiting.movement.velocity.length() < 1.;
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
        stopped
            && min_gap > 0.5
            && !entered_before_clear
            && (!gate || waited)
            && reached == [true; N]
            && drift < 0.01
            && margin >= -0.01
            && worst.0 < 0.02,
        "street arrivals {reached:?} {layout:?} stopped {stopped} gap {min_gap} {appearance} mirrored {mirrored} waited {waited} early {entered_before_clear} drift {drift} margin {margin} overlap {worst:?}"
    );
}

#[test]
fn world_stress_synthetic_opposing_street_parked() {
    super::heli_motion_tests::isolated_at(
        module_path!(),
        "world_stress_synthetic_opposing_street_parked",
        || {
            let mut world = street(Street::Open, "TREADS");
            let start = Vec3::new(60., 0., 200.);
            let id = world
                .create_object("StreetVehicle", Team::USA, start)
                .unwrap();
            world
                .create_object("StreetVehicle", Team::USA, start + Vec3::X * 16.5)
                .unwrap();
            world
                .update_owned_partition_with_effects(&mut Default::default())
                .unwrap();
            let end = start + Vec3::X;
            let step = |w: &GameLogic| {
                w.sweep_travel(w.host_object(id).unwrap(), end, Vec3::X * 30.)
                    .end
            };
            assert!((60.4..=60.5).contains(&step(&world).x));
            world.motion_rules = MotionRules::Classic;
            assert_eq!(step(&world), end);
            let grid = &mut world.pathfinding_system.grid;
            grid.set_cell_type(grid.world_to_grid(start), PathfindCellType::Obstacle);
            let radii = glam::Vec2::new(8., 5.);
            assert_eq!(
                grid.passing_lane_end(start, end, glam::Vec2::X, radii, false),
                Some(start)
            );
            assert!(
                grid.chassis_contact(start, end, glam::Vec2::X, radii, false)
                    .is_none()
            );
        },
    );
}

#[test]
fn world_stress_synthetic_surface_braking() {
    super::heli_motion_tests::isolated_at(module_path!(), "world_stress_synthetic_surface_braking", || {
        use generals_sim::material::Material;
        for appearance in ["FOUR_WHEELS", "TREADS", "MOTORCYCLE"] {
            let dry = brake_run(appearance, Material::Concrete, false);
            let snow = brake_run(appearance, Material::Snow, false);
            let wet = brake_run(appearance, Material::Concrete, true);
            assert!(wet > dry, "{appearance} braking distance wet={wet} dry={dry}");
            assert!(snow > dry, "{appearance} braking distance snow={snow} paving={dry}");
        }
    });
}

fn brake_run(appearance: &str, material: generals_sim::material::Material, after_rain: bool) -> f32 {
    use crate::game_logic::ground_surface::GroundSurface;
    let mut world = street(Street::Open, appearance);
    world.world_services.terrain().write().unwrap().height_map_mut()
        .admit(81, 81, 0, vec![0; 81 * 81]).unwrap();
    world.ground_surface = Some(GroundSurface::new(81, 0, vec![material as u8; 81 * 81].into()));
    if after_rain {
        world.set_weather_visible(false);
        world.set_weather_state("rain", 1., 0., 0.);
        for _ in 0..600 {
            world.update_with_dt(1. / 30.);
        }
        world.set_weather_state("normal", 0., 0., 0.);
        assert!(world.ground_surface.as_ref().unwrap().moisture.get(material) > 0.6);
    }
    // Even-width vehicles plan on grid intersections, not cell centres.
    let start = Vec3::new(60., 0., 210.);
    let goal = Vec3::new(270., 0., 210.);
    let id = world.create_object("StreetVehicle", Team::USA, start).unwrap();
    world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    world.move_object_with_pathfinding_for_test(id, goal, None);
    let driver = world.host_object(id).unwrap();
    let goal = driver.movement.path.last().copied().unwrap_or(goal);
    let mut braking_at = None;
    let mut replay: Option<GameLogic> = None;
    let mut last = start;
    for tick in 0..360 {
        world.update_with_dt(1. / 30.);
        let driver = world.host_object(id).unwrap();
        let p = driver.get_position();
        assert!(p.x >= last.x - 0.01 && p.x <= goal.x + 1., "{appearance} {material:?} tick {tick} {last:?} -> {p:?}");
        last = p;
        if let Some(loaded) = &mut replay {
            loaded.update_with_dt(1. / 30.);
            assert_eq!(loaded.ground_surface.as_ref().unwrap().moisture,
                       world.ground_surface.as_ref().unwrap().moisture);
            let peer = loaded.host_object(id).unwrap();
            assert!(peer.get_position().distance(p) < 0.01, "{appearance} {material:?} tick {tick} {:?} vs {p:?}", peer.get_position());
            assert!(peer.movement.velocity.distance(driver.movement.velocity) < 0.01,
                "{appearance} {material:?} tick {tick} velocity {:?} vs {:?}", peer.movement.velocity, driver.movement.velocity);
        } else if driver.is_braking && driver.movement.velocity.x > 1. {
            braking_at = Some(goal.x - p.x);
            let dir = tempfile::TempDir::new().unwrap();
            let mut saves = crate::save_load::SaveFileManager::with_save_directory(dir.path());
            saves.init().unwrap();
            saves.quick_save(&world).unwrap();
            let save = saves.load_game_snapshot("quicksave").unwrap();
            let mut loaded = street(Street::Open, appearance);
            saves.restore_game_snapshot(&save.snapshot, &mut loaded).unwrap();
            replay = Some(loaded);
        }
    }
    assert!(last.distance(goal) < 12., "{appearance} {material:?} final {last:?}");
    assert!(world.host_object(id).unwrap().movement.velocity.length() < 0.01);
    braking_at.expect("drive must actually brake while moving")
}

// Run real path delivery and steering through perpendicular lanes. No
// template-specific passenger, supply or combat AI participates.
fn intersection(appearance: &str) -> GameLogic {
    let mut world = street(Street::Open, appearance);
    let grid = &mut world.pathfinding_system.grid;
    for x in 0..40 {
        for z in [175., 225.] {
            let cell = grid.world_to_grid(Vec3::new(10. * x as f32 + 5., 0., z));
            grid.set_cell_type(cell, PathfindCellType::Clear);
        }
    }
    world
}

#[test]
fn shared_crossing_replays_after_save() {
    super::heli_motion_tests::isolated_at(
        module_path!(),
        "shared_crossing_replays_after_save",
        || {
            for (appearance, turn_around) in ["TREADS", "FOUR_WHEELS", "MOTORCYCLE"]
                .into_iter().flat_map(|kind| [(kind, false), (kind, true)])
            {
                let mut world = intersection(appearance);
                let center = Vec3::new(200., 0., 200.);
                let legs = [Vec3::X, Vec3::Z];
                let ids = legs.map(|axis| {
                    world
                        .create_object("StreetVehicle", Team::USA, center - axis * 80.)
                        .unwrap()
                });
                let (driver, partition) = world.host_object_and_partition_mut(ids[1]).unwrap();
                // Positive yaw faces -Z. Turning around delays the second driver
                // enough that the two arrival windows may no longer overlap.
                let yaw = std::f32::consts::FRAC_PI_2;
                driver.set_orientation_with_partition_owner(if turn_around { yaw } else { -yaw }, partition);
                world
                    .update_owned_partition_with_effects(&mut Default::default())
                    .unwrap();
                for i in 0..2 {
                    world.move_object_with_pathfinding_for_test(
                        ids[i],
                        center + legs[i] * 80.,
                        None,
                    );
                }
                let mut replay = None;
                let mut yielded = false;
                for tick in 0..260 {
                    if tick == 69 {
                        let dir = tempfile::TempDir::new().unwrap();
                        let mut saves =
                            crate::save_load::SaveFileManager::with_save_directory(dir.path());
                        saves.init().unwrap();
                        saves.quick_save(&world).unwrap();
                        let save = saves.load_game_snapshot("quicksave").unwrap();
                        let mut loaded = intersection(appearance);
                        saves
                            .restore_game_snapshot(&save.snapshot, &mut loaded)
                            .unwrap();
                        replay = Some(loaded);
                    }
                    world.update_with_dt(1. / 30.);
                    let [a, b] = ids.map(|id| Hull::of(world.host_object(id).unwrap()));
                    assert!(
                        a.separation(b, b.center - a.center).length() < 0.02,
                        "{appearance} tick {tick} overlap {:?} {:?}",
                        a.center,
                        b.center
                    );
                    for i in 0..2 {
                        let driver = world.host_object(ids[i]).unwrap();
                        let distance = (center - driver.get_position()).dot(legs[i]);
                        assert!(driver.movement.velocity.is_finite() && distance.is_finite());
                        if (13.0..32.0).contains(&distance)
                            && driver.movement.velocity.length() < 27.
                        {
                            yielded = true;
                        }
                    }
                    if let Some(loaded) = &mut replay {
                        loaded.update_with_dt(1. / 30.);
                        for id in ids {
                            let original = world.host_object(id).unwrap();
                            let restored = loaded.host_object(id).unwrap();
                            assert_eq!(
                                (original.get_position(), original.movement.velocity),
                                (restored.get_position(), restored.movement.velocity),
                                "{appearance} tick {tick} driver {id:?}"
                            );
                        }
                    }
                }
                if !turn_around {
                    assert!(yielded, "{appearance} never slowed in advance");
                }
                for i in 0..2 {
                    let p = world.host_object(ids[i]).unwrap().get_position();
                    assert!(
                        p.distance(center + legs[i] * 80.) < 12.,
                        "{appearance} stuck at {p:?}"
                    );
                }
            }
        },
    );
}

#[test]
#[ignore = "manual simulation performance probe"]
fn dense_traffic_tick_cost() {
    let mut world = intersection("FOUR_WHEELS");
    let mut fleet = Vec::new();
    for row in 0..24 {
        for col in 0..16 {
            let start = Vec3::new(-330. + 24. * col as f32, 0., -322. + 28. * row as f32);
            let id = world
                .create_object("StreetVehicle", Team::USA, start)
                .unwrap();
            fleet.push((id, start));
        }
    }
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    let planning = std::time::Instant::now();
    for &(id, start) in &fleet {
        world.move_object_with_pathfinding_for_test(id, start + Vec3::X * 300., None);
    }
    eprintln!("Initial routes {:?}", planning.elapsed());
    let mut times = Vec::with_capacity(180);
    for tick in 0..210 {
        let start = std::time::Instant::now();
        world.update_with_dt(1. / 30.);
        if tick >= 30 {
            times.push(start.elapsed());
        }
    }
    times.sort_unstable();
    let moved = fleet
        .iter()
        .filter(|(id, p)| world.host_object(*id).unwrap().get_position().x > p.x + 10.)
        .count();
    eprintln!(
        "{} vehicles, {moved} moved, p50 {:?}, p95 {:?}, max {:?}",
        fleet.len(),
        times[90],
        times[171],
        times[179]
    );
    assert_eq!(moved, fleet.len());
}

#[test]
fn crossing_with_infantry_reserves_only_the_same_floor() {
    for walker_first in [true, false] {
        let mut world = intersection("FOUR_WHEELS");
        let center = Vec3::new(200., 0., 200.);
        let axes = [Vec3::X, Vec3::Z];
        let ids = [0, 1].map(|i| {
            let name = if (i == 0) == walker_first {
                "StreetWalker"
            } else {
                "StreetVehicle"
            };
            let id = world
                .create_object(name, Team::USA, center - axes[i] * (11. + i as f32))
                .unwrap();
            let (o, _) = world.host_object_and_partition_mut(id).unwrap();
            o.movement.target_position = Some(center + axes[i] * 60.);
            o.movement.velocity = axes[i] * 30.;
            id
        });
        world
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        let braking = |i: usize| {
            world
                .traffic_plan(
                    &super::street_traffic::TrafficFrame::capture(&world),
                    world.host_object(ids[i]).unwrap(),
                    axes[i],
                    60.,
                )
                .is_some_and(|plan| plan.speed_limit < 30.)
        };
        assert_ne!(braking(0), braking(1));
        world
            .host_object_and_partition_mut(ids[1])
            .unwrap()
            .0
            .pathfind_layer = generals_sim::pathfinding::PathfindLayerEnum::Top as u8;
        for i in 0..2 {
            assert!(
                world
                    .traffic_plan(
                        &super::street_traffic::TrafficFrame::capture(&world),
                        world.host_object(ids[i]).unwrap(),
                        axes[i],
                        60.
                    )
                    .is_none_or(|plan| plan.speed_limit.is_infinite())
            );
        }
    }
}

#[test]
fn accepted_order_replaces_temporary_yield_only() {
    let mut world = intersection("FOUR_WHEELS");
    let p = Vec3::new(100., 0., 100.);
    let id = world.create_object("StreetVehicle", Team::USA, p).unwrap();
    let peer = world
        .create_object("StreetVehicle", Team::USA, p - Vec3::X * 50.)
        .unwrap();
    let (o, _) = world.host_object_and_partition_mut(id).unwrap();
    o.movement_yield
        .arm_move_away(peer, Some(p - Vec3::Z * 50.), 300);
    o.movement_yield.request_other_move_away = Some(peer);
    world.move_object_with_pathfinding_for_test(id, p + Vec3::X * 100., None);
    let y = world.host_object(id).unwrap().movement_yield;
    assert!(!y.is_moving_away() && y.move_away_destination.is_none());
    assert_eq!(y.request_other_move_away, Some(peer));
}

#[test]
fn infantry_traffic_passes_parked_chassis() {
    let mut world = street(Street::Open, "TREADS");
    let start = Vec3::new(135., 0., 195.);
    let goal = start + Vec3::X * 120.;
    let id = world.create_object("StreetWalker", Team::USA, start).unwrap();
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    world.move_object_with_pathfinding_for_test(id, goal, None);
    let parked = start + Vec3::X * 60.;
    let tank = world
        .create_object("StreetVehicle", Team::USA, parked)
        .unwrap();
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    for _ in 0..3 {
        world.update_with_dt(1. / 30.);
    }
    assert!(world.host_object(id).unwrap().get_position().distance(parked) > 45.);
    world.set_fixture_object_position(tank, parked);
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    let tank_home = world.host_object(tank).unwrap().get_position();
    for _ in 0..270 {
        world.update_with_dt(1. / 30.);
        let p = world.host_object(id).unwrap().get_position();
        let tank_obj = world.host_object(tank).unwrap();
        let tank_pos = tank_obj.get_position();
        let yaw = tank_obj.get_orientation();
        assert!(
            tank_pos.distance(tank_home) < 0.1,
            "parked chassis moved from {tank_home:?} to {tank_pos:?} yaw={yaw}"
        );
        let x_axis = Vec3::new(yaw.cos(), 0., -yaw.sin());
        let z_axis = Vec3::new(yaw.sin(), 0., yaw.cos());
        let d = p - tank_pos;
        let clearance = (d.dot(x_axis).abs() - 8.)
            .max(0.)
            .hypot((d.dot(z_axis).abs() - 5.).max(0.));
        assert!(
            clearance >= 1.95,
            "entered chassis {p:?} tank_pos={tank_pos:?} yaw={yaw} clearance={clearance}"
        );
    }
    let end = world.host_object(id).unwrap().get_position();
    assert!(end.distance(goal) < 6., "stalled at {end:?}");
}

#[test]
fn infantry_traffic_stops_short_of_parked_chassis_without_detouring() {
    let mut world = street(Street::Open, "TREADS");
    let start = Vec3::new(135., 0., 195.);
    let goal = start + Vec3::X * 50.;
    let id = world.create_object("StreetWalker", Team::USA, start).unwrap();
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    world.move_object_with_pathfinding_for_test(id, goal, None);
    let parked = start + Vec3::X * 70.;
    let tank = world
        .create_object("StreetVehicle", Team::USA, parked)
        .unwrap();
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    for _ in 0..3 {
        world.update_with_dt(1. / 30.);
    }
    world.set_fixture_object_position(tank, parked);
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    for _ in 0..180 {
        world.update_with_dt(1. / 30.);
        let p = world.host_object(id).unwrap().get_position();
        assert!((p.z - 195.).abs() < 1., "detoured to {p:?}");
    }
    let end = world.host_object(id).unwrap().get_position();
    assert!(end.distance(goal) < 6., "stalled at {end:?}");
}

#[test]
fn infantry_traffic_steers_around_a_firing_rank_without_changing_its_order() {
    let mut world = street(Street::Open, "TREADS");
    let p = Vec3::new(200., 0., 200.);
    let goal = p + Vec3::X * 60.;
    let mover = world.create_object("StreetWalker", Team::USA, p).unwrap();
    let peer = world
        .create_object("StreetWalker", Team::USA, p + Vec3::X * 7.)
        .unwrap();
    world.host_object_and_partition_mut(mover).unwrap().0.movement.target_position = Some(goal);
    world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    let plan = |world: &GameLogic| {
        world.traffic_plan(
            &super::street_traffic::TrafficFrame::capture(world),
            world.host_object(mover).unwrap(),
            Vec3::X,
            60.,
        )
    };
    let pass = plan(&world).expect("stationary infantry still occupy their lane");
    assert!(pass.heading.x > 0. && pass.heading.z > 0., "{pass:?}");
    assert_eq!(world.host_object(mover).unwrap().movement.target_position, Some(goal));
    let moving = world.host_object_and_partition_mut(peer).unwrap().0;
    moving.movement.target_position = Some(goal);
    moving.movement.velocity = Vec3::X * 30.;
    assert!(plan(&world).is_none(), "a moving file keeps its course");
    let other_floor = world.host_object_and_partition_mut(peer).unwrap().0;
    other_floor.movement.target_position = None;
    other_floor.movement.velocity = Vec3::ZERO;
    other_floor.pathfind_layer = generals_sim::pathfinding::PathfindLayerEnum::Top as u8;
    assert!(plan(&world).is_none());
}

#[test]
fn crowd_flow_narrow_passage_compression_and_reexpansion() {
    super::heli_motion_tests::isolated_at(
        module_path!(),
        "crowd_flow_narrow_passage_compression_and_reexpansion",
        || {
            // Same blob twice: once ordered as one enhanced crowd group move
            // (shared flow field), once as individual orders (baseline
            // enhanced traffic). Crowd steering must never wedge worse than
            // the baseline it improves on.
            let run_blob = |group_order: bool| {
                let mut world = street(Street::Gate, "TWO_LEGS");
                let mut ids = Vec::new();
                for row in 0..4 {
                    for col in 0..6 {
                        // z rows centered in the passable corridor cells
                        // (walls occupy the 180-190 and 210-220 cell bands).
                        let pos = Vec3::new(50. + col as f32 * 10., 0., 193.5 + row as f32 * 4.5);
                        ids.push(
                            world
                                .create_object("StreetWalker", Team::USA, pos)
                                .unwrap(),
                        );
                    }
                }
                world
                    .update_owned_partition_with_effects(&mut Default::default())
                    .unwrap();
                let dest = Vec3::new(360., 0., 200.);
                if group_order {
                    let mut exec = crate::command_executor::CommandExecutor::new(&mut world, 0);
                    assert!(matches!(
                        exec.execute_move(&ids, dest),
                        Ok(crate::command_system::CommandResult::Success)
                    ));
                } else {
                    for id in &ids {
                        world.move_object_with_pathfinding_for_test(*id, dest, None);
                    }
                }
                (world, ids)
            };
            let (mut world, ids) = run_blob(true);
            let (mut baseline_world, baseline_ids) = run_blob(false);
            // The shared crowd-flow hint is stamped on every walker.
            let hint = world.host_object(ids[0]).unwrap().crowd_flow_goal;
            assert!(hint.is_some(), "enhanced group move stamps the flow hint");
            for id in &ids {
                assert_eq!(
                    world.host_object(*id).unwrap().crowd_flow_goal,
                    hint,
                    "one shared flow field for the whole group"
                );
            }
            assert!(
                baseline_world
                    .host_object(baseline_ids[0])
                    .unwrap()
                    .crowd_flow_goal
                    .is_none(),
                "individual orders carry no crowd hint"
            );
            let mut reached = 0usize;
            let mut baseline_reached = 0usize;
            let mut worst_overlap = 0f32;
            let mut baseline_worst_overlap = 0f32;
            let mut ever_in_wall = false;
            for _tick in 0..1400 {
                world.update_with_dt(1. / 30.);
                baseline_world.update_with_dt(1. / 30.);
                let hulls: Vec<_> = ids
                    .iter()
                    .map(|id| Hull::of(world.host_object(*id).unwrap()))
                    .collect();
                let baseline_hulls: Vec<_> = baseline_ids
                    .iter()
                    .map(|id| Hull::of(baseline_world.host_object(*id).unwrap()))
                    .collect();
                for (i, body) in baseline_hulls.iter().enumerate() {
                    for other in baseline_hulls.iter().skip(i + 1) {
                        let penetration =
                            body.separation(*other, other.center - body.center).length();
                        baseline_worst_overlap = baseline_worst_overlap.max(penetration);
                    }
                }
                baseline_reached = baseline_hulls
                    .iter()
                    .filter(|h| (h.center.x - 360.).abs() < 30. && (h.center.z - 200.).abs() < 40.)
                    .count();
                // baseline shares one exact click destination; proximity is correct there
                for (i, body) in hulls.iter().enumerate() {
                    // Center never inside an impassable cell — the steering
                    // contract is that flow/avoidance never pushes a unit
                    // into a wall cell, not that continuous hulls never
                    // overlap cell-quantized wall edges.
                    let cell = world
                        .pathfinding_system
                        .grid
                        .world_to_grid(body.center);
                    if world.pathfinding_system.grid.is_valid_pos(cell)
                        && !world
                            .pathfinding_system
                            .grid
                            .cell_passable_for(cell, generals_sim::pathfinding::SURFACE_GROUND, false)
                    {
                        ever_in_wall = true;
                    }
                    for other in hulls.iter().skip(i + 1) {
                        let penetration =
                            body.separation(*other, other.center - body.center).length();
                        // Wedging matters inside the funnel; transient
                        // brushing at the arrival crowd is measured
                        // separately in the settled end state below.
                        let in_funnel = (120. ..=300.).contains(&body.center.x)
                            || (120. ..=300.).contains(&other.center.x);
                        if in_funnel && penetration > worst_overlap {
                            worst_overlap = penetration;
                        }
                    }
                }
                reached = ids
                    .iter()
                    .zip(hulls.iter())
                    .filter(|(id, h)| {
                        let unit = world.host_object(**id).unwrap();
                        let slot = unit
                            .requested_destination
                            .unwrap_or(Vec3::new(360., 0., 200.));
                        let at_slot = (h.center.x - slot.x).abs() < 12.
                            && (h.center.z - slot.z).abs() < 12.;
                        // Formation rows trail behind the click point, so
                        // also count units settled inside the formation area.
                        let settled_in_formation = (h.center.x - 360.).abs() < 50.
                            && (h.center.z - 200.).abs() < 30.
                            && unit.movement.velocity.length() < 1.;
                        at_slot || settled_in_formation
                    })
                    .count();
                if reached == ids.len() {
                    break;
                }
            }
            // Let the arrival crowd settle, then verify the re-expanded
            // formation is non-overlapping in its end state.
            for _ in 0..120 {
                world.update_with_dt(1. / 30.);
            }
            let hulls: Vec<_> = ids
                .iter()
                .map(|id| Hull::of(world.host_object(*id).unwrap()))
                .collect();
            let mut settled_overlap = 0f32;
            for (i, body) in hulls.iter().enumerate() {
                for other in hulls.iter().skip(i + 1) {
                    settled_overlap = settled_overlap
                        .max(body.separation(*other, other.center - body.center).length());
                }
            }
            let unreached: Vec<_> = ids
                .iter()
                .zip(hulls.iter())
                .filter(|(id, h)| {
                    let unit = world.host_object(**id).unwrap();
                    let slot = unit
                        .requested_destination
                        .unwrap_or(Vec3::new(360., 0., 200.));
                    let at_slot = (h.center.x - slot.x).abs() < 12.
                        && (h.center.z - slot.z).abs() < 12.;
                    let settled_in_formation = (h.center.x - 360.).abs() < 50.
                        && (h.center.z - 200.).abs() < 30.
                        && unit.movement.velocity.length() < 1.;
                    !(at_slot || settled_in_formation)
                })
                .map(|(_, h)| (h.center.x, h.center.z))
                .collect();
            assert!(
                !ever_in_wall,
                "no walker ever pushed into the impassable shoulders"
            );
            assert!(
                worst_overlap <= baseline_worst_overlap + 0.25,
                "crowd steering never wedges worse than the enhanced baseline: crowd={worst_overlap} baseline={baseline_worst_overlap}"
            );
            assert!(
                settled_overlap < 0.5,
                "re-expanded formation settles non-overlapping: {settled_overlap}"
            );
            assert!(
                reached >= ids.len() * 3 / 4,
                "crowd compresses through the gate and re-expands: {reached}/{} (baseline {baseline_reached})",
                ids.len()
            );
        },
    );
}
