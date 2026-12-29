use super::super::*;
use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;
use crate::game_logic::presentation_definitions::PresentationDefinitions;
use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};

const ALTERNATE: &str = "Upgrade_MoneyAlternate";
const CRATE_POINT: Vec3 = Vec3::new(200.0, 0.0, 200.0);
const AWAY: Vec3 = Vec3::new(155.0, 0.0, 200.0);

fn admit_presentation(world: &mut GameLogic) {
    let definitions = PresentationDefinitions::from_ordered_sources(
        &[],
        &[(
            "money-crate-misc.ini",
            "MiscAudio\nCrateMoney = ReceivingCrateDing\nEnd\n".into(),
        )],
        &[(
            "money-crate-animations.ini",
            "Animation MoneyPickUp\nNumberImages = 1\nImage = CashImage\nAnimationMode = LOOP\nEnd\n"
                .into(),
        )],
        &|name| name == "CashImage",
    )
    .unwrap();
    world.admit_presentation_definitions(definitions).unwrap();
    world.set_draw_icon_ui(true);
}

fn fixture() -> GameLogic {
    const PICKER: &str = r#"
Object MoneyPicker
  KindOf = VEHICLE SELECTABLE
  Body = ActiveBody MoneyPickerBody
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface MoneyPickerAI
  End
  Geometry = CYLINDER
  GeometryMajorRadius = 4
  GeometryMinorRadius = 4
  GeometryHeight = 4
  GeometryIsSmall = Yes
End
"#;
    let mut source = PICKER.to_owned();
    for (object, base, boosts) in [
        ("NoBoostCrate", 5, vec![]),
        ("PenaltyCrate", 10, vec![(ALTERNATE, -11)]),
        (
            "MissingBoostCrate",
            10,
            vec![("Upgrade_MissingCrate", 17), (ALTERNATE, 3)],
        ),
        (
            "AlternateBoostCrate",
            60,
            vec![(ALTERNATE, 42), (UPGRADE_AMERICA_SUPPLY_LINES, 99)],
        ),
        (
            "StockRowsCrate",
            100,
            vec![(UPGRADE_AMERICA_SUPPLY_LINES, 25)],
        ),
    ] {
        source.push_str(&format!(
            "Object {object}\nKindOf = CRATE\n             Body = ActiveBody MoneyCrateBody\nMaxHealth = 100\nInitialHealth = 100\nEnd\n             Behavior = MoneyCrateCollide MoneyData\nMoneyProvided = {base}\n             ExecuteAnimation = MoneyPickUp\nExecuteAnimationTime = 4.0\nExecuteAnimationZRise = 15.0\n"
        ));
        for (upgrade, amount) in boosts {
            source.push_str(&format!(
                "UpgradedBoost = UpgradeType:{upgrade} Boost:{amount}\n"
            ));
        }
        source.push_str(
            "End\nGeometry = BOX\nGeometryMajorRadius = 4\nGeometryMinorRadius = 4\nGeometryHeight = 4\nGeometryIsSmall = Yes\nEnd\n",
        );
    }
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([("native-money-crates.ini".into(), source)])
        .unwrap();
    world.with_own_services_mut(|world| {
        for name in [ALTERNATE, UPGRADE_AMERICA_SUPPLY_LINES] {
            let mut ini = game_engine::common::ini::INI::new();
            ini.with_inline_source(&format!("Upgrade {name}\nType = PLAYER\nEnd\n"), |ini| {
                ini.read_line()?;
                world.definitions.map_definitions.upgrade_definitions.parse_upgrade_definition(ini)
            })
            .unwrap();
        }
    });
    world.add_player(Player::new(1, Team::USA, "MoneyReceiver", true));
    admit_presentation(&mut world);
    world.timing.frame = 40;
    world
}

fn move_picker(
    world: &mut GameLogic,
    picker: ObjectId,
    point: Vec3,
    effects: &mut ScriptPresentationEffects<'_>,
) {
    assert!(world.set_owned_object_position_with_effects(picker, point, world.timing.frame, effects));
    world.update_owned_partition_with_effects(effects).unwrap();
}

fn pickup(world: &mut GameLogic, picker: ObjectId, name: &str, amount: u32) {
    let mut effects = ScriptPresentationEffects::default();
    move_picker(world, picker, AWAY, &mut effects);
    let crate_id = world
        .create_object_with_script_effects_checked(
            name,
            Team::Neutral,
            CRATE_POINT,
            None,
            &mut effects,
        )
        .unwrap()
        .expect("admitted authored money crate");
    let funds = world.get_player(1).unwrap().resources.supplies;
    // ScoreKeeper stores signed totals. The HUD accessor clamps negatives.
    let earned = world
        .get_player(1)
        .unwrap()
        .statistics
        .score_keeper()
        .get_total_money_earned();
    let random = world.timing.logic_random.seed_words();
    world
        .update_owned_partition_with_effects(&mut effects)
        .unwrap();
    assert!(!world.host_object(crate_id).unwrap().status.destroyed);
    assert_eq!(world.get_player(1).unwrap().resources.supplies, funds);
    world.queued_audio_events.clear();

    assert!(world.set_owned_object_position_with_effects(
        picker,
        CRATE_POINT,
        world.timing.frame,
        &mut effects,
    ));
    let picker_object = world.host_object(picker).unwrap();
    let crate_object = world.host_object(crate_id).unwrap();
    assert!(picker_object.has_ai_update_interface());
    assert!(
        host_geom_collides(picker_object, crate_object).is_some(),
        "{name}: the shaped actors must overlap at contact",
    );
    world
        .update_owned_partition_with_effects(&mut effects)
        .unwrap();
    assert!(
        world
            .partition_manager
            .neighbor_object_ids_of(picker.0)
            .contains(&crate_id.0),
        "{name}: both actors must share a partition cell until physical retirement",
    );
    assert_eq!(
        world.get_player(1).unwrap().resources.supplies,
        funds.wrapping_add(amount),
        "{name}: MoneyCrateCollide deposits on real contact",
    );
    assert_eq!(
        world
            .get_player(1)
            .unwrap()
            .statistics
            .score_keeper()
            .get_total_money_earned(),
        earned.wrapping_add(amount as i32)
    );
    assert_eq!(world.timing.logic_random.seed_words(), random);
    assert!(world.queued_audio_events.iter().any(|event| {
        event.event_type == "ReceivingCrateDing" && event.object_id == Some(picker)
    }));
    // InGameUI inserts new world animations at the front.
    let animation = world.view.session_view.world_animations.births().next().unwrap();
    assert_eq!(animation.template, "MoneyPickUp");
    assert_eq!(animation.display_time_seconds, 4.);
    assert_eq!(animation.z_rise_per_second, 15.);
    assert!(animation.fades);
    assert_eq!(animation.position, CRATE_POINT);
    assert_eq!(animation.crate_id, crate_id);
    assert!(world.economy.income.host_money_crates.money_floating_texts.is_empty());

    assert!(world.host_object(crate_id).unwrap().status.destroyed);
    world.process_destroy_list();
    assert!(world.host_object(crate_id).is_none());
    world
        .update_owned_partition_with_effects(&mut effects)
        .unwrap();
    assert_eq!(
        world.get_player(1).unwrap().resources.supplies,
        funds.wrapping_add(amount)
    );
}

fn restore(source: &GameLogic, target: &mut GameLogic) {
    let builder = SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(source).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
    builder.restore_from_snapshot(&decoded, target).unwrap();
}

fn classic_fixture() -> (GameLogic, ObjectId) {
    let mut world = fixture();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    let picker = world
        .create_object_for_player("MoneyPicker", 1, AWAY)
        .unwrap();
    (world, picker)
}

#[test]
fn classic_crates_cache_the_first_lookup_per_world_and_recheck_ownership() {
    let (mut a, picker) = classic_fixture();
    let (mut b, peer) = classic_fixture();
    assert_eq!(picker, peer);
    for world in [&mut a, &mut b] {
        world.restore_completed_player_upgrade(1, UPGRADE_AMERICA_SUPPLY_LINES);
    }
    pickup(&mut a, picker, "NoBoostCrate", 5);
    // A's first nonempty list binds Alternate, B's binds SupplyLines.
    pickup(&mut a, picker, "AlternateBoostCrate", 60);
    pickup(&mut b, peer, "StockRowsCrate", 125);
    pickup(&mut a, picker, "StockRowsCrate", 100);
    pickup(&mut b, peer, "AlternateBoostCrate", 102);
    a.restore_completed_player_upgrade(1, ALTERNATE);
    pickup(&mut a, picker, "StockRowsCrate", 125);

    let (mut missing, other) = classic_fixture();
    missing.restore_completed_player_upgrade(1, ALTERNATE);
    pickup(&mut missing, other, "MissingBoostCrate", 10);
    pickup(&mut missing, other, "AlternateBoostCrate", 60);
}

#[test]
fn classic_crate_unsigned_reward_wraps_and_requires_ground_contact() {
    let (mut world, picker) = classic_fixture();
    world.restore_completed_player_upgrade(1, ALTERNATE);
    pickup(&mut world, picker, "PenaltyCrate", u32::MAX);
    let above = CRATE_POINT + Vec3::Y * 0.25;
    let id = world
        .create_object("NoBoostCrate", Team::Neutral, above)
        .unwrap();
    world.dispatch_host_collide_modules(id, picker).unwrap();
    assert!(!world.host_object(id).unwrap().status.destroyed);
}

#[test]
fn authored_money_crate_uses_first_completed_row_from_the_receiving_world() {
    let mut world = fixture();
    let mut peer = fixture();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    peer.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let picker = world
        .create_object_for_player("MoneyPicker", 1, AWAY)
        .unwrap();
    let peer_picker = peer
        .create_object_for_player("MoneyPicker", 1, AWAY)
        .unwrap();
    assert_eq!(picker, peer_picker);

    pickup(&mut world, picker, "NoBoostCrate", 5);
    world.restore_completed_player_upgrade(1, UPGRADE_AMERICA_SUPPLY_LINES);
    // An unfinished first upgrade cannot suppress the completed second row.
    pickup(&mut world, picker, "AlternateBoostCrate", 159);
    peer.restore_completed_player_upgrade(1, ALTERNATE);
    pickup(&mut peer, peer_picker, "StockRowsCrate", 100);
    pickup(&mut peer, peer_picker, "AlternateBoostCrate", 102);

    world.restore_completed_player_upgrade(1, ALTERNATE);
    let mut receiving = fixture();
    restore(&world, &mut receiving);
    // The first completed row wins. An unknown upgrade is skipped even
    // when a save lists it as completed.
    pickup(&mut receiving, picker, "AlternateBoostCrate", 102);
    receiving.restore_completed_player_upgrade(1, "Upgrade_MissingCrate");
    pickup(&mut receiving, picker, "MissingBoostCrate", 13);
    pickup(&mut receiving, picker, "StockRowsCrate", 125);
    pickup(&mut peer, peer_picker, "StockRowsCrate", 100);
}

#[test]
fn authored_money_cargo_does_not_pay_before_partition_contact() {
    use crate::game_logic::host_deliver_payload::HostDeliverPayloadKind;

    let mut world = fixture();
    world.restore_completed_player_upgrade(1, UPGRADE_AMERICA_SUPPLY_LINES);
    let funds = world.get_player(1).unwrap().resources.supplies;
    let kind = HostDeliverPayloadKind::SupplyDropZoneCrate;
    let mission = world.economy.income.host_deliver_payloads.queue_for_owner(
        kind,
        ObjectId(1234),
        Team::USA,
        Some(1),
        CRATE_POINT,
        world.timing.frame,
        "StockRowsCrate",
    );
    for _ in 0..300 {
        world.update_deliver_payloads();
        if !world
            .economy.income.host_deliver_payloads
            .completed_of_kind(kind)
            .is_empty()
        {
            break;
        }
        world.timing.frame += 1;
    }
    let completed = world.economy.income.host_deliver_payloads.completed_of_kind(kind);
    assert_eq!(completed.len(), 1);
    assert_eq!(
        world
            .economy.income.host_deliver_payloads
            .get(mission)
            .unwrap()
            .cash_credited,
        0
    );
    assert!(!completed[0].spawned_payload_ids.is_empty());
    assert_eq!(world.get_player(1).unwrap().resources.supplies, funds);
}

#[test]
fn mounted_stock_money_crate_deposits_authored_supply_lines_at_partition_contact() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "mounted_stock_money_crate_deposits_authored_supply_lines_at_partition_contact",
        || {
            let install = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT")
                .map(std::path::PathBuf::from)
                .or_else(crate::map_frame_scenario::find_lone_eagle_retail_install)
                .expect("a real mounted retail install is required");
            let startup =
                crate::parallel_harness::RetailWorldDefinitions::load_from_install(Some(&install))
                    .unwrap_or_else(|error| panic!("{}: {error}", install.display()));
            let mut world = GameLogic::new();
            startup.admit(&mut world).unwrap();
            admit_presentation(&mut world);
            world.add_player(Player::new(1, Team::USA, "RetailMoneyReceiver", true));
            world.timing.frame = 40;

            let picker = world
                .create_object_for_player("AmericaTankCrusader", 1, AWAY)
                .unwrap();
            pickup(&mut world, picker, "100DollarCrate", 100);
            world.restore_completed_player_upgrade(1, UPGRADE_AMERICA_SUPPLY_LINES);
            pickup(&mut world, picker, "SupplyDropZoneCrate", 275);
        },
    );
}

#[test]
fn mounted_salvage_crate_checks_science_then_applies_authored_weapon_upgrade() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "mounted_salvage_crate_checks_science_then_applies_authored_weapon_upgrade",
        || {
            let install = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT")
                .map(std::path::PathBuf::from)
                .or_else(crate::map_frame_scenario::find_lone_eagle_retail_install)
                .expect("a real mounted retail install is required");
            let startup =
                crate::parallel_harness::RetailWorldDefinitions::load_from_install(Some(&install))
                    .unwrap_or_else(|error| panic!("{}: {error}", install.display()));
            let mut world = GameLogic::new();
            startup.admit(&mut world).unwrap();
            world.add_player(Player::new(1, Team::USA, "RetailSalvageReceiver", true));
            world.timing.frame = 40;

            let picker = world
                .create_object_for_player("GLATankScorpion", 1, AWAY)
                .unwrap();
            let mut effects = ScriptPresentationEffects::default();
            let crate_id = world
                .create_object_with_script_effects_checked(
                    "SalvageCrate",
                    Team::Neutral,
                    CRATE_POINT,
                    None,
                    &mut effects,
                )
                .unwrap()
                .unwrap();
            world
                .update_owned_partition_with_effects(&mut effects)
                .unwrap();
            assert_eq!(world.host_object(picker).unwrap().weapon_crate_upgrade(), 0);

            move_picker(&mut world, picker, CRATE_POINT, &mut effects);
            assert!(!world.host_object(crate_id).unwrap().status.destroyed);
            assert_eq!(world.host_object(picker).unwrap().weapon_crate_upgrade(), 0);
            move_picker(&mut world, picker, AWAY, &mut effects);

            assert!(
                world
                    .get_player_mut(1)
                    .unwrap()
                    .unlock_science("SCIENCE_GLA")
            );
            let random = world.timing.logic_random.seed_words();
            move_picker(&mut world, picker, CRATE_POINT, &mut effects);
            assert!(world.host_object(crate_id).unwrap().status.destroyed);
            assert_eq!(world.host_object(picker).unwrap().weapon_crate_upgrade(), 1);
            assert_eq!(
                world.timing.logic_random.seed_words(),
                random,
                "100% weapon chance consumes no draw"
            );
        },
    );
}

#[test]
fn deliver_payload_transport_death_preserves_exited_items_but_stops_remainder() {
    use crate::game_logic::host_deliver_payload::{
        HostDeliverPayloadKind, HostDeliverPayloadPhase, SUPPLY_DROP_PAYLOAD_TEMPLATE,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    for (name, health) in [
        ("AmericaJetCargoPlane", 1000.0),
        (SUPPLY_DROP_PAYLOAD_TEMPLATE, 100.0),
        ("TestSupplyDropZone", 1000.0),
    ] {
        if !logic.definitions.templates.contains_key(name) {
            let mut template = ThingTemplate::new(name);
            template
                .add_kind_of(KindOf::Vehicle)
                .add_kind_of(KindOf::Selectable)
                .set_health(health);
            logic.definitions.templates.insert(name.to_string(), template);
        }
    }

    let target = Vec3::new(250.0, 0.0, 250.0);
    let source = logic
        .create_object("TestSupplyDropZone", Team::USA, Vec3::new(20.0, 0.0, 20.0))
        .expect("source");
    let transport = logic
        .create_object("AmericaJetCargoPlane", Team::USA, Vec3::new(0.0, 100.0, 250.0))
        .expect("transport");
    let kind = HostDeliverPayloadKind::SupplyDropZoneCrate;
    let mission_id = logic.economy.income.host_deliver_payloads.queue_for_owner(
        kind,
        source,
        Team::USA,
        None,
        target,
        0,
        SUPPLY_DROP_PAYLOAD_TEMPLATE,
    );
    logic
        .economy.income.host_deliver_payloads
        .get_mut(mission_id)
        .expect("mission")
        .transport_object_id = Some(transport);

    let first_frame = kind.item_drop_frame(0, 0);
    logic.timing.frame = first_frame;
    logic.update_deliver_payloads();
    let crate_count_after_first = logic
        .host_objects()
        .registered_values()
        .filter(|object| object.identity.template_name == SUPPLY_DROP_PAYLOAD_TEMPLATE)
        .count();
    assert_eq!(
        crate_count_after_first, 1,
        "first DropDelay tick must exit exactly one observable crate"
    );
    let first_crate = logic
        .economy.income.host_deliver_payloads
        .get(mission_id)
        .expect("mission")
        .spawned_payload_ids[0];

    logic
        .destroy_object(transport)
        .expect("destroy delivery transport");
    let second_frame = kind.item_drop_frame(0, 1);
    logic.timing.frame = second_frame;
    logic.update_deliver_payloads();

    let crate_count_after_death = logic
        .host_objects()
        .registered_values()
        .filter(|object| object.identity.template_name == SUPPLY_DROP_PAYLOAD_TEMPLATE)
        .count();
    assert_eq!(
        crate_count_after_death, 1,
        "undropped payload must die with the transport instead of exiting later"
    );
    assert!(
        logic
            .host_object(first_crate)
            .is_some_and(|object| object.is_alive()),
        "the crate that exited before the shootdown must remain in the world"
    );
    assert_eq!(
        logic
            .economy.income.host_deliver_payloads
            .get(mission_id)
            .expect("mission")
            .phase,
        HostDeliverPayloadPhase::Cancelled
    );
}

#[test]
fn deliver_payload_crates_exit_at_moving_transport_position() {
    use crate::game_logic::host_deliver_payload::{
        HostDeliverPayloadKind, SUPPLY_DROP_DROP_OFFSET_Y, SUPPLY_DROP_PAYLOAD_TEMPLATE,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    for name in ["AmericaJetCargoPlane", SUPPLY_DROP_PAYLOAD_TEMPLATE, "TestSupplyDropZone"] {
        if !logic.definitions.templates.contains_key(name) {
            let mut template = ThingTemplate::new(name);
            template
                .add_kind_of(KindOf::Vehicle)
                .add_kind_of(KindOf::Selectable)
                .set_health(100.0);
            logic.definitions.templates.insert(name.to_string(), template);
        }
    }

    let target = Vec3::new(250.0, 0.0, 250.0);
    let source = logic
        .create_object("TestSupplyDropZone", Team::USA, Vec3::new(20.0, 0.0, 20.0))
        .expect("source");
    let transport = logic
        .create_object("AmericaJetCargoPlane", Team::USA, Vec3::new(0.0, 100.0, 250.0))
        .expect("transport");
    let kind = HostDeliverPayloadKind::SupplyDropZoneCrate;
    let mission_id = logic.economy.income.host_deliver_payloads.queue_for_owner(
        kind,
        source,
        Team::USA,
        None,
        target,
        0,
        SUPPLY_DROP_PAYLOAD_TEMPLATE,
    );
    logic
        .economy.income.host_deliver_payloads
        .get_mut(mission_id)
        .expect("mission")
        .transport_object_id = Some(transport);

    let mut drop_positions = Vec::new();
    for item in 0..2 {
        logic.timing.frame = kind.item_drop_frame(0, item);
        logic.update_deliver_payloads();
        let flight_pos = logic
            .economy.income.host_deliver_payloads
            .cargo_flight(mission_id)
            .expect("flight")
            .current_pos;
        let mission = logic
            .economy.income.host_deliver_payloads
            .get(mission_id)
            .expect("mission");
        let crate_id = mission.spawned_payload_ids[item as usize];
        let crate_pos = logic
            .host_object(crate_id)
            .expect("spawned crate")
            .get_position();
        assert!(
            (crate_pos.x - flight_pos.x).abs() < 0.01
                && (crate_pos.z - flight_pos.z).abs() < 0.01
                && (crate_pos.y - (flight_pos.y + SUPPLY_DROP_DROP_OFFSET_Y)).abs() < 0.01,
            "item {item} must exit at the moving transport plus DropOffset: crate={crate_pos:?} flight={flight_pos:?}"
        );
        drop_positions.push(crate_pos);
    }
    assert!(
        (drop_positions[1].x - drop_positions[0].x).abs()
            + (drop_positions[1].z - drop_positions[0].z).abs()
            > 1.0,
        "DropDelay items must trace the moving flight path, got {drop_positions:?}"
    );
}

#[test]
fn scheduled_supply_transport_takes_sustained_fire_and_loses_only_unreleased_cargo() {
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::host_deliver_payload::{
        HostDeliverPayloadPhase, SUPPLY_DROP_CARGO_TRANSPORT,
    };
    use crate::game_logic::host_usa_pilot::HostDeathType;

    for released in [0, 1, 6] {
        let mut world = GameLogic::new();
        world.install_test_supply_drop();
        let mut template = ThingTemplate::new("TestSupplyDropZone");
        template.add_kind_of(KindOf::Structure).set_health(1000.);
        world.definitions.templates.insert("TestSupplyDropZone".to_string(), template);
        let zone = world.create_object("TestSupplyDropZone", Team::USA, CRATE_POINT).unwrap();
        world.objects.get_mut(&zone).unwrap().set_status_under_construction(false);
        world.timing.frame = 10;
        world.economy.income.supply_drop_zones.set_next_drop(zone, 10);
        world.update_supply_drop_zone_drops();
        let mission = world.economy.income.host_deliver_payloads.missions_snapshot().pop().unwrap();
        let plane = mission.transport_object_id.expect("a real interceptable transport");
        let body = &world.objects[&plane];
        assert_eq!(body.identity.template_name, SUPPLY_DROP_CARGO_TRANSPORT);
        assert!(body.is_kind_of(KindOf::Aircraft) && body.status.airborne_target);
        assert!(body.is_targetable_by_enemy_of(Team::China));
        let gun = Object::new(ThingTemplate::new("TestAA"), ObjectId(900), Team::China);
        for air in [true, false] {
            let weapon = generals_sim::weapon::Weapon {
                range: 1000., can_target_air: air, can_target_ground: !air, ..Default::default()
            };
            assert_eq!(gun.can_target_with_slot(body, &weapon, None), air);
        }
        assert_eq!(body.active_body_ledger.health.current, 1000.);
        let initial = body.get_position();
        let stop = if released == 0 { mission.drop_frame - 1 }
            else { mission.item_drop_frame_for(released - 1) };
        for frame in 11..=stop {
            world.timing.frame = frame;
            world.update_deliver_payloads();
        }
        assert_ne!(initial, world.objects[&plane].get_position());
        let mut hits = 0;
        while world.objects.get(&plane).is_some_and(Object::is_alive) && hits < 32 {
            world.apply_owned_damage(
                plane, 100., None, DamageType::InfantryMissile, HostDeathType::Exploded,
                None, &Default::default(),
            ).unwrap();
            hits += 1;
        }
        assert_eq!(hits, 9, "1000 HP with 120% infantry missile damage");
        for frame in stop + 1..=mission.complete_frame + 2 {
            world.timing.frame = frame;
            world.update_deliver_payloads();
        }
        let result = world.economy.income.host_deliver_payloads.get(mission.id).unwrap();
        assert_eq!(result.items_dropped, released);
        assert_eq!(result.spawned_payload_ids.len(), released as usize);
        assert!(result.spawned_payload_ids.iter().all(|id| world.objects[id].is_alive()));
        if released == mission.payload_count {
            assert_eq!(result.phase, HostDeliverPayloadPhase::Completed);
        } else {
            assert_eq!(result.phase, HostDeliverPayloadPhase::Cancelled);
            assert_eq!(result.cash_credited, 0);
        }
        assert!(world.economy.income.host_deliver_payloads.cargo_flight(mission.id).is_none());
    }
}

#[test]
fn scheduled_supply_plane_flies_out_after_the_last_crate() {
    let mut world = GameLogic::new();
    world.install_test_supply_drop();
    let mut zone = ThingTemplate::new("TestSupplyDropZone");
    zone.add_kind_of(KindOf::Structure).set_health(1000.);
    world.definitions.templates.insert("TestSupplyDropZone".to_string(), zone);
    let zone = world.create_object("TestSupplyDropZone", Team::USA, Vec3::ZERO).unwrap();
    world.objects.get_mut(&zone).unwrap().set_status_under_construction(false);
    world.timing.frame = 10;
    world.economy.income.supply_drop_zones.set_next_drop(zone, 10);
    world.update_supply_drop_zone_drops();
    let mission = world.economy.income.host_deliver_payloads.missions_snapshot().pop().unwrap();
    let plane = mission.transport_object_id.unwrap();
    for frame in 11..=mission.complete_frame {
        world.timing.frame = frame;
        world.update_deliver_payloads();
    }
    let after_drop = world.objects[&plane].get_position();
    for _ in 0..10 {
        world.timing.frame += 1;
        world.update_deliver_payloads();
    }
    assert!(world.objects[&plane].get_position().distance(after_drop) > 1.);
    for _ in 0..300 {
        world.timing.frame += 1;
        world.update_deliver_payloads();
    }
    assert!(world.economy.income.host_deliver_payloads.cargo_flight(mission.id).is_none());
    assert!(world.objects.get(&plane).is_none_or(|plane| !plane.is_alive()));
    assert_eq!(world.economy.income.host_deliver_payloads.get(mission.id).unwrap().items_dropped, 6);
}

#[test]
fn parachute_and_both_pickup_paths_agree_on_elevated_ground() {
    let mut world = fixture();
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .height_map_mut()
        .admit(32, 32, 0, vec![32; 32 * 32])
        .unwrap();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let site = CRATE_POINT.with_y(20.);
    assert_eq!(world.terrain_height_at(site), Some(site.y));
    let picker = world
        .create_object_for_player("MoneyPicker", 1, site)
        .unwrap();
    let cargo = world
        .create_object("NoBoostCrate", Team::Neutral, site + Vec3::Y * 40.)
        .unwrap();
    world.economy.income.host_money_crates.register_supply_drop_crate(cargo);
    world
        .host_object_mut(cargo)
        .unwrap()
        .apply_crate_parachuting();
    let before = world.get_player(1).unwrap().resources.supplies;
    for _ in 0..20 {
        world.tick_crate_parachute(cargo);
        assert!(world.host_object(cargo).unwrap().get_position().y >= site.y);
    }
    let object = world.host_object(cargo).unwrap();
    assert_eq!(object.get_position(), site);
    assert!(!object.is_parachuting());
    assert_eq!(world.host_deliver_payloads().crate_parachute_lands, 1);
    world
        .host_object_mut(picker)
        .unwrap()
        .apply_eject_parachuting();
    world.dispatch_host_collide_modules(cargo, picker).unwrap();
    assert_eq!(world.get_player(1).unwrap().resources.supplies, before);
    world
        .host_object_mut(picker)
        .unwrap()
        .clear_eject_parachuting();
    world.dispatch_host_collide_modules(cargo, picker).unwrap();
    assert_eq!(world.get_player(1).unwrap().resources.supplies, before + 5);

    // A fallback crate without an authored module must use the same floor.
    let fallback = world
        .create_object("MoneyPicker", Team::Neutral, site)
        .unwrap();
    world.economy.income.host_money_crates.register(fallback, 17, false, 0);
    world
        .dispatch_host_collide_modules(fallback, picker)
        .unwrap();
    assert_eq!(world.get_player(1).unwrap().resources.supplies, before + 22);
}

#[test]
fn early_pickup_and_final_delivery_do_not_pay_twice() {
    use crate::game_logic::host_deliver_payload::{
        HostDeliverPayloadKind, SUPPLY_DROP_PAYLOAD_COUNT,
    };
    use crate::game_logic::host_money_crate::SUPPLY_DROP_CRATE_MONEY_PROVIDED;

    let mut world = fixture();
    let before = world.get_player(1).unwrap().resources.supplies;
    let kind = HostDeliverPayloadKind::SupplyDropZoneCrate;
    let mission = world.economy.income.host_deliver_payloads.queue_for_owner(
        kind,
        ObjectId(1234),
        Team::USA,
        Some(1),
        CRATE_POINT,
        0,
        "MoneyPicker",
    );
    world.timing.frame = kind.item_drop_frame(0, 0);
    world.update_deliver_payloads();
    let first = world
        .economy.income.host_deliver_payloads
        .get(mission)
        .unwrap()
        .spawned_payload_ids[0];
    for _ in 0..30 {
        world.tick_crate_parachute(first);
    }
    let point = world.host_object(first).unwrap().get_position();
    let picker = world
        .create_object_for_player("MoneyPicker", 1, point)
        .unwrap();
    world.dispatch_host_collide_modules(first, picker).unwrap();
    assert_eq!(
        world.get_player(1).unwrap().resources.supplies,
        before + SUPPLY_DROP_CRATE_MONEY_PROVIDED
    );

    for item in 1..SUPPLY_DROP_PAYLOAD_COUNT {
        world.timing.frame = kind.item_drop_frame(0, item);
        world.update_deliver_payloads();
    }
    let total = SUPPLY_DROP_PAYLOAD_COUNT * SUPPLY_DROP_CRATE_MONEY_PROVIDED;
    assert_eq!(
        world.get_player(1).unwrap().resources.supplies,
        before + total
    );
    assert_eq!(
        world.get_player(1).unwrap().statistics.money_earned(),
        total
    );
    assert_eq!(
        world
            .economy.income.host_deliver_payloads
            .get(mission)
            .unwrap()
            .cash_credited,
        total - SUPPLY_DROP_CRATE_MONEY_PROVIDED
    );
}
