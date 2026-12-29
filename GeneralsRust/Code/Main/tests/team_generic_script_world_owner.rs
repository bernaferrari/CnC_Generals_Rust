use game_engine::common::dict::Dict;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::DataChunkOutput;
use game_engine::common::well_known_keys::{
    key_player_faction, key_player_is_human, key_player_name, key_team_executes_actions_on_create,
    key_team_generic_script_hook, key_team_is_singleton, key_team_name, key_team_owner,
    key_team_production_condition, key_team_production_priority, key_team_unit_max_count1,
    key_team_unit_min_count1, key_team_unit_type1,
};
use game_engine::common::{ini::INILoadType, rts::player_template::PlayerTemplateStore};
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList, THIS_PLAYER,
};
use gamelogic::scripting::engine::ScriptEngine;
use generals_sim::sides::SidesList;
use generals_main::game_logic::{GameLogic, GameMode, ObjectId};
use generals_main::save_load::SaveFileManager;

const TEAM: &str = "ReceivingGenericTeam";
const SCRIPT: &str = "ReceivingGenericGive";
const UNIT: &str = "ReceivingGenericUnit";

fn map_file(root: &std::path::Path, amount: i32) -> std::path::PathBuf {
    map_file_with_condition(root, amount, ConditionType::ConditionTrue)
}

fn map_file_with_condition(
    root: &std::path::Path,
    amount: i32,
    condition: ConditionType,
) -> std::path::PathBuf {
    authored_map_file(root, amount, condition, false, true)
}

fn map_with_factory_money_callbacks(root: &std::path::Path, amount: i32) -> std::path::PathBuf {
    authored_map_file(root, amount, ConditionType::ConditionTrue, true, false)
}

fn authored_map_file(
    root: &std::path::Path,
    amount: i32,
    condition: ConditionType,
    factory_money_callbacks: bool,
    include_member: bool,
) -> std::path::PathBuf {
    let include_factory = factory_money_callbacks && !include_member;
    let mut sides = SidesList::new();
    let mut player = Dict::new();
    player.set_ascii_string(key_player_name(), "Owner");
    player.set_ascii_string(key_player_faction(), "FactionAmerica");
    player.set_bool(key_player_is_human(), !include_factory);
    sides.add_side(&player);
    if include_factory {
        // A separate local human keeps the authored Owner on the AI path.
        let mut observer = Dict::new();
        observer.set_ascii_string(key_player_name(), "LocalPlayer");
        observer.set_ascii_string(key_player_faction(), "FactionAmerica");
        observer.set_bool(key_player_is_human(), true);
        sides.add_side(&observer);
    }

    let mut team = Dict::new();
    team.set_ascii_string(key_team_name(), TEAM);
    team.set_ascii_string(key_team_owner(), "Owner");
    team.set_bool(key_team_is_singleton(), !factory_money_callbacks);
    if factory_money_callbacks {
        team.set_ascii_string(key_team_production_condition(), SCRIPT);
        team.set_bool(key_team_executes_actions_on_create(), true);
        team.set_ascii_string(key_team_unit_type1(), "AmericaInfantryRanger");
        team.set_int(key_team_unit_min_count1(), 1);
        team.set_int(key_team_unit_max_count1(), 1);
    }
    let generic_hook = NameKeyGenerator::name_to_key(&format!(
        "{}0",
        NameKeyGenerator::key_to_name(key_team_generic_script_hook()).unwrap()
    ));
    team.set_ascii_string(generic_hook, SCRIPT);
    sides.add_team(&team);

    let mut action = ScriptAction::new(ScriptActionType::PlayerGiveMoney);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Side,
            if factory_money_callbacks {
                "Owner".into()
            } else {
                THIS_PLAYER.into()
            },
        ))
        .unwrap();
    action
        .add_parameter(Parameter::with_int(ParameterType::Int, amount))
        .unwrap();
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(Condition::new(condition))));
    let mut script = Script::new();
    script.script_name = SCRIPT.into();
    // Team generic hooks evaluate conditions directly, even on inactive root
    // scripts. Keep the ordinary root walk from executing this hook as well.
    script.is_active = false;
    script.is_one_shot = true;
    script.condition = Some(Box::new(branch));
    script.action = Some(Box::new(action));
    let mut script_list = ScriptList::new();
    script_list.append_script(Box::new(script));
    sides
        .get_side_info_mut(0)
        .expect("Owner side")
        .set_script_list(Some(Box::new(script_list)));
    let engine = ScriptEngine::new_in_published_world().expect("script templates");

    let mut out = DataChunkOutput::new();
    out.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        out.write_int(value);
    }
    for _ in 0..1681 {
        out.write_byte(0);
    }
    out.close_data_chunk();
    out.open_data_chunk("ObjectsList", 3);
    if include_member {
        out.open_data_chunk("Object", 3);
        for value in [100.0, 100.0, 0.0, 0.0] {
            out.write_real(value);
        }
        out.write_int(0);
        out.write_ascii_string(UNIT);
        let mut properties = Dict::new();
        properties.set_ascii_string(NameKeyGenerator::name_to_key("objectName"), "GenericMember");
        properties.set_ascii_string(NameKeyGenerator::name_to_key("originalOwner"), TEAM);
        out.write_dict(&properties);
        out.close_data_chunk();
    }
    if include_factory {
        // AIPlayer::newMap registers map-placed producers on the player's BuildList.
        out.open_data_chunk("Object", 3);
        for value in [120.0, 120.0, 0.0, 0.0] {
            out.write_real(value);
        }
        out.write_int(0);
        out.write_ascii_string("AmericaBarracks");
        let mut properties = Dict::new();
        properties.set_ascii_string(NameKeyGenerator::name_to_key("originalOwner"), "teamOwner");
        out.write_dict(&properties);
        out.close_data_chunk();
    }
    out.close_data_chunk();
    sides.write_sides_data_chunk(
        &mut out,
        &engine.script_template_lookup(),
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key,
    );

    let path = root.join("ReceivingGeneric.map");
    std::fs::write(&path, out.into_ckmp_bytes()).expect("write map");
    std::fs::write(root.join("Map.ini"), "").expect("write empty Map.ini");
    path
}

fn map_with_later_prototype_creation(root: &std::path::Path) -> std::path::PathBuf {
    let mut sides = SidesList::new();
    let mut player = Dict::new();
    player.set_ascii_string(key_player_name(), "Owner");
    player.set_ascii_string(key_player_faction(), "FactionAmerica");
    player.set_bool(key_player_is_human(), true);
    sides.add_side(&player);

    let hook_key = |slot: usize| {
        NameKeyGenerator::name_to_key(&format!(
            "{}{}",
            NameKeyGenerator::key_to_name(key_team_generic_script_hook()).unwrap(),
            slot
        ))
    };
    let mut first = Dict::new();
    first.set_ascii_string(key_team_name(), "FirstPrototype");
    first.set_ascii_string(key_team_owner(), "Owner");
    first.set_bool(key_team_is_singleton(), true);
    first.set_ascii_string(hook_key(0), "CreateLaterTeam");
    sides.add_team(&first);

    let mut later = Dict::new();
    later.set_ascii_string(key_team_name(), "LaterPrototype");
    later.set_ascii_string(key_team_owner(), "Owner");
    later.set_bool(key_team_is_singleton(), false);
    later.set_ascii_string(hook_key(0), "RunLaterTeam");
    sides.add_team(&later);

    let mut create = ScriptAction::new(ScriptActionType::CreateObject);
    for parameter in [
        Parameter::with_string(ParameterType::ObjectType, UNIT.into()),
        Parameter::with_string(ParameterType::Team, "LaterPrototype".into()),
        Parameter::with_coord(
            ParameterType::Coord3D,
            glam::Vec3::new(120.0, 0.0, 120.0),
        ),
        Parameter::with_real(ParameterType::Angle, 0.0),
    ] {
        create.add_parameter(parameter).unwrap();
    }

    let mut give_money = ScriptAction::new(ScriptActionType::PlayerGiveMoney);
    give_money
        .add_parameter(Parameter::with_string(
            ParameterType::Side,
            THIS_PLAYER.into(),
        ))
        .unwrap();
    give_money
        .add_parameter(Parameter::with_int(ParameterType::Int, 43))
        .unwrap();

    let mut first_script = Script::new();
    first_script.script_name = "CreateLaterTeam".into();
    first_script.is_active = false;
    first_script.condition = Some(always_true());
    first_script.action = Some(Box::new(create));
    let mut later_script = Script::new();
    later_script.script_name = "RunLaterTeam".into();
    later_script.is_active = false;
    later_script.condition = Some(always_true());
    later_script.action = Some(Box::new(give_money));
    let mut script_list = ScriptList::new();
    script_list.append_script(Box::new(first_script));
    script_list.append_script(Box::new(later_script));
    sides
        .get_side_info_mut(0)
        .expect("Owner side")
        .set_script_list(Some(Box::new(script_list)));

    let engine = ScriptEngine::new_in_published_world().expect("script templates");
    let mut out = DataChunkOutput::new();
    out.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        out.write_int(value);
    }
    for _ in 0..1681 {
        out.write_byte(0);
    }
    out.close_data_chunk();
    out.open_data_chunk("ObjectsList", 3);
    out.open_data_chunk("Object", 3);
    for value in [100.0, 100.0, 0.0, 0.0] {
        out.write_real(value);
    }
    out.write_int(0);
    out.write_ascii_string(UNIT);
    let mut properties = Dict::new();
    properties.set_ascii_string(NameKeyGenerator::name_to_key("objectName"), "InitialMember");
    properties.set_ascii_string(
        NameKeyGenerator::name_to_key("originalOwner"),
        "FirstPrototype",
    );
    out.write_dict(&properties);
    out.close_data_chunk();
    out.close_data_chunk();
    sides.write_sides_data_chunk(
        &mut out,
        &engine.script_template_lookup(),
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key,
    );

    let path = root.join("GenericCreatesLaterPrototype.map");
    std::fs::write(&path, out.into_ckmp_bytes()).expect("write map");
    std::fs::write(root.join("Map.ini"), "").expect("write empty Map.ini");
    path
}

fn map_with_team_transfer(root: &std::path::Path) -> std::path::PathBuf {
    map_with_transfer_options(root, false)
}

fn map_with_transfer_options(root: &std::path::Path, siblings: bool) -> std::path::PathBuf {
    let mut sides = SidesList::new();
    for name in ["Owner", "Receiver"] {
        let mut player = Dict::new();
        player.set_ascii_string(key_player_name(), name);
        player.set_ascii_string(key_player_faction(), "FactionAmerica");
        player.set_bool(key_player_is_human(), true);
        sides.add_side(&player);
    }

    let hook_key = |slot: usize| {
        NameKeyGenerator::name_to_key(&format!(
            "{}{}",
            NameKeyGenerator::key_to_name(key_team_generic_script_hook()).unwrap(),
            slot
        ))
    };
    let mut team = Dict::new();
    team.set_ascii_string(key_team_name(), "TransferPrototype");
    team.set_ascii_string(key_team_owner(), "Owner");
    team.set_bool(key_team_is_singleton(), !siblings);
    if siblings {
        team.set_ascii_string(key_team_unit_type1(), UNIT);
        team.set_int(key_team_unit_min_count1(), 1);
        team.set_int(key_team_unit_max_count1(), 1);
        team.set_int(key_team_production_priority(), 100);
    }
    team.set_ascii_string(hook_key(0), "AwardCurrentOwner");
    sides.add_team(&team);

    let mut award = ScriptAction::new(ScriptActionType::PlayerGiveMoney);
    award
        .add_parameter(Parameter::with_string(
            ParameterType::Side,
            THIS_PLAYER.into(),
        ))
        .unwrap();
    award
        .add_parameter(Parameter::with_int(ParameterType::Int, 43))
        .unwrap();

    let mut award_script = Script::new();
    award_script.script_name = "AwardCurrentOwner".into();
    award_script.is_active = false;
    award_script.is_one_shot = false;
    award_script.condition = Some(always_true());
    award_script.action = Some(Box::new(award));
    let mut script_list = ScriptList::new();
    script_list.append_script(Box::new(award_script));
    sides
        .get_side_info_mut(0)
        .expect("Owner side")
        .set_script_list(Some(Box::new(script_list)));

    let engine = ScriptEngine::new_in_published_world().expect("script templates");
    let mut out = DataChunkOutput::new();
    out.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        out.write_int(value);
    }
    for _ in 0..1681 {
        out.write_byte(0);
    }
    out.close_data_chunk();
    out.open_data_chunk("ObjectsList", 3);
    out.open_data_chunk("Object", 3);
    for value in [100.0, 100.0, 0.0, 0.0] {
        out.write_real(value);
    }
    out.write_int(0);
    out.write_ascii_string(UNIT);
    let mut properties = Dict::new();
    properties.set_ascii_string(
        NameKeyGenerator::name_to_key("objectName"),
        "TransferMember",
    );
    properties.set_ascii_string(
        NameKeyGenerator::name_to_key("originalOwner"),
        "TransferPrototype",
    );
    out.write_dict(&properties);
    out.close_data_chunk();
    if siblings {
        out.open_data_chunk("Object", 3);
        for value in [150.0, 150.0, 0.0, 0.0] {
            out.write_real(value);
        }
        out.write_int(0);
        out.write_ascii_string("Waypoint");
        let mut waypoint = Dict::new();
        waypoint.set_int(NameKeyGenerator::name_to_key("waypointID"), 701);
        waypoint.set_ascii_string(
            NameKeyGenerator::name_to_key("waypointName"),
            "TransferSpawn",
        );
        out.write_dict(&waypoint);
        out.close_data_chunk();
    }
    out.close_data_chunk();
    sides.write_sides_data_chunk(
        &mut out,
        &engine.script_template_lookup(),
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key,
    );

    let path = root.join("GenericTransfersPrototype.map");
    std::fs::write(&path, out.into_ckmp_bytes()).expect("write map");
    std::fs::write(root.join("Map.ini"), "").expect("write empty Map.ini");
    path
}

fn transfer_engine() -> ScriptEngine {
    let mut action = ScriptAction::new(ScriptActionType::TeamTransferToPlayer);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Team,
            "TransferPrototype".into(),
        ))
        .unwrap();
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Side,
            "Receiver".into(),
        ))
        .unwrap();
    let mut script = Script::new();
    script.script_name = "TransferPrototypeOutsidePlayerCursor".into();
    script.is_one_shot = true;
    script.condition = Some(always_true());
    script.action = Some(Box::new(action));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));
    let engine = ScriptEngine::new_in_published_world().expect("script templates");
    engine
        .set_script_list_for_player(0, Some(Box::new(scripts)))
        .expect("admit transfer script");
    engine
}

fn single_action_engine(name: &str, action: ScriptAction) -> ScriptEngine {
    let mut script = Script::new();
    script.script_name = name.into();
    script.is_one_shot = true;
    script.condition = Some(always_true());
    script.action = Some(Box::new(action));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));
    let engine = ScriptEngine::new_in_published_world().expect("script templates");
    engine
        .set_script_list_for_player(0, Some(Box::new(scripts)))
        .expect("admit script");
    engine
}

fn always_true() -> Box<OrCondition> {
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    Box::new(branch)
}

fn team_build_money_engine(amount: i32) -> ScriptEngine {
    let mut money = ScriptAction::new(ScriptActionType::PlayerGiveMoney);
    money
        .add_parameter(Parameter::with_string(ParameterType::Side, "Owner".into()))
        .unwrap();
    money
        .add_parameter(Parameter::with_int(ParameterType::Int, amount))
        .unwrap();
    let mut callback = Script::new();
    callback.script_name = SCRIPT.into();
    callback.is_active = false;
    callback.condition = Some(always_true());
    callback.action = Some(Box::new(money));

    let mut build = ScriptAction::new(ScriptActionType::BuildTeam);
    build
        .add_parameter(Parameter::with_string(ParameterType::Team, TEAM.into()))
        .unwrap();
    let mut trigger = Script::new();
    trigger.script_name = "TriggerReceivingBuildTeam".into();
    trigger.is_one_shot = true;
    trigger.condition = Some(always_true());
    trigger.action = Some(Box::new(build));

    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(callback));
    scripts.append_script(Box::new(trigger));
    let engine = ScriptEngine::new_in_published_world().expect("script templates");
    engine
        .set_script_list_for_player(0, Some(Box::new(scripts)))
        .expect("admit TeamBuild and callback scripts");
    engine
}

fn world(map: &std::path::Path) -> (GameLogic, ObjectId) {
    let game = empty_world(map);
    let member = game
        .host_objects()
        .registered_values()
        .find(|object| {
            matches!(
                object.identity.name.as_str(),
                "GenericMember" | "InitialMember" | "TransferMember"
            )
        })
        .map(|object| object.id)
        .expect("map admits the Team member through originalOwner");
    (game, member)
}

fn empty_world(map: &std::path::Path) -> GameLogic {
    use game_engine::common::rts::science::ScienceNameFacts;
    use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;
    use generals_main::assets::ReceivingStartupContent;
    use std::sync::Arc;

    let sciences = Arc::new(ScienceNameFacts::default());
    let mut actions = ReceivingActionDefinitions::default();
    actions.apply_source(
        "CommandButton ReceivingTrainRanger\n Command = UNIT_BUILD\n Object = AmericaInfantryRanger\nEnd\n\
         CommandSet ReceivingBarracks\n 1 = ReceivingTrainRanger\nEnd\n",
        &sciences,
    ).unwrap();
    let mut game = GameLogic::new();
    let sources = [(
        "ReceivingGeneric.ini".into(),
            format!(
                "Object {UNIT}\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n\
                 Object AmericaInfantryRanger\n KindOf = INFANTRY SELECTABLE\n BuildCost = 100\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n\
                 Object AmericaBarracks\n KindOf = STRUCTURE\n CommandSet = ReceivingBarracks\n Body = ActiveBody BodyTag\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = ProductionUpdate ProductionTag\n End\nEnd\n"
        ),
    )];
    game.admit_startup_content(
        ReceivingStartupContent::from_sources(sources, sciences, Arc::new(actions), vec![])
            .expect("parse receiving objects and actions"),
    )
    .expect("admit receiving factory and generic hook content");
    let mut player_templates = PlayerTemplateStore::new_owned();
    player_templates
        .apply_source(
            "PlayerTemplate FactionCivilian\n Side = Civilian\nEnd\n\
             PlayerTemplate FactionAmerica\n Side = America\nEnd\n",
            INILoadType::Overwrite,
        )
        .expect("parse authored map PlayerTemplates");
    game.admit_player_template_definitions(player_templates)
        .expect("admit map PlayerTemplates to this GameLogic");
    game.start_new_game(GameMode::SinglePlayer).unwrap();
    assert!(game.load_map(map.to_str().expect("UTF-8 map path")));
    assert!(game.get_player(1).is_some(), "map admits its Owner side");
    game
}

#[test]
fn map_authored_generic_team_hook_runs_in_each_receiving_game_logic_tick() {
    let owner_root = tempfile::tempdir().unwrap();
    let peer_root = tempfile::tempdir().unwrap();
    let owner_map = map_file(owner_root.path(), 17);
    let peer_map = map_file(peer_root.path(), 29);
    let (mut owner, owner_member) = world(&owner_map);
    let (mut peer, peer_member) = world(&peer_map);
    assert_eq!(owner_member, peer_member, "worlds reuse the same Object ID");
    assert_eq!(
        owner.get_player(1).unwrap().name,
        peer.get_player(1).unwrap().name
    );

    let owner_before = owner.get_player(1).unwrap().resources.supplies;
    let peer_before = peer.get_player(1).unwrap().resources.supplies;
    owner.update();
    owner.update();
    assert_eq!(
        owner.get_player(1).unwrap().resources.supplies,
        owner_before + 17,
        "the admitted generic hook fires once at the player's AI phase"
    );
    assert_eq!(
        peer.get_player(1).unwrap().resources.supplies,
        peer_before,
        "updating one same-ID world cannot run the peer's generic script"
    );

    peer.update();
    assert_eq!(
        peer.get_player(1).unwrap().resources.supplies,
        peer_before + 29,
        "the peer uses its own map-authored action"
    );
    assert_eq!(
        owner.get_player(1).unwrap().resources.supplies,
        owner_before + 17
    );
}

#[test]
fn team_factory_null_and_bound_callbacks_apply_money_in_receiving_world_order() {
    // The C++ and Main source paths identify the creation callback as
    // null-Team and the subsequent generic callback as bound-Team. This test
    // observes their separate admission/update effects, not the Team context.
    let roots = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let control_roots = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let owner_amount = 17;
    let peer_amount = 29;
    let owner_map = authored_map_file(
        roots[0].path(),
        owner_amount,
        ConditionType::ConditionTrue,
        true,
        true,
    );
    let peer_map = authored_map_file(
        roots[1].path(),
        peer_amount,
        ConditionType::ConditionTrue,
        true,
        true,
    );
    let owner_control_map = map_file(control_roots[0].path(), 0);
    let peer_control_map = map_file(control_roots[1].path(), 0);
    let (mut owner, owner_member) = world(&owner_map);
    let (mut peer, peer_member) = world(&peer_map);
    let (control_owner, _) = world(&owner_control_map);
    let (control_peer, _) = world(&peer_control_map);
    assert_eq!(
        owner_member, peer_member,
        "same-ID worlds use distinct TeamFactory owners"
    );
    assert_eq!(
        owner.get_player(1).unwrap().name,
        peer.get_player(1).unwrap().name
    );

    let owner_after_null_team = owner.get_player(1).unwrap().resources.supplies;
    let peer_after_null_team = peer.get_player(1).unwrap().resources.supplies;
    assert_eq!(
        owner_after_null_team,
        control_owner.get_player(1).unwrap().resources.supplies + owner_amount as u32,
        "ExecuteActionsOnCreate runs the production condition synchronously with no Team context during map Team admission"
    );
    assert_eq!(
        peer_after_null_team,
        control_peer.get_player(1).unwrap().resources.supplies + peer_amount as u32,
        "the peer's null-Team callback uses its own admitted script and player"
    );

    owner.update();
    assert_eq!(
        owner.get_player(1).unwrap().resources.supplies,
        owner_after_null_team + owner_amount as u32,
        "the TeamFactory generic callback runs with its bound Team after the null-Team creation callback"
    );
    assert_eq!(
        peer.get_player(1).unwrap().resources.supplies,
        peer_after_null_team,
        "updating one same-ID world cannot deliver the bound-Team callback to its peer"
    );

    peer.update();
    assert_eq!(
        peer.get_player(1).unwrap().resources.supplies,
        peer_after_null_team + peer_amount as u32
    );
    assert_eq!(
        owner.get_player(1).unwrap().resources.supplies,
        owner_after_null_team + owner_amount as u32
    );
}

#[test]
fn authored_team_build_applies_both_money_callbacks_to_receiving_world() {
    let owner_root = tempfile::tempdir().unwrap();
    let peer_root = tempfile::tempdir().unwrap();
    let owner_map = map_with_factory_money_callbacks(owner_root.path(), 17);
    let peer_map = map_with_factory_money_callbacks(peer_root.path(), 29);
    let mut owner = empty_world(&owner_map);
    let mut peer = empty_world(&peer_map);
    let factory_id = |world: &GameLogic| {
        let barracks = world
            .host_objects()
            .registered_values()
            .find(|object| object.identity.template_name == "AmericaBarracks")
            .expect("map admits the authored unit factory");
        assert_eq!(barracks.owner_player_id, Some(1));
        barracks.id
    };
    assert_eq!(factory_id(&owner), factory_id(&peer));
    owner.get_player_mut(1).unwrap().set_can_build_units(true);
    peer.get_player_mut(1).unwrap().set_can_build_units(true);
    assert_eq!(
        owner.get_player(1).unwrap().name,
        peer.get_player(1).unwrap().name
    );
    let owner_before = owner.get_player(1).unwrap().resources.supplies;
    let peer_before = peer.get_player(1).unwrap().resources.supplies;

    owner
        .update_local_script_engine_with_owner(&team_build_money_engine(17))
        .expect("invoke the admitted TeamBuild script through Main's receiving driver");

    assert_eq!(
        owner.get_player(1).unwrap().resources.supplies,
        owner_before + 34,
        "both authored production-condition callbacks credit the receiving world"
    );
    assert_eq!(
        peer.get_player(1).unwrap().resources.supplies,
        peer_before,
        "TeamFactory and synchronous money effects stay in the receiving same-ID session"
    );

    peer.update_local_script_engine_with_owner(&team_build_money_engine(29))
        .expect("run the peer's own receiving TeamBuild path");
    assert_eq!(
        peer.get_player(1).unwrap().resources.supplies,
        peer_before + 58
    );
    assert_eq!(
        owner.get_player(1).unwrap().resources.supplies,
        owner_before + 34
    );

    owner.start_new_game(GameMode::SinglePlayer).unwrap();
    assert!(owner.load_map(owner_map.to_str().unwrap()));
    let clean_owner = empty_world(&owner_map);
    assert_eq!(
        owner.get_player(1).unwrap().resources.supplies,
        clean_owner.get_player(1).unwrap().resources.supplies,
        "reset and map reload do not replay an earlier callback through a deferred money queue"
    );
    assert_eq!(factory_id(&owner), factory_id(&clean_owner));
    owner.get_player_mut(1).unwrap().set_can_build_units(true);
    let reset_owner_before = owner.get_player(1).unwrap().resources.supplies;
    owner
        .update_local_script_engine_with_owner(&team_build_money_engine(17))
        .expect("callbacks still route through the receiving owner after reset");
    assert_eq!(
        owner.get_player(1).unwrap().resources.supplies,
        reset_owner_before + 34
    );
    assert_eq!(
        peer.get_player(1).unwrap().resources.supplies,
        peer_before + 58,
        "resetting and reusing one world leaves its same-ID peer unchanged"
    );
}

#[test]
fn generic_hook_sees_instance_created_for_a_later_prototype_in_same_player_phase() {
    let root = tempfile::tempdir().unwrap();
    let map = map_with_later_prototype_creation(root.path());
    let (mut game, _) = world(&map);
    let before = game.get_player(1).unwrap().resources.supplies;

    game.update();

    assert_eq!(
        game.get_player(1).unwrap().resources.supplies,
        before + 43,
        "C++ Player::update reaches LaterPrototype after the earlier hook creates its instance"
    );
}

#[test]
fn transferred_prototype_updates_siblings_and_recruits_for_its_current_owner() {
    let owner_root = tempfile::tempdir().unwrap();
    let peer_root = tempfile::tempdir().unwrap();
    let owner_map = map_with_transfer_options(owner_root.path(), true);
    let peer_map = map_with_transfer_options(peer_root.path(), true);
    let (mut owner, first) = world(&owner_map);
    let (peer, peer_first) = world(&peer_map);
    assert_eq!(first, peer_first);

    let mut spawn = ScriptAction::new(ScriptActionType::CreateReinforcementTeam);
    spawn
        .add_parameter(Parameter::with_string(
            ParameterType::Team,
            "TransferPrototype".into(),
        ))
        .unwrap();
    spawn
        .add_parameter(Parameter::with_string(
            ParameterType::Waypoint,
            "TransferSpawn".into(),
        ))
        .unwrap();
    owner
        .update_local_script_engine_with_owner(&single_action_engine("SpawnSibling", spawn))
        .expect("create a second instance of the authored prototype");
    let sibling = owner
        .host_objects()
        .registered_values()
        .find(|object| object.id != first && object.identity.template_name == UNIT)
        .map(|object| object.id)
        .expect("reinforcement member");
    let owner_before = owner.get_player(1).unwrap().resources.supplies;
    owner.update();
    assert_eq!(
        owner.get_player(1).unwrap().resources.supplies,
        owner_before + 86,
        "both instances run the authored prototype hook"
    );

    owner
        .update_local_script_engine_with_owner(&transfer_engine())
        .expect("transfer the shared prototype");
    for id in [first, sibling] {
        assert_eq!(owner.host_object(id).unwrap().owner_player_id, Some(2));
    }
    assert_eq!(
        peer.host_object(peer_first).unwrap().owner_player_id,
        Some(1)
    );

    owner.add_ai_opponent(
        2,
        generals_main::game_logic::Team::USA,
        generals_main::ai::AIDifficulty::Medium,
    );
    let candidate = owner
        .create_object_for_player(UNIT, 2, glam::Vec3::new(180.0, 0.0, 180.0))
        .expect("receiver's recruitable unit");
    owner.host_object_mut(candidate).unwrap().orders.is_recruitable = true;
    let mut recruit = ScriptAction::new(ScriptActionType::RecruitTeam);
    recruit
        .add_parameter(Parameter::with_string(
            ParameterType::Team,
            "TransferPrototype".into(),
        ))
        .unwrap();
    recruit
        .add_parameter(Parameter::with_real(ParameterType::Real, 999.0))
        .unwrap();
    owner
        .update_local_script_engine_with_owner(&single_action_engine("RecruitTransferred", recruit))
        .expect("recruit through the transferred prototype");
    let recruited = owner.host_object(candidate).unwrap();
    assert_eq!(recruited.owner_player_id, Some(2));
    assert_eq!(recruited.identity.team_instance_name, "TransferPrototype");
    assert_eq!(
        peer.host_object(peer_first).unwrap().owner_player_id,
        Some(1)
    );
}

#[test]
fn transfer_moves_prototype_owner_and_two_worlds_continue_independently() {
    let owner_root = tempfile::tempdir().unwrap();
    let peer_root = tempfile::tempdir().unwrap();
    let owner_map = map_with_team_transfer(owner_root.path());
    let peer_map = map_with_team_transfer(peer_root.path());
    let (mut owner, owner_member) = world(&owner_map);
    let (peer, peer_member) = world(&peer_map);
    assert_eq!(owner_member, peer_member, "worlds reuse the same Object ID");

    let owner_before = owner.get_player(1).unwrap().resources.supplies;
    let receiver_before = owner.get_player(2).unwrap().resources.supplies;
    let peer_receiver_before = peer.get_player(2).unwrap().resources.supplies;
    owner
        .update_local_script_engine_with_owner(&transfer_engine())
        .expect("transfer prototype through a receiving script action");
    assert_eq!(
        owner.host_object(owner_member).unwrap().owner_player_id,
        Some(2)
    );

    owner.update();

    assert_eq!(
        owner.get_player(1).unwrap().resources.supplies,
        owner_before,
        "the transferred prototype no longer visits the former owner's generic phase"
    );
    assert_eq!(
        owner.get_player(2).unwrap().resources.supplies,
        receiver_before + 43,
        "the receiving Player runs the prototype's generic hook in its own phase"
    );
    assert_eq!(
        peer.host_object(peer_member).unwrap().owner_player_id,
        Some(1)
    );
    assert_eq!(
        peer.get_player(2).unwrap().resources.supplies,
        peer_receiver_before,
        "the same-ID peer retains its original prototype owner until its own update"
    );

    let save_root = tempfile::tempdir().unwrap();
    let mut saves = SaveFileManager::with_save_directory(save_root.path());
    saves.init().unwrap();
    saves
        .quick_save(&owner)
        .expect("encode transferred prototype owner");
    let decoded = saves
        .load_game_snapshot("quicksave")
        .expect("decode transferred prototype owner");
    let (mut restored, _) = world(&owner_map);
    saves
        .restore_game_snapshot(&decoded.snapshot, &mut restored)
        .expect("restore transferred prototype owner");
    let owner_after_save = restored.get_player(1).unwrap().resources.supplies;
    let receiver_after_save = restored.get_player(2).unwrap().resources.supplies;
    restored.update();
    assert_eq!(
        restored.get_player(1).unwrap().resources.supplies,
        owner_after_save,
        "restoration must not return the transferred prototype to the map owner"
    );
    assert_eq!(
        restored.get_player(2).unwrap().resources.supplies,
        receiver_after_save + 43,
        "the receiving owner continues its generic hook after encoded restore"
    );

    assert!(owner.load_map(owner_map.to_str().unwrap()));
    let readmitted = owner
        .host_objects()
        .registered_values()
        .find(|object| object.identity.name == "TransferMember")
        .expect("map re-admits the named member");
    assert_eq!(
        readmitted.owner_player_id,
        Some(1),
        "map re-admission resets the prototype to its authored owner"
    );
    assert_eq!(
        peer.host_object(peer_member).unwrap().owner_player_id,
        Some(1),
        "resetting the receiving world leaves the peer's same-ID team intact"
    );
}

#[test]
fn map_authored_generic_team_camera_condition_uses_receiving_view_completion() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file_with_condition(root.path(), 31, ConditionType::CameraMovementFinished);
    let (mut moving, moving_member) = world(&map);
    let (mut finished, finished_member) = world(&map);
    assert_eq!(
        moving_member, finished_member,
        "both admitted maps reuse the same object ID"
    );

    // Start a real receiving camera motion before Player::update reaches its
    // generic Team hook. The peer's same-name world remains stationary.
    let mut move_camera = ScriptAction::new(ScriptActionType::MoveCameraTo);
    for parameter in [
        Parameter::with_coord(
            ParameterType::Coord3D,
            glam::Vec3::new(300.0, 0.0, 300.0),
        ),
        Parameter::with_real(ParameterType::Real, 10.0),
        Parameter::with_real(ParameterType::Real, 0.0),
        Parameter::with_real(ParameterType::Real, 0.0),
        Parameter::with_real(ParameterType::Real, 0.0),
    ] {
        move_camera.add_parameter(parameter).unwrap();
    }
    moving
        .update_local_script_engine_with_owner(&single_action_engine(
            "StartReceivingCamera",
            move_camera,
        ))
        .expect("start camera motion through the receiving world");

    let moving_before = moving.get_player(1).unwrap().resources.supplies;
    let finished_before = finished.get_player(1).unwrap().resources.supplies;
    moving.update();
    finished.update();
    moving.update();

    assert_eq!(
        moving.get_player(1).unwrap().resources.supplies,
        moving_before,
        "CAMERA_MOVEMENT_FINISHED returns real false while this world is moving"
    );
    assert_eq!(
        finished.get_player(1).unwrap().resources.supplies,
        finished_before + 31,
        "the same authored Team hook sees the peer world's finished camera"
    );
}
