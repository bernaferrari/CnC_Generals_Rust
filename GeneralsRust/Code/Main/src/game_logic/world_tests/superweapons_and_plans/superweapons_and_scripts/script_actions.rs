use super::*;

#[test]
fn script_disable_unit_construction_and_techtree_override_write_live() {
    use crate::game_logic::Team;
    use crate::game_logic::host_production_buildable_command_residual::{
        BSTATUS_NO, CANMAKE_FACTORY_IS_DISABLED, CANMAKE_NO_PREREQ, CANMAKE_OK,
    };
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType, THIS_PLAYER};

    let mut logic = GameLogic::new();
    logic.scripts_loaded = true;
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_barracks_template(&mut logic);
    ensure_test_infantry_template(&mut logic);
    let barracks = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    assert_eq!(logic.can_make_unit(barracks, "TestInfantry"), CANMAKE_OK);

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::PlayerDisableUnitConstruction,
        vec![Parameter::with_string(ParameterType::Side, THIS_PLAYER.into())],
    );
    assert!(
        !logic.get_player(0).expect("p").can_build_units,
        "PLAYER_DISABLE_UNIT_CONSTRUCTION must flip live can_build_units"
    );
    assert_eq!(
        logic.can_make_unit(barracks, "TestInfantry"),
        CANMAKE_NO_PREREQ
    );

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::PlayerEnableUnitConstruction,
        vec![Parameter::with_string(ParameterType::Side, THIS_PLAYER.into())],
    );
    assert!(logic.get_player(0).expect("p").can_build_units);

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::PlayerDisableFactories,
        vec![
            Parameter::with_string(ParameterType::Side, THIS_PLAYER.into()),
            Parameter::with_string(ParameterType::ObjectType, "TestBarracks".into()),
        ],
    );
    assert!(
        logic
            .host_object(barracks)
            .expect("barracks")
            .is_script_disabled(),
        "PLAYER_DISABLE_FACTORIES must set live SCRIPT_DISABLED"
    );
    assert_eq!(
        logic.can_make_unit(barracks, "TestInfantry"),
        CANMAKE_FACTORY_IS_DISABLED
    );
    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::PlayerEnableFactories,
        vec![
            Parameter::with_string(ParameterType::Side, THIS_PLAYER.into()),
            Parameter::with_string(ParameterType::ObjectType, "TestBarracks".into()),
        ],
    );

    for template in ["MissingInfantry", "TestInfantry"] {
        execute_owned_fixture_action(
            &mut logic,
            ScriptActionType::TechtreeModifyBuildabilityObject,
            vec![
                Parameter::with_string(ParameterType::ObjectType, template.into()),
                Parameter::with_int(ParameterType::Buildable, BSTATUS_NO as i32),
            ],
        );
    }
    assert_eq!(logic.find_buildable_status_override("MissingInfantry"), None);
    assert_eq!(
        logic.can_make_unit(barracks, "TestInfantry"),
        CANMAKE_NO_PREREQ
    );
    assert!(logic.human_control_bar_buildable_hidden("TestInfantry"));
    logic.set_buildable_status_override("TestInfantry", 0);
}

#[test]
fn named_held_releases_the_mask_without_replaying_the_enable_callback() {
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType};

    let fixture = || {
        let mut world = GameLogic::new();
        let ini = "
Object NamedHoldPlant
 KindOf = STRUCTURE
 EnergyProduction = 20
End
Object NamedHoldConsumer
 KindOf = STRUCTURE POWERED
 EnergyProduction = -30
End";
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "named-hold.ini".into(),
                    ini.into(),
                )])
                .unwrap(),
            )
            .unwrap();
        let mut player = Player::new(0, Team::USA, "NamedHoldOwner", true);
        player.add_radar(false);
        world.add_player(player);
        let plant = world
            .create_object_for_player("NamedHoldPlant", 0, glam::Vec3::ZERO)
            .unwrap();
        world
            .create_object_for_player("NamedHoldPlant", 0, glam::Vec3::X)
            .unwrap();
        let consumer = world
            .create_object_for_player("NamedHoldConsumer", 0, glam::Vec3::Z)
            .unwrap();
        world.set_host_object_name(plant, "HeldPlant");
        world.initialize_receiving_named_cache_for_fixture();
        (world, plant, consumer)
    };
    let set_held = |world: &mut GameLogic, held| {
        execute_owned_fixture_action(
            world,
            ScriptActionType::NamedSetHeld,
            vec![
                Parameter::with_string(ParameterType::Unit, "HeldPlant".into()),
                Parameter::with_int(ParameterType::Int, i32::from(held)),
            ],
        );
    };
    let (mut world, plant, consumer) = fixture();
    let (peer, peer_plant, peer_consumer) = fixture();
    assert_eq!((plant, consumer), (peer_plant, peer_consumer));
    assert_eq!(world.players[&0].power_produced, 40);

    set_held(&mut world, true);
    assert!(world.objects[&plant].is_held_disabled());
    assert_eq!(world.players[&0].power_produced, 20, "setDisabledUntil(FOREVER)");
    assert!(world.objects[&consumer].status.disabled_underpowered);
    assert!(!world.players[&0].has_radar());
    set_held(&mut world, true);
    assert_eq!(world.players[&0].power_produced, 20);

    set_held(&mut world, false);
    assert!(!world.objects[&plant].is_held_disabled());
    assert_eq!(world.players[&0].power_produced, 20, "setDisabledUntil(NEVER)");
    world.update_player_resources(0.);
    assert_eq!(world.players[&0].power_produced, 20, "after resource update");

    // An already active object still takes onDisabledEdge(true) when the
    // script calls setDisabledUntil(NEVER) again. The mask stays clear.
    set_held(&mut world, false);
    assert!(!world.objects[&plant].has_disabled_type());
    assert_eq!(world.players[&0].power_produced, 0);
    world.update_player_resources(0.);
    assert_eq!(world.players[&0].power_produced, 0);
    assert_eq!(peer.players[&0].power_produced, 40);
    assert!(peer.players[&0].has_radar());

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let (mut restored, _, _) = fixture();
    builder.restore_from_snapshot(&decoded, &mut restored).unwrap();
    assert!(!restored.objects[&plant].has_disabled_type());
    assert_eq!(restored.players[&0].power_produced, 40, "derived Energy on load");
}

#[test]
fn script_disable_applies_producer_energy_before_the_next_action() {
    use crate::game_logic::{Player, Team};
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType, THIS_PLAYER};

    let fixture = || {
        let mut world = GameLogic::new();
        let ini = "
Object ScriptPowerPlant
 KindOf = STRUCTURE FS_POWER
 EnergyProduction = 20
End
Object ScriptPowerConsumer
 KindOf = STRUCTURE POWERED
 EnergyProduction = -12
End";
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "script-power.ini".into(),
                    ini.into(),
                )])
                .unwrap(),
            )
            .unwrap();
        let mut player = Player::new(0, Team::USA, "ScriptPowerOwner", true);
        player.add_radar(false);
        world.add_player(player);
        let plant = world
            .create_object_for_player("ScriptPowerPlant", 0, glam::Vec3::ZERO)
            .unwrap();
        let consumer = world
            .create_object_for_player("ScriptPowerConsumer", 0, glam::Vec3::X)
            .unwrap();
        (world, plant, consumer)
    };
    let run = |world: &mut GameLogic, action| {
        execute_owned_fixture_action(
            world,
            action,
            vec![
                Parameter::with_string(ParameterType::Side, THIS_PLAYER.into()),
                Parameter::with_string(ParameterType::ObjectType, "ScriptPowerPlant".into()),
            ],
        );
    };
    let (mut world, plant, consumer) = fixture();
    let (peer, peer_plant, peer_consumer) = fixture();
    assert_eq!((plant, consumer), (peer_plant, peer_consumer));
    assert_eq!(world.players[&0].power_produced, 20);

    run(&mut world, ScriptActionType::PlayerDisableFactories);
    assert!(world.objects[&plant].is_script_disabled());
    assert_eq!(
        world.players[&0].power_produced, 0,
        "SCRIPT_DISABLED withdraws the producer before returning"
    );
    assert!(!world.players[&0].has_radar());
    assert!(world.objects[&consumer].status.disabled_underpowered);
    run(&mut world, ScriptActionType::PlayerDisableFactories);
    assert_eq!(world.players[&0].power_produced, 0);

    world.set_current_frame(4);
    assert!(world.apply_owned_emp_disabled(plant, 6));
    run(&mut world, ScriptActionType::PlayerEnableFactories);
    assert!(!world.objects[&plant].is_script_disabled());
    assert!(world.objects[&plant].status.disabled_emp);
    assert_eq!(world.players[&0].power_produced, 0);
    world.set_current_frame(6);
    world.expire_owned_disabled_statuses();
    assert_eq!(world.players[&0].power_produced, 20);
    assert!(world.players[&0].has_radar());

    run(&mut world, ScriptActionType::PlayerDisableFactories);
    assert_eq!(world.players[&0].power_produced, 0);
    run(&mut world, ScriptActionType::PlayerEnableFactories);
    assert_eq!(world.players[&0].power_produced, 20);
    assert!(!world.objects[&consumer].status.disabled_underpowered);
    assert_eq!(peer.players[&0].power_produced, 20);
    assert!(peer.players[&0].has_radar());
    assert!(!peer.objects[&peer_consumer].status.disabled_underpowered);
}

#[test]
fn script_named_receive_upgrade_writes_live_object() {
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };

    let mut logic = GameLogic::new();
    logic.scripts_loaded = true;
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_infantry_template(&mut logic);
    let id = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::ZERO)
        .expect("unit");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.name = "Hero".into();
    }

    logic.initialize_receiving_named_cache_for_fixture();
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut logic,
        "Upgrade_AmericaChemicalSuits",
        "OBJECT",
        0,
        1,
    );
    let mut action = ScriptAction::new(ScriptActionType::NamedReceiveUpgrade);
    action
        .add_parameter(Parameter::with_string(ParameterType::Unit, "Hero".into()))
        .unwrap();
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Upgrade,
            "Upgrade_AmericaChemicalSuits".into(),
        ))
        .unwrap();
    let mut script = Script::new();
    script.script_name = "OwnedNamedUpgrade".into();
    script.is_subroutine = true;
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    script.condition = Some(Box::new(branch));
    script.action = Some(Box::new(action));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    logic
        .with_owned_script_engine(|engine, receiving| {
            engine
                .set_script_list_for_player(0, Some(Box::new(list)))
                .unwrap();
            receiving.run_object_script_with_interpreter(engine, "OwnedNamedUpgrade", id);
        })
        .unwrap();
    assert!(
        logic
            .host_object(id)
            .expect("unit")
            .has_upgrade_tag("Upgrade_AmericaChemicalSuits"),
        "NAMED_RECEIVE_UPGRADE must apply giveUpgrade on the live host object"
    );
}

#[test]
fn script_player_sell_everything_sells_live_faction_structures() {
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_barracks_template(&mut logic);
    ensure_test_infantry_template(&mut logic);
    let barracks = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    let unit = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::new(50.0, 0.0, 0.0))
        .expect("unit");

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::PlayerSellEverything,
        vec![Parameter::with_string(ParameterType::Side, "TestPlayer".into())],
    );
    assert!(
        logic.host_object(barracks).expect("barracks").status.sold,
        "PLAYER_SELL_EVERYTHING must start_sell_object on faction structures"
    );
    assert!(
        logic.is_object_being_sold(barracks),
        "sold barracks must be on the live sell list"
    );
    assert!(
        !logic.host_object(unit).expect("unit").status.sold,
        "non-structure units must not be sold"
    );
}

#[test]
fn script_exclude_from_score_and_select_skillset_write_live() {
    use crate::ai::AIDifficulty;
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic
        .ai_manager
        .add_ai_player(0, Team::USA, AIDifficulty::Medium);
    assert!(logic.get_player(0).expect("p").list_in_score_screen);

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::PlayerExcludeFromScoreScreen,
        vec![Parameter::with_string(ParameterType::Side, "TestPlayer".into())],
    );
    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::PlayerSelectSkillset,
        vec![
            Parameter::with_string(ParameterType::Side, "TestPlayer".into()),
            Parameter::with_int(ParameterType::Int, 2),
        ],
    );
    assert!(
        !logic.get_player(0).expect("p").list_in_score_screen,
        "PLAYER_EXCLUDE_FROM_SCORE_SCREEN must set live list_in_score_screen false"
    );
    assert_eq!(
        logic
            .ai_manager
            .ai_players
            .get(&0)
            .expect("ai")
            .selected_skillset(),
        1,
        "PLAYER_SELECT_SKILLSET is 1-based; live selector is 0-based"
    );
}

#[test]
fn script_player_kill_destroys_live_army() {
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_infantry_template(&mut logic);
    let unit = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::ZERO)
        .expect("unit");

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::PlayerKill,
        vec![Parameter::with_string(ParameterType::Side, "TestPlayer".into())],
    );
    assert!(
        logic.host_object(unit).is_none()
            || logic
                .host_object(unit)
                .is_some_and(|o| !o.is_alive() || o.status.destroyed),
        "PLAYER_KILL must destroy the live host army"
    );
}

#[test]
fn script_unit_destroy_all_contained_kills_live_occupants() {
    use crate::fixture_content::{FixtureObject, admit_fixture_content};
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType};

    let mut logic = GameLogic::new();
    logic.scripts_loaded = true;
    ensure_test_player_for_team(&mut logic, Team::USA);
    admit_fixture_content(
        &mut logic,
        &[
            FixtureObject::new("ScriptTestBunker")
                .kind_of("STRUCTURE")
                .health(1000.0)
                .module("Behavior = GarrisonContain GarrisonTag\n ContainMax = 5\nEnd"),
            FixtureObject::new("ScriptTestPassenger")
                .kind_of("INFANTRY SELECTABLE")
                .health(80.0)
                .module("Behavior = DestroyDie DestroyTag\nEnd"),
        ],
        &[],
    );
    let container = logic
        .create_object("ScriptTestBunker", Team::USA, glam::Vec3::ZERO)
        .expect("container");
    let rider = logic
        .create_object(
            "ScriptTestPassenger",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("rider");
    let object = logic.host_object_mut(container).unwrap();
    object.name = "NamedBunker".into();
    assert!(object.add_occupant(rider));
    logic.set_fixture_object_contained_by(rider, Some(container));
    assert!(logic.add_receiving_named_script_object(container));
    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::UnitDestroyAllContained,
        vec![Parameter::with_string(
            ParameterType::Unit,
            "NamedBunker".into(),
        )],
    );
    let rider_gone = logic
        .host_object(rider)
        .map(|o| !o.is_alive() || o.status.destroyed)
        .unwrap_or(true);
    assert!(
        rider_gone,
        "UNIT_DESTROY_ALL_CONTAINED must kill live occupants"
    );
    logic.process_destroy_list();
    assert!(
        logic
            .host_object(container)
            .map(|o| o.contained_units().is_empty())
            .unwrap_or(true),
        "container roster must be empty after destroy-all-contained"
    );
}

#[test]
fn script_idle_all_units_and_resume_supply_write_live() {
    use crate::game_logic::AIState;
    use generals_sim::scripting::program::ScriptActionType;

    let mut logic = GameLogic::new();
    logic.scripts_loaded = true;
    ensure_test_player_for_team(&mut logic, Team::USA);
    use crate::fixture_content::{FixtureObject, admit_fixture_objects};
    admit_fixture_objects(
        &mut logic,
        &[
            FixtureObject::new("IdleInfantry")
                .kind_of("INFANTRY")
                .health(100.0)
                .walker(),
            FixtureObject::new("IdleCollector")
                .kind_of("VEHICLE HARVESTER")
                .health(100.0)
                .walker()
                .module("Behavior = SupplyTruckAIUpdate ModuleTag_Supply\nMaxBoxes = 4\nEnd"),
        ],
    );
    logic.add_player(Player::new(1, Team::China, "AIPlayer", false));
    let tank = logic
        .create_object("IdleInfantry", Team::USA, glam::Vec3::ZERO)
        .expect("unit");
    let truck = logic
        .create_object("IdleCollector", Team::USA, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("truck");
    let far = glam::Vec3::new(400.0, 0.0, 0.0);
    let _ = logic.unit_command_move_to(tank, far);
    if let Some(obj) = logic.host_object_mut(truck) {
        obj.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        obj.supply_truck_force_pending = false;
    }

    let opponent = logic
        .create_object_for_player("IdleInfantry", 1, Vec3::new(50.0, 0.0, 0.0))
        .unwrap();
    assert!(logic.unit_command_move_to(opponent, far));
    let opponent_goal = logic.host_object(opponent).unwrap().requested_destination;
    assert!(opponent_goal.is_some());
    execute_owned_fixture_action(&mut logic, ScriptActionType::IdleAllUnits, Vec::new());
    assert_eq!(
        logic.host_object(tank).unwrap().last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(
        logic.host_object(opponent).unwrap().requested_destination,
        opponent_goal
    );
    let tank_pos = logic.host_object(tank).expect("tank").get_position();
    let dest = logic
        .host_object(tank)
        .and_then(|o| o.movement.target_position);
    assert!(
        dest.map(|d| (d - tank_pos).length() < 1.0).unwrap_or(true)
            || logic
                .host_object(tank)
                .map(|o| o.ai_state() == AIState::Idle)
                .unwrap_or(false),
        "IDLE_ALL_UNITS must aiMoveToPosition(self) on live non-structures"
    );

    // C++ runs the resume action frames after doIdleAllPlayerUnits; tick the
    // sim so the move-to-self completes and the collector is idle again.
    for _ in 0..5 {
        logic.update_with_dt(1.0 / 30.0);
    }

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::ResumeSupplyTrucking,
        Vec::new(),
    );
    assert!(
        logic
            .host_object(truck)
            .expect("truck")
            .supply_truck_force_pending,
        "RESUME_SUPPLY_TRUCKING must setForceWantingState on idle collectors"
    );
}

#[test]
fn script_idle_and_guard_for_framecount_write_live() {
    use crate::game_logic::AIState;
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType};

    let mut logic = GameLogic::new();
    logic.scripts_loaded = true;
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_infantry_template(&mut logic);
    let named = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::ZERO)
        .expect("named");
    let teammate = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("teammate");
    if let Some(obj) = logic.host_object_mut(named) {
        obj.name = "NamedRanger".into();
    }
    register_owned_fixture_team(&mut logic, "USA_RangerSquad", &[teammate]);
    let far = glam::Vec3::new(400.0, 0.0, 0.0);
    let _ = logic.unit_command_move_to(named, far);
    let _ = logic.unit_command_move_to(teammate, far);

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::UnitIdleForFramecount,
        vec![
            Parameter::with_string(ParameterType::Unit, "NamedRanger".into()),
            Parameter::with_int(ParameterType::Int, 0),
        ],
    );
    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::TeamIdleForFramecount,
        vec![
            Parameter::with_string(ParameterType::Team, "USA_RangerSquad".into()),
            Parameter::with_int(ParameterType::Int, 0),
        ],
    );
    assert!(
        logic
            .host_object(named)
            .map(|o| o.ai_state() == AIState::Idle || !o.status.moving)
            .unwrap_or(false),
        "UNIT_IDLE_FOR_FRAMECOUNT must aiIdle the live named unit"
    );
    assert!(
        logic
            .host_object(teammate)
            .map(|o| o.ai_state() == AIState::Idle || !o.status.moving)
            .unwrap_or(false),
        "TEAM_IDLE_FOR_FRAMECOUNT must groupIdle live team members"
    );

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::NamedGuard,
        vec![Parameter::with_string(
            ParameterType::Unit,
            "NamedRanger".into(),
        )],
    );
    assert!(
        logic
            .host_object(named)
            .map(|o| matches!(
                o.ai_state(),
                AIState::GuardingArea | AIState::GuardingObject | AIState::Idle
            ))
            .unwrap_or(false),
        "UNIT_GUARD_FOR_FRAMECOUNT must aiGuardPosition(self) on the live unit"
    );
}

#[test]
fn script_move_towards_nearest_writes_live() {
    use game_engine::common::ascii_string::AsciiString;
    use glam::IVec3 as ICoord3D;
    use game_engine::polygon_trigger::PolygonTrigger;

    let trigger = PolygonTrigger::new(
        8801,
        AsciiString::from("NearestPad"),
        vec![
            ICoord3D::new(0, 0, 0),
            ICoord3D::new(80, 0, 0),
            ICoord3D::new(80, 80, 0),
            ICoord3D::new(0, 80, 0),
        ],
    );
    let mut logic = GameLogic::new();
    logic
        .world_services
        .terrain()
        .write()
        .expect("owned terrain")
        .regions_mut().replace_triggers([trigger]);
    logic.scripts_loaded = true;
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_infantry_template(&mut logic);
    logic
        .templates
        .get_mut("TestInfantry")
        .unwrap()
        .set_authored_ai_update_interface(Some(true));
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.set_health(1000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);

    let scout = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::new(5.0, 0.0, 5.0))
        .expect("scout");
    let dest = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(40.0, 0.0, 40.0),
        )
        .expect("cc");
    if let Some(obj) = logic.host_object_mut(scout) {
        obj.name = "NamedScout".into();
        obj.team_instance_name = "USA_Scout".into();
    }

    {
        let mut factory = logic.team_factory.lock().unwrap();
        factory
            .init_team("USA_Scout".into(), "".into(), false, None)
            .unwrap();
        factory
            .create_team("USA_Scout")
            .unwrap()
            .write()
            .unwrap()
            .add_member(scout.0);
    }
    logic.execute_nearest_object_script_for_test(
        false,
        "NamedScout",
        "AmericaCommandCenter",
        "NearestPad",
    );
    let dest_pos = logic.host_object(dest).expect("cc").get_position();
    let moving = logic
        .host_object(scout)
        .and_then(|o| o.requested_destination);
    assert!(
        moving
            .map(|p| (p - dest_pos).length() < 2.0)
            .unwrap_or(false),
        "MOVE_TOWARDS_NEAREST must aiMoveToObject the closest live type in the trigger: {moving:?}"
    );

    let _ = logic
        .unit_command_stop(scout)
        .expect("checked Stop operation");
    logic.execute_nearest_object_script_for_test(
        true,
        "USA_Scout",
        "AmericaCommandCenter",
        "NearestPad",
    );
    let dest_pos = logic.host_object(dest).expect("cc").get_position();
    let moving = logic
        .host_object(scout)
        .and_then(|o| o.requested_destination);
    assert!(
        moving
            .map(|p| (p - dest_pos).length() < 2.0)
            .unwrap_or(false),
        "TEAM_MOVE_TOWARDS_NEAREST must aiMoveToObject the closest live type: {moving:?}"
    );
}

#[test]
fn script_wait_for_not_contained_uses_live_contained_by_census() {
    use generals_sim::scripting::program::{
        Parameter, ParameterType, ScriptAction, ScriptActionType,
    };
    use gamelogic::scripting::executor::ScriptActionDispatcher;
    use generals_sim::scripting::ScriptActionResult;
    use generals_sim::scripting::context::ScriptContext;
    use std::sync::{Arc, RwLock};

    let mut logic = GameLogic::new();
    // The dispatcher reads host facts from its engine's owning world; bind
    // it to this fixture world so the injected census is visible.
    let dispatch_engine = gamelogic::scripting::engine::ScriptEngine::new_with_services(&logic.world_services).expect("script engine");
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_infantry_template(&mut logic);
    let rider = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::ZERO)
        .expect("rider");
    if let Some((obj, fixture_partition_obj)) = logic.host_object_and_partition_mut(rider) {
        obj.team_instance_name = "USA_Contained".into();
        obj.set_contained_by_with_partition_owner(Some(ObjectId(99)), true, fixture_partition_obj);
    }
    logic.inject_host_script_query_snapshot();
    assert_eq!(
        gamelogic::scripting::HostScriptQuery::of(&logic.world_services).host_script_query_object_by_id(rider.0).map(|o| o.contained_by),
        Some(99)
    );

    let dispatcher_state = std::cell::RefCell::new(ScriptContext::at_frame(0));
    let mut dispatcher = ScriptActionDispatcher::new(&dispatch_engine, &dispatcher_state);
    let mut wait = ScriptAction::new(ScriptActionType::TeamWaitForNotContainedAll);
    wait.add_parameter(Parameter::with_string(
        ParameterType::Team,
        "USA_Contained".into(),
    ))
    .unwrap();
    assert_eq!(
        dispatcher.execute_action(&wait).unwrap(),
        ScriptActionResult::Pending(1.0)
    );

    if let Some((obj, fixture_partition_obj)) = logic.host_object_and_partition_mut(rider) {
        obj.set_contained_by_with_partition_owner(None, true, fixture_partition_obj);
    }
    logic.inject_host_script_query_snapshot();
    assert_eq!(
        dispatcher.execute_action(&wait).unwrap(),
        ScriptActionResult::Success
    );
}

#[test]
fn script_named_use_command_button_stops_live_unit() {
    use crate::game_logic::AIState;
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType};

    let mut logic = GameLogic::new();
    logic.scripts_loaded = true;
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_infantry_template(&mut logic);
    let team_id = {
        let mut factory = logic.team_factory.lock().unwrap();
        let (_, effects) = factory
            .init_team_owned_with_effects(
                "teamAmerica".into(),
                "TestPlayer".into(),
                true,
                None,
                Some(0),
            )
            .unwrap();
        assert!(effects.is_empty());
        let team = factory
            .instances()
            .first_for_prototype("teamAmerica")
            .unwrap();
        let id = team.read().unwrap().get_id();
        id
    };
    let id = logic
        .create_object_on_exact_script_team_with_effects_checked(
            "TestInfantry",
            0,
            "teamAmerica",
            team_id,
            glam::Vec3::ZERO,
            true,
            None,
            &mut Default::default(),
        )
        .unwrap()
        .expect("unit on actual receiving Team");
    assert_eq!(
        logic.host_object(id).unwrap().team_instance_id,
        Some(team_id)
    );
    assert!(
        logic
            .team_factory
            .lock()
            .unwrap()
            .instances()
            .find_by_id(team_id)
            .unwrap()
            .read()
            .unwrap()
            .has_member(id.0)
    );
    if let Some(obj) = logic.host_object_mut(id) {
        obj.name = "Hero".into();
    }
    logic.initialize_receiving_named_cache_for_fixture();
    let _ = logic.unit_command_move_to(id, glam::Vec3::new(300.0, 0.0, 0.0));

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::NamedUseCommandbuttonAbility,
        vec![
            Parameter::with_string(ParameterType::Unit, "Hero".into()),
            Parameter::with_string(ParameterType::CommandButton, "Command_Stop".into()),
        ],
    );
    assert_eq!(
        logic.host_object(id).expect("unit").ai_state(),
        AIState::Idle,
        "NAMED_USE_COMMANDBUTTON Command_Stop must idle the live unit"
    );

    let _ = logic.unit_command_move_to(id, glam::Vec3::new(300.0, 0.0, 0.0));
    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::TeamUseCommandbuttonAbility,
        vec![
            Parameter::with_string(ParameterType::Team, "teamAmerica".into()),
            Parameter::with_string(ParameterType::CommandButton, "Command_Stop".into()),
        ],
    );
    assert_eq!(
        logic.host_object(id).expect("unit").ai_state(),
        AIState::Idle,
        "TEAM_USE_COMMANDBUTTON Command_Stop must idle live team members"
    );
}

#[test]
fn script_set_base_construction_speed_writes_live_ai_team_seconds() {
    use crate::ai::AIDifficulty;
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic
        .ai_manager
        .add_ai_player(0, Team::USA, AIDifficulty::Medium);
    assert_eq!(
        logic
            .ai_manager
            .ai_players
            .get(&0)
            .expect("ai")
            .team_seconds,
        crate::ai::AIPlayer::TEAM_SECONDS
    );

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::SetBaseConstructionSpeed,
        vec![
            Parameter::with_string(ParameterType::Side, "TestPlayer".into()),
            Parameter::with_int(ParameterType::Int, 3),
        ],
    );
    assert_eq!(
        logic
            .ai_manager
            .ai_players
            .get(&0)
            .expect("ai")
            .team_seconds,
        3.0,
        "SET_BASE_CONSTRUCTION_SPEED must write live AIPlayer.team_seconds"
    );
}

#[test]
fn script_team_nearest_and_partial_command_button_live() {
    use crate::game_logic::AIState;
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType};

    // Owned command execution resolves actual authored definitions; these
    // commands are not inferred from a missing catalog's button spelling.
    let mut logic = GameLogic::new();
    let command_source = "CommandButton FixturePartialReadyStop\n Command = STOP\n SpecialPower = FixturePartialReadyPower\nEnd\nCommandButton FixtureNearestHijack\n Command = HIJACK_VEHICLE\n SpecialPower = FixtureNearestObjectPower\n Options = NEED_TARGET_ENEMY_OBJECT\nEnd\n";
    logic.load_own_command_ini_for_test(command_source);
    logic
        .admit_fixture_command_action_source(command_source)
        .expect("authored STOP and HIJACK command definitions");
    logic.scripts_loaded = true;
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::China);
    // CPP PartitionFilterValidCommandButtonTarget reads the actual controlling
    // players. A faction label and team roster do not supply object ownership.
    logic
        .players
        .get_mut(&0)
        .unwrap()
        .set_map_relationship(1, game_engine::common::game_common::Relationship::Enemies);
    logic
        .players
        .get_mut(&1)
        .unwrap()
        .set_map_relationship(0, game_engine::common::game_common::Relationship::Enemies);
    ensure_test_infantry_template(&mut logic);
    let mut hijacker = ThingTemplate::new("GLAInfantryHijacker");
    hijacker
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    // CPP CommandButton::isValidToUseOn validates this no-target button
    // against a real special-power module even though its command is STOP.
    hijacker
        .special_power_modules
        .push(crate::game_logic::SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: None,
            module_kind: crate::game_logic::SpecialPowerModuleKind::SpyVisionSpecialPower,
            special_power_template: "FixturePartialReadyPower".into(),
            special_power_template_id: 99,
            command_power: Some(crate::command_system::SpecialPowerType::CiaIntelligence),
            reload_time_frames: 1800,
            required_science: None,
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
    // CPP AIGroup::getSpecialPowerSourceObject selects the first authored
    // object-target module for the button before its nearest-target query.
    let mut nearest_module = hijacker.special_power_modules[0].clone();
    nearest_module.source_index = 1;
    nearest_module.special_power_template = "FixtureNearestObjectPower".into();
    nearest_module.special_power_template_id = 100;
    nearest_module.command_power =
        Some(crate::command_system::SpecialPowerType::MissileDefenderLaserGuided);
    hijacker.special_power_modules.push(nearest_module);
    logic
        .templates
        .insert("GLAInfantryHijacker".into(), hijacker);
    let near = logic
        .create_object_for_player("GLAInfantryHijacker", 0, glam::Vec3::ZERO)
        .expect("near");
    let far = logic
        .create_object_for_player("GLAInfantryHijacker", 0, glam::Vec3::new(200.0, 0.0, 0.0))
        .expect("far");
    // C++ ActionManager::canHijackVehicle scans the actor's authored behavior
    // modules for ConvertToHijackedVehicleCrateCollide; the retail GLA hijacker
    // authors it in object INI. Attached after creation as in the combat-chinook
    // fixture: creation uses the programmatic template, then the receiving
    // definition carries the authored module roster.
    let mut hijack_parser = crate::assets::IniParser::new();
    hijack_parser
        .parse_ini_content(
            "Object GLAInfantryHijacker\n  Behavior = ConvertToHijackedVehicleCrateCollide ModuleTag_Hijack\n  End\nEnd\n",
            "fixture-hijacker.ini",
        )
        .unwrap();
    let hijack_definition = std::sync::Arc::new(
        hijack_parser
            .get_definition("GLAInfantryHijacker")
            .unwrap()
            .clone(),
    );
    for id in [near, far] {
        logic
            .host_object_mut(id)
            .unwrap()
            .template_mut()
            .receiving_object_definition = Some(hijack_definition.clone());
    }
    register_owned_fixture_team(&mut logic, "teamAmerica", &[near, far]);
    let _ = logic.unit_command_move_to(near, glam::Vec3::new(300.0, 0.0, 0.0));
    let _ = logic.unit_command_move_to(far, glam::Vec3::new(400.0, 0.0, 0.0));

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::TeamPartialUseCommandbutton,
        vec![
            Parameter::with_real(ParameterType::Real, 50.0),
            Parameter::with_string(ParameterType::Team, "teamAmerica".into()),
            Parameter::with_string(
                ParameterType::CommandButton,
                "FixturePartialReadyStop".into(),
            ),
        ],
    );
    let near_idle = logic.host_object(near).expect("near").ai_state() == AIState::Idle;
    let far_idle = logic.host_object(far).expect("far").ai_state() == AIState::Idle;
    assert!(
        near_idle ^ far_idle,
        "TEAM_PARTIAL 50% of two members must stop exactly one, near_idle={near_idle} far_idle={far_idle}"
    );

    // C++ ConvertToHijackedVehicleCrateCollide: FixtureNearestHijack targets an
    // enemy ground VEHICLE; author vehicle targets for the nearest-enemy pick.
    ensure_test_tank_template(&mut logic);
    let enemy_near = logic
        .create_object_for_player("TestTank", 1, glam::Vec3::new(40.0, 0.0, 0.0))
        .expect("enemy near");
    let enemy_far = logic
        .create_object_for_player("TestTank", 1, glam::Vec3::new(400.0, 0.0, 0.0))
        .expect("enemy far");
    assert_eq!(logic.host_object(near).unwrap().owner_player_id, Some(0));
    assert_eq!(logic.host_object(far).unwrap().owner_player_id, Some(0));
    assert_eq!(
        logic.host_object(enemy_near).unwrap().owner_player_id,
        Some(1)
    );
    assert_eq!(
        logic.object_relationship(
            logic.host_object(near).unwrap(),
            logic.host_object(enemy_near).unwrap()
        ),
        game_engine::common::game_common::Relationship::Enemies
    );

    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::TeamAllUseCommandbuttonOnNearestEnemyUnit,
        vec![
            Parameter::with_string(ParameterType::Team, "teamAmerica".into()),
            Parameter::with_string(ParameterType::CommandButton, "FixtureNearestHijack".into()),
        ],
    );
    let near_target = logic.host_object(near).and_then(|o| o.target);
    let far_target = logic.host_object(far).and_then(|o| o.target);
    assert!(
        near_target == Some(enemy_near) || far_target == Some(enemy_near),
        "TEAM_ALL_USE_COMMANDBUTTON_ON_NEAREST_ENEMY must pick the closer China unit, near={near_target:?} far={far_target:?}"
    );
    assert_ne!(
        near_target.or(far_target),
        Some(enemy_far),
        "nearest search must not pick the distant enemy"
    );
}

#[test]
fn script_skirmish_command_button_most_valuable_does_button_not_force_attack() {
    use crate::game_logic::AIState;
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType};

    const STOP_BUTTON: &str = "FixtureMostValuableStop";
    const STOP_SET: &str = "FixtureMostValuableStopSet";
    // C++ selects an actual authored CommandButton, not an empty-catalog
    // fallback. The private alias intentionally has no name-based mapping.
    assert!(
        crate::command_system::command_type_from_button_name(STOP_BUTTON).is_none(),
        "the fixture must exercise authored Command type, not a name alias"
    );

    let mut logic = GameLogic::new();
    logic.load_own_command_ini_for_test(&format!(
        "CommandButton {STOP_BUTTON}\n Command = STOP\nEnd\nCommandSet {STOP_SET}\n 1 = {STOP_BUTTON}\nEnd\n"
    ));
    assert_eq!(
        logic
            .command_definitions()
            .find_command_button(STOP_BUTTON)
            .expect("this world's authored CommandButton")
            .command,
        "STOP"
    );
    logic.scripts_loaded = true;
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::China);
    ensure_test_infantry_template(&mut logic);

    let attacker = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::ZERO)
        .expect("attacker");
    if let Some(obj) = logic.host_object_mut(attacker) {
        obj.team_instance_name = "teamAmerica".into();
        obj.owner_player_id = Some(0);
        obj.set_command_set_override(Some(STOP_SET.into()));
    }
    let _ = logic.unit_command_move_to(attacker, glam::Vec3::new(300.0, 0.0, 0.0));
    assert_ne!(
        logic.host_object(attacker).expect("attacker").ai_state(),
        AIState::Idle
    );

    let cheap = logic
        .create_object("TestInfantry", Team::China, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("cheap");
    let mut expensive_tmpl = ThingTemplate::new("ExpensiveInfantry");
    expensive_tmpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    expensive_tmpl.build_cost.supplies = 5000;
    logic
        .templates
        .insert("ExpensiveInfantry".into(), expensive_tmpl);
    let expensive = logic
        .create_object(
            "ExpensiveInfantry",
            Team::China,
            glam::Vec3::new(40.0, 0.0, 0.0),
        )
        .expect("expensive");
    if let Some(obj) = logic.host_object_mut(cheap) {
        obj.owner_player_id = Some(1);
    }
    if let Some(obj) = logic.host_object_mut(expensive) {
        obj.owner_player_id = Some(1);
    }

    register_owned_fixture_team(&mut logic, "FixtureValuableTeam", &[attacker]);
    execute_owned_fixture_action(
        &mut logic,
        ScriptActionType::SkirmishPerformCommandbuttonOnMostValuableObject,
        vec![
            Parameter::with_string(ParameterType::Team, "FixtureValuableTeam".into()),
            Parameter::with_string(ParameterType::CommandButton, STOP_BUTTON.into()),
            Parameter::with_real(ParameterType::Real, 200.0),
        ],
    );

    let after = logic.host_object(attacker).expect("attacker");
    assert_eq!(
        after.ai_state(),
        AIState::Idle,
        "SKIRMISH most-valuable must execute the scripted button, not force-attack"
    );
    assert_eq!(
        after.target, None,
        "Command_Stop must not leave a force-attack target"
    );
}
