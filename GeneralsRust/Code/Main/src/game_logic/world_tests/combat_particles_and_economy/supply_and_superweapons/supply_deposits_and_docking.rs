use super::*;

#[test]
fn chinook_collects_and_deposits_while_hovering_at_supply_docks() {
    use crate::game_logic::{ObjectAudio, SupplyTruckState};

    let fixture = supply_deposit_fixture_ini(
        "AmericaVehicleChinook",
        "AirSupplyCenter",
        100,
        Some("AirSupplyWarehouse"),
    )
    .replacen("KindOf = HARVESTER", "KindOf = HARVESTER VEHICLE AIRCRAFT", 1)
    .replacen("SupplyTruckAIUpdate", "ChinookAIUpdate", 1)
    .replacen("MaxBoxes = 4", "MaxBoxes = 1", 1);
    let mut world = GameLogic::new();
    // The authored arrival rule; Enhanced docks by distance on the ground.
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    world
        .admit_object_ini_sources([("chinook-docking.ini".into(), fixture)])
        .expect("supply templates");
    world.add_player(Player::new(0, Team::USA, "Collector", true));
    let depot_position = Vec3::new(300.0, 0.0, 0.0);
    let hover = Vec3::Y * 100.0;
    let center = world
        .create_object_for_player("AirSupplyCenter", 0, depot_position)
        .expect("supply center");
    let warehouse = world
        .create_object("AirSupplyWarehouse", Team::Neutral, Vec3::ZERO)
        .expect("warehouse");
    world
        .host_object_mut(warehouse)
        .expect("warehouse object")
        .set_warehouse_boxes(10);
    let chinook = world
        .create_object_for_player("AmericaVehicleChinook", 0, hover)
        .expect("Chinook");
    {
        let collector = world.host_object_mut(chinook).expect("collector");
        collector.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
        collector.motion.navigation.close_enough_dist_3d = true;
        collector.targeting.target = Some(warehouse);
        collector.set_ai_state(AIState::Gathering, 0, &mut ObjectAudio::record(&mut Vec::new()));
    }

    for _ in 0..2 {
        let _ = world.update_support_states(&[chinook, warehouse, center], 1.0 / 30.0);
    }
    assert_eq!(world.host_object(warehouse).expect("warehouse object").warehouse_boxes(), 10);

    world.host_object_mut(chinook).expect("collector").motion.navigation.close_enough_dist_3d = false;
    // C++ AIDock.cpp:585-598: the box that fills the collector is a
    // successful action, so the dock session ends one invocation later —
    // the next scheduled action discovers gainOneBox rejecting the full
    // load. The third tick covers that discovery.
    for _ in 0..3 {
        let _ = world.update_support_states(&[chinook, warehouse, center], 1.0 / 30.0);
    }
    assert_eq!(world.host_object(warehouse).expect("warehouse object").warehouse_boxes(), 9);
    let cash_before = world.get_player(0).expect("collector owner").resources.supplies;
    {
        let collector = world.host_object(chinook).expect("collector");
        assert_eq!(collector.carried_supply_boxes(), 1);
        assert_eq!(collector.ai_state(), AIState::ReturningResources);
        assert_ne!(collector.work.supply.truck_state, SupplyTruckState::DockingCenter);
    }
    world.set_owned_object_position_with_effects(
        chinook,
        depot_position + hover,
        world.timing.frame,
        &mut Default::default(),
    );

    for _ in 0..2 {
        let _ = world.update_support_states(&[chinook, warehouse, center], 1.0 / 30.0);
    }
    let collector = world.host_object(chinook).expect("collector");
    assert_eq!(collector.get_position().y, hover.y);
    assert_eq!(collector.carried_supply_boxes(), 0);
    assert_eq!(
        world.get_player(0).expect("collector owner").resources.supplies,
        cash_before + world.supply_box_value() as u32,
    );
}

/// A Barracks beside the depot hid its waiting places. The helicopter hung in
/// the air next to them for ever, since it can never stand on the ground.
#[test]
fn a_loaded_helicopter_unloads_over_the_depot_and_still_takes_orders() {
    use crate::game_logic::ObjectAudio;

    let fixture = supply_deposit_fixture_ini("AmericaVehicleChinook", "AirSupplyCenter", 100, Some("AirSupplyWarehouse"))
        .replacen("KindOf = HARVESTER", "KindOf = HARVESTER VEHICLE AIRCRAFT", 1)
        .replacen("SupplyTruckAIUpdate", "ChinookAIUpdate", 1)
        .replacen("MaxBoxes = 4", "MaxBoxes = 1", 1);
    let mut world = GameLogic::new();
    assert!(world.rules.motion_rules.enhanced());
    world.admit_object_ini_sources([("chinook-docking.ini".into(), fixture)]).expect("supply templates");
    world.add_player(Player::new(0, Team::USA, "Collector", true));
    let depot = Vec3::new(300., 0., 0.);
    let center = world.create_object_for_player("AirSupplyCenter", 0, depot).expect("supply center");
    let pile = world.create_object("AirSupplyWarehouse", Team::Neutral, Vec3::ZERO).expect("warehouse");
    world.host_object_mut(pile).unwrap().set_warehouse_boxes(10);
    let above = Vec3::Y * 100.;
    let chinook = world.create_object_for_player("AmericaVehicleChinook", 0, above).expect("Chinook");
    let collector = world.host_object_mut(chinook).unwrap();
    collector.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    // The rule that measures in space must not matter any more.
    collector.motion.navigation.close_enough_dist_3d = true;
    collector.targeting.target = Some(pile);
    collector.set_ai_state(AIState::Gathering, 0, &mut ObjectAudio::record(&mut Vec::new()));
    let everyone = [chinook, pile, center];
    for _ in 0..5 {
        let _ = world.update_support_states(&everyone, 1.0 / 30.0);
    }
    assert_eq!(world.host_object(chinook).unwrap().carried_supply_boxes(), 1);
    let cash = world.get_player(0).unwrap().resources.supplies;
    world.set_owned_object_position_with_effects(chinook, depot + above + Vec3::X * 5., world.timing.frame, &mut Default::default());
    for _ in 0..2 {
        let _ = world.update_support_states(&everyone, 1.0 / 30.0);
    }
    assert_eq!(world.get_player(0).unwrap().resources.supplies, cash + world.supply_box_value() as u32);

    // In the middle of the next trip the player wants it elsewhere.
    let elsewhere = Vec3::new(150., 0., 200.);
    assert!(world.move_object_to(chinook, elsewhere));
    for _ in 0..10 {
        let _ = world.update_support_states(&everyone, 1.0 / 30.0);
    }
    let collector = world.host_object(chinook).unwrap();
    assert_eq!(collector.ai_state(), AIState::Moving);
    assert!(collector.movement.target_position.is_some_and(|to| to.with_y(0.).distance(elsewhere) < 15.));
}

#[test]
fn collector_deposits_partial_load_when_last_box_deletes_warehouse() {
    use crate::game_logic::ObjectAudio;

    let fixture = supply_deposit_fixture_ini("PileCollector", "PileDepot", 100, Some("LastPile"))
        .replace("Behavior = SupplyWarehouseDockUpdate DockTag", "Behavior = SupplyWarehouseDockUpdate DockTag\n  DeleteWhenEmpty = Yes");
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([("last-supply-box.ini".into(), fixture)])
        .expect("supply templates");
    world.add_player(Player::new(0, Team::USA, "Collector", true));
    let center = world
        .create_object_for_player("PileDepot", 0, Vec3::ZERO)
        .expect("supply center");
    let warehouse_position = Vec3::X * 80.0;
    let warehouse = world
        .create_object("LastPile", Team::Neutral, warehouse_position)
        .expect("supply pile");
    world
        .host_object_mut(warehouse)
        .expect("supply pile")
        .set_warehouse_boxes(1);
    let collector_id = world
        .create_object_for_player("PileCollector", 0, warehouse_position)
        .expect("collector");
    let collector = world.host_object_mut(collector_id).expect("collector");
    collector.targeting.target = Some(warehouse);
    collector.set_ai_state(AIState::Gathering, 0, &mut ObjectAudio::record(&mut Vec::new()));
    for _ in 0..2 {
        let _ = world.update_support_states(&[collector_id, warehouse, center], 1.0 / 30.0);
    }

    assert!(!world.host_object(warehouse).is_some_and(|pile| pile.is_alive()));
    let collector = world.host_object(collector_id).expect("collector");
    assert_eq!(collector.carried_supply_boxes(), 1);
    assert_eq!(collector.ai_state(), AIState::ReturningResources);

    world.set_owned_object_position_with_effects(collector_id, Vec3::ZERO, world.timing.frame, &mut Default::default());
    for _ in 0..2 {
        let _ = world.update_support_states(&[collector_id, center], 1.0 / 30.0);
    }
    let payouts = world.take_supply_dropoff_events();
    assert_eq!(payouts.len(), 1);
    assert_eq!(payouts[0].carrier_id, collector_id);
    assert_eq!(payouts[0].carried_amount, world.supply_box_value() as u32);
}

#[cfg(feature = "game_client")]
#[test]
fn supply_center_pays_each_removed_box_and_skips_empty_drawable_callbacks() {
    use crate::fixture_content::supply_status::SupplyStatusRecorder;
    use crate::game_logic::{ScriptPresentationEffects, SupplyTruckState};
    use game_engine::common::bit_flags::ModelConditionFlags;

    let truck_draw = " Draw = W3DModelDraw TruckDraw
  DefaultConditionState
   Model = NONE
  End
 End
";
    let fixture = supply_deposit_fixture_ini("BoxTruck", "BoxCenter", 100, None)
        .replacen(" KindOf = HARVESTER
", &format!(" KindOf = VEHICLE HARVESTER
{truck_draw}"), 1);
    let mut world = GameLogic::new();
    world.admit_object_ini_sources([("box-deposit.ini".into(), fixture)]).unwrap();
    world.add_player(Player::new(0, Team::China, "Dock owner", true));
    let center = world.create_object_for_player("BoxCenter", 0, Vec3::ZERO).unwrap();
    let truck = world.create_object_for_player("BoxTruck", 0, Vec3::X * 12.5).unwrap();
    let cash_before = world.get_player(0).unwrap().resources.supplies;
    let box_value = world.supply_box_value() as u32;
    let mut view = SupplyStatusRecorder::default();

    for (cargo, expected) in [
        (3, vec![(truck, 4, 2, true), (truck, 4, 1, true), (truck, 4, 0, false)]),
        (0, Vec::new()),
    ] {
        world.timing.frame += 1;
        let frame = world.timing.frame;
        let carrier = world.host_object_mut(truck).unwrap();
        carrier.set_carried_supply_boxes(cargo);
        carrier.set_ai_state(
            AIState::ReturningResources,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        carrier.work.supply.truck_state = SupplyTruckState::DockingCenter;
        carrier.work.supply.next_dock_action_frame = frame;
        carrier.work.supply.preferred_dock_id = Some(center);
        world
            .update_support_states_with_effects(
                &[truck, center],
                1.0 / 30.0,
                &mut ScriptPresentationEffects { view: Some(&mut view), ..Default::default() },
            )
            .unwrap();
        let callbacks: Vec<_> = view.calls.drain(..).map(|call| {
            assert_eq!(call.draw_modules, 1);
            let carrying = call.condition_bits & (1u128 << ModelConditionFlags::CARRYING) != 0;
            (call.object_id, call.maximum, call.current, carrying)
        }).collect();
        assert_eq!(callbacks, expected);
        assert_eq!(world.host_object(truck).unwrap().carried_supply_boxes(), 0);
        assert_eq!(world.get_player(0).unwrap().resources.supplies, cash_before + 3 * box_value);
        let payouts = world.take_supply_dropoff_events();
        assert_eq!(payouts.len(), usize::from(cargo != 0));
        if let Some(payout) = payouts.first() {
            assert_eq!(payout.carrier_id, truck);
            assert_eq!(payout.player_id, 0);
            assert_eq!(payout.carried_amount, 3 * box_value);
        }
    }
}

#[test]
fn supply_dropoff_grants_authored_dock_stealth_and_preserves_permanent_grants() {
    use crate::game_logic::SupplyTruckState;

    const DEPOT: &str = "CloakedDepot";
    const STOCK_LOOKING_DEPOT: &str = "GLASupplyStash";
    const TRUCK: &str = "CloakedDepotCollector";
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::GLA, "Dock owner", true));
    let grant = supply_deposit_fixture_ini(TRUCK, DEPOT, 100, None)
        .replace(
            " Behavior = SupplyCenterDockUpdate DockTag\n",
            " Behavior = SupplyCenterDockUpdate DockTag\n GrantTemporaryStealth = 1400\n",
        )
        .replace(
            "  SupplyCenterActionDelay = 0\n End\n",
            "  SupplyCenterActionDelay = 0\n End\n Behavior = StealthUpdate StealthTag\n InnateStealth = No\n End\n",
        );
    let no_grant = supply_deposit_fixture_ini("PlainCollector", STOCK_LOOKING_DEPOT, 100, None);
    logic.admit_object_ini_sources([("dock-grants.ini".into(), grant + no_grant.as_str())]).unwrap();

    let start_cash = logic.get_player(1).unwrap().resources.supplies;
    let placements = [
        (DEPOT, false, None, 0),
        (DEPOT, true, None, 42),
        (DEPOT, true, Some(12), 42),
        (DEPOT, true, Some(0), 0),
        (STOCK_LOOKING_DEPOT, true, None, 0),
    ];
    let mut ids = Vec::new();
    for (i, (template, cloaked, initial_grant, expected)) in placements.into_iter().enumerate() {
        let site = Vec3::new(0.0, 0.0, i as f32 * 48.0);
        let center = logic.create_object_for_player(template, 1, site).unwrap();
        logic.host_object_mut(center).unwrap().status.stealthed = cloaked;
        let truck = logic.create_object_for_player(TRUCK, 1, site + Vec3::X * 12.5).unwrap();
        if let Some(frames) = initial_grant {
            logic.receive_stealth_grant(truck, true, frames);
        }
        let collector = logic.host_object_mut(truck).unwrap();
        collector.set_carried_supply_boxes(1);
        collector.set_ai_state(
            AIState::ReturningResources,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.work.supply.truck_state = SupplyTruckState::DockingCenter;
        collector.work.supply.next_dock_action_frame = 0;
        collector.work.supply.preferred_dock_id = Some(center);

        logic.update_support_states(&[truck, center], 1.0 / 30.0).unwrap();
        let collector = logic.host_object(truck).unwrap();
        assert_eq!(collector.carried_supply_boxes(), 0, "{template}");
        assert_eq!(collector.sensors.stealth_update.frames_granted, expected, "{template}");
        assert_eq!(collector.status.stealthed, expected != 0 || initial_grant == Some(0), "{template}");
        ids.push(truck);
    }

    assert_eq!(logic.get_player(1).unwrap().resources.supplies, start_cash + 5 * 100);
    assert_eq!(
        logic.take_supply_dropoff_events().iter().map(|event| event.carrier_id).collect::<Vec<_>>(),
        ids,
    );
}

#[test]
fn authored_signed_supply_uses_receiving_price_and_real_dock() {
    use crate::game_logic::SupplyTruckState;
    use game_engine::common::ini::ini_game_data::ProductionEnergyRules;
    use game_engine::common::system::DataChunkOutput;
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };
    const DOCK_OWNER: u32 = 12;

    fn run_set_value(world: &mut GameLogic, cash: i32) {
        let mut action = ScriptAction::new(ScriptActionType::WarehouseSetValue);
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Unit,
                "PriceDepot".into(),
            ))
            .unwrap();
        action
            .add_parameter(Parameter::with_int(ParameterType::Int, cash))
            .unwrap();
        let mut condition = OrCondition::new();
        condition
            .set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
        let mut script = Script::new();
        script.script_name = "PriceDepotFixture".into();
        script.condition = Some(Box::new(condition));
        script.action = Some(Box::new(action));
        script.is_one_shot = true;
        let mut list = ScriptList::new();
        list.append_script(Box::new(script));
        world
            .with_owned_script_engine(|engine, world| {
                engine
                    .set_script_list_for_player(0, Some(Box::new(list)))
                    .unwrap();
                world.update_local_script_engine_with_owner(engine).unwrap();
            })
            .unwrap();
    }

    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "authored_signed_supply_uses_receiving_price_and_real_dock",
        || {
            let custom_dir = tempfile::tempdir().unwrap();
            let stock_dir = tempfile::tempdir().unwrap();
            let custom_map = custom_dir.path().join("SupplyValueCustom.map");
            let stock_map = stock_dir.path().join("SupplyValueStock.map");
            let custom_map = custom_map.to_str().unwrap();
            let stock_map = stock_map.to_str().unwrap();
            let mut map = DataChunkOutput::new();
            map.open_data_chunk("HeightMapData", 3);
            for value in [21, 21, 1, 441] {
                map.write_int(value);
            }
            for _ in 0..441 {
                map.write_byte(8);
            }
            map.close_data_chunk();
            map.open_data_chunk("ObjectsList", 3);
            map.close_data_chunk();
            let bytes = map.into_ckmp_bytes();
            std::fs::write(custom_map, &bytes).unwrap();
            std::fs::write(stock_map, &bytes).unwrap();
            std::fs::write(
                custom_dir.path().join("Map.ini"),
                "GameData\n ValuePerSupplyBox = 40\nEnd\n",
            )
            .unwrap();
            std::fs::write(
                custom_dir.path().join("Solo.ini"),
                "GameData\n ValuePerSupplyBox = 125\nEnd\n",
            )
            .unwrap();

            let warehouse_ini = FINITE_WAREHOUSE.replace(
                "StartingBoxes = 100",
                "StartingBoxes = 100\n DeleteWhenEmpty = Yes",
            );
            let templates = supply_deposit_fixture_ini("PriceTruck", "PriceCenter", 100, None)
                + warehouse_ini.as_str();
            let spawn = |world: &mut GameLogic, path: &str| {
                world
                    .admit_object_ini_sources([(
                        "SupplyValueObjects.ini".into(),
                        templates.clone(),
                    )])
                    .unwrap();
                world.start_new_game(GameMode::SinglePlayer).unwrap();
                assert!(world.load_map(path));
                let mut player = Player::new(DOCK_OWNER, Team::USA, "Dock owner", true);
                player.resources.supplies = 0;
                world.add_player(player);
                let warehouse = world
                    .create_object("FiniteWarehouse", Team::Neutral, Vec3::new(54.5, 0.0, 40.0))
                    .unwrap();
                let center = world
                    .create_object_for_player("PriceCenter", DOCK_OWNER, Vec3::new(40.0, 0.0, 40.0))
                    .unwrap();
                let truck = world
                    .create_object_for_player("PriceTruck", DOCK_OWNER, Vec3::new(52.5, 0.0, 40.0))
                    .unwrap();
                assert!(world.set_host_object_name(warehouse, "PriceDepot"));
                world.initialize_receiving_named_cache_for_fixture();
                assert_eq!(
                    world.host_object(warehouse).unwrap().work.supply.drawable_boxes,
                    100
                );
                (warehouse, center, truck)
            };

            let baseline = ProductionEnergyRules::default()
                .overlay_ini_text("GameData\n ValuePerSupplyBox = 75\nEnd\n")
                .unwrap();
            let mut custom = GameLogic::new();
            custom.admit_production_energy_base(baseline);
            let mut stock = GameLogic::new();
            stock.admit_production_energy_base(baseline);
            let custom_ids = spawn(&mut custom, custom_map);
            let stock_ids = spawn(&mut stock, stock_map);
            assert_eq!(
                custom_ids, stock_ids,
                "worlds use the same object identities"
            );

            for (world, (warehouse, center, truck), boxes, cash) in [
                (&mut custom, custom_ids, 2, 125),
                (&mut stock, stock_ids, 3, 75),
            ] {
                run_set_value(world, 151);
                assert_eq!(world.host_object(warehouse).unwrap().warehouse_boxes(), boxes);
                let remaining = if cash == 125 {
                    run_set_value(world, -126);
                    assert_eq!(world.host_object(warehouse).unwrap().warehouse_boxes(), -1);
                    -2
                } else {
                    boxes - 1
                };
                assert_eq!(
                    world.host_object(warehouse).unwrap().warehouse_boxes(),
                    if cash == 125 { -1 } else { boxes }
                );
                assert_eq!(world.get_player(DOCK_OWNER).unwrap().resources.supplies, 0);
                world.timing.frame += 1;
                let frame = world.timing.frame;
                {
                    let (collector, attack_events) =
                        world.host_object_and_attack_events_mut(truck).unwrap();
                    let mut audio = Vec::new();
                    let mut audio = crate::game_logic::ObjectAudio::record(&mut audio);
                    collector.set_target(Some(warehouse), frame, attack_events, &mut audio);
                    collector.set_ai_state(AIState::Gathering, frame, &mut audio);
                    collector.work.supply.truck_state = SupplyTruckState::DockingWarehouse;
                    collector.work.supply.next_dock_action_frame = frame;
                }
                world
                    .update_support_states(&[truck, warehouse], 1.0 / 30.0)
                    .unwrap();
                assert_eq!(
                    world.host_object(warehouse).unwrap().warehouse_boxes(),
                    remaining
                );
                assert_eq!(world.host_object(truck).unwrap().work.supply.drawable_boxes, 1);
                {
                    let collector = world.host_object_mut(truck).unwrap();
                    collector.set_ai_state(
                        AIState::ReturningResources,
                        frame,
                        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                    );
                    collector.work.supply.truck_state = SupplyTruckState::DockingCenter;
                    collector.work.supply.next_dock_action_frame = frame;
                    collector.work.supply.preferred_dock_id = Some(center);
                }
                world
                    .update_support_states(&[truck, center], 1.0 / 30.0)
                    .unwrap();
                assert_eq!(world.host_object(truck).unwrap().work.supply.drawable_boxes, 0);
                let owner = world.get_player(DOCK_OWNER).unwrap();
                assert_eq!(owner.resources.supplies, cash);
                assert_eq!(owner.statistics.money_earned(), cash);
                let events = world.take_supply_dropoff_events();
                assert_eq!(events.len(), 1);
                assert_eq!(events[0].carried_amount, cash);
            }

            std::fs::remove_file(custom_dir.path().join("Solo.ini")).unwrap();
            for (path, boxes) in [(custom_map, 4), (stock_map, 3)] {
                assert!(custom.load_map(path));
                let warehouse = custom
                    .create_object("FiniteWarehouse", Team::Neutral, Vec3::ZERO)
                    .unwrap();
                assert!(custom.set_host_object_name(warehouse, "PriceDepot"));
                custom.initialize_receiving_named_cache_for_fixture();
                assert!(custom.apply_warehouse_set_value("PriceDepot", 151));
                assert_eq!(
                    custom.host_object(warehouse).unwrap().work.supply.drawable_boxes,
                    boxes
                );
            }
            assert_eq!(stock.get_player(DOCK_OWNER).unwrap().resources.supplies, 75);
        },
    );
}

#[test]
fn supply_center_deposits_credit_center_owner_and_reject_allies() {
    use crate::game_logic::SupplyTruckState;

    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.resources.supplies = 100;
    usa.alliance_team = 1;
    logic.add_player(usa);
    let mut china = Player::new(1, Team::China, "China", false);
    china.resources.supplies = 50;
    china.alliance_team = 1;
    logic.add_player(china);

    // Authored before the first Object (ThingFactory owns every definition).
    // The center's dock ring is its authored geometry (DockUpdate.cpp approach
    // positions sit on the bounding circle), not a default selection radius.
    logic
        .admit_object_ini_sources([(
            "SupplyDepositFixture.ini".into(),
            supply_deposit_fixture_ini("AmericaVehicleChinook", "ChinaSupplyCenter", 100, None),
        )])
        .expect("authored supply deposit fixture");

    // C++ ActionManager::canTransferSuppliesAt (ActionManager.cpp:224-230):
    // a supply center must be controlled by the SAME player as the docking
    // truck ("not merely an ally... otherwise you may find yourself funding
    // your allies. ick.").  An allied center is not a legal deposit target,
    // so no dock, no credit, and the cargo stays aboard.
    let ally_center_id = logic
        .create_object_for_player("ChinaSupplyCenter", 1, Vec3::ZERO)
        .expect("ally center");
    let allied_collector_id = logic
        .create_object_for_player("AmericaVehicleChinook", 0, Vec3::new(1.0, 0.0, 0.0))
        .expect("allied collector");
    {
        let collector = logic
            .host_object_mut(allied_collector_id)
            .expect("collector mut");
        collector.set_carried_supply_boxes(1);
        collector.set_ai_state(
            AIState::ReturningResources,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.work.supply.truck_state = SupplyTruckState::DockingCenter;
        collector.work.supply.next_dock_action_frame = 0;
        collector.work.supply.preferred_dock_id = Some(ally_center_id);
    }

    let _ = logic.update_support_states(&[allied_collector_id, ally_center_id], 1.0 / 30.0);

    assert_eq!(
        logic.get_player(1).expect("china").resources.supplies,
        50,
        "allied center must not accept a foreign collector's deposit"
    );
    assert_eq!(
        logic.get_player(0).expect("usa").resources.supplies,
        100,
        "no allied cross-credit may mint or move cash"
    );
    let allied_collector = logic
        .host_object(allied_collector_id)
        .expect("allied collector after rejected dock");
    assert_eq!(
        allied_collector.carried_supply_boxes(), 1,
        "rejected dock must keep the cargo aboard"
    );
    assert!(logic.take_supply_dropoff_events().is_empty());

    // C++ SupplyCenterDockUpdate::action (SupplyCenterDockUpdate.cpp:494-530)
    // credits the CENTER's controlling player and its ScoreKeeper.  Because
    // ActionManager.cpp:229 restricts legal center docks to the same player,
    // that credit path is exercised with China docking at its own center.
    let own_center_id = logic
        .create_object_for_player("ChinaSupplyCenter", 1, Vec3::new(8.0, 0.0, 0.0))
        .expect("own center");
    // Dock approach: the collector must sit on the dock's approach
    // ring to claim it in one tick — goal = dock + dir * (radius * 0.5);
    // authored GeometryMajorRadius 25 → 12.5 east of the center at (8, 0, 0).
    let own_collector_id = logic
        .create_object_for_player("AmericaVehicleChinook", 1, Vec3::new(20.5, 0.0, 0.0))
        .expect("china collector");
    {
        let collector = logic
            .host_object_mut(own_collector_id)
            .expect("collector mut");
        collector.set_carried_supply_boxes(1);
        collector.set_ai_state(
            AIState::ReturningResources,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.work.supply.truck_state = SupplyTruckState::DockingCenter;
        collector.work.supply.next_dock_action_frame = 0;
        collector.work.supply.preferred_dock_id = Some(own_center_id);
    }

    let _ = logic.update_support_states(&[own_collector_id, own_center_id], 1.0 / 30.0);

    assert_eq!(
        logic.get_player(1).expect("china").resources.supplies,
        150,
        "C++ SupplyCenterDockUpdate deposits to the center owner"
    );
    assert_eq!(
        logic
            .get_player(1)
            .expect("china")
            .statistics
            .money_earned(),
        100,
        "C++ ScoreKeeper::addMoneyEarned must count the drop-off"
    );
    assert_eq!(
        logic.get_player(0).expect("usa").statistics.money_earned(),
        0,
        "allied collector owner must not score the center's deposit"
    );
    let collector = logic
        .host_object(own_collector_id)
        .expect("collector after drop");
    assert_eq!(
        collector.work.supply.drawable_boxes, 0,
        "C++ loseOneBox must clear collector crate count on drop-off"
    );
    assert!(
        !crate::game_logic::host_supply_gather::collector_carrying_from_boxes(
            collector.work.supply.drawable_boxes
        )
    );
}

#[test]
fn chinook_unloads_over_offset_waiting_point_and_flies_another_trip() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "chinook_unloads_over_offset_waiting_point_and_flies_another_trip",
        || {
            use generals_sim::docking::DockApproachQueue;
            let mut world = GameLogic::new();
            world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
            let mut locos = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
            locos
                .apply_source(
                    "Locomotor SupplyFlight
                   Surfaces = AIR
                   Speed = 150
                   TurnRate = 180
                   Acceleration = 60
                   Braking = 100
                   Lift = 120
                   PreferredHeight = 100
                   AllowAirborneMotiveForce = Yes
                   ZAxisBehavior = SURFACE_RELATIVE_HEIGHT
                   Appearance = HOVER
                 End",
                )
                .unwrap();
            world.admit_locomotor_definitions(locos).unwrap();
            let ini = supply_deposit_fixture_ini(
                "AmericaVehicleChinook",
                "AirCenter",
                100,
                Some("AirWarehouse"),
            )
            .replacen(
                "KindOf = HARVESTER",
                "KindOf = HARVESTER VEHICLE AIRCRAFT TRANSPORT
              Locomotor = SET_NORMAL SupplyFlight
              Geometry = BOX
              GeometryMajorRadius = 20
              GeometryMinorRadius = 6
              GeometryHeight = 12",
                1,
            )
            .replace("SupplyTruckAIUpdate", "ChinookAIUpdate")
            .replace("GeometryMajorRadius = 25.0", "GeometryMajorRadius = 63.0")
            .replace(
                "KindOf = SUPPLY_SOURCE",
                "KindOf = SUPPLY_SOURCE
              Geometry = CYLINDER
              GeometryMajorRadius = 32",
            )
            .replace(
                "SupplyCenterActionDelay = 0",
                "SupplyCenterActionDelay = 2900",
            )
            .replace(
                "SupplyWarehouseActionDelay = 0",
                "SupplyWarehouseActionDelay = 1200",
            );
            world
                .admit_object_ini_sources([("supply-flight.ini".into(), ini)])
                .unwrap();
            world.add_player(Player::new(0, Team::USA, "Owner", true));
            let pad = Vec3::new(100., 0., 200.);
            let pile = Vec3::new(370., 0., 183.);
            let center = world.create_object_for_player("AirCenter", 0, pad).unwrap();
            let warehouse = world
                .create_object("AirWarehouse", Team::Neutral, pile)
                .unwrap();
            world
                .host_object_mut(warehouse)
                .unwrap()
                .set_warehouse_boxes(20);
            let chinook = world
                .create_object_for_player("AmericaVehicleChinook", 0, pile + Vec3::Y * 100.)
                .unwrap();
            // Native renders provide the model's DockWaiting01, outside the
            // building footprint. Use the same cached world-space pose here.
            let mut queue = DockApproachQueue::new(9);
            queue.set_waiting_bones(vec![pad + Vec3::new(68., 0.6, -17.)]);
            world.restore_host_dock_approach_queues(vec![(center, queue)]);
            world
                .update_owned_partition_with_effects(&mut Default::default())
                .unwrap();
            assert!(world.unit_command_dock_at_supply_warehouse(chinook, warehouse));
            let mut trips = 0;
            for _ in 0..1800 {
                world.update_with_dt(1.0 / 30.0);
                for payment in world.take_supply_dropoff_events() {
                    let unit = world.host_object(chinook).unwrap();
                    assert_eq!(payment.carrier_id, chinook);
                    assert_eq!(payment.carried_amount, 4 * world.supply_box_value() as u32);
                    assert!(unit.get_position().y > 75.);
                    assert_eq!(unit.carried_supply_boxes(), 0);
                    assert_eq!(unit.work.supply.drawable_boxes, 0);
                    trips += 1;
                }
                if trips == 2 {
                    break;
                }
            }
            let unit = world.host_object(chinook).unwrap();
            assert_eq!(
                trips,
                2,
                "at {:?}, {:?}/{:?}, cargo {}, goal {:?}",
                unit.get_position(),
                unit.ai_state(),
                unit.work.supply.truck_state,
                unit.carried_supply_boxes(),
                unit.motion.navigation.requested_destination
            );
            assert_eq!(world.host_object(warehouse).unwrap().warehouse_boxes(), 12);
        },
    );
}

#[test]
fn loss_of_a_warehouse_mid_load_still_delivers_the_partial_cargo() {
    let mut world = GameLogic::new();
    let fixture = supply_deposit_fixture_ini("Carrier", "Depot", 100, Some("Pile"));
    world
        .admit_object_ini_sources([("lost-pile.ini".into(), fixture)])
        .unwrap();
    world.add_player(Player::new(0, Team::USA, "Collector", true));
    let center = world
        .create_object_for_player("Depot", 0, Vec3::ZERO)
        .unwrap();
    let site = Vec3::X * 12.5;
    let source = world.create_object("Pile", Team::Neutral, site).unwrap();
    world
        .host_object_mut(source)
        .unwrap()
        .set_warehouse_boxes(20);
    let carrier = world.create_object_for_player("Carrier", 0, site).unwrap();
    assert!(world.unit_command_dock_at_supply_warehouse(carrier, source));
    for _ in 0..2 {
        world.update_support_states(&[carrier], 1. / 30.).unwrap();
    }
    assert_eq!(
        world.host_object(carrier).unwrap().carried_supply_boxes(),
        1
    );
    world.finish_direct_object_removal(source);
    assert_eq!(world.host_object(carrier).unwrap().targeting.target, None);
    for _ in 0..3 {
        world
            .update_support_states(&[carrier, center], 1. / 30.)
            .unwrap();
    }
    let payments = world.take_supply_dropoff_events();
    assert_eq!(payments.len(), 1);
    assert_eq!(payments[0].carried_amount, world.supply_box_value() as u32);
    assert_eq!(
        world.host_object(carrier).unwrap().carried_supply_boxes(),
        0
    );
}
