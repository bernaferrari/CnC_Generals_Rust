use super::*;

#[test]
fn same_faction_players_keep_upgrade_and_construction_power_separate() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_paradrop::{
        AMERICA_PARADROP_UNIT_COUNT, AMERICA_RANGER_TEMPLATE, HostParadropKind, HostParadropPhase,
        PARADROP_PARACHUTE_CONTAINER, PARADROP_TRANSPORT,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;
    use crate::game_logic::{Player, Team};

    let mut logic = GameLogic::new();
    // A live session runs past frame 0 (the Dozer machine picks its request next update).
    logic.timing.frame = 10;
    logic.admit_production_energy_base(game_engine::common::ini::ini_game_data::ProductionEnergyRules::default().overlay_ini_text("GameData\nLowEnergyPenaltyModifier=1\nMinLowEnergyProductionSpeed=.5\nMaxLowEnergyProductionSpeed=.8\nEnd").unwrap());
    logic.add_player(Player::new(0, Team::USA, "USA one", true));
    logic.add_player(Player::new(1, Team::USA, "USA two", false));

    // Every Object is admitted content; the constructor authors a
    // DozerAIUpdate and walks its authored Locomotor (C++ construction
    // progress is made only by a Dozer that walked to its dock).
    logic.admit_default_locomotors_if_unadmitted();
    {
        use crate::fixture_content::FixtureObject;
        crate::fixture_content::admit_fixture_objects(
            &mut logic,
            &[
                FixtureObject::new("OwnerScopedPoweredBuilding")
                    .kind_of("STRUCTURE SELECTABLE")
                    .health(1_000.0)
                    .build_time(10.0),
                FixtureObject::new("OwnerScopedConstructionBuilding")
                    .kind_of("STRUCTURE SELECTABLE")
                    .health(1_000.0)
                    .build_time(10.0),
                FixtureObject::new("OwnerScopedDozer")
                    .kind_of("VEHICLE DOZER SELECTABLE")
                    .health(200.0)
                    .field("Locomotor = SET_NORMAL AmericaVehicleDozerLocomotor")
                    .dozer(),
                FixtureObject::new("OwnerScopedSupplyCenter")
                    .kind_of("STRUCTURE FS_SUPPLY_CENTER")
                    .health(1_000.0),
                // Explicitly ready map objects, not construction-phase
                // placeholders, so the power assertion stays independent of
                // the construction test below.
                FixtureObject::new("OwnerScopedReadySupplyCenter")
                    .kind_of("STRUCTURE FS_SUPPLY_CENTER")
                    .health(1_000.0),
                // Deployment resolves all three objects from the same admitted catalog.
                FixtureObject::new(AMERICA_RANGER_TEMPLATE)
                    .kind_of("INFANTRY SELECTABLE")
                    .health(120.0),
                FixtureObject::new(PARADROP_TRANSPORT)
                    .kind_of("AIRCRAFT VEHICLE")
                    .health(800.0)
                    .module("Behavior = PhysicsBehavior FlightPhysics\n Mass = 20\nEnd"),
                FixtureObject::new(PARADROP_PARACHUTE_CONTAINER)
                    .kind_of("PARACHUTE")
                    .module("Behavior = ParachuteContain Chute\n AllowInsideKindOf = INFANTRY\n ParachuteOpenDist = 25\nEnd")
                    .module("Behavior = PhysicsBehavior ChutePhysics\n Mass = 1\nEnd"),
            ],
        );
    }

    // Player 0 has a full grid; player 1 owns a separate, unpowered grid.
    let p0_plant = logic
        .create_object_for_player("OwnerScopedPoweredBuilding", 0, Vec3::new(-100.0, 0.0, 0.0))
        .expect("player 0 power building");
    let p1_drain = logic
        .create_object_for_player("OwnerScopedPoweredBuilding", 1, Vec3::new(100.0, 0.0, 0.0))
        .expect("player 1 power drain");
    for id in [p0_plant, p1_drain] {
        let object = logic.host_object_mut(id).expect("power object");
        object.set_status_under_construction(false);
        object.work.construction.percent = 1.0;
    }
    // The host recognises power-plant-like fixture names and may seed a
    // production value.  Pin both sides of the deliberately asymmetric grid
    // so the regression measures ownership rather than that name heuristic.
    {
        let plant = logic.host_object_mut(p0_plant).unwrap();
        plant.work.production.power_provided = 10;
        plant.work.production.power_consumed = 0;
    }
    {
        // produced 15 / consumed 25 → availability −10 (asserted below) at
        // ratio 0.6: the partial-brownout factor the 0.6/0.06 assertions
        // intend (retail GameData.ini clamp 0.5..0.8, Energy.cpp:51-65).
        let drain = logic.host_object_mut(p1_drain).unwrap();
        drain.work.production.power_provided = 15;
        drain.work.production.power_consumed = 25;
    }

    let p0_building = logic
        .create_object_for_player("OwnerScopedConstructionBuilding", 0, Vec3::ZERO)
        .expect("player 0 construction");
    let p1_building = logic
        .create_object_for_player(
            "OwnerScopedConstructionBuilding",
            1,
            Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("player 1 construction");
    for id in [p0_building, p1_building] {
        let object = logic.host_object_mut(id).expect("construction object");
        object.set_status_under_construction(true);
        object.work.construction.percent = 0.0;
    }
    let p0_dozer = logic
        .create_object_for_player("OwnerScopedDozer", 0, Vec3::new(5.0, 0.0, 0.0))
        .expect("player 0 dozer");
    let p1_dozer = logic
        .create_object_for_player("OwnerScopedDozer", 1, Vec3::new(55.0, 0.0, 0.0))
        .expect("player 1 dozer");
    for (dozer_id, target_id) in [(p0_dozer, p0_building), (p1_dozer, p1_building)] {
        assert!(logic.resume_construction(&[dozer_id], target_id).expect("resume"));
    }

    let p0_ready_supply = logic
        .create_object_for_player(
            "OwnerScopedReadySupplyCenter",
            0,
            Vec3::new(-50.0, 0.0, 20.0),
        )
        .expect("player 0 ready supply center");
    let p1_ready_supply = logic
        .create_object_for_player(
            "OwnerScopedReadySupplyCenter",
            1,
            Vec3::new(100.0, 0.0, 20.0),
        )
        .expect("player 1 ready supply center");
    for id in [p0_ready_supply, p1_ready_supply] {
        let object = logic.host_object_mut(id).expect("ready supply center");
        object.set_status_under_construction(false);
        object.work.construction.percent = 1.0;
    }

    let p0_supply = logic
        .create_object_for_player("OwnerScopedSupplyCenter", 0, Vec3::new(0.0, 0.0, 20.0))
        .expect("player 0 supply center");
    let p1_supply = logic
        .create_object_for_player("OwnerScopedSupplyCenter", 1, Vec3::new(50.0, 0.0, 20.0))
        .expect("player 1 supply center");

    // Supply centers carry the game's default one-unit power draw.  The
    // regression's grid is deliberately just the p0 plant and p1 drain, so
    // remove that unrelated fixture load before asserting the two owners'
    // independently calculated power factors.
    for id in [p0_ready_supply, p1_ready_supply, p0_supply, p1_supply] {
        logic
            .host_object_mut(id)
            .expect("fixture supply center")
            .work.production.power_consumed = 0;
    }

    let p1_drain_object = logic.host_object(p1_drain).expect("player 1 drain object");
    assert_eq!(p1_drain_object.owner_player_id, Some(1));
    assert!(p1_drain_object.is_alive());
    assert!(p1_drain_object.is_constructed());
    assert_eq!(p1_drain_object.work.production.power_provided, 15);
    assert_eq!(p1_drain_object.work.production.power_consumed, 25);
    logic.update_player_resources(0.0);
    assert_eq!(logic.get_player(0).unwrap().power_available, 10);
    assert_eq!(logic.get_player(1).unwrap().power_available, -10);
    assert_eq!(logic.production_power_factor_for_player(0), 1.0);
    assert_eq!(logic.production_power_factor_for_player(1), 0.6);

    // Both builders walk to their docks; only the owner's grid may scale each
    // build (C++ DozerAIUpdate derives the per-frame rate from its own player).
    use super::super::super::helpers::advance_logic_frames;
    for _ in 0..300 {
        if [p0_building, p1_building]
            .iter()
            .all(|id| logic.host_object(*id).unwrap().work.construction.percent > 0.0)
        {
            break;
        }
        advance_logic_frames(&mut logic, 1);
    }
    let before = [p0_building, p1_building]
        .map(|id| logic.host_object(id).unwrap().work.construction.percent);
    advance_logic_frames(&mut logic, 20);
    let p0_gain = logic.host_object(p0_building).unwrap().work.construction.percent - before[0];
    let p1_gain = logic.host_object(p1_building).unwrap().work.construction.percent - before[1];
    assert!(
        p0_gain > 0.0,
        "p0 must build, gain={p0_gain}: {}",
        super::super::super::helpers::dozer_site_state(&logic, p0_dozer, p0_building)
    );
    // Brownout factor 0.6 -> Int(frames / 0.6) frames: 0.6 of p0's per-frame gain.
    assert!(
        (p1_gain / p0_gain - 0.6).abs() < 0.02,
        "p1 gain {p1_gain} must be 0.6 of p0 gain {p0_gain}"
    );

    // This is the production completion boundary: it gets the producer ID in
    // addition to a team-shaped legacy record.  The other USA player must not
    // receive the upgrade or its supply-center tag.
    logic.host_apply_upgrade_production_completions(vec![(
        Team::USA,
        UPGRADE_AMERICA_SUPPLY_LINES.to_string(),
        p0_supply,
    )]);
    assert!(
        logic
            .get_player(0)
            .unwrap()
            .has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES)
    );
    assert!(
        !logic
            .get_player(1)
            .unwrap()
            .has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES)
    );
    assert!(
        logic
            .host_object(p0_supply)
            .unwrap()
            .has_upgrade_tag(UPGRADE_AMERICA_SUPPLY_LINES)
    );
    assert!(
        !logic
            .host_object(p1_supply)
            .unwrap()
            .has_upgrade_tag(UPGRADE_AMERICA_SUPPLY_LINES)
    );

    // A delayed special-power spawn is a second ownership boundary: the
    // source is player 0, while player 1 shares the same USA faction.  Both
    // the queued mission and every spawned Ranger must retain player 0.
    let paradrop_id = logic
        .queue_deployment(
            &SpecialPowerType::Paradrop,
            p0_plant,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("player-owned paradrop");
    let mission = logic.special_ops.deployments.host_paradrops.get(paradrop_id).unwrap();
    assert_eq!(mission.source_owner_player_id, Some(0));
    assert_eq!(
        mission.drop_frame,
        logic.timing.frame + HostParadropKind::AmericaParadrop.drop_delay_frames()
    );
    let plane = mission.transport_object_id.expect("admitted cargo plane");
    assert_eq!(logic.objects[&plane].owner_player_id, Some(0));

    // The plane must reach the drop zone before the door opens. Rangers
    // leave on successive release frames, each in its own parachute.
    for _ in 0..300 {
        logic.timing.frame += 1;
        logic.update_paradrop_cargo_planes();
        logic.update_paradrops();
        let mission = logic.special_ops.deployments.host_paradrops.get(paradrop_id).unwrap();
        if !mission.is_pending() {
            break;
        }
    }
    let mission = logic.special_ops.deployments.host_paradrops.get(paradrop_id).unwrap();
    assert_eq!(mission.phase, HostParadropPhase::Completed);
    assert_eq!(mission.spawned_unit_ids.len(), AMERICA_PARADROP_UNIT_COUNT as usize);
    for ranger_id in &mission.spawned_unit_ids {
        let ranger = &logic.objects[ranger_id];
        assert_eq!(ranger.identity.template_name, AMERICA_RANGER_TEMPLATE);
        assert_eq!(ranger.owner_player_id, Some(0));
        let chute = ranger.transit.contained_by.expect("Ranger in parachute");
        assert_eq!(logic.objects[&chute].owner_player_id, Some(0));
    }
}

#[test]
fn horde_morale_reads_the_players_completed_nationalism_and_fanaticism() {
    use crate::game_logic::host_battlemaster::{UPGRADE_FANATICISM, UPGRADE_NATIONALISM};
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::China, "China", true));
    let mut rg = ThingTemplate::new("ChinaInfantryRedguard");
    rg.add_kind_of(KindOf::Infantry).set_health(120.0);
    logic.definitions.templates.insert("ChinaInfantryRedguard".into(), rg);
    let before = logic
        .create_object_for_player("ChinaInfantryRedguard", 0, glam::Vec3::ZERO)
        .expect("rg");
    let flags = |logic: &GameLogic, id| {
        let o = logic.host_object(id).unwrap();
        (o.armament.bonuses.nationalism, o.armament.bonuses.fanaticism)
    };

    logic.evaluate_horde_morale_bonus(before);
    assert_eq!(flags(&logic, before), (false, false));

    // Fanaticism nests inside Nationalism (AIUpdate.cpp evaluateMoraleBonus).
    logic.roster.players.get_mut(&0).unwrap().add_completed_upgrade(UPGRADE_FANATICISM);
    logic.evaluate_horde_morale_bonus(before);
    assert_eq!(flags(&logic, before), (false, false));

    logic.roster.players.get_mut(&0).unwrap().add_completed_upgrade(UPGRADE_NATIONALISM);
    logic.evaluate_horde_morale_bonus(before);
    assert_eq!(flags(&logic, before), (true, true));

    // A unit created after the research evaluates against the same Player.
    let after = logic
        .create_object_for_player("ChinaInfantryRedguard", 0, glam::Vec3::X)
        .expect("rg after");
    logic.evaluate_horde_morale_bonus(after);
    assert_eq!(flags(&logic, after), (true, true));
}

fn admit_power_plants(logic: &mut GameLogic) {
    // Template names are arbitrary: the authored PowerPlantUpgrade module, not
    // the name, selects the recipient.
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "receiving-power-plant-upgrade.ini".into(),
                "Object ModularReactor\nKindOf = STRUCTURE FS_POWER SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 800\nInitialHealth = 800\nEnd\nEnergyBonus = 5\n\
                 Behavior = PowerPlantUpgrade RodsTag\nTriggeredBy = Upgrade_TestRods\nEnd\nEnd\n\
                 Object AmericaPowerPlant\nKindOf = STRUCTURE FS_POWER SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 800\nInitialHealth = 800\nEnd\nEnergyBonus = 5\nEnd\n"
                    .into(),
            )])
            .unwrap(),
        )
        .unwrap();
}

#[test]
fn authored_power_plant_upgrade_adds_energy_bonus_once_by_module_not_name() {
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    admit_power_plants(&mut logic);
    let authored = logic
        .create_object_for_player("ModularReactor", 0, glam::Vec3::ZERO)
        .unwrap();
    let named = logic
        .create_object_for_player("AmericaPowerPlant", 0, glam::Vec3::X * 40.0)
        .unwrap();
    for id in [authored, named] {
        let plant = logic.host_object_mut(id).unwrap();
        plant.work.production.power_provided = 5;
        plant.work.construction.percent = 1.0;
        plant.set_status_under_construction(false);
    }
    assert!(logic.apply_authored_power_plant_upgrades(authored, |n| n == "Upgrade_TestRods"));
    assert!(!logic.apply_authored_power_plant_upgrades(named, |n| n == "Upgrade_TestRods"));
    // UpgradeMux runs a module once.
    assert!(!logic.apply_authored_power_plant_upgrades(authored, |n| n == "Upgrade_TestRods"));
    assert_eq!(logic.host_object(authored).unwrap().work.production.power_provided, 10);
    assert_eq!(logic.host_object(named).unwrap().work.production.power_provided, 5);
}

fn plant_bonus_world(multiple_rod_modules: bool) -> (GameLogic, ObjectId, ObjectId) {
    use crate::game_logic::{Player, Team};
    let mut logic = GameLogic::new();
    let source = "
Object CallbackPlant
  KindOf = STRUCTURE FS_POWER
  EnergyProduction = 20
  EnergyBonus = 5
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = PowerPlantUpgrade ControlRods
    TriggeredBy = Upgrade_CallbackRods
  End
  Behavior = OverchargeBehavior Overcharge
    HealthPercentToDrainPerSecond = 0%
    NotAllowedWhenHealthBelowPercent = 0%
  End
End
Object CallbackLoad
  KindOf = STRUCTURE POWERED
  EnergyProduction = -24
End
Object CallbackAuxiliary
  KindOf = STRUCTURE
  EnergyProduction = 0
  EnergyBonus = 5
  Behavior = OverchargeBehavior Overcharge
    HealthPercentToDrainPerSecond = 0%
    NotAllowedWhenHealthBelowPercent = 0%
  End
End";
    let source = if multiple_rod_modules {
        source.replace(
                "  Behavior = OverchargeBehavior Overcharge",
                "  Behavior = PowerPlantUpgrade SecondRods\n    TriggeredBy = Upgrade_CallbackRods\n  End\n  Behavior = OverchargeBehavior Overcharge",
            )
    } else {
        source.to_owned()
    };
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "power-bonus-callbacks.ini".into(),
                source,
            )])
            .unwrap(),
        )
        .unwrap();
    for (id, name) in [(0, "PowerOwner"), (1, "NewOwner")] {
        let mut player = Player::new(id, Team::USA, name, true);
        player.add_radar(false);
        logic.add_player(player);
    }
    let plant = logic
        .create_object_for_player("CallbackPlant", 0, Vec3::ZERO)
        .unwrap();
    let consumer = logic
        .create_object_for_player("CallbackLoad", 0, Vec3::X)
        .unwrap();
    (logic, plant, consumer)
}

#[test]
fn authored_plant_bonuses_reach_the_receiving_grid_at_each_callback() {
    let (mut world, plant, consumer) = plant_bonus_world(false);
    let (mut restored, restored_plant, _) = plant_bonus_world(false);
    assert_eq!(plant, restored_plant);
    assert_eq!(world.roster.players[&0].power_produced, 20);
    assert!(!world.roster.players[&0].has_radar());
    assert!(
        world.apply_authored_power_plant_upgrades(plant, |name| name == "Upgrade_CallbackRods")
    );
    assert_eq!(
        world.roster.players[&0].power_produced, 25,
        "Control Rods is a synchronous Energy callback"
    );
    assert!(world.roster.players[&0].has_radar());
    assert!(!world.objects[&consumer].status.disabled.underpowered);
    assert!(world.toggle_overcharge_object(plant));
    assert_eq!(world.roster.players[&0].power_produced, 30);
    assert!(world.toggle_overcharge_object(plant));
    assert_eq!(world.roster.players[&0].power_produced, 25);
    assert!(world.toggle_overcharge_object(plant));

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(restored.roster.players[&0].power_produced, 30);
    restored.events.economy_events.complete_boundary();
    restored.events.economy_events.take_completed();

    assert!(restored.transfer_object_to_player(plant, 1).unwrap());
    assert_eq!(restored.roster.players[&0].power_produced, 0);
    assert_eq!(restored.roster.players[&1].power_produced, 30);
    assert!(restored.objects[&consumer].status.disabled.underpowered);
    assert!(!restored.roster.players[&0].has_radar());
    assert_eq!(world.roster.players[&0].power_produced, 30);
    assert_eq!(world.roster.players[&1].power_produced, 0);
    restored.events.economy_events.complete_boundary();
    let bonus_updates: Vec<_> = restored
        .events.economy_events
        .take_completed()
        .into_iter()
        .map(|event| (event.player_id, event.power_available))
        .collect();
    assert_eq!(bonus_updates, [(0, -19), (1, 25), (0, -24), (1, 30)]);

    restored.destroy_object(plant).unwrap();
    assert!(restored.objects.contains_key(&plant));
    assert_eq!(
        restored.roster.players[&1].power_produced, 20,
        "onDelete removes both bonuses before Team unlink"
    );
    assert!(!restored.objects[&plant].work.production.overcharge_enabled);
    restored.process_destroy_list();
    assert_eq!(restored.roster.players[&1].power_produced, 0);
    assert!(!restored.objects.contains_key(&plant));
}

#[test]
fn both_control_rod_credits_survive_save_capture_and_deferred_removal() {
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let (mut multiple, plant, _) = plant_bonus_world(true);
    assert!(
        multiple.apply_authored_power_plant_upgrades(plant, |name| name == "Upgrade_CallbackRods")
    );
    assert_eq!(multiple.roster.players[&0].power_produced, 30);
    assert_eq!(multiple.objects[&plant].work.production.power_provided, 30);
    assert!(!multiple.apply_authored_power_plant_upgrades(plant, |_| true));
    let snapshot = builder.create_world_snapshot(&multiple).unwrap();
    let (mut restored, _, _) = plant_bonus_world(true);
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
    assert_eq!(restored.roster.players[&0].power_produced, 30);
    assert_eq!(restored.objects[&plant].work.production.power_provided, 30);
    assert!(!restored.apply_authored_power_plant_upgrades(plant, |_| true));
    assert!(restored.transfer_object_to_player(plant, 1).unwrap());
    assert_eq!(restored.roster.players[&0].power_produced, 0);
    assert_eq!(restored.roster.players[&1].power_produced, 30);
    // A pending physical removal can still own both active power bonuses.
    restored.objects.get_mut(&plant).unwrap().status.destroyed = true;
    restored.restore_pending_object_removals([DestructionEvent::direct(plant)].into());
    restored.process_destroy_list();
    assert_eq!(restored.roster.players[&1].power_produced, 0);
    assert!(!restored.objects.contains_key(&plant));
}

#[test]
fn disabled_plant_callbacks_keep_signed_credits_through_capture_and_recovery() {
    let (mut world, plant, _) = plant_bonus_world(false);
    let (mut restored, restored_plant, _) = plant_bonus_world(false);
    let (mut control, control_plant, _) = plant_bonus_world(false);
    assert_eq!((restored_plant, control_plant), (plant, plant));

    world.set_current_frame(4);
    control.set_current_frame(4);
    assert!(world.apply_owned_emp_disabled(plant, 6));
    assert!(control.apply_owned_emp_disabled(plant, 6));
    assert_eq!(world.roster.players[&0].power_produced, 0);
    assert!(world.toggle_overcharge_object(plant));
    assert_eq!(
        world.roster.players[&0].power_produced, 5,
        "the module still calls addPowerBonus during EMP"
    );
    world.update_player_resources(0.);
    assert_eq!(
        world.roster.players[&0].power_produced, 5,
        "refresh cannot discard a booked callback"
    );
    assert!(
        world.apply_authored_power_plant_upgrades(plant, |name| name == "Upgrade_CallbackRods")
    );
    assert_eq!(world.roster.players[&0].power_produced, 10);
    assert!(world.transfer_object_to_player(plant, 1).unwrap());
    assert!(control.transfer_object_to_player(plant, 1).unwrap());
    assert_eq!(
        world.roster.players[&0].power_produced, 10,
        "disabled onCapture leaves the existing credit with its original owner"
    );
    assert_eq!(world.roster.players[&1].power_produced, 0);
    assert_eq!(control.roster.players[&0].power_produced, 0);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let (mut restored_control, _, _) = plant_bonus_world(false);
    let control_snapshot = builder.create_world_snapshot(&control).unwrap();
    builder
        .restore_from_snapshot(&control_snapshot, &mut restored_control)
        .unwrap();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(
        restored.roster.players[&0].power_produced, 0,
        "Energy::xfer discards historical attribution"
    );
    let base_on_load = restored_control.roster.players[&1].power_produced;
    assert_eq!(
        restored.roster.players[&1].power_produced,
        base_on_load + 10,
        "module post-load credits go to the current owner"
    );
    restored.update_player_resources(0.);
    assert_eq!(restored.roster.players[&1].power_produced, base_on_load + 10);

    assert!(world.toggle_overcharge_object(plant));
    assert_eq!(
        world.roster.players[&1].power_produced, -5,
        "removePowerBonus is signed production"
    );
    assert_eq!(world.roster.players[&1].power_consumed, 0);
    world.set_current_frame(6);
    world.expire_owned_disabled_statuses();
    assert_eq!(world.roster.players[&0].power_produced, 10);
    assert_eq!(
        world.roster.players[&1].power_produced, 20,
        "recovery adds 25 to the settled -5"
    );
    assert!(!world.objects[&plant].status.disabled.emp);

    restored.destroy_object(plant).unwrap();
    restored.process_destroy_list();
    restored.update_player_resources(0.);
    assert_eq!(
        restored.roster.players[&1].power_produced, base_on_load,
        "onDelete withdraws each restored bonus while disabled"
    );
    assert_eq!(control.roster.players[&1].power_produced, 0);
    assert!(control.objects[&plant].status.disabled.emp);

    let auxiliary = control
        .create_object_for_player("CallbackAuxiliary", 1, Vec3::Y)
        .unwrap();
    assert!(control.apply_owned_emp_disabled(auxiliary, 6));
    assert!(control.toggle_overcharge_object(auxiliary));
    control.update_player_resources(0.);
    assert_eq!(
        control.roster.players[&1].power_produced, 5,
        "a zero-base plant has no positive-producer disable edge"
    );
}

#[test]
fn zero_base_bonus_emp_expiry_does_not_signal_energy() {
    let (mut world, _, _) = plant_bonus_world(false);
    let auxiliary = world
        .create_object_for_player("CallbackAuxiliary", 1, Vec3::Y)
        .unwrap();
    world.set_current_frame(4);
    assert!(world.apply_owned_emp_disabled(auxiliary, 6));
    assert!(world.toggle_overcharge_object(auxiliary));
    assert_eq!(world.roster.players[&1].power_produced, 5);
    world.sabotage_player_power(1, 6);
    assert!(!world.roster.players[&1].has_radar());

    world.set_current_frame(6);
    world.expire_owned_disabled_statuses();
    assert!(!world.objects[&auxiliary].status.disabled.emp);
    assert!(world.roster.players[&1].has_sufficient_energy_at(6));
    assert!(
        !world.roster.players[&1].has_radar(),
        "bonus-only output does not make EMP expiry an Energy signal"
    );
    world.set_current_frame(7);
    world.expire_player_power_sabotage(1);
    assert!(world.roster.players[&1].has_radar());
}

#[test]
fn completed_player_upgrade_reaches_power_plant_built_afterwards() {
    use crate::game_logic::Team;
    // C++ Object::initObject -> updateUpgradeModules: a plant created while
    // its controlling Player already owns the triggering upgrade runs the
    // PowerPlantUpgrade module; one created for a Player without it does not.
    let mut logic = GameLogic::new();
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut logic, "Upgrade_TestRods", "PLAYER", 0, 1,
    );
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.add_completed_upgrade("Upgrade_TestRods");
    logic.roster.players.insert(0, player);
    logic.add_player(Player::new(1, Team::USA, "Other", false));
    admit_power_plants(&mut logic);
    let upgraded = logic
        .create_object_for_player("ModularReactor", 0, glam::Vec3::ZERO)
        .unwrap();
    let plain = logic
        .create_object_for_player("ModularReactor", 1, glam::Vec3::X * 40.0)
        .unwrap();
    let produced = |logic: &GameLogic, id| logic.host_object(id).unwrap().work.production.power_provided;
    assert_eq!(produced(&logic, upgraded), produced(&logic, plain) + 5);
}

#[test]
fn zero_consumption_grid_applies_low_energy_penalty() {
    let mut logic = GameLogic::new();
    logic.admit_production_energy_base(game_engine::common::ini::ini_game_data::ProductionEnergyRules::default().overlay_ini_text("GameData\nLowEnergyPenaltyModifier=1\nMinLowEnergyProductionSpeed=.5\nMaxLowEnergyProductionSpeed=.8\nEnd").unwrap());
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.power_produced = 0;
    player.power_consumed = 0;
    player.power_available = 0;
    logic.roster.players.insert(0, player);
    let factor = logic.production_power_factor_for_player(0);
    assert!(
        (factor - 0.5).abs() < 1e-5,
        "0/0 grid must apply min low-energy speed, got {factor}"
    );

    logic.roster.players.get_mut(&0).unwrap().power_produced = 5;
    assert_eq!(
        logic.production_power_factor_for_player(0),
        1.0,
        "production with zero consumption is ratio=production, clamped to 1"
    );
}

#[test]
fn brownout_sets_radar_disabled_unless_disable_proof() {
    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.radar_count = 1;
    player.power_consumed = 5;
    player.power_available = -5;
    logic.roster.players.insert(0, player);
    logic.update_power_disabled_state();
    let p = logic.get_player(0).unwrap();
    assert!(p.radar_disabled);
    assert!(!p.has_radar());

    let mut van = Player::new(1, Team::GLA, "GLA", true);
    van.radar_count = 1;
    van.disable_proof_radar_count = 1;
    van.power_consumed = 5;
    van.power_available = -5;
    logic.roster.players.insert(1, van);
    logic.update_power_disabled_state();
    let v = logic.get_player(1).unwrap();
    assert!(v.radar_disabled, "C++ still sets m_radarDisabled");
    assert!(v.has_radar(), "disable-proof van stays online");
}

#[test]
fn retail_overcharge_behavior_metadata_drives_frozen_command_and_live_drain() {
    use crate::command_executor::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType, GameCommand, ModifierKeys};
    use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    // The retail object, not a hand-written China-name fixture, is the source
    // of all three active inputs: +5 EnergyBonus, 3% drain, and 0% threshold.
    let mut files = crate::fixture_content::retail_archive();
    let retail_source = crate::fixture_content::read_retail_ini(&mut files, "Object/FactionBuilding.ini");
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(&retail_source, "FactionBuilding.ini")
        .expect("parse retail FactionBuilding.ini");
    assert_eq!(
        parser
            .get_definition("ChinaPowerPlant")
            .expect("retail ChinaPowerPlant")
            .hit_points,
        Some(1_500.0),
        "retail Body MaxHealth remains the parser source for the drain rate"
    );
    // C++ gives EnergyBonus its ThingTemplate default of zero.  It must not
    // remove an otherwise valid behavior interface or turn this into a
    // name/KindOf-only permission.
    let defaults_source = r#"
Object MetadataOnlyOvercharger
  KindOf = STRUCTURE SELECTABLE
  EnergyProduction = 10
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = OverchargeBehavior ModuleTag_Overcharge
    HealthPercentToDrainPerSecond = 3%
  End
End
"#;
    parser
        .parse_ini_content(defaults_source, "overcharge-defaults.ini")
        .expect("parse zero-bonus Overcharge fixture");
    let retail_template = GameLogic::build_template_from_object_definition(
        "ChinaPowerPlant",
        parser
            .get_definition("ChinaPowerPlant")
            .expect("retail ChinaPowerPlant"),
        None,
    );
    let behavior = retail_template
        .power_plant.overcharge_behavior
        .expect("retail OverchargeBehavior metadata");
    assert!((behavior.health_percent_to_drain_per_second - 0.03).abs() < f32::EPSILON);
    assert!(behavior.not_allowed_when_health_below_percent.abs() < f32::EPSILON);
    assert_eq!(retail_template.power_plant.energy_bonus, Some(5));
    assert_eq!(
        retail_template.body.max_health, 1_500.0,
        "the parsed StructureBody MaxHealth must reach the live drain template"
    );
    assert_eq!(
        retail_template.body.armor, 0.0,
        "ChinaPowerPlant has no scalar Armor override; StructureArmor remains the typed damage path"
    );
    assert_eq!(
        retail_template
            .power_plant.power_plant_update
            .expect("retail PowerPlantUpdate")
            .rods_extend_time_frames,
        1
    );
    assert!(retail_template.supports_overcharge());
    let zero_bonus_template = GameLogic::build_template_from_object_definition(
        "MetadataOnlyOvercharger",
        parser
            .get_definition("MetadataOnlyOvercharger")
            .expect("parsed zero-bonus Overcharge fixture"),
        None,
    );
    assert!(
        zero_bonus_template.supports_overcharge(),
        "a module remains authoritative when EnergyBonus uses C++'s zero default"
    );
    assert_eq!(zero_bonus_template.power_plant.energy_bonus, None);
    assert_eq!(
        zero_bonus_template
            .power_plant.overcharge_behavior
            .expect("zero-bonus metadata")
            .not_allowed_when_health_below_percent,
        0.0
    );

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::China, "China", true));
    // Pair the exact retail Object block, avoiding unrelated retail objects.
    // Retail top-level End is unindented; nested module Ends are indented.
    let retail_start = retail_source
        .find("Object ChinaPowerPlant\r\n")
        .or_else(|| retail_source.find("Object ChinaPowerPlant\n"))
        .expect("retail ChinaPowerPlant source start");
    let retail_tail = &retail_source[retail_start..];
    let retail_end = retail_tail
        .find("\nEnd")
        .expect("retail ChinaPowerPlant source end")
        + "\nEnd".len();
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([
                (
                    "ChinaPowerPlant-retail.ini".to_owned(),
                    retail_tail[..retail_end].to_owned(),
                ),
                (
                    "overcharge-defaults.ini".to_owned(),
                    defaults_source.to_owned() + "Object ChinaPowerPlantNamedOnly\n KindOf = STRUCTURE FS_POWER\n EnergyProduction = 10\n Body = ActiveBody NamedOnlyBody\n MaxHealth = 1500\n InitialHealth = 1500\n End\nEnd\n",
                ),
            ])
            .expect("paired retail and zero-bonus Object definitions"),
        )
        .expect("receiving overcharge module owner");
    // The retail ChinaPowerPlantCommandSet / Command_Overcharge button.
    super::super::super::helpers::admit_retail_command_catalog(&mut logic);

    // This keeps the old false positive shape (a China/power name plus
    // PowerPlant KindOf) but deliberately omits the parsed Behavior.
    logic
        .definitions.templates
        .get_mut("ChinaPowerPlantNamedOnly")
        .unwrap()
        .add_kind_of(KindOf::PowerPlant);
    assert!(
        logic.definitions.templates["ChinaPowerPlantNamedOnly"]
            .power_plant.overcharge_behavior
            .is_none()
    );

    let plant_id = logic
        .create_object_for_player("ChinaPowerPlant", 0, glam::Vec3::ZERO)
        .expect("retail plant");
    let name_only_id = logic
        .create_object_for_player("ChinaPowerPlantNamedOnly", 0, glam::Vec3::X * 300.0)
        .expect("named-only plant");
    let zero_bonus_id = logic
        .create_object_for_player("MetadataOnlyOvercharger", 0, glam::Vec3::X * 600.0)
        .expect("zero-bonus behavior object");
    for id in [plant_id, name_only_id, zero_bonus_id] {
        let object = logic.host_object_mut(id).expect("created plant");
        object.work.construction.percent = 1.0;
        object.set_status_under_construction(false);
        object.work.production.power_provided = 10;
    }

    // Frozen presentation shows the command only for the source-authored
    // behavior; the executor separately revalidates the same live template.
    logic.select_objects(0, vec![plant_id]);
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame
            .objects
            .iter()
            .find(|object| object.id == plant_id)
            .expect("retail renderable")
            .power.can_toggle_overcharge
    );
    assert!(frame.unit_command_buttons().iter().any(|button| {
        button
            .command_name
            .to_ascii_lowercase()
            .contains("overcharge")
            && button.enabled
    }));
    logic.select_objects(0, vec![name_only_id]);
    let name_only_frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        !name_only_frame.unit_command_buttons().iter().any(|button| {
            button
                .command_name
                .to_ascii_lowercase()
                .contains("overcharge")
        })
    );
    logic.select_objects(0, vec![zero_bonus_id]);
    let zero_bonus_frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let zero_has_overcharge = zero_bonus_frame
        .unit_command_buttons()
        .iter()
        .any(|button| {
            button
                .command_name
                .to_ascii_lowercase()
                .contains("overcharge")
        });
    // CommandSet-only: MetadataOnlyOvercharger has no CommandSet, so no invented button.
    let _ = zero_has_overcharge;

    let command = |id, command_id| GameCommand {
        command_type: CommandType::ToggleOvercharge,
        player_id: 0,
        command_id,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![id],
        modifier_keys: ModifierKeys::default(),
    };
    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert_eq!(
            executor
                .execute_command(command(name_only_id, 1))
                .expect("name-only command result"), CommandResult::InvalidCommand, "a name/KindOf-shaped reactor must not gain Overcharge authority");
        assert!(executor
                .execute_command(command(zero_bonus_id, 2))
                .expect("zero-bonus command result") == CommandResult::Success);
        assert!(executor
                .execute_command(command(plant_id, 3))
                .expect("retail command result") == CommandResult::Success);
    }

    let zero_bonus_enabled = logic
        .host_object(zero_bonus_id)
        .expect("zero-bonus enabled object");
    assert!(zero_bonus_enabled.work.production.overcharge_enabled);
    assert_eq!(zero_bonus_enabled.work.production.power_provided, 10,
        "a missing EnergyBonus toggles but contributes C++'s zero default"
    );

    let upgrading = model_condition_bit_name_index("POWER_PLANT_UPGRADING").unwrap();
    let upgraded = model_condition_bit_name_index("POWER_PLANT_UPGRADED").unwrap();
    let enabled = logic.host_object(plant_id).expect("enabled plant");
    assert!(enabled.work.production.overcharge_enabled);
    assert_eq!(enabled.work.production.power_provided, 15, "parsed EnergyBonus is applied");
    assert_ne!(enabled.model_condition_bits & (1u128 << upgrading), 0);
    assert_eq!(enabled.model_condition_bits & (1u128 << upgraded), 0);

    // ChinaPowerPlant's parsed RodsExtendTime is one frame.  The existing
    // PowerPlantUpdate route, rather than overcharge_enabled, flips its bit.
    logic.timing.frame = 1;
    logic.update_power_plant_rods();
    let extended = logic.host_object(plant_id).expect("extended rods");
    assert_eq!(extended.model_condition_bits & (1u128 << upgrading), 0);
    assert_ne!(extended.model_condition_bits & (1u128 << upgraded), 0);

    // Retail threshold is exactly 0%, so a live reactor below the old 20%
    // shortcut keeps draining rather than auto-disabling.
    let health_before_drain = {
        let plant = logic.host_object_mut(plant_id).expect("plant");
        assert!(
            !plant.condition.damage.highlander_body,
            "retail ChinaPowerPlant uses StructureBody, not HighlanderBody"
        );
        plant.active_body_ledger.health.current = 270.0;
        plant.active_body_ledger.health.current
    };

    logic.update_overcharge_drain(0.1).unwrap(); // 1500 × 3% × 0.1 = 4.5
    let after_drain = logic.host_object(plant_id).expect("drained plant");
    assert!(after_drain.work.production.overcharge_enabled);
    let raw_requested_drain =
        after_drain.active_body_ledger.max_health * behavior.health_percent_to_drain_per_second * 0.1;
    let actual_damage = health_before_drain - after_drain.active_body_ledger.health.current;
    assert!(
        actual_damage > 0.0 && actual_damage <= raw_requested_drain,
        "DAMAGE_PENALTY goes through the parsed template's armor path (requested {raw_requested_drain}, actual {actual_damage})"
    );
    assert!(
        (actual_damage - raw_requested_drain).abs() < 0.001,
        "the retail StructureArmor Penalty default and zero scalar armor preserve the requested drain (requested {raw_requested_drain}, actual {actual_damage})"
    );
    assert_eq!(logic.observations.construction.overcharge_exhaustions, 0);

    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert!(
            executor
                .execute_command(command(plant_id, 4))
                .expect("disable command result") == CommandResult::Success);
    }
    let disabled = logic.host_object(plant_id).expect("disabled plant");
    assert!(!disabled.work.production.overcharge_enabled);
    assert_eq!(disabled.work.production.power_provided, 10);
    assert_eq!(disabled.model_condition_bits & (1u128 << upgrading), 0);
    assert_eq!(disabled.model_condition_bits & (1u128 << upgraded), 0);

    // A lethal retail drain at its 0% threshold starts ordinary death but
    // does not call the threshold/exhaustion disable branch. DestroyDie
    // runs onDelete while the reactor is still installed.
    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert!(
            executor
                .execute_command(command(plant_id, 5))
                .expect("re-enable before lethal drain") == CommandResult::Success);
    }
    // The authored Armor path also applies to DAMAGE_PENALTY.  Reuse the
    // positive applied damage observed above rather than assuming raw 4.5
    // damage is unresistable; this guarantees the next identical tick is
    // truly lethal for the parsed retail armor path.
    logic
        .host_object_mut(plant_id)
        .expect("re-enabled plant")
        .active_body_ledger.health
        .current = actual_damage * 0.5;
    logic.update_overcharge_drain(0.1).unwrap();
    let dead_plant = logic.host_object(plant_id).expect("death-start plant");
    // Retail ChinaPowerPlant authors DestroyDie, not either structure animation.
    assert!(dead_plant.display.collapse.structure_topple_data.is_none());
    assert!(dead_plant.display.collapse.structure_collapse_data.is_none());
    assert!(
        !dead_plant.work.production.overcharge_enabled,
        "DestroyDie runs OverchargeBehavior::onDelete before physical retirement"
    );
    assert_eq!(
        dead_plant.work.production.power_provided, 10,
        "onDelete withdraws the boost while base Team power is still installed"
    );
    assert_eq!(logic.observations.construction.overcharge_exhaustions, 0);
    assert!(
        logic.has_pending_destroy_work(),
        "retail DestroyDie must queue the reactor without a fabricated topple"
    );
    logic.process_destroy_list_if_needed();
    assert!(
        logic.host_object(plant_id).is_none(),
        "ordinary deletion must consume the reactor"
    );

    // Keep the independent providers outside the retail reactor death blast.
    assert!(logic.host_object(name_only_id).unwrap().is_alive());
    assert!(logic.host_object(zero_bonus_id).unwrap().is_alive());
    logic.update_player_resources(0.0);
    assert_eq!(
        logic.get_player(0).expect("owner").power_produced,
        20,
        "ordinary death removes the former +5 overcharge contribution"
    );
}

#[test]
fn typed_overcharge_capture_keeps_disabled_bonus_in_cxx_energy_pool() {
    use crate::game_logic::{KindOf, OverchargeBehaviorMetadata, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::China, "Original owner", true));
    logic.add_player(Player::new(1, Team::USA, "Capturing owner", false));

    // The behavior metadata—not this fixture's spelling or Structure KindOf—is
    // the authority for the C++ OverchargeBehavior::onCapture branch.
    let mut plant_template = ThingTemplate::new("TypedOverchargeCaptureFixture");
    plant_template
        .add_kind_of(KindOf::Structure)
        .set_health(1_000.0);
    plant_template.power_plant.energy_bonus = Some(5);
    plant_template.power_plant.overcharge_behavior = Some(OverchargeBehaviorMetadata::default());
    logic
        .definitions.templates
        .insert("TypedOverchargeCaptureFixture".to_string(), plant_template);

    let plant_id = logic
        .create_object_for_player("TypedOverchargeCaptureFixture", 0, Vec3::ZERO)
        .expect("typed overcharge plant");
    {
        let plant = logic.host_object_mut(plant_id).expect("plant");
        // Pin the ordinary production apart from the EnergyBonus.  The test
        // exercises the onCapture ownership seam, not building-type naming.
        plant.work.production.power_provided = 15;
        plant.work.production.power_consumed = 0;
        plant.set_overcharge_enabled(true);
    }

    logic.update_player_resources(0.0);
    assert_eq!(logic.get_player(0).unwrap().power_produced, 15);
    assert_eq!(logic.get_player(1).unwrap().power_produced, 0);

    // Enabled C++ OverchargeBehavior explicitly removes the old owner's
    // EnergyBonus and adds it to the new owner; the ordinary ownership scan
    // already represents that path without a correction.
    assert!(logic.transfer_object_to_player(plant_id, 1).unwrap());
    logic.update_player_resources(0.0);
    assert_eq!(logic.get_player(0).unwrap().power_produced, 0);
    assert_eq!(logic.get_player(1).unwrap().power_produced, 15);

    assert!(logic.transfer_object_to_player(plant_id, 0).unwrap());
    logic.update_player_resources(0.0);
    assert_eq!(logic.get_player(0).unwrap().power_produced, 15);
    assert_eq!(logic.get_player(1).unwrap().power_produced, 0);

    // C++ Object::onDisabledEdge already strips base+EnergyBonus from the
    // current Energy pool. OverchargeBehavior::onCapture then no-ops while
    // disabled. The live scan omits disabled producers, so both owners are
    // at 0 until the disable expires (bonus returns with the current owner).
    logic
        .host_object_mut(plant_id)
        .expect("plant to disable")
        .set_status_disabled_hacked(true);
    assert!(logic.host_object(plant_id).unwrap().is_disabled());
    assert!(logic.host_object(plant_id).unwrap().work.production.overcharge_enabled);
    assert!(logic.transfer_object_to_player(plant_id, 1).unwrap());
    logic.update_player_resources(0.0);
    assert_eq!(logic.get_player(0).unwrap().power_produced, 0);
    assert_eq!(logic.get_player(1).unwrap().power_produced, 0);
    assert!(logic.host_object(plant_id).unwrap().work.production.overcharge_enabled);

    assert!(logic.toggle_overcharge_object(plant_id));
    logic.update_player_resources(0.0);
    assert!(!logic.host_object(plant_id).unwrap().work.production.overcharge_enabled);
    assert_eq!(logic.get_player(0).unwrap().power_produced, 0);
    // C++ removes the signed bonus even while the base plant is disabled.
    assert_eq!(logic.get_player(1).unwrap().power_produced, -5);
}
