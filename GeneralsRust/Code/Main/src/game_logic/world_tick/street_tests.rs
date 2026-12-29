//! Ground traffic exercised through the authored locomotor and live tick.
use super::contact_geometry::Hull;
use crate::game_logic::{GameLogic, Player, Team};
use generals_sim::object::collision_geometry::GeometryInfo;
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

    /// Each contiguous row of blocked 10 × 10 cells forms one rectangle.
    /// At the end of a row, different corners can give a turning chassis
    /// its maximum X and Z. Check both sets of separating axes.
    fn shoulder_hulls(self) -> [Hull; 2] {
        let shape = GeometryInfo::new_box(2. * self.half_length(), 10., false);
        [185., 215.].map(|z| Hull::from_partition(Vec3::new(200., 0., z), &shape, 0.))
    }
}

#[test]
fn gate_corner_distinguishes_a_rotated_near_miss_from_real_penetration() {
    let shoulder = Street::Gate.shoulder_hulls()[1];
    let shape = GeometryInfo::new_box(16., 10., false);
    let body = |x, z| {
        Hull::from_partition(Vec3::new(x, 0., z), &shape, std::f32::consts::FRAC_PI_4)
    };
    let near = body(183., 203.);
    assert!(near.center.x + near.span(Vec3::X) > 190.);
    assert!(near.center.z + near.span(Vec3::Z) > 210.);
    assert_eq!(near.separation(shoulder, shoulder.center - near.center), Vec3::ZERO);
    let inside = body(185., 205.);
    assert!(inside.separation(shoulder, shoulder.center - inside.center).length() > 0.9);
}

fn street(layout: Street, appearance: &str) -> GameLogic {
    let mut world = GameLogic::new();
    world.override_world_size(800., 800.);
    world.rules.motion_rules = MotionRules::Enhanced;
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
    let shoulders = layout.shoulder_hulls();
    let mut stopped = true;
    let mut min_gap = f32::MAX;
    let point = |x| Vec3::new(if mirrored { 400. - x } else { x }, 0., 200.);
    let start = from.map(point);
    let targets = to.map(point);
    let ids = start.map(|p| world.create_object("StreetVehicle", Team::USA, p).unwrap());
    if appearance == "FOUR_WHEELS" {
        let (driver, _) = world.host_object_and_partition_mut(ids[0]).unwrap();
        let default = driver.motion.locomotor.min_turn_speed;
        assert_eq!(
            driver.wheeled_turn_speed_floor_for(MotionRules::Classic),
            99999.
        );
        assert_eq!(
            driver.wheeled_turn_speed_floor_for(MotionRules::Enhanced),
            7.5
        );
        driver.motion.locomotor.min_turn_speed = 12.;
        for rules in [MotionRules::Classic, MotionRules::Enhanced] {
            assert_eq!(driver.wheeled_turn_speed_floor_for(rules), 12.);
        }
        driver.motion.locomotor.min_turn_speed = default;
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
    let mut met_inside = false;
    let mut drift = 0f32;
    let save_tick = if mirrored { 148 } else { 122 };
    // Three meeting two at a one-lane gate take their time.
    for tick in 0..if N > 4 { 900 } else { 600 } {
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
            // Saving just as the timer resets must preserve the point from
            // which the next progress and steering decisions are measured.
            for id in ids {
                assert_eq!(
                    loaded.host_object(id).unwrap().motion.blocking.standstill,
                    world.host_object(id).unwrap().motion.blocking.standstill,
                    "lost progress reference for {id:?} at frame {tick}"
                );
            }
            // A terrain edge must not become a building collider on reload.
            let grid = &loaded.pathfinding_system.grid;
            let wall = grid.world_to_grid(Vec3::new(125., 0., 225.));
            assert_eq!(grid.cell_type(wall), PathfindCellType::Impassable);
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
                let d = q.center.distance(hulls[i].center);
                drift = drift.max(d);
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
            if gate || (confined && tick < 240) {
                for shoulder in shoulders {
                    let penetration = hulls[i].separation(shoulder, shoulder.center - p);
                    margin = margin.min(-penetration.length());
                }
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
        // Either side may go first, but never both at once.
        let within = |forward: bool| (0..N).any(|i| (to[i] > from[i]) == forward
            && (hulls[i].center.x - 200.).abs() < layout.half_length() + hulls[i].span(Vec3::X));
        met_inside |= gate && within(true) && within(false);
        for (i, body) in hulls.iter().enumerate() {
            for (j, other) in hulls.iter().enumerate().skip(i + 1) {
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
            && !met_inside
            && reached == [true; N]
            && drift < if confined { 2. } else if N > 4 { 1. } else { 0.01 }
            // In a crowd a wheel may brush the post.
            && margin >= if N > 4 { -2. } else { -0.01 }
            // Tracks take a moment to turn and may brush each other in a crowd.
            && worst.0 < if N > 4 { 0.9 } else { 0.35 },
        "street arrivals {reached:?} {layout:?} stopped {stopped} gap {min_gap} {appearance} mirrored {mirrored} met inside {met_inside} drift {drift} margin {margin} overlap {worst:?}"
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
            world.rules.motion_rules = MotionRules::Classic;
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
    world.services.world_services.terrain().write().unwrap().height_map_mut()
        .admit(81, 81, 0, vec![0; 81 * 81]).unwrap();
    world.battle.environment.ground_surface = Some(GroundSurface::new(81, 0, vec![material as u8; 81 * 81].into()));
    if after_rain {
        world.set_weather_visible(false);
        world.set_weather_state("rain", 1., 0., 0.);
        for _ in 0..600 {
            world.update_with_dt(1. / 30.);
        }
        world.set_weather_state("normal", 0., 0., 0.);
        assert!(world.battle.environment.ground_surface.as_ref().unwrap().moisture.get(material) > 0.6);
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
            assert_eq!(loaded.battle.environment.ground_surface.as_ref().unwrap().moisture,
                       world.battle.environment.ground_surface.as_ref().unwrap().moisture);
            let peer = loaded.host_object(id).unwrap();
            assert!(peer.get_position().distance(p) < 0.01, "{appearance} {material:?} tick {tick} {:?} vs {p:?}", peer.get_position());
            assert!(peer.movement.velocity.distance(driver.movement.velocity) < 0.01,
                "{appearance} {material:?} tick {tick} velocity {:?} vs {:?}", peer.movement.velocity, driver.movement.velocity);
        } else if driver.motion.locomotor.is_braking && driver.movement.velocity.x > 1. {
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
                    // Save as the first driver enters the shared 13-unit
                    // conflict zone (8 half-length + 5 half-width).
                    if replay.is_none() && ids.iter().enumerate().any(|(i, &id)| {
                        let at = world.host_object(id).unwrap().get_position();
                        (0.0..13.0).contains(&(center - at).dot(legs[i]))
                    }) {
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
                        let cruise = driver.march_speed(world.rules.motion_rules);
                        if (13.0..32.0).contains(&distance)
                            && driver.movement.velocity.length() < 0.9 * cruise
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
                assert!(replay.is_some(), "{appearance} never entered the crossing");
                if !turn_around {
                    assert!(yielded, "{appearance} never slowed in advance");
                }
                for i in 0..2 {
                    let p = world.host_object(ids[i]).unwrap().get_position();
                    assert!(
                        p.distance(center + legs[i] * 80.) < 12.,
                        "{appearance} turned {turn_around} driver {i} stuck at {p:?} {:?}", world.host_object(ids[i]).map(|o| (o.ai_state(), o.movement.velocity, o.get_orientation(), o.movement.target_position, o.movement.path.last().copied(), o.motion.movement_yield, o.motion.locomotor.is_braking))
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
fn accepted_order_replaces_temporary_yield_only() {
    let mut world = intersection("FOUR_WHEELS");
    let p = Vec3::new(100., 0., 100.);
    let id = world.create_object("StreetVehicle", Team::USA, p).unwrap();
    let peer = world
        .create_object("StreetVehicle", Team::USA, p - Vec3::X * 50.)
        .unwrap();
    let (o, _) = world.host_object_and_partition_mut(id).unwrap();
    o.motion.movement_yield
        .arm_move_away(peer, Some(p - Vec3::Z * 50.), 300);
    o.motion.movement_yield.request_other_move_away = Some(peer);
    world.move_object_with_pathfinding_for_test(id, p + Vec3::X * 100., None);
    let y = world.host_object(id).unwrap().motion.movement_yield;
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
fn unowned_walker_goes_around_a_parked_column_without_a_fresh_order() {
    let mut world = street(Street::Open, "TREADS");
    let start = Vec3::new(175., 0., 200.);
    let goal = Vec3::new(212., 0., 200.);
    let walker = world.create_object("StreetWalker", Team::Neutral, start).unwrap();
    world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    world.move_object_with_pathfinding_for_test(walker, goal, None);
    let column = [188., 200., 212.].map(|z| {
        let center = Vec3::new(195., 0., z);
        (world.create_object("StreetVehicle", Team::Neutral, center).unwrap(), center)
    });
    world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..3 { world.update(); }
    for (tank, center) in column {
        world.set_fixture_object_position(tank, center);
    }
    world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..420 {
        world.update();
        let p = world.host_object(walker).unwrap().get_position();
        for (tank, center) in column {
            let parked = world.host_object(tank).unwrap();
            let hull = Hull::of(parked);
            let delta = p - parked.get_position();
            let clearance = hull.disc_contact(delta).1;
            assert!(delta.y.abs() < 0.1 && clearance >= 1.95,
                "walker {p:?}, tank {:?}, yaw {}, clearance {clearance}, post {center:?}",
                parked.get_position(), parked.get_orientation());
        }
        if p.distance(goal) < 4. {
            return;
        }
    }
    let unit = world.host_object(walker).unwrap();
    panic!("walker stuck at {:?}, heading for {:?}", unit.get_position(), unit.movement.target_position);
}
