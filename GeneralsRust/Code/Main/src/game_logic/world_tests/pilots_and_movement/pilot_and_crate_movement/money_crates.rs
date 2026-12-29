use super::*;

#[test]
fn deliver_payload_cargo_constants_and_skip() {
    use crate::game_logic::host_deliver_payload::{
        CARGO_PLANE_APPROACH_DELAY_FRAMES, CARGO_PLANE_DOOR_DELAY_FRAMES,
        CARGO_PLANE_DOOR_DELAY_MS, HostDeliverPayloadKind, SUPPLY_DROP_CARGO_TRANSPORT,
        SUPPLY_DROP_DROP_DELAY_FRAMES, SUPPLY_DROP_DROP_DELAY_MS, SUPPLY_DROP_DROP_OFFSET_Y,
        SUPPLY_DROP_MAX_ATTEMPTS, SUPPLY_DROP_PAYLOAD_COUNT, SUPPLY_DROP_PRE_OPEN_DISTANCE,
        SUPPLY_DROP_PUT_IN_CONTAINER, drop_delay_frames_from_ms,
        allowed_delivery_distance,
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
        (allowed_delivery_distance(HostDeliverPayloadKind::SupplyDropZoneCrate) - 410.0)
            .abs()
            < 0.01
    );
    // Stagger frame honesty: first item at approach+door, last at +5*DropDelay.
    let k = HostDeliverPayloadKind::SupplyDropZoneCrate;
    assert_eq!(k.item_drop_frame(0, 0), 105);
    assert_eq!(k.mission_complete_frame(0), 105 + 5 * 11);
}

#[test]
fn money_crate_collide_unit_pickup() {
    use crate::game_logic::host_money_crate::{
        SUPPLY_DROP_CRATE_MONEY_PROVIDED, SUPPLY_DROP_CRATE_SUPPLY_LINES_BOOST,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    if !game_logic.definitions.templates.contains_key("TestSupplyDropZoneCrate") {
        let mut t = ThingTemplate::new("TestSupplyDropZoneCrate");
        t.add_kind_of(KindOf::Resource)
            .add_kind_of(KindOf::Selectable)
            .set_health(1.0);
        game_logic
            .definitions.templates
            .insert("TestSupplyDropZoneCrate".to_string(), t);
    }
    if !game_logic.definitions.templates.contains_key("TestRanger") {
        let mut t = ThingTemplate::new("TestRanger");
        t.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        game_logic.definitions.templates.insert("TestRanger".to_string(), t);
    }

    let crate_id = game_logic
        .create_object(
            "TestSupplyDropZoneCrate",
            Team::Neutral,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("crate");
    game_logic
        .economy.income.host_money_crates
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
        .economy.income.host_money_crates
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
fn money_crate_above_terrain_and_forbidden_kindof() {
    use crate::game_logic::host_deliver_payload::{
        SUPPLY_DROP_DROP_OFFSET_Y, cargo_crate_drop_height,
    };
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    if !game_logic.definitions.templates.contains_key("TestSupplyDropZoneCrate") {
        let mut t = ThingTemplate::new("TestSupplyDropZoneCrate");
        t.add_kind_of(KindOf::Resource)
            .add_kind_of(KindOf::Selectable)
            .set_health(1.0);
        game_logic
            .definitions.templates
            .insert("TestSupplyDropZoneCrate".to_string(), t);
    }
    if !game_logic.definitions.templates.contains_key("TestRanger") {
        let mut t = ThingTemplate::new("TestRanger");
        t.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        game_logic.definitions.templates.insert("TestRanger".to_string(), t);
    }
    if !game_logic.definitions.templates.contains_key("TestProjectile") {
        let mut t = ThingTemplate::new("TestProjectile");
        t.add_kind_of(KindOf::Projectile).set_health(1.0);
        game_logic.definitions.templates.insert("TestProjectile".to_string(), t);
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
        .economy.income.host_money_crates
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
        game_logic.tick_crate_parachute(crate_id);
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

    // ForbiddenKindOf PROJECTILE: projectile near ground crate rejected.
    let crate2 = game_logic
        .create_object(
            "TestSupplyDropZoneCrate",
            Team::Neutral,
            Vec3::new(80.0, 0.0, 80.0),
        )
        .expect("crate2");
    game_logic
        .economy.income.host_money_crates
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
    if !game_logic.definitions.templates.contains_key("TestSupplyDropZoneCrate") {
        let mut t = ThingTemplate::new("TestSupplyDropZoneCrate");
        t.add_kind_of(KindOf::Crate).set_health(1.0);
        game_logic
            .definitions.templates
            .insert("TestSupplyDropZoneCrate".to_string(), t);
    }
    if !game_logic.definitions.templates.contains_key("TestRanger") {
        let mut t = ThingTemplate::new("TestRanger");
        t.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        game_logic.definitions.templates.insert("TestRanger".to_string(), t);
    }
    if !game_logic.definitions.templates.contains_key("TestTank") {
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
        .economy.income.host_money_crates
        .register_supply_drop_crate(crate_id);
    game_logic
        .economy.income.host_money_crates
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
    assert!(game_logic.economy.income.host_money_crates.contains(crate_id));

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
    if !game_logic.definitions.templates.contains_key("TestSupplyDropZoneCrate") {
        let mut t = ThingTemplate::new("TestSupplyDropZoneCrate");
        t.add_kind_of(KindOf::Crate).set_health(1.0);
        game_logic
            .definitions.templates
            .insert("TestSupplyDropZoneCrate".to_string(), t);
    }
    if !game_logic.definitions.templates.contains_key("TestLandMine") {
        let mut t = ThingTemplate::new("TestLandMine");
        t.add_kind_of(KindOf::Mine).set_health(10.0);
        game_logic.definitions.templates.insert("TestLandMine".to_string(), t);
    }

    let crate_id = game_logic
        .create_object(
            "TestSupplyDropZoneCrate",
            Team::Neutral,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("crate");
    game_logic
        .economy.income.host_money_crates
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
    assert!(game_logic.economy.income.host_money_crates.contains(crate_id));
}
