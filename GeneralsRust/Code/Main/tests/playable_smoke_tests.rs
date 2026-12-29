use generals_main::command_system::{
    CommandType, GameCommand, ModifierKeys, PowerTarget, SpecialPowerType,
};
use generals_main::game_logic::{
    AIState, AbleToAttackType, CanAttackResult, GameLogic, GameMode, KindOf, ObjectId, Player,
    Team, ThingTemplate, VictoryCondition, Weapon,
};
use generals_main::save_load::{GameDifficulty, SaveFileManager, SaveFileType, SaveGameInfo};
use glam::Vec3;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

fn command(
    command_id: u32,
    player_id: u32,
    command_type: CommandType,
    selected_units: Vec<ObjectId>,
) -> GameCommand {
    GameCommand {
        command_type,
        player_id,
        command_id,
        timestamp: UNIX_EPOCH + Duration::from_secs(command_id as u64),
        selected_units,
        modifier_keys: ModifierKeys::default(),
    }
}

fn template(
    name: &str,
    kind_of: &[KindOf],
    health: f32,
    supplies: u32,
    build_time: f32,
) -> ThingTemplate {
    let mut template = ThingTemplate::new(name);
    template.set_health(health);
    template.set_cost(supplies, 0);
    template.construction.build_time = build_time;
    for kind in kind_of {
        template.add_kind_of(*kind);
    }
    template
}

fn admit_smoke_objects(game_logic: &mut GameLogic) {
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors.apply_source("Locomotor SmokeDozerLoco\n Surfaces = GROUND\n Speed = 60\n Acceleration = 60\n TurnRate = 120\n Appearance = FOUR_WHEELS\nEnd\n").unwrap();
    game_logic.admit_locomotor_definitions(locomotors).unwrap();
    let mut object_source = String::from(
        "Object SmokeDozer\n KindOf = VEHICLE DOZER HARVESTER SELECTABLE\n VisionRange = 500\n CommandSet = SmokeDozerCommands\n Locomotor = SET_NORMAL SmokeDozerLoco\n Body = ActiveBody SmokeBody\n MaxHealth = 300\n InitialHealth = 300\n End\n Behavior = PhysicsBehavior SmokePhysics\n End\n Behavior = WorkerAIUpdate SmokeAI\n End\nEnd\n",
    );
    for (name, kinds, health, cost) in [
        (
            "SmokeCommandCenter",
            "STRUCTURE SELECTABLE COMMANDCENTER MP_COUNT_FOR_VICTORY",
            2000,
            2000,
        ),
        ("SmokePowerPlant", "STRUCTURE SELECTABLE", 800, 800),
        ("SmokeBarracks", "STRUCTURE SELECTABLE", 1000, 500),
        ("SmokeRanger", "INFANTRY SELECTABLE", 120, 100),
        (
            "SmokeSupplyDock",
            "STRUCTURE SELECTABLE SUPPLY_SOURCE",
            1000,
            0,
        ),
    ] {
        let weapon_set = if name == "SmokeRanger" {
            " WeaponSet\n Conditions = NONE\n Weapon = PRIMARY SmokeRangerGun\n End\n Behavior = AIUpdateInterface SmokeAI\n End\n"
        } else if name == "SmokeCommandCenter" {
            " Behavior = AIUpdateInterface SmokeStructureAI\n End\n Behavior = SpecialAbility SmokeRadarPower\n SpecialPowerTemplate = SpecialPowerRadarVanScan\n End\n"
        } else if name == "SmokeSupplyDock" {
            " Behavior = SupplyWarehouseDockUpdate SmokeDock\n StartingBoxes = 400\n End\n"
        } else if name == "SmokeBarracks" {
            " Behavior = ProductionUpdate SmokeProduction\n End\n"
        } else {
            ""
        };
        let energy = if name == "SmokePowerPlant" {
            " EnergyProduction = 10\n"
        } else {
            ""
        };
        object_source.push_str(&format!("Object {name}\n KindOf = {kinds}\n VisionRange = 500\n BuildCost = {cost}\n BuildTime = 0.1\n{energy} Body = ActiveBody SmokeBody\n MaxHealth = {health}\n InitialHealth = {health}\n End\n{weapon_set}End\n"));
    }
    game_logic
        .admit_object_ini_sources([("SmokeObjects.ini".into(), object_source)])
        .unwrap();
}

fn install_smoke_templates(game_logic: &mut GameLogic) -> TempDir {
    let mut ranger_gun = generals_sim::weapon::WeaponDefinition::new("SmokeRangerGun".into());
    ranger_gun.primary_damage = 60.0;
    ranger_gun.attack_range = 200.0;
    ranger_gun.anti_mask = generals_sim::weapon::WeaponAntiMask::new(
        generals_sim::weapon::WeaponAntiMask::GROUND
            | generals_sim::weapon::WeaponAntiMask::AIRBORNE_VEHICLE,
    );
    game_logic
        .admit_receiving_weapon_snapshot(vec![("SmokeRangerGun".into(), ranger_gun)])
        .unwrap();
    let templates = [
        template(
            "SmokeCommandCenter",
            &[
                KindOf::Structure,
                KindOf::Selectable,
                KindOf::CommandCenter,
                KindOf::MpCountForVictory,
            ],
            2000.0,
            2000,
            0.1,
        ),
        template(
            "SmokePowerPlant",
            &[KindOf::Structure, KindOf::Selectable],
            800.0,
            800,
            0.1,
        ),
        template(
            "SmokeDozer",
            // C++ construction authority is the authored KINDOF_DOZER bit;
            // Worker alone must not fabricate DozerConstruct capability.
            &[
                KindOf::Vehicle,
                KindOf::Worker,
                KindOf::Dozer,
                KindOf::Harvester,
                KindOf::Selectable,
            ],
            300.0,
            1000,
            0.1,
        ),
        template(
            "SmokeBarracks",
            &[KindOf::Structure, KindOf::Selectable],
            1000.0,
            500,
            0.1,
        ),
        template(
            "SmokeRanger",
            &[KindOf::Infantry, KindOf::Selectable, KindOf::Attackable],
            120.0,
            100,
            0.05,
        ),
        template(
            "SmokeSupplyDock",
            &[KindOf::Resource, KindOf::Harvestable],
            1000.0,
            0,
            0.1,
        ),
    ];

    for template in templates {
        let admitted = game_logic
            .definitions.templates
            .get_mut(&template.name)
            .unwrap_or_else(|| panic!("smoke template {} should be admitted", template.name));
        admitted.kind_of = template.kind_of;
        admitted.body.max_health = template.body.max_health;
        admitted.construction.build_cost = template.construction.build_cost;
        admitted.construction.build_time = template.construction.build_time;
        if template.name == "SmokeRanger" {
            admitted.set_primary_weapon(smoke_ranger_weapon());
        }
    }
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("SmokeTerrain.map");
    let mut out = game_engine::common::system::DataChunkOutput::new();
    out.open_data_chunk("HeightMapData", 3);
    for value in [101, 101, 1, 10201] {
        out.write_int(value);
    }
    for _ in 0..10201 {
        out.write_byte(0);
    }
    out.close_data_chunk();
    out.open_data_chunk("ObjectsList", 3);
    out.close_data_chunk();
    out.open_data_chunk("SidesList", 2);
    out.write_int(0);
    out.write_int(0);
    out.close_data_chunk();
    std::fs::write(&map, out.into_ckmp_bytes()).unwrap();
    std::fs::write(directory.path().join("Map.ini"), "SpecialPower SpecialPowerRadarVanScan\n Enum = SPECIAL_RADAR_VAN_SCAN\n ReloadTime = 1000\nEnd\nCommandButton SmokeBuildBarracks\n Command = DOZER_CONSTRUCT\n Object = SmokeBarracks\nEnd\nCommandSet SmokeDozerCommands\n 1 = SmokeBuildBarracks\nEnd\n").unwrap();
    assert!(
        game_logic.load_map(map.to_str().unwrap()),
        "admit smoke terrain"
    );
    game_logic.clear_all_players();
    directory
}

fn smoke_ranger_weapon() -> Weapon {
    Weapon {
        damage: 60.0,
        range: 200.0,
        reload_time: 0.0,
        // WeaponTemplate::WeaponTemplate (Weapon.cpp) defaults to this speed.
        projectile_speed: 999_999.0,
        ..Weapon::default()
    }
}

fn assert_smoke_enemies(game_logic: &GameLogic, target: ObjectId) {
    use game_engine::common::game_common::Relationship;
    assert_eq!(
        game_logic.get_object(target).unwrap().owner_player_id,
        Some(1)
    );
    assert_eq!(game_logic.player_relationship(0, 1), Relationship::Enemies);
    assert_eq!(game_logic.player_relationship(1, 0), Relationship::Enemies);
}

fn assert_ranger_admission(game_logic: &GameLogic, ranger_id: ObjectId) {
    let ranger = game_logic
        .get_object(ranger_id)
        .expect("produced ranger exists");
    assert_eq!(ranger.owner_player_id, Some(0));
    assert_eq!(ranger.weapon_name_for_slot(0), Some("SmokeRangerGun"));
    let weapon = ranger.armament.weapon.as_ref().expect("authored weapon is admitted");
    // Whatever its clock went through in the barracks, he comes out able to fire.
    assert!(weapon.next_fire_frame <= game_logic.get_frame());
    let expected = Weapon {
        next_fire_frame: weapon.next_fire_frame,
        frame_clock_active: weapon.frame_clock_active,
        reload_started_frame: weapon.reload_started_frame,
        suspend_fx_frame: weapon.suspend_fx_frame,
        ..smoke_ranger_weapon()
    };
    assert_eq!(
        serde_json::to_value(weapon).unwrap(),
        serde_json::to_value(&expected).unwrap()
    );
    assert_eq!(
        weapon.suspend_fx_frame,
        game_logic.get_frame().wrapping_sub(1),
        "the authored zero-delay deadline is the processed installation frame"
    );
    assert_eq!(ranger.active_body_ledger.health.current, 120.0);
    assert_eq!(ranger.armament.firing.fire_intent_count, 0);
    assert_eq!(ranger.weapon_discharge_marker().sequence, 0);
}

fn assert_smoke_attack_legal(game_logic: &GameLogic, ranger: ObjectId, target: ObjectId) {
    assert_smoke_enemies(game_logic, target);
    assert_eq!(
        game_logic.get_object(ranger).unwrap().owner_player_id,
        Some(0)
    );
    assert_eq!(
        game_logic.get_able_to_attack_specific_object(
            ranger,
            target,
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible
    );
}

fn assert_fresh_smoke_discharge(
    game_logic: &GameLogic,
    ranger: ObjectId,
    target: ObjectId,
    first_processed_frame: u32,
    prior_shots: u32,
    prior_sequence: u64,
) {
    let ranger = game_logic
        .get_object(ranger)
        .expect("shooter remains admitted");
    let marker = ranger.weapon_discharge_marker();
    assert!(
        ranger.armament.firing.fire_intent_count > prior_shots,
        "command window must produce a fresh shot"
    );
    assert!(
        marker.sequence > prior_sequence,
        "shot must be an accepted discharge"
    );
    assert_eq!(marker.weapon_slot, 0);
    assert!((first_processed_frame..game_logic.get_frame()).contains(&marker.logic_frame));
    println!(
        "smoke combat: team={:?} processed={} post_update={} shots={} marker={marker:?} target_health={}",
        ranger.team,
        marker.logic_frame,
        game_logic.get_frame(),
        ranger.armament.firing.fire_intent_count,
        game_logic.get_object(target).unwrap().active_body_ledger.health.current,
    );
}

fn run_until<F>(game_logic: &mut GameLogic, max_frames: usize, mut condition: F) -> bool
where
    F: FnMut(&GameLogic) -> bool,
{
    for _ in 0..max_frames {
        if condition(game_logic) {
            return true;
        }
        game_logic.update();
    }
    condition(game_logic)
}

fn smoke_save_info(filename: &str) -> SaveGameInfo {
    SaveGameInfo {
        pristine_map_name: None,
        filename: filename.to_string(),
        display_name: "Playable Smoke Save".to_string(),
        description: "Mini skirmish smoke test round trip".to_string(),
        map_name: "SmokeTestMap".to_string(),
        campaign_side: None,
        mission_number: None,
        save_date: SystemTime::now(),
        game_version: env!("CARGO_PKG_VERSION").to_string(),
        play_time: Duration::from_secs(12),
        difficulty: GameDifficulty::Medium,
        save_type: SaveFileType::Normal,
    }
}

fn opposing_team(team: Team) -> Team {
    match team {
        Team::USA => Team::China,
        Team::China => Team::GLA,
        Team::GLA => Team::USA,
        Team::Neutral => Team::USA,
    }
}

fn run_basic_faction_flow(human_team: Team) {
    let enemy_team = opposing_team(human_team);
    let mut game_logic = GameLogic::new();
    admit_smoke_objects(&mut game_logic);
    game_logic.start_new_game(GameMode::Skirmish).unwrap();
    game_logic.clear_all_players();
    let _map = install_smoke_templates(&mut game_logic);
    let mut human = Player::new(0, human_team, human_team.get_name(), true);
    let mut enemy = Player::new(1, enemy_team, enemy_team.get_name(), false);
    human.alliance_team = 0;
    enemy.alliance_team = 1;
    game_logic.add_player(human);
    game_logic.add_player(enemy);

    let _command_center = game_logic
        .create_object(
            "SmokeCommandCenter",
            human_team,
            Vec3::new(200.0, 0.0, 200.0),
        )
        .expect("human command center should spawn");
    let power_plant = game_logic
        .create_object("SmokePowerPlant", human_team, Vec3::new(176.0, 0.0, 200.0))
        .expect("human power plant should spawn");
    let dozer = game_logic
        .create_object("SmokeDozer", human_team, Vec3::new(270.0, 0.0, 200.0))
        .expect("human dozer should spawn");
    let supply_dock = game_logic
        .create_object(
            "SmokeSupplyDock",
            Team::Neutral,
            Vec3::new(240.0, 0.0, 200.0),
        )
        .expect("neutral supply dock should spawn");
    let enemy_command_center = game_logic
        .create_object(
            "SmokeCommandCenter",
            enemy_team,
            Vec3::new(360.0, 0.0, 200.0),
        )
        .expect("enemy command center should spawn");
    assert_smoke_enemies(&game_logic, enemy_command_center);
    assert_eq!(
        game_logic
            .get_object(enemy_command_center)
            .unwrap()
            .active_body_ledger.health
            .current,
        2000.0
    );

    game_logic.update();
    game_logic.queue_command(command(
        10,
        0,
        CommandType::DozerConstruct {
            template_name: "SmokeBarracks".to_string(),
            location: Vec3::new(280.0, 0.0, 200.0),
            orientation: 0.0,
        },
        vec![dozer],
    ));
    game_logic.process_commands();
    let barracks_pending = game_logic
        .get_objects()
        .registered_values()
        .any(|o| o.identity.template_name == "SmokeBarracks");
    assert!(
        barracks_pending,
        "DozerConstruct must place SmokeBarracks under construction"
    );

    assert_eq!(
        game_logic.get_player(0).unwrap().power_produced,
        10,
        "the smoke power plant must author C++ EnergyProduction so construction runs at full power"
    );
    assert!(
        run_until(&mut game_logic, 90, |game_logic| game_logic
            .get_objects()
            .registered_values()
            .any(|object| {
                object.identity.template_name == "SmokeBarracks"
                    && object.team == human_team
                    && object.is_constructed()
            })),
        "{} barracks should finish construction",
        human_team.get_name()
    );

    let barracks_id = game_logic
        .get_objects()
        .registered_values()
        .find(|object| {
            object.identity.template_name == "SmokeBarracks"
                && object.team == human_team
                && object.is_constructed()
        })
        .map(|object| object.id)
        .expect("dozer construct command should create a faction-owned barracks");

    game_logic.queue_command(command(
        13,
        0,
        CommandType::Gather {
            target_id: supply_dock,
        },
        vec![dozer],
    ));
    game_logic.process_commands();
    let reached = run_until(&mut game_logic, 200, |world| {
        world
            .get_object(dozer)
            .is_some_and(|object| object.ai_state() == AIState::Gathering)
    });
    assert!(reached, "worker must reach the supply gathering state");
    let dozer_state = game_logic
        .get_object(dozer)
        .expect("dozer should exist after gather command");
    assert_eq!(
        dozer_state.ai_state(),
        AIState::Gathering,
        "{} worker should accept gather commands from player slot 0",
        human_team.get_name()
    );
    assert_eq!(dozer_state.targeting.target, Some(supply_dock));

    game_logic.queue_command(command(
        11,
        0,
        CommandType::QueueUnitCreate {
            template_name: "SmokeRanger".to_string(),
            quantity: 1,
        },
        vec![barracks_id],
    ));
    assert!(
        run_until(&mut game_logic, 90, |game_logic| game_logic
            .get_objects()
            .registered_values()
            .any(
                |object| object.identity.template_name == "SmokeRanger" && object.team == human_team
            )),
        "{} infantry should finish production",
        human_team.get_name()
    );

    let ranger_id = game_logic
        .get_objects()
        .registered_values()
        .find(|object| object.identity.template_name == "SmokeRanger" && object.team == human_team)
        .map(|object| object.id)
        .expect("barracks production should spawn faction-owned infantry");
    assert_ranger_admission(&game_logic, ranger_id);

    let supplies_before_sell = game_logic
        .get_player(0)
        .expect("human player should exist before sell")
        .resources
        .supplies;
    game_logic.queue_command(command(
        14,
        0,
        CommandType::Sell {
            object_id: power_plant,
        },
        Vec::new(),
    ));
    assert!(
        // C++ keeps the scaffold for 45 frames, then sinks from 99.9% to
        // -50% at 100/90 percentage points per frame: ~180 frames total.
        // Give the authored multi-frame sell path enough time to finish.
        run_until(&mut game_logic, 200, |g| {
            g.get_player(0)
                .map(|p| p.resources.supplies > supplies_before_sell)
                .unwrap_or(false)
        }),
        "{} player in slot 0 should refund supplies on multi-frame sell",
        human_team.get_name()
    );

    assert_smoke_attack_legal(&game_logic, ranger_id, enemy_command_center);
    let first_processed_frame = game_logic.get_frame();
    let ranger_before = game_logic.get_object(ranger_id).unwrap();
    let prior_shots = ranger_before.armament.firing.fire_intent_count;
    let prior_sequence = ranger_before.weapon_discharge_marker().sequence;
    let enemy_health_before = game_logic
        .get_object(enemy_command_center)
        .expect("enemy command center should exist")
        .active_body_ledger.health
        .current;
    game_logic.queue_command(command(
        12,
        0,
        CommandType::AttackObject {
            target_id: enemy_command_center,
        },
        vec![ranger_id],
    ));
    assert!(
        run_until(&mut game_logic, 180, |g| {
            g.get_object(enemy_command_center)
                .map(|o| o.active_body_ledger.health.current < enemy_health_before)
                .unwrap_or(false)
        }),
        "{} infantry should damage the enemy command center",
        human_team.get_name()
    );
    assert_fresh_smoke_discharge(
        &game_logic,
        ranger_id,
        enemy_command_center,
        first_processed_frame,
        prior_shots,
        prior_sequence,
    );

    game_logic
        .get_object_mut(enemy_command_center)
        .expect("enemy command center should exist before defeat")
        .status
        .destroyed = true;
    let victory = game_logic.evaluate_victory_condition().unwrap();
    assert_eq!(
        victory,
        Some(VictoryCondition::Winner(0)),
        "{} should win after eliminating the enemy command center",
        human_team.get_name()
    );
}

#[test]
fn mini_skirmish_playable_flow_smoke() {
    use game_engine::common::ini::INILoadType;
    use game_engine::common::rts::player_template::PlayerTemplateStore;
    use generals_main::skirmish_config::{
        SkirmishPlayerTemplateSelection, apply_skirmish_config, golden_skirmish_config,
    };
    let mut game_logic = GameLogic::new();
    admit_smoke_objects(&mut game_logic);
    game_logic.start_new_game(GameMode::Skirmish).unwrap();
    game_logic.clear_all_players();
    let _map = install_smoke_templates(&mut game_logic);
    let mut definitions = PlayerTemplateStore::new_owned();
    definitions.apply_source("PlayerTemplate FactionAmerica\n Side = America\n BaseSide = America\n StartingBuilding = SmokeCommandCenter\nEnd\nPlayerTemplate FactionChina\n Side = China\n BaseSide = China\n StartingBuilding = SmokeCommandCenter\nEnd\n", INILoadType::Overwrite).unwrap();
    let america_index = definitions.find_template_index("FactionAmerica").unwrap() as i32;
    let china_index = definitions.find_template_index("FactionChina").unwrap() as i32;
    let loaded_definitions = definitions.clone();
    game_logic
        .admit_player_template_definitions(definitions)
        .unwrap();
    let map_path = _map.path().join("SmokeTerrain.map");
    let mut config = golden_skirmish_config(map_path.to_str().unwrap());
    config.slots[1].faction = "China".into();
    config.slots[0].player_template = SkirmishPlayerTemplateSelection::Exact {
        template_name: "FactionAmerica".into(),
        template_index: america_index,
    };
    config.slots[1].player_template = SkirmishPlayerTemplateSelection::Exact {
        template_name: "FactionChina".into(),
        template_index: china_index,
    };
    apply_skirmish_config(&mut game_logic, &config).unwrap();
    assert!(game_logic.load_map(map_path.to_str().unwrap()));

    let command_center = game_logic
        .create_object(
            "SmokeCommandCenter",
            Team::USA,
            Vec3::new(200.0, 0.0, 200.0),
        )
        .expect("USA command center should spawn");
    let _power_plant = game_logic
        .create_object("SmokePowerPlant", Team::USA, Vec3::new(176.0, 0.0, 200.0))
        .expect("USA power plant should spawn");
    let dozer = game_logic
        .create_object("SmokeDozer", Team::USA, Vec3::new(270.0, 0.0, 200.0))
        .expect("USA dozer should spawn");
    let supply_dock = game_logic
        .create_object(
            "SmokeSupplyDock",
            Team::Neutral,
            Vec3::new(240.0, 0.0, 200.0),
        )
        .expect("neutral supply dock should spawn");
    let enemy_command_center = game_logic
        .create_object(
            "SmokeCommandCenter",
            Team::China,
            Vec3::new(360.0, 0.0, 200.0),
        )
        .expect("China command center should spawn");
    assert_smoke_enemies(&game_logic, enemy_command_center);
    assert_eq!(
        game_logic
            .get_object(enemy_command_center)
            .unwrap()
            .active_body_ledger.health
            .current,
        2000.0
    );

    let starting_supplies = game_logic
        .get_player(0)
        .expect("USA player should exist")
        .resources
        .supplies;

    game_logic.update();
    game_logic.queue_command(command(
        1,
        0,
        CommandType::DozerConstruct {
            template_name: "SmokeBarracks".to_string(),
            location: Vec3::new(280.0, 0.0, 200.0),
            orientation: 0.0,
        },
        vec![dozer],
    ));
    assert!(run_until(&mut game_logic, 90, |game_logic| game_logic
        .get_objects()
        .registered_values()
        .any(
            |object| object.identity.template_name == "SmokeBarracks" && object.is_constructed()
        )));

    let barracks = game_logic
        .get_objects()
        .registered_values()
        .find(|object| object.identity.template_name == "SmokeBarracks")
        .expect("dozer construct command should create barracks");
    assert!(barracks.is_constructed());
    let barracks_id = barracks.id;

    let after_barracks_supplies = game_logic
        .get_player(0)
        .expect("USA player should exist")
        .resources
        .supplies;
    assert!(
        after_barracks_supplies <= starting_supplies - 500 + 1,
        "barracks construction should charge its build cost"
    );

    game_logic.queue_command(command(
        2,
        0,
        CommandType::QueueUnitCreate {
            template_name: "SmokeRanger".to_string(),
            quantity: 1,
        },
        vec![barracks_id],
    ));
    assert!(run_until(&mut game_logic, 90, |game_logic| game_logic
        .get_objects()
        .registered_values()
        .any(
            |object| object.identity.template_name == "SmokeRanger" && object.team == Team::USA
        )));

    let ranger_id = game_logic
        .get_objects()
        .registered_values()
        .find(|object| object.identity.template_name == "SmokeRanger" && object.team == Team::USA)
        .map(|object| object.id)
        .expect("barracks production should spawn a ranger");
    assert_ranger_admission(&game_logic, ranger_id);
    let after_ranger_supplies = game_logic
        .get_player(0)
        .expect("USA player should exist")
        .resources
        .supplies;
    assert!(
        after_ranger_supplies <= after_barracks_supplies - 100 + 1,
        "ranger production should charge its build cost"
    );

    game_logic.queue_command(command(
        7,
        0,
        CommandType::Sell {
            object_id: ranger_id,
        },
        Vec::new(),
    ));
    game_logic.process_commands();
    assert_eq!(
        game_logic
            .get_player(0)
            .expect("USA player should exist after rejected unit sell")
            .resources
            .supplies,
        after_ranger_supplies,
        "sell should not refund non-structure objects"
    );
    assert!(
        game_logic
            .get_object(ranger_id)
            .expect("ranger should still exist after rejected sell")
            .is_alive(),
        "sell should not destroy non-structure objects"
    );

    game_logic.queue_command(command(
        3,
        0,
        CommandType::Gather {
            target_id: supply_dock,
        },
        vec![dozer],
    ));
    game_logic.process_commands();
    assert!(
        run_until(&mut game_logic, 200, |world| world
            .get_object(dozer)
            .is_some_and(|object| object.ai_state() == AIState::Gathering)),
        "worker must reach the supply gathering state"
    );
    let dozer_state = game_logic
        .get_object(dozer)
        .expect("dozer should exist after gather command");
    assert_eq!(dozer_state.ai_state(), AIState::Gathering);
    assert_eq!(dozer_state.targeting.target, Some(supply_dock));

    assert!(game_logic.is_special_power_ready_for(command_center, &SpecialPowerType::RadarScan));
    game_logic.queue_command(command(
        4,
        0,
        CommandType::DoSpecialPower {
            power_type: SpecialPowerType::RadarScan,
            target: PowerTarget::Location(Vec3::new(300.0, 0.0, 200.0)),
        },
        vec![command_center],
    ));
    game_logic.process_commands();
    let command_center_state = game_logic
        .get_object(command_center)
        .expect("command center should exist after special power command");
    assert!(
        command_center_state
            .thing()
            .template
            .special_power_module_for_command(&SpecialPowerType::RadarScan)
            .is_some(),
        "command center must carry the authored radar power"
    );
    assert_eq!(
        game_logic.radar_scans().activations(),
        1,
        "radar scan must activate through the command"
    );
    assert_eq!(command_center_state.ai_state(), AIState::SpecialAbility);
    assert!(!command_center_state.abilities.powers.special_power_ready);

    let save_dir = TempDir::new().expect("smoke save temp dir should be created");
    let mut save_manager = SaveFileManager::with_save_directory(save_dir.path());
    save_manager
        .init()
        .expect("smoke save manager should initialize");
    let save_info = smoke_save_info("mini_skirmish_smoke");
    save_manager
        .save_game("mini_skirmish_smoke", &game_logic, &save_info)
        .expect("mini skirmish should save");

    let mut loaded_game_logic = GameLogic::new();
    admit_smoke_objects(&mut loaded_game_logic);
    let _loaded_map = install_smoke_templates(&mut loaded_game_logic);
    loaded_game_logic
        .admit_player_template_definitions(loaded_definitions)
        .unwrap();
    apply_skirmish_config(&mut loaded_game_logic, &config).unwrap();
    assert!(loaded_game_logic.load_map(map_path.to_str().unwrap()));
    let loaded_info = save_manager
        .load_game("mini_skirmish_smoke", &mut loaded_game_logic)
        .expect("mini skirmish should load");
    // The native header stores one description; the reader exposes it as both
    // the description and display label.
    assert_eq!(loaded_info.display_name, save_info.description);
    assert_eq!(loaded_info.description, save_info.description);
    assert_smoke_enemies(&loaded_game_logic, enemy_command_center);
    assert_eq!(
        loaded_game_logic
            .get_object(ranger_id)
            .unwrap()
            .owner_player_id,
        Some(0)
    );
    assert_eq!(
        loaded_game_logic
            .get_player(0)
            .expect("loaded USA player should exist")
            .resources
            .supplies,
        after_ranger_supplies
    );
    let loaded_command_center = loaded_game_logic
        .get_object(command_center)
        .expect("loaded command center should exist");
    assert_eq!(loaded_command_center.ai_state(), AIState::SpecialAbility);
    assert!(!loaded_command_center.abilities.powers.special_power_ready);
    assert!(loaded_command_center.abilities.powers.special_power_cooldown_remaining > 0.0);
    assert_eq!(
        loaded_game_logic
            .get_object(dozer)
            .expect("loaded dozer should exist")
            .targeting.target,
        Some(supply_dock)
    );
    assert!(
        loaded_game_logic
            .get_object(ranger_id)
            .expect("loaded ranger should exist")
            .armament.weapon
            .is_some()
    );

    let mut game_logic = loaded_game_logic;
    // load_game rebinds host skirmish AI for non-local players. Pause it so the
    // post-load combat frames do not spawn extra China objects and obscure the
    // intentional single-CC defeat path (AI depth is covered by ai_skirmish_gate).
    game_logic.set_ai_active(1, false);

    assert_smoke_attack_legal(&game_logic, ranger_id, enemy_command_center);
    let first_processed_frame = game_logic.get_frame();
    let ranger_before = game_logic.get_object(ranger_id).unwrap();
    let prior_shots = ranger_before.armament.firing.fire_intent_count;
    let prior_sequence = ranger_before.weapon_discharge_marker().sequence;
    let enemy_health_before = game_logic
        .get_object(enemy_command_center)
        .expect("enemy command center should exist")
        .active_body_ledger.health
        .current;

    game_logic.queue_command(command(
        5,
        0,
        CommandType::AttackObject {
            target_id: enemy_command_center,
        },
        vec![ranger_id],
    ));
    assert!(
        run_until(&mut game_logic, 120, |g| {
            g.get_object(enemy_command_center)
                .map(|o| o.active_body_ledger.health.current < enemy_health_before)
                .unwrap_or(false)
        }),
        "post-load ranger attack should damage enemy CC"
    );
    assert_fresh_smoke_discharge(
        &game_logic,
        ranger_id,
        enemy_command_center,
        first_processed_frame,
        prior_shots,
        prior_sequence,
    );

    // Eliminate every living China object (fail-closed if AI left residuals).
    let china_ids: Vec<_> = game_logic
        .get_objects()
        .registered_values()
        .filter(|o| o.team == Team::China && o.is_alive())
        .map(|o| o.id)
        .collect();
    assert!(
        china_ids.contains(&enemy_command_center),
        "enemy command center should still be among living China objects before defeat"
    );
    for id in china_ids {
        if let Some(obj) = game_logic.get_object_mut(id) {
            obj.status.destroyed = true;
        }
    }
    let victory = game_logic.evaluate_victory_condition().unwrap();
    assert_eq!(victory, Some(VictoryCondition::Winner(0)));

    let summary = game_logic.build_victory_summary(Some(0));
    assert!(summary.player_results.len() >= 2);
    assert!(
        summary
            .player_results
            .iter()
            .any(|result| result.player_id == 0
                && result.outcome == generals_main::game_logic::PlayerOutcome::Won)
    );
}

#[test]
fn retail_factions_build_train_attack_smoke() {
    for human_team in [Team::USA, Team::China, Team::GLA] {
        run_basic_faction_flow(human_team);
    }
}

#[test]
fn dozer_construct_places_barracks_under_construction() {
    use generals_main::game_logic::host_production_buildable_command_residual::LBC_OK;
    let mut game_logic = GameLogic::new();
    admit_smoke_objects(&mut game_logic);
    game_logic.start_new_game(GameMode::Skirmish).unwrap();
    game_logic.clear_all_players();
    let _map = install_smoke_templates(&mut game_logic);
    game_logic.add_player(Player::new(0, Team::USA, "USA", true));
    let dozer = game_logic
        .create_object("SmokeDozer", Team::USA, Vec3::new(70.0, 0.0, 100.0))
        .expect("dozer");
    let cc = game_logic
        .create_object("SmokeCommandCenter", Team::USA, Vec3::ZERO)
        .expect("cc");
    let _ = cc;
    game_logic.update();
    let loc = Vec3::new(80.0, 0.0, 100.0);
    let code =
        game_logic.legal_build_code_at_for_builder(Team::USA, loc, "SmokeBarracks", Some(dozer));
    assert_eq!(code, LBC_OK, "legal build code {code}");
    let d = game_logic.get_object(dozer).expect("dozer obj");
    assert_eq!(
        d.owner_player_id,
        Some(0),
        "constructor must have its receiving player"
    );
    assert!(d.can_construct(), "dozer must can_construct");
    assert!(d.is_worker());
    assert!(d.can_move());
    game_logic.queue_command(command(
        1,
        0,
        CommandType::DozerConstruct {
            template_name: "SmokeBarracks".to_string(),
            location: loc,
            orientation: 0.0,
        },
        vec![dozer],
    ));
    game_logic.process_commands();
    assert!(
        game_logic
            .get_objects()
            .registered_values()
            .any(|o| o.identity.template_name == "SmokeBarracks"),
        "barracks must exist after DozerConstruct; supplies={}",
        game_logic
            .get_player(0)
            .map(|p| p.resources.supplies)
            .unwrap_or(0)
    );
    let barracks_id = game_logic
        .get_objects()
        .registered_values()
        .find(|o| o.identity.template_name == "SmokeBarracks")
        .map(|o| o.id)
        .expect("placed barracks id");
    assert_eq!(
        game_logic.get_object(dozer).unwrap().work.dozer_tasks.requests[0].target,
        Some(barracks_id),
        "DozerConstruct queues the admitted scaffold"
    );
    assert!(
        run_until(&mut game_logic, 10, |world| world
            .get_object(dozer)
            .is_some_and(|object| object.targeting.target == Some(barracks_id))),
        "dozer must enter its queued construction task"
    );
    let dozer_state = game_logic.get_object(dozer).expect("dozer after construct");
    assert_eq!(
        dozer_state.targeting.target,
        Some(barracks_id),
        "DozerConstruct must retain the placed structure as its order target"
    );
    use generals_sim::dozer::DozerTask;
    assert!(
        run_until(&mut game_logic, 90, |world| {
            world
                .get_object(dozer)
                .is_some_and(|object| object.work.dozer_tasks.current == DozerTask::Build)
                && world
                    .get_object(barracks_id)
                    .is_some_and(|site| site.work.construction.percent > 0.0)
        }),
        "dozer must enter its build task and advance the scaffold"
    );
    let dozer_state = game_logic.get_object(dozer).expect("dozer after approach");
    assert_eq!(
        dozer_state.work.dozer_tasks.current,
        DozerTask::Build,
        "DozerConstruct must enter the owned build task"
    );
    let supplies = game_logic.get_player(0).unwrap().resources.supplies;
    assert!(
        supplies <= 10000 - 500,
        "must charge 500 for barracks, supplies={supplies}"
    );
}
