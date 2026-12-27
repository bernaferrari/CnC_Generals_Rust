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
        FixtureObject::new("SupplyDropZoneCrate").kind_of("PARACHUTABLE CRATE"),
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
    assert_eq!(seen.disguise.shown_template.as_deref(), Some("Tank"));
    drop.stage = Stage::Landed { plane: None, crate_id: id, since: 0 };
    w.hand_over(A, &drop, &mut effects).unwrap();
    let tank = w.host_objects().registered_values().find(|o| o.owner_player_id == Some(A)).unwrap();
    assert!(tank.get_position().xz().distance(drop.site.xz()) < 0.1);

    let cash = w.release_crate(&landed(Prize::Money(3_000)), &mut effects).unwrap();
    assert!(!w.host_object(cash).unwrap().status.disguised, "money comes in a plain crate");
    assert!(w.host_object(cash).unwrap().drawable_instance_scale > 2.);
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
    assert_eq!(w.air_drops, AirDrops::default());
    w.set_match_extras(MatchExtras { air_drops: true, reveal_last_bases: false });
    w.create_object_for_player("Hall", A, Vec3::new(100., 0., 100.)).unwrap();
    assert_eq!(w.drop_site(), None);
}
