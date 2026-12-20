use super::*;
use crate::object::Object;
use crate::object::registry::OBJECT_REGISTRY;
use std::io::Cursor;
use std::sync::atomic::{AtomicU32, Ordering as AtomicOrdering};
use std::sync::{Arc, RwLock};

static NEXT_TEST_OBJECT_ID: AtomicU32 = AtomicU32::new(10_000);

fn next_test_object_id() -> ObjectID {
    NEXT_TEST_OBJECT_ID.fetch_add(1, AtomicOrdering::Relaxed)
}

fn create_test_flight_deck() -> FlightDeckBehavior {
    let object_id = next_test_object_id();

    let config = FlightDeckBehaviorModuleData {
        num_rows: 3,
        num_cols: 2,
        heal_amount: 1.0,
        approach_height: 50.0,
        landing_deck_height_offset: 10.0,
        ..Default::default()
    };

    FlightDeckBehavior::new(object_id, config)
}

fn local_member_dead(objects: &[&Object], id: ObjectID) -> bool {
    objects
        .iter()
        .find(|object| object.get_id() == id)
        .map(|object| object.is_effectively_dead())
        .unwrap_or(true)
}

fn create_owned_test_flight_deck() -> (FlightDeckBehavior, Object) {
    let id = next_test_object_id();
    let owner = Object::new_test(id, 100.0);
    let config = FlightDeckBehaviorModuleData {
        num_rows: 3,
        num_cols: 2,
        heal_amount: 1.0,
        approach_height: 50.0,
        landing_deck_height_offset: 10.0,
        ..Default::default()
    };
    (FlightDeckBehavior::new(id, config), owner)
}

fn register_test_object(object_id: ObjectID) -> Arc<RwLock<Object>> {
    let object = Arc::new(RwLock::new(Object::new_test(object_id, 100.0)));
    OBJECT_REGISTRY.register_object(object_id, &object);
    object
}

fn create_test_flight_deck_with_owner() -> (FlightDeckBehavior, Arc<RwLock<Object>>) {
    let owner_id = next_test_object_id();
    let owner = register_test_object(owner_id);
    let config = FlightDeckBehaviorModuleData {
        num_rows: 3,
        num_cols: 2,
        heal_amount: 1.0,
        approach_height: 50.0,
        landing_deck_height_offset: 10.0,
        ..Default::default()
    };

    let flight_deck = FlightDeckBehavior::new(owner_id, config);
    (flight_deck, owner)
}

#[test]
fn test_flight_deck_creation() {
    let flight_deck = create_test_flight_deck();
    let stats = flight_deck.get_statistics();

    assert_eq!(stats.total_parking_spaces, 6); // 3 * 2
    assert_eq!(stats.runway_count, 2);
    assert_eq!(stats.occupied_spaces, 0);
    assert_eq!(stats.available_spaces, 6);
}

#[test]
fn same_object_id_decks_keep_parking_and_healing_state_independent() {
    let config = FlightDeckBehaviorModuleData {
        num_rows: 2,
        num_cols: 1,
        ..Default::default()
    };
    let mut first = FlightDeckBehavior::new(44_444, config.clone());
    let second = FlightDeckBehavior::new(44_444, config);

    first.set_healee(55_555, true);

    assert_eq!(first.get_statistics().healing_count, 1);
    assert_eq!(second.get_statistics().healing_count, 0);
    assert_eq!(first.get_statistics().total_parking_spaces, 2);
    assert_eq!(second.get_statistics().total_parking_spaces, 2);
}


#[test]
fn test_parking_space_reservation() {
    let (mut flight_deck, owner) = create_owned_test_flight_deck();
    let mut info = SharedPPInfo::default();
    let jet_id = next_test_object_id();
    let mut jet = Object::new_test(jet_id, 100.0);

    let result = flight_deck
        .reserve_space_with_owner(&owner, &mut jet, 0.0, &mut info, 71, |_| true)
        .unwrap();
    assert!(result);

    let stats = flight_deck.get_statistics();
    assert_eq!(stats.occupied_spaces, 1);
    assert_eq!(stats.available_spaces, 5);
}

#[test]
fn test_runway_reservation() {
    let (mut flight_deck, owner) = create_owned_test_flight_deck();
    let mut info = SharedPPInfo::default();
    let jet_id = next_test_object_id();
    let mut jet = Object::new_test(jet_id, 100.0);
    let _ = flight_deck
        .reserve_space_with_owner(&owner, &mut jet, 0.0, &mut info, 71, |_| true)
        .unwrap();

    let result = flight_deck
        .reserve_runway_with_owner(&owner, jet_id, false, 72, |id| {
            id != jet.get_id() || jet.is_effectively_dead()
        })
        .unwrap(); // takeoff
    assert!(result);

    let reservation = flight_deck
        .get_runway_reservation_with_owner(
            &owner,
            0,
            SharedRunwayReservationType::Takeoff,
            72,
            |id| local_member_dead(&[&jet], id),
        )
        .unwrap();
    assert_eq!(reservation, jet_id);
}

#[test]
fn owned_runway_reservation_preserves_front_row_and_missing_dead_purge() {
    let (mut deck, owner) = create_owned_test_flight_deck();
    let mut first = Object::new_test(next_test_object_id(), 100.0);
    let mut second = Object::new_test(next_test_object_id(), 100.0);
    let mut back = Object::new_test(next_test_object_id(), 100.0);
    let mut info = SharedPPInfo::default();
    let first_id = first.get_id();
    let second_id = second.get_id();
    let back_id = back.get_id();
    assert!(
        deck.reserve_space_with_owner(&owner, &mut first, 0.0, &mut info, 71, |_| true)
            .unwrap()
    );
    assert!(
        deck.reserve_space_with_owner(&owner, &mut second, 0.0, &mut info, 71, |id| {
            local_member_dead(&[&first], id)
        })
        .unwrap()
    );
    assert!(
        deck.reserve_space_with_owner(&owner, &mut back, 0.0, &mut info, 71, |id| {
            local_member_dead(&[&first, &second], id)
        })
        .unwrap()
    );
    let alive = |id| local_member_dead(&[&first, &second, &back], id);
    assert!(
        !deck
            .reserve_runway_with_owner(&owner, back_id, false, 72, alive)
            .unwrap()
    );
    assert!(
        deck.reserve_runway_with_owner(&owner, back_id, true, 72, alive)
            .unwrap()
    );
    assert!(
        deck.reserve_runway_with_owner(&owner, first_id, false, 72, alive)
            .unwrap()
    );
    assert!(
        deck.reserve_runway_with_owner(&owner, first_id, false, 72, alive)
            .unwrap()
    );
    assert_eq!(
        deck.get_runway_reservation_with_owner(
            &owner,
            0,
            SharedRunwayReservationType::Takeoff,
            73,
            |id| local_member_dead(&[&first, &second, &back], id)
        )
        .unwrap(),
        first_id
    );
    assert!(
        deck.reserve_runway_with_owner(&owner, back_id, true, 73, |id| local_member_dead(
            &[&second, &back],
            id
        ))
        .unwrap()
    );
    assert_eq!(
        deck.get_runway_reservation_with_owner(
            &owner,
            0,
            SharedRunwayReservationType::Takeoff,
            74,
            |id| local_member_dead(&[&second, &back], id)
        )
        .unwrap(),
        INVALID_OBJECT_ID
    );
    assert!(!deck.has_reserved_space(first_id));
}

#[test]
fn test_space_release() {
    let (mut flight_deck, owner) = create_owned_test_flight_deck();
    let mut info = SharedPPInfo::default();
    let jet_id = next_test_object_id();
    let mut jet = Object::new_test(jet_id, 100.0);

    // Reserve space
    let _ = flight_deck
        .reserve_space_with_owner(&owner, &mut jet, 0.0, &mut info, 71, |_| true)
        .unwrap();
    assert!(flight_deck.has_reserved_space(jet_id));

    // Release space
    flight_deck
        .release_space_with_owner(&owner, &mut jet, 72, |id| id != jet_id)
        .unwrap();
    assert!(!flight_deck.has_reserved_space(jet_id));

    let stats = flight_deck.get_statistics();
    assert_eq!(stats.occupied_spaces, 0);
    assert_eq!(stats.available_spaces, 6);
}

#[test]
fn test_healing() {
    let mut flight_deck = create_test_flight_deck();

    flight_deck.set_healee(42, true);
    let stats = flight_deck.get_statistics();
    assert_eq!(stats.healing_count, 1);

    flight_deck.set_healee(42, false);
    let stats = flight_deck.get_statistics();
    assert_eq!(stats.healing_count, 0);
}

#[test]
fn test_exit_interface() {
    let mut flight_deck = create_test_flight_deck();

    let door = ModuleExitInterface::reserve_door_for_exit(&mut flight_deck, None, None);
    assert_eq!(door, ModuleExitDoorType::Door1);

    let result = ModuleExitInterface::exit(&mut flight_deck, 42);
    assert!(result);
}
