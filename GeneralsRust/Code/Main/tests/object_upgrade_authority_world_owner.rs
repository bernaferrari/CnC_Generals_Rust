use game_engine::common::system::DataChunkOutput;
use game_engine::common::{dict::Dict, name_key_generator::NameKeyGenerator};
use generals_main::game_logic::ScriptInterpreter;
use generals_sim::scripting::{
    program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    },
};
use generals_main::{
    game_logic::{BuildingData, BuildingType, GameLogic, GameMode, ObjectId, Player, Team},
    save_load::{SnapshotBuilder, snapshot::WorldSnapshot},
};

fn saved_garrison_teams(snapshot: &WorldSnapshot) -> Vec<u32> {
    use generals_main::save_load::snapshot::ObjectTypeSnapshot;

    snapshot.objects.values().filter_map(|object| match &object.object_type {
        ObjectTypeSnapshot::Building(building) => building.original_garrison_team_id,
        _ => None,
    }).collect()
}

// Map admission installs its own sides. Keep both test controllers separate
// from them throughout capture, script callbacks and both restores.
const OLD_OWNER: u32 = 4;
const NEW_OWNER: u32 = 5;
const OBJECT_GRANT: &str = "Upgrade_OXFR_ObjectGrantedPlayerTyped";
const OBJECT_CREATE_GRANT: &str = "Upgrade_ObjectCreatedGrant";
const OLD_OWNER_RESEARCH: &str = "Upgrade_OldOwnerResearch";
const NEW_OWNER_RESEARCH: &str = "Upgrade_NewOwnerResearch";
const UNKNOWN_MAP_GRANT: &str = "Upgrade_NotInReceivingMap";

fn world(root: &std::path::Path, label: &str) -> (GameLogic, ObjectId, String) {
    let master = format!("{label}UpgradeMaster");
    let identity_building = format!("{label}GarrisonIdentityBuilding");
    let child = format!("{label}UpgradeChild");
    let create_child = format!("{label}CreateGrantChild");
    let ocl = format!("OCL_{label}UpgradeChild");
    let create_ocl = format!("OCL_{label}CreateGrantChild");
    let mut game = GameLogic::new();
    game.admit_object_creation_list_sources([format!(
        "ObjectCreationList {ocl}\n CreateObject\n  ObjectNames = {child}\n  Count = 1\n End\nEnd\n"
    ), format!(
        "ObjectCreationList {create_ocl}\n CreateObject\n  ObjectNames = {create_child}\n  Count = 1\n End\nEnd\n"
    )])
    .unwrap();
    game.admit_object_ini_sources([(
        format!("{label}Upgrade.ini"),
        format!(
            "Object {master}\n KindOf = VEHICLE SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = ObjectCreationUpgrade CreateNamedGrantChild\n  TriggeredBy = {OBJECT_GRANT} {NEW_OWNER_RESEARCH}\n  RequiresAllTriggers = Yes\n  UpgradeObject = {ocl}\n End\n Behavior = ObjectCreationUpgrade CreateOnCreateGrantChild\n  TriggeredBy = {OBJECT_CREATE_GRANT} {NEW_OWNER_RESEARCH}\n  RequiresAllTriggers = Yes\n  UpgradeObject = {create_ocl}\n End\n Behavior = GrantUpgradeCreate ModuleTag_ObjectGrant\n  UpgradeToGrant = {OBJECT_CREATE_GRANT}\n  ExemptStatus = UNDER_CONSTRUCTION\n End\nEnd\nObject {child}\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 50\n InitialHealth = 50\n End\nEnd\nObject {create_child}\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 50\n InitialHealth = 50\n End\nEnd\nObject {identity_building}\n KindOf = STRUCTURE SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 500\n InitialHealth = 500\n End\nEnd\nObject MapGrantTarget\n KindOf = VEHICLE SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n"
        ),
    )])
    .unwrap();

    let directory = root.join(label);
    std::fs::create_dir_all(&directory).unwrap();
    let map_path = directory.join("UpgradeAuthority.map");
    let mut map = DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        map.write_int(value);
    }
    for _ in 0..1681 {
        map.write_byte(0);
    }
    map.close_data_chunk();
    map.open_data_chunk("ObjectsList", 3);
    map.open_data_chunk("Object", 3);
    for value in [20.0, 20.0, 0.0, 0.0] {
        map.write_real(value);
    }
    map.write_int(0);
    map.write_ascii_string("MapGrantTarget");
    let mut grant_properties = Dict::new();
    grant_properties.set_ascii_string(
        NameKeyGenerator::name_to_key("objectGrantUpgrade0"),
        UNKNOWN_MAP_GRANT,
    );
    grant_properties.set_ascii_string(
        NameKeyGenerator::name_to_key("objectGrantUpgrade1"),
        OBJECT_GRANT,
    );
    grant_properties.set_ascii_string(NameKeyGenerator::name_to_key("upgrade"), UNKNOWN_MAP_GRANT);
    map.write_dict(&grant_properties);
    map.close_data_chunk();
    map.close_data_chunk();
    std::fs::write(&map_path, map.into_ckmp_bytes()).unwrap();
    std::fs::write(
        directory.join("Map.ini"),
        format!(
            "Upgrade {OBJECT_GRANT}\n Type = PLAYER\nEnd\nUpgrade {OBJECT_CREATE_GRANT}\n Type = OBJECT\nEnd\nUpgrade {OLD_OWNER_RESEARCH}\n Type = PLAYER\nEnd\nUpgrade {NEW_OWNER_RESEARCH}\n Type = PLAYER\nEnd\n"
        ),
    )
    .unwrap();

    game.start_new_game(GameMode::SinglePlayer).unwrap();
    assert!(
        game.load_map(map_path.to_str().unwrap()),
        "authored MapGrantTarget and receiving Map.ini should admit"
    );
    game.add_player(Player::new(OLD_OWNER, Team::USA, "OldOwner", true).with_script_identity("OldOwner"));
    game.add_player(Player::new(NEW_OWNER, Team::China, "NewOwner", false).with_script_identity("NewOwner"));
    let building_id = game
        .create_object_for_player(&identity_building, OLD_OWNER, glam::Vec3::new(30.0, 0.0, 30.0))
        .expect("create building for GOTS save witness");
    {
        let building_object = game.host_object_mut(building_id).unwrap();
        let mut building = BuildingData::new(BuildingType::Bunker);
        building.original_team_instance_id = building_object.team_instance_identity();
        building_object.work.building_data = Some(Box::new(building));
    }
    let master_id = game
        .create_object_for_player(&master, OLD_OWNER, glam::Vec3::new(50.0, 0.0, 50.0))
        .expect("create receiving authored master");
    game.host_object_mut(master_id).unwrap().identity.name = master;
    (game, master_id, child)
}

fn assert_typed_continuations(snapshot: &WorldSnapshot) {
    assert!(
        snapshot.ai_player_queue.is_some(),
        "typed AIQF continuation must be captured"
    );
    assert!(
        snapshot.a10_flight.is_some(),
        "typed A10F lighting/registry continuation must be captured"
    );
    assert!(
        snapshot.player_team.players.is_some() && snapshot.player_team.teams.is_some(),
        "typed PTSC player/team continuation must be captured"
    );
}

fn run_object_grant(game: &mut GameLogic, master: &str) {
    let mut action = ScriptAction::new(ScriptActionType::NamedReceiveUpgrade);
    action
        .add_parameter(Parameter::with_string(ParameterType::Unit, master.into()))
        .unwrap();
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Upgrade,
            OBJECT_GRANT.into(),
        ))
        .unwrap();
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "GrantObjectUpgrade".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(condition));
    script.action = Some(Box::new(action));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));
    let engine = game.with_own_services(ScriptEngine::new_in_published_world).unwrap();
    engine
        .install_script_list(0, Some(Box::new(scripts)), |lo, _| lo, |_| None)
        .unwrap();
    game.advance_script_frame_with(&engine).unwrap();
}

fn children(game: &GameLogic, master: &str) -> Vec<String> {
    let mut children: Vec<_> = game
        .host_objects()
        .registered_values()
        .filter(|object| object.identity.template_name != master)
        .filter(|object| !object.identity.template_name.ends_with("GarrisonIdentityBuilding"))
        .filter(|object| object.identity.template_name != "MapGrantTarget")
        .map(|object| object.identity.template_name.clone())
        .collect();
    children.sort();
    children
}

#[test]
fn authored_map_ignores_unknown_object_grant_then_applies_valid_grant() {
    let root = tempfile::tempdir().unwrap();
    let (game, _, _) = world(root.path(), "MapGrant");
    let target = game
        .host_objects()
        .registered_values()
        .find(|object| object.identity.template_name == "MapGrantTarget")
        .expect("authored map admitted its grant target");
    assert!(
        !target.armament.upgrades.applied_upgrades.contains(UNKNOWN_MAP_GRANT),
        "missing UpgradeTemplate is ignored without a partial grant"
    );
    assert!(
        target.armament.upgrades.applied_upgrades.contains(OBJECT_GRANT),
        "the following valid authored objectGrantUpgrade1 still applies"
    );
    assert!(target.armament.upgrades.completed_object_upgrades.contains(OBJECT_GRANT));
}

#[test]
fn object_grant_capture_and_restore_keep_object_and_player_upgrade_authority_separate() {
    let root = tempfile::tempdir().unwrap();
    let (mut receiving, receiving_id, receiving_child) = world(root.path(), "Receiving");
    let (mut peer, peer_id, _peer_child) = world(root.path(), "Peer");
    assert_eq!(
        receiving_id, peer_id,
        "sessions deliberately reuse the Object ID"
    );

    receiving
        .get_player_mut(OLD_OWNER)
        .unwrap()
        .completed_upgrades
        .insert(OLD_OWNER_RESEARCH.into());
    peer.get_player_mut(OLD_OWNER)
        .unwrap()
        .completed_upgrades
        .insert(OLD_OWNER_RESEARCH.into());
    receiving
        .get_player_mut(NEW_OWNER)
        .unwrap()
        .completed_upgrades
        .insert(NEW_OWNER_RESEARCH.into());
    run_object_grant(&mut receiving, "ReceivingUpgradeMaster");
    run_object_grant(&mut peer, "PeerUpgradeMaster");
    for world in [&receiving, &peer] {
        let object = world.host_object(receiving_id).unwrap();
        assert!(object.armament.upgrades.completed_object_upgrades.contains(OBJECT_GRANT));
        assert!(
            object
                .armament.upgrades.completed_object_upgrades
                .contains(OBJECT_CREATE_GRANT)
        );
        assert!(
            !object
                .armament.upgrades.completed_object_upgrades
                .contains(OLD_OWNER_RESEARCH)
        );
        assert!(children(world, &object.identity.template_name).is_empty());
    }

    assert!(
        receiving
            .transfer_object_to_player(receiving_id, NEW_OWNER)
            .unwrap()
    );
    assert!(peer.transfer_object_to_player(peer_id, NEW_OWNER).unwrap());
    // The peer's old owner has the stale former-player research, but its
    // receiving owner does not. Re-granting the Object upgrade invokes the
    // same Object::updateUpgradeModules path as NamedReceiveUpgrade; only the
    // receiving world's current Player may contribute its second mask bit.
    run_object_grant(&mut receiving, "ReceivingUpgradeMaster");
    run_object_grant(&mut peer, "PeerUpgradeMaster");
    assert_eq!(
        children(&receiving, "ReceivingUpgradeMaster"),
        vec!["ReceivingCreateGrantChild".into(), receiving_child]
    );
    assert!(children(&peer, "PeerUpgradeMaster").is_empty());

    receiving.process_player_create_team(OLD_OWNER, 3, &[receiving_id]);
    assert!(receiving.player_hotkey_squad_ids(OLD_OWNER, 3).is_empty());
    receiving.process_player_create_team(NEW_OWNER, 3, &[receiving_id]);
    assert_eq!(receiving.player_hotkey_squad_ids(NEW_OWNER, 3), [receiving_id]);
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&receiving).unwrap();
    assert_eq!(saved_garrison_teams(&snapshot).len(), 1);
    assert_typed_continuations(&snapshot);
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded: WorldSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
    assert_typed_continuations(&decoded);
    let (mut restored, restored_id, restored_child) = world(root.path(), "Receiving");
    assert_eq!(restored_id, receiving_id);
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    let restored_building = restored
        .host_objects()
        .registered_values()
        .find(|object| object.identity.template_name == "ReceivingGarrisonIdentityBuilding")
        .unwrap();
    assert_eq!(
        restored_building
            .work.building_data
            .as_ref()
            .unwrap()
            .original_team_instance_id,
        Some(saved_garrison_teams(&snapshot)[0])
    );
    assert_eq!(restored.player_hotkey_squad_ids(NEW_OWNER, 3), [receiving_id]);
    assert!(
        restored
            .host_object(restored_id)
            .unwrap()
            .armament.upgrades.completed_object_upgrades
            .contains(OBJECT_GRANT)
    );

    // Direct Xfer must carry the same Team identity and Object completion.
    let direct: WorldSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
    let direct_bytes = direct.to_bytes().unwrap();
    let direct_decoded = WorldSnapshot::from_bytes(&direct_bytes).unwrap();
    assert_typed_continuations(&direct_decoded);
    let (mut direct_restored, _, _) = world(root.path(), "Receiving");
    builder
        .restore_from_snapshot(&direct_decoded, &mut direct_restored)
        .unwrap();
    let direct_restored_building = direct_restored
        .host_objects()
        .registered_values()
        .find(|object| object.identity.template_name == "ReceivingGarrisonIdentityBuilding")
        .unwrap();
    assert_eq!(
        direct_restored_building
            .work.building_data
            .as_ref()
            .unwrap()
            .original_team_instance_id,
        Some(saved_garrison_teams(&snapshot)[0])
    );
    assert_eq!(
        direct_restored.player_hotkey_squad_ids(NEW_OWNER, 3),
        [receiving_id]
    );
    assert!(
        direct_restored
            .host_object(restored_id)
            .unwrap()
            .armament.upgrades.completed_object_upgrades
            .contains(OBJECT_GRANT)
    );
    run_object_grant(&mut restored, "ReceivingUpgradeMaster");
    assert_eq!(
        children(&restored, "ReceivingUpgradeMaster"),
        vec!["ReceivingCreateGrantChild".into(), restored_child]
    );

    let mut invalid: WorldSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
    invalid.audio_policy.policy.volumes.sound = f32::NAN;
    let health_before = restored.host_object(restored_id).unwrap().active_body_ledger.health.current;
    assert!(builder.restore_from_snapshot(&invalid, &mut restored).is_err());
    assert_eq!(
        restored.host_object(restored_id).unwrap().active_body_ledger.health.current,
        health_before
    );
}
