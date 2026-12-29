use super::recovery::way_left;
use super::*;
use crate::game_logic::{Team, ThingTemplate};
use generals_sim::world_rules::MotionRules;

#[test]
fn mass_order_survives_a_save_and_reassigning_one_member_clears_only_its_rank() {
    let mut room = ElbowRoom::default();
    room.assign((1..2001).map(|i| (ObjectId(i), Vec2::new(i as f32, 0.))));
    let bytes = generals_save::encode(&room).unwrap();
    let mut restored: ElbowRoom = generals_save::decode(&bytes).unwrap();
    assert_eq!(restored, room);
    restored.assign([(ObjectId(55), Vec2::Y)].into_iter());
    assert!(!restored.berths[&ObjectId(55)].mass);
    assert!(restored.berths[&ObjectId(56)].mass);
    assert!(restored.bound_for(ObjectId(55), Vec2::Y));
}

#[test]
fn repeated_courtesy_steps_keep_the_assigned_origin_until_a_new_order() {
    let mut room = ElbowRoom::default();
    let id = ObjectId(11);
    room.ask(id, Vec2::ZERO, 0);
    assert_eq!(
        room.yield_post(id, Vec2::X),
        None,
        "an unassigned bystander may clear the lane"
    );
    room.assign([(id, Vec2::ZERO)].into_iter());
    room.ask(id, Vec2::X * 2., 1);
    room.ask(id, Vec2::X * 15., 20);
    assert_eq!(room.yield_post(id, Vec2::X * 20.), Some(Vec2::ZERO));
    room.assign([(id, Vec2::X * 300.)].into_iter());
    assert_eq!(room.yield_post(id, Vec2::X * 20.), None);
    assert!(room.errand(id).is_none());
}

fn parked_tanks(xs: &[f32]) -> (GameLogic, Vec<ObjectId>) {
    parked_tanks_at(xs.iter().map(|&x| Vec3::new(x, 0., 400.)))
}

fn parked_tanks_at(positions: impl Iterator<Item = Vec3>) -> (GameLogic, Vec<ObjectId>) {
    let mut logic = GameLogic::new();
    logic.rules.motion_rules = MotionRules::Enhanced;
    logic.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(640., 640., 10.);
    let mut tank = ThingTemplate::new("RoomTank");
    tank.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(400.);
    logic.definitions.templates.insert("RoomTank".into(), tank);
    let ids: Vec<_> = positions
        .map(|at| logic.create_object("RoomTank", Team::USA, at).unwrap())
        .collect();
    for id in &ids {
        let tank = logic.objects.get_mut(id).unwrap();
        tank.owner_player_id = Some(1);
        tank.movement.max_speed = 30.;
        let mut shape = *tank.geometry_info();
        shape.major_radius = 12.;
        tank.set_geometry_info_with_partition_owner(
            shape.to_host_geometry(),
            &mut logic.partition_manager,
        );
        let (id, at) = (id.0, tank.get_position());
        logic.partition_manager.register_object_at(id, at.x, at.z);
    }
    (logic, ids)
}

#[test]
fn parked_tanks_only_make_room_on_their_own_layer() {
    use generals_sim::pathfinding::PathfindLayerEnum;
    let (mut world, ids) = parked_tanks(&[400., 403.]);
    world.set_owned_pathfinder_layer(ids[1], PathfindLayerEnum::Bridge1 as u8);
    world.make_room();
    assert!(world.logistics.field_operations.fieldcraft.room.shuffles.is_empty());
    for id in &ids {
        assert_eq!(world.objects[id].ai_state(), AIState::Idle);
        assert!(world.objects[id].motion.navigation.requested_destination.is_none());
    }

    world.set_owned_pathfinder_layer(ids[1], PathfindLayerEnum::Ground as u8);
    world.make_room();
    assert!(
        ids.iter()
            .all(|id| world.logistics.field_operations.fieldcraft.room.shuffles.contains_key(id))
    );
}

#[test]
fn crossing_berths_trade_only_within_a_shared_order() {
    for same_order in [true, false] {
        let (mut world, ids) = parked_tanks(&[396., 424.]);
        let mut goals = [Vec3::new(445., 0., 400.), Vec3::new(375., 0., 400.)];
        for (&id, goal) in ids.iter().zip(goals) {
            world.set_ai_state_decision_aware_for_test(id, AIState::Moving);
            world.host_object_mut(id).unwrap().motion.navigation.requested_destination = Some(goal);
        }
        if same_order {
            world.share_berths(&ids);
            goals.swap(0, 1);
        } else {
            world.share_berths(&ids[..1]);
            world.share_berths(&ids[1..]);
        }
        world.trade_places();
        for (&id, expected) in ids.iter().zip(goals) {
            assert!(world.logistics.field_operations.fieldcraft.room.bound_for(id, expected.xz()));
            let tank = &world.objects[&id];
            assert_eq!(
                tank.motion.navigation.requested_destination.map(|p| p.xz()),
                Some(expected.xz())
            );
            if same_order {
                let endpoint = tank.movement.path.last().expect("trade installs a route");
                // A grid-snapped endpoint may differ from the exact order.
                let half_cell = world.pathfinding_system.grid.grid_size() * 0.5;
                assert!((endpoint.xz() - expected.xz()).abs().max_element() <= half_cell);
            } else {
                assert!(
                    tank.movement.path.is_empty(),
                    "unrelated orders must not repath"
                );
            }
        }
    }
}

#[test]
fn large_orders_can_exchange_crossed_posts_across_a_cell_boundary() {
    use generals_sim::object::group_movement::MASS_ORDER;

    let pair = [Vec3::new(380., 0., 400.), Vec3::new(408., 0., 400.)];
    let parked = (0..MASS_ORDER - 2)
        .map(|i| Vec3::new(25. + 30. * (i % 18) as f32, 0., 25. + 30. * (i / 18) as f32));
    let (mut world, ids) = parked_tanks_at(pair.into_iter().chain(parked));
    let posts = [Vec3::new(435., 0., 400.), Vec3::new(350., 0., 400.)];
    for (&id, post) in ids.iter().zip(posts) {
        world.set_ai_state_decision_aware_for_test(id, AIState::Moving);
        world.host_object_mut(id).unwrap().motion.navigation.requested_destination = Some(post);
    }
    let places = ids.iter().map(|&id| {
        let tank = &world.objects[&id];
        (
            id,
            tank.motion.navigation.requested_destination
                .unwrap_or_else(|| tank.get_position())
                .xz(),
        )
    });
    world.logistics.field_operations.fieldcraft.room.assign(places);
    // An immobilized partner must keep its post without redirecting the
    // other driver. Once the EMP wears off the same order can trade.
    world.host_object_mut(ids[1]).unwrap().status.disabled_emp = true;
    world.trade_places();
    for (&id, post) in ids.iter().zip(posts) {
        assert!(world.logistics.field_operations.fieldcraft.room.bound_for(id, post.xz()));
        assert_eq!(world.objects[&id].motion.navigation.requested_destination, Some(post));
        assert!(world.objects[&id].movement.path.is_empty());
    }
    world.host_object_mut(ids[1]).unwrap().status.disabled_emp = false;
    world.trade_places();
    for (&id, post) in ids.iter().zip(posts.into_iter().rev()) {
        let berth = world.logistics.field_operations.fieldcraft.room.berths[&id];
        assert!(berth.mass);
        assert_eq!(berth.at, post.xz());
        assert_eq!(
            world.objects[&id].motion.navigation.requested_destination.map(|p| p.xz()),
            Some(berth.at)
        );
    }
    for &id in &ids[2..] {
        let tank = &world.objects[&id];
        assert!(
            world
                .logistics.field_operations.fieldcraft
                .room
                .bound_for(id, tank.get_position().xz())
        );
        assert!(tank.movement.path.is_empty());
    }
}

#[test]
fn crossing_berths_do_not_trade_across_a_bridge_or_after_capture() {
    use generals_sim::pathfinding::PathfindLayerEnum;
    for separate_layers in [true, false] {
        let (mut world, ids) = parked_tanks(&[396., 424.]);
        let goals = [Vec3::new(445., 0., 400.), Vec3::new(375., 0., 400.)];
        for (&id, goal) in ids.iter().zip(goals) {
            world.set_ai_state_decision_aware_for_test(id, AIState::Moving);
            world.host_object_mut(id).unwrap().motion.navigation.requested_destination = Some(goal);
        }
        world.share_berths(&ids);
        if separate_layers {
            world.set_owned_pathfinder_layer(ids[1], PathfindLayerEnum::Bridge1 as u8);
        } else {
            world.host_object_mut(ids[1]).unwrap().owner_player_id = Some(2);
        }
        world.trade_places();
        for (&id, goal) in ids.iter().zip(goals) {
            assert!(world.logistics.field_operations.fieldcraft.room.bound_for(id, goal.xz()));
            assert_eq!(world.objects[&id].motion.navigation.requested_destination, Some(goal));
        }
    }
}

#[test]
fn parking_pressure_reaches_nearby_hulls_but_not_a_distant_base() {
    // Radius 12 gives an overlap threshold of 18.2 and a clearance
    // distance of 24.2. The pair at 400 and 419 is content as it stands.
    let (mut quiet, _) = parked_tanks(&[400., 419.]);
    quiet.make_room();
    assert!(quiet.logistics.field_operations.fieldcraft.room.shuffles.is_empty());

    // The vehicle at 139 is visited before its neighbor at 117 is
    // pushed toward it by the vehicle at 100. It needs a second pass.
    let (mut world, ids) = parked_tanks(&[400., 419., 139., 117., 100.]);
    world.make_room();
    for id in &ids[..2] {
        assert!(!world.logistics.field_operations.fieldcraft.room.shuffles.contains_key(id));
        assert_eq!(world.objects[id].ai_state(), AIState::Idle);
        assert!(world.objects[id].motion.navigation.requested_destination.is_none());
    }
    assert!(
        world.logistics.field_operations.fieldcraft.room.shuffles.contains_key(&ids[2]),
        "local clearance propagates"
    );
    assert!(
        world.logistics.field_operations.fieldcraft.room.shuffles.contains_key(&ids[4]),
        "overlap starts a shuffle"
    );
}

#[test]
fn parked_tanks_that_overlap_move_apart_and_then_rest() {
    let (mut logic, ids) = parked_tanks(&[400., 403., 406., 409.]);
    logic.make_room();
    let sent = ids
        .iter()
        .filter(|id| logic.objects.get(id).unwrap().ai_state() == AIState::Moving)
        .count();
    assert!(
        sent >= 3,
        "{sent} sent, {} across",
        logic
            .objects
            .get(&ids[0])
            .unwrap()
            .geometry_info()
            .bounding_circle_radius()
    );
}

fn hands(kinds: [KindOf; 2]) -> (GameLogic, [ObjectId; 2]) {
    let mut logic = GameLogic::new();
    logic.rules.motion_rules = MotionRules::Enhanced;
    let ids = [0, 1].map(|i| {
        let mut hand = ThingTemplate::new(&format!("Hand{i}"));
        hand.add_kind_of(KindOf::Vehicle)
            .add_kind_of(kinds[i])
            .set_health(100.);
        logic.definitions.templates.insert(format!("Hand{i}"), hand);
        let id = logic
            .create_object(
                &format!("Hand{i}"),
                Team::USA,
                Vec3::new(400. + 10. * i as f32, 0., 400.),
            )
            .unwrap();
        logic.objects.get_mut(&id).unwrap().owner_player_id = Some(1);
        id
    });
    (logic, ids)
}

#[test]
fn failed_searches_do_not_enlarge_the_arrival_radius_or_replace_an_exact_move() {
    let (mut world, [id, exact]) = hands([KindOf::Selectable; 2]);
    world.override_world_size(1000., 1000.);
    world.timing.frame = 300;
    for actor in [id, exact] {
        let o = world.host_object_mut(actor).unwrap();
        o.set_ai_state(
            AIState::Moving,
            1,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let destination = o.get_position() + Vec3::Z * 30.;
        o.motion.navigation.requested_destination = Some(destination);
        o.motion.navigation.is_exact_path = actor == exact;
        let bound = destination.xz();
        let stall = Stall {
            bound,
            tries: 4,
            route: o.motion.navigation.path_timestamp,
            left: way_left(o, bound),
            since: 1,
        };
        world.logistics.field_operations.fieldcraft.room.stalls.insert(actor, stall);
    }
    world.think_again();
    assert!(!world.logistics.field_operations.fieldcraft.halt.contains(&id));
    assert_eq!(world.logistics.field_operations.fieldcraft.room.stalls[&id].tries, 5);
    assert!(!world.logistics.field_operations.fieldcraft.room.stalls.contains_key(&exact));
    assert!(world.objects[&exact].motion.navigation.is_exact_path);
}

#[test]
fn a_stalled_walker_can_accept_a_nearby_adjusted_post_on_the_same_side_of_a_wall() {
    let can_settle = |wall, assigned| {
        let mut world = GameLogic::new();
        world.rules.motion_rules = MotionRules::Enhanced;
        world.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(640., 640., 10.);
        let mut walker = ThingTemplate::new("AdjustedPost");
        walker.add_kind_of(KindOf::Infantry).set_health(100.);
        world.definitions.templates.insert("AdjustedPost".into(), walker);
        let at = Vec3::new(406., 0., 400.);
        let post = at + Vec3::X * 9.;
        let id = world.create_object("AdjustedPost", Team::USA, at).unwrap();
        let o = world.host_object_mut(id).unwrap();
        o.owner_player_id = Some(1);
        o.set_ai_state(
            AIState::Moving,
            1,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.motion.navigation.requested_destination = Some(post);
        o.movement
            .set_path_coords(vec![at - Vec3::X * 24., at - Vec3::X * 4.]);
        o.movement.path_cursor = o.movement.path.cursor_at_ordinal(1);
        if assigned {
            world.share_berths(&[id]);
        }
        if wall {
            let grid = &mut world.pathfinding_system.grid;
            grid.set_cell_obstacle(grid.world_to_grid(post), false, false);
        }
        world.timing.frame = 1;
        world.think_again();
        world.timing.frame = 100;
        world.think_again();
        world.logistics.field_operations.fieldcraft.halt.contains(&id)
    };
    assert!(can_settle(false, true));
    assert!(!can_settle(false, false));
    assert!(!can_settle(true, true));
}

#[test]
fn a_second_squad_respects_only_current_friendly_arrivals() {
    let (mut world, [first, second]) = hands([KindOf::Selectable; 2]);
    let goal = Vec3::new(100., 0., 100.);
    for id in [first, second] {
        let unit = world.host_object_mut(id).unwrap();
        unit.set_ai_state(
            AIState::Moving,
            1,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.motion.navigation.requested_destination = Some(goal);
    }
    world.host_object_mut(second).unwrap().owner_player_id = Some(2);
    world.share_berths(&[first, second]);
    let arriving = |world: &GameLogic, owner| {
        let mut ids = Vec::new();
        world.include_incoming_group(&mut ids, owner, goal, 80.);
        ids
    };
    assert_eq!(arriving(&world, 1), vec![first]);
    assert_eq!(arriving(&world, 2), vec![second]);
    world.host_object_mut(first).unwrap().motion.navigation.is_safe_path = true;
    assert!(
        arriving(&world, 1).is_empty(),
        "a safety detour owns its destination"
    );
    world.host_object_mut(first).unwrap().motion.navigation.is_safe_path = false;
    world.host_object_mut(first).unwrap().motion.navigation.requested_destination = Some(Vec3::ZERO);
    assert!(
        arriving(&world, 1).is_empty(),
        "a previous order cannot reserve the site"
    );
    world.host_object_mut(second).unwrap().active_body_ledger.health.current = 0.;
    assert!(arriving(&world, 2).is_empty());
}

#[test]
fn a_completed_sidestep_returns_before_the_yield_timeout_and_a_new_order_cancels_it() {
    let (mut world, [id, _]) = hands([KindOf::Selectable; 2]);
    let post = Vec2::new(380., 400.);
    let unit = world.host_object_mut(id).unwrap();
    unit.movement.max_speed = 30.;
    unit.motion.movement_yield
        .arm_move_away(ObjectId(99), Some(unit.get_position()), 300);
    world.logistics.field_operations.fieldcraft.room.ask(id, post, 1);
    world.timing.frame = 52;
    world.go_back();
    let unit = world.host_object(id).unwrap();
    assert_eq!(unit.movement.target_position.map(|p| p.xz()), Some(post));
    world
        .logistics.field_operations.fieldcraft
        .room
        .assign([(id, Vec2::new(500., 100.))].into_iter());
    assert!(world.logistics.field_operations.fieldcraft.room.errand(id).is_none());
}

#[test]
fn stop_cancels_a_saved_return_without_releasing_the_rest_of_the_column() {
    let (mut world, ids) = parked_tanks(&[388., 500.]);
    let (id, other) = (ids[0], ids[1]);
    let post = Vec2::splat(400.);
    let next = Vec2::new(500., 400.);
    let room = &mut world.logistics.field_operations.fieldcraft.room;
    room.assign([(id, post), (other, next)].into_iter());
    room.ask(id, post, 0);
    room.lingers.insert(id, 9);
    let unit = world.host_object_mut(id).unwrap();
    unit.motion.movement_yield
        .arm_move_away(other, Some(unit.get_position()), 300);
    assert!(world.unit_command_stop(id).unwrap());

    let saved = generals_save::encode(&world.logistics.field_operations.fieldcraft.room).unwrap();
    world.logistics.field_operations.fieldcraft.room = generals_save::decode(&saved).unwrap();
    let room = &world.logistics.field_operations.fieldcraft.room;
    assert!(!room.bound_for(id, post));
    assert!(!room.lingers(id, 1));
    assert!(room.errand(id).is_none());
    assert!(room.bound_for(other, next));
    world.timing.frame = 42;
    world.go_back();
    let stopped = &world.objects[&id];
    assert!(!stopped.motion.movement_yield.is_moving_away());
    assert!(stopped.movement.target_position.is_none());
}

#[test]
fn displaced_walker_keeps_its_post_until_the_return_trip_ends() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = MotionRules::Enhanced;
    world.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(640., 640., 10.);
    let mut walker = ThingTemplate::new("YieldingWalker");
    walker.add_kind_of(KindOf::Infantry).set_health(100.);
    world.definitions.templates.insert("YieldingWalker".into(), walker);
    let home = Vec3::new(400., 0., 400.);
    let id = world
        .create_object("YieldingWalker", Team::USA, home)
        .unwrap();
    let unit = world.host_object_mut(id).unwrap();
    unit.owner_player_id = Some(1);
    unit.movement.max_speed = 30.;
    unit.motion.locomotor.loco_appearance = crate::game_logic::LocomotorAppearance::LegsTwo;
    world.logistics.field_operations.fieldcraft.room.assign([(id, home.xz())].into_iter());
    let shoulder = home + Vec3::X * 16.;
    assert!(world.stroll(id, ObjectId(99), shoulder.xz()));
    world.logistics.field_operations.fieldcraft.room.ask(id, home.xz(), 0);
    let (unit, partition) = world.host_object_and_partition_mut(id).unwrap();
    unit.set_position_with_partition_owner(shoulder, 1, &mut Default::default(), partition);
    unit.stop_moving(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    world.trade_places();
    assert!(world.logistics.field_operations.fieldcraft.room.bound_for(id, home.xz()));

    // Finishing the temporary move does not cancel a pending return.
    let unit = world.host_object_mut(id).unwrap();
    for _ in 0..unit.motion.movement_yield.move_away_frames {
        unit.tick_move_away_state(None);
    }
    assert!(!unit.motion.movement_yield.is_moving_away());
    world.trade_places();
    assert!(world.logistics.field_operations.fieldcraft.room.bound_for(id, home.xz()));
    world.timing.frame = 42;
    world.go_back();
    assert_eq!(
        world.objects[&id].movement.target_position.map(|p| p.xz()),
        Some(home.xz())
    );

    // A shove can interrupt a return. Retry it, without letting another
    // driver immediately restart the sidestep or holding the post forever.
    for now in [82, 122, 162] {
        let unit = world.host_object_mut(id).unwrap();
        for _ in 0..unit.motion.movement_yield.move_away_frames {
            unit.tick_move_away_state(None);
        }
        assert!(!world.logistics.field_operations.fieldcraft.room.errand(id).unwrap().can_step_aside(now));
        world.timing.frame = now;
        world.go_back();
        world.trade_places();
        assert_eq!(world.logistics.field_operations.fieldcraft.room.bound_for(id, home.xz()), now < 162);
    }
}

#[test]
fn passive_displacement_starts_one_return_to_the_assigned_post() {
    let mut template = ThingTemplate::new("ShovedWalker");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    let id = ObjectId(1);
    let mut soldier = Object::new(template, id, Team::USA);
    let mut room = ElbowRoom::default();
    let home = Vec2::splat(100.);
    room.assign([(id, home)].into_iter());
    for step in 0..=16 {
        soldier.set_position(Vec3::new(100. + step as f32, 0., 100.));
        room.note_displacement(&soldier, 3., step);
    }
    let return_trip = room.errand(id).unwrap();
    assert_eq!(return_trip.post, home);
    assert_eq!(return_trip.since, 7);
    room.release_post(id);
    room.note_displacement(&soldier, 3., 17);
    assert!(room.errand(id).is_none());
}

#[test]
fn returning_to_a_post_checks_only_live_traffic_on_the_same_layer() {
    use generals_sim::pathfinding::PathfindLayerEnum;
    let (mut world, ids) = parked_tanks(&[365., 400.]);
    let post = Vec2::splat(400.);
    world.logistics.field_operations.fieldcraft.room.ask(ids[0], post, 1);
    world.timing.frame = 25;
    world.go_back();
    assert!(world.objects[&ids[0]].movement.target_position.is_none());
    world.set_owned_pathfinder_layer(ids[1], PathfindLayerEnum::Bridge1 as u8);
    world.timing.frame = 50;
    world.go_back();
    assert_eq!(
        world.objects[&ids[0]]
            .movement
            .target_position
            .map(|p| p.xz()),
        Some(post)
    );
}

#[test]
fn a_lorry_on_its_run_is_not_held_up_by_colleagues() {
    let (mut logic, [lorry, dozer]) = hands([KindOf::Harvester, KindOf::Dozer]);
    let passes = |logic: &GameLogic| {
        logic
            .objects
            .get(&dozer)
            .unwrap()
            .slips_past(logic.objects.get(&lorry).unwrap())
    };
    assert!(!passes(&logic), "parked, each keeps his place");
    logic.set_ai_state_decision_aware_for_test(lorry, AIState::Gathering);
    logic.objects.get_mut(&lorry).unwrap().note_progress();
    assert!(passes(&logic));
    logic.objects.get_mut(&dozer).unwrap().owner_player_id = Some(2);
    assert!(!passes(&logic), "another side's are an obstacle");
}

#[test]
fn a_lorry_passes_a_tank_only_after_waiting() {
    let (mut logic, [lorry, tank]) = hands([KindOf::Harvester, KindOf::Selectable]);
    logic.set_ai_state_decision_aware_for_test(lorry, AIState::ReturningResources);
    logic.objects.get_mut(&lorry).unwrap().note_progress();
    let passes = |logic: &GameLogic| {
        logic
            .objects
            .get(&lorry)
            .unwrap()
            .slips_past(logic.objects.get(&tank).unwrap())
    };
    assert!(!passes(&logic));
    logic.objects.get_mut(&lorry).unwrap().motion.blocking.standstill.1 = 200;
    assert!(passes(&logic));
}

#[test]
fn friendly_tanks_push_past_only_when_fed_up() {
    let (mut logic, [first, second]) = hands([KindOf::Selectable, KindOf::Selectable]);
    for id in [first, second] {
        logic.objects.get_mut(&id).unwrap().motion.locomotor.loco_appearance = crate::game_logic::LocomotorAppearance::Treads;
    }
    let passes = |logic: &GameLogic| {
        let get = |id| logic.objects.get(id).unwrap();
        get(&first).slips_past(get(&second))
    };
    logic.objects.get_mut(&second).unwrap().motion.blocking.standstill.1 = 100;
    assert!(!passes(&logic), "he can still wait");
    logic.objects.get_mut(&second).unwrap().motion.blocking.standstill.1 = 300;
    assert!(passes(&logic));
    logic.objects.get_mut(&second).unwrap().owner_player_id = Some(2);
    assert!(!passes(&logic), "an enemy is always in the way");
}

#[test]
fn a_detour_counts_as_progress_and_a_dead_end_does_not() {
    let (logic, [lorry, _]) = hands([KindOf::Harvester, KindOf::Dozer]);
    let bound = Vec2::new(400., 600.);
    let route = |to: Vec3| {
        crate::game_logic::PathRoute::from_coords(vec![
            Vec3::new(400., 0., 400.),
            Vec3::new(400., 0., 200.),
            Vec3::new(700., 0., 200.),
            to,
        ])
    };
    let left = |path, at| {
        let mut o = logic.objects.get(&lorry).unwrap().clone();
        o.movement.path = path;
        o.movement.path_cursor = o.movement.path.cursor_at_ordinal(1);
        o.set_position(at);
        way_left(&o, bound)
    };
    let whole = route(Vec3::new(400., 0., 600.));
    // Away from the goal, but on along the way.
    assert!(
        left(whole.clone(), Vec3::new(400., 0., 300.)) + 50.
            < left(whole.clone(), Vec3::new(400., 0., 400.))
    );
    let short = route(Vec3::new(700., 0., 500.));
    assert!(left(short, Vec3::new(400., 0., 400.)) > left(whole, Vec3::new(400., 0., 400.)));
}
