//! Behavior suite extracted from `pilots_and_movement`.
use super::*;
use crate::game_logic::game_logic::StickyBombInitPosition;
use crate::fixture_content::admit_retail_remote_c4;

fn admit_test_sticky_bomb_charge(game: &mut GameLogic) {
    game.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "booby-trap-charge.ini".into(),
            "Object BoobyTrap\nKindOf = IMMOBILE BOOBY_TRAP\nBody = ActiveBody BodyTag\nMaxHealth = 1\nInitialHealth = 1\nEnd\nBehavior = StickyBombUpdate Sticky\nEnd\nEnd\nObject GLAInfantryRebel\nKindOf = INFANTRY\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject AmericaWarFactory\nKindOf = STRUCTURE IMMOBILE\nBody = ActiveBody Body\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nEnd\nObject TrapPlanter\nKindOf = INFANTRY\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject TrapTarget\nKindOf = STRUCTURE\nBody = ActiveBody Body\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nEnd\nObject ReusedChargeIdDecoy\nKindOf = VEHICLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n".into(),
        )])
        .expect("typed StickyBombUpdate charge content"),
    )
    .expect("admit typed StickyBombUpdate charge content");
}

fn admit_test_sticky_bomb_charge_with(game: &mut GameLogic, offset_z: f32, created_sound: &str) {
    let source = format!(
        "Object BoobyTrap\nKindOf = IMMOBILE BOOBY_TRAP\nBody = ActiveBody BodyTag\nMaxHealth = 1\nInitialHealth = 1\nEnd\nBehavior = StickyBombUpdate Sticky\n OffsetZ = {offset_z}\nEnd\nUnitSpecificSounds\n StickyBombCreated = {created_sound}\nEnd\nEnd\nObject StickyInitPlanter\nKindOf = INFANTRY\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject StickyInitImmobile\nKindOf = STRUCTURE IMMOBILE\nBody = ActiveBody Body\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nEnd\nObject StickyInitMobile\nKindOf = VEHICLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n"
    );
    game.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "booby-trap-charge.ini".into(),
            source,
        )])
        .expect("typed StickyBombUpdate charge content"),
    )
    .expect("admit typed StickyBombUpdate charge content");
}

#[test]
fn pilot_recrew_rejects_manned_vehicle() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let mut pilot_tpl = ThingTemplate::new("TestPilot");
    pilot_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic
        .templates
        .insert("TestPilot".to_string(), pilot_tpl);

    let pilot_id = game_logic
        .create_object("TestPilot", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("pilot");
    let tank_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("tank");
    assert!(!game_logic.host_object(tank_id).unwrap().is_unmanned());

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter { target_id: tank_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![pilot_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // Manned enemy vehicle: enter may fail (team/capacity) — recrew counter stays zero.
    assert_eq!(game_logic.usa_pilot_residual().recrews, 0);
    assert!(!game_logic.host_object(tank_id).unwrap().is_unmanned());
    assert_eq!(game_logic.host_object(tank_id).unwrap().team, Team::GLA);
}

#[test]
fn worker_shoes_completion_pays_authored_worker_supply_boost() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_gla_worker::UPGRADE_GLA_WORKER_SHOES;
    // WorkerAIUpdate UpgradedSupplyBoost authored on the worker (retail 8).
    const AUTHORED_BOOST: u32 = 8;
    use crate::game_logic::host_upgrades::HostUpgradeKind;

    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::GLA, "GLA", true);
    player.resources.supplies = 5000;
    game_logic.add_player(player);
    ensure_test_barracks_template(&mut game_logic);

    let mut worker_tpl = ThingTemplate::new("GLAInfantryWorker");
    worker_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Worker)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    worker_tpl.worker_ai_update = true;
    worker_tpl.supply_truck_metadata = Some(crate::game_logic::SupplyTruckMetadata {
        max_boxes: 3,
        warehouse_scan_distance: 100.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: AUTHORED_BOOST,
    });
    game_logic
        .templates
        .insert("GLAInfantryWorker".to_string(), worker_tpl);

    let mut supply_tpl = ThingTemplate::new("GLASupplyStash");
    supply_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0);
    // Retail GLASupplyStash authors DockKind SUPPLY_CENTER; the dock
    // approach-queue fails closed (0 approach positions → claim refused)
    // without it, so drop-offs can never dock.
    supply_tpl.dock_kind = crate::game_logic::DockKind::SupplyCenter;
    game_logic
        .templates
        .insert("GLASupplyStash".to_string(), supply_tpl);

    let barracks_id = game_logic
        .create_object("TestBarracks", Team::GLA, Vec3::new(-40.0, 0.0, 0.0))
        .expect("barracks");
    let worker_id = game_logic
        .create_object("GLAInfantryWorker", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("worker");
    let supply_id = game_logic
        .create_object("GLASupplyStash", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("supply");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_GLA_WORKER_SHOES.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![barracks_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert!(
        !game_logic
            .host_upgrades()
            .pending_of_kind(HostUpgradeKind::WorkerShoes)
            .is_empty()
    );

    // Retail Upgrade_GLAWorkerShoes BuildTime 10.0s (retail_build_time_secs)
    // now resolves onto the producer PRODUCTION_UPGRADE queue, so research
    // needs the full retail frames; the single-update residual assumed the
    // no-INI fallback. C++ ProductionUpdate owns the timer on the producer.
    for _ in 0..HostUpgradeKind::WorkerShoes.retail_research_frames() {
        game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }

    assert!(
        !game_logic
            .host_upgrades()
            .completed_of_kind(HostUpgradeKind::WorkerShoes)
            .is_empty()
    );
    assert!(
        game_logic
            .get_player(0)
            .unwrap()
            .has_unlocked_upgrade(UPGRADE_GLA_WORKER_SHOES),
        "completion records the player's upgrade"
    );

    // Drop-off residual: worker with cargo deposits +8 shoes boost.
    {
        let ai_entry_frame = game_logic.frame;
        let (w, fixture_partition_w) = game_logic
            .host_object_and_partition_mut(worker_id)
            .expect("worker mut");
        w.set_carried_supply_boxes(1);
        w.set_position_with_partition_owner(
            Vec3::new(5.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_w,
        );
        w.target = Some(supply_id);
        w.set_ai_state(
            AIState::ReturningResources,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let cash_before = game_logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    // The first update enters DockingCenter; the action runs on the next.
    game_logic.update_with_dt(1.0 / 30.0);
    game_logic.update_with_dt(1.0 / 30.0);

    let cash_after = game_logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    let gained = cash_after.saturating_sub(cash_before);
    assert!(
        gained == 100 + AUTHORED_BOOST,
        "WorkerShoes drop-off must credit cargo + boost (gained={gained})"
    );
    let _ = barracks_id;
}

#[test]
fn late_trained_worker_inherits_player_shoes_speed() {
    use crate::game_logic::host_gla_worker::{
        UPGRADE_GLA_WORKER_SHOES, WORKER_BASE_SPEED, WORKER_SHOES_SPEED,
    };

    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::GLA, "GLA", true);
    player.complete_researched_upgrade(
        UPGRADE_GLA_WORKER_SHOES,
        game_engine::common::system::upgrade::UpgradeType::Player,
    );
    game_logic.add_player(player);

    let mut other = Player::new(1, Team::GLA, "GLA2", false);
    game_logic.add_player(other);

    let mut worker_tpl = ThingTemplate::new("GLAInfantryWorker");
    worker_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Worker)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic
        .templates
        .insert("GLAInfantryWorker".to_string(), worker_tpl);

    let late_id = game_logic
        .create_object_for_player("GLAInfantryWorker", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("late worker");
    let late = game_logic.host_object(late_id).expect("late");
    assert!(
        late.has_upgrade_tag(UPGRADE_GLA_WORKER_SHOES),
        "PLAYER upgrade must stamp shoes on workers trained after research"
    );
    assert!(
        (late.movement.max_speed - WORKER_SHOES_SPEED).abs() < 0.01,
        "late worker must inherit WorkerShoes speed 30 (got {})",
        late.movement.max_speed
    );

    let other_id = game_logic
        .create_object_for_player("GLAInfantryWorker", 1, Vec3::new(10.0, 0.0, 0.0))
        .expect("other worker");
    let other_w = game_logic.host_object(other_id).expect("other");
    assert!(
        !other_w.has_upgrade_tag(UPGRADE_GLA_WORKER_SHOES),
        "same-faction player without shoes must not inherit"
    );
    assert!(
        (other_w.movement.max_speed - WORKER_BASE_SPEED).abs() < 0.01,
        "other player's late worker stays 25 (got {})",
        other_w.movement.max_speed
    );
}

#[test]
fn booby_trap_plant_spawns_special_object() {
    use crate::game_logic::host_booby_trap::{
        BOOBY_MAX_SPECIAL_OBJECTS, BOOBY_TRAP_OBJECT, UPGRADE_GLA_REBEL_BOOBY_TRAP,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    admit_test_sticky_bomb_charge(&mut logic);
    // Every Object is born controlled by a Player (the planter GLA, the target USA).
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    logic.add_player(Player::new(1, Team::USA, "USA", true));

    let planter = logic
        .create_object_for_player("GLAInfantryRebel", 0, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    {
        let o = logic.host_object_mut(planter).unwrap();
        o.applied_upgrades
            .insert(UPGRADE_GLA_REBEL_BOOBY_TRAP.to_string());
    }
    let structure = logic
        .create_object_for_player("AmericaWarFactory", 1, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();

    // Direct plant residual (special ability completion path).
    let geom = 10.0;
    assert!(logic.booby_trap.can_place_special_object(planter));
    logic
        .booby_trap
        .install(structure, planter, Team::GLA, logic.frame, geom, None);
    let cid = logic
        .spawn_booby_trap_special_object(planter, Team::GLA, structure)
        .expect("BoobyTrap object");
    logic.booby_trap.set_charge_object(structure, cid);

    assert_eq!(logic.booby_trap_objects_spawned(), 1);
    let charge = logic.host_object(cid).unwrap();
    assert_eq!(charge.template_name, BOOBY_TRAP_OBJECT);
    assert!(charge.payload.booby_trap_special);
    assert_eq!(charge.payload.booby_trap_attached_to, Some(structure));
    assert_eq!(charge.producer_id, Some(structure));
    assert!(logic.host_object(structure).unwrap().status.booby_trapped);
    let bomber_position = logic.host_object(planter).unwrap().get_position();
    let expected_ground = logic
        .terrain_ground_height_at(Vec3::new(bomber_position.x, 0.0, bomber_position.z))
        .unwrap_or(0.0);
    let initial_charge_position = logic.host_object(cid).unwrap().get_position();
    assert_eq!(initial_charge_position.x, bomber_position.x);
    assert_eq!(initial_charge_position.z, bomber_position.z);
    assert_eq!(initial_charge_position.y, expected_ground);

    // C++ StickyBombUpdate.cpp:145-175: an exact KINDOF_IMMOBILE target keeps
    // the planted charge XY (only re-snapping terrain height) instead of the
    // charge following the moved target.
    let moved = Vec3::new(12.0, 0.0, 6.0);
    if let Some((s, fixture_partition_s)) = logic.host_object_and_partition_mut(structure) {
        s.set_position_with_partition_owner(
            moved,
            0,
            &mut Default::default(),
            fixture_partition_s,
        );
    }
    logic.update_booby_trap_special_attachments();
    assert_eq!(
        logic.host_object(cid).unwrap().get_position(),
        initial_charge_position,
        "an IMMOBILE target keeps the planted charge position"
    );

    // Detonate destroys special object. The charge scan is a PartitionManager
    // query (Object::checkAndDetonateBoobyTrap), so the moved Objects enter it
    // at the partition update first.
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    let hits = logic
        .detonate_booby_trap_at(structure, moved, None, false, true)
        .expect("booby trap detonation");
    let _ = hits;
    assert!(
        logic
            .host_object(cid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
    assert!(!logic.booby_trap.is_booby_trapped(structure));
    let _ = BOOBY_MAX_SPECIAL_OBJECTS;
}

#[test]
fn sticky_bomb_init_uses_receiving_offset_sound_and_world_owned_participants() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};

    fn session(offset_z: f32, sound: &str) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
        let mut logic = GameLogic::new();
        admit_test_sticky_bomb_charge_with(&mut logic, offset_z, sound);
        logic.add_player(Player::new(1, Team::GLA, "planter", true));
        logic.add_player(Player::new(2, Team::USA, "victim", true));

        let planter_id = logic
            .create_object_for_player_with_effects_checked(
                "StickyInitPlanter",
                1,
                Vec3::new(3.0, 21.0, 7.0),
                None,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap();
        let (planter, partition) = logic.host_object_and_partition_mut(planter_id).unwrap();
        planter.set_orientation_with_partition_owner(0.75, partition);
        let immobile_id = logic
            .create_object_for_player_with_effects_checked(
                "StickyInitImmobile",
                2,
                Vec3::new(100.0, 12.0, 200.0),
                None,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap();
        let mobile_id = logic
            .create_object_for_player_with_effects_checked(
                "StickyInitMobile",
                2,
                Vec3::new(300.0, 15.0, 400.0),
                None,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap();
        (logic, planter_id, immobile_id, mobile_id)
    }

    let (mut first, planter_a, immobile_a, mobile_a) = session(17.0, "StickyCreatedA");
    let (mut second, planter_b, immobile_b, mobile_b) = session(29.0, "StickyCreatedB");
    assert_eq!(
        (planter_a, immobile_a, mobile_a),
        (planter_b, immobile_b, mobile_b)
    );

    let mut effects_a = Default::default();
    let charge_immobile_a = first
        .spawn_booby_trap_special_object_with_effects(
            planter_a,
            Team::GLA,
            immobile_a,
            StickyBombInitPosition::Target,
            &mut effects_a,
        )
        .expect("first immobile charge");
    let mut effects_b = Default::default();
    let charge_immobile_b = second
        .spawn_booby_trap_special_object_with_effects(
            planter_b,
            Team::GLA,
            immobile_b,
            StickyBombInitPosition::Target,
            &mut effects_b,
        )
        .expect("second immobile charge");
    assert_eq!(charge_immobile_a, charge_immobile_b);

    for (world, planter, target, charge) in [
        (&first, planter_a, immobile_a, charge_immobile_a),
        (&second, planter_b, immobile_b, charge_immobile_b),
    ] {
        let bomber = world.host_object(planter).unwrap();
        let pos = bomber.get_position();
        let ground = world
            .terrain_ground_height_at(Vec3::new(pos.x, 0.0, pos.z))
            .unwrap_or(0.0);
        let charged = world.host_object(charge).unwrap();
        assert_eq!(charged.get_position(), Vec3::new(pos.x, ground, pos.z));
        assert_eq!(charged.get_orientation(), bomber.get_orientation());
        assert_eq!(charged.owner_player_id, Some(1));
        assert_eq!(charged.team, Team::GLA);
        assert!(world.host_object(target).unwrap().status.booby_trapped);
    }
    assert!(first.queued_audio_events.iter().any(|event| {
        event.event_type == "StickyCreatedA"
            && event.position == Some(first.host_object(charge_immobile_a).unwrap().get_position())
    }));
    assert!(second.queued_audio_events.iter().any(|event| {
        event.event_type == "StickyCreatedB"
            && event.position
                == Some(
                    second
                        .host_object(charge_immobile_b)
                        .unwrap()
                        .get_position(),
                )
    }));

    let charge_mobile_a = first
        .spawn_booby_trap_special_object_with_effects(
            planter_a,
            Team::GLA,
            mobile_a,
            StickyBombInitPosition::Target,
            &mut effects_a,
        )
        .expect("first mobile charge");
    let charge_mobile_b = second
        .spawn_booby_trap_special_object_with_effects(
            planter_b,
            Team::GLA,
            mobile_b,
            StickyBombInitPosition::Target,
            &mut effects_b,
        )
        .expect("second mobile charge");
    assert_eq!(charge_mobile_a, charge_mobile_b);
    assert_eq!(
        first.host_object(charge_mobile_a).unwrap().get_position(),
        Vec3::new(300.0, 15.0 + 17.0, 400.0)
    );
    assert_eq!(
        second.host_object(charge_mobile_b).unwrap().get_position(),
        Vec3::new(300.0, 15.0 + 29.0, 400.0)
    );

    // C++ StickyBombUpdate.cpp:145-175 repositions on each callback: an exact
    // KINDOF_IMMOBILE target keeps the planted charge XY (only terrain height
    // re-snaps); anything else is followed at the charge's authored OffsetZ.
    let planted_immobile_a = first
        .host_object(charge_immobile_a)
        .unwrap()
        .get_position();
    let planted_immobile_b = second
        .host_object(charge_immobile_b)
        .unwrap()
        .get_position();
    let immobile_moved = Vec3::new(50.0, 0.0, 60.0);
    let mobile_moved = Vec3::new(70.0, 0.0, 80.0);
    for (world, immobile, mobile, charge_immobile, charge_mobile, planted, offset) in [
        (
            &mut first,
            immobile_a,
            mobile_a,
            charge_immobile_a,
            charge_mobile_a,
            planted_immobile_a,
            17.0,
        ),
        (
            &mut second,
            immobile_b,
            mobile_b,
            charge_immobile_b,
            charge_mobile_b,
            planted_immobile_b,
            29.0,
        ),
    ] {
        for (target, moved) in [(immobile, immobile_moved), (mobile, mobile_moved)] {
            let (object, partition) = world.host_object_and_partition_mut(target).unwrap();
            object.set_position_with_partition_owner(
                moved,
                0,
                &mut Default::default(),
                partition,
            );
        }
        world.update_booby_trap_special_attachments();
        assert_eq!(
            world.host_object(charge_immobile).unwrap().get_position(),
            planted,
            "an IMMOBILE target keeps the planted charge XY"
        );
        assert_eq!(
            world.host_object(charge_mobile).unwrap().get_position(),
            Vec3::new(mobile_moved.x, mobile_moved.y + offset, mobile_moved.z),
            "a mobile target is followed at the authored OffsetZ"
        );
    }
}

#[test]
fn booby_trap_registry_does_not_override_cpp_status_gate() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    admit_test_sticky_bomb_charge(&mut logic);
    // Every Object is born controlled by a Player (the planter GLA, the target USA).
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    logic.add_player(Player::new(1, Team::USA, "USA", true));

    let planter = logic
        .create_object_for_player("TrapPlanter", 0, Vec3::ZERO)
        .expect("planter");
    let target = logic
        .create_object_for_player("TrapTarget", 1, Vec3::new(2.0, 0.0, 0.0))
        .expect("target");
    logic
        .booby_trap
        .install(target, planter, Team::GLA, logic.frame, 8.0, None);
    let charge = logic
        .spawn_booby_trap_special_object(planter, Team::GLA, target)
        .expect("actual booby-trap producer");
    logic.booby_trap.set_charge_object(target, charge);

    // Deliberately create inconsistent state: metadata and real producer exist,
    // but the canonical C++ Object status gate is clear.
    let object = logic.host_object_mut(target).expect("target object");
    object.set_status_booby_trapped(false);
    let health_before = object.health.current;
    let hits = logic
        .detonate_booby_trap_at(target, Vec3::ZERO, None, false, true)
        .expect("booby trap detonation");

    assert_eq!(hits, 0, "registry metadata alone cannot trigger the plant");
    assert_eq!(
        logic.host_object(target).unwrap().health.current,
        health_before,
        "a rejected trigger must not apply trap damage"
    );
    assert!(logic.booby_trap.is_booby_trapped(target));
    assert!(logic.host_object(charge).unwrap().is_alive());

    // Once the actual object status is set, the retained registry metadata
    // supplies planter/charge data and the same authored producer detonates.
    logic
        .host_object_mut(target)
        .unwrap()
        .set_status_booby_trapped(true);
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic
        .detonate_booby_trap_at(target, Vec3::ZERO, None, false, true)
        .expect("booby trap detonation");
    assert!(!logic.booby_trap.is_booby_trapped(target));
    assert!(
        logic
            .host_object(charge)
            .is_none_or(|object| !object.is_alive() || object.status.destroyed)
    );
}

#[test]
fn booby_trap_detonation_rejects_missing_wrong_and_reused_charge_ids() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    for case in ["missing", "wrong-producer", "reused-id"] {
        let mut logic = GameLogic::new();
        admit_test_sticky_bomb_charge(&mut logic);
    // Every Object is born controlled by a Player (the planter GLA, the target USA).
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    logic.add_player(Player::new(1, Team::USA, "USA", true));

        let planter = logic
            .create_object_for_player("TrapPlanter", 0, Vec3::ZERO)
            .expect("planter");
        let target = logic
            .create_object_for_player("TrapTarget", 1, Vec3::new(2.0, 0.0, 0.0))
            .expect("target");
        let charge = logic
            .spawn_booby_trap_special_object(planter, Team::GLA, target)
            .expect("actual StickyBombUpdate charge");
        logic
            .booby_trap
            .install(target, planter, Team::GLA, logic.frame, 8.0, Some(charge));
        logic
            .host_object_mut(target)
            .unwrap()
            .set_status_booby_trapped(true);

        match case {
            "missing" => {
                logic.booby_trap.plant_mut(target).unwrap().charge_object_id =
                    Some(ObjectId(u32::MAX));
            }
            "wrong-producer" => {
                logic.host_object_mut(charge).unwrap().producer_id = Some(planter);
            }
            "reused-id" => {
                assert!(logic.objects.remove(&charge).is_some());
                let replacement = crate::game_logic::Object::new(
                    logic.templates["ReusedChargeIdDecoy"].clone(),
                    charge,
                    Team::USA,
                );
                assert!(logic.objects.insert(charge, replacement).is_none());
            }
            _ => unreachable!(),
        }

        let hits = logic
            .detonate_booby_trap_at(target, Vec3::ZERO, None, false, true)
            .expect("booby trap detonation");
        assert_eq!(hits, 0, "{case} charge metadata cannot trigger damage");
        assert!(logic.booby_trap.is_booby_trapped(target), "{case}");
        assert!(
            logic
                .host_object(target)
                .unwrap()
                .has_object_status_bit("BOOBY_TRAPPED"),
            "failed C++ charge lookup leaves status set ({case})"
        );
    }
}

#[test]
fn helix_napalm_bomb_projectile_falls_and_height_dies() {
    use crate::game_logic::host_helix_napalm::{
        NAPALM_BOMB_HEIGHT_DIE_TARGET, NAPALM_BOMB_PROJECTILE,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut helix = ThingTemplate::new("ChinaVehicleHelix");
    helix
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Vehicle)
        .set_health(400.0);
    logic.templates.insert("ChinaVehicleHelix".into(), helix);
    let mut tank = ThingTemplate::new("TestTank");
    tank.add_kind_of(KindOf::Vehicle).set_health(200.0);
    logic.templates.insert("TestTank".into(), tank);

    let helix_id = logic
        .create_object("ChinaVehicleHelix", Team::China, Vec3::new(0.0, 50.0, 0.0))
        .unwrap();
    {
        let h = logic.host_object_mut(helix_id).unwrap();
        h.applied_upgrades
            .insert("Upgrade_HelixNapalmBomb".to_string());
    }
    let enemy = logic
        .create_object("TestTank", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    let enemy_hp = logic.host_object(enemy).unwrap().health.current;

    let zone = logic
        .activate_helix_napalm_bomb(helix_id, Vec3::new(5.0, 0.0, 0.0))
        .expect("helix napalm activation")
        .expect("drop");
    let _ = zone;
    assert!(logic.helix_napalm.projectile_spawns >= 1);
    let bomb_id = logic
        .objects
        .registered()
        .find(|(_, o)| o.payload.helix_napalm_bomb_projectile)
        .map(|(id, _)| *id)
        .expect("bomb");
    {
        let b = logic.host_object(bomb_id).unwrap();
        assert!(
            b.template_name == NAPALM_BOMB_PROJECTILE
                || b.template_name.to_ascii_lowercase().contains("napalm")
        );
        assert!(b.height_die.is_some());
        assert!(b.get_position().y > NAPALM_BOMB_HEIGHT_DIE_TARGET + 5.0);
    }

    // Fall until HeightDie residual kills the bomb.
    for _ in 0..80 {
        logic.frame = logic.frame.saturating_add(1);
        logic.update_helix_napalm_bomb_projectiles();
        // Drive height-die tick residual used by host update.
        if let Some(o) = logic.objects.get_mut(&bomb_id) {
            if o.tick_height_die(logic.frame, 0.0) {
                let _ = logic.mark_object_for_destruction(bomb_id, None);
                break;
            }
        } else {
            break;
        }
    }
    // Process destruction → FireWeaponWhenDead residual.
    logic.process_destroy_list();
    let bomb_alive = logic
        .host_object(bomb_id)
        .map(|o| o.is_alive())
        .unwrap_or(false);
    assert!(!bomb_alive, "NapalmBomb should HeightDie");
    let enemy_hp_after = logic
        .host_object(enemy)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    assert!(
        enemy_hp_after < enemy_hp || logic.helix_napalm.blast_hits > 0,
        "death weapon residual should damage nearby or record blast"
    );
}

#[test]
fn avenger_air_laser_spawns_laser_beam_object() {
    use crate::game_logic::host_avenger::{
        AVENGER_AIR_LASER, AVENGER_LASER_BEAM_LIFETIME_FRAMES, AVENGER_LASER_NAME,
    };
    use crate::game_logic::host_weapon_laser::laser_beam_lifetime_frames;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    assert_eq!(laser_beam_lifetime_frames(AVENGER_LASER_NAME), 7);
    assert_eq!(AVENGER_LASER_BEAM_LIFETIME_FRAMES, 7);

    let mut logic = GameLogic::new();
    let mut av = ThingTemplate::new("AmericaTankAvenger");
    av.add_kind_of(KindOf::Vehicle).set_health(300.0);
    logic.templates.insert("AmericaTankAvenger".into(), av);
    let mut jet = ThingTemplate::new("ChinaJetMIG");
    jet.add_kind_of(KindOf::Aircraft).set_health(100.0);
    logic.templates.insert("ChinaJetMIG".into(), jet);

    let shooter = logic
        .create_object("AmericaTankAvenger", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let target = logic
        .create_object("ChinaJetMIG", Team::China, Vec3::new(100.0, 40.0, 0.0))
        .unwrap();
    let from = Vec3::new(0.0, 10.0, 0.0);
    let to = Vec3::new(100.0, 40.0, 0.0);
    let bid = logic
        .spawn_weapon_laser_beam_object(AVENGER_LASER_NAME, shooter, Some(target), from, to)
        .expect("AvengerLaserBeam");
    assert!(logic.weapon_laser_beams_spawned > 0);
    let beam = logic.host_object(bid).unwrap();
    assert_eq!(beam.template_name, AVENGER_LASER_NAME);
    assert_eq!(
        logic.objects.laser_beam(bid).unwrap().kind,
        generals_sim::combat::laser_beam::LaserBeamKind::Weapon
    );
    assert_eq!(beam.producer_id, Some(shooter));
    let _ = AVENGER_AIR_LASER;
    logic.frame = logic
        .frame
        .saturating_add(AVENGER_LASER_BEAM_LIFETIME_FRAMES + 2);
    logic.update_weapon_laser_beam_objects();
    assert!(
        logic
            .host_object(bid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

/// One original frame of the nexus' authored module order: SpawnBehavior and
/// QueueProductionExitUpdate each count update visits, so both must be driven
/// every frame (C++ visits them in module order).
fn tick_nexus_spawn_modules(logic: &mut GameLogic, nid: ObjectId) {
    let parent = logic.host_object(nid).unwrap();
    let metadata = parent.get_template().production_exit_metadata.unwrap();
    let before_spawn = parent.get_template().queue_exit_precedes_spawn_behavior();
    if before_spawn {
        logic.objects.get_mut(&nid).unwrap().tick_queue_exit(&metadata);
    }
    logic
        .update_spawn_behavior_with_effects(&mut Default::default())
        .unwrap();
    if !before_spawn {
        logic.objects.get_mut(&nid).unwrap().tick_queue_exit(&metadata);
    }
}

#[test]
fn angry_mob_spawns_member_objects_on_nexus() {
    use crate::game_logic::host_angry_mob::{
        ANGRY_MOB_INITIAL_MEMBERS, ANGRY_MOB_MAX_MEMBERS,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.admit_default_locomotors_if_unadmitted();
    // Retail WeaponObjects.ini nexus: SpawnBehavior (SpawnNumber 10,
    // InitialBurst 5, ExitDelay 5000ms). Members exist only through that
    // authored module; a hand-built template has none to spawn from.
    let source = "Object GLAInfantryAngryMobNexus\nKindOf = INFANTRY SELECTABLE\nBody = ImmortalBody NexusBody\nMaxHealth = 99999\nInitialHealth = 99999\nEnd\nBehavior = AIUpdateInterface NexusAI\nEnd\nBehavior = SpawnBehavior Spawn\nSpawnNumber = 10\nSpawnReplaceDelay = 30000\nSpawnTemplateName = CombatMobMember\nInitialBurst = 5\nAggregateHealth = Yes\nExitByBudding = Yes\nEnd\nBehavior = QueueProductionExitUpdate Exit\nUnitCreatePoint = X:0 Y:0 Z:0\nNaturalRallyPoint = X:0 Y:0 Z:0\nExitDelay = 5000\nInitialBurst = 5\nEnd\nEnd\nObject CombatMobMember\nKindOf = INFANTRY SELECTABLE IGNORED_IN_GUI\nBody = ActiveBody Body\nMaxHealth = 50\nInitialHealth = 50\nEnd\nLocomotor = SET_NORMAL BasicHumanLocomotor\nBehavior = AIUpdateInterface MemberAI\nEnd\nBehavior = MobMemberSlavedUpdate Slave\nEnd\nEnd\n";
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "angry-mob-nexus.ini".into(),
                source.into(),
            )])
            .unwrap(),
        )
        .unwrap();
    assert!(logic.ensure_host_spawn_template("GLAInfantryAngryMobNexus"));
    let nid = logic
        .create_object(
            "GLAInfantryAngryMobNexus",
            Team::GLA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    // complete construction residual
    if let Some(o) = logic.objects.get_mut(&nid) {
        o.construction_percent = 1.0;
        o.status.under_construction = false;
    }
    logic.set_current_frame(1);
    tick_nexus_spawn_modules(&mut logic, nid);
    let _ = logic.update_angry_mobs();
    assert!(logic.angry_mobs().members_spawned >= 1);
    // C++ SpawnBehavior.cpp:221-243 replacement-times drain: the first
    // ANGRY_MOB_INITIAL_MEMBERS slots are due at sync, the rest stream in on
    // exit-delay dues. Advance through the replacement window to SpawnNumber.
    let members: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.angry_mob_member && o.angry_mob_nexus_id == Some(nid))
        .collect();
    assert_eq!(
        members.len() as u32,
        ANGRY_MOB_INITIAL_MEMBERS,
        "initial fill spawns the immediate-due members"
    );
    assert!(
        members.iter().all(|m| m.template_name == "CombatMobMember"),
        "members are the authored SpawnTemplateName objects"
    );
    // ExitDelay 5000ms = 150 frames per replacement; all SpawnNumber members
    // are out by frame 900 (same cadence as the combat Angry Mob fixture).
    // SpawnBehavior is sparsely solved: one update call per frame.
    for frame in 2..=900 {
        logic.frame = frame;
        tick_nexus_spawn_modules(&mut logic, nid);
    }
    let _ = logic.update_angry_mobs();
    let members: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.angry_mob_member && o.angry_mob_nexus_id == Some(nid))
        .collect();
    assert_eq!(
        members.len() as u32,
        ANGRY_MOB_MAX_MEMBERS,
        "replacement dues complete the SpawnNumber fill"
    );
    assert!(
        members.iter().all(|m| m.template_name == "CombatMobMember"),
        "members are the authored SpawnTemplateName objects"
    );

    // Rapid spawn already at SpawnNumber; replace-delay does not add more.
    logic.frame = 901;
    tick_nexus_spawn_modules(&mut logic, nid);
    let _ = logic.update_angry_mobs();
    let members2 = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.angry_mob_member && o.angry_mob_nexus_id == Some(nid))
        .count();
    assert_eq!(members2 as u32, ANGRY_MOB_MAX_MEMBERS);
    let _ = ANGRY_MOB_INITIAL_MEMBERS;

    // Follow nexus movement through the exact autonomous scan, not the former
    // orbit residual. MobMemberSlavedUpdate.cpp:51 desynchronizes construction
    // with GameLogicRandomValue(0,20); lines 163-166 preincrement that counter
    // and scan only when it reaches 16. There is no first-follow exemption:
    // only a scan can issue the catch-up aiMoveToPosition (lines 193-226), so
    // sixteen update frames are the worst-case scan window.
    if let Some((n, fixture_partition_n)) = logic.host_object_and_partition_mut(nid) {
        n.set_position_with_partition_owner(
            Vec3::new(50.0, 0.0, 20.0),
            0,
            &mut Default::default(),
            fixture_partition_n,
        );
    }
    for _ in 0..16 {
        logic.update_angry_mob_member_follow();
    }
    let mid = logic
        .host_objects()
        .registered_values()
        .find(|o| o.angry_mob_member)
        .unwrap()
        .id;
    let dest = logic
        .host_object(mid)
        .and_then(|o| o.movement.target_position)
        .expect("member must path-follow the nexus");
    assert!((dest.x - 50.0).abs() < 20.0 && (dest.z - 20.0).abs() < 20.0);

    // Master removal suicide is also pre-throttle: MobMemberSlavedUpdate.cpp
    // checks for a missing master and calls Object::kill before the 16-frame
    // scan gate (lines 121-128). Directly removing the master is therefore
    // enough; a dead-but-present ImmortalBody nexus is not the trigger.
    logic.destroy_object(nid).unwrap();
    logic.process_destroy_list();
    logic.update_angry_mob_member_follow();
    assert!(
        logic
            .host_object(mid)
            .is_some_and(|o| o.status.on_die_started),
        "missing master must start Object::kill semantics on the member"
    );
}

#[test]
fn countermeasures_divert_spawns_flare_objects() {
    use generals_sim::combat::countermeasures::{
        FLARE_LIFETIME_FRAMES, FLARE_TEMPLATE_NAME, VOLLEY_SIZE, try_divert_missile,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_COUNTERMEASURES;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut jet = ThingTemplate::new("AmericaJetRaptor");
    jet.add_kind_of(KindOf::Aircraft).set_health(120.0);
    logic.templates.insert("AmericaJetRaptor".into(), jet);
    let air = logic
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(0.0, 40.0, 0.0))
        .unwrap();
    {
        let (o, fixture_partition_o) = logic.host_object_and_partition_mut(air).unwrap();
        o.applied_upgrades
            .insert(UPGRADE_AMERICA_COUNTERMEASURES.to_string());
        o.status.airborne_target = true;
        o.movement.velocity = Vec3::new(20.0, 0.0, 0.0);
        o.set_orientation_with_partition_owner(0.0, fixture_partition_o);
    }
    logic.countermeasures.ensure(air);

    // Force many rolls until a divert succeeds (deterministic seed space).
    let mut diverted = false;
    let mut diverted_frame = 0u32;
    for f in 0..64u32 {
        if try_divert_missile(
            &mut logic.countermeasures,
            air,
            ObjectId(900 + f),
            f,
            true,
            &logic.logic_random,
        ) {
            diverted = true;
            diverted_frame = f;
            break;
        }
    }
    assert!(diverted, "evasion residual must succeed within seed window");
    logic.frame = diverted_frame;
    logic.flush_countermeasure_flare_spawns();
    assert!(logic.countermeasures.flares_spawned > 0);
    let flares: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.payload.countermeasure_flare)
        .collect();
    assert!(
        !flares.is_empty() && flares.len() as u32 <= VOLLEY_SIZE,
        "volley must spawn CountermeasureFlare objects, got {}",
        flares.len()
    );
    assert!(
        flares
            .iter()
            .all(|o| o.template_name == FLARE_TEMPLATE_NAME)
    );
    assert!(
        flares.iter().all(|o| {
            let p = o.get_position();
            (p.x).abs() < 0.01 && (p.z).abs() < 0.01 && (p.y - 40.0).abs() < 0.01
        }),
        "C++ launchVolley spawns at aircraft position, not a static ring"
    );
    assert!(
        flares.iter().any(|o| o.movement.velocity.length() > 1.0),
        "flares must inherit jet velocity plus volley motive"
    );
    let fid = flares[0].id;
    logic.frame = logic.frame.saturating_add(FLARE_LIFETIME_FRAMES + 2);
    logic.update_countermeasure_flare_objects();
    assert!(
        logic
            .host_object(fid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

#[test]
fn aurora_fuel_air_impact_spawns_gas_object() {
    use crate::game_logic::host_aurora_bomb::{
        AURORA_FUEL_AIR_DIVE_IMPACT_FRAMES, HostAuroraBombKind,
    };
    use crate::game_logic::host_fuel_air_gas_slow_death::{
        AIRF_AURORA_BOMB_GAS_OBJECT, FUEL_AIR_GAS_DESTRUCTION_DELAY_FRAMES,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut jet = ThingTemplate::new("AirF_AmericaJetAurora");
    jet.add_kind_of(KindOf::Aircraft).set_health(80.0);
    logic.templates.insert("AirF_AmericaJetAurora".into(), jet);
    let mut tgt = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    tgt.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tgt.add_kind_of(KindOf::Structure).set_health(2000.0);
    logic.templates.insert("GLATunnelNetwork".into(), tgt);

    let src = logic
        .create_object(
            "AirF_AmericaJetAurora",
            Team::USA,
            Vec3::new(0.0, 50.0, 0.0),
        )
        .unwrap();
    let building = logic
        .create_object("GLATunnelNetwork", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    let hp_before = logic.host_object(building).unwrap().health.current;

    let mid = logic.aurora_bombs.queue(
        HostAuroraBombKind::FuelAir,
        src,
        Team::USA,
        Vec3::new(30.0, 0.0, 0.0),
        logic.frame,
    );
    assert!(mid > 0);
    logic.frame = logic
        .frame
        .saturating_add(AURORA_FUEL_AIR_DIVE_IMPACT_FRAMES);
    let _ = logic.update_aurora_bombs();

    assert!(logic.aurora_fuel_air_gas_spawned >= 1);
    let gas = logic
        .host_objects()
        .registered_values()
        .find(|o| o.template_name == AIRF_AURORA_BOMB_GAS_OBJECT)
        .expect("AirF_AuroraBombGas");
    assert!(gas.fuel_air_gas_slow_death.is_some());
    let gid = gas.id;
    // Immediate blast should not have nuked the building before gas SlowDeath FINAL.
    let hp_mid = logic.host_object(building).unwrap().health.current;
    assert_eq!(
        hp_mid, hp_before,
        "gas path defers primary blast to SlowDeath"
    );

    // Advance gas SlowDeath phase-by-phase (one event per update residual).
    for _ in 0..(FUEL_AIR_GAS_DESTRUCTION_DELAY_FRAMES + 4) {
        logic.frame = logic.frame.saturating_add(1);
        logic.update_fuel_air_gas_slow_death().unwrap();
    }
    assert!(
        logic.fuel_air_gas_reg.final_detonations > 0 || logic.fuel_air_gas_reg.midpoint_flames > 0,
        "gas SlowDeath must tick midpoint/final residual"
    );
    assert!(
        logic
            .host_object(gid)
            .map(|o| {
                !o.is_alive()
                    || o.status.destroyed
                    || o.fuel_air_gas_slow_death
                        .as_ref()
                        .map(|d| d.is_complete())
                        .unwrap_or(false)
            })
            .unwrap_or(true),
        "gas object completes SlowDeath residual"
    );
    let _ = (building, hp_before);
}

#[test]
fn sticky_bomb_follows_moving_vehicle() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tank = ThingTemplate::new("TestTank");
    tank.set_health(500.0);
    tank.add_kind_of(KindOf::Vehicle);
    logic.templates.insert("TestTank".into(), tank);
    let tid = logic
        .create_object("TestTank", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let charge = logic
        .place_timed_demo_charge(Team::USA, glam::Vec3::ZERO, None, Some(tid), Some(300))
        .expect("charge");
    // Move target.
    if let Some((t, fixture_partition_t)) = logic.host_object_and_partition_mut(tid) {
        t.set_position_with_partition_owner(
            glam::Vec3::new(50.0, 0.0, 20.0),
            0,
            &mut Default::default(),
            fixture_partition_t,
        );
    }
    logic.update_sticky_bomb_attachments();
    let cpos = logic.objects.get(&charge).unwrap().get_position();
    assert!(
        (cpos.x - 50.0).abs() < 0.1 && (cpos.z - 20.0).abs() < 0.1,
        "charge must follow vehicle xy, got {cpos:?}"
    );
    assert!(
        cpos.y >= 8.0 - 0.1,
        "charge rides roof offset Z, y={}",
        cpos.y
    );
    assert!(logic.sticky_bomb_follow_ticks >= 1);
}

#[test]
fn burton_charges_use_retail_c4_special_objects() {
    use crate::game_logic::host_mines::{
        BURTON_MAX_REMOTE_CHARGES, BURTON_MAX_TIMED_CHARGES, BURTON_REMOTE_CHARGE_OBJECT,
        BURTON_TIMED_CHARGE_OBJECT, TANK_HUNTER_TNT_OBJECT, TIMED_C4_LIFETIME_FRAMES,
        TNT_STICKY_LIFETIME_FRAMES,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    admit_retail_remote_c4(&mut logic);
    let mut burton = logic.templates["AmericaInfantryColonelBurton"].clone();
    burton.add_kind_of(KindOf::Infantry).set_health(200.0);
    logic
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton);
    let mut th = logic.templates["ChinaInfantryTankHunter"].clone();
    th.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.templates.insert("ChinaInfantryTankHunter".into(), th);
    let mut bld = logic.templates["GLATunnelNetwork"].clone();
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    bld.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    bld.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.templates.insert("GLATunnelNetwork".into(), bld);

    let hero = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    let hunter = logic
        .create_object(
            "ChinaInfantryTankHunter",
            Team::China,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .unwrap();
    let targets: Vec<_> = (0..3)
        .map(|i| {
            logic
                .create_object(
                    "GLATunnelNetwork",
                    Team::GLA,
                    Vec3::new(50.0 + i as f32 * 20.0, 0.0, 0.0),
                )
                .unwrap()
        })
        .collect();

    let timed = logic
        .place_timed_demo_charge(
            Team::USA,
            Vec3::new(50.0, 0.0, 0.0),
            Some(hero),
            Some(targets[0]),
            None,
        )
        .expect("TimedC4");
    {
        let c = logic.host_object(timed).unwrap();
        assert_eq!(c.template_name, BURTON_TIMED_CHARGE_OBJECT);
        let md = c.mine_data.as_ref().unwrap();
        assert_eq!(md.attached_to, Some(targets[0]));
        // LifetimeUpdate.cpp:69-74 owns the timed die frame; the mine
        // scheduler keeps no duplicate residual timer.
        assert_eq!(md.detonate_at_frame, None);
        let deadline = c
            .native_lifecycle
            .as_ref()
            .and_then(|lifecycle| lifecycle.first_lifetime_deadline());
        assert_eq!(deadline, Some(logic.frame + TIMED_C4_LIFETIME_FRAMES));
    }

    let remote = logic
        .place_remote_demo_charge(
            Team::USA,
            Vec3::new(70.0, 0.0, 0.0),
            Some(hero),
            Some(targets[1]),
        )
        .expect("RemoteC4");
    assert_eq!(
        logic.host_object(remote).unwrap().template_name,
        BURTON_REMOTE_CHARGE_OBJECT
    );

    // UniqueSpecialObjectTargets: second charge on same target fails.
    assert!(
        logic
            .place_remote_demo_charge(
                Team::USA,
                Vec3::new(70.0, 0.0, 0.0),
                Some(hero),
                Some(targets[1]),
            )
            .is_none()
    );

    let tnt = logic
        .place_timed_demo_charge(
            Team::China,
            Vec3::new(90.0, 0.0, 0.0),
            Some(hunter),
            Some(targets[2]),
            None,
        )
        .expect("TNT");
    {
        let c = logic.host_object(tnt).unwrap();
        assert_eq!(c.template_name, TANK_HUNTER_TNT_OBJECT);
        let md = c.mine_data.as_ref().unwrap();
        assert_eq!(md.detonate_at_frame, None);
        let deadline = c
            .native_lifecycle
            .as_ref()
            .and_then(|lifecycle| lifecycle.first_lifetime_deadline());
        assert_eq!(
            deadline,
            Some(logic.frame + TNT_STICKY_LIFETIME_FRAMES)
        );
    }

    // MaxSpecialObjects remote = 8.
    let mut planted = 1u32; // already one remote
    for i in 0..20 {
        let tid = logic
            .create_object(
                "GLATunnelNetwork",
                Team::GLA,
                Vec3::new(200.0 + i as f32, 0.0, 0.0),
            )
            .unwrap();
        if logic
            .place_remote_demo_charge(
                Team::USA,
                Vec3::new(200.0 + i as f32, 0.0, 0.0),
                Some(hero),
                Some(tid),
            )
            .is_some()
        {
            planted += 1;
        }
    }
    assert_eq!(planted, BURTON_MAX_REMOTE_CHARGES);

    // Owner dies → remote charges cleaned; timed persists.
    if let Some(o) = logic.objects.get_mut(&hero) {
        // Wave 752: under damage authority, do not zero host HP mid-frame
        // (dual with GW HP writeback). Project lethal via damage log + flags.
        {
            o.health.current = 0.0;
        }
        o.status.destroyed = true;
        o.status.effectively_dead = true;
    }
    logic.cleanup_remote_charges_when_owner_dies();
    assert!(
        logic
            .host_object(remote)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
    assert!(logic.host_object(timed).unwrap().is_alive());
    let _ = BURTON_MAX_TIMED_CHARGES;
}

/// C++ SpecialAbilityUpdate.cpp:1610-1647 + StickyBombUpdate.cpp:76-135:
/// newObject on the planter's team, bomber pose + XP sink, then
/// initStickyBomb — an exact KINDOF_IMMOBILE target puts the charge at the
/// bomber's feet (XZ snapped to terrain); generic ProducerID holds the
/// TARGET while the mine bond holds the planter.
#[test]
fn authored_remote_charge_anchors_at_planter_for_immobile_target() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team};

    let mut world = GameLogic::new();
    admit_retail_remote_c4(&mut world);
    world.add_player(Player::new(0, Team::USA, "usa", true));
    world.add_player(Player::new(1, Team::GLA, "gla", true));
    // The retail roster fixture authors GLATunnelNetwork as STRUCTURE only;
    // the remote-charge branch keys on exact KINDOF_IMMOBILE.
    world
        .templates
        .get_mut("GLATunnelNetwork")
        .expect("fixture tunnel template")
        .add_kind_of(KindOf::Immobile);

    let planter = world
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(5.0, 15.0, 7.0),
        )
        .expect("burton");
    {
        let (burton, partition) = world.host_object_and_partition_mut(planter).unwrap();
        burton.set_orientation_with_partition_owner(0.75, partition);
    }
    let target = world
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            Vec3::new(50.0, 0.0, 55.0),
        )
        .expect("tunnel");

    let charge = world
        .place_remote_demo_charge(
            Team::USA,
            Vec3::new(50.0, 0.0, 55.0),
            Some(planter),
            Some(target),
        )
        .expect("authored RemoteC4Charge");
    {
        let placed = world.host_object(charge).unwrap();
        // Immobile target: bomber XZ snapped to the fixture's flat terrain.
        assert_eq!(placed.get_position(), Vec3::new(5.0, 0.0, 7.0));
        assert_eq!(placed.get_orientation(), 0.75, "same yaw as the bomber");
        // StickyBombUpdate.cpp:76-135 stores the TARGET in generic
        // ProducerID; the planter bond lives in mine_data.
        assert_eq!(placed.producer_id, Some(target));
        assert_eq!(placed.remote_charge_planter(), Some(planter));
        // Authored charges are not synthetic mine pads: no weapon strip,
        // no invented stealth grant, no NO_ATTACK_FROM_AI flag.
        assert!(
            !placed.has_object_status_bit("NO_ATTACK_FROM_AI"),
            "authored placement must not add the synthetic mine flag"
        );
    }
    // initStickyBomb queues the authored StickyBombCreated at the final pose.
    let final_pos = world.host_object(charge).unwrap().get_position();
    assert!(
        world.queued_audio_events.iter().any(|event| {
            event.event_type == "ColonelBurtonSetDemoCharge"
                && event.position == Some(final_pos)
        }),
        "authored StickyBombCreated at the final pose: {:?}",
        world.queued_audio_events
    );
}

#[test]
fn sticky_bomb_destroyed_when_target_dies() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    admit_retail_remote_c4(&mut logic);
    let mut tank = logic.templates["TestTank"].clone();
    tank.set_health(100.0);
    tank.add_kind_of(KindOf::Vehicle);
    logic.templates.insert("TestTank".into(), tank);
    let tid = logic
        .create_object("TestTank", Team::GLA, glam::Vec3::ZERO)
        .unwrap();
    let charge = logic
        .place_remote_demo_charge(Team::USA, glam::Vec3::ZERO, None, Some(tid))
        .expect("charge");
    logic.destroy_object(tid).unwrap();
    // Ensure target is gone/dead for sticky check.
    if let Some(t) = logic.objects.get_mut(&tid) {
        t.status.effectively_dead = true;
        t.health.current = 0.0;
    }
    logic.update_sticky_bomb_attachments();
    let charge_alive = logic
        .objects
        .get(&charge)
        .map(|o| o.is_alive())
        .unwrap_or(false);
    assert!(
        !charge_alive || logic.sticky_bomb_target_deaths >= 1,
        "charge must die with target"
    );
}

#[test]
fn plant_timed_demo_charge_command_plants_after_reach() {
    let mut game_logic = GameLogic::new();
    admit_retail_remote_c4(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    ensure_test_structure_template(&mut game_logic);
    // SpecialAbilityUpdate needs both its authored timing and the matching
    // SpecialAbility power module. A bare TestTank is not Colonel Burton.
    let mut burton = game_logic.templates["AmericaInfantryColonelBurton"].clone();
    burton.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::Hero)
        .set_health(200.0);
    burton.charge_plant_abilities.push(crate::game_logic::ChargePlantAbilityMetadata {
        special_power_template: "SpecialAbilityColonelBurtonTimedCharges".into(),
        unpack_time_ms: 5_500,
        pack_time_ms: 0,
        pack_unpack_variation_factor: 0.0,
        flee_range_after_completion: 100.0,
        flip_object_after_unpacking: true,
        flip_object_after_packing: false,
        ..Default::default()
    });
    burton.special_power_modules.push(crate::game_logic::SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("TimedCharges".into()),
        module_kind: crate::game_logic::SpecialPowerModuleKind::SpecialAbility,
        special_power_template: "SpecialAbilityColonelBurtonTimedCharges".into(),
        special_power_template_id: 1,
        command_power: Some(crate::command_system::SpecialPowerType::BurtonTimedCharges),
        reload_time_frames: 0,
        required_science: None,
        public_timer: false,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: true,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    game_logic.templates.insert("AmericaInfantryColonelBurton".into(), burton);

    let burton_id = game_logic
        .create_object("AmericaInfantryColonelBurton", Team::USA, Vec3::new(180.0, 0.0, 0.0))
        .expect("burton should be created");
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building should be created");
    // NeedToFace schedules a locomotor goal; AI updates alone cannot rotate
    // an object. Supply a real ground locomotor and tick the movement owner.
    crate::fixture_content::locomote(
        game_logic.host_object_mut(burton_id).unwrap(),
        &["Surfaces = GROUND", "Speed = 30", "Acceleration = 100", "TurnRate = 180"],
    );

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::PlantTimedDemoCharge { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![burton_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // Not planted while out of range.
    assert_eq!(game_logic.mine_residual_places(), 0);
    assert_eq!(game_logic.hero_abilities().timed_charges_planted, 0);

    {
        let ai_entry_frame = game_logic.frame;
        let (burton, fixture_partition_burton) = game_logic
            .host_object_and_partition_mut(burton_id)
            .expect("burton should exist");
        burton.set_position_with_partition_owner(
            Vec3::new(2.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_burton,
        );
        burton.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        burton.target = Some(target_id);
    }
    // C++ NeedToFace precedes Unpack; facing consumes a variable number of
    // ticks at the unit's turn rate — drive to the plant with bounded ticks.
    for _ in 0..1200 {
        game_logic.frame = game_logic.frame.saturating_add(1);
        game_logic
            .update_ai(&[burton_id, target_id], LOGIC_FRAME_TIMESTEP)
            .expect("receiving AI operation succeeds");
        game_logic.update_movement_for_test(&[burton_id, target_id], LOGIC_FRAME_TIMESTEP);
        if game_logic.mine_residual_places() >= 1 {
            break;
        }
    }

    assert!(
        game_logic.mine_residual_places() >= 1,
        "timed charge must be placed on contact"
    );
    assert!(
        game_logic.hero_abilities().timed_charges_planted >= 1,
        "timed charge plant counter must increment"
    );

    let charge_count = game_logic
        .host_objects()
        .registered_values()
        .filter(|o| {
            o.mine_data
                .as_ref()
                .map(|d| {
                    d.kind == crate::game_logic::host_mines::HostMineKind::TimedDemoCharge
                        && d.is_active()
                        && d.attached_to == Some(target_id)
                })
                .unwrap_or(false)
        })
        .count();
    assert!(
        charge_count >= 1,
        "sticky timed charge must attach to target"
    );
}

#[test]
fn remote_charge_requires_receiving_sticky_object() {
    let mut world = GameLogic::new();
    assert!(world.place_remote_demo_charge(Team::USA, Vec3::ZERO, None, None).is_none());
    assert_eq!(world.mine_residual_places(), 0);
    assert!(!world.templates.contains_key("RemoteC4Charge"));
}

#[cfg(feature = "game_client")]
#[test]
fn slow_death_final_fx_precedes_final_weapon_fx_and_damage() {
    use game_engine::common::ini::INI;
    let mut world = GameLogic::new();
    let catalog = world.with_own_services(|| {
        INI::new().with_inline_source(
            "FXList FX_SlowFinalOrder\n Sound\n Name = SlowFinalCue\n End\nEnd\nFXList FX_SlowWeaponOrder\n Sound\n Name = SlowWeaponCue\n End\nEnd\n",
            |ini| ini.parse_current_file(),
        ).expect("authored FXList content");
        let mut catalog = game_client::fx_list::FXListStore::new();
        for name in ["FX_SlowFinalOrder", "FX_SlowWeaponOrder"] {
            let definition = game_engine::common::ini::ini_fx_list::get_fx_list_store()
                .find_fx_list(name).expect("authored FXList").clone();
            catalog.add_fx_list(name.into(), game_client::fx_list::FXList::from_definition(&definition));
        }
        catalog
    });
    world.admit_fx_catalog(catalog);
    let mut weapons = std::collections::HashMap::new();
    crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
        &mut weapons,
        "Weapon SlowFinalWeapon\n PrimaryDamage = 200\n PrimaryDamageRadius = 25\n DamageType = EXPLOSION\n DeathType = EXPLODED\n WeaponSpeed = 99999\n ProjectileObject = NONE\n RadiusDamageAffects = SELF ALLIES ENEMIES NEUTRALS\n FireFX = FX_SlowWeaponOrder\nEnd\n",
        crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
    );
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "slow-final-order.ini".into(),
        "Object SlowFinalSource\n KindOf = VEHICLE\n Body = ActiveBody Body\n MaxHealth = 1\n InitialHealth = 1\n End\n Behavior = SlowDeathBehavior Slow\n DestructionDelay = 1\n FX = FINAL FX_SlowFinalOrder\n Weapon = FINAL SlowFinalWeapon\n End\nEnd\nObject SlowFinalVictim\n KindOf = VEHICLE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n".into(),
    )]).unwrap();
    world.admit_receiving_module_content_with_weapons(content, Some(generals_sim::weapon::WeaponCatalog::from_named_definitions(weapons).unwrap())).unwrap();
    world.add_player(Player::new(0, Team::USA, "SlowDeathOwner", true));
    let source = world.create_object_for_player("SlowFinalSource", 0, Vec3::new(80.0, 0.0, 80.0)).unwrap();
    let victim = world.create_object_for_player("SlowFinalVictim", 0, Vec3::new(85.0, 0.0, 80.0)).unwrap();
    {
        let shroud = world.world_services.shroud();
        let mut shroud = shroud.lock().unwrap();
        shroud.init_shroud_grid(400.0, 400.0);
        // FINAL uses doFXObj while Weapon::privateFireWeapon uses doFXPos;
        // the latter needs the terrain cell visible, not just an object override.
        let center = glam::Vec3::new(80.0, 80.0, 0.0);
        shroud.do_shroud_reveal(&center, 100.0, 1);
        assert_eq!(shroud.get_shroud_state(0, &center), generals_sim::shroud::ShroudState::Visible);
        shroud.set_host_object_shroud_status(0, source.0, generals_sim::object::ObjectShroudStatus::Clear);
    }
    world.apply_owned_kill(source, crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal).unwrap();
    assert_eq!(world.host_object(victim).unwrap().health.current, 100.0);
    let mut audio = crate::game_logic::containment_audio_test_support::manager(&["SlowFinalCue", "SlowWeaponCue"]);
    world.frame += 1;
    world.update_ai_with_effects(&[source], LOGIC_FRAME_TIMESTEP,
        &mut crate::game_logic::ScriptPresentationEffects {
            audio: Some(&mut audio),
            ..Default::default()
        }).expect("authored slow-death final phase");
    let events: Vec<_> = audio.pending_play_events().map(|event| event.get_event_name()).collect();
    assert_eq!(events, ["SlowFinalCue", "SlowWeaponCue"]);
    assert!(world.host_object(victim).is_none_or(|object| !object.is_alive()),
        "the final weapon must apply its real lethal damage");
}

#[test]
fn plant_and_detonate_remote_demo_charge_residual() {
    let mut game_logic = GameLogic::new();
    admit_retail_remote_c4(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    ensure_test_structure_template(&mut game_logic);
    ensure_test_infantry_template(&mut game_logic);
    // SpecialAbilityUpdate needs both its authored timing and the matching
    // SpecialAbility power module. A bare TestTank is not Colonel Burton.
    let mut burton = game_logic.templates["AmericaInfantryColonelBurton"].clone();
    burton.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::Hero)
        .set_health(200.0);
    burton.charge_plant_abilities.push(crate::game_logic::ChargePlantAbilityMetadata {
        special_power_template: "SpecialAbilityColonelBurtonRemoteCharges".into(),
        unpack_time_ms: 5_500,
        pack_time_ms: 0,
        pack_unpack_variation_factor: 0.0,
        flee_range_after_completion: 100.0,
        flip_object_after_unpacking: true,
        flip_object_after_packing: false,
        ..Default::default()
    });
    burton.special_power_modules.push(crate::game_logic::SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("RemoteCharges".into()),
        module_kind: crate::game_logic::SpecialPowerModuleKind::SpecialAbility,
        special_power_template: "SpecialAbilityColonelBurtonRemoteCharges".into(),
        special_power_template_id: 1,
        command_power: Some(crate::command_system::SpecialPowerType::BurtonRemoteCharges),
        reload_time_frames: 0,
        required_science: None,
        public_timer: false,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: true,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    game_logic.templates.insert("AmericaInfantryColonelBurton".into(), burton);

    let burton_id = game_logic
        .create_object("AmericaInfantryColonelBurton", Team::USA, Vec3::new(180.0, 0.0, 0.0))
        .expect("burton should be created");
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building should be created");
    let enemy_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("enemy near charge");
    // NeedToFace schedules a locomotor goal; AI updates alone cannot rotate
    // an object. Supply a real ground locomotor and tick the movement owner.
    crate::fixture_content::locomote(
        game_logic.host_object_mut(burton_id).unwrap(),
        &["Surfaces = GROUND", "Speed = 30", "Acceleration = 100", "TurnRate = 180"],
    );

    let enemy_hp_before = game_logic
        .host_object(enemy_id)
        .map(|o| o.health.current)
        .unwrap_or(0.0);

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::PlantRemoteDemoCharge { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![burton_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(game_logic.mine_residual_places(), 0);
    assert_eq!(game_logic.hero_abilities().remote_charges_planted, 0);

    {
        let ai_entry_frame = game_logic.frame;
        let (burton, fixture_partition_burton) = game_logic
            .host_object_and_partition_mut(burton_id)
            .expect("burton should exist");
        burton.set_position_with_partition_owner(
            Vec3::new(2.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_burton,
        );
        burton.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        burton.target = Some(target_id);
    }
    // C++ NeedToFace precedes Unpack; facing consumes a variable number of
    // ticks at the unit's turn rate — drive to the plant with bounded ticks.
    for _ in 0..1200 {
        game_logic.frame = game_logic.frame.saturating_add(1);
        game_logic
            .update_ai(&[burton_id, target_id, enemy_id], LOGIC_FRAME_TIMESTEP)
            .expect("receiving AI operation succeeds");
        game_logic.update_movement_for_test(&[burton_id, target_id, enemy_id], LOGIC_FRAME_TIMESTEP);
        if game_logic.mine_residual_places() >= 1 {
            break;
        }
    }

    assert!(
        game_logic.mine_residual_places() >= 1,
        "remote charge must be placed on contact"
    );
    assert!(
        game_logic.hero_abilities().remote_charges_planted >= 1,
        "remote charge plant counter must increment"
    );

    let charge_id = game_logic
        .host_objects()
        .registered()
        .find_map(|(id, o)| {
            o.mine_data.as_ref().and_then(|d| {
                if d.kind == crate::game_logic::host_mines::HostMineKind::RemoteDemoCharge
                    && d.is_active()
                    && d.attached_to == Some(target_id)
                    && d.producer_id == Some(burton_id)
                    && d.detonate_at_frame.is_none()
                {
                    Some(*id)
                } else {
                    None
                }
            })
        })
        .expect("sticky remote charge must attach without auto-timer");

    // Reuse all object IDs in another world. A remote trigger must only see
    // the receiving world's objects, including its producer and sticky list.
    let mut other = GameLogic::new();
    admit_retail_remote_c4(&mut other);
    ensure_test_player_for_team(&mut other, Team::USA);
    ensure_test_player_for_team(&mut other, Team::GLA);
    let source = &game_logic.templates["AmericaInfantryColonelBurton"];
    let receiver = other.templates.get_mut("AmericaInfantryColonelBurton").unwrap();
    receiver.charge_plant_abilities = source.charge_plant_abilities.clone();
    receiver.special_power_modules = source.special_power_modules.clone();
    ensure_test_structure_template(&mut other);
    ensure_test_infantry_template(&mut other);
    let other_burton = other.create_object("AmericaInfantryColonelBurton", Team::USA, Vec3::new(180.0, 0.0, 0.0)).unwrap();
    let other_target = other.create_object("TestBuilding", Team::GLA, Vec3::ZERO).unwrap();
    let other_enemy = other.create_object("TestInfantry", Team::GLA, Vec3::new(5.0, 0.0, 0.0)).unwrap();
    crate::fixture_content::locomote(
        other.host_object_mut(other_burton).unwrap(),
        &["Surfaces = GROUND", "Speed = 30", "Acceleration = 100", "TurnRate = 180"],
    );
    other.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::PlantRemoteDemoCharge { target_id: other_target },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![other_burton],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    other.process_commands();
    {
        let frame = other.frame;
        let (unit, partition) = other.host_object_and_partition_mut(other_burton).unwrap();
        unit.set_position_with_partition_owner(Vec3::new(2.0, 0.0, 0.0), 0, &mut Default::default(), partition);
        unit.set_ai_state(AIState::SpecialAbility, frame, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        unit.target = Some(other_target);
    }
    for _ in 0..1200 {
        other.frame = other.frame.saturating_add(1);
        other.update_ai(&[other_burton, other_target, other_enemy], LOGIC_FRAME_TIMESTEP).expect("receiving AI operation succeeds");
        other.update_movement_for_test(&[other_burton, other_target, other_enemy], LOGIC_FRAME_TIMESTEP);
        if other.mine_residual_places() != 0 {
            break;
        }
    }
    let other_charge = other.host_objects().registered().find_map(|(id, object)| {
        object.mine_data.as_ref().filter(|mine| {
            mine.kind == crate::game_logic::host_mines::HostMineKind::RemoteDemoCharge
                && mine.is_active()
                && mine.producer_id == Some(other_burton)
                && mine.attached_to == Some(other_target)
        }).map(|_| *id)
    }).expect("second world plants its own remote charge");
    assert_eq!((other_burton, other_target, other_enemy, other_charge), (burton_id, target_id, enemy_id, charge_id));
    let other_enemy_hp = other.host_object(other_enemy).unwrap().health.current;

    // Advance many frames — remote charge must NOT auto-detonate.
    for _ in 0..400 {
        game_logic.update_mines_and_demo_traps().unwrap();
        game_logic.frame = game_logic.frame.saturating_add(1);
    }
    assert!(
        game_logic
            .host_object(charge_id)
            .and_then(|o| o.mine_data.as_ref())
            .map(|d| d.is_active())
            .unwrap_or(false),
        "remote charge must remain live without DetonateRemoteDemoCharges"
    );
    assert_eq!(
        game_logic.mine_residual_timed_detonations(),
        0,
        "remote charge must not use timed detonation path"
    );

    // Detonate via command residual.
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DetonateRemoteDemoCharges,
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![burton_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        game_logic.hero_abilities().remote_charges_planted >= 1
            && game_logic.hero_abilities().remote_charges_detonated >= 1,
        "remote charge plant/detonate counters must increment"
    );
    assert!(
        game_logic.mine_residual_manual_detonations() >= 1,
        "remote detonate uses manual detonation residual counter"
    );

    assert_eq!(game_logic.host_object(enemy_id).unwrap().health.current, enemy_hp_before,
        "the authored one-frame SlowDeath must not fire on the detonation command");
    game_logic.frame += 1;
    game_logic.update_ai(&[charge_id], LOGIC_FRAME_TIMESTEP).expect("charge death update");
    assert!(game_logic.host_object(enemy_id).is_none_or(|enemy| !enemy.is_alive()),
        "BurtonC4ChargeWeapon primary blast must kill the 80-health infantry");
    assert!(game_logic.host_object(target_id).is_none_or(|target| !target.is_alive()),
        "the 2000-damage primary blast must kill the 1200-health target");
    assert!(other.host_object(other_charge).unwrap().mine_data.as_ref().unwrap().is_active());
    assert_eq!(other.host_object(other_enemy).unwrap().health.current, other_enemy_hp);
    assert_eq!(other.mine_residual_manual_detonations(), 0);
    other.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DetonateRemoteDemoCharges,
        player_id: 0,
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![other_burton],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    other.process_commands();
    assert_eq!(other.mine_residual_manual_detonations(), 1);
    other.frame += 1;
    other.update_ai(&[other_charge], LOGIC_FRAME_TIMESTEP).expect("other charge death update");
    assert!(other.host_object(other_enemy).is_none_or(|enemy| !enemy.is_alive()));
    assert!(other.host_object(other_target).is_none_or(|target| !target.is_alive()));
}

#[test]
fn command_center_radar_residual_enables_player_has_radar() {
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_command_center_template(&mut game_logic);
    // Radar comes only from an authored RadarUpgrade (RadarUpgrade.cpp:72-96),
    // granted at creation by GrantUpgradeCreate like AmericaCommandCenter.
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut game_logic,
        "Upgrade_TestCommandCenterRadar",
        "OBJECT",
        0,
        1,
    );
    {
        let template = game_logic.templates.get_mut("TestCommandCenter").unwrap();
        template.radar_upgrade_rules =
            Some(vec![crate::game_logic::host_radar::RadarUpgradeRules {
                triggered_by: vec!["Upgrade_TestCommandCenterRadar".into()],
                conflicts_with: vec![],
                removes_upgrades: vec![],
                fx_list: None,
                requires_all: false,
                disable_proof: false,
                valid: true,
            }]);
        template.grant_upgrade_creates = vec![crate::game_logic::GrantUpgradeCreateMetadata {
            upgrade_name: "Upgrade_TestCommandCenterRadar".into(),
            exempt_under_construction: true,
        }];
    }

    // Before CC: no radar.
    game_logic.update_player_radar();
    let before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.has_radar())
        .unwrap_or(true);
    assert!(!before, "player must not have radar without CommandCenter");
    assert_eq!(game_logic.host_radar().online_transitions, 0);
    assert!(!game_logic.host_radar().any_player_online);

    let cc_id = game_logic
        .create_object("TestCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");
    if let Some((obj, health_events)) = game_logic.host_object_and_health_events_mut(cc_id) {
        obj.set_status_under_construction(false);
        obj.construction_percent = 1.0;
    }

    game_logic.update_player_radar();
    let after = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| (p.has_radar(), p.radar_count))
        .expect("player");
    assert!(
        after.0,
        "player radar state must become true when CC present"
    );
    assert!(after.1 >= 1, "radar_count must reflect CC provider");
    assert_eq!(
        game_logic.host_radar().online_transitions,
        1,
        "radar online transition must be recorded"
    );
    assert!(game_logic.host_radar().any_player_online);
    assert!(
        game_logic.host_radar().max_provider_count >= 1,
        "provider count must be recorded"
    );

    // UI: forced off + script radar not hidden + local has_radar → radar online.
    game_logic.radar_forced = false;
    game_logic.radar_enabled = true;
    let ui = game_logic.update_ui_state(0);
    assert!(
        ui.radar_enabled,
        "minimap/radar UI online when local player has CC radar"
    );

    // Destroy CC → the Object leaves the world, so RadarUpgrade::onDelete
    // removes its radar from the Player.
    game_logic.destroy_object(cc_id).expect("destroy command center");
    game_logic.update_player_radar();
    let offline = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.has_radar())
        .unwrap_or(true);
    assert!(!offline, "radar offline when CC destroyed");
    assert_eq!(game_logic.host_radar().offline_transitions, 1);
    let ui_off = game_logic.update_ui_state(0);
    assert!(
        !ui_off.radar_enabled,
        "minimap/radar UI offline without provider (unless forced)"
    );
}

#[test]
fn radar_van_residual_enables_player_has_radar() {
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

    // C++ radar comes only from an authored RadarUpgrade (RadarUpgrade.cpp).
    crate::fixture_content::admit_fixture_objects(
        &mut game_logic,
        &[crate::fixture_content::FixtureObject::new("TestRadarVan")
            .kind_of("VEHICLE SELECTABLE")
            .health(300.0)
            .build_cost(500)
            .radar_provider()],
    );

    let van_id = game_logic
        .create_object_for_player("TestRadarVan", 2, Vec3::new(10.0, 0.0, 0.0))
        .expect("radar van");
    if let Some(obj) = game_logic.host_object_mut(van_id) {
        obj.set_status_under_construction(false);
        obj.construction_percent = 1.0;
    }

    game_logic.update_player_radar();
    assert!(
        game_logic
            .get_player_mut_by_team(Team::GLA)
            .map(|p| p.has_radar())
            .unwrap_or(false),
        "RadarVan residual must enable player has_radar"
    );
    assert!(game_logic.host_radar().online_transitions >= 1);
}

#[test]
fn fake_command_center_does_not_grant_radar() {
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

    if !game_logic.templates.contains_key("FakeGLACommandCenter") {
        let mut t = ThingTemplate::new("FakeGLACommandCenter");
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::CommandCenter)
            .add_kind_of(KindOf::Selectable)
            .set_health(500.0);
        game_logic
            .templates
            .insert("FakeGLACommandCenter".to_string(), t);
    }

    let fake_id = game_logic
        .create_object("FakeGLACommandCenter", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("fake cc");
    if let Some(obj) = game_logic.host_object_mut(fake_id) {
        obj.set_status_under_construction(false);
        obj.construction_percent = 1.0;
    }

    game_logic.update_player_radar();
    assert!(
        !game_logic
            .get_player_mut_by_team(Team::GLA)
            .map(|p| p.has_radar())
            .unwrap_or(true),
        "Fake CC must not enable radar residual"
    );
}

#[test]
fn black_market_residual_deposits_cash_on_interval() {
    use crate::game_logic::host_black_market::{
        BLACK_MARKET_DEPOSIT_AMOUNT, BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES,
    };
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

    if !game_logic.templates.contains_key("TestBlackMarket") {
        let mut t = ThingTemplate::new("TestBlackMarket");
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSBlackMarket)
            .add_kind_of(KindOf::Selectable)
            .set_health(1000.0)
            .set_cost(2000, 0);
        game_logic
            .templates
            .insert("TestBlackMarket".to_string(), t);
    }

    let market_id = game_logic
        .create_object("TestBlackMarket", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("black market");
    // Ensure constructed residual (create_object may leave under-construction off for tests).
    if let Some(obj) = game_logic.host_object_mut(market_id) {
        obj.set_status_under_construction(false);
    }

    let cash_before = game_logic
        .get_player_mut_by_team(Team::GLA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    // First schedule is current_frame + interval on first observe.
    game_logic.frame = 0;
    game_logic.update_black_market_deposits();
    assert_eq!(game_logic.black_markets().deposits, 0);
    let mid = game_logic
        .get_player_mut_by_team(Team::GLA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(mid, cash_before, "no deposit before interval");

    game_logic.frame = BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES;
    game_logic.update_black_market_deposits();

    let cash_after = game_logic
        .get_player_mut_by_team(Team::GLA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_after,
        cash_before.saturating_add(BLACK_MARKET_DEPOSIT_AMOUNT),
        "black market must deposit residual ${BLACK_MARKET_DEPOSIT_AMOUNT}"
    );
    assert_eq!(game_logic.black_markets().deposits, 1);
    assert_eq!(
        game_logic.black_markets().cash_total,
        BLACK_MARKET_DEPOSIT_AMOUNT
    );
    // AutoDeposit floating cash text residual (GUI:AddCash @ +Z10).
    assert!(
        game_logic.black_markets().floating_texts_total >= 1,
        "black market deposit must spawn floating cash text residual"
    );
    let bm_ft = game_logic
        .black_markets()
        .floating_texts
        .last()
        .expect("black market floating text");
    assert_eq!(bm_ft.amount, BLACK_MARKET_DEPOSIT_AMOUNT);
    assert_eq!(bm_ft.text_key, "GUI:AddCash");
    assert_eq!(bm_ft.color_rgba.3, 230);
    assert!((bm_ft.position.y - 10.0).abs() < 0.01);

    // Second interval deposit.
    game_logic.frame = BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES * 2;
    game_logic.update_black_market_deposits();
    assert_eq!(game_logic.black_markets().deposits, 2);
    assert_eq!(
        game_logic.black_markets().cash_total,
        BLACK_MARKET_DEPOSIT_AMOUNT * 2
    );

    // Fake black market residual-skip.
    if !game_logic.templates.contains_key("FakeGLABlackMarket") {
        let mut t = ThingTemplate::new("FakeGLABlackMarket");
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSBlackMarket)
            .set_health(500.0);
        game_logic
            .templates
            .insert("FakeGLABlackMarket".to_string(), t);
    }
    let fake_id = game_logic
        .create_object("FakeGLABlackMarket", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("fake market");
    if let Some(obj) = game_logic.host_object_mut(fake_id) {
        obj.set_status_under_construction(false);
    }
    let deposits_before_fake = game_logic.black_markets().deposits;
    game_logic.frame = BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES * 3;
    game_logic.update_black_market_deposits();
    // Real market deposits again; fake must not add an extra deposit beyond real's schedule.
    // Real market was due at frame 180 as well → deposits becomes 3.
    assert_eq!(
        game_logic.black_markets().deposits,
        deposits_before_fake + 1,
        "fake black market must not deposit cash"
    );
}

#[test]
fn oil_derrick_residual_deposits_cash_on_interval() {
    use crate::game_logic::host_oil_derrick::{
        OIL_DERRICK_DEPOSIT_AMOUNT, OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES,
        OIL_DERRICK_INITIAL_CAPTURE_BONUS, OIL_DERRICK_SUPPLY_LINES_BOOST,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    // Distinct player color for floating text residual honesty.
    if let Some(p) = game_logic.get_player_mut_by_team(Team::USA) {
        p.color_rgb = (0, 120, 255);
    }

    if !game_logic.templates.contains_key("TestOilDerrick") {
        let mut t = ThingTemplate::new("TestOilDerrick");
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(2000.0)
            .set_cost(0, 0);
        game_logic.templates.insert("TestOilDerrick".to_string(), t);
    }

    // Spawn neutral (map residual), then capture to USA.
    let derrick_id = game_logic
        .create_object("TestOilDerrick", Team::Neutral, Vec3::new(0.0, 0.0, 0.0))
        .expect("oil derrick");
    if let Some(obj) = game_logic.host_object_mut(derrick_id) {
        obj.set_status_under_construction(false);
    }

    let cash_before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    // Neutral residual-skip.
    game_logic.frame = 0;
    game_logic.update_oil_derrick_deposits();
    assert_eq!(game_logic.oil_derricks().deposits(), 0);
    assert_eq!(game_logic.oil_derricks().capture_bonuses(), 0);
    let mid = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(mid, cash_before, "neutral derrick must not deposit");

    // Capture residual: flip team to USA → InitialCaptureBonus.
    if let Some((obj, ownership_events, fixture_partition_obj)) =
        game_logic.host_object_ownership_partition_mut(derrick_id)
    {
        // C++ capture changes the controlling Player (Player id 0 is USA here).
        obj.set_team_and_owner_with_partition_owner(
            Team::USA,
            Some(0),
            ownership_events,
            fixture_partition_obj,
        );
    }
    game_logic.frame = 0;
    game_logic.update_oil_derrick_deposits();
    let after_capture = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        after_capture,
        cash_before.saturating_add(OIL_DERRICK_INITIAL_CAPTURE_BONUS),
        "capture must award residual ${OIL_DERRICK_INITIAL_CAPTURE_BONUS}"
    );
    assert!(
        game_logic.oil_derricks().capture_bonuses() == 1,
        "oil derrick capture bonus counter"
    );
    // Capture bonus floating text residual.
    assert!(
        game_logic.oil_derricks().floating_texts_total() > 0,
        "capture bonus must spawn floating cash text residual"
    );
    let capture_ft = game_logic
        .oil_derricks()
        .floating_texts
        .iter()
        .find(|t| t.is_capture_bonus)
        .expect("capture floating text");
    assert_eq!(capture_ft.amount, OIL_DERRICK_INITIAL_CAPTURE_BONUS);
    assert_eq!(capture_ft.text_key, "GUI:AddCash");
    assert_eq!(capture_ft.color_rgba, (0, 120, 255, 230));
    assert!((capture_ft.position.y - 10.0).abs() < 0.01);
    // Periodic deposit not yet due (rescheduled after capture).
    assert_eq!(game_logic.oil_derricks().deposits(), 0);

    // Second capture-bonus call residual-skip.
    game_logic.update_oil_derrick_deposits();
    let after_dup = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(after_dup, after_capture, "capture bonus once only");

    // Periodic deposit after interval.
    game_logic.frame = OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES;
    game_logic.update_oil_derrick_deposits();
    let after_deposit = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        after_deposit,
        after_capture.saturating_add(OIL_DERRICK_DEPOSIT_AMOUNT),
        "oil derrick must deposit residual ${OIL_DERRICK_DEPOSIT_AMOUNT}"
    );
    assert!(
        game_logic.oil_derricks().deposits() >= 1,
        "oil derrick deposit counter"
    );
    assert_eq!(game_logic.oil_derricks().deposits, 1);
    assert_eq!(
        game_logic.oil_derrick_residual_cash_total(),
        OIL_DERRICK_DEPOSIT_AMOUNT
    );
    assert_eq!(
        game_logic.oil_derrick_capture_bonus_cash_total(),
        OIL_DERRICK_INITIAL_CAPTURE_BONUS
    );
    assert_eq!(game_logic.oil_derrick_supply_lines_boost_cash_total(), 0);

    // Second interval.
    game_logic.frame = OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES * 2;
    game_logic.update_oil_derrick_deposits();
    assert_eq!(game_logic.oil_derricks().deposits, 2);
    assert_eq!(
        game_logic.oil_derrick_residual_cash_total(),
        OIL_DERRICK_DEPOSIT_AMOUNT * 2
    );

    // SupplyLines UpgradedBoost residual: +20 per deposit.
    if let Some(p) = game_logic.get_player_mut_by_team(Team::USA) {
        p.unlock_science(UPGRADE_AMERICA_SUPPLY_LINES);
    }
    game_logic.frame = OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES * 3;
    game_logic.update_oil_derrick_deposits();
    assert_eq!(game_logic.oil_derricks().deposits, 3);
    assert_eq!(
        game_logic.oil_derrick_residual_cash_total(),
        OIL_DERRICK_DEPOSIT_AMOUNT * 2
            + OIL_DERRICK_DEPOSIT_AMOUNT
            + OIL_DERRICK_SUPPLY_LINES_BOOST
    );
    assert_eq!(
        game_logic.oil_derrick_supply_lines_boost_cash_total(),
        OIL_DERRICK_SUPPLY_LINES_BOOST
    );
    assert!(game_logic.oil_derrick_supply_lines_boost_cash_total() > 0);
    let deposit_ft = game_logic
        .oil_derricks()
        .floating_texts
        .iter()
        .rev()
        .find(|t| !t.is_capture_bonus)
        .expect("deposit floating text");
    assert_eq!(
        deposit_ft.amount,
        OIL_DERRICK_DEPOSIT_AMOUNT + OIL_DERRICK_SUPPLY_LINES_BOOST
    );
    assert_eq!(deposit_ft.text, "+$220");
}

#[test]
fn supply_drop_zone_residual_credits_cash_on_interval() {
    use crate::game_logic::host_deliver_payload::{
        CARGO_PLANE_APPROACH_DELAY_FRAMES, CARGO_PLANE_DOOR_DELAY_FRAMES,
        CARGO_PLANE_PREFERRED_HEIGHT, HostCargoPlaneFlightPhase, HostDeliverPayloadKind,
        SUPPLY_DROP_DROP_DELAY_FRAMES, SUPPLY_DROP_PAYLOAD_COUNT,
        SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE,
    };
    use crate::game_logic::host_supply_drop_zone::{
        SUPPLY_DROP_ZONE_DROP_CASH, SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES,
        SUPPLY_DROP_ZONE_INTERVAL_FRAMES,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;
    use crate::game_logic::{KindOf, ThingTemplate};

    let kind = HostDeliverPayloadKind::SupplyDropZoneCrate;
    // Run DropDelay stagger from first item frame through last item frame.
    let run_stagger = |gl: &mut GameLogic, activate: u32| {
        let first = kind.item_drop_frame(activate, 0);
        let last = kind.mission_complete_frame(activate);
        for f in first..=last {
            gl.frame = f;
            gl.update_deliver_payloads();
        }
    };

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    if !game_logic.templates.contains_key("TestSupplyDropZone") {
        let mut t = ThingTemplate::new("TestSupplyDropZone");
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(1000.0)
            .set_cost(2500, 0);
        game_logic
            .templates
            .insert("TestSupplyDropZone".to_string(), t);
    }

    let zone_id = game_logic
        .create_object("TestSupplyDropZone", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply drop zone");
    if let Some(obj) = game_logic.host_object_mut(zone_id) {
        obj.set_status_under_construction(false);
    }

    let cash_before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    let objects_with_plane = game_logic.host_objects().registered_len() + 1;

    // First observation schedules without flight (C++ m_nextCreationFrame == 0).
    game_logic.frame = 0;
    game_logic.update_supply_drop_zone_drops();
    game_logic.update_deliver_payloads();
    assert_eq!(game_logic.supply_drop_zone_residual_drops(), 0);
    assert_eq!(game_logic.supply_drop_zone_residual_cash_total(), 0);
    assert_eq!(game_logic.supply_drop_zone_residual_flights(), 0);
    let mid = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(mid, cash_before, "no cash before first interval");

    // OCL due at 3600: queues cargo flight, no cash / crates yet.
    let activate = SUPPLY_DROP_ZONE_INTERVAL_FRAMES;
    game_logic.frame = activate;
    game_logic.update_supply_drop_zone_drops();
    assert!(
        game_logic.supply_drop_zone_residual_flights() > 0,
        "OCL must start cargo flight residual"
    );
    assert_eq!(game_logic.supply_drop_zone_residual_flights(), 1);
    assert!(
        game_logic
            .host_deliver_payloads()
            .pending_of_kind(HostDeliverPayloadKind::SupplyDropZoneCrate)
            .len()
            == 1,
        "DeliverPayload cargo mission must be inbound"
    );
    // CreateAtEdge residual: edge spawn at PreferredHeight on queue.
    assert!(
        game_logic
            .host_deliver_payloads()
            .create_at_edge_spawns
            >= 1,
        "CreateAtEdge cargo plane residual must spawn on queue"
    );
    let flight0 = game_logic
        .host_deliver_payloads()
        .cargo_flights_snapshot()
        .into_iter()
        .next()
        .expect("cargo flight residual");
    assert_eq!(flight0.phase, HostCargoPlaneFlightPhase::EdgeSpawn);
    assert!((flight0.current_pos.y - CARGO_PLANE_PREFERRED_HEIGHT).abs() < 0.01);
    assert_eq!(flight0.transport_template, "AmericaJetCargoPlane");
    assert_eq!(flight0.model_name, "AVCargoPln");
    assert_eq!(game_logic.supply_drop_zone_residual_drops(), 0);
    assert_eq!(game_logic.supply_drop_zone_residual_cash_total(), 0);
    assert_eq!(
        game_logic.host_objects().registered_len(),
        objects_with_plane,
        "no crates before approach delay"
    );
    let after_queue = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(after_queue, cash_before, "no cash during cargo approach");
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "CargoPlaneApproach"),
        "flight queue must emit CargoPlaneApproach audio"
    );

    // One frame before first item (approach + door delay residual): no crates.
    let first_item = kind.item_drop_frame(activate, 0);
    assert_eq!(
        first_item,
        activate + CARGO_PLANE_APPROACH_DELAY_FRAMES + CARGO_PLANE_DOOR_DELAY_FRAMES
    );
    game_logic.frame = first_item - 1;
    game_logic.update_deliver_payloads();
    assert_eq!(
        game_logic.host_objects().registered_len(),
        objects_with_plane,
        "still no crates one frame before first DropDelay item"
    );

    // First item only: 1 crate, no bulk BuildingPickup cash yet.
    game_logic.frame = first_item;
    game_logic.update_deliver_payloads();
    assert_eq!(
        game_logic.host_objects().registered_len(),
        objects_with_plane + 1,
        "first DropDelay item must spawn one crate"
    );
    let mid_stagger_cash = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        mid_stagger_cash, cash_before,
        "no bulk BuildingPickup cash until final DropDelay item"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SupplyDropZoneDrop"),
        "first item must queue SupplyDropZoneDrop audio"
    );

    // Advance remaining stagger items → full spawn + BuildingPickup cash.
    let last_item = kind.mission_complete_frame(activate);
    assert_eq!(
        last_item,
        first_item + (SUPPLY_DROP_PAYLOAD_COUNT - 1) * SUPPLY_DROP_DROP_DELAY_FRAMES
    );
    for f in (first_item + 1)..=last_item {
        game_logic.frame = f;
        game_logic.update_deliver_payloads();
    }
    let after_drop = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        after_drop,
        cash_before.saturating_add(SUPPLY_DROP_ZONE_DROP_CASH),
        "supply drop zone must credit residual ${SUPPLY_DROP_ZONE_DROP_CASH} on final item"
    );
    assert!(
        game_logic.supply_drop_zone_residual_drops() > 0
            && game_logic.supply_drop_zone_residual_cash_total() > 0,
        "supply drop zone residual cash path"
    );
    assert_eq!(
        game_logic.host_deliver_payloads().payload_spawned_total,
        SUPPLY_DROP_PAYLOAD_COUNT,
        "DeliverPayload cargo path must spawn the full stagger"
    );
    assert_eq!(
        game_logic.host_deliver_payloads().cash_credited_total,
        SUPPLY_DROP_ZONE_DROP_CASH,
        "DeliverPayload cargo path must credit the crate cash"
    );
    assert!(
        game_logic.host_deliver_payloads().stagger_items_total >= SUPPLY_DROP_PAYLOAD_COUNT,
        "DropDelay must stagger the crate items"
    );
    assert_eq!(game_logic.supply_drop_zone_residual_drops(), 1);
    assert_eq!(
        game_logic.supply_drop_zone_residual_cash_total(),
        SUPPLY_DROP_ZONE_DROP_CASH
    );
    assert_eq!(game_logic.supply_drop_zones().drops, 1);
    assert_eq!(
        game_logic.host_objects().registered_len(),
        objects_with_plane + SUPPLY_DROP_PAYLOAD_COUNT as usize,
        "must spawn residual SupplyDropZoneCrate count"
    );

    let completed = game_logic
        .host_deliver_payloads()
        .completed_of_kind(HostDeliverPayloadKind::SupplyDropZoneCrate);
    assert_eq!(completed.len(), 1);
    assert_eq!(
        completed[0].spawned_payload_ids.len(),
        SUPPLY_DROP_PAYLOAD_COUNT as usize
    );
    assert_eq!(completed[0].items_dropped, SUPPLY_DROP_PAYLOAD_COUNT);
    assert_eq!(completed[0].max_attempts, 4);
    assert_eq!(completed[0].transport_template, "AmericaJetCargoPlane");
    assert_eq!(completed[0].put_in_container, "AmericaCrateParachute");
    for id in &completed[0].spawned_payload_ids {
        let obj = game_logic.host_object(*id).expect("spawned crate");
        assert_eq!(obj.team, Team::USA);
        assert!(
            obj.thing().template.name == SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE
                || obj.thing().template.name.contains("Crate")
                || obj.thing().template.name.contains("SupplyDrop"),
            "spawned residual crate template, got {}",
            obj.thing().template.name
        );
        // AmericaCrateParachute residual: elevated spawn (PreferredHeight + DropOffset).
        assert!(
            obj.is_parachuting() || obj.get_position().y <= 0.5,
            "spawned crate must parachute or have landed, y={}",
            obj.get_position().y
        );
        if obj.is_parachuting() {
            assert!(
                obj.get_position().y > 50.0,
                "airborne crate residual drop height, got y={}",
                obj.get_position().y
            );
        }
    }

    // Tick AmericaCrateParachute residual until crates land (OpenDist + sink).
    let payload_ids = completed[0].spawned_payload_ids.clone();
    for _ in 0..80 {
        for id in &payload_ids {
            game_logic.tick_crate_parachute_residual(*id);
        }
        if payload_ids.iter().all(|id| {
            game_logic
                .host_object(*id)
                .map(|o| !o.is_parachuting() && o.get_position().y <= 0.5)
                .unwrap_or(true)
        }) {
            break;
        }
    }
    assert!(
        game_logic.host_deliver_payloads().crate_parachute_opens >= 1
            && game_logic.host_deliver_payloads().crate_parachute_lands >= 1,
        "AmericaCrateParachute must open and land"
    );
    assert!(
        game_logic.host_deliver_payloads().crate_bone_attach_builds >= 1,
        "AmericaCrateParachute must build the PARA_COG bone attach residual"
    );
    assert!(
        game_logic.host_deliver_payloads().create_at_edge_spawns >= 1
            && game_logic.host_deliver_payloads().delivery_band_entries >= 1,
        "CreateAtEdge cargo plane must enter the DeliveryDistance band"
    );
    for id in &payload_ids {
        let obj = game_logic.host_object(*id).expect("landed crate");
        assert!(
            !obj.is_parachuting(),
            "crate must clear parachuting on land"
        );
        assert!(
            obj.get_position().y <= 0.5,
            "crate must land at ground residual, y={}",
            obj.get_position().y
        );
    }

    // Second interval: queue flight then complete full DropDelay stagger.
    let activate2 = SUPPLY_DROP_ZONE_INTERVAL_FRAMES * 2;
    game_logic.frame = activate2;
    game_logic.update_supply_drop_zone_drops();
    assert_eq!(game_logic.supply_drop_zone_residual_flights(), 2);
    run_stagger(&mut game_logic, activate2);
    assert_eq!(game_logic.supply_drop_zone_residual_drops(), 2);
    assert_eq!(
        game_logic.supply_drop_zone_residual_cash_total(),
        SUPPLY_DROP_ZONE_DROP_CASH * 2
    );

    // SupplyLines residual: next drop is $1650 (base + 6×25).
    if let Some(player) = game_logic.get_player_mut_by_team(Team::USA) {
        player.unlock_science(UPGRADE_AMERICA_SUPPLY_LINES);
        assert!(
            player.has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES),
            "test setup: SupplyLines must be unlocked"
        );
    }

    let cash_before_sl = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    let activate3 = SUPPLY_DROP_ZONE_INTERVAL_FRAMES * 3;
    game_logic.frame = activate3;
    game_logic.update_supply_drop_zone_drops();
    run_stagger(&mut game_logic, activate3);
    let after_sl = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        after_sl,
        cash_before_sl.saturating_add(SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES),
        "with SupplyLines drop must credit residual ${SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES}"
    );
    assert_eq!(
        game_logic.supply_drop_zone_supply_lines_boost_cash_total(),
        SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES - SUPPLY_DROP_ZONE_DROP_CASH
    );
}

#[test]
fn deliver_payload_cargo_residual_constants_and_skip() {
    use crate::game_logic::host_deliver_payload::{
        CARGO_PLANE_APPROACH_DELAY_FRAMES, CARGO_PLANE_DOOR_DELAY_FRAMES,
        CARGO_PLANE_DOOR_DELAY_MS, HostDeliverPayloadKind, SUPPLY_DROP_CARGO_TRANSPORT,
        SUPPLY_DROP_DROP_DELAY_FRAMES, SUPPLY_DROP_DROP_DELAY_MS, SUPPLY_DROP_DROP_OFFSET_Y,
        SUPPLY_DROP_MAX_ATTEMPTS, SUPPLY_DROP_PAYLOAD_COUNT, SUPPLY_DROP_PRE_OPEN_DISTANCE,
        SUPPLY_DROP_PUT_IN_CONTAINER, drop_delay_frames_from_ms,
        residual_allowed_delivery_distance,
    };

    assert_eq!(CARGO_PLANE_APPROACH_DELAY_FRAMES, 90);
    assert_eq!(SUPPLY_DROP_PAYLOAD_COUNT, 6);
    assert_eq!(SUPPLY_DROP_DROP_DELAY_MS, 350);
    assert_eq!(SUPPLY_DROP_DROP_DELAY_FRAMES, 11);
    assert_eq!(drop_delay_frames_from_ms(350), 11);
    assert_eq!(CARGO_PLANE_DOOR_DELAY_MS, 500);
    assert_eq!(CARGO_PLANE_DOOR_DELAY_FRAMES, 15);
    assert_eq!(drop_delay_frames_from_ms(500), 15);
    assert_eq!(SUPPLY_DROP_MAX_ATTEMPTS, 4);
    assert!((SUPPLY_DROP_PRE_OPEN_DISTANCE - 0.0).abs() < 0.01);
    assert!((SUPPLY_DROP_DROP_OFFSET_Y - (-5.0)).abs() < 0.01);
    assert_eq!(SUPPLY_DROP_CARGO_TRANSPORT, "AmericaJetCargoPlane");
    assert_eq!(SUPPLY_DROP_PUT_IN_CONTAINER, "AmericaCrateParachute");
    assert!(HostDeliverPayloadKind::SupplyDropZoneCrate.spawns_payload_objects());
    assert!(!HostDeliverPayloadKind::AmericaParadrop.spawns_payload_objects());
    assert!(
        (residual_allowed_delivery_distance(HostDeliverPayloadKind::SupplyDropZoneCrate) - 410.0)
            .abs()
            < 0.01
    );
    // Stagger frame honesty: first item at approach+door, last at +5*DropDelay.
    let k = HostDeliverPayloadKind::SupplyDropZoneCrate;
    assert_eq!(k.item_drop_frame(0, 0), 105);
    assert_eq!(k.mission_complete_frame(0), 105 + 5 * 11);
}

#[test]
fn money_crate_collide_unit_pickup_residual() {
    use crate::game_logic::host_money_crate::{
        SUPPLY_DROP_CRATE_MONEY_PROVIDED, SUPPLY_DROP_CRATE_SUPPLY_LINES_BOOST,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    if !game_logic.templates.contains_key("TestSupplyDropZoneCrate") {
        let mut t = ThingTemplate::new("TestSupplyDropZoneCrate");
        t.add_kind_of(KindOf::Resource)
            .add_kind_of(KindOf::Selectable)
            .set_health(1.0);
        game_logic
            .templates
            .insert("TestSupplyDropZoneCrate".to_string(), t);
    }
    if !game_logic.templates.contains_key("TestRanger") {
        let mut t = ThingTemplate::new("TestRanger");
        t.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        game_logic.templates.insert("TestRanger".to_string(), t);
    }

    let crate_id = game_logic
        .create_object(
            "TestSupplyDropZoneCrate",
            Team::Neutral,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("crate");
    game_logic
        .host_money_crates
        .register_supply_drop_crate(crate_id);

    let ranger_id = game_logic
        .create_object("TestRanger", Team::USA, Vec3::new(12.0, 0.0, 10.0))
        .expect("ranger");
    let _ = ranger_id;

    let cash_before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| test_observed_supplies(p))
        .unwrap_or(0);

    game_logic.update_money_crate_collides();
    // Destroy list processes on full update; destroy_object queues destruction.
    // Cash should already be credited (effective supplies under ECONOMY_AUTHORITY).
    let cash_after = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| test_observed_supplies(p))
        .unwrap_or(0);
    assert_eq!(
        cash_after,
        cash_before.saturating_add(SUPPLY_DROP_CRATE_MONEY_PROVIDED),
        "unit MoneyCrateCollide must credit MoneyProvided"
    );
    assert!(game_logic.host_money_crates().unit_pickups > 0);
    assert!(game_logic.host_money_crates().pickups > 0);
    assert!(game_logic.host_money_crates().cash_total > 0);
    assert!(
        game_logic
            .host_money_crates()
            .money_pickup_animation_history_total
            > 0,
        "MoneyPickUp ExecuteAnimation residual must record"
    );
    assert!(
        game_logic
            .host_money_crates()
            .money_pickup_animation_history
            .iter()
            .any(|a| a.template == "MoneyPickUp"
                && (a.display_time_seconds - 4.0).abs() < 0.01
                && (a.z_rise_per_second - 15.0).abs() < 0.01
                && a.fades),
        "MoneyPickUp residual presentation descriptor constants"
    );
    assert!(
        game_logic
            .host_money_crates()
            .money_floating_texts
            .is_empty(),
        "C++ MoneyCrateCollide never emits GUI:AddCash floating text"
    );

    assert!(!game_logic.host_money_crates().contains(crate_id));
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "CrateMoney"),
        "pickup must queue CrateMoney audio"
    );

    // SupplyLines boost residual on second crate.
    let crate2 = game_logic
        .create_object(
            "TestSupplyDropZoneCrate",
            Team::Neutral,
            Vec3::new(50.0, 0.0, 50.0),
        )
        .expect("crate2");
    game_logic
        .host_money_crates
        .register_supply_drop_crate(crate2);
    let _r2 = game_logic
        .create_object("TestRanger", Team::USA, Vec3::new(51.0, 0.0, 50.0))
        .expect("ranger2");
    if let Some(player) = game_logic.get_player_mut_by_team(Team::USA) {
        player.unlock_science(UPGRADE_AMERICA_SUPPLY_LINES);
    }
    let cash_mid = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| test_observed_supplies(p))
        .unwrap_or(0);
    game_logic.update_money_crate_collides();
    let cash_sl = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| test_observed_supplies(p))
        .unwrap_or(0);
    assert_eq!(
        cash_sl,
        cash_mid.saturating_add(
            SUPPLY_DROP_CRATE_MONEY_PROVIDED + SUPPLY_DROP_CRATE_SUPPLY_LINES_BOOST
        )
    );
    assert!(
        game_logic
            .host_money_crates()
            .supply_lines_boost_cash_total
            > 0
    );
}

#[test]
fn money_crate_above_terrain_and_forbidden_kindof_residual() {
    use crate::game_logic::host_deliver_payload::{
        SUPPLY_DROP_DROP_OFFSET_Y, cargo_crate_drop_height,
    };
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    if !game_logic.templates.contains_key("TestSupplyDropZoneCrate") {
        let mut t = ThingTemplate::new("TestSupplyDropZoneCrate");
        t.add_kind_of(KindOf::Resource)
            .add_kind_of(KindOf::Selectable)
            .set_health(1.0);
        game_logic
            .templates
            .insert("TestSupplyDropZoneCrate".to_string(), t);
    }
    if !game_logic.templates.contains_key("TestRanger") {
        let mut t = ThingTemplate::new("TestRanger");
        t.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        game_logic.templates.insert("TestRanger".to_string(), t);
    }
    if !game_logic.templates.contains_key("TestProjectile") {
        let mut t = ThingTemplate::new("TestProjectile");
        t.add_kind_of(KindOf::Projectile).set_health(1.0);
        game_logic.templates.insert("TestProjectile".to_string(), t);
    }

    let drop_y = cargo_crate_drop_height(SUPPLY_DROP_DROP_OFFSET_Y);
    let crate_id = game_logic
        .create_object(
            "TestSupplyDropZoneCrate",
            Team::Neutral,
            Vec3::new(10.0, drop_y, 10.0),
        )
        .expect("airborne crate");
    game_logic
        .host_money_crates
        .register_supply_drop_crate(crate_id);
    if let Some(obj) = game_logic.objects.get_mut(&crate_id) {
        obj.apply_crate_parachuting();
    }
    let _ranger = game_logic
        .create_object("TestRanger", Team::USA, Vec3::new(12.0, 0.0, 10.0))
        .expect("ranger");
    let cash_before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| test_observed_supplies(p))
        .unwrap_or(0);
    game_logic.update_money_crate_collides();
    let cash_air = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_air, cash_before,
        "unit must not pick up airborne crate residual"
    );
    assert!(
        game_logic.host_money_crates().above_terrain_unit_rejects > 0,
        "above-terrain unit reject residual"
    );
    assert!(game_logic.host_money_crates().contains(crate_id));

    // Land residual then unit pickup succeeds + MoneyPickUp anim.
    for _ in 0..80 {
        game_logic.tick_crate_parachute_residual(crate_id);
        if game_logic
            .host_object(crate_id)
            .map(|o| !o.is_parachuting())
            .unwrap_or(true)
        {
            break;
        }
    }
    assert!(
        game_logic
            .host_object(crate_id)
            .map(|o| !o.is_parachuting() && o.get_position().y <= 0.5)
            .unwrap_or(false),
        "crate parachute residual must land"
    );
    assert!(game_logic.host_deliver_payloads().crate_parachute_lands >= 1);
    assert!(
        game_logic.host_deliver_payloads().crate_bone_attach_builds >= 1,
        "AmericaCrateParachute bone attach residual must build while open"
    );
    game_logic.update_money_crate_collides();
    let cash_land = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| test_observed_supplies(p))
        .unwrap_or(0);
    assert!(cash_land > cash_before, "landed crate unit pickup residual");
    assert!(
        game_logic
            .host_money_crates()
            .money_pickup_animation_history_total
            > 0
    );
    assert!(
        game_logic
            .host_money_crates()
            .money_floating_texts
            .is_empty(),
        "landed MoneyCrateCollide still has no +$N floater"
    );

    // ForbiddenKindOf PROJECTILE residual: projectile near ground crate rejected.
    let crate2 = game_logic
        .create_object(
            "TestSupplyDropZoneCrate",
            Team::Neutral,
            Vec3::new(80.0, 0.0, 80.0),
        )
        .expect("crate2");
    game_logic
        .host_money_crates
        .register_supply_drop_crate(crate2);
    let _proj = game_logic
        .create_object("TestProjectile", Team::USA, Vec3::new(81.0, 0.0, 80.0))
        .expect("projectile");
    let cash_mid = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    game_logic.update_money_crate_collides();
    let cash_proj = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_proj, cash_mid,
        "PROJECTILE ForbiddenKindOf residual must not pick up crate"
    );
    assert!(game_logic.host_money_crates().contains(crate2));
    assert!(game_logic.host_money_crates().forbidden_kindof_rejects > 0);
}

#[test]
fn money_crate_required_kindof_rejects_infantry() {
    // C++ CrateCollide::isValidToExecute isKindOfMulti(m_kindof, m_kindofnot).
    use crate::game_logic::host_money_crate::SUPPLY_DROP_CRATE_MONEY_PROVIDED;
    use crate::game_logic::{KindOf, ThingTemplate};
    use game_engine::common::system::kind_of::KindOfMask;

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    if !game_logic.templates.contains_key("TestSupplyDropZoneCrate") {
        let mut t = ThingTemplate::new("TestSupplyDropZoneCrate");
        t.add_kind_of(KindOf::Crate).set_health(1.0);
        game_logic
            .templates
            .insert("TestSupplyDropZoneCrate".to_string(), t);
    }
    if !game_logic.templates.contains_key("TestRanger") {
        let mut t = ThingTemplate::new("TestRanger");
        t.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        game_logic.templates.insert("TestRanger".to_string(), t);
    }
    if !game_logic.templates.contains_key("TestTank") {
        ensure_test_tank_template(&mut game_logic);
    }

    let crate_id = game_logic
        .create_object(
            "TestSupplyDropZoneCrate",
            Team::Neutral,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("crate");
    game_logic
        .host_money_crates
        .register_supply_drop_crate(crate_id);
    game_logic
        .host_money_crates
        .set_kindof_gates(crate_id, KindOfMask::VEHICLE.bits(), 0);

    let _ranger = game_logic
        .create_object("TestRanger", Team::USA, Vec3::new(12.0, 0.0, 10.0))
        .expect("ranger");
    let cash_before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| test_observed_supplies(p))
        .unwrap_or(0);
    game_logic.update_money_crate_collides();
    let cash_inf = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| test_observed_supplies(p))
        .unwrap_or(0);
    assert_eq!(
        cash_inf, cash_before,
        "RequiredKindOf VEHICLE must reject infantry"
    );
    assert!(game_logic.host_money_crates.contains(crate_id));

    let _tank = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(11.0, 0.0, 10.0))
        .expect("tank");
    game_logic.update_money_crate_collides();
    let cash_veh = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| test_observed_supplies(p))
        .unwrap_or(0);
    assert_eq!(
        cash_veh,
        cash_before.saturating_add(SUPPLY_DROP_CRATE_MONEY_PROVIDED),
        "RequiredKindOf VEHICLE must accept tank"
    );
}

#[test]
fn money_crate_mine_without_ai_does_not_pickup() {
    // C++ CrateCollide::isValidToExecute requires getAIUpdateInterface unless BuildingPickup.
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    if !game_logic.templates.contains_key("TestSupplyDropZoneCrate") {
        let mut t = ThingTemplate::new("TestSupplyDropZoneCrate");
        t.add_kind_of(KindOf::Crate).set_health(1.0);
        game_logic
            .templates
            .insert("TestSupplyDropZoneCrate".to_string(), t);
    }
    if !game_logic.templates.contains_key("TestLandMine") {
        let mut t = ThingTemplate::new("TestLandMine");
        t.add_kind_of(KindOf::Mine).set_health(10.0);
        game_logic.templates.insert("TestLandMine".to_string(), t);
    }

    let crate_id = game_logic
        .create_object(
            "TestSupplyDropZoneCrate",
            Team::Neutral,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("crate");
    game_logic
        .host_money_crates
        .register_supply_drop_crate(crate_id);
    let _mine = game_logic
        .create_object("TestLandMine", Team::USA, Vec3::new(11.0, 0.0, 10.0))
        .expect("mine");
    let cash_before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| test_observed_supplies(p))
        .unwrap_or(0);
    game_logic.update_money_crate_collides();
    let cash_after = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| test_observed_supplies(p))
        .unwrap_or(0);
    assert_eq!(
        cash_after, cash_before,
        "mine has no AIUpdateInterface and must not absorb crate"
    );
    assert!(game_logic.host_money_crates.contains(crate_id));
}

#[test]
fn supply_drop_zone_residual_skips_under_construction_and_neutral() {
    use crate::game_logic::host_supply_drop_zone::SUPPLY_DROP_ZONE_INTERVAL_FRAMES;
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    if !game_logic.templates.contains_key("AmericaSupplyDropZone") {
        let mut t = ThingTemplate::new("AmericaSupplyDropZone");
        t.add_kind_of(KindOf::Structure).set_health(1000.0);
        game_logic
            .templates
            .insert("AmericaSupplyDropZone".to_string(), t);
    }

    // Under construction USA zone.
    let uc_id = game_logic
        .create_object("AmericaSupplyDropZone", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("uc zone");
    if let Some(obj) = game_logic.host_object_mut(uc_id) {
        obj.set_status_under_construction(true);
    }

    // Neutral constructed zone.
    let neutral_id = game_logic
        .create_object(
            "AmericaSupplyDropZone",
            Team::Neutral,
            Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("neutral zone");
    if let Some(obj) = game_logic.host_object_mut(neutral_id) {
        obj.set_status_under_construction(false);
    }

    let cash_before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    game_logic.frame = 0;
    game_logic.update_supply_drop_zone_drops();
    game_logic.frame = SUPPLY_DROP_ZONE_INTERVAL_FRAMES;
    game_logic.update_supply_drop_zone_drops();

    let cash_after = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_after, cash_before,
        "under-construction / neutral supply drop zone must not credit cash"
    );
    assert_eq!(game_logic.supply_drop_zone_residual_drops(), 0);
    assert_eq!(game_logic.supply_drop_zone_residual_cash_total(), 0);
}

#[test]
fn oil_derrick_residual_skips_under_construction() {
    use crate::game_logic::host_oil_derrick::OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES;
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    if !game_logic.templates.contains_key("TestOilDerrick") {
        let mut t = ThingTemplate::new("TestOilDerrick");
        t.add_kind_of(KindOf::Structure).set_health(2000.0);
        game_logic.templates.insert("TestOilDerrick".to_string(), t);
    }

    let derrick_id = game_logic
        .create_object("TestOilDerrick", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("oil derrick");
    if let Some(obj) = game_logic.host_object_mut(derrick_id) {
        obj.set_status_under_construction(true);
    }

    let cash_before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    game_logic.frame = OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES;
    game_logic.update_oil_derrick_deposits();
    let cash_after = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_after, cash_before,
        "under-construction oil derrick must not deposit"
    );
    assert_eq!(game_logic.oil_derricks().deposits(), 0);
    assert_eq!(game_logic.oil_derricks().capture_bonuses(), 0);
}

#[test]
fn hacker_internet_center_residual_deposits_cash() {
    use crate::game_logic::host_hacker_income::{
        HACKER_CASH_INTERVAL_FAST_FRAMES, HACKER_CASH_REGULAR,
    };
    use crate::game_logic::{
        ContainAdmission, ContainModuleKind, ContainModuleMetadata, HackInternetAIUpdateMetadata,
        KindOf, ThingTemplate,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);

    if !game_logic.templates.contains_key("TestHacker") {
        let mut t = ThingTemplate::new("TestHacker");
        t.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::MoneyHacker)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0)
            .set_cost(200, 0);
        t.transport_slot_count = Some(1);
        t.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
            unpack_time_frames: 219,
            pack_time_frames: 154,
            cash_update_delay_frames: 60,
            cash_update_delay_fast_frames: 54,
            regular_cash_amount: HACKER_CASH_REGULAR,
            veteran_cash_amount: 6,
            elite_cash_amount: 8,
            heroic_cash_amount: 10,
            xp_per_cash_update: 1.0,
            pack_unpack_variation_factor: 0.5,
        });
        game_logic.templates.insert("TestHacker".to_string(), t);
    }
    if !game_logic.templates.contains_key("TestInternetCenter") {
        let mut t = ThingTemplate::new("TestInternetCenter");
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSInternetCenter)
            .add_kind_of(KindOf::Selectable)
            .set_health(2000.0)
            .set_cost(2500, 0);
        t.contain_module = ContainModuleMetadata {
            kind: ContainModuleKind::InternetHack,
            slots: Some(8),
            admission: ContainAdmission::MoneyHackerOnly,
            ..Default::default()
        };
        game_logic
            .templates
            .insert("TestInternetCenter".to_string(), t);
    }

    let ic_id = game_logic
        .create_object("TestInternetCenter", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("internet center");
    if let Some(obj) = game_logic.host_object_mut(ic_id) {
        obj.set_status_under_construction(false);
    }

    let hacker_id = game_logic
        .create_object("TestHacker", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("hacker");
    // Place the exact typed passenger inside the exact parsed containment
    // contract. A mere `contained_by` link is intentionally insufficient.
    assert!(
        game_logic
            .host_object_mut(ic_id)
            .expect("Internet Center")
            .add_occupant(hacker_id)
    );
    let ai_entry_frame = game_logic.frame;
    if let Some((obj, fixture_partition_obj)) = game_logic.host_object_and_partition_mut(hacker_id)
    {
        obj.set_contained_by_with_partition_owner(Some(ic_id), true, fixture_partition_obj);
        obj.set_ai_state(
            AIState::Docked,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let cash_before = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    let expected_rng = game_engine::common::random_value::SessionRandom::from_state(
        game_logic.logic_random.snapshot(),
    );
    let expected_unpack_frames = (219.0 * expected_rng.next_real(0.5, 1.5)) as u32;

    game_logic.frame = 0;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic.hacker_income().is_hacking(hacker_id),
        "hacker in IC must auto-start residual hacking"
    );
    assert_eq!(
        game_logic.logic_random.seed_words(),
        expected_rng.seed_words(),
        "IC auto-unpack with PackUnpackVariationFactor=0.5 must consume one logic-RNG draw"
    );
    assert_eq!(
        game_logic.hacker_income().peek_pack_until(hacker_id),
        Some(expected_unpack_frames),
        "IC unpack duration must match C++ UnpackTime * GameLogicRandomValueReal(0.5, 1.5)"
    );
    let mid = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(mid, cash_before, "no deposit before fast interval");
    let first = expected_unpack_frames + HACKER_CASH_INTERVAL_FAST_FRAMES + 1;
    game_logic.frame = first - 1;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic
            .get_player_mut_by_team(Team::China)
            .map(|p| p.resources.supplies)
            .unwrap_or(0),
        cash_before,
        "C++ UNPACKING then fast delay before first cash"
    );
    game_logic.frame = first;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    let cash_after = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_after,
        cash_before.saturating_add(HACKER_CASH_REGULAR),
        "internet center hacker must deposit residual ${HACKER_CASH_REGULAR}"
    );
    assert_eq!(
        game_logic
            .get_player_mut_by_team(Team::China)
            .map(|p| p.statistics.money_earned())
            .unwrap_or(0),
        HACKER_CASH_REGULAR
    );
    assert_eq!(game_logic.hacker_residual_deposits(), 1);
    assert_eq!(game_logic.hacker_income().internet_center_deposits(), 1);
    assert_eq!(game_logic.hacker_residual_cash_total(), HACKER_CASH_REGULAR);

    // Second fast interval after unpack, again with the following update.
    game_logic.frame = first + HACKER_CASH_INTERVAL_FAST_FRAMES + 1;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert_eq!(game_logic.hacker_residual_deposits(), 2);
    assert_eq!(
        game_logic.hacker_residual_cash_total(),
        HACKER_CASH_REGULAR * 2
    );
}

/// Authored `SpecialAbilityUpdate` planters with an explicit
/// `SpecialObject`/`MaxSpecialObjects`/`SpecialObjectsPersistent` policy
/// (C++ `SpecialAbilityUpdate.cpp:1599-1647`). `PlainPlanterNoObject`
/// authors the update without a SpecialObject; `UniqueSpecialObjectTargets`
/// is authored only to prove the unread field never gates placement.
fn admit_authored_charge_planters(game: &mut GameLogic) {
    game.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "authored-charge-planters.ini".into(),
            "Object PlainPlanter\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = SpecialAbilityUpdate TimedTag\n  SpecialPowerTemplate = SpecialAbilityColonelBurtonTimedCharges\n  SpecialObject = ModdedCharge\n  MaxSpecialObjects = 1\n  SpecialObjectsPersistent = Yes\n  UniqueSpecialObjectTargets = Yes\n End\nEnd\n\
             Object PlainPlanterTwo\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = SpecialAbilityUpdate TimedTag\n  SpecialPowerTemplate = SpecialAbilityColonelBurtonTimedCharges\n  SpecialObject = ModdedCharge\n  MaxSpecialObjects = 2\n  SpecialObjectsPersistent = Yes\n End\nEnd\n\
             Object PlainPlanterReplace\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = SpecialAbilityUpdate TimedTag\n  SpecialPowerTemplate = SpecialAbilityColonelBurtonTimedCharges\n  SpecialObject = ModdedCharge\n  MaxSpecialObjects = 1\n  SpecialObjectsPersistent = No\n End\nEnd\n\
             Object PlainPlanterNoObject\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = SpecialAbilityUpdate TimedTag\n  SpecialPowerTemplate = SpecialAbilityColonelBurtonTimedCharges\n End\nEnd\n\
             Object ModdedCharge\n KindOf = PROJECTILE MINE NO_COLLIDE\n Body = HighlanderBody Body\n MaxHealth = 1\n InitialHealth = 1\n End\n Behavior = StickyBombUpdate Sticky\n End\n Behavior = LifetimeUpdate Lifetime\n  MinLifetime = 15000\n  MaxLifetime = 15000\n End\nEnd\n\
             Object ChargeTarget\n KindOf = STRUCTURE IMMOBILE\n Body = ActiveBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\nEnd\n"
                .into(),
        )])
        .expect("authored charge planter content"),
    )
    .expect("admit authored charge planter content");
}

fn modded_charges(world: &GameLogic) -> Vec<(ObjectId, String)> {
    world
        .host_objects()
        .registered()
        .filter(|(_, object)| object.template_name == "ModdedCharge")
        .map(|(id, object)| (*id, object.template_name.clone()))
        .collect()
}

#[test]
fn authored_charge_uses_its_special_object_and_per_planter_limit() {
    let mut world = GameLogic::new();
    admit_authored_charge_planters(&mut world);
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let planter_a = world
        .create_object("PlainPlanter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let planter_b = world
        .create_object("PlainPlanter", Team::USA, Vec3::new(50.0, 0.0, 0.0))
        .unwrap();
    let target = world
        .create_object("ChargeTarget", Team::GLA, Vec3::new(500.0, 0.0, 500.0))
        .unwrap();

    world.set_current_frame(10);
    let first = world
        .place_timed_demo_charge(
            Team::USA,
            target_position(&world, target),
            Some(planter_a),
            Some(target),
            None,
        )
        .expect("authored SpecialObject placement succeeds");
    let charge = world.host_object(first).unwrap();
    assert_eq!(
        charge.template_name, "ModdedCharge",
        "the authored SpecialObject is selected, not a stock charge name",
    );
    assert_eq!(
        charge
            .native_lifecycle
            .as_ref()
            .and_then(|lifecycle| lifecycle.first_lifetime_deadline()),
        Some(10 + 450),
        "ModdedCharge keeps its own authored 15000 ms lifetime",
    );
    assert_eq!(
        charge.mine_data.as_ref().unwrap().producer_id,
        Some(planter_a),
        "charge roster is keyed by the planter",
    );

    // Persistent at the cap: the same planter cannot place a second.
    assert_eq!(
        world.place_timed_demo_charge(
            Team::USA,
            Vec3::new(600.0, 0.0, 600.0),
            Some(planter_a),
            None,
            None,
        ),
        None,
        "persistent MaxSpecialObjects = 1 blocks the second charge",
    );
    assert_eq!(modded_charges(&world).len(), 1);

    // `UniqueSpecialObjectTargets` is parsed but never read in GeneralsMD:
    // a different planter may still place on the very same target.
    assert!(
        world
            .place_timed_demo_charge(
                Team::USA,
                target_position(&world, target),
                Some(planter_b),
                Some(target),
                None,
            )
            .is_some(),
        "per-planter policy is not a global target exclusion",
    );
    assert_eq!(modded_charges(&world).len(), 2);

    // MaxSpecialObjects = 2 also allows one planter to stick the same
    // target twice.
    let planter_two = world
        .create_object("PlainPlanterTwo", Team::USA, Vec3::new(100.0, 0.0, 0.0))
        .unwrap();
    let pos = target_position(&world, target);
    assert!(
        world
            .place_timed_demo_charge(Team::USA, pos, Some(planter_two), Some(target), None)
            .is_some()
            && world
                .place_timed_demo_charge(Team::USA, pos, Some(planter_two), Some(target), None)
                .is_some(),
        "no unique-target enforcement blocks the second stick",
    );
    assert_eq!(
        world.place_timed_demo_charge(Team::USA, pos, Some(planter_two), Some(target), None),
        None,
        "the authored cap still applies",
    );
    assert_eq!(modded_charges(&world).len(), 4);
}

#[test]
fn authored_charge_replaces_previous_when_not_persistent() {
    let mut world = GameLogic::new();
    admit_authored_charge_planters(&mut world);
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let planter = world
        .create_object("PlainPlanterReplace", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let target = world
        .create_object("ChargeTarget", Team::GLA, Vec3::new(500.0, 0.0, 500.0))
        .unwrap();

    world.set_current_frame(10);
    let first = world
        .place_timed_demo_charge(
            Team::USA,
            target_position(&world, target),
            Some(planter),
            Some(target),
            None,
        )
        .expect("first authored charge placed");
    let second = world
        .place_timed_demo_charge(
            Team::USA,
            target_position(&world, target),
            Some(planter),
            Some(target),
            None,
        )
        .expect("non-persistent cap replaces, it does not fail");
    assert_ne!(first, second);
    let replaced = world
        .host_object(first)
        .expect("C++ destroyObject queues physical removal for end-of-frame processing");
    assert!(
        replaced.status.destroyed,
        "the previous charge is destroy-latched outright, not left dead or ticking",
    );
    assert_eq!(
        modded_charges(&world).len(),
        2,
        "C++ keeps the object list stable until processDestroyList",
    );
    world.process_destroy_list();
    assert!(world.host_object(first).is_none());
    assert_eq!(modded_charges(&world), vec![(second, "ModdedCharge".to_string())]);
}

#[test]
fn authored_charge_without_special_object_is_a_noop() {
    let mut world = GameLogic::new();
    admit_authored_charge_planters(&mut world);
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let planter = world
        .create_object("PlainPlanterNoObject", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let target = world
        .create_object("ChargeTarget", Team::GLA, Vec3::new(500.0, 0.0, 500.0))
        .unwrap();

    world.set_current_frame(10);
    assert_eq!(
        world.place_timed_demo_charge(
            Team::USA,
            target_position(&world, target),
            Some(planter),
            Some(target),
            None,
        ),
        None,
        "an authored ability with no SpecialObject places nothing",
    );
    assert_eq!(
        world.host_objects().registered().count(),
        2,
        "the unbound stock charge names are not used as a fallback",
    );
}

fn target_position(world: &GameLogic, id: ObjectId) -> Vec3 {
    world.host_object(id).unwrap().get_position()
}
