//! Permanent Enhanced world-interaction scenarios.
//!
//! Each scenario runs a short Enhanced simulation, saves the whole world in
//! the middle of the interaction through the ordinary save path
//! (`SnapshotBuilder` -> `generals_save::codec` -> decode -> restore into a
//! fresh world), keeps simulating the live world and the restored one side by
//! side, and requires the same outcome: positions, health, behaviour state,
//! spawned bodies, the logic random stream and the navigation cells.
//!
//! `world_scenarios_crowded_enhanced_tick_cost` is an `#[ignore]`d
//! measurement; see `docs/world-interactions.md` for how to run it.
use crate::game_logic::host_structure_collapse::HostStructureCollapseState;
use crate::game_logic::host_topple::HostToppleState;
use crate::game_logic::{GameLogic, ObjectId, Team};
use generals_sim::world_rules::MotionRules;
use glam::Vec3;
use std::fmt::Write as _;

const CENTER: Vec3 = Vec3::new(105., 0., 105.);

const SCENE: &str = r#"
Object ScenarioHall
  KindOf = STRUCTURE IMMOBILE
  Geometry = BOX
  GeometryMajorRadius = 12
  GeometryMinorRadius = 12
  GeometryHeight = 30
  Body = ActiveBody BodyTag
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = StructureCollapseUpdate Sink
    MinBurstDelay = 3
    MaxBurstDelay = 3
  End
End
Object ScenarioTank
  KindOf = VEHICLE
  Geometry = BOX
  GeometryMajorRadius = 3
  GeometryMinorRadius = 2
  GeometryHeight = 3
  Body = ActiveBody BodyTag
    MaxHealth = 400
    InitialHealth = 400
  End
  Behavior = PhysicsBehavior Physics
    Mass = 50
  End
End
Object ScenarioRifleman
  KindOf = INFANTRY
  Geometry = CYLINDER
  GeometryMajorRadius = 1
  GeometryHeight = 2
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
End
Object ScenarioTree
  KindOf = IMMOBILE SHRUBBERY
  Geometry = CYLINDER
  GeometryMajorRadius = 2
  GeometryHeight = 10
  Body = ActiveBody BodyTag
    MaxHealth = 50
    InitialHealth = 50
  End
End
Object ScenarioCrawler
  KindOf = VEHICLE
  Geometry = BOX
  GeometryMajorRadius = 3
  GeometryMinorRadius = 2
  GeometryHeight = 3
  Body = ActiveBody BodyTag
    MaxHealth = 400
    InitialHealth = 400
  End
  Behavior = AIUpdateInterface Brain
  End
  Behavior = PhysicsBehavior Physics
    Mass = 50
  End
  Locomotor = SET_NORMAL ScenarioTreads
End
Object ScenarioTrooper
  KindOf = INFANTRY
  Geometry = CYLINDER
  GeometryMajorRadius = 1
  GeometryHeight = 2
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface Brain
  End
  Locomotor = SET_NORMAL ScenarioLegs
End
Object ScenarioCopter
  KindOf = AIRCRAFT VEHICLE
  Geometry = CYLINDER
  GeometryMajorRadius = 8
  GeometryHeight = 4
  Body = ActiveBody BodyTag
    MaxHealth = 300
    InitialHealth = 300
  End
  Behavior = AIUpdateInterface Brain
  End
  Behavior = PhysicsBehavior Physics
    Mass = 80
  End
  Behavior = HelicopterSlowDeathBehavior DeathTag
    DestructionDelay = 20000
    DelayFromGroundToFinalDeath = 2000
    SpiralOrbitForwardSpeed = 0
    SpiralOrbitTurnRate = 0
    SpiralOrbitForwardSpeedDamping = 0.5
    MinSelfSpin = 100
    MaxSelfSpin = 100
    SelfSpinUpdateDelay = 50
    SelfSpinUpdateAmount = 0
    FallHowFast = 100%
  End
End
"#;

/// A fresh Enhanced world with the scenario templates and the fire fixture
/// pines admitted. Restores target a world built by this same function.
fn world() -> GameLogic {
    let mut world = GameLogic::new();
    world.rules.motion_rules = MotionRules::Enhanced;
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors
        .apply_source(
            "Locomotor ScenarioTreads\n Surfaces = GROUND\n Speed = 30\n Acceleration = 60\n Braking = 60\n TurnRate = 180\n Appearance = TREADS\nEnd\n\
             Locomotor ScenarioLegs\n Surfaces = GROUND\n Speed = 20\n Acceleration = 60\n Braking = 60\n TurnRate = 360\n Appearance = TWO_LEGS\nEnd\n",
        )
        .unwrap();
    world.admit_locomotor_definitions(locomotors).unwrap();
    let pines = crate::game_logic::host_fire_spread::fire_fixture_ini(&["ScenarioPine"], &[]);
    world
        .admit_object_ini_sources([
            ("world-scenarios.ini".into(), SCENE.into()),
            ("world-scenarios-fire.ini".into(), pines),
        ])
        .unwrap();
    world
}

fn spawn(world: &mut GameLogic, name: &str, offset: Vec3) -> ObjectId {
    world.create_object(name, Team::Neutral, CENTER + offset).unwrap()
}

/// Save through the shipping codec and restore into a fresh world.
fn save_and_reload(world: &GameLogic) -> GameLogic {
    use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(world).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
    let mut restored = self::world();
    builder.restore_from_snapshot(&decoded, &mut restored).unwrap();
    assert!(restored.rules.motion_rules.enhanced());
    restored
}

/// Every registered body in id order with the state the interactions own.
fn fingerprint(world: &GameLogic) -> String {
    let mut ids: Vec<_> = world.objects.registered().map(|(id, _)| id).collect();
    ids.sort_unstable_by_key(|id| id.0);
    let mut out = format!("frame {} random {:?}\n", world.timing.frame, world.timing.logic_random.snapshot());
    for id in ids {
        let o = &world.objects[&id];
        writeln!(
            out,
            "{} {} at {:?} hp {} alive {} destroyed {} velocity {:?}\n  topple {:?}\n  collapse {:?}\n  fire {:?}",
            id.0,
            o.identity.template_name,
            o.get_position(),
            o.active_body_ledger.health.current,
            o.is_alive(),
            o.status.destroyed,
            o.movement.velocity,
            o.display.collapse.topple_data,
            o.display.collapse.structure_collapse_data,
            // FlammableUpdate::xfer omits the burning loop's audio handle,
            // so the playback receipt is deliberately not saved.
            o.condition.damage.fire_spread.as_ref().map(|f| {
                let mut f = f.clone();
                f.burning_sound_active = false;
                f
            }),
        )
        .unwrap();
    }
    out
}

/// Compare two fingerprints and name the first differing line.
fn assert_same(restored: &str, live: &str, when: &str) {
    for (r, l) in restored.lines().zip(live.lines()) {
        assert_eq!(r, l, "restored world diverged {when}");
    }
    assert_eq!(restored.lines().count(), live.lines().count(), "body count diverged {when}");
}

/// Navigation cell types in a square around `at`.
fn nav_cells(world: &GameLogic, at: Vec3, half: f32) -> Vec<String> {
    let grid = &world.pathfinding_system.grid;
    let mut cells = Vec::new();
    let mut z = at.z - half;
    while z <= at.z + half {
        let mut x = at.x - half;
        while x <= at.x + half {
            let cell = grid.world_to_grid(Vec3::new(x, 0., z));
            cells.push(format!("{cell:?}={:?}", grid.cell_type(cell)));
            x += 5.;
        }
        z += 5.;
    }
    cells
}

/// Run both worlds in lock step, comparing them after every tick.
fn continue_together(live: &mut GameLogic, restored: &mut GameLogic, ticks: u32) {
    for tick in 0..ticks {
        live.update();
        restored.update();
        assert_same(&fingerprint(restored), &fingerprint(live), &format!("{} ticks after reload", tick + 1));
    }
}

fn kill(world: &mut GameLogic, id: ObjectId) {
    use crate::game_logic::combat::DamageType;
    world
        .apply_owned_damage(
            id,
            10_000.,
            None,
            DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            &crate::game_logic::object::DamageHitContext::default(),
        )
        .unwrap();
}

/// A hall struck from the west, saved once it is visibly sinking.
fn collapse_saved_mid_sink() -> (GameLogic, GameLogic, ObjectId) {
    let mut live = world();
    let hall = spawn(&mut live, "ScenarioHall", Vec3::ZERO);
    let attacker = spawn(&mut live, "ScenarioTank", Vec3::new(-60., 0., 0.));
    live.host_object_mut(hall).unwrap().condition.damage.last_damage_source = Some(attacker);
    live.update();
    assert!(live.try_begin_structure_topple_instead_of_destroy(hall));
    let sinking = |w: &GameLogic| {
        w.host_object(hall)
            .and_then(|o| o.display.collapse.structure_collapse_data.as_ref())
            .is_some_and(|c| c.state == HostStructureCollapseState::Collapsing && c.current_height < -1.)
    };
    for _ in 0..300 {
        if sinking(&live) {
            break;
        }
        live.update();
    }
    assert!(sinking(&live), "the hall is part way down when saved:\n{}", fingerprint(&live));
    let data = live.host_object(hall).unwrap().display.collapse.structure_collapse_data.clone().unwrap();
    assert!(data.nav_released, "Enhanced opened the footprint as it began to fall");
    assert_eq!(data.fall_dir.map(|[x, _]| x > 0.9), Some(true), "it slumps away from the blow");
    let restored = save_and_reload(&live);
    (live, restored, hall)
}

fn closed_cells(world: &GameLogic) -> usize {
    nav_cells(world, CENTER, 15.).iter().filter(|c| c.ends_with("=Rubble") || c.ends_with("=Obstacle")).count()
}

#[test]
fn world_scenarios_collapse_saved_mid_sink_finishes_identically() {
    let (mut live, mut restored, hall) = collapse_saved_mid_sink();
    assert_same(&fingerprint(&restored), &fingerprint(&live), "on reload");
    assert_eq!(closed_cells(&live), 0, "nothing of the falling hall is in the way");
    continue_together(&mut live, &mut restored, 240);
    for w in [&live, &restored] {
        let done = w.host_object(hall).and_then(|o| o.display.collapse.structure_collapse_data.as_ref()).map(|c| c.state);
        assert!(
            done.is_none_or(|s| s == HostStructureCollapseState::Done),
            "the collapse completes: {done:?}"
        );
    }
}

/// The footprint that a collapse opened (`release_collapsing_footprint`) lives
/// only in the transient pathfinder grid; the restore opens it again for every
/// collapse whose `nav_released` is set (`reopen_collapses_after_load`).
#[test]
fn world_scenarios_collapse_footprint_stays_open_after_reload() {
    let (mut live, mut restored, _) = collapse_saved_mid_sink();
    assert_eq!(nav_cells(&restored, CENTER, 15.), nav_cells(&live, CENTER, 15.), "on reload");
    continue_together(&mut live, &mut restored, 240);
    assert_eq!(nav_cells(&restored, CENTER, 15.), nav_cells(&live, CENTER, 15.), "after the collapse");
}

#[test]
fn world_scenarios_tree_saved_mid_fall_lies_where_it_fell() {
    let mut live = world();
    let tree = spawn(&mut live, "ScenarioTree", Vec3::ZERO);
    let tank = spawn(&mut live, "ScenarioTank", Vec3::new(-4., 0., 0.));
    {
        let tank = live.host_object_mut(tank).unwrap();
        tank.motion.collision.crusher_level = 2;
        tank.movement.velocity = Vec3::X * 20.;
    }
    live.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    live.try_topple_on_collide_with_effects(tank, tree, &mut Default::default()).unwrap();
    let falling = |w: &GameLogic| {
        w.host_object(tree)
            .and_then(|o| o.display.collapse.topple_data.as_ref())
            .map(|t| (t.state, t.lean_radians))
    };
    let mut leaning = false;
    for _ in 0..60 {
        live.update();
        if let Some((HostToppleState::Falling, lean)) = falling(&live)
            && lean > 0.2
        {
            leaning = true;
            break;
        }
    }
    assert!(leaning, "saved part way through the fall: {:?}", falling(&live));

    let mut restored = save_and_reload(&live);
    assert_same(&fingerprint(&restored), &fingerprint(&live), "on reload");
    continue_together(&mut live, &mut restored, 150);
    for w in [&live, &restored] {
        let (state, lean) = falling(w).expect("Enhanced keeps the fallen trunk");
        assert_eq!(state, HostToppleState::Down);
        assert!(lean > 1.4, "lying flat: {lean}");
        assert!(w.host_object(tree).unwrap().is_alive());
    }
}

#[test]
fn world_scenarios_fire_saved_while_burning_spreads_identically() {
    let mut live = world();
    live.set_logic_random_seed(4242);
    let pines: Vec<_> = (0..5).map(|i| spawn(&mut live, "ScenarioPine", Vec3::new(i as f32 * 12., 0., 0.))).collect();
    let mut effects = Default::default();
    assert!(live.ignite_object_fire_spread(pines[0], &mut effects));
    live.update_owned_partition_with_effects(&mut effects).unwrap();
    let burning = |w: &GameLogic| {
        pines
            .iter()
            .filter(|id| w.host_object(**id).and_then(|o| o.condition.damage.fire_spread.as_ref()).is_some_and(|f| f.is_aflame()))
            .count()
    };
    // Save once the fire has taken hold but before the stand has burned out.
    for _ in 0..30 {
        live.update();
    }
    assert!(burning(&live) >= 1, "{}", fingerprint(&live));
    let source_hp = live.host_object(pines[0]).unwrap().active_body_ledger.health.current;
    let mut restored = save_and_reload(&live);
    assert_same(&fingerprint(&restored), &fingerprint(&live), "on reload");
    continue_together(&mut live, &mut restored, 240);
    assert!(
        live.host_object(pines[0]).is_none_or(|o| o.active_body_ledger.health.current < source_hp),
        "the fire keeps burning after the reload"
    );
    let touched = pines
        .iter()
        .filter(|id| {
            live.host_object(**id)
                .and_then(|o| o.condition.damage.fire_spread.as_ref())
                .is_some_and(|f| !matches!(f.state, generals_sim::fire_spread::HostFlammableState::Normal))
        })
        .count();
    assert!(touched >= 2, "embers reached a neighbour: {}", fingerprint(&live));
}

#[test]
fn world_scenarios_crash_saved_mid_fall_crushes_the_same_bodies() {
    let mut live = world();
    let copter = spawn(&mut live, "ScenarioCopter", Vec3::new(0., 40., 0.));
    let tank = spawn(&mut live, "ScenarioTank", Vec3::ZERO);
    let soldier = spawn(&mut live, "ScenarioRifleman", Vec3::new(4., 0., 0.));
    let far = spawn(&mut live, "ScenarioTank", Vec3::new(60., 0., 0.));
    live.update();
    kill(&mut live, copter);
    let height = |w: &GameLogic| w.host_object(copter).map(|o| o.get_position().y);
    for _ in 0..90 {
        live.update();
        if height(&live).is_some_and(|y| y < 30.) {
            break;
        }
    }
    let saved_at = height(&live).expect("the wreck is still falling");
    assert!(saved_at < 40. && saved_at > 5., "saved in mid-air at {saved_at}");
    let landed = |w: &GameLogic| {
        w.host_object(copter)
            .and_then(|o| o.life.native_die_runtime.slow_death.as_ref())
            .and_then(|s| s.helicopter.as_ref())
            .and_then(|h| h.hit_ground)
    };
    assert_eq!(landed(&live), None);

    let mut restored = save_and_reload(&live);
    assert_same(&fingerprint(&restored), &fingerprint(&live), "on reload");
    continue_together(&mut live, &mut restored, 180);
    for w in [&live, &restored] {
        assert!(landed(w).is_some() || w.host_object(copter).is_none(), "the wreck reached the ground");
        let lost = |id: ObjectId, max: f32| w.host_object(id).map_or(1., |o| 1. - o.active_body_ledger.health.current / max);
        assert!(lost(tank, 400.) > 0., "the hull under the wreck is crushed:\n{}", fingerprint(w));
        assert!(lost(soldier, 100.) > 0., "so is the soldier beside it");
        assert_eq!(lost(far, 400.), 0., "nothing outside the footprint");
    }
}

// The steering patience counter can retain up to 190 ticks after moving.
// Measure uninterrupted time near a fixed ground position independently.
#[cfg(feature = "game_client")]
#[derive(Clone, Default)]
struct RouteWatch {
    anchor: Option<Vec3>,
    ticks: u32,
}

#[cfg(feature = "game_client")]
impl RouteWatch {
    fn observe(&mut self, active_position: Option<Vec3>) {
        if let (Some(anchor), Some(at)) = (self.anchor, active_position)
            && (at - anchor).with_y(0.).length_squared() <= 36.
        {
            self.ticks += 1;
            return;
        }
        self.anchor = active_position;
        self.ticks = 0;
    }

    fn stalled(&self) -> bool {
        self.ticks >= 90
    }
}

#[cfg(feature = "game_client")]
#[test]
fn route_watch_requires_ninety_complete_ticks_with_an_active_target() {
    let mut watch = RouteWatch::default();
    watch.observe(Some(CENTER));
    for _ in 0..89 {
        watch.observe(Some(CENTER));
    }
    assert!(!watch.stalled());
    watch.observe(Some(CENTER + Vec3::new(0., 20., 6.)));
    assert!(watch.stalled());
    watch.observe(None);
    watch.observe(Some(CENTER));
    assert_eq!(watch.ticks, 0);
}

#[cfg(feature = "game_client")]
#[test]
fn route_watch_resets_on_cumulative_ground_displacement() {
    let mut watch = RouteWatch::default();
    for step in 0..=7 {
        watch.observe(Some(CENTER + Vec3::X * step as f32));
    }
    assert_eq!(watch.ticks, 0);
    watch.observe(Some(CENTER + Vec3::X * 8.));
    assert_eq!(watch.ticks, 1);
}

/// Crowded Enhanced scene: a few hundred moving units, burning stands of
/// pines and a collapsing hall on a flat map, with the presentation memory
/// observing every completed tick as the native host does. Prints the mean
/// logic tick, the `WorldEnvironment::observe_travel_tick` cost, the
/// per-frame `observe` cost and the field footprint.
#[cfg(feature = "game_client")]
#[test]
#[ignore = "measurement: run with --ignored --nocapture in release"]
fn world_scenarios_crowded_enhanced_tick_cost() {
    use crate::presentation_frame::{PresentationFrame, WorldEnvironment};
    use generals_sim::environment::EnvCell;
    use generals_sim::material::Material;
    use std::time::{Duration, Instant};
    let units: usize = std::env::var("WORLD_SCENARIO_UNITS").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
    let ticks: u32 = std::env::var("WORLD_SCENARIO_TICKS").ok().and_then(|v| v.parse().ok()).unwrap_or(300).max(1);
    const EXTENT: f32 = 640.;

    let mut w = world();
    if std::env::var("WORLD_SCENARIO_RULES").is_ok_and(|r| r.eq_ignore_ascii_case("classic")) {
        w.rules.motion_rules = MotionRules::Classic;
    }
    // A bare world has no GameData and clamps zero to a one-unit
    // visibility grid. Keep that stress case available explicitly.
    let partition = std::env::var("WORLD_SCENARIO_CELL_SIZE")
        .ok()
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(40.);
    eprintln!("Partition cell size {partition}");
    w.admit_camera_application_movement(
        game_engine::common::ini::ini_game_data::CameraMovementRules {
            partition_cell_size: partition,
            ..Default::default()
        },
    );
    let mut map = game_engine::map_data::MapData::new();
    map.width = 64;
    map.height = 64;
    map.heightmap = vec![0; 64 * 64];
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    w.services.world_services.terrain().write().unwrap().try_load_map_geometry(map).unwrap();
    // Loading bare geometry bypasses the map loader. Match the path grid
    // and movement bounds to the same positive quadrant as the terrain.
    w.battle.bounds.world_min = Vec3::ZERO;
    w.battle.bounds.world_max = Vec3::new(EXTENT, 0., EXTENT);
    w.battle.bounds.world_width = EXTENT;
    w.battle.bounds.world_height = EXTENT;
    w.pathfinding_system = crate::game_logic::pathfinding::PathfindingSystem::new_with_origin(
        w.battle.bounds.world_min,
        EXTENT,
        EXTENT,
    );
    w.initialize_receiving_partition_grid().unwrap();
    w.set_logic_random_seed(7);

    // Reflect a square formation through the map center. A large formation
    // straddles the center so some orders are shorter than one grid cell.
    let side = (units as f32).sqrt().ceil() as usize;
    let mut movers = Vec::with_capacity(units);
    for i in 0..units {
        let (row, col) = (i / side, i % side);
        let at = Vec3::new(60. + col as f32 * 9., 0., 60. + row as f32 * 9.);
        let name = if i % 3 == 0 { "ScenarioCrawler" } else { "ScenarioTrooper" };
        let id = w.create_object(name, Team::Neutral, at).unwrap();
        movers.push((id, Vec3::new(EXTENT - at.x, 0., EXTENT - at.z)));
    }
    // Six stands of four pines, one tree of each alight.
    let mut fires = Vec::new();
    for stand in 0..6 {
        let base = Vec3::new(80. + stand as f32 * 85., 0., 560.);
        for k in 0..4 {
            fires.push(w.create_object("ScenarioPine", Team::Neutral, base + Vec3::X * (k as f32 * 6.)).unwrap());
        }
    }
    let hall = w.create_object("ScenarioHall", Team::Neutral, Vec3::new(560., 0., 120.)).unwrap();
    let mut effects = Default::default();
    for stand in fires.chunks(4) {
        assert!(w.ignite_object_fire_spread(stand[0], &mut effects));
    }
    w.update_owned_partition_with_effects(&mut effects).unwrap();
    let planning = Instant::now();
    for &(id, goal) in &movers {
        w.move_object_with_pathfinding_for_test(id, goal, None);
    }
    let planning = planning.elapsed();
    w.update();
    assert!(w.try_begin_structure_topple_instead_of_destroy(hall));

    let mut env = WorldEnvironment::default();
    let present = |env: &mut WorldEnvironment, w: &mut GameLogic| -> (Duration, Duration) {
        let t = Instant::now();
        let mut frame = PresentationFrame::try_build_from_logic(w, 0).unwrap();
        frame.world_env.world_min = [0.; 3];
        frame.world_env.world_max = [EXTENT; 3];
        let built = t.elapsed();
        let t = Instant::now();
        env.observe(&frame, w, |_| Material::Soil);
        (built, t.elapsed())
    };
    present(&mut env, &mut w);

    let (mut logic, mut travel, mut build, mut observe) = (Duration::ZERO, Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let mut timings = Vec::with_capacity(ticks as usize);
    let start = movers.iter().map(|(id, _)| w.host_object(*id).unwrap().get_position()).collect::<Vec<_>>();
    let mut watches = vec![RouteWatch::default(); units];
    let mut observe_routes = |world: &GameLogic| {
        for (&(id, _), watch) in movers.iter().zip(&mut watches) {
            let active = world.host_object(id).filter(|o| o.movement.target_position.is_some());
            watch.observe(active.map(|o| o.get_position()));
        }
    };
    observe_routes(&w);
    let mut steady = Duration::ZERO;
    for tick in 0..ticks {
        let t = Instant::now();
        w.update();
        let step = t.elapsed();
        logic += step;
        if tick >= 60 {
            steady += step;
        }
        timings.push((step, tick));
        let t = Instant::now();
        env.observe_travel_tick(&w, 0);
        travel += t.elapsed();
        let (b, o) = present(&mut env, &mut w);
        build += b;
        observe += o;
        observe_routes(&w);
    }
    // A unit can move a long way without ever getting closer to its goal.
    // Keep displacement for comparison with historical timings, and measure
    // actual progress separately so circling or short orders are visible.
    let (mut moved, mut closer, mut near_goal) = (0, 0, 0);
    let (mut progressed, mut stalled) = (0, 0);
    let trace = std::env::var_os("WORLD_SCENARIO_TRACE").is_some();
    for ((&(id, goal), &from), watch) in movers.iter().zip(&start).zip(watches) {
        let Some(o) = w.host_object(id) else { continue };
        let at = o.get_position();
        let distance = at.distance(goal);
        moved += usize::from(at.distance(from) > 5.);
        let gain = from.distance(goal) - distance;
        closer += usize::from(gain > 0.);
        progressed += usize::from(gain >= 5. || distance <= 5.);
        near_goal += usize::from(distance <= 5.);
        let target = o.movement.target_position;
        let held = watch.stalled();
        stalled += usize::from(held);
        if trace && ((gain < 5. && distance > 5.) || held) {
            println!("  route {id:?}: from {from:?} to {goal:?}, now {at:?}, target {target:?} ({:?}), {} consecutive active ticks within 6 ground units", o.ai_state(), watch.ticks);
        }
    }
    let burning = fires
        .iter()
        .filter(|id| w.host_object(**id).and_then(|o| o.condition.damage.fire_spread.as_ref()).is_some_and(|f| f.is_aflame()))
        .count();
    let field = env.ground();
    let (cols, rows) = field.dimensions();
    let per_cell = std::mem::size_of::<EnvCell>() + std::mem::size_of::<Material>() + std::mem::size_of::<bool>();
    let ms = |d: Duration| d.as_secs_f64() * 1000. / ticks as f64;
    println!(
        "world_scenarios perf ({:?}): {units} units ({moved} moved), {} pines ({burning} aflame at end), 1 collapse, {ticks} ticks, {} objects at end",
        w.rules.motion_rules,
        fires.len(),
        w.objects.registered().count(),
    );
    timings.sort_unstable();
    let over = timings.iter().filter(|(dt, _)| dt.as_secs_f64() > 1. / 30.).count();
    let percentile = |p: usize| timings[(timings.len() - 1) * p / 100usize].0;
    println!("  initial routes    {planning:?}");
    println!("  routes            {closer} closer, {progressed} advanced by 5 or near goal, {near_goal} within 5 units of goal, {stalled} active within 6 ground units for at least 90 consecutive ticks");
    println!("  logic tick        {:.3} ms mean, {:?} p95, {:?} p99, {over} over budget", ms(logic), percentile(95usize), percentile(99));
    println!("  slowest (duration, tick) {:?}", &timings[timings.len().saturating_sub(5)..]);
    if ticks > 60 {
        println!(
            "  logic after 2 s   {:.3} ms mean (route planning settled)",
            steady.as_secs_f64() * 1000. / (ticks - 60) as f64
        );
    }
    println!("  observe_travel_tick {:.4} ms mean", ms(travel));
    println!("  frame build       {:.3} ms mean", ms(build));
    println!("  env observe       {:.4} ms mean", ms(observe));
    println!(
        "  field {cols}x{rows} cells of {} units, ~{} KiB ({per_cell} B/cell incl. material and schedule flag)",
        generals_sim::environment::CELL,
        cols * rows * per_cell / 1024,
    );
    // Compare this across a performance change: it must not move.
    let digest = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        fingerprint(&w).hash(&mut hasher);
        hasher.finish()
    };
    println!("  state digest      {digest:016x}");
    if ticks >= 60 {
        assert!(moved > units / 2, "the crowd is actually moving: {moved}/{units}");
    }
    if ticks >= 300 && units <= 1024 && w.rules.motion_rules.enhanced() {
        assert!(progressed * 100 >= units * 95, "too many units failed to approach their goal: {progressed}/{units}");
    }
}

#[test]
fn world_scenarios_crawler_takes_a_turn_and_finishes_the_order() {
    use crate::game_logic::pathfinding::PathRoute;

    let mut w = world();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 64;
    map.height = 64;
    map.heightmap = vec![0; 64 * 64];
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    w.services.world_services.terrain().write().unwrap().try_load_map_geometry(map).unwrap();
    w.initialize_receiving_partition_grid().unwrap();
    let id = spawn(&mut w, "ScenarioCrawler", Vec3::ZERO);
    let bend = CENTER + Vec3::X * 80.;
    let end = bend + Vec3::Z * 150.;
    w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    w.move_object_with_pathfinding_for_test(id, end, None);
    // Fix the optimized route so the test isolates steering from A* tie breaks.
    let movement = &mut w.host_object_mut(id).unwrap().movement;
    movement.path = PathRoute::from_layered(vec![CENTER, bend, end], vec![1; 3]);
    movement.path.set_node_can_optimize(1, true);
    movement.path_cursor = movement.path.cursor_at_ordinal(1);
    movement.target_position = Some(bend);

    let mut exited = false;
    for _ in 0..360 {
        w.update();
        let unit = w.host_object(id).unwrap();
        let pos = unit.get_position();
        if let Some(aim) = unit.movement.target_position {
            if pos.z > bend.z + 12. {
                exited = true;
                assert!(aim.z >= pos.z - 1., "turned back at {pos:?} toward {aim:?}");
            }
        }
        if pos.distance(end) < 5. { break; }
    }
    let pos = w.host_object(id).unwrap().get_position();
    assert!(exited && pos.distance(end) < 5.,
        "exited={exited}, stopped at {pos:?}");
}

#[test]
fn world_scenarios_vertical_collapse_emits_once_and_resumes_moving_debris_after_reload() {
    use generals_sim::environment::transport::Load;
    let mut live = world();
    let hall = spawn(&mut live, "ScenarioHall", Vec3::ZERO);
    live.update();
    assert!(live.try_begin_structure_topple_instead_of_destroy(hall));
    for _ in 0..120 {
        live.update();
        if !live.battle.environment.atmosphere.fronts().is_empty() {
            break;
        }
    }
    assert_eq!(live.battle.environment.atmosphere.fronts().len(), 1);
    assert_eq!(live.battle.environment.atmosphere.fronts()[0].owner, hall.0);
    assert_eq!(live.battle.environment.landscape.transport.patches().len(), 6);
    assert!(
        live.battle.environment.landscape
            .transport
            .patches()
            .iter()
            .all(|p| matches!(p.load, Load::Falling(_, _)))
    );
    let highest = live
        .battle.environment.landscape
        .transport
        .patches()
        .iter()
        .map(|p| p.at.y)
        .fold(f32::MIN, f32::max);
    for _ in 0..6 {
        live.update();
    }
    let pieces = live.battle.environment.landscape.transport.patches();
    for piece in pieces {
        assert!(piece.at.y < highest);
        assert!(
            (piece.at - CENTER).with_y(0.).length() < 0.25,
            "vertical fall launched a chunk"
        );
    }
    let mut restored = save_and_reload(&live);
    for _ in 0..120 {
        assert_eq!(live.battle.environment.landscape, restored.battle.environment.landscape);
        assert_eq!(live.battle.environment.atmosphere, restored.battle.environment.atmosphere);
        assert_eq!(
            nav_cells(&restored, CENTER, 35.),
            nav_cells(&live, CENTER, 35.)
        );
        live.update();
        restored.update();
    }
    assert!(live.battle.environment.landscape.transport.patches().is_empty());
    assert!(live.battle.environment.atmosphere.fronts().is_empty());
    assert_eq!(closed_cells(&live), 0);
}
