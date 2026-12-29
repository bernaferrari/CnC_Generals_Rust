//! Who is laid open, when, and who gets his fog back.
use super::*;
use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};
use crate::game_logic::{Player, Team};
use game_engine::common::system::skirmish_game_info::MatchExtras;

const VIEWER: u32 = 1;
const BEATEN: u32 = 2;

fn world(sheds: usize, men: usize) -> GameLogic {
    let mut world = GameLogic::new();
    admit_fixture_content(&mut world, &[
        FixtureObject::new("Shed").kind_of("STRUCTURE MP_COUNT_FOR_VICTORY").health(500.),
        FixtureObject::new("Rifle").kind_of("INFANTRY SELECTABLE").health(100.).walker().armed("Gun"),
    ], &[FixtureWeapon::new("Gun").damage(10.).range(100.)]);
    for (id, team) in [(VIEWER, Team::USA), (BEATEN, Team::GLA)] {
        world.add_player(Player::new(id, team, "Player", id == VIEWER));
    }
    for i in 0..8 { world.create_object_for_player("Shed", VIEWER, Vec3::new(60. * i as f32, 0., 0.)).unwrap(); }
    for i in 0..sheds { world.create_object_for_player("Shed", BEATEN, Vec3::new(60. * i as f32, 0., 900.)).unwrap(); }
    for i in 0..men { world.create_object_for_player("Rifle", BEATEN, Vec3::new(20. * i as f32, 0., 800.)).unwrap(); }
    world.set_match_extras(MatchExtras { reveal_last_bases: true, air_drops: false });
    world.timing.frame = GRACE;
    world
}

fn open(world: &mut GameLogic) -> Vec<u32> {
    world.update_last_bases();
    world.logistics.field_operations.last_bases.cornered().map(|(id, _)| id).collect()
}

#[test]
fn four_sheds_and_no_army_are_laid_open() {
    let mut w = world(4, 2);
    assert_eq!(open(&mut w), [BEATEN]);
    let range = |w: &GameLogic, owner| {
        w.host_objects().registered_values().filter(|o| o.owner_player_id == Some(owner))
            .map(|o| w.logistics.field_operations.last_bases.reveals(o)).fold(0f32, f32::max)
    };
    assert!(range(&w, BEATEN) > 50.);
    assert_eq!(range(&w, VIEWER), 0.);
    let rifle = w.host_objects().registered_values().find(|o| o.identity.template_name == "Rifle").unwrap();
    assert_eq!(w.logistics.field_operations.last_bases.reveals(rifle), 0., "his men still have their fog");
}

#[test]
fn a_small_base_with_an_army_or_an_early_one_keeps_its_fog() {
    assert!(open(&mut world(4, 6)).is_empty(), "he can still win");
    assert!(open(&mut world(5, 0)).is_empty());
    let mut early = world(1, 0);
    early.timing.frame = GRACE - REVIEW;
    assert!(open(&mut early).is_empty(), "everybody starts small");
}

#[test]
fn switched_off_it_never_shows_anything() {
    let mut w = world(1, 0);
    assert_eq!(open(&mut w), [BEATEN]);
    w.set_match_extras(MatchExtras::default());
    assert!(open(&mut w).is_empty());
}

#[test]
fn one_more_shed_is_not_enough_but_a_real_base_is() {
    let mut w = world(4, 0);
    assert_eq!(open(&mut w), [BEATEN]);
    for i in 0..2 { w.create_object_for_player("Shed", BEATEN, Vec3::new(500. + 60. * i as f32, 0., 900.)).unwrap(); }
    assert_eq!(open(&mut w), [BEATEN], "no flicker around the limit");
    w.create_object_for_player("Shed", BEATEN, Vec3::new(700., 0., 900.)).unwrap();
    assert!(open(&mut w).is_empty());
}

#[test]
fn without_any_building_the_stragglers_show() {
    let mut w = world(0, 3);
    assert_eq!(open(&mut w), [BEATEN]);
    let rifle = w.host_objects().registered_values().find(|o| o.identity.template_name == "Rifle").unwrap();
    assert!(w.logistics.field_operations.last_bases.reveals(rifle) > 0.);
}
