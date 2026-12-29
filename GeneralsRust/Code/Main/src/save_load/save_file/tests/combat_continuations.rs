use super::*;

#[test]
fn carpet_bomb_archive_round_trip_uses_typed_cbpd_without_legacy_frame() {
    let mut source = GameLogic::new();
    source.special_ops.deliveries.carpet_bomb.deliveries.push(
        crate::game_logic::host_carpet_bomb_flight::CarpetBombTransportDelivery::new(
            11,
            7,
            Team::USA,
            Vec3::new(120.0, 0.0, 40.0),
            crate::game_logic::special_power_strikes::CarpetBombFactionTier::America,
            vec![101],
        ),
    );
    source.special_ops.deliveries.carpet_bomb.transports_spawned = 1;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.carpet_bomb.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.carpet_bomb,
        snapshot.lifecycle_records.carpet_bomb
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let drops = &receiving.special_ops.deliveries.carpet_bomb.deliveries;
    assert_eq!(drops.len(), 1);
    assert_eq!(drops[0].transport_id, 11);
    assert_eq!(drops[0].target, Vec3::new(120.0, 0.0, 40.0));
}

#[test]
fn neutron_slow_death_archive_round_trip_uses_typed_nmsd_without_legacy_frame() {
    let mut source = GameLogic::new();
    source
        .special_power_strikes_mut()
        .spawn_neutron_slow_death_field(
            crate::game_logic::ObjectId(4),
            Team::USA,
            Vec3::new(10.0, 0.0, 8.0),
            20,
            1,
        );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.neutron_slow_death.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.neutron_slow_death,
        snapshot.lifecycle_records.neutron_slow_death
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let fields = receiving
        .special_power_strikes()
        .neutron_slow_death_fields();
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].activation_frame, 20);
    assert!(fields[0].activated);
}

#[test]
fn subdual_archive_round_trip_uses_typed_subd_without_legacy_frame() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "SubdualOwner".into(),
        crate::game_logic::ThingTemplate::new("SubdualOwner"),
    );
    source.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object("SubdualOwner", Team::USA, Vec3::ZERO)
        .unwrap();
    source.host_object_mut(id).unwrap().active_body_ledger.subdual_damage = 20.0;
    source.host_object_mut(id).unwrap().active_body_ledger.subdual_heal_countdown = 8;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.objects[&id].subdual.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.objects[&id].subdual,
        snapshot.objects[&id].subdual
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    receiving.definitions.templates = source.definitions.templates.clone();
    receiving.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let object = receiving.host_object(id).unwrap();
    assert_eq!(object.active_body_ledger.subdual_damage, 20.0);
    assert_eq!(object.active_body_ledger.subdual_heal_countdown, 8);
}

#[test]
fn supply_drop_archive_round_trip_uses_typed_oclt_without_legacy_frame() {
    let mut source = GameLogic::new();
    source.economy.income.supply_drop_zones.set_next_drop(ObjectId(7), 3630);
    source.economy.income.supply_drop_zones.flights_started = 2;
    source.economy.income.supply_drop_zones.cash_total = 1500;
    source.economy.income.supply_drop_zones.supply_lines_boost_cash_total = 150;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.supply_drops.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.supply_drops,
        snapshot.lifecycle_records.supply_drops
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(
        receiving.economy.income.supply_drop_zones.peek_next_drop(ObjectId(7)),
        Some(3630)
    );
    assert_eq!(receiving.economy.income.supply_drop_zones.flights_started(), 2);
    assert_eq!(receiving.economy.income.supply_drop_zones.cash_total(), 1500);
    assert_eq!(
        receiving.economy.income.supply_drop_zones.supply_lines_boost_cash_total(),
        150
    );
}

#[test]
fn archive_restores_ordered_player_supply_registrations() {
    let mut source = GameLogic::new();
    source.add_player(Player::new(0, Team::USA, "Supply owner", true));
    let player = source.get_player_mut(0).unwrap();
    let centers = [ObjectId(202), ObjectId(84)];
    let warehouses = [ObjectId(301), ObjectId(101)];
    for id in centers {
        player.add_supply_center(id);
    }
    for id in warehouses {
        player.add_supply_warehouse(id);
    }
    // Native construction callbacks can report a registration twice.
    player.add_supply_center(centers[0]);
    player.add_supply_warehouse(warehouses[0]);
    // The saved ordered list can already contain repeated registrations.
    player.resource_gathering.add_supply_warehouse(warehouses[0]);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let archive = encode_snapshot_archive(&saved, &fixture_save_info());
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &fixture_save_info()),
        archive
    );

    let mut peer = GameLogic::new();
    peer.add_player(Player::new(0, Team::USA, "Peer supply owner", true));
    let peer_player = peer.get_player_mut(0).unwrap();
    peer_player.add_supply_center(centers[1]);
    peer_player.add_supply_warehouse(ObjectId(404));

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "Supply owner", true));
    let player = receiving.get_player_mut(0).unwrap();
    player.add_supply_center(ObjectId(901));
    player.add_supply_warehouse(ObjectId(802));
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();

    // C++ ResourceGatheringManager::xfer transfers ordered ObjectIDs. Missing
    // Objects are culled during dock lookup, so loading alone keeps the IDs.
    let restored = &receiving.get_player(0).unwrap().resource_gathering;
    assert_eq!(restored.get_supply_centers(), centers);
    assert_eq!(
        restored.get_supply_warehouses(),
        &[warehouses[0], warehouses[1], warehouses[0]]
    );
    let peer = &peer.get_player(0).unwrap().resource_gathering;
    assert_eq!(peer.get_supply_centers(), &[centers[1]]);
    assert_eq!(peer.get_supply_warehouses(), &[ObjectId(404)]);
}

#[test]
fn archive_restores_player_radar_defeat_state_and_cost_modifiers() {
    let mut source = GameLogic::new();
    source.add_player(Player::new(0, Team::USA, "Radar owner", true));
    let player = source.get_player_mut(0).unwrap();
    player.radar_count = 1;
    player.disable_proof_radar_count = -1;
    player.radar_disabled = true;
    player.is_alive = false;
    assert!(player.has_radar());
    let mask = game_engine::common::system::kind_of::KindOfMask::STRUCTURE.bits();
    player.add_authored_kind_of_production_cost_change(mask, -0.25);
    player.add_authored_kind_of_production_cost_change(mask, -0.25);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let archive = encode_snapshot_archive(&saved, &fixture_save_info());
    let decoded = decode_versioned_archive(&archive);
    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "Radar owner", true));
    let old = receiving.get_player_mut(0).unwrap();
    old.radar_count = 7;
    old.disable_proof_radar_count = 5;
    old.add_authored_kind_of_production_cost_change(mask, -0.50);
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();

    let restored = receiving.get_player(0).unwrap();
    assert_eq!(restored.radar_count, 1);
    assert_eq!(restored.disable_proof_radar_count, -1);
    assert!(restored.radar_disabled);
    assert!(!restored.is_alive);
    assert!(restored.has_radar());
    assert_eq!(restored.kind_of_production_cost_changes.len(), 1);
    let change = &restored.kind_of_production_cost_changes[0];
    assert_eq!(change.kind_of_bits, mask);
    assert_eq!(change.ref_count, 2);
    assert_eq!(restored.production_cost_factor_for_kindof_mask(mask), 0.75);
}

#[test]
fn player_general_name_archive_round_trip_preserves_player_owner() {
    let mut source = GameLogic::new();
    source.add_player(crate::game_logic::Player::new(
        0,
        crate::game_logic::Team::USA,
        "USA",
        true,
    ));
    source.get_player_mut(0).unwrap().general_name = "将軍".into();
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert_eq!(snapshot.players[0].general_name, "将軍");

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.players[0].general_name,
        snapshot.players[0].general_name
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(receiving.get_player(0).unwrap().general_name, "将軍");
}

#[test]
fn point_defense_archive_restores_exact_slots_on_its_object() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "PointDefenseOwner".into(),
        crate::game_logic::ThingTemplate::new("PointDefenseOwner"),
    );
    source.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let id = source
        .create_object("PointDefenseOwner", Team::USA, Vec3::ZERO)
        .unwrap();
    use generals_sim::combat::point_defense::PointDefenseState;
    let modules = vec![
        PointDefenseState {
            target: Some(ObjectId(99)),
            in_range: true,
            next_scan: 4,
            next_shot: 17,
        },
        PointDefenseState {
            next_shot: 31,
            ..Default::default()
        },
    ];
    source.objects.replace_point_defense_states(id, modules.clone());
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert_eq!(snapshot.objects[&id].point_defense, modules);

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.objects[&id].point_defense,
        modules
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    let mut receiving = GameLogic::new();
    receiving.definitions.templates = source.definitions.templates.clone();
    receiving.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(receiving.objects.point_defense_states(id), modules);

    let mut modified = decoded.snapshot;
    modified.objects.get_mut(&id).unwrap().point_defense[0].target = Some(ObjectId(0));
    assert!(crate::save_load::snapshot::validate_decoded_world_snapshot(&modified).is_err());
    assert!(builder.restore_from_snapshot(&modified, &mut receiving).is_err());
    assert_eq!(receiving.objects.point_defense_states(id), modules);

    modified.objects.get_mut(&id).unwrap().point_defense.clear();
    builder.restore_from_snapshot(&modified, &mut receiving).unwrap();
    assert!(receiving.objects.point_defense_states(id).is_empty());
    assert_eq!(source.objects.point_defense_states(id), modules);
}

#[test]
fn money_crate_archive_round_trips_object_components_and_pickup_history() {
    let mut source = GameLogic::new();
    use crate::game_logic::{KindOf, Player, ThingTemplate};
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let mut picker = ThingTemplate::new("ArchiveCratePicker");
    picker.add_kind_of(KindOf::Infantry);
    source.definitions.templates.insert(picker.name.clone(), picker);
    source
        .create_object_for_player("ArchiveCratePicker", 0, Vec3::ZERO)
        .unwrap();
    let money = spawn_saved_crate(&mut source, "ArchiveMoneyCrate");
    let salvage = spawn_saved_crate(&mut source, "ArchiveSalvageCrate");
    source.economy.income.host_money_crates.register_supply_drop_crate(money);
    source.economy.income.host_money_crates.register_salvage_crate(salvage, 50);
    source.economy.income.host_money_crates.pickups = 2;
    source.economy.income.host_money_crates.cash_total = 300;
    source.economy.income.host_money_crates.unit_pickups = 1;
    source.economy.income.host_money_crates.building_pickups = 1;
    source.economy.income.host_money_crates.supply_lines_boost_cash_total = 25;
    source.economy.income.host_money_crates.record_money_pickup_anim(
        crate::game_logic::host_money_crate::HostMoneyPickUpAnim {
            template: "MoneyPickUp".into(),
            position: Vec3::new(1.0, 2.0, 3.0),
            display_time_seconds: 4.0,
            z_rise_per_second: 15.0,
            fades: true,
            spawn_frame: 9,
            crate_id: money,
            picker_id: ObjectId(7),
        },
    );
    source.economy.income.host_money_crates.record_money_floating_text(
        crate::game_logic::host_money_crate::HostMoneyFloatingText {
            text: "+$250".into(),
            text_key: "GUI:AddCash".into(),
            position: Vec3::new(4.0, 5.0, 6.0),
            color_rgba: (0, 255, 0, 255),
            amount: 250,
            spawn_frame: 9,
            crate_id: money,
            picker_id: ObjectId(7),
        },
    );
    source.economy.income.host_money_crates.record_above_terrain_unit_reject();
    source.economy.income.host_money_crates.record_forbidden_kindof_reject();
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert!(snapshot.lifecycle_records.money_crate_pickup_history.is_some());

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.money_crate_pickup_history,
        snapshot.lifecycle_records.money_crate_pickup_history
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive
    );

    for id in [money, salvage] {
        assert_eq!(
            decoded.snapshot.objects[&id].money_crate.as_ref(),
            source.economy.income.host_money_crates.get(id)
        );
    }

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    receiving.definitions.templates = source.definitions.templates.clone();
    receiving
        .create_object_for_player("ArchiveCratePicker", 0, Vec3::ZERO)
        .unwrap();
    let replaced = spawn_saved_crate(&mut receiving, "ArchiveMoneyCrate");
    assert_eq!(replaced, money);
    receiving.economy.income.host_money_crates.register_salvage_crate(replaced, 999);
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    assert_eq!(receiving.economy.income.host_money_crates.crate_count(), 2);
    assert_eq!(receiving.economy.income.host_money_crates.pickups, 2);
    assert_eq!(
        receiving.economy.income.host_money_crates.get(money),
        source.economy.income.host_money_crates.get(money)
    );
    assert_eq!(receiving.economy.income.host_money_crates.cash_total, 300);
    assert_eq!(
        receiving
            .economy.income.host_money_crates
            .get(salvage)
            .unwrap()
            .money_provided,
        50
    );
    assert_eq!(receiving.economy.income.host_money_crates.unit_pickups, 1);
    assert_eq!(receiving.economy.income.host_money_crates.building_pickups, 1);
    assert_eq!(
        receiving.economy.income.host_money_crates.supply_lines_boost_cash_total,
        25
    );
    assert_eq!(
        receiving
            .economy.income.host_money_crates
            .money_pickup_animation_history
            .len(),
        1
    );
    assert_eq!(
        receiving.economy.income.host_money_crates.money_pickup_animation_history[0]
            .position
            .z
            .to_bits(),
        3.0f32.to_bits()
    );
    assert_eq!(receiving.economy.income.host_money_crates.money_floating_texts.len(), 1);
    assert_eq!(
        receiving.economy.income.host_money_crates.money_floating_texts[0].color_rgba,
        (0, 255, 0, 255)
    );
    assert_eq!(receiving.economy.income.host_money_crates.above_terrain_unit_rejects, 1);
    assert_eq!(receiving.economy.income.host_money_crates.forbidden_kindof_rejects, 1);

    let payout = receiving.economy.income.host_money_crates.get(money).unwrap().money_provided;
    let starting_funds = receiving.get_player(0).unwrap().resources.supplies;
    receiving.update_money_crate_collides();
    assert_eq!(receiving.economy.income.host_money_crates.pickups, 3);
    assert_eq!(receiving.economy.income.host_money_crates.cash_total, 300 + payout);
    assert!(!receiving.economy.income.host_money_crates.contains(money));
    assert!(receiving.economy.income.host_money_crates.contains(salvage));
    receiving.update_money_crate_collides();
    assert_eq!(receiving.economy.income.host_money_crates.cash_total, 300 + payout);
    assert_eq!(
        receiving.get_player(0).unwrap().resources.supplies,
        starting_funds + payout
    );
    assert!(source.economy.income.host_money_crates.contains(money));
    assert_eq!(source.get_player(0).unwrap().resources.supplies, starting_funds);
    assert_eq!(source.economy.income.host_money_crates.cash_total, 300);
}

#[test]
fn money_crate_archive_rejects_invalid_component_before_restore() {
    let mut source = GameLogic::new();
    let id = spawn_saved_crate(&mut source, "ArchiveVeterancyCrate");
    source.economy.income.host_money_crates.register_level_up_crate(id, 12.5, 1);
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    let state = snapshot.objects.get_mut(&id).unwrap().money_crate.as_mut().unwrap();
    state.veterancy_effect_range = f32::NAN;
    assert!(crate::save_load::snapshot::validate_decoded_world_snapshot(&snapshot).is_err());

    let mut receiving = GameLogic::new();
    let same_id = spawn_saved_crate(&mut receiving, "ArchiveVeterancyCrate");
    assert_eq!(same_id, id);
    receiving.economy.income.host_money_crates.register_level_up_crate(same_id, 5.0, 2);
    assert!(builder.restore_from_snapshot(&snapshot, &mut receiving).is_err());
    let state = receiving.economy.income.host_money_crates.get(same_id).unwrap();
    assert_eq!(state.veterancy_effect_range, 5.0);
    assert_eq!(state.veterancy_levels, 2);
}
