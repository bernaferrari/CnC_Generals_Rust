use super::*;

#[test]
fn can_make_hero_maxed_out_at_one() {
    use crate::game_logic::host_production_buildable_command_residual::{
        CANMAKE_MAXED_OUT_FOR_PLAYER, CANMAKE_OK, unit_max_simultaneous_of_type,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    assert_eq!(
        unit_max_simultaneous_of_type("AmericaInfantryColonelBurton"),
        Some(1)
    );

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_barracks_template(&mut logic);
    let mut burton = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Hero)
        .set_health(200.0)
        .set_cost(1500, 0);
    burton.construction.max_simultaneous_of_type = 1;
    logic
        .definitions.templates
        .insert("AmericaInfantryColonelBurton".into(), burton);

    let barracks = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    assert_eq!(
        logic.can_make_unit(barracks, "AmericaInfantryColonelBurton"),
        CANMAKE_OK
    );
    assert!(logic.enqueue_production(barracks, "AmericaInfantryColonelBurton".into()));
    // Queued counts toward max.
    assert_eq!(
        logic.can_make_unit(barracks, "AmericaInfantryColonelBurton"),
        CANMAKE_MAXED_OUT_FOR_PLAYER
    );
    // Complete spawn also maxes.
    let mut logic2 = GameLogic::new();
    ensure_test_player_for_team(&mut logic2, Team::USA);
    ensure_test_barracks_template(&mut logic2);
    logic2.definitions.templates.insert(
        "AmericaInfantryColonelBurton".into(),
        logic
            .definitions.templates
            .get("AmericaInfantryColonelBurton")
            .unwrap()
            .clone(),
    );
    let b2 = logic2
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let _ = logic2
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .unwrap();
    assert_eq!(
        logic2.can_make_unit(b2, "AmericaInfantryColonelBurton"),
        CANMAKE_MAXED_OUT_FOR_PLAYER
    );
    assert!(!logic2.enqueue_production(b2, "AmericaInfantryColonelBurton".into()));
}

#[test]
fn unique_building_max_simultaneous_from_ini_blocks_second() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut factory = ThingTemplate::new("TestUniqueWarFactory");
    factory
        .add_kind_of(KindOf::Structure)
        .set_health(2_000.0)
        .set_cost(2_000, 0);
    factory.construction.max_simultaneous_of_type = 1;
    logic
        .definitions.templates
        .insert("TestUniqueWarFactory".into(), factory);

    let first =
        logic.create_object_under_construction("TestUniqueWarFactory", Team::USA, glam::Vec3::ZERO);
    assert!(
        matches!(first, Ok(Some(_))),
        "first unique building must place"
    );
    let second = logic.create_object_under_construction(
        "TestUniqueWarFactory",
        Team::USA,
        glam::Vec3::new(80.0, 0.0, 0.0),
    );
    // C++ construct refuses by returning NULL (no object), not an engine error.
    assert!(
        matches!(second, Ok(None)),
        "hq-ss0x8: INI MaxSimultaneousOfType=1 must block a second copy"
    );
}

#[test]
fn max_simultaneous_link_key_counts_rebuild_hole() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut scud = ThingTemplate::new("TestLinkedScud");
    scud.add_kind_of(KindOf::Structure)
        .set_health(4_000.0)
        .set_cost(5_000, 0);
    scud.construction.max_simultaneous_of_type = 1;
    scud.construction.max_simultaneous_link_key = Some("Superweapon".into());
    logic.definitions.templates.insert("TestLinkedScud".into(), scud);

    let mut hole = ThingTemplate::new("TestLinkedScudHole");
    hole.add_kind_of(KindOf::Structure).set_health(500.0);
    hole.construction.max_simultaneous_of_type = 1;
    hole.construction.max_simultaneous_link_key = Some("Superweapon".into());
    logic.definitions.templates.insert("TestLinkedScudHole".into(), hole);

    // The hole counts toward its owning Player's quota (Player::countExisting).
    let hole_id = logic
        .create_object_for_player("TestLinkedScudHole", 0, glam::Vec3::ZERO)
        .expect("hole");
    assert!(logic.host_object(hole_id).is_some());
    let blocked = logic.create_object_under_construction(
        "TestLinkedScud",
        Team::USA,
        glam::Vec3::new(80.0, 0.0, 0.0),
    );
    assert!(
        matches!(blocked, Ok(None)),
        "hq-ss0x8: rebuild hole must consume MaxSimultaneousLinkKey"
    );
}

#[test]
fn can_make_aircraft_blocked_when_airfield_parking_full() {
    use crate::game_logic::buildings::{BuildingType, DEFAULT_PRODUCTION_QUEUE_LIMIT};
    use crate::game_logic::host_production_buildable_command_residual::{
        CANMAKE_OK, CANMAKE_PARKING_PLACES_FULL,
    };
    use crate::game_logic::{KindOf, ParkingPlaceMetadata, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut af_t = ThingTemplate::new("TestAirfield");
    af_t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .set_health(2000.0);
    af_t.docking.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 2,
        num_cols: 2,
        approach_height: 50.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: true,
        heal_amount_per_second: 10.0,
    });
    logic.definitions.templates.insert("TestAirfield".into(), af_t);
    let mut jet_t = ThingTemplate::new("TestRaptor");
    jet_t
        .add_kind_of(KindOf::Aircraft)
        .set_health(200.0)
        .set_cost(1000, 0);
    logic.definitions.templates.insert("TestRaptor".into(), jet_t);

    let af = logic
        .create_object("TestAirfield", Team::USA, glam::Vec3::ZERO)
        .expect("af");
    // Force Airfield building type.
    if let Some(o) = logic.host_object_mut(af) {
        o.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Airfield)));
    }
    assert_eq!(logic.can_make_unit(af, "TestRaptor"), CANMAKE_OK);

    // Fill the authored four `ParkingPlaceBehavior::m_spaces` entries.  A
    // building garrison is unrelated containment state and must not affect
    // airfield capacity.
    for i in 0..4 {
        let j = logic
            .create_object(
                "TestRaptor",
                Team::USA,
                glam::Vec3::new(10.0 * (i as f32 + 1.0), 0.0, 0.0),
            )
            .expect("jet");
        if let Some((jet, fixture_partition_jet)) = logic.host_object_and_partition_mut(j) {
            jet.set_contained_by_with_partition_owner(Some(af), true, fixture_partition_jet);
            jet.set_ai_state(
                AIState::Docked,
                0,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        assert!(logic.reserve_produced_aircraft_parking_space(af, j));
        assert_eq!(logic.aircraft_parking_stall(j), Some(i as usize));
    }
    assert_eq!(logic.airfield_parking_occupied_or_queued(af), 4);
    assert_eq!(
        logic.can_make_unit(af, "TestRaptor"),
        CANMAKE_PARKING_PLACES_FULL
    );
    assert!(!logic.enqueue_production(af, "TestRaptor".into()));

    // C++ `ProductionUpdate::canQueueCreateUnit` tests ParkingPlaceBehavior
    // before the generic queue-limit branch.  A 3×3 authored airfield can
    // naturally hold nine queued aircraft, so the tenth request reaches both
    // limits and must still report parking full.
    let mut queue_only_airfield = ThingTemplate::new("TestQueuePriorityAirfield");
    queue_only_airfield
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .set_health(2000.0);
    queue_only_airfield.docking.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 3,
        num_cols: 3,
        approach_height: 50.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: true,
        heal_amount_per_second: 10.0,
    });
    logic
        .definitions.templates
        .insert("TestQueuePriorityAirfield".into(), queue_only_airfield);
    let queued_airfield = logic
        .create_object(
            "TestQueuePriorityAirfield",
            Team::USA,
            glam::Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("queue-priority airfield");
    if let Some(object) = logic.host_object_mut(queued_airfield) {
        object.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Airfield)));
    }
    for _ in 0..DEFAULT_PRODUCTION_QUEUE_LIMIT {
        assert!(logic.enqueue_production(queued_airfield, "TestRaptor".into()));
    }
    assert_eq!(
        logic.can_make_unit(queued_airfield, "TestRaptor"),
        CANMAKE_PARKING_PLACES_FULL,
        "ParkingPlaceBehavior must win over the generic queue-full status"
    );

    let queue_state = |world: &GameLogic| {
        let queue = &world.host_object(queued_airfield).unwrap()
            .work.building_data.as_ref().unwrap().production_queue;
        (queue.len(), queue[0].construction_frames)
    };
    let reserved_exits = |world: &GameLogic| {
        world.logistics.airfields.parking.stalls(queued_airfield).unwrap()
            .iter()
            .filter(|space| space.reserved_for_exit)
            .count()
    };
    let paid_reservations = reserved_exits(&logic);
    assert_eq!(paid_reservations, DEFAULT_PRODUCTION_QUEUE_LIMIT);
    let paid_cash = logic.get_player(0).unwrap().resources.supplies;
    logic.get_player_mut(0).unwrap().set_can_build_units(false);
    let (airfield, partition) = logic.host_object_and_partition_mut(queued_airfield).unwrap();
    airfield.set_script_disabled_with_partition_owner(true, partition);
    logic.update_production(1.0 / 30.0);
    assert_eq!(queue_state(&logic), (DEFAULT_PRODUCTION_QUEUE_LIMIT, 0));
    assert_eq!(reserved_exits(&logic), paid_reservations);

    let (airfield, partition) = logic.host_object_and_partition_mut(queued_airfield).unwrap();
    airfield.set_script_disabled_with_partition_owner(false, partition);
    logic.update_production(1.0 / 30.0);
    assert_eq!(queue_state(&logic), (DEFAULT_PRODUCTION_QUEUE_LIMIT - 1, 0));
    assert_eq!(reserved_exits(&logic), paid_reservations - 1);
    assert_eq!(
        logic.get_player(0).unwrap().resources.supplies,
        paid_cash + logic.definitions.templates["TestRaptor"].construction.build_cost.supplies,
    );
}

#[test]
fn can_make_unit_gates_prereq_money_queue_disabled() {
    use crate::game_logic::buildings::DEFAULT_PRODUCTION_QUEUE_LIMIT;
    use crate::game_logic::host_production_buildable_command_residual::{
        CANMAKE_FACTORY_IS_DISABLED, CANMAKE_NO_MONEY, CANMAKE_NO_PREREQ, CANMAKE_OK,
        CANMAKE_QUEUE_FULL,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_barracks_template(&mut logic);
    ensure_test_infantry_template(&mut logic);

    let barracks = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    assert_eq!(logic.can_make_unit(barracks, "TestInfantry"), CANMAKE_OK);

    // No money.
    if let Some(p) = logic.get_player_mut(0) {
        p.resources.supplies = 0;
    }
    assert_eq!(
        logic.can_make_unit(barracks, "TestInfantry"),
        CANMAKE_NO_MONEY
    );
    assert!(!logic.enqueue_production(barracks, "TestInfantry".into()));

    if let Some(p) = logic.get_player_mut(0) {
        p.resources.supplies = 100_000;
    }
    // Disabled factory.
    if let Some(o) = logic.host_object_mut(barracks) {
        o.set_status_disabled_underpowered(true);
    }
    assert_eq!(
        logic.can_make_unit(barracks, "TestInfantry"),
        CANMAKE_FACTORY_IS_DISABLED
    );
    if let Some(o) = logic.host_object_mut(barracks) {
        o.set_status_disabled_underpowered(false);
    }

    // Queue full.
    for _ in 0..DEFAULT_PRODUCTION_QUEUE_LIMIT {
        assert!(logic.enqueue_production(barracks, "TestInfantry".into()));
    }
    assert_eq!(
        logic.can_make_unit(barracks, "TestInfantry"),
        CANMAKE_QUEUE_FULL
    );

    // Wrong factory type (vehicle at barracks).
    let mut veh = ThingTemplate::new("TestVehicleUnit");
    veh.add_kind_of(KindOf::Vehicle)
        .set_health(100.0)
        .set_cost(200, 0);
    logic.definitions.templates.insert("TestVehicleUnit".into(), veh);
    assert_eq!(
        logic.can_make_unit(barracks, "TestVehicleUnit"),
        CANMAKE_NO_PREREQ
    );
}

#[test]
fn can_make_unit_missing_or_dead_producer_is_no_prereq() {
    use crate::game_logic::host_production_buildable_command_residual::{
        CANMAKE_NO_PREREQ, CANMAKE_OK,
    };
    use crate::game_logic::{ObjectId, Team};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_barracks_template(&mut logic);
    ensure_test_infantry_template(&mut logic);
    if let Some(p) = logic.get_player_mut(0) {
        p.resources.supplies = 10_000;
    }
    let barracks = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    assert_eq!(logic.can_make_unit(barracks, "TestInfantry"), CANMAKE_OK);
    assert_eq!(
        logic.can_make_unit(ObjectId(0xDEAD), "TestInfantry"),
        CANMAKE_NO_PREREQ
    );
    if let Some(o) = logic.host_object_mut(barracks) {
        o.active_body_ledger.health.current = 0.0;
    }
    assert_eq!(
        logic.can_make_unit(barracks, "TestInfantry"),
        CANMAKE_NO_PREREQ
    );
}

#[test]
fn can_make_unit_reports_disabled_and_maxed_before_prereq() {
    use crate::game_logic::host_production_buildable_command_residual::{
        CANMAKE_FACTORY_IS_DISABLED, CANMAKE_MAXED_OUT_FOR_PLAYER, CANMAKE_NO_PREREQ,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_barracks_template(&mut logic);
    ensure_test_infantry_template(&mut logic);

    let barracks = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");

    // Missing prereq + disabled factory → FACTORY_IS_DISABLED (C++ order).
    if let Some(tmpl) = logic.definitions.templates.get_mut("TestInfantry") {
        tmpl.construction.buildable_status =
            crate::game_logic::host_production_buildable_command_residual::BSTATUS_NO;
    }
    if let Some(o) = logic.host_object_mut(barracks) {
        o.set_status_disabled_underpowered(true);
    }
    assert_eq!(
        logic.can_make_unit(barracks, "TestInfantry"),
        CANMAKE_FACTORY_IS_DISABLED
    );
    if let Some(o) = logic.host_object_mut(barracks) {
        o.set_status_disabled_underpowered(false);
    }

    // Missing prereq + maxed → MAXED_OUT (C++ does maxed before isPossibleToMakeUnit).
    if let Some(tmpl) = logic.definitions.templates.get_mut("TestInfantry") {
        tmpl.construction.max_simultaneous_of_type = 1;
    }
    let _ = logic.create_object("TestInfantry", Team::USA, glam::Vec3::new(10.0, 0.0, 0.0));
    assert_eq!(
        logic.can_make_unit(barracks, "TestInfantry"),
        CANMAKE_MAXED_OUT_FOR_PLAYER
    );

    // TECHTREE leftover override NO gates live can_make (no factory disable/maxed).
    if let Some(tmpl) = logic.definitions.templates.get_mut("TestInfantry") {
        tmpl.construction.max_simultaneous_of_type = 0;
        tmpl.construction.buildable_status =
            crate::game_logic::host_production_buildable_command_residual::BSTATUS_YES;
    }
    logic.set_buildable_status_override("TestInfantry", 2);
    assert_eq!(
        logic.can_make_unit(barracks, "TestInfantry"),
        CANMAKE_NO_PREREQ
    );
    logic.set_buildable_status_override("TestInfantry", 0);
}
