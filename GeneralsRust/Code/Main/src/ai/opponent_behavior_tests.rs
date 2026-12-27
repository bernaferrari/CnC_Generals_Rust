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
            FixtureObject::new("ChestCenter").kind_of("STRUCTURE FS_SUPPLY_CENTER").health(500.0).build_cost(2_000),
            FixtureObject::new("ChestPile").kind_of("STRUCTURE SUPPLY_SOURCE").health(500.0)
                .module("Behavior = SupplyWarehouseDockUpdate Dock\n StartingBoxes = 50\nEnd"),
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
    for (id, foe) in [(AI, ENEMY), (ENEMY, AI)] {
        world.get_player_mut(id).unwrap().set_map_relationship(foe, game_engine::common::game_common::Relationship::Enemies);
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
    ai.general.strategy = strategy::Strategy::settled();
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
    opponent(&rich).spend_surplus(&mut rich);
    assert_eq!(queue(&rich, barracks), ["ChestRifle"], "a fighter, never a builder");
    assert_eq!(rich.get_player(AI).unwrap().resources.supplies, 4_700);

    let (mut thrifty, barracks) = world(1_400);
    on_review_frame(&mut thrifty);
    opponent(&thrifty).spend_surplus(&mut thrifty);
    assert!(queue(&thrifty, barracks).is_empty());
    assert_eq!(thrifty.get_player(AI).unwrap().resources.supplies, 1_400);
}

fn riflemen(world: &mut GameLogic, owner: u32, count: usize, at: Vec3) -> Vec<ObjectId> {
    (0..count)
        .map(|n| world.create_object_for_player("ChestRifle", owner, at + Vec3::new(12.0 * n as f32, 0.0, 0.0)).unwrap())
        .collect()
}

fn doing(world: &GameLogic, state: AIState) -> usize {
    world.host_objects().registered().filter(|(_, unit)| unit.ai_state() == state).count()
}

/// The general's turn, `reviews` later.
fn on_his_turn(world: &mut GameLogic, reviews: u32) {
    world.frame = 60 + 30 * reviews + AI * 7;
}

#[test]
fn a_full_wave_marches_and_leaves_a_home_guard() {
    let (mut world, _) = world(0);
    let mut men = riflemen(&mut world, AI, 12, Vec3::new(60.0, 0.0, 80.0));
    let last = men.pop().unwrap();
    world.host_object_mut(last).unwrap().contained_by = Some(men[0]);
    let mut ai = opponent(&world);
    on_his_turn(&mut world, 0);
    ai.lead_free_army(&mut world);
    assert!(ai.general.force().is_empty(), "eleven are not a wave and a guard");

    let (mut world, _) = self::world(0);
    let men = riflemen(&mut world, AI, 12, Vec3::new(60.0, 0.0, 80.0));
    let mut ai = opponent(&world);
    // Close to the assembly area already, so nobody is still being posted.
    ai.base_center = Vec3::new(60.0, 0.0, 80.0);
    for review in 0..2 {
        on_his_turn(&mut world, review);
        for id in &men { world.set_ai_state_decision_aware_for_test(*id, AIState::Idle); }
        ai.lead_free_army(&mut world);
        if !ai.general.force().is_empty() { break; }
    }
    assert_eq!(ai.general.force().len(), 8);
    assert!(!ai.general.force().contains(men.last().unwrap()));
    assert!(!ai.attack_in_progress, "scripted teams keep their own raid clock");
}

#[test]
fn a_losing_fight_is_broken_off() {
    let (mut world, _) = world(0);
    let men = riflemen(&mut world, AI, 12, Vec3::new(60.0, 0.0, 80.0));
    let mut ai = opponent(&world);
    on_his_turn(&mut world, 0);
    ai.lead_free_army(&mut world);
    assert_eq!(ai.general.force().len(), 8);
    riflemen(&mut world, ENEMY, 30, Vec3::new(60.0, 0.0, 160.0));
    world.set_ai_state_decision_aware_for_test(men[0], AIState::Attacking);
    on_his_turn(&mut world, 1);
    ai.lead_free_army(&mut world);
    assert!(ai.general.falls_back(), "eight against thirty is no fight to stay in");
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

#[test]
fn an_unpaid_supply_center_comes_before_more_soldiers() {
    let spends = |savings: u32| {
        let (mut world, barracks) = world(savings);
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.create_object_for_player("ChestCenter", AI, Vec3::new(90.0, 0.0, 90.0)).unwrap();
        let mut ai = opponent(&world);
        // Nothing left to gather at home, and the next center is planned.
        ai.add_building("ChestCenter", Vec3::new(200.0, 0.0, 200.0), 1);
        on_review_frame(&mut world);
        ai.spend_surplus(&mut world);
        (ai.general.saves, queue(&world, barracks).len())
    };
    assert_eq!(spends(2_100), (true, 0), "not enough for the center yet");
    assert_eq!(spends(9_000), (false, 1), "enough for both");
}

#[test]
fn a_heap_of_small_piles_is_judged_as_one() {
    let (mut world, _) = world(5_000);
    world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let mut pile = |x, z| world.create_object_for_player("ChestPile", ENEMY, Vec3::new(x, 0.0, z)).unwrap();
    let [one, next, elsewhere] = [pile(600.0, 600.0), pile(650.0, 620.0), pile(1_200.0, 600.0)];
    let mut ai = opponent(&world);
    ai.leave_piles_alone(&world, Vec3::new(625.0, 0.0, 600.0), 900);
    ai.leave_piles_alone(&world, Vec3::new(625.0, 0.0, 600.0), 300);
    let alone = &ai.general.left_alone;
    assert_eq!((alone.get(&one), alone.get(&next), alone.get(&elsewhere)), (Some(&900), Some(&900), None));
}

#[test]
fn he_buys_what_answers_the_army_he_has_seen() {
    let (world, _) = world(0);
    let rifle = &world.templates["ChestRifle"];
    let mut calm = strategy::Strategy::settled();
    assert_eq!(calm.wants(&world, rifle), 1.0, "nothing seen yet");
    // A gun that cannot reach the sky is little use against planes.
    calm.seen = [0.0, 0.0, 8_000.0];
    let against_planes = calm.wants(&world, rifle);
    calm.seen = [8_000.0, 0.0, 0.0];
    assert!(calm.wants(&world, rifle) > 4.0 * against_planes);
}

/// Six men at home, and a crate that is about to land not far away.
fn crate_nearby(difficulty: AIDifficulty) -> (GameLogic, AIPlayer) {
    use crate::game_logic::air_drops::{Drop, Prize};
    let (mut world, _) = world(0);
    for i in 0..6 {
        world.create_object_for_player("ChestRifle", AI, Vec3::new(60.0 + 15.0 * i as f32, 0.0, 60.0)).unwrap();
    }
    world.frame = 9_000;
    world.air_drops.live = Some(Drop::at(Vec3::new(200.0, 0.0, 200.0), Prize::Money(3_000), 9_030));
    let mut ai = opponent(&world);
    ai.difficulty = difficulty;
    (world, ai)
}

fn sent(world: &mut GameLogic, ai: &mut AIPlayer) -> usize {
    world.frame += 30 - world.frame % 30 + AI * 7;
    ai.lead_free_army(world);
    world.host_objects().registered_values().filter(|o| ai.general.party.has(o.id)).count()
}

#[test]
fn some_of_the_men_at_home_go_for_a_crate_and_are_free_again_after_it() {
    let (mut world, mut ai) = crate_nearby(AIDifficulty::Hard);
    let party = sent(&mut world, &mut ai);
    assert!((2..6).contains(&party), "not all of them leave: {party}");
    world.air_drops.live = None;
    assert_eq!(sent(&mut world, &mut ai), 0);
}

#[test]
fn the_drop_party_gets_one_order_and_keeps_its_assignment() {
    let (mut world, mut ai) = crate_nearby(AIDifficulty::Hard);
    // The home guard is already near its rally point. Only the party needs an order.
    ai.base_center = Vec3::new(60., 0., 60.);
    ai.base_radius = 120.;
    assert_eq!(sent(&mut world, &mut ai), 4);
    assert_eq!(ai.activity_count, 1, "an idle muster must not trigger a second attack-move");
    let party: Vec<_> = world.host_objects().registered_values()
        .filter(|o| ai.general.party.has(o.id)).map(|o| o.id).collect();
    for &id in &party {
        let o = world.host_object(id).unwrap();
        assert_eq!(o.ai_state(), AIState::AttackMoving);
        assert!(o.waiting_for_path || !o.movement.path.is_empty());
        assert!(!ai.general.scouts(id));
    }
    world.host_object_mut(party[0]).unwrap().status.destroyed = true;
    assert_eq!(sent(&mut world, &mut ai), 3);
    assert!(!ai.general.party.has(party[0]));
    assert!(party[1..].iter().all(|&id| ai.general.party.has(id) && !ai.general.scouts(id)));
}

#[test]
fn the_drop_party_needs_ground_units_that_can_take_orders() {
    let (mut world, mut ai) = crate_nearby(AIDifficulty::Hard);
    let mut fighters: Vec<_> = world.host_objects().registered_values()
        .filter(|o| o.is_kind_of(KindOf::Infantry)).map(|o| o.id).collect();
    fighters.sort_unstable();
    // The nearest three look like the fastest choice, but cannot walk there.
    world.host_object_mut(fighters[5]).unwrap().status.disabled_emp = true;
    world.host_object_mut(fighters[4]).unwrap().status.parachuting = true;
    world.host_object_mut(fighters[3]).unwrap().forbid_player_commands = true;
    assert_eq!(sent(&mut world, &mut ai), 2);
    assert!(ai.general.party.has(fighters[2]) && ai.general.party.has(fighters[1]));
    assert!(fighters[3..].iter().all(|&id| !ai.general.party.has(id) && !ai.general.scouts(id)));
}

#[test]
fn a_large_army_sends_the_ten_earliest_arrivals_including_late_recruits() {
    let (mut world, mut ai) = crate_nearby(AIDifficulty::Hard);
    let close = riflemen(&mut world, AI, 10, Vec3::new(146., 0., 210.));
    assert_eq!(sent(&mut world, &mut ai), 10);
    assert!(close.iter().all(|&id| ai.general.party.has(id)));
}

#[test]
fn an_easy_opponent_leaves_the_crate_to_the_player() {
    let (mut world, mut ai) = crate_nearby(AIDifficulty::Easy);
    assert_eq!(sent(&mut world, &mut ai), 0);
}
