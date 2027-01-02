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
use generals_main::game_logic::ScriptInterpreter;
use generals_sim::scripting::{
    program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    },
};
use generals_main::command_system::{CommandType, GameCommand, ModifierKeys};
use generals_main::game_logic::{GameLogic, GameMode, ObjectId, Player, Team};
use glam::Vec3;
use std::time::{Duration, UNIX_EPOCH};

#[path = "common/player_slots.rs"]
mod player_slots;

fn add_controller(
    world: &mut GameLogic,
    team: Team,
    name: &str,
    human: bool,
    alliance: Option<i32>,
) -> u32 {
    let [id] = player_slots::free_player_ids(world);
    let mut player = Player::new(id, team, name, human);
    if let Some(alliance) = alliance {
        player.alliance_team = alliance;
    }
    world.add_player(player);
    id
}

fn add_enemy(world: &mut GameLogic) -> u32 {
    add_controller(world, Team::GLA, "Enemy", false, Some(2))
}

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
        // Give Guard a tick to consume each hit before the next discharge
        // can publish another last-attacker event in the combat phase.
        weapon.min_delay_between_shots = 30;
        weapon.max_delay_between_shots = 30;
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
        object.identity.name = name.into();
        object.identity.team_instance_name = "HuntTeam".into();
        world.activate_team_for_host_object(id);
    }
    world
        .host_object_mut(first)
        .unwrap()
        .set_formation(17, glam::Vec2::new(5.0, -7.0));
    (world, first, second, inert)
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
    let engine = generals_main::game_logic::detached_script_interpreter();
    engine
        .install_script_list(side_index, Some(Box::new(scripts)), |lo, _| lo, |_| None)
        .unwrap();
    world
        .advance_script_frame_with(&engine)
        .unwrap();
}

fn hunt(world: &mut GameLogic) {
    run_action(
        world,
        ScriptActionType::TeamHunt,
        Parameter::with_string(ParameterType::Team, "HuntTeam".into()),
    );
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

#[path = "ai_group_session_owner/team_orders.rs"]
mod team_orders;
#[path = "ai_group_session_owner/guard_and_movement.rs"]
mod guard_and_movement;
#[path = "ai_group_session_owner/retaliation.rs"]
mod retaliation;
#[path = "ai_group_session_owner/hunt_and_guard_state.rs"]
mod hunt_and_guard_state;
#[path = "ai_group_session_owner/targeting_and_mood.rs"]
mod targeting_and_mood;
