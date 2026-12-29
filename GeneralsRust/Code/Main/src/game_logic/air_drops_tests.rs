//! Where a crate comes down, who gets it, and that nobody gets it for free.
use super::*;
use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};
use crate::game_logic::Player;
use game_engine::common::system::skirmish_game_info::MatchExtras;

const A: u32 = 1;
const B: u32 = 2;

fn world() -> GameLogic {
    let mut world = GameLogic::new();
    admit_fixture_content(&mut world, &[
        FixtureObject::new("Hall").kind_of("STRUCTURE MP_COUNT_FOR_VICTORY").health(500.),
        FixtureObject::new("Rifle").kind_of("INFANTRY SELECTABLE").health(100.).walker().armed("Gun"),
        FixtureObject::new("Tank").kind_of("VEHICLE SELECTABLE").health(300.),
        FixtureObject::new(SUPPLY_DROP_CARGO_TRANSPORT).kind_of("AIRCRAFT VEHICLE TRANSPORT FORCEATTACKABLE").health(1000.),
        FixtureObject::new(SUPPLY_DROP_PAYLOAD_TEMPLATE).kind_of("PARACHUTABLE CRATE"),
    ], &[FixtureWeapon::new("Gun").damage(1.).range(10.)]);
    for (id, team) in [(A, Team::USA), (B, Team::GLA)] {
        let mut player = Player::new(id, team, "Player", false);
        player.resources.supplies = 0;
        world.add_player(player);
    }
    for (id, foe) in [(A, B), (B, A)] {
        world.get_player_mut(id).unwrap().set_map_relationship(foe, Relationship::Enemies);
    }
    world.set_match_extras(MatchExtras { air_drops: true, reveal_last_bases: false });
    world
}

fn landed(prize: Prize) -> Drop {
    Drop::at(Vec3::new(500., 0., 500.), prize, 0)
}

fn soldier(world: &mut GameLogic, player: u32, x: f32) -> ObjectId {
    world.create_object_for_player("Rifle", player, Vec3::new(x, 0., 500.)).unwrap()
}

/// Whole looks at the ground, as many as one would need to win it.
const LOOKS: u32 = HOLD / LOOK;

#[test]
fn alone_in_the_circle_wins_it_after_a_while() {
    let mut w = world();
    let mut drop = landed(Prize::Money(3_000));
    soldier(&mut w, A, 520.);
    for _ in 0..LOOKS { w.hold_ground(&mut drop); }
    assert_eq!(drop.holder, Some(A));
    assert!(drop.held < HOLD, "the first look only says who is there");
    w.hold_ground(&mut drop);
    assert_eq!(drop.held, HOLD);
}

#[test]
fn an_enemy_in_the_circle_stops_the_clock_and_leaving_turns_it_back() {
    let mut w = world();
    let mut drop = landed(Prize::Money(3_000));
    let mine = soldier(&mut w, A, 520.);
    for _ in 0..6 { w.hold_ground(&mut drop); }
    let held = drop.held;
    let theirs = soldier(&mut w, B, 540.);
    for _ in 0..50 { w.hold_ground(&mut drop); }
    assert!(drop.contested);
    assert_eq!((drop.holder, drop.held), (Some(A), held));
    w.host_object_mut(mine).unwrap().status.destroyed = true;
    for _ in 0..LOOKS { w.hold_ground(&mut drop); }
    assert_eq!(drop.holder, Some(B), "first the old claim goes, then the new one counts");
    w.host_object_mut(theirs).unwrap().status.destroyed = true;
    for _ in 0..LOOKS { w.hold_ground(&mut drop); }
    assert_eq!((drop.holder, drop.held), (None, 0));
}

#[test]
fn the_winner_gets_what_was_in_it() {
    let mut w = world();
    let mut effects = ScriptPresentationEffects::default();
    w.hand_over(A, &landed(Prize::Money(3_500)), &mut effects).unwrap();
    assert_eq!(w.get_player(A).unwrap().resources.supplies, 3_500);
    assert_eq!(w.get_player(B).unwrap().resources.supplies, 0);
    w.hand_over(B, &landed(Prize::Squad { template: "Rifle".into(), count: 4 }), &mut effects).unwrap();
    let squad: Vec<_> = w.host_objects().registered_values().filter(|o| o.owner_player_id == Some(B)).map(|o| o.get_position()).collect();
    assert_eq!(squad.len(), 4);
    for (i, a) in squad.iter().enumerate() {
        assert!(a.xz().distance(Vec2::new(500., 500.)) < 80.);
        assert!(squad[i + 1..].iter().all(|b| a.xz().distance(b.xz()) > 4.), "nobody inside another");
    }
}

/// A tank hangs under the parachute as a tank, and is his where it stands.
#[test]
fn a_vehicle_is_seen_for_what_it_is_and_taken_where_it_stands() {
    let mut w = world();
    let mut effects = ScriptPresentationEffects::default();
    let mut drop = landed(Prize::Vehicle { template: "Tank".into() });
    let id = w.release_crate(&drop, &mut effects).unwrap();
    let seen = w.host_object(id).unwrap();
    assert!(seen.status.disguised);
    assert_eq!(seen.sensors.disguise.shown_template.as_deref(), Some("Tank"));
    drop.stage = Stage::Landed { plane: None, crate_id: id, since: 0 };
    w.hand_over(A, &drop, &mut effects).unwrap();
    let tank = w.host_objects().registered_values().find(|o| o.owner_player_id == Some(A)).unwrap();
    assert!(tank.get_position().xz().distance(drop.site.xz()) < 0.1);

    let cash = w.release_crate(&landed(Prize::Money(3_000)), &mut effects).unwrap();
    assert!(!w.host_object(cash).unwrap().status.disguised, "money comes in a plain crate");
    assert!(w.host_object(cash).unwrap().display.appearance.drawable_instance_scale > 2.);
}

#[test]
fn the_plane_is_over_the_site_when_it_lets_go() {
    let mut drop = landed(Prize::Money(1));
    drop.lands = 2_000;
    let over = drop.flight(drop.released()).0;
    assert!(over.xz().distance(drop.site.xz()) < PLANE_STEP);
    let start = drop.flight(drop.enters()).0;
    assert!(start.xz().distance(drop.from.xz()) < 2. * PLANE_STEP);
    let fall = drop.lands - drop.released();
    assert!((fall as f32 * FALL_STEP - 100.).abs() < 1., "it needs exactly its height to come down");
    assert!(!drop.flight(drop.released()).1 && drop.flight(drop.lands + 1_000).1);
}

#[test]
fn off_means_off_and_one_player_has_nobody_to_fight() {
    let mut w = world();
    let mut effects = ScriptPresentationEffects::default();
    w.set_match_extras(MatchExtras::default());
    w.update_air_drops(&mut effects).unwrap();
    assert_eq!(w.logistics.field_operations.air_drops, AirDrops::default());
    w.set_match_extras(MatchExtras { air_drops: true, reveal_last_bases: false });
    w.create_object_for_player("Hall", A, Vec3::new(100., 0., 100.)).unwrap();
    assert_eq!(w.drop_site(), None);
}

#[test]
fn staged_and_saved_squads_share_the_same_limit() {
    let limit = gamelogic::commands::MAX_SELECTION_SIZE;
    let mut w = world();
    w.stage_air_drop(Vec3::ZERO, &format!("Rifle*{limit}"));
    let accepted = w.logistics.field_operations.air_drops.clone();
    assert_eq!(
        accepted.live.as_ref().unwrap().prize,
        Prize::Squad { template: "Rifle".into(), count: limit as u32 },
    );
    assert!(accepted.valid_at(w.get_frame()));
    for wish in ["Rifle*0", "Rifle*oops", "*1", "Rifle*4294967296", &format!("Rifle*{}", limit + 1)] {
        w.stage_air_drop(Vec3::X, wish);
        assert_eq!(w.logistics.field_operations.air_drops, accepted, "{wish}");
    }
    for &(name, count) in SQUADS {
        assert!(Prize::Squad { template: name.into(), count }.valid());
    }
}

#[test]
fn a_drop_reuses_its_saved_smoke_and_retires_it_even_before_the_first_tick() {
    use crate::game_logic::combat_particles::CombatParticleRegistryMainExt as _;
    use crate::save_load::SaveFileManager;

    let dir = tempfile::tempdir().unwrap();
    let mut saves = SaveFileManager::with_save_directory(dir.path());
    saves.init().unwrap();
    let mut w = world();
    let mut effects = ScriptPresentationEffects::default();
    let site = Vec3::new(500., 0., 500.);
    w.logistics.field_operations.air_drops.live = Some(Drop::at(site, Prize::Money(1), NOTICE));
    w.timing.frame = 1;
    w.update_air_drops(&mut effects).unwrap();
    let marker = w.logistics.field_operations.air_drops.live.as_ref().unwrap().smoke.unwrap();
    let markers = |world: &GameLogic| {
        world.weapons.combat_particles.active_systems()
            .filter(|entry| entry.template_name == DROP_SMOKE)
            .map(|entry| entry.id).collect::<Vec<_>>()
    };
    // Simulate a duplicate already present in an older archive.
    w.weapons.combat_particles.spawn_named(
        CombatParticleKind::BodySmoke, DROP_SMOKE, site, w.timing.frame, None, None, &mut effects,
    );
    assert_eq!(markers(&w).len(), 2);
    for _ in 0..2 {
        saves.quick_save(&w).unwrap();
        let save = saves.load_game_snapshot("quicksave").unwrap();
        let mut resumed = world();
        saves.restore_game_snapshot(&save.snapshot, &mut resumed).unwrap();
        resumed.timing.frame += 1;
        resumed.update_air_drops(&mut effects).unwrap();
        assert_eq!(markers(&resumed), vec![marker]);
        w = resumed;
    }
    // A retired native system should be replaced exactly once.
    w.weapons.combat_particles.deactivate(marker, &mut effects);
    w.update_air_drops(&mut effects).unwrap();
    assert_eq!(markers(&w).len(), 1);
    assert_ne!(markers(&w), vec![marker]);
    saves.quick_save(&w).unwrap();
    let save = saves.load_game_snapshot("quicksave").unwrap();
    saves.restore_game_snapshot(&save.snapshot, &mut w).unwrap();
    let mut drop = w.logistics.field_operations.air_drops.live.take().unwrap();
    w.clear_drop(&mut drop, &mut effects).unwrap();
    assert!(markers(&w).is_empty());
}

#[test]
fn a_contested_partial_capture_expires_and_an_uncontested_one_can_finish() {
    for contested in [true, false] {
        let mut w = world();
        let mut effects = ScriptPresentationEffects::default();
        let mut drop = landed(Prize::Money(3_000));
        let crate_id = w.release_crate(&drop, &mut effects).unwrap();
        drop.stage = Stage::Landed { plane: None, crate_id, since: 0 };
        drop.holder = Some(A);
        drop.held = HOLD - 2 * LOOK;
        w.logistics.field_operations.air_drops.live = Some(drop);
        soldier(&mut w, A, 520.);
        if contested { soldier(&mut w, B, 540.); }
        w.timing.frame = SPOILS;
        w.update_air_drops(&mut effects).unwrap();
        if !contested {
            assert!(w.logistics.field_operations.air_drops.live.is_some());
            w.timing.frame += LOOK;
            w.update_air_drops(&mut effects).unwrap();
        }
        assert!(w.logistics.field_operations.air_drops.live.is_none());
        assert_eq!(w.logistics.field_operations.air_drops.last.as_ref().unwrap().by, (!contested).then_some(A));
        assert!((PAUSE.0 as u32 * SECOND..=PAUSE.1 as u32 * SECOND).contains(&(w.logistics.field_operations.air_drops.next - w.timing.frame)));
        assert!(!w.weapons.combat_particles.active_systems().any(|entry| entry.template_name == DROP_SMOKE));
    }
}

#[test]
fn invalid_drops_are_rejected_before_a_live_world_is_replaced() {
    use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot};

    let builder = SnapshotBuilder::new();
    let mut source = GameLogic::new();
    let mut receiver = GameLogic::new();
    receiver.timing.frame = 900;
    receiver.logistics.field_operations.air_drops.live = Some(landed(Prize::Money(3_500)));
    let original = receiver.logistics.field_operations.air_drops.clone();
    let oversized = Prize::Squad { template: "Rifle".into(), count: u32::MAX };
    let mut broken_flight = landed(Prize::Money(1));
    broken_flight.from.x = f32::INFINITY;
    let mut impossible_claim = landed(Prize::Money(1));
    impossible_claim.held = u32::MAX;
    impossible_claim.stage = Stage::Landed { plane: None, crate_id: ObjectId(1), since: 0 };
    for invalid in [
        AirDrops { live: Some(landed(oversized.clone())), ..Default::default() },
        AirDrops { live: Some(broken_flight), ..Default::default() },
        AirDrops { live: Some(impossible_claim), ..Default::default() },
        AirDrops { last: Some(Taken { at: Vec3::ZERO, by: None, prize: oversized, frame: 0 }), ..Default::default() },
    ] {
        source.logistics.field_operations.air_drops = invalid;
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let error = WorldSnapshot::from_bytes(&bytes).unwrap_err();
        assert!(error.to_string().contains("invalid air drop"), "{error}");
        let error = builder.restore_from_snapshot(&snapshot, &mut receiver).unwrap_err();
        assert!(error.to_string().contains("invalid air drop"), "{error}");
        assert_eq!(receiver.get_frame(), 900);
        assert_eq!(receiver.logistics.field_operations.air_drops, original);
    }
}

#[test]
fn a_drop_uses_reachable_reinforcements_even_when_the_first_soldier_is_stranded() {
    use crate::game_logic::pathfinding::GridPos;
    use generals_sim::pathfinding::PathfindCellType;

    let mut w = world();
    w.override_world_size(2400., 1800.);
    for (owner, x) in [(A, -850.), (B, 850.)] {
        w.create_object_for_player("Hall", owner, Vec3::new(x, 0., -500.)).unwrap();
        soldier(&mut w, owner, x);
    }
    let grid = &mut w.pathfinding_system.grid;
    let river = grid.world_to_grid(Vec3::new(-400., 0., 0.)).x;
    for y in 0..grid.height() {
        grid.set_cell_type(GridPos::new(river, y), PathfindCellType::Water);
    }
    grid.rebuild_path_zones();
    assert_eq!(w.drop_site(), None, "nobody can cross the river");
    soldier(&mut w, A, 820.);
    let site = w.drop_site().expect("both players can now reach the eastern bank");
    assert!(site.x > -400.);
}

#[test]
fn walking_to_the_drop_accounts_for_detours_without_spending_movement_requests() {
    let mut w = world();
    w.override_world_size(400., 400.);
    let from = Vec3::new(-115., 0., 5.);
    let site = Vec3::new(125., 0., 5.);
    let mut routes = DropRoutes::new();
    assert_eq!(routes.distance(&w, from, site), Some(240.));
    for y in 0..32 {
        w.set_pathfinding_static_block(20, y, true);
    }
    let walk = routes.distance(&w, from, site).expect("pass at the north end");
    assert!(walk > 300., "the walk must go around the wall, got {walk}");
    let mut small = DropRoutes { cells_left: 2 };
    assert_eq!(small.distance(&w, from, site), None);
    assert_eq!(small.cells_left, 0);
    assert_eq!(small.distance(&w, from, from), Some(0.));
    assert_eq!(w.pathfinding_system.pending_path_count(), 0);
    assert_eq!(w.pathfinding_system.cumulative_cells_allocated(), 0);
}

#[test]
fn drop_walk_requires_a_live_bridge_across_water() {
    use crate::game_logic::pathfinding::{GridPos, PathfindingGround, PathfindingSystem};
    use generals_sim::pathfinding::PathfindCellType;

    let mut w = world();
    w.pathfinding_system = PathfindingSystem::new(400., 400.);
    for y in 0..40 {
        for x in 15..25 {
            w.pathfinding_system.grid.set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
        }
    }
    let from = Vec3::new(80., 0., 200.);
    let site = Vec3::new(320., 0., 200.);
    for destroyed in [false, true] {
        let grid = &mut w.pathfinding_system.grid;
        grid.stamp_bridge_deck(
            Vec3::new(100., 20., 150.), Vec3::new(100., 20., 250.),
            Vec3::new(300., 20., 150.), Vec3::new(300., 20., 250.),
            destroyed, &PathfindingGround::Flat(0.),
        );
        grid.rebuild_path_zones();
        let walk = DropRoutes::new().distance(&w, from, site);
        assert_eq!(walk.is_some(), !destroyed, "bridge destroyed = {destroyed}");
    }
}

#[test]
fn missing_air_drop_content_never_stages_a_prize_or_creates_a_template() {
    for missing in [SUPPLY_DROP_CARGO_TRANSPORT, SUPPLY_DROP_PAYLOAD_TEMPLATE] {
        let mut world = GameLogic::new();
        let other = if missing == SUPPLY_DROP_CARGO_TRANSPORT {
            SUPPLY_DROP_PAYLOAD_TEMPLATE
        } else {
            SUPPLY_DROP_CARGO_TRANSPORT
        };
        admit_fixture_content(&mut world, &[FixtureObject::new(other)], &[]);
        world.stage_air_drop(Vec3::ZERO, "1000");
        assert!(world.logistics.field_operations.air_drops.live.is_none());
        assert!(!world.definitions.templates.contains_key(missing));
    }
}
