//! Actual factory delivery and synchronous AI production completion parity.

use super::*;

/// One military turn, run the way a match runs it.
fn after_military_turn(world: &mut GameLogic, ai: AIPlayer, now: f32) -> AIPlayer {
    let (player, data) = (ai.player_id, AiDataView::from_world(world));
    world.ai_manager.ai_players.insert(player, ai);
    world.update_owned_ai_military(player, now, &data);
    world.ai_manager.ai_players.remove(&player).unwrap()
}

#[test]
fn skirmish_queues_a_selected_team_without_waiting_for_team_seconds() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "skirmish_queues_a_selected_team_without_waiting_for_team_seconds",
        || {
            // Retail `AISkirmishPlayer::doTeamBuilding` first services existing
            // work orders and, after `selectTeamToBuild`, calls `queueUnits` again
            // in that same pass.  A normal USA AI therefore starts its Ranger and
            // Humvee immediately when both real factories are idle; waiting until
            // the next 10-second TeamSeconds window makes the early skirmish AI
            // visibly inert.
            let mut logic = crate::game_logic::GameLogic::new();
            let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
            // C++ Energy.cpp:61-62 — a player with no authored power plants has
            // production=0/consumption=0, which is ratio 1.0 (no low-power penalty).
            // The host recomputes power only in update_player_resources, after the
            // production tick, so the fixture seeds the same powered state directly.
            player.power_produced = 10;
            player.power_consumed = 0;
            // C++ arms m_teamTimer from live money (AIPlayer.cpp:1702-1706): the
            // wealthy/poor rate divisors fire on the post-queue balance.  Seed a
            // mid-range balance (queued units cost 925) so it lands between
            // ResourcesPoor (2000) and ResourcesWealthy (7000) and the unmodified
            // TeamSeconds interval is observable.
            player.resources.supplies = 4_000;
            logic.add_player(player);

            let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
            barracks
                .add_kind_of(crate::game_logic::KindOf::Structure)
                .add_kind_of(crate::game_logic::KindOf::FSBarracks)
                .set_cost(500, 0);
            logic.templates.insert("AmericaBarracks".into(), barracks);

            let mut war_factory = crate::game_logic::ThingTemplate::new("AmericaWarFactory");
            war_factory
                .add_kind_of(crate::game_logic::KindOf::Structure)
                .add_kind_of(crate::game_logic::KindOf::FSWarFactory)
                .set_cost(1_000, 0);
            logic
                .templates
                .insert("AmericaWarFactory".into(), war_factory);

            let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
            ranger
                .add_kind_of(crate::game_logic::KindOf::Infantry)
                .set_cost(225, 0);
            // Complete on the next real fixed production frame so the test covers
            // the same producer_id handoff that the live skirmish path uses.
            ranger.build_time = 1.0 / 60.0;
            logic
                .templates
                .insert("AmericaInfantryRanger".into(), ranger);

            let mut humvee = crate::game_logic::ThingTemplate::new("AmericaVehicleHumvee");
            humvee
                .add_kind_of(crate::game_logic::KindOf::Vehicle)
                .set_cost(700, 0);
            logic
                .templates
                .insert("AmericaVehicleHumvee".into(), humvee);

            let barracks_id = logic
                .create_object("AmericaBarracks", Team::USA, Vec3::ZERO)
                .expect("constructed barracks");
            let war_factory_id = logic
                .create_object("AmericaWarFactory", Team::USA, Vec3::new(64.0, 0.0, 0.0))
                .expect("constructed war factory");
            install_player_team_prototype(
                &mut logic,
                1,
                "USA_BasicForce",
                &[
                    (2, 2, "AmericaInfantryRanger"),
                    (1, 1, "AmericaVehicleHumvee"),
                ],
                10,
            );

            let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
            ai = after_military_turn(&mut logic, ai, 0.0);

            assert_eq!(ai.team_queue.len(), 1, "the selected team is retained");
            assert_eq!(
                logic
                    .host_object(barracks_id)
                    .and_then(|object| object.building_data.as_ref())
                    .map(|building| building.production_queue.len()),
                Some(1),
                "the selected team's first Ranger is queued in the same AI pass"
            );
            assert_eq!(
                logic
                    .host_object(war_factory_id)
                    .and_then(|object| object.building_data.as_ref())
                    .map(|building| building.production_queue.len()),
                Some(1),
                "the selected team's Humvee is queued in the same AI pass"
            );
            // C++ arms m_teamTimer from live money (AIPlayer.cpp:1702-1706): the
            // wealthy/poor rate divisors fire on the post-queue balance.  Seed a
            // mid-range balance so the queued 925 cost lands between ResourcesPoor
            // (2000) and ResourcesWealthy (7000) and the unmodified TeamSeconds
            // interval is observable.
            assert!(
                (ai.next_team_time - AIPlayer::TEAM_SECONDS).abs() < f32::EPSILON,
                "a successful selection starts the longer TeamSeconds timer"
            );
            assert!(
                (ai.next_team_queue_time - AIPlayer::TEAM_QUEUE_RETRY_SECONDS).abs() < f32::EPSILON,
                "unfinished work orders remain on the short queue cadence"
            );

            // Let the actual production update create the Ranger and stamp its
            // producer.  C++ onUnitProduced shortcuts m_teamDelay at this point;
            // do not wait for the normal 2-second queue poll before starting the
            // second Ranger required by USA_BasicForce. Retail barracks
            // omit NumDoorAnimations and can deliver on the completing tick.
            // Production delivers synchronously to the AI owned by this match.
            // Suppress its ordinary update here so this fixture can explicitly
            // exercise the preexisting military scheduling assertions below.
            ai.is_active = false;
            logic.ai_manager.ai_players.insert(1, ai);
            for _ in 0..3 {
                logic.update_with_dt(1.0 / LOGIC_FRAMES_PER_SECOND);
            }
            let mut ai = logic
                .ai_manager
                .ai_players
                .remove(&1)
                .expect("receiving AI");
            ai.is_active = true;
            assert!(
                logic.host_objects().registered_values().any(|object| {
                    object.team == Team::USA
                        && object.producer_id == Some(barracks_id)
                        && object
                            .template_name
                            .eq_ignore_ascii_case("AmericaInfantryRanger")
                }),
                "the host production path created a producer-linked Ranger"
            );
            let output_time = 1.0 / LOGIC_FRAMES_PER_SECOND;
            ai = after_military_turn(&mut logic, ai, output_time);
            let ranger_order = ai
                .team_queue
                .front()
                .and_then(|team| {
                    team.work_orders
                        .iter()
                        .find(|order| order.template_name == "AmericaInfantryRanger")
                })
                .expect("BasicForce Ranger work order remains active");
            assert_eq!(ranger_order.num_completed, 1);
            assert_eq!(ranger_order.queued_count, 1);
            assert_eq!(ranger_order.factory_id, Some(barracks_id));
            assert_eq!(
                logic
                    .host_object(barracks_id)
                    .and_then(|object| object.building_data.as_ref())
                    .map(|building| building.production_queue.len()),
                Some(1),
                "live output requeues the next Ranger before the normal poll delay"
            );

            // No second team and no duplicate order before m_teamDelay expires.
            ai = after_military_turn(&mut logic, ai, 1.9);
            assert_eq!(ai.team_queue.len(), 1);
            assert_eq!(
                logic
                    .host_object(barracks_id)
                    .and_then(|object| object.building_data.as_ref())
                    .map(|building| building.production_queue.len()),
                Some(1)
            );
            clear_player_team_prototypes(&logic);
        },
    );
}

/// Unit AI never orders vehicles on its own. The team's work order goes
/// through factory selection, the build command and the owner's money check.
fn humvee_order(supplies: u32) -> (GameLogic, AIPlayer, ObjectId) {
    use crate::fixture_content::{FixtureObject, admit_fixture_content_with_actions};

    let mut world = GameLogic::new();
    admit_fixture_content_with_actions(
        &mut world,
        &[
            FixtureObject::new("WarFactory")
                .kind_of("STRUCTURE SELECTABLE FS_WARFACTORY")
                .health(1500.0)
                .field("CommandSet = FactoryCommands")
                .module("Behavior = ProductionUpdate Factory\nEnd")
                .module("Behavior = DefaultProductionExitUpdate Exit\nEnd"),
            FixtureObject::new("USA_Humvee")
                .kind_of("VEHICLE SELECTABLE")
                .health(250.0)
                .build_cost(500)
                .build_time(5.0),
        ],
        &[],
        "CommandButton TrainHumvee\n Command = UNIT_BUILD\n Object = USA_Humvee\nEnd\n\
         CommandSet FactoryCommands\n 1 = TrainHumvee\nEnd\n",
    );
    let mut player = crate::game_logic::Player::new(1, Team::USA, "AI", false);
    player.resources.supplies = supplies;
    world.add_player(player);
    let factory = world
        .create_object_for_player("WarFactory", 1, Vec3::ZERO)
        .expect("constructed war factory");
    let mut ai = ai_for_world(&world, 1, Team::USA, AIDifficulty::Medium);
    ai.team_queue.push_back(AITeamQueue::new(
        "scouts".into(),
        vec![AIWorkOrder::new("USA_Humvee".into(), 1, 100)],
        false,
        0,
    ));
    (world, ai, factory)
}

#[test]
fn ai_production_does_not_spawn_when_player_cannot_afford_unit() {
    let (mut world, mut ai, factory) = humvee_order(250);
    ai.process_team_queue(&mut world, 0.0);
    assert_eq!(world.host_objects().registered_len(), 1);
    assert_eq!(world.get_player(1).unwrap().effective_supplies(), 250);
    let building = world.host_object(factory).unwrap().building_data.as_ref().unwrap();
    assert!(building.production_queue.is_empty());
    assert_eq!(ai.team_queue[0].work_orders[0].factory_id, None);

    // A rejected order must be retryable once the player can afford it.
    world.get_player_mut(1).unwrap().resources.supplies = 500;
    ai.process_team_queue(&mut world, 1.0);
    assert_eq!(ai.team_queue[0].work_orders[0].factory_id, Some(factory));
    assert_eq!(world.get_player(1).unwrap().effective_supplies(), 0);
}

#[test]
fn ai_production_queues_units_instead_of_spawning_immediately() {
    let (mut world, mut ai, factory) = humvee_order(1_000);
    // Reconsider the same work order before production completes.
    for time in [0.0, 1.0] {
        ai.process_team_queue(&mut world, time);
        assert_eq!(world.host_objects().registered_len(), 1);
        assert_eq!(world.get_player(1).unwrap().effective_supplies(), 500);
        let building = world.host_object(factory).unwrap().building_data.as_ref().unwrap();
        assert_eq!(building.production_queue.len(), 1);
        assert_eq!(building.production_queue[0].template_name, "USA_Humvee");
        let order = &ai.team_queue[0].work_orders[0];
        assert_eq!(order.factory_id, Some(factory));
        assert_eq!((order.queued_count, order.num_completed), (1, 0));
    }
}

#[test]
fn work_order_waits_for_live_factory_output_before_completing() {
    // C++ AIPlayer::onUnitProduced increments a WorkOrder only after
    // ProductionUpdate has created a unit and identified its producer.
    // A successful queue request alone must not erase the AI team.
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 10_000;
    logic.add_player(player);

    // The produced Ranger walks its factory exit path, so it is authored with
    // an AIUpdateInterface and a Locomotor like retail infantry; a template
    // without either can never finish that move and go idle. Both Objects are
    // INI content admitted before NewGame (GameEngine.cpp:428-458).
    {
        use crate::fixture_content::{FixtureObject, admit_fixture_content_with_actions};
        admit_fixture_content_with_actions(
            &mut logic,
            &[
                // FactionBuilding.ini AmericaBarracks: an empty ProductionUpdate
                // and a DefaultProductionExitUpdate (the Object's ExitInterface).
                FixtureObject::new("AmericaBarracks")
                    .kind_of("STRUCTURE FS_BARRACKS")
                    .build_cost(500)
                    .field("CommandSet = AmericaBarracksCommandSet")
                    .module(
                        "Body = StructureBody FixtureBody\n MaxHealth = 1000.0\n InitialHealth = 1000.0\nEnd",
                    )
                    .module("Behavior = ProductionUpdate FixtureProduction\nEnd")
                    .module(
                        "Behavior = DefaultProductionExitUpdate FixtureExit\n UnitCreatePoint = X: 0.0 Y: 0.0 Z: 0.0\n NaturalRallyPoint = X: 55.0 Y: 0.0 Z: 0.0\nEnd",
                    ),
                // Complete in one frame to test the actual delivery boundary.
                FixtureObject::new("AmericaInfantryRanger")
                    .kind_of("INFANTRY SELECTABLE")
                    .build_cost(225)
                    .build_time(0.001)
                    .health(180.0)
                    .walker(),
            ],
            &[],
            // CommandButton.ini / CommandSet.ini: the barracks' UNIT_BUILD
            // button is what BuildAssistant::isPossibleToMakeUnit scans.
            "CommandButton Command_ConstructAmericaInfantryRanger\n Command = UNIT_BUILD\n Object = AmericaInfantryRanger\nEnd\nCommandSet AmericaBarracksCommandSet\n 1 = Command_ConstructAmericaInfantryRanger\nEnd\n",
        );
    }

    let factory = logic
        .create_object("AmericaBarracks", Team::USA, Vec3::ZERO)
        .expect("constructed barracks");
    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    ai.team_queue.push_back(AITeamQueue::new(
        "one-ranger".into(),
        vec![AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 100)],
        false,
        0,
    ));

    ai.process_team_queue(&mut logic, 0.0);
    let queued = ai.team_queue.front().expect("queue survives enqueue");
    let order = queued.work_orders.first().expect("work order");
    assert_eq!(
        order.num_completed, 0,
        "enqueue is not production completion"
    );
    assert_eq!(order.queued_count, 1);
    assert_eq!(order.factory_id, Some(factory));

    // Keep the actual receiving AI in the manager during the production
    // completion; callbacks synchronously update this owned entry.
    ai.is_active = false;
    logic.ai_manager.ai_players.insert(1, ai);
    // AmericaBarracks omits NumDoorAnimations. ProductionUpdate.cpp
    // delivers a completed head immediately without a door callback.
    assert!(!logic.host_objects().registered_values().any(|unit| {
        unit.producer_id == Some(factory) && unit.template_name == "AmericaInfantryRanger"
    }), "enqueue alone must not spawn the unit");
    logic.update_with_dt(1.0 / LOGIC_FRAMES_PER_SECOND);
    let delivered = &logic.ai_manager.ai_players[&1].team_queue[0].work_orders[0];
    assert_eq!(delivered.num_completed, 1);
    assert_eq!(delivered.queued_count, 0);
    assert!(
        logic.host_objects().registered_values().any(|unit| {
            unit.producer_id == Some(factory) && unit.template_name == "AmericaInfantryRanger"
        }),
        "the real factory callback delivers on completion"
    );
    let mut ai = logic
        .ai_manager
        .ai_players
        .remove(&1)
        .expect("receiving AI");

    ai.process_team_queue(&mut logic, 1.0);
    assert!(
        ai.team_queue.front().is_some_and(|t| t.is_all_built()),
        "team completes at its real factory delivery callback"
    );
    ai.check_queued_teams(&mut logic, 1.0);
    assert!(
        ai.team_queue.is_empty(),
        "all-built teams leave the build queue"
    );
    assert_eq!(ai.team_ready_queue.len(), 1);
    // C++ checkReadyTeams (AIPlayer.cpp:2729-2761) observes the unit's
    // real idle state. Delivery finishes its work order before its factory
    // exit path finishes; the ready team must wait for that path, not 60s.
    let unit = ai.team_ready_queue[0].work_orders[0].observed_unit_ids[0];
    install_ready_roster(&mut logic, 1, ai.team_ready_queue.front_mut().unwrap());
    logic.ai_manager.ai_players.insert(1, ai);
    logic.check_owned_ai_ready_teams(1);
    let ai = &logic.ai_manager.ai_players[&1];
    assert_eq!(
        ai.team_ready_queue.len(),
        1,
        "the live factory exit is not yet idle"
    );
    for _ in 0..300 {
        if logic.host_object(unit).is_some_and(|unit| {
            matches!(
                unit.ai_state(),
                crate::game_logic::AIState::Idle
                    | crate::game_logic::AIState::GuardingArea
                    | crate::game_logic::AIState::GuardingObject
            )
        }) {
            break;
        }
        logic.update_with_dt(1.0 / LOGIC_FRAMES_PER_SECOND);
    }
    assert!(
        logic.host_object(unit).is_some_and(|unit| {
            matches!(
                unit.ai_state(),
                crate::game_logic::AIState::Idle
                    | crate::game_logic::AIState::GuardingArea
                    | crate::game_logic::AIState::GuardingObject
            )
        }),
        "the actual factory exit must settle before the 60-second ready timeout"
    );
    let now = logic.get_frame() as f32 / LOGIC_FRAMES_PER_SECOND;
    assert!(
        now < 60.0,
        "this must exercise idle activation, not forced timeout"
    );
    logic.check_owned_ai_ready_teams(1);
    let ai = &logic.ai_manager.ai_players[&1];
    assert!(
        ai.team_ready_queue.is_empty(),
        "idle ready team activates without waiting 60s"
    );
}

#[test]
fn supply_center_spawns_free_collector_then_ai_pays_for_next_collector() {
    // Retail AmericaSupplyCenter has SpawnBehavior ModuleTag_12 for one
    // free AmericaVehicleChinook.  C++ AIPlayer::queueSupplyTruck must not
    // represent that freebie as a zero-cost production item; it later
    // prepends a real paid work order through the same SupplyCenter.
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 5_000;
    logic.add_player(player);

    // Retail AmericaSupplyCenter / AmericaVehicleChinook, authored before
    // NewGame (GameEngine.cpp:428-458).  The free Chinook comes from the
    // supply center's SpawnBehavior through its ProductionExit.
    {
        use crate::fixture_content::{admit_fixture_content_with_actions, FixtureObject};
        admit_fixture_content_with_actions(
            &mut logic,
            &[
                FixtureObject::new("AmericaSupplyCenter")
                    .kind_of("STRUCTURE FS_SUPPLY_CENTER SELECTABLE")
                    .build_cost(2_000)
                    .field("CommandSet = AmericaSupplyCenterCommandSet")
                    .module("Behavior = ProductionUpdate FactoryTag\nEnd")
                    .module("Behavior = SpawnBehavior SpawnTag\n OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = AmericaVehicleChinook\nEnd")
                    .module("Behavior = SupplyCenterProductionExitUpdate ExitTag\n UnitCreatePoint = X:0 Y:0 Z:0\n NaturalRallyPoint = X:30 Y:0 Z:0\nEnd"),
                // Keep the focused test on the real production completion
                // path without waiting ten retail seconds for the paid Chinook.
                FixtureObject::new("AmericaVehicleChinook")
                    .kind_of("VEHICLE AIRCRAFT HARVESTER SELECTABLE")
                    .build_cost(1_200)
                    .build_time(0.001)
                    .module("Behavior = SupplyTruckAIUpdate TruckAI\nEnd"),
                FixtureObject::new("TestSupplySource").kind_of("SUPPLY_SOURCE"),
            ],
            &[],
            "CommandButton TestTrainChinook\n Command = UNIT_BUILD\n Object = AmericaVehicleChinook\nEnd\n\
             CommandSet AmericaSupplyCenterCommandSet\n 1 = TestTrainChinook\nEnd\n",
        );
    }
    let source_id = logic
        .create_object("TestSupplySource", Team::Neutral, Vec3::new(32.0, 0.0, 0.0))
        .expect("typed supply source");
    logic
        .host_object_mut(source_id)
        .expect("source object")
        .set_warehouse_boxes(200);

    let cash_before_spawn = logic.get_player(1).expect("AI player").effective_supplies();
    let center_id = logic
        .create_object("AmericaSupplyCenter", Team::USA, Vec3::ZERO)
        .expect("constructed supply center");
    // SpawnBehavior creates its first child on the first update
    // (SpawnBehavior.cpp:186-247).
    logic.frame += 1;
    logic
        .update_spawn_behavior_with_effects(&mut Default::default())
        .unwrap();
    let free_collectors: Vec<ObjectId> = logic
        .host_objects()
        .registered()
        .filter_map(|(&id, object)| {
            (object.team == Team::USA
                && object.producer_id == Some(center_id)
                && object
                    .template_name
                    .eq_ignore_ascii_case("AmericaVehicleChinook"))
            .then_some(id)
        })
        .collect();
    assert_eq!(
        free_collectors.len(),
        1,
        "SpawnBehavior creates one free Chinook"
    );
    assert_eq!(
        logic
            .get_player(1)
            .expect("AI player after spawn")
            .effective_supplies(),
        cash_before_spawn,
        "the authored SpawnBehavior collector is not charged as production"
    );
    assert_eq!(
        logic
            .host_object(center_id)
            .and_then(|center| center.building_data.as_ref())
            .map(|building| building.production_queue.len()),
        Some(0),
        "free SpawnBehavior collector does not enter ProductionUpdate"
    );

    let free_collector = free_collectors[0];
    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    ai.process_team_queue(&mut logic, 0.0);

    let paid_order = ai
        .team_queue
        .front()
        .and_then(|team| team.work_orders.first())
        .expect("one paid follow-up collector work order");
    let default_team = logic.host_default_team_id(1).expect("AI default team");
    assert_eq!(ai.team_queue.front().unwrap().team_id, Some(default_team));
    assert!(paid_order.is_resource_gatherer);
    assert_eq!(paid_order.supply_center_id, Some(center_id));
    assert_eq!(paid_order.factory_id, Some(center_id));
    assert_eq!(paid_order.queued_count, 1);
    assert_eq!(
        logic
            .get_player(1)
            .expect("AI player after paid queue")
            .effective_supplies(),
        cash_before_spawn - 1_200,
        "only the later collector spends its authored build cost"
    );
    let free = logic
        .host_object(free_collector)
        .expect("free collector live");
    assert_eq!(free.ai_state(), crate::game_logic::AIState::Gathering);
    assert_eq!(free.target, Some(source_id));
    assert_eq!(free.supply.preferred_dock_id, Some(center_id));

    let second_center = logic
        .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(500.0, 0.0, 0.0))
        .expect("second supply center");
    let mut pad = AIBuildingInfo::new("AmericaSupplyCenter".into(), Vec3::ZERO, 1);
    pad.object_id = Some(center_id);
    pad.supply_building = true;
    pad.desired_gatherers = 3;
    pad.current_gatherers = 1;
    ai.building_queue.push(pad);
    let mut missing = AIBuildingInfo::new("MissingCenter".into(), Vec3::ZERO, 1);
    missing.supply_building = true;
    missing.desired_gatherers = 2;
    ai.building_queue.push(missing);
    let mut full = AIBuildingInfo::new("FullCenter".into(), Vec3::ZERO, 1);
    full.object_id = Some(center_id);
    full.supply_building = true;
    full.desired_gatherers = 1;
    full.current_gatherers = 1;
    ai.building_queue.push(full);
    let mut last = AIBuildingInfo::new("AmericaSupplyCenter".into(), Vec3::ZERO, 1);
    last.object_id = Some(second_center);
    last.supply_building = true;
    last.desired_gatherers = 2;
    ai.building_queue.push(last);

    ai.is_active = false;
    logic.ai_manager.ai_players.insert(1, ai);
    logic.update_with_dt(1.0 / LOGIC_FRAMES_PER_SECOND);
    let mut ai = logic
        .ai_manager
        .ai_players
        .remove(&1)
        .expect("receiving AI");
    ai.process_team_queue(&mut logic, 1.0 / LOGIC_FRAMES_PER_SECOND);
    // C++ queueUnits does not promote completed teams — checkQueuedTeams
    // (AIPlayer.cpp:2810-2870) runs beside it in doTeamBuilding and retires
    // the team once every work order has its real output.
    ai.check_queued_teams(&mut logic, 1.0 / LOGIC_FRAMES_PER_SECOND);

    let paid_collectors: Vec<ObjectId> = logic
        .host_objects()
        .registered()
        .filter_map(|(&id, object)| {
            (object.team == Team::USA
                && object.producer_id == Some(center_id)
                && object
                    .template_name
                    .eq_ignore_ascii_case("AmericaVehicleChinook"))
            .then_some(id)
        })
        .collect();
    assert_eq!(
        paid_collectors.len(),
        2,
        "the normal paid ProductionUpdate created a second producer-linked Chinook"
    );
    let paid_collector = *paid_collectors
        .iter()
        .find(|&&id| id != free_collector)
        .expect("new production output");
    let paid = logic
        .host_object(paid_collector)
        .expect("paid collector live");
    assert_eq!(paid.ai_state(), crate::game_logic::AIState::ReturningResources);
    assert_eq!(paid.target, Some(second_center));
    assert_eq!(paid.supply.preferred_dock_id, Some(second_center));
    assert_eq!(
        ai.building_queue.iter().map(|pad| pad.current_gatherers).collect::<Vec<_>>(),
        [2, 0, 1, 1],
    );
    assert!(
        ai.team_queue.is_empty(),
        "the paid collector work order completes only after its real output is routed"
    );
}
