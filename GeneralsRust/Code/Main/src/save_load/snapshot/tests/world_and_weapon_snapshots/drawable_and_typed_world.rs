//! Behavior suite extracted from the original test module.
use super::super::*;
use super::authored_snapshot_world;

#[test]
fn drawable_camo_stealth_look_snapshot_residual_wave79() {
    let mut source = GameLogic::new();
    let mut template = ThingTemplate::new("CamoDrawableSnap");
    template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    source.templates.insert("CamoDrawableSnap".into(), template);
    let id = source
        .create_object("CamoDrawableSnap", Team::GLA, glam::Vec3::ZERO)
        .expect("create");
    {
        let obj = source./* Wave 950 */ host_object_mut(id).expect("obj");
        // HostCamoStealthLook::VisibleDetected = 3
        obj.camo_stealth_look = 3;
        obj.status.stealthed = true;
        obj.status.detected = true;
    }

    let builder = SnapshotBuilder::new();
    let snap = builder.create_world_snapshot(&source).expect("snap");
    let obj_snap = snap.objects.get(&id).expect("obj snap");
    assert_eq!(obj_snap.status.camo_stealth_look, 3);
    assert!(obj_snap.status.stealthed);
    assert!(obj_snap.status.detected);

    let mut restored = GameLogic::new();
    restored.templates = source.templates.clone();
    builder
        .restore_from_snapshot(&snap, &mut restored)
        .expect("restore");
    let obj = restored.host_object(id).expect("restored obj");
    assert_eq!(obj.camo_stealth_look, 3);
    assert!(obj.status.stealthed);
    assert!(obj.status.detected);
    assert!(honesty_drawable_residual_fields_wave79_ok());
}

#[test]
fn stealth_detection_expires_frame_survives_snapshot_and_clears_detected() {
    let mut source = GameLogic::new();
    source.set_current_frame(50);
    let mut template = ThingTemplate::new("StealthExpirySnap");
    template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable);
    template.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 0,
        ..Default::default()
    });
    source
        .templates
        .insert("StealthExpirySnap".into(), template);
    let id = source
        .create_object("StealthExpirySnap", Team::GLA, glam::Vec3::ZERO)
        .expect("create");
    {
        let obj = source.host_object_mut(id).expect("obj");
        obj.status.stealthed = true;
        obj.status.detected = true;
        obj.stealth_update.detection_expires_frame = 100;
        obj.stealth_update.allowed_frame = 80;
    }

    let builder = SnapshotBuilder::new();
    let snap = builder.create_world_snapshot(&source).expect("snap");
    let obj_snap = snap.objects.get(&id).expect("obj snap");
    assert_eq!(obj_snap.stealth.runtime.detection_expires_frame, 100);
    assert_eq!(obj_snap.stealth.runtime.allowed_frame, 80);
    assert!(obj_snap.status.detected);
    assert!(obj_snap.status.stealthed);

    let mut restored = GameLogic::new();
    restored.templates = source.templates.clone();
    builder
        .restore_from_snapshot(&snap, &mut restored)
        .expect("restore");
    {
        let obj = restored.host_object(id).expect("restored obj");
        assert_eq!(obj.stealth_update.detection_expires_frame, 100);
        assert_eq!(obj.stealth_update.allowed_frame, 80);
        assert!(obj.status.detected);
        assert!(obj.status.stealthed);
    }

    // Before expiry: DETECTED must hold (C++ `m_detectionExpiresFrame > now`).
    restored.frame = 99;
    restored.update_stealth_and_detection().unwrap();
    {
        let obj = restored.host_object(id).expect("pre-expiry");
        assert!(
            obj.status.detected,
            "DETECTED must hold before expiry frame"
        );
        assert_eq!(obj.stealth_update.detection_expires_frame, 100);
    }

    // At expiry: host gate `frame >= detection_expires_frame` clears DETECTED.
    restored.frame = 100;
    restored.update_stealth_and_detection().unwrap();
    let obj = restored.host_object(id).expect("post-expiry");
    assert!(
        !obj.status.detected,
        "DETECTED must expire after load once detection_expires_frame is reached"
    );
    assert!(
        obj.status.stealthed,
        "stealth remains after detection expires"
    );
    assert_eq!(obj.stealth_update.detection_expires_frame, 100);
}

#[test]
fn popup_and_host_write_versioned_archive_and_restore_authority() {
    use crate::save_load::{GameDifficulty, SaveFileManager, SaveFileType, SaveGameInfo};
    use std::fs;
    use std::time::{Duration, SystemTime};

    let save_dir = tempfile::TempDir::new().expect("temp save dir");
    let mut manager = SaveFileManager::with_save_directory(save_dir.path());
    manager.init().expect("init");

    const CONTENT: &str = "Object AuthTank\nKindOf = VEHICLE\nBody = ActiveBody Body\nMaxHealth = 200\nInitialHealth = 200\nEnd\nEnd\n";
    let mut source = authored_snapshot_world(CONTENT);
    source.add_player(Player::new(1, Team::USA, "P1", true));
    let id = source
        .create_object("AuthTank", Team::USA, Vec3::new(12.0, 0.0, 8.0))
        .expect("create");
    {
        let obj = source.host_object_mut(id).expect("obj");
        obj.health.current = 77.0;
        obj.health.maximum = 200.0;
    }

    let info = SaveGameInfo {
        pristine_map_name: None,
        filename: "auth_rt".to_string(),
        display_name: "Auth".to_string(),
        description: "host authoritative restore".to_string(),
        map_name: "AuthMap".to_string(),
        campaign_side: None,
        mission_number: None,
        save_date: SystemTime::now(),
        game_version: env!("CARGO_PKG_VERSION").to_string(),
        play_time: Duration::from_secs(0),
        difficulty: GameDifficulty::Medium,
        save_type: SaveFileType::Normal,
    };
    manager.save_game("auth_rt", &source, &info).expect("save");

    let path = manager.get_save_path("auth_rt");
    assert!(
        path.extension().and_then(|e| e.to_str()) == Some("sav"),
        "host must write .sav like Popup"
    );
    let bytes = fs::read(&path).expect("read sav");
    assert!(
        bytes.starts_with(crate::save_load::save_file::VERSIONED_SAVE_MAGIC),
        "host and popup saves share the production versioned archive container"
    );

    let mut loaded = authored_snapshot_world(CONTENT);
    loaded.add_player(Player::new(1, Team::USA, "P1", true));
    manager.load_game("auth_rt", &mut loaded).expect("load");

    let hp = loaded
        .host_authoritative_health(id)
        .expect("authoritative HP");
    assert!(
        (hp - 77.0).abs() < 0.01,
        "restored HP must be host_authoritative, got {hp}"
    );
    let pose = loaded
        .host_authoritative_pose(id)
        .expect("authoritative pose");
    assert!((pose[0] - 12.0).abs() < 0.01 && (pose[2] - 8.0).abs() < 0.01);
}

#[test]
fn companion_aware_save_preserves_client_drawable_snapshot() {
    use crate::save_load::{GameDifficulty, SaveFileManager, SaveFileType, SaveGameInfo};
    use std::time::{Duration, SystemTime};

    let save_dir = tempfile::TempDir::new().expect("temp save dir");
    let mut manager = SaveFileManager::with_save_directory(save_dir.path());
    manager.init().expect("init");
    let client_drawables = ClientDrawableWorldSnapshot {
        drawables: vec![ClientDrawableStateSnapshot {
            object_id: 17,
            draw_module_index: 1,
            source_template_name: "CompanionTank".to_string(),
            model_key: "UVCompanion".to_string(),
            selected_condition_state_index: 3,
            animation: Some(ClientDrawableAnimationSnapshot {
                hierarchy_animation: "UVCompanion.UVCompanion".to_string(),
                frame: 8.25,
                mode: ClientDrawableAnimationMode::Loop,
            }),
            last_seen_weapon_discharge_sequence: 31,
            recoil_slots: [
                vec![ClientDrawableRecoilSnapshot {
                    phase: ClientDrawableRecoilPhase::Settle,
                    shift: 0.125,
                    recoil_rate: 0.75,
                }],
                Vec::new(),
                Vec::new(),
            ],
        }],
    };
    let save_info = SaveGameInfo {
        pristine_map_name: None,
        filename: "client_drawable_companion".to_string(),
        display_name: "Client Drawable Companion".to_string(),
        description: "v4 renderer companion".to_string(),
        map_name: "CompanionMap".to_string(),
        campaign_side: None,
        mission_number: None,
        save_date: SystemTime::now(),
        game_version: env!("CARGO_PKG_VERSION").to_string(),
        play_time: Duration::ZERO,
        difficulty: GameDifficulty::Medium,
        save_type: SaveFileType::Normal,
    };

    manager
        .save_game_with_client_drawable_snapshot(
            "client_drawable_companion",
            &GameLogic::new(),
            client_drawables.clone(),
            &save_info,
        )
        .expect("save companion");
    let crate::save_load::DecodedGameSave {
        snapshot,
        save_info: loaded_info,
        ..
    } = manager
        .load_game_snapshot("client_drawable_companion")
        .expect("decode companion");
    assert_eq!(loaded_info.map_name, "CompanionMap");
    assert_eq!(snapshot.client_drawables, client_drawables);
}

#[test]
fn typed_world_preserves_hacker_disable_tail() {
    use super::super::test_snapshot_defaults::{default_object_snapshot, default_player_snapshot};
    use crate::game_logic::{HackerDisableChannelPhase, HackerDisableChannelState};

    let object_id = ObjectId(93);
    let mut world = WorldSnapshot::default();
    world.version = WORLD_SNAPSHOT_BINCODE_VERSION;
    let mut object = default_object_snapshot();
    object.id = object_id;
    object.template_name = "V3HdbDirectXferObject".to_string();
    object.hacker_disable_channel = Some(HackerDisableChannelState::new(
        ObjectId(94),
        HackerDisableChannelPhase::Packing,
        777,
    ));
    world.lifecycle_records.object_order.push(object_id);
    world.objects.insert(object_id, object);
    let mut player = default_player_snapshot();
    player.id = 19;
    player.name = "V3PostObjectAlignment".to_string();
    world.players.push(player);

    let bytes = world.to_bytes().unwrap();
    let restored = WorldSnapshot::from_bytes(&bytes).unwrap();

    assert_eq!(restored.version, WORLD_SNAPSHOT_BINCODE_VERSION);
    assert_eq!(restored.players[0].name, "V3PostObjectAlignment");
    assert_eq!(
        restored
            .objects
            .get(&object_id)
            .and_then(|object| object.hacker_disable_channel),
        Some(HackerDisableChannelState::new(
            ObjectId(94),
            HackerDisableChannelPhase::Packing,
            777,
        ))
    );
    let object = restored
        .objects
        .get(&object_id)
        .expect("restored v3 object");
    assert!(object.weapons.iter().all(Option::is_none));
    assert_eq!(object.last_weapon_discharge_sequence, 0);
    assert_eq!(restored.next_weapon_discharge_sequence, 1);
    assert!(restored.client_drawables.drawables.is_empty());

}

#[test]
fn typed_world_round_trips_logical_and_client_drawable_tails() {
    use super::super::test_snapshot_defaults::{default_object_snapshot, default_player_snapshot};

    let object_id = ObjectId(95);
    let mut world = WorldSnapshot::default();
    world.version = WORLD_SNAPSHOT_BINCODE_VERSION;
    world.next_weapon_discharge_sequence = 43;
    let mut object = default_object_snapshot();
    object.id = object_id;
    object.template_name = "V4TailDirectXferObject".to_string();
    object.weapons = [
        WeaponBarrelStateSnapshot {
            current_barrel: 2,
            shots_left_on_barrel: 4,
        },
        WeaponBarrelStateSnapshot {
            current_barrel: 1,
            shots_left_on_barrel: 3,
        },
        WeaponBarrelStateSnapshot {
            current_barrel: 0,
            shots_left_on_barrel: 2,
        },
    ]
    .map(|barrel| Some(WeaponSlotSnapshot {
        weapon: Weapon::default(),
        barrel,
    }));
    object.last_weapon_discharge_sequence = 42;
    object.last_weapon_discharge_slot = 1;
    object.last_weapon_discharge_barrel = 2;
    object.last_weapon_discharge_frame = 7_654;
    world.lifecycle_records.object_order.push(object_id);
    world.objects.insert(object_id, object);
    let mut player = default_player_snapshot();
    player.id = 20;
    player.name = "V4PostTailAlignment".to_string();
    world.players.push(player);
    world
        .client_drawables
        .drawables
        .push(ClientDrawableStateSnapshot {
            object_id: object_id.0,
            draw_module_index: 2,
            source_template_name: "V4TailDirectXferObject".to_string(),
            model_key: "UVV4Tail".to_string(),
            selected_condition_state_index: 5,
            animation: Some(ClientDrawableAnimationSnapshot {
                hierarchy_animation: "UVV4Tail.UVV4Tail".to_string(),
                frame: 12.5,
                mode: ClientDrawableAnimationMode::Loop,
            }),
            last_seen_weapon_discharge_sequence: 42,
            recoil_slots: [
                vec![ClientDrawableRecoilSnapshot {
                    phase: ClientDrawableRecoilPhase::Recoil,
                    shift: 0.25,
                    recoil_rate: 1.5,
                }],
                Vec::new(),
                Vec::new(),
            ],
        });

    let bytes = world.to_bytes().unwrap();
    let restored = WorldSnapshot::from_bytes(&bytes).unwrap();

    let object = restored
        .objects
        .get(&object_id)
        .expect("restored v4 object");
    assert_eq!(
        object.weapons.each_ref().map(|slot| slot.as_ref().unwrap().barrel),
        [
            WeaponBarrelStateSnapshot {
                current_barrel: 2,
                shots_left_on_barrel: 4,
            },
            WeaponBarrelStateSnapshot {
                current_barrel: 1,
                shots_left_on_barrel: 3,
            },
            WeaponBarrelStateSnapshot {
                current_barrel: 0,
                shots_left_on_barrel: 2,
            },
        ]
    );
    assert_eq!(object.last_weapon_discharge_sequence, 42);
    assert_eq!(object.last_weapon_discharge_slot, 1);
    assert_eq!(object.last_weapon_discharge_barrel, 2);
    assert_eq!(object.last_weapon_discharge_frame, 7_654);
    assert_eq!(restored.next_weapon_discharge_sequence, 43);
    assert_eq!(restored.players[0].name, "V4PostTailAlignment");
    assert_eq!(restored.client_drawables.drawables.len(), 1);
    let drawable = &restored.client_drawables.drawables[0];
    assert_eq!(drawable.object_id, object_id.0);
    assert_eq!(drawable.last_seen_weapon_discharge_sequence, 42);
    assert_eq!(
        drawable.recoil_slots[0][0].phase,
        ClientDrawableRecoilPhase::Recoil
    );

}

#[test]
fn typed_world_round_trips_exact_player_template_binding_tail() {
    use super::super::test_snapshot_defaults::default_object_snapshot;
    use crate::game_logic::SupplyTruckState;

    let mut world = WorldSnapshot::default();
    world.version = WORLD_SNAPSHOT_BINCODE_VERSION;
    world
        .player_template_bindings
        .push(PlayerTemplateBindingSnapshot {
            player_id: 7,
            template_name: "FactionAmericaLaserGeneral".to_string(),
            template_index: 12,
        });
    let mut collector = default_object_snapshot();
    collector.id = ObjectId(81);
    collector.producer_id = Some(ObjectId(80));
    collector.owner_player_id = Some(7);
    collector.target = Some(ObjectId(79));
    collector.target_location = Some(glam::Vec3::new(12.5, 0.0, -2.0));
    collector.supply = SupplyRuntimeSnapshot {
        preferred_dock_id: Some(ObjectId(80)),
        supply_center_spawn_behavior_fired: true,
        supply_truck_state: SupplyTruckState::DockingCenter,
        supply_truck_force_pending: true,
        supply_truck_next_dock_action_frame: 1_234,
        warehouse_boxes: -2,
        stored_supply_boxes: 6,
        generic_stored_supplies: 37,
    };
    world.lifecycle_records.object_order.push(collector.id);
    world.objects.insert(collector.id, collector);

    let bytes = world.to_bytes().unwrap();
    let restored = WorldSnapshot::from_bytes(&bytes).unwrap();

    assert_eq!(
        restored.player_template_bindings,
        vec![PlayerTemplateBindingSnapshot {
            player_id: 7,
            template_name: "FactionAmericaLaserGeneral".to_string(),
            template_index: 12,
        }]
    );
    let collector = &restored.objects[&ObjectId(81)];
    assert_eq!(collector.producer_id, Some(ObjectId(80)));
    assert_eq!(collector.owner_player_id, Some(7));
    assert_eq!(collector.target, Some(ObjectId(79)));
    assert_eq!(collector.target_location, Some(glam::Vec3::new(12.5, 0.0, -2.0)));
    assert_eq!(
        collector.supply,
        SupplyRuntimeSnapshot {
            preferred_dock_id: Some(ObjectId(80)),
            supply_center_spawn_behavior_fired: true,
            supply_truck_state: SupplyTruckState::DockingCenter,
            supply_truck_force_pending: true,
            supply_truck_next_dock_action_frame: 1_234,
            warehouse_boxes: -2,
            stored_supply_boxes: 6,
            generic_stored_supplies: 37,
        }
    );

}

#[test]
fn typed_world_round_trips_exact_shroud_tail() {
    use gamelogic::system::shroud_manager::{
        ShroudCellSnapshot, ShroudGridSnapshot, ShroudPendingUndoRevealSnapshot, ShroudSnapshot,
    };

    let mut world = WorldSnapshot::default();
    world.version = WORLD_SNAPSHOT_BINCODE_VERSION;
    world.shroud = ShroudSnapshot {
        partition_grid_pending_undo_reveals: Vec::new(),
        grid: Some(ShroudGridSnapshot {
            width: 2,
            height: 1,
            cell_size: 50.0,
            cells: vec![
                ShroudCellSnapshot {
                    current_shroud: std::array::from_fn(|player| match player {
                        0 => -2,
                        1 => 0,
                        _ => 1,
                    }),
                    active_shroud_level: std::array::from_fn(
                        |player| {
                            if player == 1 {
                                3
                            } else {
                                0
                            }
                        },
                    ),
                },
                ShroudCellSnapshot::default(),
            ],
        }),
        pending_undo_shroud_reveals: vec![ShroudPendingUndoRevealSnapshot {
            where_pos: [12.0, 0.0, -8.0],
            how_far: 75.0,
            for_whom: 5,
            expiration_frame: 7_654,
        }],
        pending_full_reveal_players: vec![2],
        pending_permanent_reveal_players: vec![3],
    };

    let bytes = world.to_bytes().unwrap();
    let restored = WorldSnapshot::from_bytes(&bytes).unwrap();

    assert_eq!(restored.shroud, world.shroud);

}

#[test]
fn typed_world_round_trips_weapon_fx_deadlines_in_sparse_slots() {
    use super::super::test_snapshot_defaults::default_player_snapshot;

    let object_id = ObjectId(96);
    let mut world = WorldSnapshot::default();
    world.version = WORLD_SNAPSHOT_BINCODE_VERSION;
    let mut object = ObjectSnapshot {
        lifecycle: Box::default(),
        native_die: Default::default(),
        spawn_behavior: None,
        id: object_id,
        ..super::super::test_snapshot_defaults::default_object_snapshot()
    };
    object.template_name = "SuspendFxObject".to_string();
    object.weapons = [
        Some(WeaponSlotSnapshot {
            weapon: Weapon {
                last_fire_frame: 123,
                suspend_fx_frame: 1_234,
                ..Weapon::default()
            },
            barrel: WeaponBarrelStateSnapshot::default(),
        }),
        None,
        Some(WeaponSlotSnapshot {
            weapon: Weapon {
                last_fire_frame: 456,
                suspend_fx_frame: 5_678,
                ..Weapon::default()
            },
            barrel: WeaponBarrelStateSnapshot::default(),
        }),
    ];
    world.lifecycle_records.object_order.push(object_id);
    world.objects.insert(object_id, object);
    let mut player = default_player_snapshot();
    player.id = 21;
    player.name = "V7PostSuspendFxAlignment".to_string();
    world.players.push(player);

    let bytes = world.to_bytes().unwrap();
    let restored = WorldSnapshot::from_bytes(&bytes).unwrap();

    let restored_object = restored
        .objects
        .get(&object_id)
        .expect("restored v7 object");
    let [primary, secondary, tertiary] = &restored_object.weapons;
    assert!(secondary.is_none());
    let primary = &primary.as_ref().unwrap().weapon;
    let tertiary = &tertiary.as_ref().unwrap().weapon;
    assert_eq!((primary.last_fire_frame, primary.suspend_fx_frame), (123, 1_234));
    assert_eq!((tertiary.last_fire_frame, tertiary.suspend_fx_frame), (456, 5_678));
    assert_eq!(restored.players[0].name, "V7PostSuspendFxAlignment");

}

#[test]
fn typed_world_round_trips_temporary_weapon_tail() {
    use super::super::test_snapshot_defaults::{default_object_snapshot, default_player_snapshot};
    use crate::game_logic::host_temporary_weapon_behavior::{
        FireWeaponWhenDamagedRuntimeState, FireWeaponWhenDamagedWeaponRole,
        FireWeaponWhenDeadRuntimeState, TemporaryWeaponConstructionDefaults,
        TemporaryWeaponRuntimeBundle, TemporaryWeaponRuntimeKey, TemporaryWeaponRuntimeSpec,
        TemporaryWeaponRuntimeState, TemporaryWeaponSlot,
    };

    let object_id = ObjectId(99);
    let key = TemporaryWeaponRuntimeKey {
        module_source_index: 41,
        role: FireWeaponWhenDamagedWeaponRole::ReactionDamaged,
    };
    let spec = TemporaryWeaponRuntimeSpec {
        key,
        weapon_template_name: "V8TemporaryReactionWeapon".to_string(),
        weapon_slot: TemporaryWeaponSlot::Primary,
    };
    let mut weapon = TemporaryWeaponRuntimeState::from_cxx_constructor(
        &spec,
        TemporaryWeaponConstructionDefaults {
            clip_size: 6,
            clip_reload_frames: 17,
            scatter_target_count: 2,
            ..Default::default()
        },
        1234,
    );
    weapon.reload_ammo_from_cxx(
        TemporaryWeaponConstructionDefaults {
            clip_size: 6,
            clip_reload_frames: 17,
            scatter_target_count: 2,
            ..Default::default()
        },
        1234,
    );
    weapon.last_fire_frame = 1250;
    weapon.current_barrel = 2;
    weapon.suspend_fx_frame = 1300;

    let mut damaged = FireWeaponWhenDamagedRuntimeState {
        module_source_index: key.module_source_index,
        ..Default::default()
    };
    assert!(damaged.replace_weapon_state(weapon));
    let runtime = TemporaryWeaponRuntimeBundle {
        damaged: vec![damaged],
        dead: vec![FireWeaponWhenDeadRuntimeState {
            module_source_index: 42,
            upgrade_executed: true,
        }],
    };

    let mut world = WorldSnapshot::default();
    world.version = WORLD_SNAPSHOT_BINCODE_VERSION;
    let mut object = default_object_snapshot();
    object.id = object_id;
    object.temporary_weapon_runtime = Some(runtime.clone());
    world.lifecycle_records.object_order.push(object_id);
    world.objects.insert(object_id, object);
    let mut player = default_player_snapshot();
    player.id = 22;
    player.name = "V8PostTemporaryWeaponAlignment".to_string();
    world.players.push(player);

    let bytes = world.to_bytes().unwrap();
    let restored = WorldSnapshot::from_bytes(&bytes).unwrap();

    assert_eq!(
        restored
            .objects
            .get(&object_id)
            .expect("restored v8 object")
            .temporary_weapon_runtime,
        Some(runtime)
    );
    assert_eq!(restored.players[0].name, "V8PostTemporaryWeaponAlignment");

}

#[test]
fn old_world_weapon_layout_is_rejected_before_decoding() {
    use crate::save_load::{SaveLoadError};

    let old_version = 181_u32;
    let bytes = old_version.to_le_bytes();
    assert!(matches!(
        crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes),
        Err(SaveLoadError::VersionMismatch { actual, .. }) if actual == old_version
    ));

}

#[test]
fn typed_world_appends_weapon_clip_residual() {
    use super::super::test_snapshot_defaults::{default_object_snapshot, default_player_snapshot};
    use crate::game_logic::object::WeaponFireStatus;
    use crate::game_logic::Weapon;

    let clip_residual = |clip_size: u32,
                         clip_reload_time: f32,
                         splash_radius: f32,
                         reloading_clip: bool,
                         last_bonus_rof: f32| Weapon {
        clip_size,
        clip_reload_time,
        splash_radius,
        reloading_clip,
        last_bonus_rof,
        ..Weapon::default()
    };

    let build_world = |version: u32| {
        let mut world = WorldSnapshot::default();
        world.version = version;
        world.frame_number = 77;
        let object_id = ObjectId(404);
        let mut object = default_object_snapshot();
        object.id = object_id;
        object.template_name = "ClipResidualObject".to_string();
        object.weapons = [
            Some(WeaponSlotSnapshot {
                weapon: Weapon {
                    next_fire_frame: 123,
                    frame_clock_active: true,
                    reload_started_frame: 100,
                    frame_clock_status: WeaponFireStatus::ReloadingClip,
                    ..clip_residual(5, 3.0, 12.5, true, 1.5)
                },
                barrel: WeaponBarrelStateSnapshot::default(),
            }),
            None,
            Some(WeaponSlotSnapshot {
                weapon: Weapon {
                    next_fire_frame: u32::MAX,
                    frame_clock_active: true,
                    reload_started_frame: 456,
                    frame_clock_status: WeaponFireStatus::OutOfAmmo,
                    ..Weapon::default()
                },
                barrel: WeaponBarrelStateSnapshot::default(),
            }),
        ];
        object.weapon_bonus_target_faerie_fire = true;
        object.weapon_bonus_garrisoned = true;
        world.lifecycle_records.object_order.push(object_id);
        world.objects.insert(object_id, object);

        let mut player = default_player_snapshot();
        player.id = 3;
        player.name = "PostWeaponAlignment".to_string();
        world.players.push(player);
        world
    };

    let bytes = build_world(WORLD_SNAPSHOT_BINCODE_VERSION).to_bytes().unwrap();
    let restored = WorldSnapshot::from_bytes(&bytes).unwrap();
    assert_eq!(restored.players[0].name, "PostWeaponAlignment");

    let object = &restored.objects[&ObjectId(404)];
    let [primary, secondary, tertiary] = &object.weapons;
    assert!(secondary.is_none());
    let weapon = &primary.as_ref().unwrap().weapon;
    let tertiary = &tertiary.as_ref().unwrap().weapon;
    assert_eq!(weapon.clip_size, 5);
    assert!((weapon.clip_reload_time - 3.0).abs() < 1e-4);
    assert!((weapon.splash_radius - 12.5).abs() < 1e-4);
    assert!(weapon.reloading_clip);
    assert!((weapon.last_bonus_rof - 1.5).abs() < 1e-4);
    assert_eq!(weapon.next_fire_frame, 123);
    assert_eq!(weapon.reload_started_frame, 100);
    assert!(weapon.frame_clock_active);
    assert_eq!(weapon.frame_clock_status, WeaponFireStatus::ReloadingClip);
    assert_eq!(tertiary.next_fire_frame, u32::MAX);
    assert_eq!(tertiary.reload_started_frame, 456);
    assert!(tertiary.frame_clock_active);
    assert_eq!(tertiary.frame_clock_status, WeaponFireStatus::OutOfAmmo);
    assert!(object.weapon_bonus_target_faerie_fire);
    assert!(object.weapon_bonus_garrisoned);
}
