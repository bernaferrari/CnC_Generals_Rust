//! What a computer player does with its money, its army and its builders.
use super::*;
use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content_with_actions};

const AI: u32 = 1;
const ENEMY: u32 = 2;

fn world(savings: u32) -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    admit_fixture_content_with_actions(
        &mut world,
        &[
            FixtureObject::new("ChestRifle")
                .kind_of("INFANTRY SELECTABLE")
                .health(100.0)
                .build_cost(300)
                .build_time(5.0)
                .walker()
                .armed("ChestGun"),
            FixtureObject::new("ChestDozer")
                .kind_of("VEHICLE DOZER SELECTABLE")
                .health(100.0)
                .build_cost(100)
                .walker()
                .dozer(),
            FixtureObject::new("ChestBarracks")
                .kind_of("STRUCTURE")
                .health(1000.0)
                .field("CommandSet = ChestCommands")
                .module("Behavior = ProductionUpdate Factory\nEnd")
                .module("Behavior = DefaultProductionExitUpdate Exit\nEnd"),
            FixtureObject::new("ChestPad").kind_of("STRUCTURE").health(500.0).build_cost(100),
        ],
        &[FixtureWeapon::new("ChestGun").damage(10.0).range(100.0)],
        "CommandButton ChestTrainRifle\n Command = UNIT_BUILD\n Object = ChestRifle\nEnd\n\
         CommandButton ChestTrainDozer\n Command = UNIT_BUILD\n Object = ChestDozer\nEnd\n\
         CommandSet ChestCommands\n 1 = ChestTrainDozer\n 2 = ChestTrainRifle\nEnd\n",
    );
    for (id, team) in [(AI, Team::USA), (ENEMY, Team::GLA)] {
        let mut player = Player::new(id, team, "Player", false);
        player.resources.supplies = savings;
        world.add_player(player);
    }
    let barracks = world
        .create_object_for_player("ChestBarracks", AI, Vec3::new(30.0, 0.0, 30.0))
        .unwrap();
    world
        .create_object_for_player("ChestPad", ENEMY, Vec3::new(400.0, 0.0, 400.0))
        .unwrap();
    (world, barracks)
}

fn opponent(world: &GameLogic) -> AIPlayer {
    let mut ai =
        AIPlayer::new_with_team_factory(AI, Team::USA, AIDifficulty::Hard, world.team_factory.clone());
    ai.building_queue.clear();
    ai.enemy_player_id = Some(ENEMY);
    ai
}

/// The one frame in each review period that belongs to this player.
fn on_review_frame(world: &mut GameLogic) {
    world.frame = 60 + AI * 7;
}

fn queue(world: &GameLogic, factory: ObjectId) -> Vec<String> {
    let building = world.host_object(factory).unwrap().building_data.as_ref().unwrap();
    building.production_queue.iter().map(|item| item.template_name.clone()).collect()
}

#[test]
fn spare_money_buys_fighters_but_the_reserve_stays() {
    let (mut rich, barracks) = world(5_000);
    on_review_frame(&mut rich);
    opponent(&rich).spend_surplus(&mut rich, 0.0);
    assert_eq!(queue(&rich, barracks), ["ChestRifle"], "a fighter, never a builder");
    assert_eq!(rich.get_player(AI).unwrap().resources.supplies, 4_700);

    let (mut thrifty, barracks) = world(4_200);
    on_review_frame(&mut thrifty);
    opponent(&thrifty).spend_surplus(&mut thrifty, 0.0);
    assert!(queue(&thrifty, barracks).is_empty());
    assert_eq!(thrifty.get_player(AI).unwrap().resources.supplies, 4_200);
}

#[test]
fn a_full_wave_marches_and_leaves_a_home_guard() {
    let (mut world, _) = world(0);
    let mut men: Vec<_> = (0..16)
        .map(|n| {
            world
                .create_object_for_player("ChestRifle", AI, Vec3::new(60.0 + 12.0 * n as f32, 0.0, 80.0))
                .unwrap()
        })
        .collect();
    men.sort_unstable();
    on_review_frame(&mut world);
    let mut ai = opponent(&world);
    let last = men.pop().unwrap();
    world.host_object_mut(last).unwrap().contained_by = Some(men[0]);
    ai.spend_surplus(&mut world, 9.0);
    let marching = |world: &GameLogic| {
        world
            .host_objects()
            .registered()
            .filter(|(_, unit)| unit.ai_state() == AIState::AttackMoving)
            .count()
    };
    assert_eq!(marching(&world), 0, "fifteen are not a wave and a guard");

    world.host_object_mut(last).unwrap().contained_by = None;
    ai.spend_surplus(&mut world, 9.0);
    assert_eq!(marching(&world), 12);
    assert_eq!(world.host_object(last).unwrap().ai_state(), AIState::Idle);
    assert!(!ai.attack_in_progress, "scripted teams keep their own raid clock");
}

#[test]
fn an_aggressive_mood_never_turns_a_builder_into_a_raider() {
    let (mut world, _) = world(0);
    let dozer = world
        .create_object_for_player("ChestDozer", AI, Vec3::new(60.0, 0.0, 60.0))
        .unwrap();
    let rifle = world
        .create_object_for_player("ChestRifle", AI, Vec3::new(90.0, 0.0, 60.0))
        .unwrap();
    for id in [dozer, rifle] {
        world.host_object_mut(id).unwrap().ai_attitude = 2;
    }
    assert_eq!(world.mood_adjusted_move_state(dozer, AIState::Moving), AIState::Moving);
    assert_eq!(world.mood_adjusted_move_state(rifle, AIState::Moving), AIState::AttackMoving);
}

#[test]
fn a_site_with_no_room_steps_aside_and_is_tried_again() {
    let (mut world, _) = world(10_000);
    let dozer = world
        .create_object_for_player("ChestDozer", AI, Vec3::new(60.0, 0.0, 60.0))
        .unwrap();
    let mut ai = opponent(&world);
    // Far off the map: the pad and every spot the search tries are illegal.
    ai.add_building("ChestPad", Vec3::new(90_000.0, 0.0, 90_000.0), 1);
    ai.add_building("ChestPad", Vec3::new(150.0, 0.0, 150.0), 1);
    assert_eq!(ai.select_priority_or_power_build(&world, 10.0, false), Some(0));
    assert!(ai.prepare_scaffold_at(&world, 0, dozer, 10.0).is_none());
    assert_eq!(ai.select_priority_or_power_build(&world, 10.1, false), Some(1));
    assert_eq!(ai.select_priority_or_power_build(&world, 15.1, false), Some(0));
}
