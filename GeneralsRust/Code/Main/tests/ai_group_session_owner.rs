use game_engine::common::{
    dict::Dict,
    ini::{INILoadType, ini_locomotor::LocomotorStore},
    rts::player_template::PlayerTemplateStore,
    system::DataChunkOutput,
    well_known_keys::{
        key_player_display_name, key_player_faction, key_player_is_human, key_player_name,
        key_team_is_singleton, key_team_name, key_team_owner,
    },
};
use gamelogic::scripting::{
    core::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    },
    engine::ScriptEngine,
};
use generals_main::command_system::{CommandType, GameCommand, ModifierKeys};
use generals_main::game_logic::{GameLogic, GameMode, ObjectId, Player, Team};
use glam::Vec3;
use std::time::{Duration, UNIX_EPOCH};

#[path = "common/save_migration.rs"]
mod save_migration;

fn map_file(root: &std::path::Path) -> std::path::PathBuf {
    map_file_with_area(root, 0)
}

fn map_file_with_area(root: &std::path::Path, area_start: i32) -> std::path::PathBuf {
    map_file_with_options(root, area_start, false)
}

fn map_file_with_options(
    root: &std::path::Path,
    area_start: i32,
    common_target: bool,
) -> std::path::PathBuf {
    let mut out = DataChunkOutput::new();
    out.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        out.write_int(value);
    }
    for _ in 0..1681 {
        out.write_byte(0);
    }
    out.close_data_chunk();
    out.open_data_chunk("PolygonTriggers", 4);
    out.write_int(1);
    out.write_ascii_string("InnerPerimeter1");
    out.write_ascii_string("OwnerLayer");
    out.write_int(1901);
    out.write_byte(1);
    out.write_byte(0);
    out.write_int(0);
    out.write_int(4);
    for (x, y) in [(0, 0), (40, 0), (40, 40), (0, 40)] {
        out.write_int(area_start + x);
        out.write_int(area_start + y);
        out.write_int(0);
    }
    out.close_data_chunk();
    out.open_data_chunk("SidesList", 2);
    out.write_int(2);
    for (name, faction, human) in [
        ("", "FactionCivilian", false),
        ("Owner", "FactionAmerica", !common_target),
    ] {
        let mut side = Dict::new();
        side.set_ascii_string(key_player_name(), name);
        side.set_ascii_string(key_player_faction(), faction);
        side.set_unicode_string(key_player_display_name(), name);
        side.set_bool(key_player_is_human(), human);
        out.write_dict(&side);
        out.write_int(0);
    }
    out.write_int(1);
    let mut team = Dict::new();
    team.set_ascii_string(key_team_name(), "HuntTeam");
    team.set_ascii_string(key_team_owner(), "Owner");
    team.set_bool(key_team_is_singleton(), false);
    team.set_bool(
        game_engine::common::well_known_keys::key_team_attack_common_target(),
        common_target,
    );
    out.write_dict(&team);
    out.close_data_chunk();
    out.open_data_chunk("ObjectsList", 3);
    out.open_data_chunk("Object", 3);
    for value in [
        (area_start + 80) as f32,
        (area_start + 100) as f32,
        0.0,
        0.0,
    ] {
        out.write_real(value);
    }
    out.write_int(0);
    out.write_ascii_string("Waypoint");
    let mut waypoint = Dict::new();
    waypoint.set_int(
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("waypointID"),
        1902,
    );
    waypoint.set_ascii_string(
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("waypointName"),
        "OwnedWaypoint",
    );
    out.write_dict(&waypoint);
    out.close_data_chunk();
    out.close_data_chunk();
    let path = root.join(format!("AiGroupOwner-{area_start}.map"));
    std::fs::write(&path, out.into_ckmp_bytes()).unwrap();
    path
}

fn world(path: &std::path::Path) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
    world_with_transport(path, false)
}

fn world_with_transport(
    path: &std::path::Path,
    with_transport: bool,
) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
    world_with_options(path, with_transport, false, false)
}

fn world_with_options(
    path: &std::path::Path,
    with_transport: bool,
    armed: bool,
    mob: bool,
) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
    let mut world = GameLogic::new();
    let mut source = "Object GroupUnit\n KindOf = SELECTABLE INFANTRY\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\nObject GroupInert\n KindOf = SELECTABLE\nEnd\n".to_owned();
    source.push_str("Object LockedSpawn\n KindOf = STRUCTURE SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = SpawnBehavior Spawn\n OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = SpawnAttacker\n SlavesHaveFreeWill = No\n End\n Behavior = DefaultProductionExitUpdate Exit\n UnitCreatePoint = X:0 Y:0 Z:0\n NaturalRallyPoint = X:0 Y:0 Z:0\n End\nEnd\nObject FreeSpawn\n KindOf = STRUCTURE SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = SpawnBehavior Spawn\n OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = SpawnAttacker\n SlavesHaveFreeWill = Yes\n End\n Behavior = DefaultProductionExitUpdate Exit\n UnitCreatePoint = X:0 Y:0 Z:0\n NaturalRallyPoint = X:0 Y:0 Z:0\n End\nEnd\nObject SpawnAttacker\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n");
    let mut locomotors = LocomotorStore::new_owned();
    locomotors.apply_source("Locomotor GroupGround\n Surfaces = GROUND\n Speed = 40\n Acceleration = 60\n TurnRate = 120\n Appearance = TWO_LEGS\nEnd\nLocomotor GroupHijackerGround\n Surfaces = GROUND\n Speed = 30\n Acceleration = 60\n TurnRate = 120\n Appearance = TWO_LEGS\nEnd\nLocomotor GroupHijackVehicle\n Surfaces = GROUND\n Speed = 30\n Acceleration = 60\n TurnRate = 120\n Appearance = FOUR_WHEELS\nEnd\n").unwrap();
    world.admit_locomotor_definitions(locomotors).unwrap();
    source.push_str("Object GLAInfantryHijacker\n IsTrainable = Yes\n KindOf = INFANTRY SELECTABLE\n Locomotor = SET_NORMAL GroupHijackerGround\n ExperienceRequired = 0 60 150 300\n Body = ActiveBody HijackerBody\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface HijackerAI\n End\n Behavior = HijackerUpdate HijackerRider\n End\n Behavior = ConvertToHijackedVehicleCrateCollide HijackerCollide\n End\nEnd\nObject GroupHijackVehicle\n KindOf = VEHICLE SELECTABLE SCORE\n Locomotor = SET_NORMAL GroupHijackVehicle\n Body = ActiveBody VehicleBody\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = AIUpdateInterface VehicleAI\n End\n Behavior = EjectPilotDie PilotEject\n End\nEnd\n");
    source.push_str("Object FreeVehicleNest\n KindOf = STRUCTURE SELECTABLE\n Geometry = BOX\n GeometryMajorRadius = 15\n GeometryMinorRadius = 15\n GeometryHeight = 20\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = SpawnBehavior Spawn\n OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = FreeVehicle\n SlavesHaveFreeWill = Yes\n End\n Behavior = DefaultProductionExitUpdate Exit\n UnitCreatePoint = X:0 Y:0 Z:0\n NaturalRallyPoint = X:40 Y:0 Z:0\n End\nEnd\nObject FreeVehicle\n KindOf = VEHICLE SELECTABLE\n Locomotor = SET_NORMAL GroupHijackVehicle\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = PhysicsBehavior Physics\n Mass = 40\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n");
    if with_transport {
        source = source.replace(" KindOf = SELECTABLE INFANTRY\n", " KindOf = SELECTABLE INFANTRY\n TransportSlotCount = 1\n Locomotor = SET_NORMAL GroupGround\n");
        source.push_str("Object GroupCarrier\n KindOf = SELECTABLE VEHICLE\n Body = ActiveBody BodyTag\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = TransportContain ContainTag\n ContainMax = 2\n Slots = 2\n AllowInsideKindOf = INFANTRY\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n");
        source.push_str("Object GroupVisibleGarrison\n KindOf = SELECTABLE STRUCTURE\n Body = ActiveBody BodyTag\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = GarrisonContain ContainTag\n ContainMax = 2\n IsEnclosingContainer = No\n End\nEnd\n");
    }
    if mob {
        source = source.replace(
            "KindOf = SELECTABLE INFANTRY",
            "KindOf = SELECTABLE INFANTRY IGNORED_IN_GUI",
        );
    }
    if armed {
        source = source.replacen(
            "Object GroupUnit\n",
            "Object GroupUnit\n WeaponSet\n Conditions = None\n Weapon = PRIMARY GroupFixtureWeapon\n End\n",
            1,
        );
    }
    source = source.replacen(
        "Object SpawnAttacker\n",
        "Object SpawnAttacker\n WeaponSet\n Conditions = None\n Weapon = PRIMARY SpawnFixtureWeapon\n End\n",
        1,
    );
    world
        .admit_object_ini_sources([("AiGroupOwner.ini".into(), source)])
        .unwrap();
    let mut spawn_weapon = generals_sim::weapon::WeaponDefinition::new("SpawnFixtureWeapon".into());
    spawn_weapon.primary_damage = 10.0;
    spawn_weapon.attack_range = 200.0;
    spawn_weapon.projectile_name = "NONE".into();
    let mut weapons = vec![("SpawnFixtureWeapon".into(), spawn_weapon)];
    if armed {
        let mut weapon = generals_sim::weapon::WeaponDefinition::new("GroupFixtureWeapon".into());
        weapon.primary_damage = 1.0;
        weapon.attack_range = 200.0;
        weapon.projectile_name = "NONE".into();
        weapons.push(("GroupFixtureWeapon".into(), weapon));
    }
    world.admit_receiving_weapon_snapshot(weapons).unwrap();
    let mut templates = PlayerTemplateStore::new_owned();
    templates.apply_source(
        "PlayerTemplate FactionCivilian\n Side = Civilian\nEnd\nPlayerTemplate FactionAmerica\n Side = America\nEnd\n",
        INILoadType::Overwrite,
    ).unwrap();
    world.admit_player_template_definitions(templates).unwrap();
    world.start_new_game(GameMode::SinglePlayer).unwrap();
    assert!(world.load_map(path.to_str().unwrap()));
    let first = world
        .create_object_for_player("GroupUnit", 1, Vec3::new(40.0, 0.0, 40.0))
        .unwrap();
    let second = world
        .create_object_for_player("GroupUnit", 1, Vec3::new(60.0, 0.0, 40.0))
        .unwrap();
    let inert = world
        .create_object_for_player("GroupInert", 1, Vec3::new(80.0, 0.0, 40.0))
        .unwrap();
    for (id, name) in [(first, "First"), (second, "Second"), (inert, "Inert")] {
        let object = world.host_object_mut(id).unwrap();
        object.name = name.into();
        object.team_instance_name = "HuntTeam".into();
        world.activate_leftover_team_for_host_object(id);
    }
    world
        .host_object_mut(first)
        .unwrap()
        .set_formation(17, glam::Vec2::new(5.0, -7.0));
    (world, first, second, inert)
}

#[test]
fn armed_group_fixture_survives_match_initialization_and_accepts_attack() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, actor, _, _) = world_with_options(&map, true, true, false);
    world.get_player_mut(1).unwrap().alliance_team = 1;
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    world.add_player(enemy);
    let victim = world
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    assert!(world.host_object(actor).unwrap().weapon.is_some());
    assert!(world.host_object(victim).unwrap().is_alive());
    assert!(world.unit_command_attack(actor, victim).unwrap());
}

fn run_action(world: &mut GameLogic, kind: ScriptActionType, parameter: Parameter) {
    run_action_with_parameters(world, kind, [parameter]);
}

fn run_action_with_parameters(
    world: &mut GameLogic,
    kind: ScriptActionType,
    parameters: impl IntoIterator<Item = Parameter>,
) {
    run_action_with_parameters_at(world, kind, parameters, 0);
}

fn run_action_with_parameters_at(
    world: &mut GameLogic,
    kind: ScriptActionType,
    parameters: impl IntoIterator<Item = Parameter>,
    side_index: usize,
) {
    let mut action = ScriptAction::new(kind);
    for parameter in parameters {
        action.add_parameter(parameter).unwrap();
    }
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "GroupOwnerAction".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(branch));
    script.action = Some(Box::new(action));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));
    let engine = ScriptEngine::new_in_published_world().unwrap();
    engine
        .set_script_list_for_player(side_index, Some(Box::new(scripts)))
        .unwrap();
    world
        .update_local_script_engine_with_owner(&engine)
        .unwrap();
}

fn hunt(world: &mut GameLogic) {
    run_action(
        world,
        ScriptActionType::TeamHunt,
        Parameter::with_string(ParameterType::Team, "HuntTeam".into()),
    );
}

#[test]
fn ordinary_free_will_vehicle_spawn_moves_in_its_own_world() {
    use generals_main::save_load::snapshot::capture_lifecycle_tail;

    fn session(path: &std::path::Path) -> (GameLogic, ObjectId) {
        let (mut game, _, _, _) = world(path);
        let parent = game
            .create_object_for_player("FreeVehicleNest", 1, Vec3::new(130.0, 0.0, 130.0))
            .unwrap();
        for _ in 0..32 {
            game.update_with_dt(1.0 / 30.0);
            if game.host_objects().registered_values().any(|unit| unit.producer_id == Some(parent)) {
                break;
            }
        }
        let child = capture_lifecycle_tail(&game)
            .unwrap()
            .spawn_behavior_rosters
            .unwrap()
            .into_iter()
            .find(|roster| roster.producer_id == parent.0)
            .unwrap()
            .children[0]
            .child_id;
        (game, ObjectId(child))
    }

    let directory = tempfile::tempdir().unwrap();
    let path = map_file(directory.path());
    let (mut owner, child) = session(&path);
    let (peer, peer_child) = session(&path);
    assert_eq!(child, peer_child);
    let initial = owner.host_object(child).unwrap().get_position();
    assert!(!owner.host_object(child).unwrap().status.disabled_held);
    assert!(!peer.host_object(peer_child).unwrap().status.disabled_held);
    for _ in 0..120 {
        owner.update_with_dt(1.0 / 30.0);
    }
    assert!(
        owner.host_object(child).unwrap().get_position().distance(initial) > 20.0,
        "the authored exit path must carry the child out of the structure"
    );
    generals_main::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_command(GameCommand {
            command_type: CommandType::Move {
                destination: Vec3::new(260.0, 0.0, 130.0),
            },
            player_id: 1,
            command_id: 1,
            timestamp: UNIX_EPOCH,
            selected_units: vec![child],
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    for _ in 0..240 {
        owner.update_with_dt(1.0 / 30.0);
    }
    assert!(owner.host_object(child).unwrap().get_position().distance(initial) > 1.0);
    assert!(owner.host_object(child).unwrap().get_position().distance(Vec3::new(260.0, 0.0, 130.0)) < 12.0,
        "vehicle failed to reach commanded destination: {:?}", owner.host_object(child).unwrap().get_position());
    assert_eq!(peer.host_object(peer_child).unwrap().get_position(), initial);
}

#[test]
fn team_attack_orders_only_spawned_slaves_without_free_will() {
    use generals_main::save_load::snapshot::capture_lifecycle_tail;

    fn setup(path: &std::path::Path) -> (GameLogic, ObjectId, ObjectId, ObjectId, Vec<ObjectId>) {
        let (mut game, _, _, _) = world(path);
        let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
        enemy.alliance_team = 2;
        game.add_player(enemy);
        let mut children = Vec::new();
        let mut parents = Vec::new();
        for name in ["LockedSpawn", "FreeSpawn"] {
            let parent = game
                .create_object_for_player(name, 1, Vec3::new(50.0, 0.0, 40.0))
                .unwrap();
            game.host_object_mut(parent).unwrap().team_instance_name = "HuntTeam".into();
            game.activate_leftover_team_for_host_object(parent);
            parents.push(parent);
            for _ in 0..32 {
                game.update_with_dt(1.0 / 30.0);
                if game.host_objects().registered_values().any(|unit| unit.producer_id == Some(parent)) {
                    break;
                }
            }
            let roster = capture_lifecycle_tail(&game)
                .unwrap()
                .spawn_behavior_rosters
                .unwrap();
            let child = ObjectId(
                roster
                    .iter()
                    .find(|entry| entry.producer_id == parent.0)
                    .unwrap()
                    .children[0]
                    .child_id,
            );
            assert!(!game.host_object(child).unwrap().status.disabled_held);
            children.push(child);
        }
        let target = game
            .create_object_for_player("GroupUnit", 2, Vec3::new(100.0, 0.0, 40.0))
            .unwrap();
        game.host_object_mut(target).unwrap().name = "SpawnOrderTarget".into();
        (game, target, children[0], children[1], parents)
    }

    let root = tempfile::tempdir().unwrap();
    let path = map_file(root.path());
    let (mut owner, target, locked, free, parents) = setup(&path);
    let (peer, peer_target, peer_locked, peer_free, peer_parents) = setup(&path);
    assert_eq!(
        (target, locked, free),
        (peer_target, peer_locked, peer_free)
    );
    run_action_with_parameters(
        &mut owner,
        ScriptActionType::TeamAttackNamed,
        [
            Parameter::with_string(ParameterType::Team, "HuntTeam".into()),
            Parameter::with_string(ParameterType::Unit, "SpawnOrderTarget".into()),
        ],
    );
    assert_eq!(owner.host_object(locked).unwrap().target, Some(target));
    assert_eq!(owner.host_object(free).unwrap().target, None);
    assert_eq!(peer.host_object(locked).unwrap().target, None);
    assert_eq!(peer.host_object(free).unwrap().target, None);
    assert_eq!(parents, peer_parents);
    let ground = Vec3::new(90.0, 0.0, 60.0);
    generals_main::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_command(GameCommand {
            command_type: CommandType::AttackPosition {
                location: Some(ground),
                max_shots: 3,
            },
            player_id: 1,
            command_id: 1,
            timestamp: UNIX_EPOCH,
            selected_units: parents.clone(),
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert_eq!(
        owner.host_object(locked).unwrap().target_location,
        Some(ground)
    );
    assert_eq!(owner.host_object(free).unwrap().target_location, None);
    assert_eq!(peer.host_object(locked).unwrap().target_location, None);
    assert_eq!(owner.host_object(locked).unwrap().max_shots_to_fire, 3);
    assert!(!owner.host_object(locked).unwrap().force_attack);
    let parent_position = owner.host_object(parents[0]).unwrap().get_position();
    generals_main::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_command(GameCommand {
            command_type: CommandType::AttackPosition {
                location: None,
                max_shots: 7,
            },
            player_id: 1,
            command_id: 2,
            timestamp: UNIX_EPOCH,
            selected_units: vec![parents[0]],
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert_eq!(
        owner.host_object(locked).unwrap().target_location,
        Some(parent_position)
    );
    assert_eq!(owner.host_object(locked).unwrap().max_shots_to_fire, 7);
    let snapshot = generals_main::save_load::SnapshotBuilder::new()
        .create_world_snapshot(&owner)
        .unwrap();
    let (mut restored, _, _, _, _) = setup(&path);
    generals_main::save_load::SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    generals_main::command_executor::CommandExecutor::new(&mut restored, 1)
        .execute_command(GameCommand {
            command_type: CommandType::AttackObject { target_id: target },
            player_id: 1,
            command_id: 3,
            timestamp: UNIX_EPOCH,
            selected_units: parents.clone(),
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert_eq!(restored.host_object(locked).unwrap().target, Some(target));
    assert!(restored.host_object(locked).unwrap().force_attack);
    assert_eq!(restored.host_object(free).unwrap().target, None);
    generals_main::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_command(GameCommand {
            command_type: CommandType::ForceAttackObject { target_id: target },
            player_id: 1,
            command_id: 3,
            timestamp: UNIX_EPOCH,
            selected_units: parents.clone(),
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert_eq!(owner.host_object(locked).unwrap().target, Some(target));
    assert!(owner.host_object(locked).unwrap().force_attack);
    assert_eq!(owner.host_object(free).unwrap().target, None);

    // aiForceAttackObject is an aiDoCommand operation before it is an attack
    // state entry. ForbidPlayerCommands rejects only the player-source slave
    // order; the same locked roster entry remains script-admittable.
    owner.host_object_mut(locked).unwrap().target = None;
    owner.host_object_mut(locked).unwrap().set_force_attack(false);
    owner.host_object_mut(locked).unwrap().forbid_player_commands = true;
    generals_main::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_command(GameCommand {
            command_type: CommandType::ForceAttackObject { target_id: target },
            player_id: 1,
            command_id: 4,
            timestamp: UNIX_EPOCH,
            selected_units: parents.clone(),
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert_eq!(owner.host_object(locked).unwrap().target, None);
    run_action_with_parameters(
        &mut owner,
        ScriptActionType::TeamAttackNamed,
        [
            Parameter::with_string(ParameterType::Team, "HuntTeam".into()),
            Parameter::with_string(ParameterType::Unit, "SpawnOrderTarget".into()),
        ],
    );
    assert_eq!(owner.host_object(locked).unwrap().target, Some(target));
    assert!(owner.host_object(locked).unwrap().force_attack);
    assert_eq!(peer.host_object(locked).unwrap().target, None);
    assert_eq!(peer.host_object(free).unwrap().target, None);
}

#[test]
fn attack_own_position_forwards_the_containers_position_to_its_passenger() {
    use generals_main::game_logic::Weapon;
    fn setup(path: &std::path::Path) -> (GameLogic, ObjectId, ObjectId) {
        let (mut game, passenger, _, _) = world_with_transport(path, true);
        let garrison = game
            .create_object_for_player("GroupVisibleGarrison", 1, Vec3::new(42.0, 0.0, 40.0))
            .unwrap();
        assert!(game.unit_command_order_enter(passenger, garrison));
        game.try_physics_collide(passenger, garrison, 1.0).unwrap();
        let unit = game.host_object_mut(passenger).unwrap();
        assert_eq!(unit.contained_by, Some(garrison));
        unit.weapon = Some(Weapon {
            damage: 10.0,
            range: 200.0,
            ..Weapon::default()
        });
        unit.set_force_attack(true);
        (game, garrison, passenger)
    }
    let root = tempfile::tempdir().unwrap();
    let path = map_file(root.path());
    let (mut owner, garrison, passenger) = setup(&path);
    let (peer, peer_garrison, peer_passenger) = setup(&path);
    assert_eq!((garrison, passenger), (peer_garrison, peer_passenger));
    let position = owner.host_object(garrison).unwrap().get_position();
    assert_ne!(
        owner.host_object(passenger).unwrap().get_position(),
        position
    );
    generals_main::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_command(GameCommand {
            command_type: CommandType::AttackPosition {
                location: None,
                max_shots: 4,
            },
            player_id: 1,
            command_id: 1,
            timestamp: UNIX_EPOCH,
            selected_units: vec![garrison],
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert_eq!(
        owner.host_object(passenger).unwrap().target_location,
        Some(position)
    );
    assert_eq!(owner.host_object(passenger).unwrap().max_shots_to_fire, 4);
    assert!(!owner.host_object(passenger).unwrap().force_attack);
    assert_eq!(peer.host_object(passenger).unwrap().target_location, None);
}

#[test]
fn team_hunt_membership_named_leave_retirement_and_reset_are_session_owned() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut owner, first, second, inert) = world(&map);
    let (mut peer, peer_first, peer_second, peer_inert) = world(&map);
    assert_eq!(
        (first, second, inert),
        (peer_first, peer_second, peer_inert)
    );
    hunt(&mut owner);
    hunt(&mut peer);
    assert_eq!(
        owner.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(
        peer.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(owner.ai_group_id_of(inert), None);
    assert!(owner.host_object(first).unwrap().is_hunting());
    assert!(owner.host_object(second).unwrap().is_hunting());
    assert_eq!(owner.ai_group_id_of(first), peer.ai_group_id_of(first));
    let old_group = owner.ai_group_id_of(first).unwrap();
    hunt(&mut owner);
    assert_ne!(owner.ai_group_id_of(first), Some(old_group));
    assert_eq!(
        owner.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(peer.ai_group_id_of(first), Some(old_group));

    run_action(
        &mut owner,
        ScriptActionType::NamedGuard,
        Parameter::with_string(ParameterType::Unit, "First".into()),
    );
    assert_eq!(owner.ai_group_id_of(first), None);
    assert_eq!(
        owner.ai_group_members_of(second).as_deref(),
        Some(&[second][..])
    );
    assert_eq!(owner.host_object(first).unwrap().formation_id, 17);
    assert_eq!(
        owner.host_object(first).unwrap().formation_offset,
        glam::Vec2::new(5.0, -7.0)
    );
    assert_eq!(
        peer.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );

    owner.destroy_object(second).unwrap();
    assert!(
        owner.ai_group_id_of(second).is_some(),
        "queued removal retains membership until destructor"
    );
    owner.process_destroy_list();
    assert_eq!(owner.ai_group_id_of(second), None);
    assert_eq!(
        peer.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    // Finish the previous lifetime before admitting a replacement with the
    // same ID; its group membership must not follow the new birth.
    peer.destroy_object(first).unwrap();
    peer.process_destroy_list();
    let replacement = generals_main::game_logic::Object::new(
        generals_main::game_logic::ThingTemplate::new("Replacement"),
        first,
        generals_main::game_logic::Team::USA,
    );
    peer.try_add_object(replacement).unwrap();
    assert_eq!(peer.ai_group_id_of(first), None);
    assert_eq!(
        peer.ai_group_members_of(second).as_deref(),
        Some(&[second][..])
    );
    peer.reset();
    assert_eq!(peer.ai_group_id_of(first), None);
    assert_eq!(owner.ai_group_id_of(first), None);
}

#[test]
fn current_hunt_and_named_guard_continue_after_save_load() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut original, first, second, _) = world(&map);
    hunt(&mut original);
    let builder = generals_main::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&original).unwrap();
    let bytes = bincode_legacy::serialize(&snapshot).unwrap();
    let decoded = bincode_legacy::deserialize(&bytes).unwrap();
    let (mut restored, _, _, _) = world(&map);
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();

    // The currently migrated gameplay consumers never read a preexisting
    // group's speed or members after load. NamedGuard leaves the group, then
    // TeamHunt builds a fresh one from this session's resident Team roster.
    for game in [&mut original, &mut restored] {
        run_action(
            game,
            ScriptActionType::NamedGuard,
            Parameter::with_string(ParameterType::Unit, "First".into()),
        );
    }
    for id in [first, second] {
        let a = original.host_object(id).unwrap();
        let b = restored.host_object(id).unwrap();
        assert_eq!(a.ai_state(), b.ai_state());
        assert_eq!(a.is_hunting(), b.is_hunting());
        assert_eq!(a.formation_id, b.formation_id);
        assert_eq!(a.formation_offset, b.formation_offset);
    }
    hunt(&mut original);
    hunt(&mut restored);
    // C++ Team::loadPostProcess deliberately leaves the object-xfer prepended
    // roster order in place (its reverse call is commented out). Loading
    // therefore reverses the pre-save team order before TeamHunt scans it.
    assert_eq!(
        original.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(
        restored.ai_group_members_of(first).as_deref(),
        Some(&[first, second][..])
    );
    for id in [first, second] {
        let a = original.host_object(id).unwrap();
        let b = restored.host_object(id).unwrap();
        assert_eq!(a.ai_state(), b.ai_state());
        assert_eq!(a.is_hunting(), b.is_hunting());
        assert_eq!(a.formation_id, b.formation_id);
        assert_eq!(a.formation_offset, b.formation_offset);
    }
}

fn guard_object(world: &mut GameLogic, team: &str, target: &str) {
    run_action_with_parameters(
        world,
        ScriptActionType::TeamGuardObject,
        [
            Parameter::with_string(ParameterType::Team, team.into()),
            Parameter::with_string(ParameterType::Unit, target.into()),
        ],
    );
}

#[test]
fn team_guard_object_creates_a_receiving_group_only_after_target_and_team_resolve() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut owner, first, second, target) = world(&map);
    let (mut peer, peer_first, peer_second, peer_target) = world(&map);
    assert_eq!(
        (first, second, target),
        (peer_first, peer_second, peer_target)
    );
    hunt(&mut owner);
    hunt(&mut peer);
    let original_group = owner.ai_group_id_of(first).unwrap();

    guard_object(&mut owner, "HuntTeam", "MissingTarget");
    guard_object(&mut owner, "MissingTeam", "Inert");
    assert_eq!(owner.ai_group_id_of(first), Some(original_group));
    assert_eq!(
        owner.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );

    guard_object(&mut owner, "HuntTeam", "Inert");
    assert_ne!(owner.ai_group_id_of(first), Some(original_group));
    assert_eq!(
        owner.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(owner.ai_group_id_of(target), None);
    for id in [first, second] {
        assert_eq!(owner.host_object(id).unwrap().guard_target(), Some(target));
        assert!(peer.host_object(id).unwrap().is_hunting());
    }
    assert_eq!(peer.ai_group_id_of(first), Some(original_group));
    assert_eq!(owner.host_object(first).unwrap().formation_id, 17);
    assert_eq!(
        owner.host_object(first).unwrap().formation_offset,
        glam::Vec2::new(5.0, -7.0)
    );

    run_action(
        &mut owner,
        ScriptActionType::NamedGuard,
        Parameter::with_string(ParameterType::Unit, "First".into()),
    );
    assert_eq!(owner.ai_group_id_of(first), None);
    assert_eq!(
        owner.ai_group_members_of(second).as_deref(),
        Some(&[second][..])
    );
    assert_eq!(
        peer.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
}

fn guard_area(world: &mut GameLogic, team: &str, area: &str) {
    run_action_with_parameters_at(
        world,
        ScriptActionType::TeamGuardArea,
        [
            Parameter::with_string(ParameterType::Team, team.into()),
            Parameter::with_string(ParameterType::TriggerArea, area.into()),
        ],
        1,
    );
}

#[test]
fn team_guard_area_borrows_the_qualified_polygon_and_group_from_each_world() {
    let root = tempfile::tempdir().unwrap();
    let owner_map = map_file_with_area(root.path(), 0);
    let peer_map = map_file_with_area(root.path(), 200);
    let (mut owner, first, second, inert) = world(&owner_map);
    let (mut peer, peer_first, peer_second, _) = world(&peer_map);
    assert_eq!((first, second), (peer_first, peer_second));
    owner.get_player_mut(1).unwrap().start_position = 0;
    peer.get_player_mut(1).unwrap().start_position = 0;
    hunt(&mut owner);
    hunt(&mut peer);
    let original_group = owner.ai_group_id_of(first).unwrap();
    guard_area(&mut owner, "HuntTeam", "MissingArea");
    guard_area(&mut owner, "MissingTeam", "InnerPerimeter1");
    assert_eq!(owner.ai_group_id_of(first), Some(original_group));
    assert!(owner.host_object(first).unwrap().is_hunting());

    guard_object(&mut owner, "HuntTeam", "Inert");
    assert_eq!(
        owner.host_object(first).unwrap().guard_target(),
        Some(inert)
    );
    guard_area(&mut owner, "HuntTeam", "[Skirmish]MyInnerPerimeter");
    assert_ne!(owner.ai_group_id_of(first), Some(original_group));
    assert_eq!(
        owner.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(owner.ai_group_id_of(inert), None);
    for id in [first, second] {
        let unit = owner.host_object(id).unwrap();
        assert_eq!(
            unit.guard_area_trigger().as_deref(),
            Some("InnerPerimeter1")
        );
        assert_eq!(unit.guard_position(), Some(Vec3::new(20.0, 0.0, 20.0)));
        assert_eq!(unit.guard_target(), None);
        assert_eq!(
            unit.ai_state(),
            generals_main::game_logic::AIState::GuardingArea
        );
        assert!(!unit.is_hunting());
        assert!(peer.host_object(id).unwrap().is_hunting());
    }
    assert_eq!(peer.ai_group_id_of(first), Some(original_group));
    guard_area(&mut peer, "HuntTeam", "[Skirmish]MyInnerPerimeter");
    assert_eq!(
        peer.host_object(first)
            .unwrap()
            .guard_area_trigger()
            .as_deref(),
        Some("InnerPerimeter1")
    );
    assert_eq!(
        peer.host_object(first).unwrap().guard_position(),
        Some(Vec3::new(220.0, 0.0, 220.0))
    );
    assert_eq!(
        owner.host_object(first).unwrap().guard_position(),
        Some(Vec3::new(20.0, 0.0, 20.0))
    );
    assert_eq!(owner.host_object(first).unwrap().formation_id, 17);
}

fn guard_position(world: &mut GameLogic, team: &str, waypoint: &str) {
    run_action_with_parameters(
        world,
        ScriptActionType::TeamGuardPosition,
        [
            Parameter::with_string(ParameterType::Team, team.into()),
            Parameter::with_string(ParameterType::Waypoint, waypoint.into()),
        ],
    );
}

#[test]
fn team_guard_position_uses_receiving_waypoint_and_owned_group() {
    let root = tempfile::tempdir().unwrap();
    let owner_map = map_file_with_area(root.path(), 0);
    let peer_map = map_file_with_area(root.path(), 200);
    let (mut owner, first, second, inert) = world(&owner_map);
    let (mut peer, peer_first, peer_second, _) = world(&peer_map);
    assert_eq!((first, second), (peer_first, peer_second));
    hunt(&mut owner);
    hunt(&mut peer);
    let old_group = owner.ai_group_id_of(first).unwrap();
    guard_position(&mut owner, "HuntTeam", "MissingWaypoint");
    guard_position(&mut owner, "MissingTeam", "OwnedWaypoint");
    assert_eq!(owner.ai_group_id_of(first), Some(old_group));
    assert!(owner.host_object(first).unwrap().is_hunting());

    guard_object(&mut owner, "HuntTeam", "Inert");
    assert_eq!(
        owner.host_object(first).unwrap().guard_target(),
        Some(inert)
    );
    let previous = owner.ai_group_id_of(first);
    guard_position(&mut owner, "HuntTeam", "OwnedWaypoint");
    assert_ne!(owner.ai_group_id_of(first), previous);
    assert_eq!(
        owner.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(owner.ai_group_id_of(inert), None);
    for id in [first, second] {
        let object = owner.host_object(id).unwrap();
        assert_eq!(object.guard_position(), Some(Vec3::new(80.0, 0.0, 100.0)));
        assert_eq!(
            object.ai_state(),
            generals_main::game_logic::AIState::GuardingArea
        );
        // C++ privateGuardPosition does not erase m_objectToGuard.
        assert_eq!(object.guard_target(), Some(inert));
        assert!(!object.is_hunting());
        assert!(peer.host_object(id).unwrap().is_hunting());
    }
    assert_eq!(peer.ai_group_id_of(first), Some(old_group));
    guard_position(&mut peer, "HuntTeam", "OwnedWaypoint");
    assert_eq!(
        peer.host_object(first).unwrap().guard_position(),
        Some(Vec3::new(280.0, 0.0, 300.0))
    );
    assert_eq!(
        owner.host_object(first).unwrap().guard_position(),
        Some(Vec3::new(80.0, 0.0, 100.0))
    );
    assert_eq!(owner.host_object(first).unwrap().formation_id, 17);
}

#[test]
fn enclosing_boarding_leaves_only_the_receiving_worlds_group() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut owner, first, second, _) = world_with_transport(&map, true);
    let (mut peer, peer_first, peer_second, _) = world_with_transport(&map, true);
    assert_eq!((first, second), (peer_first, peer_second));
    hunt(&mut owner);
    hunt(&mut peer);
    let group = owner
        .ai_group_id_of(first)
        .expect("first belongs to a live team group");
    let peer_group = peer
        .ai_group_id_of(peer_first)
        .expect("peer owns its own group");
    let owner_carrier = owner
        .create_object_for_player("GroupCarrier", 1, Vec3::new(40.0, 0.0, 40.0))
        .unwrap();
    let peer_carrier = peer
        .create_object_for_player("GroupCarrier", 1, Vec3::new(40.0, 0.0, 40.0))
        .unwrap();
    assert_eq!(owner_carrier, peer_carrier);
    assert!(owner.can_unit_enter_normal_target(first, owner_carrier));
    assert!(owner.unit_command_order_enter(first, owner_carrier));
    // Suppress only this pair's collision so update_support_states performs
    // the first entry; the peer below exercises the collision route directly.
    owner
        .host_object_mut(first)
        .unwrap()
        .set_ignore_collisions_with(Some(owner_carrier));
    assert_eq!(
        owner.ai_group_id_of(first),
        Some(group),
        "ordering Enter is not boarding"
    );
    for _ in 0..120 {
        owner.update_with_dt(1.0 / 30.0);
        if owner.host_object(first).unwrap().contained_by == Some(owner_carrier) {
            break;
        }
    }
    assert_eq!(
        owner.host_object(first).unwrap().contained_by,
        Some(owner_carrier)
    );
    assert_eq!(owner.ai_group_id_of(first), None);
    assert_eq!(
        owner.ai_group_members_of(second).as_deref(),
        Some(&[second][..])
    );
    assert_eq!(owner.host_object(first).unwrap().formation_id, 17);
    assert_eq!(peer.ai_group_id_of(peer_first), Some(peer_group));
    assert_eq!(peer.ai_group_id_of(peer_second), Some(peer_group));
    assert_eq!(peer.host_object(peer_first).unwrap().contained_by, None);

    // The second live boarding path is PhysicsBehavior::onCollide.
    assert!(peer.unit_command_order_enter(peer_first, peer_carrier));
    peer.try_physics_collide(peer_first, peer_carrier, 1.0)
        .unwrap();
    assert_eq!(
        peer.host_object(peer_first).unwrap().contained_by,
        Some(peer_carrier)
    );
    assert_eq!(peer.ai_group_id_of(peer_first), None);
    assert_eq!(
        peer.ai_group_members_of(peer_second).as_deref(),
        Some(&[peer_second][..])
    );
    assert_eq!(owner.ai_group_id_of(second), Some(group));

    // A non-enclosing garrison does not remove its passenger from the world
    // or from their group (OpenContain::addToContain).
    let (mut visible, visible_first, visible_second, _) = world_with_transport(&map, true);
    hunt(&mut visible);
    let visible_group = visible.ai_group_id_of(visible_first).unwrap();
    let garrison = visible
        .create_object_for_player("GroupVisibleGarrison", 1, Vec3::new(40.0, 0.0, 40.0))
        .unwrap();
    assert!(visible.unit_command_order_enter(visible_first, garrison));
    visible
        .try_physics_collide(visible_first, garrison, 1.0)
        .unwrap();
    assert_eq!(
        visible.host_object(visible_first).unwrap().contained_by,
        Some(garrison)
    );
    assert!(!visible.host_object(visible_first).unwrap().status.masked);
    assert_eq!(visible.ai_group_id_of(visible_first), Some(visible_group));
    assert_eq!(visible.ai_group_id_of(visible_second), Some(visible_group));
    assert_eq!(owner.ai_group_id_of(second), Some(group));
}

#[test]
fn live_hijacker_ride_leaves_only_its_receiving_ai_group() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut owner, first, second, _) = world(&map);
    let (mut peer, peer_first, peer_second, _) = world(&map);
    owner.add_player(Player::new(2, Team::GLA, "Hijacker", true));
    peer.add_player(Player::new(2, Team::GLA, "Hijacker", true));

    let hijacker = owner
        .create_object_for_player("GLAInfantryHijacker", 1, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    let peer_hijacker = peer
        .create_object_for_player("GLAInfantryHijacker", 1, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    let vehicle = owner
        .create_object_for_player("GroupHijackVehicle", 2, Vec3::new(102.0, 0.0, 100.0))
        .unwrap();
    let peer_vehicle = peer
        .create_object_for_player("GroupHijackVehicle", 2, Vec3::new(102.0, 0.0, 100.0))
        .unwrap();
    assert_eq!((hijacker, vehicle), (peer_hijacker, peer_vehicle));
    for (world, actor) in [(&mut owner, hijacker), (&mut peer, peer_hijacker)] {
        world.host_object_mut(actor).unwrap().team_instance_name = "HuntTeam".into();
        world.activate_leftover_team_for_host_object(actor);
        hunt(world);
        assert!(world.ai_group_id_of(actor).is_some());
    }
    assert_eq!(owner.ai_group_id_of(hijacker), owner.ai_group_id_of(first));
    assert_eq!(
        peer.ai_group_id_of(peer_hijacker),
        peer.ai_group_id_of(peer_first)
    );
    assert_eq!(owner.ai_group_id_of(first), peer.ai_group_id_of(peer_first));
    assert_eq!(
        owner.ai_group_id_of(second),
        peer.ai_group_id_of(peer_second)
    );

    owner.queue_command(GameCommand {
        command_type: CommandType::Hijack { target_id: vehicle },
        player_id: 1,
        command_id: 9001,
        timestamp: UNIX_EPOCH + Duration::from_secs(1),
        selected_units: vec![hijacker],
        modifier_keys: ModifierKeys::default(),
    });
    owner.process_commands();
    let ordered = owner.host_object(hijacker).expect("ordered hijacker");
    assert_eq!(
        ordered.ai_state(),
        generals_main::game_logic::AIState::SpecialAbility
    );
    assert_eq!(ordered.target, Some(vehicle));
    for _ in 0..180 {
        if owner
            .host_object(hijacker)
            .is_some_and(|actor| actor.hijacker_in_vehicle)
        {
            break;
        }
        owner.update_with_dt(1.0 / 30.0);
    }

    let rider = owner
        .host_object(hijacker)
        .expect("retained riding hijacker");
    assert!(
        rider.hijacker_in_vehicle,
        "the real Hijack ability completed"
    );
    assert_eq!(rider.ai_state(), generals_main::game_logic::AIState::Idle);
    assert!(rider.drawable_hidden);
    assert_eq!(owner.ai_group_id_of(hijacker), None);
    let remaining_owner_members = owner.ai_group_members_of(first).unwrap();
    assert!(remaining_owner_members.contains(&second));
    assert!(!remaining_owner_members.contains(&hijacker));
    assert!(peer.ai_group_id_of(peer_hijacker).is_some());
    assert!(!peer.host_object(peer_hijacker).unwrap().hijacker_in_vehicle);
}

#[test]
fn script_guard_exits_attack_move_in_the_receiving_world() {
    use generals_main::game_logic::{AIState, ObjectAudio, SessionAudio};
    let root = tempfile::tempdir().unwrap();
    let map = map_file_with_area(root.path(), 0);
    let (mut owner, first, _, _) = world(&map);
    let (mut peer, peer_first, _, _) = world(&map);
    assert_eq!(first, peer_first);
    let mut audio = SessionAudio::default();
    for session in [&mut owner, &mut peer] {
        let frame = session.get_current_frame() as u32;
        let actor = session.host_object_mut(first).unwrap();
        actor.set_ai_state(AIState::AttackMoving, frame, &mut ObjectAudio::queue(&mut audio));
        actor.randomly_offset_mood_check = false;
    }
    guard_position(&mut owner, "HuntTeam", "OwnedWaypoint");
    let actor = owner.host_object(first).unwrap();
    assert_eq!(actor.ai_state(), AIState::GuardingArea);
    assert!(
        actor.randomly_offset_mood_check,
        "AttackMove exit enters the child Idle body"
    );
    let other = peer.host_object(first).unwrap();
    assert_eq!(other.ai_state(), AIState::AttackMoving);
    assert!(!other.randomly_offset_mood_check);
}

#[test]
fn locked_attack_move_parent_allows_child_attack_to_finish() {
    use generals_main::game_logic::{AIState, ObjectAudio, SessionAudio};
    use generals_main::save_load::{SnapshotBuilder, WorldSnapshot};

    fn machine(snapshot: &WorldSnapshot, id: ObjectId) -> serde_json::Value {
        let module = snapshot.objects[&id]
            .modules
            .get("ReceivingBaseAI")
            .unwrap();
        serde_json::to_value(module).unwrap()["BaseAi"]["continuation"].clone()
    }

    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut source, actor, _, _) = world_with_options(&map, true, true, false);
    source.get_player_mut(1).unwrap().alliance_team = 1;
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    source.add_player(enemy);
    let victim = source
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    let goal = Vec3::new(140.0, 0.0, 140.0);
    assert!(source.unit_command_attack_move_to(actor, goal).unwrap());
    assert!(source.unit_command_attack(actor, victim).unwrap());
    let builder = SnapshotBuilder::new();
    let mut saved = builder.create_world_snapshot(&source).unwrap();
    let before = machine(&saved, actor);
    assert_eq!(
        before["ai_state"],
        serde_json::to_value(AIState::Attacking).unwrap()
    );
    assert_eq!(
        before["parent"]["state"],
        serde_json::to_value(AIState::AttackMoving).unwrap()
    );
    assert_eq!(
        before["parent"]["goals"]["position"],
        serde_json::to_value(goal).unwrap()
    );
    let redirected = Vec3::new(220.0, 0.0, 140.0);
    assert!(
        source
            .unit_command_attack_move_to(actor, redirected)
            .unwrap()
    );
    let redirected_body = machine(&builder.create_world_snapshot(&source).unwrap(), actor);
    assert_eq!(
        redirected_body["parent"]["goals"]["position"],
        serde_json::to_value(redirected).unwrap()
    );
    let module = saved
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .get_mut("ReceivingBaseAI")
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["BaseAi"]["continuation"]["locked"] = true.into();
    *module = serde_json::from_value(value).unwrap();
    let (mut receiver, receiver_id, _, _) = world_with_options(&map, true, true, false);
    let (mut peer, peer_id, _, _) = world_with_options(&map, true, true, false);
    for session in [&mut receiver, &mut peer] {
        session.get_player_mut(1).unwrap().alliance_team = 1;
        let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
        enemy.alliance_team = 2;
        session.add_player(enemy);
    }
    assert_eq!((actor, actor), (receiver_id, peer_id));
    builder
        .restore_from_snapshot(&saved, &mut receiver)
        .unwrap();
    builder.restore_from_snapshot(&saved, &mut peer).unwrap();
    receiver.destroy_object(victim).unwrap();
    receiver.update_with_dt(1.0 / 30.0);
    let after = builder.create_world_snapshot(&receiver).unwrap();
    let body = machine(&after, actor);
    assert_eq!(
        body["ai_state"],
        serde_json::to_value(AIState::Idle).unwrap()
    );
    assert_eq!(
        body["parent"]["state"],
        serde_json::to_value(AIState::AttackMoving).unwrap()
    );
    assert_eq!(
        receiver.host_object(actor).unwrap().requested_destination,
        Some(goal)
    );
    assert_eq!(
        machine(&builder.create_world_snapshot(&peer).unwrap(), actor),
        machine(&saved, actor)
    );
    let mut audio = SessionAudio::default();
    let frame = receiver.get_current_frame() as u32;
    receiver
        .host_object_mut(actor)
        .unwrap()
        .set_ai_state(AIState::Idle, frame, &mut ObjectAudio::queue(&mut audio));
    assert_eq!(
        receiver.host_object(actor).unwrap().ai_state(),
        AIState::AttackMoving
    );
    let (mut reloaded, reloaded_id, _, _) = world_with_options(&map, true, true, false);
    reloaded.get_player_mut(1).unwrap().alliance_team = 1;
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    reloaded.add_player(enemy);
    assert_eq!(reloaded_id, actor);
    builder
        .restore_from_snapshot(&after, &mut reloaded)
        .unwrap();
    assert_eq!(
        machine(&builder.create_world_snapshot(&reloaded).unwrap(), actor),
        body
    );
    let frame = reloaded.get_current_frame() as u32;
    reloaded
        .host_object_mut(actor)
        .unwrap()
        .set_ai_state(AIState::Idle, frame, &mut ObjectAudio::queue(&mut audio));
    assert_eq!(
        reloaded.host_object(actor).unwrap().ai_state(),
        AIState::AttackMoving
    );
}

#[test]
fn guard_retaliate_restores_its_victim_and_anchor_in_the_receiving_session() {
    use generals_main::game_logic::AIState;
    use generals_main::save_load::SnapshotBuilder;

    fn admit_players(world: &mut GameLogic) {
        let player = world.get_player_mut(1).unwrap();
        player.is_human = true;
        player.alliance_team = 1;
        player.logical_retaliation_mode_enabled = true;
        let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
        enemy.alliance_team = 2;
        world.add_player(enemy);
    }
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut owner, victim, actor, _) = world_with_options(&map, true, true, false);
    let (mut peer, peer_victim, peer_actor, _) = world_with_options(&map, true, true, false);
    assert_eq!((victim, actor), (peer_victim, peer_actor));
    admit_players(&mut owner);
    admit_players(&mut peer);
    let attacker = owner
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    assert!(owner.try_friends_retaliate(victim, attacker) > 0);
    let unit = owner.host_object(actor).unwrap();
    assert_eq!(unit.ai_state(), AIState::GuardRetaliating);
    assert_eq!(unit.guard_retaliate_victim(), Some(attacker));
    let anchor = unit.guard_retaliate_anchor();
    assert!(anchor.is_some());
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let bytes = bincode_legacy::serialize(&snapshot).unwrap();
    let decoded = bincode_legacy::deserialize(&bytes).unwrap();
    builder.restore_from_snapshot(&decoded, &mut peer).unwrap();
    let restored = peer.host_object(actor).unwrap();
    assert_eq!(restored.ai_state(), AIState::GuardRetaliating);
    assert_eq!(restored.guard_retaliate_victim(), Some(attacker));
    assert_eq!(restored.guard_retaliate_anchor(), anchor);
    peer.update_with_dt(1.0 / 30.0);
    assert_eq!(
        peer.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(attacker)
    );
    assert_eq!(
        owner.host_object(actor).unwrap().guard_retaliate_anchor(),
        anchor
    );

    // Invalid IDs are rejected before the running session is changed.
    let mut invalid = builder.create_world_snapshot(&peer).unwrap();
    let before = serde_json::to_value(&invalid.objects[&actor].modules["ReceivingBaseAI"]).unwrap();
    let frame = invalid.frame_number;
    let module = invalid
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .get_mut("ReceivingBaseAI")
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["BaseAi"]["continuation"]["retaliate"]["victim"] = 0.into();
    *module = serde_json::from_value(value).unwrap();
    assert!(builder.restore_from_snapshot(&invalid, &mut peer).is_err());
    let after = builder.create_world_snapshot(&peer).unwrap();
    assert_eq!(after.frame_number, frame);
    assert_eq!(
        serde_json::to_value(&after.objects[&actor].modules["ReceivingBaseAI"]).unwrap(),
        before
    );
    peer.reset();
    // The original machine tolerates a nemesis that no longer resolves.
    let mut missing_nemesis = builder.create_world_snapshot(&owner).unwrap();
    let absent = ObjectId(1_000_000);
    let module = missing_nemesis
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .get_mut("ReceivingBaseAI")
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["BaseAi"]["continuation"]["retaliate"]["victim"] = absent.0.into();
    *module = serde_json::from_value(value).unwrap();
    let (mut missing_peer, _, _, _) = world_with_options(&map, true, true, false);
    admit_players(&mut missing_peer);
    builder
        .restore_from_snapshot(&missing_nemesis, &mut missing_peer)
        .unwrap();
    assert!(missing_peer.host_object(absent).is_none());
    assert_eq!(
        missing_peer
            .host_object(actor)
            .unwrap()
            .guard_retaliate_victim(),
        Some(absent)
    );
    let old_phase = missing_peer.host_object(actor).unwrap().guard_chase_phase();
    missing_peer.update_with_dt(1.0 / 30.0);
    // Missing nemesis makes the restored attack child complete; C++ keeps
    // the serialized nemesis ID until another target is acquired or the
    // enclosing machine exits, so the stale ID itself is not the oracle.
    let resumed = missing_peer.host_object(actor).unwrap();
    assert_eq!(resumed.ai_state(), AIState::Idle);
    assert_eq!(resumed.target, None);
    assert_ne!(resumed.guard_chase_phase(), old_phase);
    assert_eq!(
        owner.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(attacker)
    );
    assert_eq!(
        owner.host_object(actor).unwrap().guard_retaliate_anchor(),
        anchor
    );
}

#[test]
fn guard_retaliation_deadline_wrap_expires_at_zero() {
    use generals_main::game_logic::AIState;
    use generals_main::save_load::SnapshotBuilder;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, victim, actor, _) = world_with_options(&map, true, true, false);
    let player = world.get_player_mut(1).unwrap();
    player.is_human = true;
    player.alliance_team = 1;
    player.logical_retaliation_mode_enabled = true;
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    world.add_player(enemy);
    let attacker = world
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    let frames = world.host_guard_chase_unit_frames();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&world).unwrap();
    // C++ stamps a deadline of zero when retaliation starts at this frame.
    snapshot.frame_number = u64::from(u32::MAX - frames + 1);
    builder
        .restore_from_snapshot(&snapshot, &mut world)
        .unwrap();
    world
        .get_player_mut(1)
        .unwrap()
        .logical_retaliation_mode_enabled = true;
    assert!(world.try_friends_retaliate(victim, attacker) > 0);
    assert_eq!(
        world.host_object(actor).unwrap().ai_state(),
        AIState::GuardRetaliating
    );
    world.tick_guard_retaliate_states().unwrap();
    assert_ne!(
        world.host_object(actor).unwrap().ai_state(),
        AIState::GuardRetaliating
    );
}

#[test]
fn guard_keeps_parent_after_real_aggressor_hit() {
    const GUARD_ATTACK_AGGRESSOR_PHASE: generals_main::game_logic::GuardChasePhase =
        generals_main::game_logic::GuardChasePhase::Aggressor;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, actor, _, _) = world_with_options(&map, true, true, false);
    let player = world.get_player_mut(1).unwrap();
    player.is_human = false;
    player.alliance_team = 1;
    world.add_ai_opponent(1, Team::USA, generals_main::ai::AIDifficulty::Hard);
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    world.add_player(enemy);
    world.add_ai_opponent(2, Team::GLA, generals_main::ai::AIDifficulty::Hard);
    world.set_ai_active(2, true);
    guard_position(&mut world, "HuntTeam", "OwnedWaypoint");
    let attacker = world
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    assert!(!world.skirmish_ai_auto_engage_paused(attacker));
    let health = &mut world.host_object_mut(attacker).unwrap().health;
    health.current = 10_000.0;
    health.maximum = 10_000.0;
    assert!(world.unit_command_attack(attacker, actor).unwrap());
    for _ in 0..240 {
        world.update_with_dt(1.0 / 30.0);
        let unit = world.host_object(actor).unwrap();
        if unit.health.current < 100.0 && unit.guard_chase_phase() == GUARD_ATTACK_AGGRESSOR_PHASE {
            break;
        }
    }
    let unit = world.host_object(actor).unwrap();
    assert!(unit.health.current < 100.0, "attack did not damage guard");
    assert_eq!(
        unit.guard_chase_phase(),
        GUARD_ATTACK_AGGRESSOR_PHASE,
        "guard did not react to its attacker"
    );
    assert_eq!(unit.target, Some(attacker));
    assert_eq!(
        unit.last_damage_source,
        Some(attacker),
        "consuming the Guard trigger must retain ActiveBody last DamageInfo"
    );
    let snapshot = generals_main::save_load::SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    let value = serde_json::to_value(&snapshot.objects[&actor].modules["ReceivingBaseAI"]).unwrap();
    assert_eq!(
        value["BaseAi"]["continuation"]["parent"]["state"],
        serde_json::to_value(generals_main::game_logic::AIState::GuardingArea).unwrap()
    );
    assert!(!value["BaseAi"]["continuation"]["attack_original_victim_pos"].is_null());
    assert_eq!(
        world.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );
    let (mut peer, peer_actor, _, _) = world_with_options(&map, true, true, false);
    assert_eq!(peer_actor, actor);
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    peer.add_player(enemy);
    generals_main::save_load::SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut peer)
        .unwrap();
    let restored = peer.host_object(actor).unwrap();
    assert_eq!(restored.last_damage_source, Some(attacker));
    assert_eq!(restored.clearable_last_attacker(), None);
    let timestamp = restored.last_damage_timestamp.unwrap();
    // C++ retains a known attacker when a source-less hit arrives next frame.
    peer.host_object_mut(actor).unwrap().take_damage_from(
        1.0,
        None,
        timestamp.wrapping_add(1),
        &mut generals_main::game_logic::HostHealthEvents::default(),
    );
    assert_eq!(
        peer.host_object(actor).unwrap().last_damage_source,
        Some(attacker)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );
    // OXOB v23 ends with the sorted set of owners whose attacker was cleared.
    // Corrupting that owner must reject the load before it changes the peer.
    let mut cleared: Vec<u32> = snapshot
        .objects
        .keys()
        .filter_map(|id| {
            let object = world.host_object(*id).unwrap();
            (object.last_damage_source.is_some() && object.clearable_last_attacker().is_none())
                .then_some(id.0)
        })
        .collect();
    cleared.sort_unstable();
    let encoded = bincode_legacy::serialize(&cleared).unwrap();
    assert!(cleared.contains(&actor.0));
    let mut invalid = generals_main::save_load::SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    save_migration::detach_lifecycle_records(&mut invalid);
    let range = save_migration::record_range(&invalid, b"OXOB");
    let marker = range.start;
    let length = u32::from_le_bytes(
        invalid.lifecycle_tail[marker + 8..marker + 12]
            .try_into()
            .unwrap(),
    ) as usize;
    let end = marker + 12 + length;
    let payload = &invalid.lifecycle_tail[marker + 12..end];
    let encoded_pos = payload
        .windows(encoded.len())
        .position(|window| window == encoded)
        .expect("OXOB typed body should contain the cleared-attacker vector");
    assert_eq!(&payload[encoded_pos..encoded_pos + encoded.len()], &encoded);
    let pos = cleared.iter().position(|id| *id == actor.0).unwrap();
    cleared[pos] = 0;
    let malformed = bincode_legacy::serialize(&cleared).unwrap();
    invalid.lifecycle_tail[marker + 12 + encoded_pos..marker + 12 + encoded_pos + malformed.len()]
        .copy_from_slice(&malformed);
    let before_frame = peer.get_current_frame();
    assert!(
        generals_main::save_load::SnapshotBuilder::new()
            .restore_from_snapshot(&invalid, &mut peer)
            .is_err()
    );
    assert_eq!(peer.get_current_frame(), before_frame);
    assert_eq!(
        peer.host_object(actor).unwrap().last_damage_source,
        Some(attacker)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );

    // Remove only the new trailing set to obtain the preceding v22 payload.
    let mut v22 = generals_main::save_load::SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    save_migration::detach_lifecycle_records(&mut v22);
    v22.lifecycle_tail.drain(end - encoded.len()..end);
    v22.lifecycle_tail[marker + 4..marker + 8].copy_from_slice(&22u32.to_le_bytes());
    v22.lifecycle_tail[marker + 8..marker + 12]
        .copy_from_slice(&((length - encoded.len()) as u32).to_le_bytes());
    // The current OXOB migration window starts at v27; v22 is obsolete and
    // must be rejected before touching the receiver.
    let v22_result = generals_main::save_load::SnapshotBuilder::new()
        .restore_from_snapshot(&v22, &mut peer);
    assert!(
        matches!(&v22_result, Err(generals_main::save_load::SaveLoadError::Corrupted(message)) if message == "unknown OXOB suffix version 22"),
        "unexpected v22 restore result: {v22_result:?}"
    );
    assert_eq!(peer.get_current_frame(), before_frame);
    assert_eq!(
        peer.host_object(actor).unwrap().last_damage_source,
        Some(attacker)
    );
    generals_main::save_load::SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut peer)
        .unwrap();
    let next_frame = timestamp.wrapping_add(3);
    peer.host_object_mut(actor).unwrap().take_damage_from(
        1.0,
        Some(attacker),
        next_frame,
        &mut generals_main::game_logic::HostHealthEvents::default(),
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        Some(attacker)
    );
    assert_eq!(
        world.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );
    assert_eq!(
        world.host_object(actor).unwrap().last_damage_source,
        Some(attacker)
    );
}

#[test]
fn retaliation_keeps_new_attacker_pending_while_chasing() {
    use generals_main::save_load::SnapshotBuilder;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, victim, actor, _) = world_with_options(&map, true, true, false);
    let player = world.get_player_mut(1).unwrap();
    player.is_human = true;
    player.alliance_team = 1;
    player.logical_retaliation_mode_enabled = true;
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    world.add_player(enemy);
    // Player 3 uses the same faction as the guard but is an enemy.
    let mut same_faction_enemy = Player::new(3, Team::USA, "Rival", false);
    same_faction_enemy.alliance_team = 3;
    world.add_player(same_faction_enemy);
    let original = world
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    let new_attacker = world
        .create_object_for_player("GroupUnit", 3, Vec3::new(50.0, 0.0, 40.0))
        .unwrap();
    assert!(world.should_retaliate_against_aggressor(victim, new_attacker));
    assert!(world.try_friends_retaliate(victim, original) > 0);
    world.set_current_frame(10);
    world.host_object_mut(actor).unwrap().take_damage_from(
        1.0,
        Some(new_attacker),
        10,
        &mut generals_main::game_logic::HostHealthEvents::default(),
    );
    assert_eq!(
        world.host_object(actor).unwrap().clearable_last_attacker(),
        Some(new_attacker)
    );
    world.tick_guard_retaliate_states().unwrap();
    assert_eq!(
        world.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(original)
    );
    assert_eq!(
        world.host_object(actor).unwrap().clearable_last_attacker(),
        Some(new_attacker)
    );
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&world).unwrap();
    let (mut peer, _, peer_actor, _) = world_with_options(&map, true, true, false);
    assert_eq!(actor, peer_actor);
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    peer.add_player(enemy);
    let mut same_faction_enemy = Player::new(3, Team::USA, "Rival", false);
    same_faction_enemy.alliance_team = 3;
    peer.add_player(same_faction_enemy);
    builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
    peer.tick_guard_retaliate_states().unwrap();
    assert_eq!(
        peer.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(original)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        Some(new_attacker)
    );
    // Original Inner and Outer attack children likewise do not run the
    // Return/Idle attacker condition. Restore each into the same peer.
    for phase in ["Inner", "Outer"] {
        let module = snapshot
            .objects
            .get_mut(&actor)
            .unwrap()
            .modules
            .get_mut("ReceivingBaseAI")
            .unwrap();
        let mut value = serde_json::to_value(&*module).unwrap();
        value["BaseAi"]["continuation"]["guard"]["chase_phase"] = phase.into();
        value["BaseAi"]["continuation"]["guard"]["chase_give_up_frame"] = serde_json::Value::Null;
        *module = serde_json::from_value(value).unwrap();
        builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
        peer.tick_guard_retaliate_states().unwrap();
        assert_eq!(
            peer.host_object(actor).unwrap().guard_retaliate_victim(),
            Some(original)
        );
        assert_eq!(
            peer.host_object(actor).unwrap().clearable_last_attacker(),
            Some(new_attacker)
        );
    }
    // Once the machine is back at Return/Idle, the original transition
    // consumes the pending attacker while retaining the Body damage record.
    let module = snapshot
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .get_mut("ReceivingBaseAI")
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["BaseAi"]["continuation"]["guard"]["chase_phase"] = "None".into();
    value["BaseAi"]["continuation"]["guard"]["chase_give_up_frame"] = serde_json::Value::Null;
    *module = serde_json::from_value(value).unwrap();
    builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
    peer.tick_guard_retaliate_states().unwrap();
    assert_eq!(
        peer.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(new_attacker)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );
    assert_eq!(
        peer.host_object(actor).unwrap().last_damage_source,
        Some(new_attacker)
    );
    // C++ healing replaces LastDamageInfo and clears m_lastDamageCleared.
    peer.host_object_mut(actor).unwrap().take_damage_from_typed(
        1.0,
        Some(original),
        generals_main::game_logic::combat::DamageType::Healing,
        13,
        &mut generals_main::game_logic::HostHealthEvents::default(),
    );
    assert_eq!(
        peer.host_object(actor).unwrap().last_damage_source,
        Some(original)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        Some(original)
    );
    // The C++ condition also checks isAbleToAttack before acquiring a source.
    builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
    peer.host_object_mut(actor).unwrap().status.weapons_jammed = true;
    peer.tick_guard_retaliate_states().unwrap();
    assert_eq!(
        peer.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(original)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );
    // Owner relationships do not bypass the weapon stealth gate.
    builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
    peer.host_object_mut(new_attacker).unwrap().status.stealthed = true;
    peer.host_object_mut(new_attacker).unwrap().status.detected = false;
    peer.tick_guard_retaliate_states().unwrap();
    assert_eq!(
        peer.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(original)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );

    // Different factions can be allies: the clearable hit is consumed but
    // must not start an attack on the allied source.
    builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
    let mut ally = Player::new(4, Team::China, "Ally", false);
    ally.alliance_team = 1;
    peer.add_player(ally);
    let allied_attacker = peer
        .create_object_for_player("GroupUnit", 4, Vec3::new(55.0, 0.0, 40.0))
        .unwrap();
    peer.host_object_mut(actor).unwrap().take_damage_from(
        1.0,
        Some(allied_attacker),
        13,
        &mut generals_main::game_logic::HostHealthEvents::default(),
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        Some(allied_attacker)
    );
    peer.tick_guard_retaliate_states().unwrap();
    assert_eq!(
        peer.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(original)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );
    assert_eq!(
        peer.host_object(actor).unwrap().last_damage_source,
        Some(allied_attacker)
    );

    assert_eq!(
        world.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(original)
    );
    assert_eq!(
        world.host_object(actor).unwrap().clearable_last_attacker(),
        Some(new_attacker)
    );
}

#[test]
fn guard_retaliation_load_restarts_the_original_chase_deadline() {
    use generals_main::save_load::SnapshotBuilder;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, victim, actor, _) = world_with_options(&map, true, true, false);
    let player = world.get_player_mut(1).unwrap();
    player.is_human = true;
    player.alliance_team = 1;
    player.logical_retaliation_mode_enabled = true;
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    world.add_player(enemy);
    let attacker = world
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    assert!(world.try_friends_retaliate(victim, attacker) > 0);
    let frames = world.host_guard_chase_unit_frames();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&world).unwrap();
    let module = snapshot
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .get_mut("ReceivingBaseAI")
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["BaseAi"]["continuation"]["guard"]["chase_give_up_frame"] = 1.into();
    *module = serde_json::from_value(value).unwrap();
    let expected = (snapshot.frame_number as u32).wrapping_add(frames);
    builder
        .restore_from_snapshot(&snapshot, &mut world)
        .unwrap();
    assert_eq!(
        world
            .host_object(actor)
            .unwrap()
            .guard_chase_give_up_frame(),
        Some(expected)
    );
    // Outer also reconstructs its deadline in C++ loadPostProcess.
    let module = snapshot
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .get_mut("ReceivingBaseAI")
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["BaseAi"]["continuation"]["guard"]["chase_phase"] = "Outer".into();
    *module = serde_json::from_value(value).unwrap();
    builder
        .restore_from_snapshot(&snapshot, &mut world)
        .unwrap();
    assert_eq!(
        world
            .host_object(actor)
            .unwrap()
            .guard_chase_give_up_frame(),
        Some(expected)
    );
}

#[test]
fn guard_aggressor_load_restarts_the_original_chase_deadline() {
    use generals_main::game_logic::GuardChasePhase;
    use generals_main::save_load::SnapshotBuilder;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, actor, _, _) = world_with_options(&map, true, true, false);
    let player = world.get_player_mut(1).unwrap();
    player.is_human = false;
    player.alliance_team = 1;
    world.add_ai_opponent(1, Team::USA, generals_main::ai::AIDifficulty::Hard);
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    world.add_player(enemy);
    guard_position(&mut world, "HuntTeam", "OwnedWaypoint");
    let attacker = world
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    world.host_object_mut(attacker).unwrap().health.current = 10_000.0;
    world.host_object_mut(actor).unwrap().last_damage_source = Some(attacker);
    for _ in 0..60 {
        world.update_with_dt(1.0 / 30.0);
        if world.host_object(actor).unwrap().guard_chase_phase() == GuardChasePhase::Aggressor {
            break;
        }
    }
    assert_eq!(
        world.host_object(actor).unwrap().guard_chase_phase(),
        GuardChasePhase::Aggressor
    );
    let frames = world.host_guard_chase_unit_frames();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&world).unwrap();
    let module = snapshot
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .get_mut("ReceivingBaseAI")
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["BaseAi"]["continuation"]["guard"]["chase_give_up_frame"] = 1.into();
    *module = serde_json::from_value(value).unwrap();
    let expected = (snapshot.frame_number as u32).wrapping_add(frames);
    builder
        .restore_from_snapshot(&snapshot, &mut world)
        .unwrap();
    assert_eq!(
        world
            .host_object(actor)
            .unwrap()
            .guard_chase_give_up_frame(),
        Some(expected)
    );
    // Outer also reconstructs its deadline in C++ loadPostProcess.
    let module = snapshot
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .get_mut("ReceivingBaseAI")
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["BaseAi"]["continuation"]["guard"]["chase_phase"] = "Outer".into();
    *module = serde_json::from_value(value).unwrap();
    builder
        .restore_from_snapshot(&snapshot, &mut world)
        .unwrap();
    assert_eq!(
        world
            .host_object(actor)
            .unwrap()
            .guard_chase_give_up_frame(),
        Some(expected)
    );
}

#[test]
fn guard_aggressor_attack_keeps_the_receiving_guard_parent() {
    use generals_main::game_logic::AIState;
    use generals_main::save_load::SnapshotBuilder;

    fn admit_players(world: &mut GameLogic) {
        let player = world.get_player_mut(1).unwrap();
        player.is_human = false;
        player.alliance_team = 1;
        world.add_ai_opponent(1, Team::USA, generals_main::ai::AIDifficulty::Hard);
        let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
        enemy.alliance_team = 2;
        world.add_player(enemy);
    }
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut owner, actor, _, _) = world_with_options(&map, true, true, false);
    let (mut peer, peer_actor, _, _) = world_with_options(&map, true, true, false);
    assert_eq!(actor, peer_actor);
    for world in [&mut owner, &mut peer] {
        admit_players(world);
        guard_position(world, "HuntTeam", "OwnedWaypoint");
    }
    let victim = owner
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    owner.host_object_mut(victim).unwrap().health.current = 10_000.0;
    owner.host_object_mut(actor).unwrap().last_damage_source = Some(victim);
    for _ in 0..60 {
        owner.update_with_dt(1.0 / 30.0);
        if owner.host_object(actor).unwrap().target == Some(victim) {
            break;
        }
    }
    assert_eq!(owner.host_object(actor).unwrap().target, Some(victim));
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let value = serde_json::to_value(&snapshot.objects[&actor].modules["ReceivingBaseAI"]).unwrap();
    let machine = &value["BaseAi"]["continuation"];
    assert_eq!(
        machine["ai_state"],
        serde_json::to_value(AIState::Attacking).unwrap()
    );
    assert_eq!(
        machine["parent"]["state"],
        serde_json::to_value(AIState::GuardingArea).unwrap()
    );
    assert!(
        !machine["attack_original_victim_pos"].is_null(),
        "Guard must enter the attack state, not only select its child"
    );
    let chase_phase = owner.host_object(actor).unwrap().guard_chase_phase();
    assert_ne!(
        chase_phase,
        generals_main::game_logic::GuardChasePhase::None
    );
    assert_eq!(
        peer.host_object(actor).unwrap().ai_state(),
        AIState::GuardingArea
    );
    builder
        .restore_from_snapshot(&snapshot, &mut owner)
        .unwrap();
    let (mut fresh, fresh_actor, _, _) = world_with_options(&map, true, true, false);
    admit_players(&mut fresh);
    assert_eq!(fresh_actor, actor);
    let bytes = bincode_legacy::serialize(&snapshot).unwrap();
    let decoded = bincode_legacy::deserialize(&bytes).unwrap();
    builder.restore_from_snapshot(&decoded, &mut fresh).unwrap();
    assert_eq!(
        fresh.host_object(actor).unwrap().guard_chase_phase(),
        chase_phase
    );
    assert!(
        fresh
            .host_object(actor)
            .unwrap()
            .guard_chase_give_up_frame()
            .is_some_and(|frame| frame > 0)
    );
    fresh.update_with_dt(1.0 / 30.0);
    assert_eq!(
        fresh.host_object(actor).unwrap().guard_chase_phase(),
        chase_phase
    );
    assert_eq!(fresh.host_object(actor).unwrap().target, Some(victim));
    assert_eq!(
        peer.host_object(actor).unwrap().guard_chase_phase(),
        generals_main::game_logic::GuardChasePhase::None
    );
    let mut invalid = builder.create_world_snapshot(&fresh).unwrap();
    let before_failed_load =
        serde_json::to_value(&invalid.objects[&actor].modules["ReceivingBaseAI"]).unwrap();
    let frame_before_failed_load = invalid.frame_number;
    let invalid_module = invalid
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .get_mut("ReceivingBaseAI")
        .unwrap();
    let mut invalid_value = serde_json::to_value(&*invalid_module).unwrap();
    invalid_value["BaseAi"]["continuation"]["guard"]["chase_phase"] = "None".into();
    invalid_value["BaseAi"]["continuation"]["guard"]["chase_give_up_frame"] = 1.into();
    *invalid_module = serde_json::from_value(invalid_value).unwrap();
    assert!(builder.restore_from_snapshot(&invalid, &mut fresh).is_err());
    assert_eq!(
        fresh.host_object(actor).unwrap().guard_chase_phase(),
        chase_phase
    );
    let after_failed_load = builder.create_world_snapshot(&fresh).unwrap();
    assert_eq!(after_failed_load.frame_number, frame_before_failed_load);
    assert_eq!(
        serde_json::to_value(&after_failed_load.objects[&actor].modules["ReceivingBaseAI"])
            .unwrap(),
        before_failed_load
    );
    fresh.reset();
    assert_eq!(
        owner.host_object(actor).unwrap().guard_chase_phase(),
        chase_phase
    );
    assert_eq!(
        peer.host_object(actor).unwrap().guard_chase_phase(),
        generals_main::game_logic::GuardChasePhase::None
    );
    let restored = builder.create_world_snapshot(&owner).unwrap();
    let mut expected = value;
    expected["BaseAi"]["continuation"]["guard"]["chase_give_up_frame"] = (snapshot.frame_number
        as u32)
        .wrapping_add(owner.host_guard_chase_unit_frames())
        .into();
    assert_eq!(
        serde_json::to_value(&restored.objects[&actor].modules["ReceivingBaseAI"]).unwrap(),
        expected
    );
    owner.destroy_object(victim).unwrap();
    owner.update_with_dt(1.0 / 30.0);
    assert_eq!(
        owner.host_object(actor).unwrap().ai_state(),
        AIState::GuardingArea
    );
    assert_eq!(owner.host_object(actor).unwrap().target, None);
    assert_eq!(
        peer.host_object(actor).unwrap().ai_state(),
        AIState::GuardingArea
    );
}

#[test]
fn hunt_scan_refreshes_goal_without_replacing_a_running_child() {
    use generals_main::game_logic::AIState;
    use generals_main::save_load::SnapshotBuilder;

    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut source, actor, _, _) = world_with_options(&map, true, true, false);
    fn admit_players(world: &mut GameLogic) {
        let player = world.get_player_mut(1).unwrap();
        player.is_human = false;
        player.alliance_team = 1;
        player.units_should_hunt = true;
        world.add_ai_opponent(1, Team::USA, generals_main::ai::AIDifficulty::Hard);
        let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
        enemy.alliance_team = 2;
        world.add_player(enemy);
    }
    admit_players(&mut source);
    let victim = source
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    hunt(&mut source);

    let builder = SnapshotBuilder::new();
    let mut saved = builder.create_world_snapshot(&source).unwrap();
    let module = saved
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .get_mut("ReceivingBaseAI")
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["BaseAi"]["continuation"]["ai_state"] = serde_json::to_value(AIState::Moving).unwrap();
    *module = serde_json::from_value(value).unwrap();
    builder.restore_from_snapshot(&saved, &mut source).unwrap();
    let (mut peer, peer_actor, _, _) = world_with_options(&map, true, true, false);
    admit_players(&mut peer);
    assert_eq!(actor, peer_actor);
    builder.restore_from_snapshot(&saved, &mut peer).unwrap();
    for _ in 0..35 {
        source.update_with_dt(1.0 / 30.0);
        let result = builder.create_world_snapshot(&source).unwrap();
        let continuation =
            serde_json::to_value(&result.objects[&actor].modules["ReceivingBaseAI"]).unwrap();
        if continuation["BaseAi"]["continuation"]["goals"]["object"]
            == serde_json::to_value(victim).unwrap()
        {
            break;
        }
    }

    let result = builder.create_world_snapshot(&source).unwrap();
    let continuation =
        serde_json::to_value(&result.objects[&actor].modules["ReceivingBaseAI"]).unwrap();
    let machine = &continuation["BaseAi"]["continuation"];
    assert_eq!(
        machine["ai_state"],
        serde_json::to_value(AIState::Moving).unwrap()
    );
    assert_eq!(
        machine["goals"]["object"],
        serde_json::to_value(victim).unwrap()
    );
    let peer_snapshot = builder.create_world_snapshot(&peer).unwrap();
    assert_eq!(
        serde_json::to_value(&peer_snapshot.objects[&actor].modules["ReceivingBaseAI"]).unwrap(),
        serde_json::to_value(&saved.objects[&actor].modules["ReceivingBaseAI"]).unwrap(),
    );
    builder.restore_from_snapshot(&result, &mut peer).unwrap();
    let restored = builder.create_world_snapshot(&peer).unwrap();
    assert_eq!(
        serde_json::to_value(&restored.objects[&actor].modules["ReceivingBaseAI"]).unwrap(),
        continuation,
    );

    source.destroy_object(victim).unwrap();
    for _ in 0..35 {
        source.update_with_dt(1.0 / 30.0);
    }
    let cleared = builder.create_world_snapshot(&source).unwrap();
    let cleared =
        serde_json::to_value(&cleared.objects[&actor].modules["ReceivingBaseAI"]).unwrap();
    assert_eq!(
        cleared["BaseAi"]["continuation"]["ai_state"],
        serde_json::to_value(AIState::Moving).unwrap()
    );
    assert!(cleared["BaseAi"]["continuation"]["goals"]["object"].is_null());
}

#[test]
fn hunt_scan_retargets_a_running_attack_without_reentering_it() {
    use generals_main::game_logic::AIState;
    use generals_main::save_load::SnapshotBuilder;

    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, actor, _, _) = world_with_options(&map, true, true, false);
    let player = world.get_player_mut(1).unwrap();
    player.is_human = false;
    player.alliance_team = 1;
    player.units_should_hunt = true;
    world.add_ai_opponent(1, Team::USA, generals_main::ai::AIDifficulty::Hard);
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    world.add_player(enemy);
    let first = world
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    world.host_object_mut(first).unwrap().health.current = 10_000.0;
    hunt(&mut world);
    for _ in 0..240 {
        let unit = world.host_object(actor).unwrap();
        if unit.target == Some(first)
            && (unit.status.is_aiming_weapon || unit.status.is_firing_weapon)
        {
            break;
        }
        world.update_with_dt(1.0 / 30.0);
    }
    assert_eq!(world.host_object(actor).unwrap().target, Some(first));
    let builder = SnapshotBuilder::new();
    let before = builder.create_world_snapshot(&world).unwrap();
    let before = serde_json::to_value(&before.objects[&actor].modules["ReceivingBaseAI"]).unwrap();
    let original_position = before["BaseAi"]["continuation"]["attack_original_victim_pos"].clone();
    assert!(!original_position.is_null());
    let near = world.host_object(actor).unwrap().get_position() + Vec3::new(5.0, 0.0, 0.0);
    let second = world
        .create_object_for_player("GroupUnit", 2, near)
        .unwrap();
    world.host_object_mut(second).unwrap().health.current = 10_000.0;
    for _ in 0..120 {
        world.update_with_dt(1.0 / 30.0);
        if world.host_object(actor).unwrap().target == Some(second) {
            break;
        }
    }
    assert_eq!(world.host_object(actor).unwrap().target, Some(second));
    let after = builder.create_world_snapshot(&world).unwrap();
    let after = serde_json::to_value(&after.objects[&actor].modules["ReceivingBaseAI"]).unwrap();
    let machine = &after["BaseAi"]["continuation"];
    assert_eq!(
        machine["ai_state"],
        serde_json::to_value(AIState::Attacking).unwrap()
    );
    assert_eq!(
        machine["parent"]["state"],
        serde_json::to_value(AIState::Hunting).unwrap()
    );
    assert_eq!(machine["attack_original_victim_pos"], original_position);
}

#[test]
fn locked_hunt_parent_allows_child_attack_to_finish() {
    use generals_main::game_logic::{AIState, ObjectAudio, SessionAudio};
    use generals_main::save_load::{SnapshotBuilder, WorldSnapshot};

    fn machine(snapshot: &WorldSnapshot, id: ObjectId) -> serde_json::Value {
        let module = snapshot.objects[&id]
            .modules
            .get("ReceivingBaseAI")
            .unwrap();
        serde_json::to_value(module).unwrap()["BaseAi"]["continuation"].clone()
    }
    fn admit_players(session: &mut GameLogic) {
        let player = session.get_player_mut(1).unwrap();
        player.is_human = false;
        player.alliance_team = 1;
        player.units_should_hunt = true;
        session.add_ai_opponent(1, Team::USA, generals_main::ai::AIDifficulty::Hard);
        let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
        enemy.alliance_team = 2;
        session.add_player(enemy);
    }

    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut source, actor, _, _) = world_with_options(&map, true, true, false);
    admit_players(&mut source);
    let victim = source
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    let target = source.host_object_mut(victim).unwrap();
    target.health.current = 10_000.0;
    target.health.maximum = 10_000.0;
    hunt(&mut source);
    for _ in 0..240 {
        let unit = source.host_object(actor).unwrap();
        if unit.target == Some(victim)
            && (unit.status.is_aiming_weapon || unit.status.is_firing_weapon)
        {
            break;
        }
        source.update_with_dt(1.0 / 30.0);
    }
    let unit = source.host_object(actor).unwrap();
    assert_eq!(unit.target, Some(victim));
    assert!(unit.status.is_aiming_weapon || unit.status.is_firing_weapon);
    let builder = SnapshotBuilder::new();
    let mut saved = builder.create_world_snapshot(&source).unwrap();
    let before = machine(&saved, actor);
    assert_eq!(
        before["ai_state"],
        serde_json::to_value(AIState::Attacking).unwrap()
    );
    assert_eq!(
        before["parent"]["state"],
        serde_json::to_value(AIState::Hunting).unwrap()
    );
    let module = saved
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .get_mut("ReceivingBaseAI")
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["BaseAi"]["continuation"]["locked"] = true.into();
    *module = serde_json::from_value(value).unwrap();
    let (mut receiver, receiver_id, _, _) = world_with_options(&map, true, true, false);
    let (mut peer, peer_id, _, _) = world_with_options(&map, true, true, false);
    admit_players(&mut receiver);
    admit_players(&mut peer);
    assert_eq!((actor, actor), (receiver_id, peer_id));
    builder
        .restore_from_snapshot(&saved, &mut receiver)
        .unwrap();
    builder.restore_from_snapshot(&saved, &mut peer).unwrap();
    receiver.destroy_object(victim).unwrap();
    receiver.update_with_dt(1.0 / 30.0);
    let after = builder.create_world_snapshot(&receiver).unwrap();
    let body = machine(&after, actor);
    assert_eq!(
        body["ai_state"],
        serde_json::to_value(AIState::Idle).unwrap()
    );
    assert_eq!(
        body["parent"]["state"],
        serde_json::to_value(AIState::Hunting).unwrap()
    );
    assert!(receiver.host_object(actor).unwrap().is_hunting());
    assert_eq!(
        machine(&builder.create_world_snapshot(&peer).unwrap(), actor),
        machine(&saved, actor)
    );
    let mut audio = SessionAudio::default();
    let frame = receiver.get_current_frame() as u32;
    receiver
        .host_object_mut(actor)
        .unwrap()
        .set_ai_state(AIState::Idle, frame, &mut ObjectAudio::queue(&mut audio));
    assert!(receiver.host_object(actor).unwrap().is_hunting());
    let (mut reloaded, reloaded_id, _, _) = world_with_options(&map, true, true, false);
    admit_players(&mut reloaded);
    assert_eq!(reloaded_id, actor);
    builder
        .restore_from_snapshot(&after, &mut reloaded)
        .unwrap();
    assert_eq!(
        machine(&builder.create_world_snapshot(&reloaded).unwrap(), actor),
        body
    );
    let frame = reloaded.get_current_frame() as u32;
    reloaded
        .host_object_mut(actor)
        .unwrap()
        .set_ai_state(AIState::Idle, frame, &mut ObjectAudio::queue(&mut audio));
    assert!(reloaded.host_object(actor).unwrap().is_hunting());
}

#[test]
fn guard_replacement_saves_only_the_active_type_in_each_session() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file_with_area(root.path(), 0);
    let (mut owner, first, _, inert) = world(&map);
    let (mut peer, peer_first, _, _) = world(&map);
    assert_eq!(first, peer_first);
    guard_position(&mut owner, "HuntTeam", "OwnedWaypoint");
    guard_area(&mut peer, "HuntTeam", "InnerPerimeter1");
    guard_object(&mut owner, "HuntTeam", "Inert");
    assert_eq!(
        owner.host_object(first).unwrap().guard_target(),
        Some(inert)
    );
    let builder = generals_main::save_load::snapshot::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&owner).unwrap();
    let peer_saved = builder.create_world_snapshot(&peer).unwrap();
    let types = |snapshot: &generals_main::save_load::snapshot::WorldSnapshot| {
        let payload =
            serde_json::to_value(&snapshot.objects[&first].modules["ReceivingBaseAI"]).unwrap();
        payload["BaseAi"]["continuation"]["guard_target_types"].clone()
    };
    assert_eq!(types(&saved), serde_json::json!(["Object", "None"]));
    assert_eq!(types(&peer_saved), serde_json::json!(["Area", "None"]));
    let (mut loaded, _, _, _) = world(&map);
    builder.restore_from_snapshot(&saved, &mut loaded).unwrap();
    assert_eq!(
        loaded.host_object(first).unwrap().guard_target(),
        Some(inert)
    );
    assert_eq!(
        types(&builder.create_world_snapshot(&loaded).unwrap()),
        serde_json::json!(["Object", "None"])
    );
}

#[test]
fn repeated_direct_guard_assignment_does_not_save_a_phantom_pending_type() {
    use generals_main::game_logic::{ObjectAudio, SessionAudio};
    let root = tempfile::tempdir().unwrap();
    let map = map_file_with_area(root.path(), 0);
    let (mut owner, first, _, _) = world(&map);
    let mut audio = SessionAudio::default();
    let frame = owner.get_current_frame() as u32;
    let actor = owner.host_object_mut(first).unwrap();
    actor.set_guard_position(
        Some(Vec3::new(10., 0., 20.)),
        frame,
        &mut ObjectAudio::queue(&mut audio),
    );
    actor.set_guard_position(
        Some(Vec3::new(30., 0., 40.)),
        frame,
        &mut ObjectAudio::queue(&mut audio),
    );
    let saved = generals_main::save_load::snapshot::SnapshotBuilder::new()
        .create_world_snapshot(&owner)
        .unwrap();
    let payload = serde_json::to_value(&saved.objects[&first].modules["ReceivingBaseAI"]).unwrap();
    assert_eq!(
        payload["BaseAi"]["continuation"]["guard_target_types"],
        serde_json::json!(["Location", "None"])
    );
}

#[test]
fn versioned_guard_continuation_distinguishes_pending_from_old_history() {
    use generals_main::save_load::snapshot::ModuleSnapshot;
    use generals_main::save_load::{
        XferData,
        xfer::{XferLoad, XferSave},
    };
    use std::io::Cursor;

    let root = tempfile::tempdir().unwrap();
    let map = map_file_with_area(root.path(), 0);
    let (mut owner, first, _, _) = world(&map);
    guard_position(&mut owner, "HuntTeam", "OwnedWaypoint");
    let saved = generals_main::save_load::snapshot::SnapshotBuilder::new()
        .create_world_snapshot(&owner)
        .unwrap();
    let mut json = serde_json::to_value(&saved.objects[&first].modules["ReceivingBaseAI"]).unwrap();
    json["BaseAi"]["continuation"]["guard_target_types"] =
        serde_json::json!(["Location", "Object"]);
    let ModuleSnapshot::BaseAi(mut capsule) = serde_json::from_value(json).unwrap() else {
        panic!("BaseAI capsule")
    };
    let mut buffer = Cursor::new(Vec::new());
    capsule.xfer(&mut XferSave::new(&mut buffer)).unwrap();
    let current = buffer.into_inner();
    assert_eq!(current[0], 3);
    for (version, expected) in [(3, "Object"), (2, "None")] {
        let mut bytes = current.clone();
        // Version 2 and 3 use the same length-prefixed JSON envelope. This
        // builds an explicit v2 control, not a historical save-file fixture.
        bytes[0] = version;
        let mut loaded = capsule.clone();
        loaded.xfer(&mut XferLoad::new(Cursor::new(bytes))).unwrap();
        let json = serde_json::to_value(ModuleSnapshot::BaseAi(loaded.clone())).unwrap();
        assert_eq!(
            json["BaseAi"]["continuation"]["guard_target_types"],
            serde_json::json!(["Location", expected])
        );
        let mut decoded_world: generals_main::save_load::snapshot::WorldSnapshot =
            bincode_legacy::deserialize(&bincode_legacy::serialize(&saved).unwrap()).unwrap();
        decoded_world
            .objects
            .get_mut(&first)
            .unwrap()
            .modules
            .insert("ReceivingBaseAI".into(), ModuleSnapshot::BaseAi(loaded));
        let (mut receiver, _, _, _) = world(&map);
        let builder = generals_main::save_load::snapshot::SnapshotBuilder::new();
        builder
            .restore_from_snapshot(&decoded_world, &mut receiver)
            .unwrap();
        let roundtrip = builder.create_world_snapshot(&receiver).unwrap();
        let json =
            serde_json::to_value(&roundtrip.objects[&first].modules["ReceivingBaseAI"]).unwrap();
        assert_eq!(
            json["BaseAi"]["continuation"]["guard_target_types"],
            serde_json::json!(["Location", expected])
        );
    }
}

#[test]
fn same_named_teams_own_independent_targets_through_retaliation_and_restore() {
    use generals_main::game_logic::{ObjectAudio, SessionAudio, host_attack_log::AttackEvents};
    use generals_main::save_load::snapshot::{
        apply_pending_player_team_chunks, stamp_player_team_chunks,
    };
    let root = tempfile::tempdir().unwrap();
    let map = map_file_with_area(root.path(), 0);
    let (mut owner, first, second, inert) = world(&map);
    let (mut peer, peer_first, peer_second, peer_inert) = world(&map);
    assert_eq!(
        (first, second, inert),
        (peer_first, peer_second, peer_inert)
    );
    for session in [&mut owner, &mut peer] {
        let mut chunks = stamp_player_team_chunks(session).unwrap();
        let teams = chunks.teams.as_mut().unwrap();
        let original = teams
            .teams
            .iter_mut()
            .find(|team| team.team_name == "HuntTeam")
            .unwrap();
        original.members = Some(vec![first.0]);
        original.common_attack_target = Some(inert.0);
        let mut other = original.clone();
        other.team_id = 99999;
        other.members = Some(vec![second.0]);
        other.common_attack_target = Some(first.0);
        teams.teams.push(other);
        teams.unique_team_id = teams.unique_team_id.max(100000);
        apply_pending_player_team_chunks(session, &chunks).unwrap();
    }
    let targets = |session: &GameLogic| {
        let mut teams: Vec<_> = stamp_player_team_chunks(session)
            .unwrap()
            .teams
            .unwrap()
            .teams
            .into_iter()
            .filter(|team| team.team_name == "HuntTeam")
            .collect();
        teams.sort_by_key(|team| team.team_id);
        assert_eq!(teams.len(), 2);
        assert_ne!(teams[0].team_id, teams[1].team_id);
        teams
            .into_iter()
            .map(|team| (team.members.unwrap(), team.common_attack_target))
            .collect::<Vec<_>>()
    };
    let before = targets(&owner);
    assert!(
        before
            .iter()
            .any(|(members, target)| members == &[first.0] && *target == Some(inert.0))
    );
    assert!(
        before
            .iter()
            .any(|(members, target)| members == &[second.0] && *target == Some(first.0))
    );
    let mut audio = SessionAudio::default();
    let mut attacks = AttackEvents::default();
    let frame = owner.get_current_frame() as u32;
    owner.host_object_mut(first).unwrap().begin_guard_retaliate(
        inert,
        None,
        None,
        frame,
        &mut attacks,
        &mut ObjectAudio::queue(&mut audio),
    );
    assert!(owner.unit_command_guard_position(first, Vec3::new(10., 0., 20.)));
    let after = targets(&owner);
    assert!(
        after
            .iter()
            .any(|(members, target)| members == &[first.0] && target.is_none())
    );
    assert!(
        after
            .iter()
            .any(|(members, target)| members == &[second.0] && *target == Some(first.0))
    );
    assert_eq!(targets(&peer), before);
    let builder = generals_main::save_load::snapshot::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&owner).unwrap();
    let bytes = bincode_legacy::serialize(&saved).unwrap();
    let decoded = bincode_legacy::deserialize(&bytes).unwrap();
    let (mut restored, _, _, _) = world(&map);
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(targets(&restored), after);
    assert_eq!(targets(&peer), before);
}

#[test]
fn firing_publishes_a_team_target_without_overwriting_an_existing_one() {
    use generals_main::save_load::snapshot::{
        apply_pending_player_team_chunks, stamp_player_team_chunks,
    };

    let root = tempfile::tempdir().unwrap();
    let path = map_file_with_options(root.path(), 0, true);
    let (mut owner, first, _, _) = world_with_options(&path, false, true, false);
    let (mut peer, peer_first, _, _) = world_with_options(&path, false, true, false);
    assert_eq!(first, peer_first);
    for session in [&mut owner, &mut peer] {
        let controller = session.get_player_mut(1).unwrap();
        controller.is_human = false;
        controller.alliance_team = 1;
        session.add_ai_opponent(1, Team::USA, generals_main::ai::AIDifficulty::Hard);
        let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
        enemy.alliance_team = 2;
        session.add_player(enemy);
    }
    let victim = owner
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    let other = owner
        .create_object_for_player("GroupUnit", 2, Vec3::new(55.0, 0.0, 40.0))
        .unwrap();
    assert_eq!(
        victim,
        peer.create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
            .unwrap()
    );
    assert_eq!(
        other,
        peer.create_object_for_player("GroupUnit", 2, Vec3::new(55.0, 0.0, 40.0))
            .unwrap()
    );
    // Team.cpp checks EFFECTIVELY_DEAD, not the host's broader is_alive().
    // A retained rubble object without that bit is still a Team target.
    peer.host_object_mut(other).unwrap().status.keep_as_rubble = true;
    assert!(!peer.host_object(other).unwrap().status.effectively_dead);
    owner
        .host_object_mut(other)
        .unwrap()
        .status
        .effectively_dead = true;
    let target = |world: &GameLogic| {
        stamp_player_team_chunks(world)
            .unwrap()
            .teams
            .unwrap()
            .teams
            .into_iter()
            .find(|team| {
                team.members
                    .as_ref()
                    .is_some_and(|members| members.contains(&first.0))
            })
            .unwrap()
            .common_attack_target
    };
    for session in [&mut owner, &mut peer] {
        let mut chunks = stamp_player_team_chunks(session).unwrap();
        chunks
            .teams
            .as_mut()
            .unwrap()
            .teams
            .iter_mut()
            .find(|team| {
                team.members
                    .as_ref()
                    .is_some_and(|members| members.contains(&first.0))
            })
            .unwrap()
            .common_attack_target = Some(other.0);
        apply_pending_player_team_chunks(session, &chunks).unwrap();
    }
    assert!(owner.unit_command_attack(first, victim).unwrap());
    assert!(peer.unit_command_attack(first, victim).unwrap());
    assert_eq!(
        target(&owner),
        Some(other.0),
        "ordering an attack must not publish before the firing state"
    );
    for _ in 0..120 {
        owner.tick_logic_frame(1.0 / 30.0, None, Some(1));
        peer.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if target(&owner) == Some(victim.0) {
            break;
        }
    }
    assert!(owner.host_object(other).unwrap().status.effectively_dead);
    assert_eq!(target(&owner), Some(victim.0));
    assert!(peer.host_object(first).unwrap().status.is_firing_weapon);
    assert_eq!(
        target(&peer),
        Some(other.0),
        "a valid existing Team target must not be overwritten"
    );
}

#[test]
fn team_common_target_respects_controller_difficulty_and_peer_reset() {
    use generals_main::ai::AIDifficulty;
    use generals_main::save_load::snapshot::stamp_player_team_chunks;

    fn setup(
        path: &std::path::Path,
        human: bool,
        difficulty: AIDifficulty,
    ) -> (GameLogic, ObjectId, ObjectId) {
        let (mut world, actor, _, _) = world_with_options(path, false, true, false);
        let player = world.get_player_mut(1).unwrap();
        player.is_human = human;
        player.alliance_team = 1;
        world.add_ai_opponent(1, Team::USA, difficulty);
        let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
        enemy.alliance_team = 2;
        world.add_player(enemy);
        let victim = world
            .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
            .unwrap();
        assert!(world.unit_command_attack(actor, victim).unwrap());
        (world, actor, victim)
    }
    fn team_target(world: &GameLogic, actor: ObjectId) -> Option<u32> {
        stamp_player_team_chunks(world)
            .unwrap()
            .teams
            .unwrap()
            .teams
            .into_iter()
            .find(|team| {
                team.members
                    .as_ref()
                    .is_some_and(|members| members.contains(&actor.0))
            })
            .expect("receiving Team")
            .common_attack_target
    }
    let root = tempfile::tempdir().unwrap();
    let path = map_file_with_options(root.path(), 0, true);
    let (mut hard, actor, victim) = setup(&path, false, AIDifficulty::Hard);
    let (mut easy, easy_actor, easy_victim) = setup(&path, false, AIDifficulty::Easy);
    let (mut human, human_actor, human_victim) = setup(&path, true, AIDifficulty::Hard);
    assert_eq!((actor, victim), (easy_actor, easy_victim));
    assert_eq!((actor, victim), (human_actor, human_victim));
    let mut fired = [false; 3];
    for _ in 0..120 {
        for (i, session) in [&mut hard, &mut easy, &mut human].into_iter().enumerate() {
            session.tick_logic_frame(1.0 / 30.0, None, Some(1));
            fired[i] |= session.host_object(actor).unwrap().status.is_firing_weapon;
        }
        if fired.iter().all(|value| *value) {
            break;
        }
    }
    assert_eq!(fired, [true; 3], "all three attacks must reach firing");
    assert_eq!(team_target(&hard, actor), Some(victim.0));
    assert_eq!(team_target(&easy, actor), None);
    assert_eq!(team_target(&human, actor), None);
    easy.reset();
    human.reset();
    assert_eq!(team_target(&hard, actor), Some(victim.0));
    hard.reset();
    assert!(hard.host_object(actor).is_none());
    assert!(
        stamp_player_team_chunks(&hard)
            .unwrap()
            .teams
            .unwrap()
            .teams
            .iter()
            .all(|team| team.common_attack_target.is_none())
    );
}

#[test]
fn changed_sleep_mood_is_rechecked_on_firing_except_for_humans_and_mobs() {
    use generals_main::ai::AIDifficulty;
    use generals_main::game_logic::host_strategy_center::HostAiAttitude;
    use generals_main::save_load::snapshot::stamp_player_team_chunks;

    fn setup(path: &std::path::Path, human: bool, mob: bool) -> (GameLogic, ObjectId, ObjectId) {
        let (mut world, actor, _, _) = world_with_options(path, false, true, mob);
        let player = world.get_player_mut(1).unwrap();
        player.is_human = human;
        player.alliance_team = 1;
        world.add_ai_opponent(1, Team::USA, AIDifficulty::Hard);
        let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
        enemy.alliance_team = 2;
        world.add_player(enemy);
        let victim = world
            .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
            .unwrap();
        assert!(world.unit_command_attack(actor, victim).unwrap());
        world
            .host_object_mut(actor)
            .unwrap()
            .set_ai_attitude(HostAiAttitude::Sleep);
        (world, actor, victim)
    }
    fn common_target(world: &GameLogic, actor: ObjectId) -> Option<u32> {
        stamp_player_team_chunks(world)
            .unwrap()
            .teams
            .unwrap()
            .teams
            .into_iter()
            .find(|team| {
                team.members
                    .as_ref()
                    .is_some_and(|members| members.contains(&actor.0))
            })
            .expect("receiving Team")
            .common_attack_target
    }
    let root = tempfile::tempdir().unwrap();
    let path = map_file_with_options(root.path(), 0, true);
    let (mut ai, actor, victim) = setup(&path, false, false);
    let (mut human, human_actor, human_victim) = setup(&path, true, false);
    let (mut mob, mob_actor, mob_victim) = setup(&path, false, true);
    assert!(
        mob.host_object(mob_actor)
            .unwrap()
            .is_kind_of(generals_main::game_logic::KindOf::IgnoredInGui),
        "mob fixture must carry ignored-in-GUI kind"
    );
    assert_eq!((actor, victim), (human_actor, human_victim));
    assert_eq!((actor, victim), (mob_actor, mob_victim));
    let mut fired = [false; 3];
    for _ in 0..120 {
        for (i, world) in [&mut ai, &mut human, &mut mob].into_iter().enumerate() {
            world.tick_logic_frame(1.0 / 30.0, None, Some(1));
            fired[i] |= world.host_object(actor).unwrap().status.is_firing_weapon;
        }
        if fired[1] && fired[2] {
            break;
        }
    }
    assert_eq!(
        fired,
        [false, true, true],
        "only the sleeping non-mob AI must refuse firing"
    );
    assert_eq!(common_target(&ai, actor), None);
    assert_eq!(common_target(&mob, actor), Some(victim.0));
}

#[test]
fn move_mood_uses_the_controlling_player_not_the_local_player() {
    use generals_main::game_logic::{AIState, host_strategy_center::HostAiAttitude};
    let root = tempfile::tempdir().unwrap();
    let path = map_file(root.path());
    let (mut owner, _, _, _) = world(&path);
    let (mut peer, _, _, _) = world(&path);
    for session in [&mut owner, &mut peer] {
        session.add_player(Player::new(2, Team::USA, "RemoteHuman", true));
        session.add_player(Player::new(3, Team::USA, "Computer", false));
    }
    let human = owner
        .create_object_for_player("GroupUnit", 2, Vec3::ZERO)
        .unwrap();
    let computer = owner
        .create_object_for_player("GroupUnit", 3, Vec3::ZERO)
        .unwrap();
    assert_eq!(
        human,
        peer.create_object_for_player("GroupUnit", 2, Vec3::ZERO)
            .unwrap()
    );
    assert_eq!(
        computer,
        peer.create_object_for_player("GroupUnit", 3, Vec3::ZERO)
            .unwrap()
    );
    for session in [&mut owner, &mut peer] {
        for id in [human, computer] {
            session
                .host_object_mut(id)
                .unwrap()
                .set_ai_attitude(HostAiAttitude::Alert);
        }
    }
    assert_eq!(
        owner.mood_adjusted_move_state(human, AIState::Moving),
        AIState::Moving
    );
    assert_eq!(
        owner.mood_adjusted_move_state(computer, AIState::Moving),
        AIState::AttackMoving
    );
    peer.get_player_mut(2).unwrap().is_human = false;
    assert_eq!(
        peer.mood_adjusted_move_state(human, AIState::Moving),
        AIState::AttackMoving
    );
    assert_eq!(
        owner.mood_adjusted_move_state(human, AIState::Moving),
        AIState::Moving
    );
}
