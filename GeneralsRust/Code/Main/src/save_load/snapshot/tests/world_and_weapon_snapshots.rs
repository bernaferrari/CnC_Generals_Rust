//! Behavior suite extracted from the original test module.
use super::*;

// File loads rebuild NewGame from the ordered receiving content, not from a
// cloned mutable template map. Both worlds must admit the same authored rules.
fn authored_snapshot_world(ini: &str) -> GameLogic {
    let mut content = crate::assets::ReceivingObjectContent::from_sources([(
        "snapshot-fixture.ini".into(),
        ini.into(),
    )])
    .expect("ordered snapshot Object content");
    content.admit_command_source(ini).expect("receiving snapshot commands");
    let mut weapons = std::collections::HashMap::new();
    crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
        &mut weapons,
        ini,
        crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
    );
    let mut world = GameLogic::new();
    world
        .admit_receiving_module_content_with_weapons(
            content,
            Some(generals_sim::weapon::WeaponCatalog::from_named_definitions(weapons).unwrap()),
        )
        .expect("receiving snapshot content");
    world
}

#[test]
fn encoded_object_pose_preserves_cached_angle_at_pi_without_touching_peer() {
    const CONTENT: &str = "Object SavedPoseProbe\nKindOf = VEHICLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n";
    for matrix_edge in [false, true] {
        let mut source = authored_snapshot_world(CONTENT);
        let mut peer = authored_snapshot_world(CONTENT);
        let id = source.create_object("SavedPoseProbe", Team::USA, Vec3::new(11.0, 2.0, 7.0)).unwrap();
        let peer_id = peer.create_object("SavedPoseProbe", Team::USA, Vec3::new(40.0, 2.0, 7.0)).unwrap();
        assert_eq!(id, peer_id);
        {
            let (object, partition) = source.host_object_and_partition_mut(id).unwrap();
            if matrix_edge {
                // atan2(-0, -1) legitimately produces the closed -π edge.
                let mut matrix = glam::Mat4::IDENTITY;
                matrix.x_axis = glam::Vec4::new(-1.0, 0.0, 0.0, 0.0);
                matrix.z_axis = glam::Vec4::new(0.0, 0.0, -1.0, 0.0);
                matrix.w_axis = glam::Vec4::new(11.0, 2.0, 7.0, 1.0);
                object.set_transform_matrix_with_partition_owner(
                    matrix, 0, &mut Default::default(), partition,
                );
            } else {
                object.set_orientation_with_partition_owner(std::f32::consts::PI, partition);
            }
        }
        let actor = source.host_object(id).unwrap();
        let expected_matrix = actor.get_transform_matrix();
        let expected_angle = actor.get_orientation().to_bits();
        let actual_angle = f32::from_bits(expected_angle);
        assert!((actual_angle.abs() - std::f32::consts::PI).abs() < 1.0e-6);
        assert_eq!(actual_angle.is_sign_negative(), matrix_edge);
        let builder = SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&source).unwrap();
        let bytes = generals_save::codec::encode(&saved).unwrap();
        let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        let mut restored = authored_snapshot_world(CONTENT);
        builder.restore_from_snapshot(&decoded, &mut restored).unwrap();
        let loaded = restored.host_object(id).unwrap();
        assert_eq!(loaded.get_transform_matrix(), expected_matrix);
        assert_eq!(loaded.get_orientation().to_bits(), expected_angle);
        assert_eq!(loaded.thing().geometry.rotation.to_bits(), expected_angle);
        assert_eq!(peer.host_object(peer_id).unwrap().get_position(), Vec3::new(40.0, 2.0, 7.0));
    }
}

#[test]
fn encoded_object_pose_rejects_unnormalized_angles_before_world_mutation() {
    const CONTENT: &str = "Object SavedPoseProbe\nKindOf = VEHICLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n";
    let mut source = authored_snapshot_world(CONTENT);
    let mut receiving = authored_snapshot_world(CONTENT);
    let id = source.create_object("SavedPoseProbe", Team::USA, Vec3::new(11.0, 2.0, 7.0)).unwrap();
    let peer = receiving.create_object("SavedPoseProbe", Team::USA, Vec3::new(40.0, 2.0, 7.0)).unwrap();
    assert_eq!(id, peer);
    let builder = SnapshotBuilder::new();
    let beyond_pi = f32::from_bits(std::f32::consts::PI.to_bits() + 1);
    for invalid in [f32::MAX, -f32::MAX, beyond_pi, -beyond_pi, f32::NAN] {
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        snapshot.objects.get_mut(&id).unwrap().geometry.rotation = invalid;
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        let error = builder.restore_from_snapshot(&decoded, &mut receiving).unwrap_err();
        assert!(error.to_string().contains("Invalid Object pose"), "{error}");
        assert_eq!(receiving.host_object(peer).unwrap().get_position(), Vec3::new(40.0, 2.0, 7.0));
    }
}

#[test]
fn queue_exit_nonbuilding_snapshot_continues_without_affecting_same_id_world() {
    let metadata = crate::game_logic::ProductionExitMetadata {
        style: crate::game_logic::ProductionExitStyle::Queue,
        unit_create_point: [0.0; 3],
        natural_rally_point: [0.0; 3],
        exit_delay_frames: 3,
        allow_airborne_creation: false,
        initial_burst: 2,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    };
    let mut template = ThingTemplate::new("QueueActor");
    template.construction.production_exit_metadata = Some(metadata);
    let mut source = GameLogic::new();
    source.add_player(Player::new(1, Team::USA, "USA", true));
    source.definitions.templates.insert("QueueActor".into(), template.clone());
    let id = source.create_object("QueueActor", Team::USA, Vec3::ZERO).unwrap();
    let actor = source.host_object_mut(id).unwrap();
    assert!(actor.work.building_data.is_none());
    assert!(actor.queue_exit_available(&metadata));
    actor.queue_exit_record(&metadata);
    assert!(actor.queue_exit_available(&metadata));
    actor.queue_exit_record(&metadata);
    assert!(!actor.queue_exit_available(&metadata));
    actor.tick_queue_exit(&metadata);

    let builder = SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    source.update();
    assert_eq!(source.host_object(id).unwrap().work.production.production_exit_state.delay_frames, 1);
    let mut restored = GameLogic::new();
    restored.add_player(Player::new(1, Team::USA, "USA", true));
    restored.definitions.templates = source.definitions.templates.clone();
    builder.restore_from_snapshot(&saved, &mut restored).unwrap();
    let loaded = restored.host_object_mut(id).unwrap();
    assert!(!loaded.queue_exit_available(&metadata));
    loaded.tick_queue_exit(&metadata);
    assert!(!loaded.queue_exit_available(&metadata));
    loaded.tick_queue_exit(&metadata);
    assert!(loaded.queue_exit_available(&metadata));
    assert!(!source.host_object_mut(id).unwrap().queue_exit_available(&metadata));
}

#[test]
fn snapshot_restore_rebuilds_state_and_object_id_counter() {
    const CONTENT: &str = "Object TestTank\nKindOf = VEHICLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = AIUpdateInterface AI\nEnd\nEnd\n";
    let mut source = authored_snapshot_world(CONTENT);
    source.add_player(Player::new(1, Team::USA, "PlayerOne", true));
    source.set_current_frame(777);

    let object_id = source
        .create_object("TestTank", Team::USA, Vec3::new(11.0, 0.0, 7.0))
        .expect("failed to create source object");
    {
        let object = source
            .host_object_mut(object_id)
            .expect("created object should exist");
        object.active_body_ledger.health.current = 42.0;
        object.status.moving = true;
        object.movement.target_position = Some(Vec3::new(30.0, 0.0, 30.0));
        object.set_ai_state(
            AIState::Moving,
            777,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot creation failed");

    let mut restored = authored_snapshot_world(CONTENT);
    restored.add_player(Player::new(1, Team::USA, "PlayerOne", true));
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("snapshot restore failed");

    assert_eq!(restored.get_current_frame(), 777);
    assert_eq!(restored.get_players().len(), 1);
    let restored_obj = restored
        .host_object(object_id)
        .expect("restored object should exist");
    assert_eq!(restored_obj.get_position(), Vec3::new(11.0, 0.0, 7.0));
    assert_eq!(restored_obj.active_body_ledger.health.current, 42.0);
    assert!(restored_obj.status.moving);
    assert_eq!(restored_obj.ai_state(), AIState::Moving);

    let next_id = restored
        .create_object("TestTank", Team::USA, Vec3::ZERO)
        .expect("failed to create post-restore object");
    assert_eq!(next_id.0, object_id.0 + 1);
}

#[test]
fn mid_frenzy_snapshot_restores_weapon_bonus_state() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "FrenzyInfantry".to_string(),
        ThingTemplate::new("FrenzyInfantry"),
    );
    source.add_player(Player::new(1, Team::China, "China", true));
    source.set_current_frame(120);

    let object_id = source
        .create_object("FrenzyInfantry", Team::China, Vec3::new(4.0, 0.0, 8.0))
        .expect("create frenzy unit");
    {
        let (object, partition) = source
            .host_object_and_partition_mut(object_id)
            .expect("created object");
        object.apply_weapon_bonus_frenzy(2, 720);
        assert!(object.armament.bonuses.frenzy);
        assert_eq!(object.armament.bonuses.frenzy_level, 2);
        assert_eq!(object.armament.bonuses.frenzy_until_frame, 720);
    }

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    let captured = snapshot
        .objects
        .get(&object_id)
        .expect("object in snapshot");
    assert!(captured.weapon_bonus_frenzy);
    assert_eq!(captured.weapon_bonus_frenzy_level, 2);
    assert_eq!(captured.weapon_bonus_frenzy_until_frame, 720);

    let mut restored = GameLogic::new();
    restored.add_player(Player::new(1, Team::China, "China", true));
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore");
    let loaded = restored.host_object(object_id).expect("restored object");
    assert!(loaded.armament.bonuses.frenzy);
    assert_eq!(loaded.armament.bonuses.frenzy_level, 2);
    assert_eq!(loaded.armament.bonuses.frenzy_until_frame, 720);
    assert!(loaded.is_frenzy_buffed());
}

#[test]
fn omitted_frenzy_tail_defaults_inactive() {
    let snapshot = super::test_snapshot_defaults::default_object_snapshot();
    assert!(!snapshot.weapon_bonus_frenzy);
    assert_eq!(snapshot.weapon_bonus_frenzy_level, 0);
    assert_eq!(snapshot.weapon_bonus_frenzy_until_frame, 0);
}

#[test]
fn object_status_bits_survive_snapshot_restore() {
    let mut source = GameLogic::new();
    source
        .definitions.templates
        .insert("Tomahawk".to_string(), ThingTemplate::new("Tomahawk"));
    source.add_player(Player::new(1, Team::USA, "PlayerOne", true));
    let object_id = source
        .create_object("Tomahawk", Team::USA, Vec3::new(5.0, 0.0, 5.0))
        .expect("create deployed unit");
    {
        let (object, partition) = source
            .host_object_and_partition_mut(object_id)
            .expect("created object");
        object.set_status_unselectable(true);
        object.set_deployed(
            true,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        object.set_script_disabled_with_partition_owner(true, partition);
        object.set_script_underpowered_with_partition_owner(true, partition);
        object.set_script_unsellable(true);
        object.set_script_unstealthed(true);
        object.apply_status_bits_upgrade_masks(&["BOOBY_TRAPPED"], &[]);
    }

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    let captured = snapshot
        .objects
        .get(&object_id)
        .expect("object in snapshot");
    assert!(captured.status.unselectable);
    assert!(captured.status.deployed);
    assert!(captured.status.disabled_script_disabled);
    assert!(captured.status.disabled_script_underpowered);
    assert!(captured.status.script_unsellable);
    assert!(captured.status.script_unstealthed);

    let mut restored = GameLogic::new();
    restored.add_player(Player::new(1, Team::USA, "PlayerOne", true));
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore");
    let loaded = restored.host_object(object_id).expect("restored object");
    assert!(loaded.status.unselectable);
    assert!(loaded.is_deployed());
    assert!(loaded.is_script_disabled());
    assert!(loaded.is_script_underpowered());
    assert!(loaded.is_script_unsellable());
    assert!(loaded.is_script_unstealthed());
    assert!(loaded.status.booby_trapped);
    assert!(loaded.has_object_status_bit("BOOBY_TRAPPED"));
    assert_eq!(
        loaded.core.object_status_bits
            & crate::game_logic::host_status_bits_upgrade::object_status_mask_from_names(&[
                "BOOBY_TRAPPED",
            ]),
        0,
        "restore must keep one in-memory owner"
    );
}

#[test]
fn object_snapshot_visibility_wins_over_stale_raw_status_bits() {
    use crate::game_logic::host_status_bits_upgrade::object_status_mask_from_names;

    let mut source = GameLogic::new();
    source
        .definitions.templates
        .insert("StatusOwnerUnit".to_string(), ThingTemplate::new("StatusOwnerUnit"));
    source.add_player(Player::new(1, Team::USA, "PlayerOne", true));
    let id = source
        .create_object("StatusOwnerUnit", Team::USA, Vec3::ZERO)
        .expect("status owner object");
    {
        let object = source.host_object_mut(id).expect("source object");
        object.set_status_stealthed(true);
        object.set_status_detected(false);
        object.apply_status_bits_upgrade_masks(&["NO_ATTACK"], &[]);
    }

    let builder = SnapshotBuilder::new();
    let mut snapshot = builder
        .create_world_snapshot(&source)
        .expect("status snapshot");
    let saved_status = &snapshot.objects.get(&id).expect("saved Object").status;
    assert!(saved_status.stealthed);
    assert!(!saved_status.detected);

    // Exercise a raw status word with no visibility bits and a stale
    // opposite DETECTED bit. The ObjectStatusSnapshot owns visibility.
    let visibility_mask = object_status_mask_from_names(&["STEALTHED", "DETECTED"]);
    let detected_mask = object_status_mask_from_names(&["DETECTED"]);
    for stale_visibility in [0, detected_mask] {
        let lifecycle = &mut snapshot.objects.get_mut(&id).unwrap().lifecycle;
        lifecycle.object_status_bits =
            (lifecycle.object_status_bits & !visibility_mask) | stale_visibility;

        let mut receiving = GameLogic::new();
        receiving.definitions.templates = source.definitions.templates.clone();
        receiving.add_player(Player::new(1, Team::USA, "PlayerOne", true));
        let bytes = generals_save::codec::encode(&snapshot).expect("encode status snapshot");
        let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes)
            .expect("decode typed status word");
        builder
            .restore_from_snapshot(&decoded, &mut receiving)
            .expect("restore status snapshot");
        let loaded = receiving.host_object(id).expect("restored Object");
        assert!(loaded.status.stealthed, "ObjectStatusSnapshot owns visibility");
        assert!(!loaded.status.detected, "stale residual must not win");
        assert!(loaded.has_object_status_bit("NO_ATTACK"));
        assert!(loaded.has_object_status_bit("STEALTHED"));
        assert!(!loaded.has_object_status_bit("DETECTED"));
        assert!(!crate::game_logic::host_status_bits_upgrade::status_bits_has(
            loaded.core.object_status_bits,
            "STEALTHED"
        ));
    }
}

#[test]
fn script_held_and_attitude_survive_snapshot_restore() {
    let mut source = GameLogic::new();
    source
        .definitions.templates
        .insert("Ranger".to_string(), ThingTemplate::new("Ranger"));
    source.add_player(Player::new(1, Team::USA, "PlayerOne", true));
    let object_id = source
        .create_object("Ranger", Team::USA, Vec3::new(5.0, 0.0, 5.0))
        .expect("create held unit");
    {
        let (object, partition) = source
            .host_object_and_partition_mut(object_id)
            .expect("created object");
        object.set_status_disabled_held(true);
        object.orders.ai_attitude = -1; // Passive
        object.armament.bonuses.is_receiving_difficulty_bonus = true;
        object.armament.bonuses.solo = 16;
    }

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    let captured = snapshot
        .objects
        .get(&object_id)
        .expect("object in snapshot");
    assert!(captured.status.disabled_held);

    let mut restored = GameLogic::new();
    restored.add_player(Player::new(1, Team::USA, "PlayerOne", true));
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore");
    let loaded = restored.host_object(object_id).expect("restored object");
    assert!(
        loaded.status.disabled.held,
        "script DISABLED_HELD must survive load"
    );
    assert!(!loaded.can_move());
    assert_eq!(loaded.orders.ai_attitude, -1, "Passive attitude must survive load");
    assert!(
        loaded.armament.bonuses.is_receiving_difficulty_bonus,
        "difficulty latch must survive load"
    );
    assert_eq!(loaded.armament.bonuses.solo, 16);
}

#[test]
fn omitted_object_status_bits_default_inactive() {
    let status = ObjectStatusSnapshot::default();
    assert!(!status.unselectable);
    assert!(!status.deployed);
    assert!(!status.disabled_script_disabled);
    assert!(!status.disabled_script_underpowered);
    assert!(!status.script_unsellable);
    assert!(!status.script_unstealthed);
    assert!(!status.disabled_paralyzed);
    assert_eq!(status.disabled_paralyzed_until_frame, 0);
    assert_eq!(status.spy_vision_disabled_until_frame, 0);
    assert!(!status.spy_vision_reset_timers);
    assert_eq!(status.spy_vision_hack_two_wake_frame, 0);
    assert!(!status.parachuting);
    assert!(!status.parachute_open);
    assert_eq!(status.parachute_start_height, 0.0);
    assert!(status.parachute_landing_override.is_none());
    assert!(!status.parachute_landing_override_set);
    assert!(!status.faerie_fire);
    assert_eq!(status.faerie_fire_until_frame, 0);
    assert!(!status.disabled_held);
}

#[test]
fn snapshot_restores_exact_human_and_ai_skirmish_template_bindings() {
    // Use the checked-in unchanged retail blocks. Loading from installed game
    // assets here made this save-format regression depend on the host machine.
    const AUTHORED_PLAYER_TEMPLATES: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../GameEngine/Common/tests/fixtures/hq_gleoa_player_templates.ini"
    ));
    let mut store = game_engine::common::rts::player_template::PlayerTemplateStore::new_owned();
    store
        .apply_source(
            AUTHORED_PLAYER_TEMPLATES,
            game_engine::common::ini::INILoadType::Overwrite,
        )
        .expect("retail PlayerTemplate fixture");
    let laser_index = store
        .find_template_index("FactionAmericaLaserGeneral")
        .expect("retail Laser General") as i32;
    let tank_index = store
        .find_template_index("FactionChinaTankGeneral")
        .expect("retail Tank General") as i32;

    let laser = PlayerTemplateIdentity::from_exact_indexed_name_in(
        "FactionAmericaLaserGeneral",
        laser_index,
        &store,
    )
    .expect("exact human selection");
    let tank = PlayerTemplateIdentity::from_exact_indexed_name_in(
        "FactionChinaTankGeneral",
        tank_index,
        &store,
    )
    .expect("exact AI selection");

    let mut source = GameLogic::new();
    source.definitions.player_setup.player_template_definitions = Some(store.clone());
    source.add_player(Player::new(0, Team::USA, "Human", true));
    source.add_player(Player::new(1, Team::China, "Computer", false));
    assert!(source.bind_player_template_identity(0, laser.clone()));
    assert!(source.bind_player_template_identity(1, tank.clone()));
    source.get_player_mut(0).expect("human").resources.supplies = 4_321;
    source.get_player_mut(1).expect("AI").resources.supplies = 1_234;

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("create snapshot");
    assert_eq!(snapshot.player_template_bindings.len(), 2);
    assert_eq!(snapshot.player_template_bindings[0].player_id, 0);
    assert_eq!(
        snapshot.player_template_bindings[0].template_index,
        laser_index
    );
    assert_eq!(snapshot.player_template_bindings[1].player_id, 1);
    assert_eq!(
        snapshot.player_template_bindings[1].template_index,
        tank_index
    );

    let mut restored = GameLogic::new();
    restored.definitions.player_setup.player_template_definitions = Some(store);
    restored.add_player(Player::new(0, Team::USA, "Human", true));
    restored.add_player(Player::new(1, Team::China, "Computer", false));
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore snapshot");
    assert_eq!(
        restored
            .player_template_identity(0)
            .expect("restored human binding"),
        &laser
    );
    assert_eq!(
        restored
            .player_template_identity(1)
            .expect("restored AI binding"),
        &tank
    );
    assert_eq!(
        restored.get_player(0).expect("human").resources.supplies,
        4_321,
        "restore must install identity only, without replaying template start cash"
    );
    assert_eq!(
        restored.get_player(1).expect("AI").resources.supplies,
        1_234,
        "Random was resolved before save and must not be selected again on load"
    );
}

#[test]
fn snapshot_current_rejects_stale_template_pair() {
    let mut stale = WorldSnapshot::default();
    stale.players.push(PlayerSnapshot {
        id: 0,
        name: "Legacy".to_string(),
        general_name: String::new(),
        shared_special_power_cooldowns: Default::default(),
        authored_special_power_timers: Default::default(),
        team: Team::USA,
        is_human: true,
        is_active: true,
        resources: Resources::default(),
        rank_level: 1,
        skill_points: 0,
        science_purchase_points: 0,
        power_sabotaged_till_frame: 0,
        upgrades: Vec::new(),
        research_queue: Vec::new(),
        academy_stats: game_engine::common::rts::academy_stats::AcademyStats::new(),
        statistics: PlayerStatisticsSnapshot {
            units_built: 0,
            units_lost: 0,
            buildings_built: 0,
            buildings_lost: 0,
            resources_gathered: 0,
        },
    });
    let builder = SnapshotBuilder::new();
    stale
        .player_template_bindings
        .push(PlayerTemplateBindingSnapshot {
            player_id: 0,
            template_name: "FactionAmericaLaserGeneral".to_string(),
            template_index: -1,
        });
    let mut rejected = GameLogic::new();
    assert!(
        builder
            .restore_from_snapshot(&stale, &mut rejected)
            .is_err(),
        "stale name/index pairs must fail closed rather than choose a General"
    );
    assert!(rejected.player_template_identity(0).is_none());
}

#[test]
fn snapshot_restore_preserves_registered_host_ai_configuration() {
    let mut source = GameLogic::new();
    source.add_player(Player::new(0, Team::USA, "Human", true));
    source.add_player(Player::new(1, Team::China, "Computer", false));
    source.add_ai_opponent(1, Team::China, AIDifficulty::Hard);
    source.set_ai_active(1, false);
    source.relocate_host_ai_base(1, Vec3::new(47.0, 0.0, -31.0));

    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot creation failed");
    let saved_ai = snapshot
        .ai_players
        .iter()
        .find(|ai| ai.player_id == 1)
        .expect("registered host AI must be serialized");
    assert_eq!(saved_ai.difficulty, "Hard");
    assert!(!saved_ai.is_active);
    assert_eq!(saved_ai.base_center, Some(Vec3::new(47.0, 0.0, -31.0)));

    let mut restored = GameLogic::new();
    restored.add_player(Player::new(0, Team::USA, "Human", true));
    restored.add_player(Player::new(1, Team::China, "Computer", false));
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("snapshot restore failed");
    assert_eq!(restored.host_ai_difficulty(1), Some(AIDifficulty::Hard));
    assert!(!restored.is_host_ai_active(1));

    let restored_snapshot = builder
        .create_world_snapshot(&restored)
        .expect("re-snapshot restored host AI");
    let restored_ai = restored_snapshot
        .ai_players
        .iter()
        .find(|ai| ai.player_id == 1)
        .expect("restored host AI must remain registered");
    assert_eq!(restored_ai.base_center, saved_ai.base_center);
    assert_eq!(restored_ai.current_strategy, saved_ai.current_strategy);
    assert_eq!(
        restored_ai.strategic_state.current_phase,
        saved_ai.strategic_state.current_phase
    );
}

#[test]
fn snapshot_restore_rebuilds_pathfinding_passability() {
    let mut source = GameLogic::new();
    source.set_pathfinding_static_block(2, 3, true);
    source.set_pathfinding_static_block(5, 7, true);

    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot creation failed");

    assert!(snapshot.terrain.width > 0);
    assert!(snapshot.terrain.height > 0);

    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("snapshot restore failed");

    assert!(restored.is_pathfinding_static_blocked(2, 3));
    assert!(restored.is_pathfinding_static_blocked(5, 7));
    assert!(!restored.is_pathfinding_static_blocked(0, 0));
}

#[test]
fn snapshot_restore_rebuilds_terrain_height_samples() {
    let mut source = GameLogic::new();
    let (width, height, _) = source.snapshot_pathfinding_passability();
    let len = (width as usize).saturating_mul(height as usize);
    let mut heights = vec![0.0_f32; len];
    if width > 3 && height > 3 {
        heights[(3 * width + 3) as usize] = 18.0;
    } else if !heights.is_empty() {
        heights[0] = 18.0;
    }
    assert!(source.restore_terrain_heights_from_grid(width, height, &heights));

    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot creation failed");
    assert!(matches!(
        &snapshot.terrain.heights,
        TerrainHeightSnapshot::Coarse(samples) if samples.len() == len
    ));

    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("snapshot restore failed");

    let restored_heights = restored
        .snapshot_terrain_heights_for_path_grid()
        .expect("restored terrain samples should exist");
    assert_eq!(restored_heights.len(), len);
    assert!(restored_heights.iter().copied().fold(0.0_f32, f32::max) > 0.0);
}

#[test]
fn snapshot_restore_rebuilds_logic_u8_heights_like_cpp_visual_xfer() {
    // C++ W3DTerrainVisual::xfer v>=2 (W3DTerrainVisual.cpp:1231-1247)
    // persists raw u8 logic heights, not only path-grid f32 samples.
    let source = GameLogic::new();
    {
        let terrain_owner_handle = source.services.world_services.terrain().clone();
        let mut terrain = terrain_owner_handle.write().expect("terrain logic");
        terrain.height_map_mut().admit(2, 2, 0, vec![10, 20, 30, 40]).unwrap();
    }

    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot creation failed");
    let TerrainHeightSnapshot::Raw(raw) = &snapshot.terrain.heights else {
        panic!("expected canonical raw height samples");
    };
    assert_eq!((raw.width, raw.height, raw.border), (2, 2, 0));
    assert_eq!(raw.samples, [10, 20, 30, 40]);

    let mut restored = GameLogic::new();
    {
        let terrain_owner_handle = restored.services.world_services.terrain().clone();
        let mut terrain = terrain_owner_handle.write().expect("terrain logic");
        terrain.height_map_mut().admit(2, 2, 0, vec![0, 0, 0, 0]).unwrap();
    }
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("snapshot restore failed");
    let terrain_owner_handle = restored.services.world_services.terrain().clone();
    let bytes = terrain_owner_handle
        .read()
        .expect("terrain logic")
        .logic_height_map_bytes()
        .to_vec();
    assert_eq!(bytes, vec![10, 20, 30, 40]);
    assert_eq!(
        source
            .services.world_services
            .terrain()
            .read()
            .expect("source terrain")
            .logic_height_map_bytes(),
        &[10, 20, 30, 40],
        "restoring the receiver does not replace the source owner"
    );
}

#[test]
fn snapshot_restores_overlapping_supplies_and_worker_orders_by_id() {
    const CONTENT: &str = "Object TestSupplyPile\nKindOf = SUPPLY_SOURCE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject TestWorker\nKindOf = VEHICLE HARVESTER SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = SupplyTruckAIUpdate AI\nEnd\nEnd\n";
    let mut source = authored_snapshot_world(CONTENT);
    source.add_player(Player::new(1, Team::USA, "Worker owner one", true));
    source.add_player(Player::new(7, Team::USA, "Worker owner two", false));

    let supply_id = source
        .create_object("TestSupplyPile", Team::Neutral, Vec3::new(20.0, 0.0, 20.0))
        .expect("failed to create supply object");
    let other_supply_id = source
        .create_object("TestSupplyPile", Team::Neutral, Vec3::new(20.0, 0.0, 20.0))
        .unwrap();
    let worker_id = source
        .create_object_for_player("TestWorker", 1, Vec3::new(15.0, 0.0, 20.0))
        .expect("failed to create worker object");

    let idle_worker_id = source
        .create_object_for_player("TestWorker", 7, Vec3::new(16.0, 0.0, 20.0))
        .unwrap();
    source
        .host_object_mut(supply_id)
        .unwrap()
        .set_stored_supplies(2500);
    source
        .host_object_mut(other_supply_id)
        .unwrap()
        .set_stored_supplies(937);
    let target_position = Vec3::new(21.0, 0.0, 20.0);
    let idle_worker = source.host_object_mut(idle_worker_id).unwrap();
    assert_eq!(idle_worker.ai_state(), AIState::Idle);
    idle_worker.targeting.target = Some(other_supply_id);
    idle_worker.work.supply.preferred_dock_id = Some(other_supply_id);
    idle_worker.targeting.target_location = Some(target_position);
    {
        let worker = source
            .host_object_mut(worker_id)
            .expect("worker object should exist");
        worker.targeting.target = Some(supply_id);
        worker.set_ai_state(
            AIState::Gathering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot creation failed");

    let encoded = snapshot.to_bytes().unwrap();
    let snapshot = WorldSnapshot::from_bytes(&encoded).unwrap();
    let mut restored = authored_snapshot_world(CONTENT);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("snapshot restore failed");

    let restored_supply = restored
        .host_object(supply_id)
        .expect("restored supply object should exist");
    assert_eq!(restored_supply.work.stored_resources.supplies, 2500);
    let other_supply = restored.host_object(other_supply_id).unwrap();
    assert_eq!(other_supply.work.stored_resources.supplies, 937);
    assert_eq!(restored_supply.get_position(), other_supply.get_position());

    let restored_worker = restored
        .host_object(worker_id)
        .expect("restored worker should exist");
    assert_eq!(restored_worker.owner_player_id, Some(1));
    assert_eq!(restored_worker.targeting.target, Some(supply_id));
    assert_eq!(restored_worker.ai_state(), AIState::Gathering);
    let idle_worker = restored.host_object(idle_worker_id).unwrap();
    assert_eq!(idle_worker.owner_player_id, Some(7));
    assert_eq!(idle_worker.ai_state(), AIState::Idle);
    assert_eq!(idle_worker.targeting.target, Some(other_supply_id));
    assert_eq!(idle_worker.work.supply.preferred_dock_id, Some(other_supply_id));
    assert_eq!(idle_worker.targeting.target_location, Some(target_position));
}

#[test]
fn snapshot_keeps_signed_inventory_with_exact_actor_and_generic_resources() {
    const CONTENT: &str = "Object SignedWarehouse\nKindOf = STRUCTURE SUPPLY_SOURCE\n\
        Body = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
        Behavior = SupplyWarehouseDockUpdate Dock\nStartingBoxes = -3\nEnd\n\
        Behavior = SupplyTruckAIUpdate Collect\nMaxBoxes = 4\nEnd\nEnd\n\
        Object GenericReserve\nKindOf = SUPPLY_SOURCE\n\
        Body = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n";

    let mut source = authored_snapshot_world(CONTENT);
    let position = Vec3::new(25.0, 0.0, 25.0);
    let negative = source.create_object("SignedWarehouse", Team::Neutral, position).unwrap();
    let empty = source.create_object("SignedWarehouse", Team::Neutral, position).unwrap();
    let generic = source.create_object("GenericReserve", Team::Neutral, position).unwrap();
    assert_eq!(source.host_object(negative).unwrap().warehouse_boxes(), -3);
    source.host_object_mut(negative).unwrap().set_carried_supply_boxes(2);
    source.host_object_mut(empty).unwrap().set_warehouse_boxes(0);
    source.host_object_mut(generic).unwrap().set_stored_supplies(2537);

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let snapshot = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut receiving = authored_snapshot_world(CONTENT);
    builder.restore_from_snapshot(&snapshot, &mut receiving).unwrap();
    assert_eq!(receiving.host_object(negative).unwrap().warehouse_boxes(), -3);
    assert_eq!(receiving.host_object(negative).unwrap().carried_supply_boxes(), 2);
    assert_eq!(receiving.host_object(empty).unwrap().warehouse_boxes(), 0);
    assert_eq!(receiving.host_object(generic).unwrap().work.stored_resources.supplies, 2537);
}

#[test]
fn snapshot_restore_preserves_explicit_zero_over_tracker_summary() {
    let mut source = GameLogic::new();
    let mut tank_template = ThingTemplate::new("TestTank");
    tank_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable);
    // C++ ThingTemplate ctor defaults m_isTrainable=FALSE (ThingTemplate.cpp:994)
    // and ExperienceTracker::addExperiencePoints drops XP for untrainable
    // objects (ExperienceTracker.cpp:138-139), so a promotable tank models an
    // IsTrainable=Yes unit.
    tank_template.veterancy.is_trainable = true;
    source
        .definitions.templates
        .insert("TestTank".to_string(), tank_template);

    // Control: identical chassis without IsTrainable — C++ must never promote it.
    let mut truck_template = ThingTemplate::new("TestTruck");
    truck_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable);
    source
        .definitions.templates
        .insert("TestTruck".to_string(), truck_template);

    let tank_id = source
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("failed to create tank");
    {
        let tank = source.host_object_mut(tank_id).expect("tank should exist");
        tank.gain_experience(
            180.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            &mut crate::game_logic::VeterancyFeedback::standalone(),
        );
        assert_eq!(tank.veterancy.experience.level, VeterancyLevel::Elite);
    }

    let truck_id = source
        .create_object("TestTruck", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("failed to create truck");
    {
        let truck = source
            .host_object_mut(truck_id)
            .expect("truck should exist");
        truck.gain_experience(
            180.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            &mut crate::game_logic::VeterancyFeedback::standalone(),
        );
        // C++ ExperienceTracker::addExperiencePoints: untrainable, so no XP and no level.
        assert_eq!(truck.veterancy.experience.level, VeterancyLevel::Rookie);
        assert_eq!(truck.veterancy.experience.current, 0.0);
    }

    let builder = SnapshotBuilder::new();
    let mut snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot creation failed");

    let tank_snapshot = snapshot
        .objects
        .get_mut(&tank_id)
        .expect("tank snapshot should exist");
    // XP/rank are mandatory even at zero/Rookie. This makes the redundant
    // tracker summary conflict with an explicit object record, not a legacy
    // missing field. C++ xfer preserves that record without a promotion replay.
    tank_snapshot.experience = Experience::default();
    tank_snapshot.health.current = tank_snapshot.health.maximum.min(100.0);
    tank_snapshot.health.maximum = 100.0;

    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("snapshot restore failed");

    let restored_tank = restored
        .host_object(tank_id)
        .expect("restored tank should exist");
    assert_eq!(restored_tank.veterancy.experience.level, VeterancyLevel::Rookie);
    assert_eq!(restored_tank.veterancy.experience.current, 0.0);
    assert_eq!(restored_tank.active_body_ledger.health.maximum, 100.0);
    assert_eq!(restored_tank.active_body_ledger.health.current, 100.0);

    let restored_truck = restored
        .host_object(truck_id)
        .expect("restored truck should exist");
    // Loading must not phantom-promote the untrainable control either.
    assert_eq!(restored_truck.veterancy.experience.level, VeterancyLevel::Rookie);
    assert_eq!(restored_truck.veterancy.experience.current, 0.0);
}

#[test]
fn snapshot_restore_preserves_building_production_modules_and_object_upgrades() {
    let mut source = GameLogic::new();
    source.add_player(Player::new(1, Team::USA, "USA", true));

    let mut barracks = ThingTemplate::new("USA_Barracks");
    barracks
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    barracks.construction.production_exit_metadata = Some(crate::game_logic::ProductionExitMetadata {
        style: crate::game_logic::ProductionExitStyle::Queue,
        unit_create_point: [0.0; 3],
        natural_rally_point: [0.0; 3],
        exit_delay_frames: 9,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    source
        .definitions.templates
        .insert("USA_Barracks".to_string(), barracks.clone());

    let mut ranger = ThingTemplate::new("USA_Ranger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_cost(225, 0);
    ranger.construction.build_time = 12.0;
    source.definitions.templates.insert("USA_Ranger".to_string(), ranger);

    let barracks_id = source
        .create_object("USA_Barracks", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("failed to create barracks");
    assert!(source.enqueue_production(barracks_id, "USA_Ranger".to_string()));
    {
        let building = source
            .host_object_mut(barracks_id)
            .expect("barracks should exist");
        let building_data = building
            .work.building_data
            .as_mut()
            .expect("barracks should have building data");
        building_data.production_queue[0].progress = 4.5;
        // C++ ProductionUpdate snapshots the authoritative integer counter,
        // not just this presentation-facing float.
        building_data.production_queue[0].construction_frames = 135;
        // Save after one member of a source-backed Queue modifier batch: both
        // remaining quantity and the per-Object delay/burst state must survive
        // rather than rebuilding an arbitrary fresh queue after load.
        building_data.production_queue[0].quantity_total = 2;
        building_data.production_queue[0].quantity_produced = 1;
        building.work.production.production_exit_state.delay_frames = 9;
        building.work.production.production_exit_state.initialized = true;
        building_data.rally_point = Some(Vec3::new(30.0, 0.0, 40.0));
        building.apply_upgrade_tag("UpgradeVeteranTraining");
    }

    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot creation failed");

    let mut restored = GameLogic::new();
    restored.add_player(Player::new(1, Team::USA, "USA", true));
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("snapshot restore failed");

    let restored_building = restored
        .host_object(barracks_id)
        .expect("restored barracks should exist");
    assert!(restored_building.has_upgrade_tag("UpgradeVeteranTraining"));
    let restored_data = restored_building
        .work.building_data
        .as_ref()
        .expect("restored barracks should keep building data");
    assert_eq!(restored_data.rally_point, Some(Vec3::new(30.0, 0.0, 40.0)));
    assert_eq!(restored_data.production_queue.len(), 1);
    let item = &restored_data.production_queue[0];
    assert_eq!(item.template_name, "USA_Ranger");
    assert_eq!(item.cost.supplies, 225);
    assert_eq!(
        generals_sim::production::production_total_logic_frames(item.total_time, false, 1.0),
        360,
        "restored queue retains C++ integer duration through the seconds carrier"
    );
    assert!((item.progress - 4.5).abs() < 0.001);
    assert_eq!(item.construction_frames, 135);
    assert_eq!(item.quantity_total, 2);
    assert_eq!(item.quantity_produced, 1);
    assert!(!item.is_upgrade());
    assert_eq!(restored_building.work.production.production_exit_state.delay_frames, 9);
    assert_eq!(restored_building.work.production.production_exit_state.burst_remaining, 0);
    assert!(restored_building.work.production.production_exit_state.initialized);
}

#[test]
fn player_research_and_building_production_restore_from_their_owners() {
    let mut source = GameLogic::new();
    source.add_player(Player::new(3, Team::USA, "Commander", true));
    {
        let player = source
            .get_player_mut(3)
            .expect("player should exist for state setup");
        player
            .unlocked_sciences
            .insert("SciencePathfinder".to_string());
        player.add_completed_upgrade("UpgradeVeteranTraining");
        player
            .queued_upgrades
            .insert("UpgradeAdvancedTraining".to_string());
    }

    let mut barracks = ThingTemplate::new("USA_Barracks");
    barracks
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    source
        .definitions.templates
        .insert("USA_Barracks".to_string(), barracks.clone());

    let mut ranger = ThingTemplate::new("USA_Ranger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_cost(225, 0);
    ranger.construction.build_time = 8.0;
    source.definitions.templates.insert("USA_Ranger".to_string(), ranger);

    let barracks_id = source
        .create_object("USA_Barracks", Team::USA, Vec3::new(5.0, 0.0, 5.0))
        .expect("failed to create barracks");
    source
        .create_object("USA_Ranger", Team::USA, Vec3::new(8.0, 0.0, 8.0))
        .expect("failed to create ranger");
    assert!(source.enqueue_production(barracks_id, "USA_Ranger".to_string()));
    assert!(source.enqueue_production(barracks_id, "USA_Ranger".to_string()));

    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot creation failed");
    let player_snapshot = snapshot
        .players
        .iter()
        .find(|p| p.id == 3)
        .expect("player snapshot should exist");

    assert_eq!(player_snapshot.research_queue, ["UpgradeAdvancedTraining"]);
    assert_eq!(player_snapshot.upgrades, ["UpgradeVeteranTraining"]);

    let snapshot = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
    let player = restored.get_player(3).unwrap();
    assert!(player.unlocked_sciences.contains("SciencePathfinder"));
    assert!(player.queued_upgrades.contains("UpgradeAdvancedTraining"));
    assert!(player.completed_upgrades.contains("UpgradeVeteranTraining"));
    assert!(!player.completed_upgrades.contains("SciencePathfinder"));
    let queue = &restored
        .host_object(barracks_id)
        .unwrap()
        .work.building_data
        .as_ref()
        .unwrap()
        .production_queue;
    assert_eq!(queue.len(), 2);
    assert!(queue.iter().all(|item| item.template_name == "USA_Ranger"));
}

#[test]
fn snapshot_restore_preserves_weather_state() {
    let mut source = GameLogic::new();
    source.set_weather_state("sandstorm", 0.7, 90.0, 30.0);
    source.set_weather_visible(false);

    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot creation failed");
    assert_eq!(snapshot.weather.current_weather, "sandstorm");
    assert!((snapshot.weather.intensity - 0.7).abs() < 0.0001);
    assert!((snapshot.weather.duration_remaining - 90.0).abs() < 0.0001);
    assert!((snapshot.weather.next_change_time - 30.0).abs() < 0.0001);
    assert!(!snapshot.weather.visible);

    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("snapshot restore failed");
    let weather = restored.weather_state();
    assert_eq!(weather.current_weather, "sandstorm");
    assert!((weather.intensity - 0.7).abs() < 0.0001);
    assert!((weather.duration_remaining - 90.0).abs() < 0.0001);
    assert!((weather.next_change_time - 30.0).abs() < 0.0001);
    assert!(!weather.visible);
}

#[test]
fn snapshot_restore_keeps_each_movers_exact_route_and_combat_latch() {
    let mut source = GameLogic::new();
    let mut template = ThingTemplate::new("TestMover");
    template.add_kind_of(KindOf::Vehicle).set_health(100.0);
    source.definitions.templates.insert(template.name.clone(), template);

    let origin = Vec3::new(1.0, 0.0, 1.0);
    let destination = Vec3::new(21.0, 0.0, 11.0);
    let mover_id = source.create_object("TestMover", Team::USA, origin).unwrap();
    let idle_id = source.create_object("TestMover", Team::USA, origin).unwrap();
    let target_id = source
        .create_object("TestMover", Team::China, destination)
        .unwrap();
    assert!(source.host_object(target_id).unwrap().is_alive());
    {
        let mover = source.host_object_mut(mover_id).unwrap();
        mover.status.moving = true;
        mover.movement.target_position = Some(destination);
        mover.movement.path = crate::game_logic::pathfinding::PathRoute::from_coords(vec![
            origin,
            Vec3::new(11.000_4, 0.0, 6.0),
            destination,
        ]);
        mover.movement.path_cursor = mover.movement.path.cursor_at_ordinal(1);
    }
    {
        let idle = source.host_object_mut(idle_id).unwrap();
        assert!(idle.is_alive());
        assert_eq!(idle.ai_state(), AIState::Idle);
        idle.movement.target_position = Some(destination);
        idle.targeting.target = Some(target_id);
        // Attack intent is a separate latch from the current AI state.
        idle.status.attacking = true;
    }

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let snapshot = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();

    let mover = restored.host_object(mover_id).unwrap();
    let original = source.host_object(mover_id).unwrap();
    assert_eq!(mover.movement.path, original.movement.path);
    assert_eq!(mover.movement.path_cursor, original.movement.path_cursor);
    assert_eq!(mover.movement.target_position, Some(destination));
    let idle = restored.host_object(idle_id).unwrap();
    assert!(idle.movement.path.is_empty());
    assert_eq!(idle.movement.path_cursor.current(), None);
    assert_eq!(idle.movement.target_position, Some(destination));
    assert!(!idle.status.moving);
    assert!(idle.status.attacking);
    assert_eq!(idle.targeting.target, Some(target_id));
    assert_eq!(idle.ai_state(), AIState::Idle);
}

#[test]
fn snapshot_restore_preserves_secondary_weapon_and_active_slot() {
    let mut source = GameLogic::new();
    let mut ranger = ThingTemplate::new("USA_Ranger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable);
    source.definitions.templates.insert("USA_Ranger".to_string(), ranger);

    let ranger_id = source
        .create_object("USA_Ranger", Team::USA, Vec3::new(5.0, 0.0, 5.0))
        .expect("failed to create ranger");

    let primary = Weapon {
        damage: 25.0,
        range: 120.0,
        min_range: 0.0,
        reload_time: 0.5,
        last_fire_time: 12.5,
        last_fire_frame: 0,
        ammo: Some(28),
        clip_size: 0,
        clip_reload_time: 0.0,
        can_target_air: false,
        can_target_ground: true,
        projectile_speed: 0.0,
        pre_attack_delay: 0.0,
        splash_radius: 0.0,
        suspend_fx_frame: 0,
        reloading_clip: false,
        last_bonus_rof: 0.0,
        next_fire_frame: 0,
        reload_started_frame: 0,
        frame_clock_active: false,
        frame_clock_status: Default::default(),
    };
    let secondary = Weapon {
        damage: 80.0,
        range: 90.0,
        min_range: 5.0,
        reload_time: 2.0,
        last_fire_time: 3.25,
        last_fire_frame: 0,
        ammo: Some(4),
        clip_size: 0,
        clip_reload_time: 0.0,
        can_target_air: false,
        can_target_ground: true,
        projectile_speed: 40.0,
        pre_attack_delay: 0.1,
        splash_radius: 0.0,
        suspend_fx_frame: 0,
        reloading_clip: false,
        last_bonus_rof: 0.0,
        next_fire_frame: 0,
        reload_started_frame: 0,
        frame_clock_active: false,
        frame_clock_status: Default::default(),
    };

    {
        let unit = source
            .host_object_mut(ranger_id)
            .expect("ranger should exist");
        unit.armament.weapon = Some(primary.clone());
        unit.armament.secondary_weapon = Some(Box::new(secondary.clone()));
        unit.armament.firing.active_weapon_slot = 1;
        unit.apply_upgrade_tag("Upgrade_AmericaRangerFlashBangGrenade");
    }

    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot creation failed");

    let snap_obj = snapshot
        .objects
        .get(&ranger_id)
        .expect("ranger snapshot should exist");
    let [saved_primary, saved_secondary, absent] = &snap_obj.weapons;
    let saved_primary = &saved_primary.as_ref().unwrap().weapon;
    let saved_secondary = &saved_secondary.as_ref().unwrap().weapon;
    assert!(absent.is_none());
    assert!((saved_primary.damage - primary.damage).abs() < f32::EPSILON);
    assert!((saved_secondary.damage - secondary.damage).abs() < f32::EPSILON);
    assert!((saved_secondary.last_fire_time - secondary.last_fire_time).abs() < 0.0001);
    assert_eq!(snap_obj.status.active_weapon_slot, 1);

    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("snapshot restore failed");

    let unit = restored
        .host_object(ranger_id)
        .expect("restored ranger should exist");
    let restored_primary = unit
        .armament.weapon
        .as_ref()
        .expect("primary weapon must survive load");
    let restored_secondary = unit
        .armament.secondary_weapon
        .as_ref()
        .expect("secondary weapon must survive load");

    assert!((restored_primary.damage - primary.damage).abs() < f32::EPSILON);
    assert!((restored_primary.last_fire_time - primary.last_fire_time).abs() < 0.0001);
    assert_eq!(restored_primary.ammo, primary.ammo);

    assert!((restored_secondary.damage - secondary.damage).abs() < f32::EPSILON);
    assert!((restored_secondary.range - secondary.range).abs() < f32::EPSILON);
    assert!((restored_secondary.min_range - secondary.min_range).abs() < f32::EPSILON);
    assert!((restored_secondary.reload_time - secondary.reload_time).abs() < f32::EPSILON);
    assert!(
        (restored_secondary.last_fire_time - secondary.last_fire_time).abs() < 0.0001,
        "secondary last_fire_time must survive or reload timing desyncs"
    );
    assert_eq!(restored_secondary.ammo, secondary.ammo);
    assert!(
        (restored_secondary.projectile_speed - secondary.projectile_speed).abs() < f32::EPSILON
    );
    assert_eq!(unit.armament.firing.active_weapon_slot, 1);
    assert!(unit.has_upgrade_tag("Upgrade_AmericaRangerFlashBangGrenade"));
}

#[test]
fn snapshot_restore_preserves_sparse_slots_and_zero_stat_weapon() {
    use crate::game_logic::object::WeaponFireStatus;

    let mut source = GameLogic::new();
    source
        .definitions.templates
        .insert("TestUnit".to_string(), ThingTemplate::new("TestUnit"));

    let id = source
        .create_object("TestUnit", Team::USA, Vec3::ZERO)
        .expect("create unit");
    let secondary = Weapon {
        damage: 50.0,
        range: 75.0,
        min_range: 0.0,
        reload_time: 1.0,
        last_fire_time: 9.0,
        last_fire_frame: 0,
        ammo: None,
        clip_size: 0,
        clip_reload_time: 0.0,
        can_target_air: true,
        can_target_ground: true,
        projectile_speed: 100.0,
        pre_attack_delay: 0.0,
        splash_radius: 0.0,
        suspend_fx_frame: 0,
        reloading_clip: false,
        last_bonus_rof: 0.0,
        next_fire_frame: 0,
        reload_started_frame: 0,
        frame_clock_active: false,
        frame_clock_status: Default::default(),
    };
    {
        let unit = source.host_object_mut(id).expect("unit");
        unit.armament.weapon = None;
        unit.armament.secondary_weapon = Some(Box::new(secondary.clone()));
        // A weapon whose properties look like the removed save pad is still
        // an installed weapon. Its absolute deadlines are independent of stats.
        unit.armament.tertiary_weapon = Some(Box::new(Weapon {
            damage: 0.0,
            range: 0.0,
            min_range: 0.0,
            reload_time: 0.0,
            last_fire_time: 0.0,
            last_fire_frame: 17,
            ammo: None,
            clip_size: 0,
            clip_reload_time: 0.0,
            can_target_air: false,
            can_target_ground: false,
            projectile_speed: 0.0,
            pre_attack_delay: 0.0,
            splash_radius: 0.0,
            suspend_fx_frame: 43,
            reloading_clip: false,
            last_bonus_rof: 0.0,
            next_fire_frame: 42,
            reload_started_frame: 0,
            frame_clock_active: true,
            frame_clock_status: WeaponFireStatus::BetweenFiringShots,
        }));
        unit.armament.firing.active_weapon_slot = 1;
    }

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    let snapshot = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore");

    let unit = restored.host_object(id).expect("restored unit");
    assert!(
        unit.armament.weapon.is_none(),
        "primary slot must stay empty"
    );
    let sec = unit
        .armament.secondary_weapon
        .as_ref()
        .expect("secondary-only must restore");
    assert!((sec.damage - 50.0).abs() < f32::EPSILON);
    assert!((sec.last_fire_time - 9.0).abs() < 0.0001);
    assert_eq!(unit.armament.firing.active_weapon_slot, 1);
    let tertiary = unit
        .armament.tertiary_weapon
        .as_ref()
        .expect("installed zero-stat weapon");
    assert_eq!(tertiary.last_fire_frame, 17);
    assert_eq!(tertiary.next_fire_frame, 42);
    assert!(tertiary.frame_clock_active);
    assert_eq!(
        tertiary.frame_clock_status,
        WeaponFireStatus::BetweenFiringShots
    );
    assert_eq!(tertiary.suspend_fx_frame, 43);
}

#[test]
fn snapshot_restore_preserves_tertiary_weapon_and_permanent_lock() {
    use crate::game_logic::object::WeaponFireStatus;
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "ThreeSlotSave".to_string(),
        ThingTemplate::new("ThreeSlotSave"),
    );
    let id = source
        .create_object("ThreeSlotSave", Team::USA, Vec3::ZERO)
        .expect("create three-slot source");
    let tertiary = Weapon {
        damage: 73.0,
        range: 220.0,
        last_fire_time: 3.5,
        ammo: Some(0),
        next_fire_frame: 317,
        reload_started_frame: 280,
        frame_clock_active: true,
        reloading_clip: true,
        frame_clock_status: WeaponFireStatus::ReloadingClip,
        ..Weapon::default()
    };
    {
        let object = source.host_object_mut(id).expect("source object");
        object.armament.bonuses.target_faerie_fire = true;
        object.armament.bonuses.garrisoned = true;
        object.armament.weapon = Some(Weapon {
            damage: 7.0,
            range: 100.0,
            frame_clock_active: true,
            frame_clock_status: WeaponFireStatus::OutOfAmmo,
            ammo: Some(0),
            ..Weapon::default()
        });
        object.armament.secondary_weapon = Some(Box::new(Weapon {
            damage: 17.0,
            range: 100.0,
            frame_clock_active: true,
            frame_clock_status: WeaponFireStatus::BetweenFiringShots,
            ammo: Some(0),
            ..Weapon::default()
        }));
        object.armament.tertiary_weapon = Some(Box::new(tertiary.clone()));
        assert!(object.set_weapon_lock(2, WeaponLockType::LockedPermanently));
    }

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    let bytes = generals_save::codec::encode(&snapshot).expect("encode weapon clocks");
    let snapshot = super::super::world_codec::decode_bincode_world_snapshot(&bytes)
        .expect("decode weapon clocks");
    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore");

    let object = restored.host_object(id).expect("restored object");
    assert_eq!(object.armament.firing.active_weapon_slot, 2);
    assert_eq!(object.armament.firing.weapon_lock_slot, 2);
    assert_eq!(object.armament.firing.weapon_lock_type, WeaponLockType::LockedPermanently);
    let restored_tertiary = object.armament.tertiary_weapon.as_deref().expect("third slot");
    assert!((restored_tertiary.damage - tertiary.damage).abs() < f32::EPSILON);
    assert_eq!(restored_tertiary.ammo, tertiary.ammo);
    assert!((restored_tertiary.last_fire_time - tertiary.last_fire_time).abs() < f32::EPSILON);
    assert_eq!(restored_tertiary.next_fire_frame, 317);
    assert_eq!(restored_tertiary.reload_started_frame, 280);
    assert!(object.armament.bonuses.target_faerie_fire);
    assert!(object.armament.bonuses.garrisoned);
    assert!(restored_tertiary.frame_clock_active);
    assert!(restored_tertiary.reloading_clip);
    assert_eq!(restored_tertiary.frame_clock_status, WeaponFireStatus::ReloadingClip);
    let primary = object.armament.weapon.as_ref().unwrap();
    let secondary = object.armament.secondary_weapon.as_deref().unwrap();
    assert_eq!(primary.ammo, Some(0));
    assert_eq!(secondary.ammo, Some(0));
    assert_eq!(primary.frame_clock_status, WeaponFireStatus::OutOfAmmo);
    assert_eq!(secondary.frame_clock_status, WeaponFireStatus::BetweenFiringShots);
}

#[test]
fn save_file_roundtrip_preserves_secondary_weapon() {
    use crate::save_load::{GameDifficulty, SaveFileManager, SaveFileType, SaveGameInfo};
    use std::time::{Duration, SystemTime};

    let save_dir = tempfile::TempDir::new().expect("temp save dir");
    let mut manager = SaveFileManager::with_save_directory(save_dir.path());
    manager.init().expect("save manager init");

    const CONTENT: &str = r#"
Weapon SaveRangerPrimary
  PrimaryDamage = 20
  AttackRange = 100
End
Weapon SaveRangerSecondary
  PrimaryDamage = 55
  AttackRange = 80
  DelayBetweenShots = 1500
  ClipSize = 3
End
Object SaveSecondaryRanger
  KindOf = INFANTRY SELECTABLE CAN_ATTACK
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
  WeaponSet
    Conditions = None
    Weapon = PRIMARY SaveRangerPrimary
    Weapon = SECONDARY SaveRangerSecondary
  End
End
"#;
    let mut source = authored_snapshot_world(CONTENT);

    let id = source
        .create_object("SaveSecondaryRanger", Team::USA, Vec3::new(12.0, 0.0, 8.0))
        .expect("create ranger");
    {
        let unit = source.host_object_mut(id).expect("ranger");
        unit.armament.weapon.as_mut().expect("authored primary").last_fire_time = 1.0;
        let secondary = unit.armament.secondary_weapon.as_deref_mut().expect("authored secondary");
        secondary.last_fire_time = 4.5;
        secondary.ammo = Some(2);
        unit.armament.firing.active_weapon_slot = 1;
    }

    let info = SaveGameInfo {
        pristine_map_name: None,
        filename: "secondary_weapon_rt".to_string(),
        display_name: "Secondary Weapon Roundtrip".to_string(),
        description: "residual secondary_weapon save/load".to_string(),
        map_name: "ResidualMap".to_string(),
        campaign_side: None,
        mission_number: None,
        save_date: SystemTime::now(),
        game_version: env!("CARGO_PKG_VERSION").to_string(),
        play_time: Duration::from_secs(0),
        difficulty: GameDifficulty::Medium,
        save_type: SaveFileType::Normal,
    };
    manager
        .save_game("secondary_weapon_rt", &source, &info)
        .expect("save");

    let mut loaded = authored_snapshot_world(CONTENT);
    manager
        .load_game("secondary_weapon_rt", &mut loaded)
        .expect("load");

    let unit = loaded.host_object(id).expect("loaded unit");
    let secondary = unit
        .armament.secondary_weapon
        .as_ref()
        .expect("secondary must remain bound after file load");
    assert!((secondary.damage - 55.0).abs() < f32::EPSILON);
    assert!((secondary.last_fire_time - 4.5).abs() < 0.0001);
    assert_eq!(secondary.ammo, Some(2));
    assert_eq!(unit.armament.firing.active_weapon_slot, 1);
    assert!(unit.armament.weapon.is_some());
}

#[test]
fn snapshot_roundtrip_stages_primary_and_secondary_barrel_cursors() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "BarrelCursorTank".to_string(),
        ThingTemplate::new("BarrelCursorTank"),
    );
    let id = source
        .create_object("BarrelCursorTank", Team::USA, Vec3::ZERO)
        .expect("create barrel cursor object");
    source.restore_weapon_discharge_next_sequence(43);
    {
        let object = source.host_object_mut(id).expect("source object");
        object.armament.weapon = Some(Weapon {
            damage: 10.0,
            range: 100.0,
            ..Weapon::default()
        });
        object.armament.secondary_weapon = Some(Box::new(Weapon {
            damage: 20.0,
            range: 80.0,
            ..Weapon::default()
        }));
        object.armament.firing.weapon_instances[0].current_barrel = 2;
        object.armament.firing.weapon_instances[0].shots_left_on_barrel = 1;
        object.armament.firing.weapon_instances[1].current_barrel = 1;
        object.armament.firing.weapon_instances[1].shots_left_on_barrel = 1;
        assert!(object.restore_weapon_discharge_marker(42, 1, 1, 9_001));
    }

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    let cursor_snapshot = snapshot.objects[&id]
        .weapons
        .each_ref()
        .map(|slot| slot.as_ref().map(|saved| saved.barrel));
    assert_eq!(cursor_snapshot[0].unwrap().current_barrel, 2);
    assert_eq!(cursor_snapshot[1].unwrap().current_barrel, 1);
    assert_eq!(snapshot.next_weapon_discharge_sequence, 43);
    assert_eq!(cursor_snapshot[1].unwrap().shots_left_on_barrel, 1);
    let marker_snapshot = &snapshot.objects[&id];
    assert_eq!(marker_snapshot.last_weapon_discharge_sequence, 42);
    assert_eq!(marker_snapshot.last_weapon_discharge_slot, 1);
    assert_eq!(marker_snapshot.last_weapon_discharge_barrel, 1);
    assert_eq!(marker_snapshot.last_weapon_discharge_frame, 9_001);

    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore");
    let staged_resnapshot = builder
        .create_world_snapshot(&restored)
        .expect("re-snapshot before fresh topology is available");
    assert_eq!(
        staged_resnapshot.objects[&id].weapons[0]
            .as_ref()
            .map(|saved| saved.barrel),
        cursor_snapshot[0],
        "a save made before W3D topology validation must retain the raw staged primary cursor"
    );
    assert_eq!(
        staged_resnapshot.objects[&id].weapons[1]
            .as_ref()
            .map(|saved| saved.barrel),
        cursor_snapshot[1],
        "a save made before W3D topology validation must retain the raw staged secondary cursor"
    );
    let object = restored.host_object_mut(id).expect("restored object");
    // The restore call stored raw cursors while the host still had its safe
    // one-barrel fallback. Applying validated topology consumes them once.
    assert!(object.set_weapon_barrel_count_for_slot(0, 3));
    assert!(object.set_weapon_barrel_count_for_slot(1, 2));
    assert_eq!(
        object
            .weapon_barrel_state_for_slot(0)
            .expect("primary cursor")
            .current_barrel,
        2
    );
    assert_eq!(
        object
            .weapon_barrel_state_for_slot(1)
            .expect("secondary cursor")
            .current_barrel,
        1
    );
    assert_eq!(
        object.weapon_discharge_marker(),
        crate::game_logic::WeaponDischargeMarker {
            sequence: 42,
            weapon_slot: 1,
            fired_barrel: 1,
            logic_frame: 9_001,
        }
    );
    assert_eq!(restored.weapon_discharge_next_sequence_for_snapshot(), 43);
}

#[test]
fn snapshot_roundtrip_pristine_authored_shots_per_barrel_does_not_become_one() {
    let ini_content = r#"
Weapon __RustSnapshotPristineFiveShotWeapon
  AttackRange = 100.0
  PrimaryDamage = 25.0
  ShotsPerBarrel = 5
End
Object SnapshotPristineFiveShotTank
  KindOf = VEHICLE CAN_ATTACK
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
  WeaponSet
    Conditions = None
    Weapon = PRIMARY __RustSnapshotPristineFiveShotWeapon
  End
End
"#;
    let mut source = authored_snapshot_world(ini_content);
    let id = source
        .create_object("SnapshotPristineFiveShotTank", Team::USA, Vec3::ZERO)
        .expect("create source weapon object");

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    assert_eq!(
        snapshot.objects[&id].weapons[0]
            .as_ref()
            .unwrap()
            .barrel
            .shots_left_on_barrel, 0,
        "uninitialized Main cursor must keep the authored-cadence sentinel"
    );

    let mut restored = authored_snapshot_world(ini_content);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore");
    let restored = restored
        .host_object_mut(id)
        .expect("restored source weapon object");
    assert!(
        restored
            .armament
            .firing
            .weapon_instances
            .present_mut()
            .is_none()
    );
    assert_eq!(restored.weapon_barrel_cursor_for_snapshot(0), Some((0, 0)));
    assert!(restored.armament.weapon.is_some(), "the authored slot must exist before accepting shots");
    assert!(
        restored.set_weapon_barrel_count_for_slot(0, 2),
        "fresh validated topology may configure the restored first barrel"
    );
    assert_eq!(
        {
            let state = restored
                .weapon_barrel_state_for_slot(0)
                .expect("restored PRIMARY cursor");
            (
                state.current_barrel,
                state.shots_per_barrel,
                state.shots_left_on_barrel,
            )
        },
        (0, 5, 5),
        "a pristine five-shot Weapon must resume with its authored first barrel cadence"
    );
    for _ in 0..4 {
        restored.advance_weapon_barrel_after_shot(0);
    }
    assert_eq!(
        restored
            .weapon_barrel_state_for_slot(0)
            .expect("post-shot PRIMARY cursor")
            .current_barrel,
        0,
        "the first four shots remain on barrel zero"
    );
    restored.advance_weapon_barrel_after_shot(0);
    assert_eq!(
        restored
            .weapon_barrel_state_for_slot(0)
            .expect("fifth-shot PRIMARY cursor")
            .current_barrel,
        1,
        "the authored fifth shot advances to the next validated barrel"
    );
}

#[test]
fn conditional_weapon_barrel_cursor_roundtrips_with_the_selected_row() {
    let content = r#"
Weapon BaseBarrelWeapon
  AttackRange = 100
  PrimaryDamage = 25
  ShotsPerBarrel = 2
End
Weapon UpgradeBarrelWeapon
  AttackRange = 100
  PrimaryDamage = 25
  ShotsPerBarrel = 3
End
Object ConditionalBarrelTank
  KindOf = VEHICLE CAN_ATTACK
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
  WeaponSet
    Conditions = None
    Weapon = PRIMARY BaseBarrelWeapon
  End
  WeaponSet
    Conditions = PLAYER_UPGRADE
    Weapon = PRIMARY UpgradeBarrelWeapon
  End
End
"#;
    let mut source = authored_snapshot_world(content);
    let id = source.create_object("ConditionalBarrelTank", Team::USA, Vec3::ZERO).unwrap();
    let object = source.host_object_mut(id).unwrap();
    object.set_weapon_condition_at_frame(generals_sim::weapon::WeaponSetType::PlayerUpgrade as u8, true, 0);
    assert_eq!(
        object.active_weapon_barrel_source_identities()[0].as_deref(),
        Some("UpgradeBarrelWeapon"),
    );
    assert!(object.set_weapon_barrel_count_for_slot(0, 2));
    for _ in 0..4 {
        object.advance_weapon_barrel_after_shot(0);
    }
    assert_eq!(object.weapon_barrel_cursor_for_snapshot(0), Some((1, 2)));

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut restored = authored_snapshot_world(content);
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
    let object = restored.host_object_mut(id).unwrap();
    assert!(object.set_weapon_barrel_count_for_slot(0, 2));
    assert_eq!(object.fired_barrel_for_slot(0), Some(1));
    assert_eq!(object.weapon_barrel_cursor_for_snapshot(0), Some((1, 2)));
}

mod drawable_and_typed_world;
mod queued_strikes_and_upgrades;
