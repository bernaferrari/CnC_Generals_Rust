//! What a computer player does with its money, its army and its builders.
use crate::game_logic::TeamFactoryFixture as _;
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
    world.timing.frame = 60 + AI * 7;
}

fn queue(world: &GameLogic, factory: ObjectId) -> Vec<String> {
    let building = world.host_object(factory).unwrap().work.building_data.as_ref().unwrap();
    building.production_queue.iter().map(|item| item.template_name.clone()).collect()
}

#[test]
fn a_same_faction_enemy_is_scouted_without_reading_its_hidden_base() {
    use game_engine::common::game_common::Relationship;
    use game_engine::map_data::{MapData, MapWaypoint};

    let mut world = GameLogic::new();
    for (id, other) in [(AI, ENEMY), (ENEMY, AI)] {
        let mut player = Player::new(id, Team::USA, &format!("Side{id}"), false);
        player.set_map_relationship(other, Relationship::Enemies);
        world.add_player(player);
    }
    let mut building = ThingTemplate::new("HiddenBase");
    building.set_health(500.).add_kind_of(KindOf::Structure).add_kind_of(KindOf::Attackable);
    building.set_cost(1000, 0);
    world.definitions.templates.insert(building.name.clone(), building);
    let mut unit = ThingTemplate::new("Scout");
    unit.set_health(100.).add_kind_of(KindOf::Infantry);
    world.definitions.templates.insert(unit.name.clone(), unit);
    let scout = world.create_object_for_player("Scout", AI, Vec3::new(40., 0., 40.)).unwrap();
    let base = world.create_object_for_player("HiddenBase", ENEMY, Vec3::new(280., 0., 300.)).unwrap();
    let shroud = std::sync::Arc::clone(world.services.world_services.shroud());
    shroud.lock().unwrap().init_shroud_grid(640., 640.);
    let mut ai = opponent(&world);
    ai.enemy_player_id = None;
    ai.update_enemy_assessment(&mut world, 0.);
    assert_eq!(ai.enemy_player_id, Some(ENEMY));
    let probe = ai.find_enemy_base_center(&world, ENEMY);
    assert!(probe.is_finite() && probe != ai.base_center);
    let actual = Vec3::new(180., 0., 120.);
    world.set_fixture_object_position(base, actual);
    assert_eq!(ai.find_enemy_base_center(&world, ENEMY), probe);

    let mut map = MapData::new();
    map.width = 64;
    map.height = 64;
    map.heightmap = vec![0; 64 * 64];
    map.waypoints.push(MapWaypoint {
        id: 71,
        name: "Player_2_Start".into(),
        location: Vec3::new(350., 90., 0.),
        path_label1: String::new(),
        path_label2: String::new(),
        path_label3: String::new(),
        bi_directional: false,
    });
    world.services.world_services.terrain().write().unwrap().map_state_mut().admit_geometry(map).unwrap();
    world.get_player_mut(ENEMY).unwrap().start_position = 1;
    let start = Vec3::new(350., 0., 90.);
    let cell = Vec3::new(actual.x, actual.z, 0.);
    shroud.lock().unwrap().do_shroud_reveal(&cell, 60., 1 << ENEMY);
    assert_eq!(ai.find_enemy_base_center(&world, ENEMY), start);
    assert_eq!(ai.player_structure_bounds(&world, ENEMY), (0., 0., 0., 0.));
    assert_eq!(ai.compute_superweapon_target(&world, ENEMY, 50., true), None);
    ai.attack_move_units(&mut world, &[scout], 1.);
    let unit = world.host_object(scout).unwrap();
    assert_eq!(unit.motion.navigation.requested_destination, Some(start));
    assert_eq!(unit.targeting.target, None, "an unseen building is not a live target");

    shroud.lock().unwrap().do_shroud_reveal(&cell, 60., 1 << AI);
    world.host_object_mut(base).unwrap().status.stealthed = true;
    assert_eq!(ai.find_enemy_base_center(&world, ENEMY), start);
    world.host_object_mut(base).unwrap().status.detected = true;
    assert_eq!(ai.find_enemy_base_center(&world, ENEMY), actual);
    assert!(ai.compute_superweapon_target(&world, ENEMY, 50., true).is_some());
    shroud.lock().unwrap().undo_shroud_reveal(&cell, 60., 1 << AI);
    assert_eq!(ai.compute_superweapon_target(&world, ENEMY, 50., true), None);
}

#[test]
fn strike_aim_refines_both_ground_axes_independently() {
    let (mut world, _) = world(0);
    // The only structure fixes the coarse sample at (400, 400). The valuable
    // target is off the diagonal through that sample in both directions.
    let point = Vec3::new(420., 0., 385.);
    riflemen(&mut world, ENEMY, 1, point);
    let target = opponent(&world).compute_superweapon_target(&world, ENEMY, 50., true).unwrap();
    assert_eq!((target.x, target.z), (point.x, point.z));
}

#[test]
fn owned_ai_review_buys_from_the_factory_only_in_enhanced_skirmish() {
    use generals_sim::world_rules::MotionRules;

    for rules in [MotionRules::Enhanced, MotionRules::Classic] {
        let (mut world, barracks) = world(5_000);
        world.rules.motion_rules = rules;
        world.get_player_mut(AI).unwrap().map_side.is_skirmish_ai = true;
        let mut ai = opponent(&world);
        // Isolate the general's decision between scripted team and base reviews.
        ai.skirmish_new_map_applied = true;
        ai.next_building_time = 10.;
        ai.next_team_queue_time = 10.;
        world.behavior.ai_manager.ai_players.insert(AI, ai);
        on_review_frame(&mut world);
        world.timing.frame -= 1;
        let now = world.timing.frame as f32 / 30.;
        AIManager::update_owned(&mut world, now);
        assert!(queue(&world, barracks).is_empty());
        assert_eq!(world.get_player(AI).unwrap().resources.supplies, 5_000);

        world.timing.frame += 1;
        let now = world.timing.frame as f32 / 30.;
        AIManager::update_owned(&mut world, now);
        let cash = world.get_player(AI).unwrap().resources.supplies;
        if rules == MotionRules::Enhanced {
            assert_eq!(queue(&world, barracks), ["ChestRifle"]);
            assert_eq!(cash, 4_700);
        } else {
            assert!(queue(&world, barracks).is_empty());
            assert_eq!(cash, 5_000);
        }
    }
}

#[test]
fn spare_money_buys_fighters_but_the_reserve_stays() {
    use generals_sim::world_rules::MotionRules;

    let (mut rich, barracks) = world(5_000);
    rich.rules.motion_rules = MotionRules::Enhanced;
    on_review_frame(&mut rich);
    opponent(&rich).spend_surplus(&mut rich);
    assert_eq!(queue(&rich, barracks), ["ChestRifle"], "a fighter, never a builder");
    assert_eq!(rich.get_player(AI).unwrap().resources.supplies, 4_700);

    // The hard player's reserve is 1,500. Even 1,799 cannot pay for a 300 rifle.
    for rules in [MotionRules::Enhanced, MotionRules::Classic] {
        for savings in [1_400, 1_799] {
            let (mut thrifty, barracks) = world(savings);
            thrifty.rules.motion_rules = rules;
            on_review_frame(&mut thrifty);
            opponent(&thrifty).spend_surplus(&mut thrifty);
            assert!(queue(&thrifty, barracks).is_empty());
            assert_eq!(thrifty.get_player(AI).unwrap().resources.supplies, savings);
        }
    }
}

fn riflemen(world: &mut GameLogic, owner: u32, count: usize, at: Vec3) -> Vec<ObjectId> {
    (0..count)
        .map(|n| world.create_object_for_player("ChestRifle", owner, at + Vec3::new(12.0 * n as f32, 0.0, 0.0)).unwrap())
        .collect()
}

/// The general's turn, `reviews` later.
fn on_his_turn(world: &mut GameLogic, reviews: u32) {
    world.timing.frame = 60 + 30 * reviews + AI * 7;
}

fn strike_wing(world: &mut GameLogic) -> [ObjectId; 3] {
    std::array::from_fn(|i| {
        let at = Vec3::new(60. + 20. * i as f32, 30., 80.);
        world.create_object_for_player("StrikeBomber", AI, at).unwrap()
    })
}

fn strike_world() -> (GameLogic, [ObjectId; 3]) {
    let mut world = GameLogic::new();
    crate::fixture_content::admit_fixture_content(
        &mut world,
        &[
            FixtureObject::new("StrikeBomber")
                .kind_of("VEHICLE AIRCRAFT SELECTABLE")
                .health(200.)
                .build_cost(3_000)
                .walker()
                .armed("GroundBomb"),
            FixtureObject::new("StrikePad").kind_of("STRUCTURE").health(500.),
        ],
        &[FixtureWeapon::new("GroundBomb")
            .damage(100.)
            .range(600.)
            .field("AntiGround = Yes")
            .field("AntiAirborneVehicle = No")],
    );
    for (id, team, enemy) in [(AI, Team::USA, ENEMY), (ENEMY, Team::GLA, AI)] {
        let mut player = Player::new(id, team, team.get_name(), false);
        player.set_map_relationship(enemy, game_engine::common::game_common::Relationship::Enemies);
        world.add_player(player);
    }
    let wing = strike_wing(&mut world);
    // This expensive aircraft near home outranks the distant low-value building.
    let intruder = world.create_object_for_player("StrikeBomber", ENEMY, Vec3::new(100., 30., 100.)).unwrap();
    world.host_object_mut(intruder).unwrap().status.airborne_target = true;
    (world, wing)
}

#[test]
fn airstrike_skips_an_incompatible_high_value_target() {
    let (mut world, wing) = strike_world();
    let pad = world.create_object_for_player("StrikePad", ENEMY, Vec3::new(400., 0., 400.)).unwrap();
    let mut ai = opponent(&world);
    on_his_turn(&mut world, 0);
    ai.lead_free_army(&mut world);
    for id in wing {
        assert_eq!(world.host_object(id).unwrap().targeting.target, Some(pad));
    }
}

#[test]
fn airstrike_cooldown_starts_only_after_an_accepted_order() {
    let (mut world, wing) = strike_world();
    let mut ai = opponent(&world);
    on_his_turn(&mut world, 0);
    ai.lead_free_army(&mut world);
    assert!(wing.iter().all(|&id| world.host_object(id).unwrap().targeting.target.is_none()));

    let pad = world.create_object_for_player("StrikePad", ENEMY, Vec3::new(400., 0., 400.)).unwrap();
    on_his_turn(&mut world, 1);
    ai.lead_free_army(&mut world);
    assert!(wing.iter().all(|&id| world.host_object(id).unwrap().targeting.target == Some(pad)));

    let reserves = strike_wing(&mut world);
    on_his_turn(&mut world, 20);
    ai.lead_free_army(&mut world);
    assert!(reserves.iter().all(|&id| world.host_object(id).unwrap().targeting.target.is_none()));
    on_his_turn(&mut world, 21);
    ai.lead_free_army(&mut world);
    assert!(reserves.iter().all(|&id| world.host_object(id).unwrap().targeting.target == Some(pad)));
}

#[test]
fn a_full_wave_marches_and_leaves_a_home_guard() {
    let (mut world, _) = world(0);
    let mut men = riflemen(&mut world, AI, 12, Vec3::new(60.0, 0.0, 80.0));
    let last = men.pop().unwrap();
    world.host_object_mut(last).unwrap().transit.contained_by = Some(men[0]);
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

fn wave_away_from_home() -> (GameLogic, AIPlayer, ObjectId) {
    let (mut world, _) = world(0);
    let home = Vec3::new(60., 0., 80.);
    let forward = riflemen(&mut world, AI, 8, Vec3::new(580., 0., 580.));
    riflemen(&mut world, AI, 4, home);
    let mut ai = opponent(&world);
    ai.base_center = home;
    ai.base_radius = 120.;
    on_his_turn(&mut world, 0);
    ai.lead_free_army(&mut world);
    assert_eq!(ai.general.force().iter().copied().collect::<Vec<_>>(), forward);
    (world, ai, forward[0])
}

#[test]
fn a_departing_wave_does_not_request_a_rally_path_first() {
    let (_, ai, _) = wave_away_from_home();
    assert_eq!(ai.activity_count, 1, "only the march needs a path");
}

#[test]
fn an_attack_move_wave_reassesses_a_fight_as_reinforcements_arrive() {
    let (mut world, mut ai, leader) = wave_away_from_home();
    // Far from our barracks, so base defense cannot cause the recall.
    let contact = Vec3::new(580., 0., 660.);
    let enemy = riflemen(&mut world, ENEMY, 1, contact)[0];
    assert_eq!(world.attack_state_enter(leader, enemy), crate::game_logic::AttackMachineResult::Continue);
    let unit = world.host_object(leader).unwrap();
    assert_eq!(unit.ai_state(), AIState::AttackMoving);
    assert_eq!(unit.unit_ai_runtime.current_leaf_state(), AIState::Attacking);

    on_his_turn(&mut world, 1);
    ai.lead_free_army(&mut world);
    assert!(!ai.general.falls_back());
    assert_eq!(world.host_object(leader).unwrap().targeting.target, Some(enemy));

    riflemen(&mut world, ENEMY, 20, contact + Vec3::new(12., 0., 0.));
    on_his_turn(&mut world, 2);
    ai.lead_free_army(&mut world);
    assert!(ai.general.falls_back(), "the wave is now outnumbered in the field");
    assert_eq!(ai.general.strategy.beaten, 1);
}

#[test]
fn a_base_raid_reserves_the_nearest_defenders_until_the_threat_passes() {
    let (mut world, _) = world(0);
    let home = Vec3::new(60., 0., 80.);
    let raid = Vec3::new(60., 0., 200.);
    let men = riflemen(&mut world, AI, 12, home);
    let attacker = riflemen(&mut world, ENEMY, 1, raid)[0];
    let mut ai = opponent(&world);
    ai.base_center = home;
    ai.base_radius = 120.;

    // Twelve are enough to launch a wave until two have to defend the base.
    // The next review sees their orders before they have reached the raider.
    for review in 0..2 {
        on_his_turn(&mut world, review);
        ai.lead_free_army(&mut world);
        assert!(ai.general.force().is_empty());
        assert_eq!(ai.activity_count, 1, "do not keep dispatching reserve troops");
        for &id in &men[..2] {
            let unit = world.host_object(id).unwrap();
            assert_eq!(unit.ai_state(), AIState::AttackMoving);
            assert!(unit.motion.navigation.requested_destination.is_some_and(|p| p.distance(raid) < 40.));
        }
        assert!(men[2..].iter().all(|&id| world.host_object(id).unwrap().ai_state() == AIState::Idle));
    }
    world.host_object_mut(attacker).unwrap().status.destroyed = true;
    on_his_turn(&mut world, 2);
    ai.lead_free_army(&mut world);
    assert_eq!(ai.general.force().len(), 8, "the reserve can rejoin a wave after the raid");
}

#[test]
fn a_small_raid_does_not_pin_an_entire_army() {
    let (mut world, _) = world(0);
    let home = Vec3::new(60., 0., 80.);
    let men = riflemen(&mut world, AI, 14, home);
    riflemen(&mut world, ENEMY, 1, Vec3::new(60., 0., 200.));
    let mut ai = opponent(&world);
    ai.base_center = home;
    ai.base_radius = 120.;
    on_his_turn(&mut world, 0);
    ai.lead_free_army(&mut world);
    let wave: Vec<_> = ai.general.force().iter().copied().collect();
    assert_eq!(wave, men[2..10], "two defend, eight advance, four remain in reserve");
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
        world.host_object_mut(id).unwrap().orders.ai_attitude = 2;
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
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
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
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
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
    let rifle = &world.definitions.templates["ChestRifle"];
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
    world.timing.frame = 9_000;
    world.logistics.field_operations.air_drops.live = Some(Drop::at(Vec3::new(200.0, 0.0, 200.0), Prize::Money(3_000), 9_030));
    let mut ai = opponent(&world);
    ai.difficulty = difficulty;
    (world, ai)
}

fn sent(world: &mut GameLogic, ai: &mut AIPlayer) -> usize {
    world.timing.frame += 30 - world.timing.frame % 30 + AI * 7;
    ai.lead_free_army(world);
    world.host_objects().registered_values().filter(|o| ai.general.party.has(o.id)).count()
}

#[test]
fn some_of_the_men_at_home_go_for_a_crate_and_are_free_again_after_it() {
    let (mut world, mut ai) = crate_nearby(AIDifficulty::Hard);
    let party = sent(&mut world, &mut ai);
    assert!((2..6).contains(&party), "not all of them leave: {party}");
    world.logistics.field_operations.air_drops.live = None;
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
        assert!(o.motion.navigation.waiting_for_path || !o.movement.path.is_empty());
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
    world.host_object_mut(fighters[5]).unwrap().status.disabled.emp = true;
    world.host_object_mut(fighters[4]).unwrap().status.parachuting = true;
    world.host_object_mut(fighters[3]).unwrap().orders.forbid_player_commands = true;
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

#[test]
fn a_restored_drop_party_reacquires_its_opponent_and_leaves_the_empty_site() {
    use crate::save_load::SnapshotBuilder;

    let (mut source, mut ai) = crate_nearby(AIDifficulty::Hard);
    ai.base_center = Vec3::new(60., 0., 60.);
    ai.base_radius = 120.;
    assert_eq!(sent(&mut source, &mut ai), 4);
    let mut party: Vec<_> = source.host_objects().registered_values()
        .filter(|o| ai.general.party.has(o.id)).map(|o| o.id).collect();
    party.sort_unstable();
    source.behavior.ai_manager.ai_players.insert(AI, ai);

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::named::encode(&snapshot).unwrap();
    let snapshot = generals_save::named::decode_exact(&bytes).unwrap();
    let (mut loaded, _) = world(0);
    builder.restore_from_snapshot(&snapshot, &mut loaded).unwrap();
    assert_eq!(loaded.logistics.field_operations.air_drops, source.logistics.field_operations.air_drops);
    let mut resumed = loaded.behavior.ai_manager.ai_players.remove(&AI).unwrap();
    assert_eq!(resumed.enemy_player_id, None);
    assert!(party.iter().all(|&id| resumed.general.party.has(id)));

    // The unavailable member cannot defend or contribute to a capture.
    loaded.host_object_mut(party[0]).unwrap().status.disabled.emp = true;
    assert_eq!(sent(&mut loaded, &mut resumed), 3);
    assert_eq!(resumed.enemy_player_id, Some(ENEMY));
    assert!(!resumed.general.party.has(party[0]));
    assert!(party[1..].iter().all(|&id| resumed.general.party.has(id)));

    // The surviving escorts should get one group order back to the rally area.
    let before = resumed.activity_count;
    loaded.logistics.field_operations.air_drops.live = None;
    assert_eq!(sent(&mut loaded, &mut resumed), 0);
    assert_eq!(resumed.activity_count, before + 1);
    assert!(source.logistics.field_operations.air_drops.live.is_some());
    assert!(source.behavior.ai_manager.ai_players[&AI].general.party.has(party[0]));
}

#[test]
fn disabled_units_cannot_launch_or_pad_a_wave() {
    let (mut world, _) = world(0);
    let home = Vec3::new(60., 0., 60.);
    let men = riflemen(&mut world, AI, 12, home);
    world.host_object_mut(men[0]).unwrap().status.disabled.emp = true;
    let mut ai = opponent(&world);
    ai.base_center = home;
    ai.base_radius = 120.;
    on_his_turn(&mut world, 0);
    ai.lead_free_army(&mut world);
    assert!(ai.general.force().is_empty());
    world.host_object_mut(men[0]).unwrap().status.disabled.emp = false;
    on_his_turn(&mut world, 1);
    ai.lead_free_army(&mut world);
    assert_eq!(ai.general.force().len(), 8);
}

#[test]
fn a_search_review_cannot_split_the_wave_it_just_sent() {
    let (mut world, _) = world(0);
    let home = Vec3::new(60., 0., 60.);
    let mut ai = opponent(&world);
    ai.base_center = home;
    ai.base_radius = 120.;
    world.services.world_services.shroud().lock().unwrap().init_shroud_grid(640., 640.);
    // Assemble within rally range. Otherwise the guard can legitimately
    // receive a second group move, independent of the search pass.
    let at = ai.assembly_area(&world);
    let men = riflemen(&mut world, AI, 13, at);
    world.timing.frame = 10 * 60 * 30 + AI * 7;
    ai.lead_free_army(&mut world);
    assert_eq!(ai.general.force().len(), 8);
    assert_eq!(men.iter().filter(|&&id| ai.general.scouts(id)).count(), 1);
    assert_eq!(ai.activity_count, 1, "one march, no competing search orders");
    let guard = men.iter().filter(|id| !ai.general.scouts(**id) && !ai.general.marches_on(**id));
    assert_eq!(guard.filter(|id| world.host_object(**id).unwrap().ai_state() == AIState::Idle).count(), 4);
}

#[test]
fn a_newly_activated_team_keeps_its_roster_until_its_creation_order_runs() {
    use crate::game_logic::ScriptInterpreter;
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList, THIS_TEAM,
    };

    for delay in [0, 1] {
        let (mut world, _) = world(0);
        on_review_frame(&mut world);
        world.timing.frame += delay;
        let post = Vec3::new(80., 0., 90.);
        let id = riflemen(&mut world, AI, 1, post)[0];
        let mut action = ScriptAction::new(ScriptActionType::TeamGuard);
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Team,
                THIS_TEAM.into(),
            ))
            .unwrap();
        let mut script = Script::new();
        script.set_name("HoldThePost".into());
        script.is_subroutine = true;
        let mut branch = OrCondition::new();
        branch
            .set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
        script.condition = Some(Box::new(branch));
        script.action = Some(Box::new(action));
        let mut list = ScriptList::new();
        list.append_script(Box::new(script));
        let engine = crate::game_logic::new_script_interpreter(world.services.world_services.common());
        engine
            .install_script_list(AI as usize, Some(Box::new(list)), |lo, _| lo, |_| None)
            .unwrap();
        world.install_script_interpreter(engine);

        let team = {
            let mut factory = world.team_factory.lock().unwrap();
            factory
                .init_team_owned("Escort".into(), "Player".into(), false, None, Some(AI))
                .unwrap();
            let mut prototype = (*factory.find_team_prototype("Escort").unwrap()).clone();
            prototype.set_script_on_create("HoldThePost".into());
            factory.replace_team_prototype(prototype);
            factory
                .create_inactive_team_with_owned_effects("Escort")
                .unwrap()
                .0
        };
        let team_id = team.read().unwrap().get_id();
        let mut ai = opponent(&world);
        ai.assign_host_unit_to_team(&mut world, id, Some(team_id), "Escort");
        let mut node = AITeamQueue::new("Escort".into(), vec![], false, world.timing.frame);
        node.team_id = Some(team_id);
        ai.team_ready_queue.push_back(node);
        world.behavior.ai_manager.ai_players.insert(AI, ai);

        // Player::update can activate a team on the same frame as army review.
        world.check_owned_ai_ready_teams(AI);
        let mut ai = world.behavior.ai_manager.ai_players.remove(&AI).unwrap();
        assert!(ai.team_ready_queue.is_empty() && team.read().unwrap().is_created());
        ai.lead_free_army(&mut world);
        assert_eq!(team.read().unwrap().get_members(), &[id.0]);
        world
            .with_script_execution(|engine, world| {
                world.update_owned_script_team_states_with_effects(engine, &mut Default::default())
            })
            .unwrap()
            .unwrap();
        assert!(!team.read().unwrap().is_created());
        assert_eq!(
            world.host_object(id).unwrap().active_guard_position(),
            Some(post)
        );
        world.timing.frame += 30 - delay;
        ai.lead_free_army(&mut world);
        assert_eq!(
            world.host_object(id).unwrap().ai_state(),
            AIState::GuardingArea
        );

        // Once the mission actually ends the general may recruit these units.
        world.unit_command_stop(id).unwrap();
        world.timing.frame += 30;
        ai.lead_free_army(&mut world);
        assert!(team.read().unwrap().get_members().is_empty());
    }
}

#[test]
fn a_ready_team_keeps_its_escort_out_of_the_drop_party_until_released() {
    let (mut world, mut ai) = crate_nearby(AIDifficulty::Hard);
    let escort: Vec<_> = world.host_objects().registered_values()
        .filter(|o| o.is_kind_of(KindOf::Infantry) && o.get_position().x >= 105.)
        .map(|o| o.id).collect();
    assert_eq!(escort.len(), 3);
    let mut order = AIWorkOrder::new("ChestRifle".into(), 3, 100);
    order.num_completed = 3;
    order.observed_unit_ids = escort.clone();
    ai.team_ready_queue.push_back(AITeamQueue::new("Escort".into(), vec![order], false, 0));
    assert_eq!(sent(&mut world, &mut ai), 2);
    assert!(escort.iter().all(|&id| !ai.general.party.has(id)
        && world.host_object(id).unwrap().ai_state() == AIState::Idle));
    ai.team_ready_queue.clear();
    world.logistics.field_operations.air_drops.live.as_mut().unwrap().lands += 30;
    assert!(sent(&mut world, &mut ai) >= 2);
    assert!(escort.iter().any(|&id| ai.general.party.has(id)));
}

#[test]
fn a_ready_reinforcement_releases_its_scout_claim_and_is_not_sent_to_the_drop() {
    let (mut world, mut ai) = crate_nearby(AIDifficulty::Hard);
    world.services.world_services.shroud().lock().unwrap().init_shroud_grid(640., 640.);
    let drop = world.logistics.field_operations.air_drops.live.take();
    assert_eq!(sent(&mut world, &mut ai), 0);
    let scout = world.host_objects().registered_values().find(|o| ai.general.scouts(o.id)).unwrap().id;
    let mut node = AITeamQueue::new("Reinforcement".into(), vec![], false, 0);
    node.reinforcement = true;
    node.reinforcement_id = Some(scout);
    ai.team_ready_queue.push_back(node);
    world.logistics.field_operations.air_drops.live = drop;
    let before = world.host_object(scout).unwrap().motion.navigation.requested_destination;
    assert!(sent(&mut world, &mut ai) >= 2);
    assert!(!ai.general.scouts(scout) && !ai.general.party.has(scout));
    assert_eq!(world.host_object(scout).unwrap().motion.navigation.requested_destination, before);
    assert!(ai.general.valid_continuation());
}

#[test]
fn a_drop_party_leaves_earlier_when_the_walk_goes_around_a_wall() {
    let (mut world, mut ai) = crate_nearby(AIDifficulty::Hard);
    world.logistics.field_operations.air_drops.live.as_mut().unwrap().lands = 9_487;
    assert_eq!(sent(&mut world, &mut ai), 0, "a direct walk can wait");
    let (mut world, mut ai) = crate_nearby(AIDifficulty::Hard);
    world.logistics.field_operations.air_drops.live.as_mut().unwrap().lands = 9_487;
    let grid = &mut world.pathfinding_system.grid;
    let wall = grid.world_to_grid(Vec3::new(150., 0., 0.)).x;
    for y in 6..grid.height() {
        grid.set_blocked(crate::game_logic::pathfinding::GridPos::new(wall, y), true);
    }
    assert_eq!(sent(&mut world, &mut ai), 4, "take the long way now");
}

#[test]
fn the_drop_party_leaves_stranded_units_on_their_own_bank() {
    let (mut world, mut ai) = crate_nearby(AIDifficulty::Hard);
    let reachable = riflemen(&mut world, AI, 2, Vec3::new(170., 0., 150.));
    let grid = &mut world.pathfinding_system.grid;
    let river = grid.world_to_grid(Vec3::new(150., 0., 0.)).x;
    for y in 0..grid.height() {
        grid.set_cell_type(
            crate::game_logic::pathfinding::GridPos::new(river, y),
            generals_sim::pathfinding::PathfindCellType::Water,
        );
    }
    grid.rebuild_path_zones();
    assert_eq!(sent(&mut world, &mut ai), 2);
    assert!(reachable.iter().all(|&id| ai.general.party.has(id)));
}
