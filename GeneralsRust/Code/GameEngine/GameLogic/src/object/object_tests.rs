use super::*;
use crate::system::engine_stores::{new_world_services, with_world_services};
use game_engine::common::crc::WordCrc;
use std::sync::atomic::Ordering;

fn detached(id: ObjectID) -> Object {
    Object::new_raw(
        Arc::new(DefaultThingTemplate::new("Observer".into())),
        id,
        ObjectStatusMaskType::none(),
        None,
    )
}

#[test]
fn passenger_and_disable_deadlines_use_the_bound_objects_clock() {
    let owner = new_world_services();
    let peer = new_world_services();
    let mut passenger = detached(17);
    passenger.bind_owner_world_for_test(&owner);
    owner
        .session_flags()
        .in_update_frame_plus_one
        .store(8, Ordering::Relaxed);
    peer.session_flags()
        .in_update_frame_plus_one
        .store(101, Ordering::Relaxed);

    with_world_services(&peer, || {
        passenger.set_contained_by(Some(29)).unwrap();
        assert_eq!(passenger.get_container_id(), Some(29));
        assert_eq!(passenger.get_contained_by_frame(), 7);
        passenger.set_disabled_until(DisabledType::Held, 9);
        passenger.check_disabled_status();
        assert!(passenger.is_disabled_by_type(DisabledType::Held));

        owner
            .session_flags()
            .in_update_frame_plus_one
            .store(10, Ordering::Relaxed);
        passenger.check_disabled_status();
        assert!(!passenger.is_disabled());
        passenger.set_contained_by_id(INVALID_ID).unwrap();
        assert!(!passenger.is_contained());
        assert_eq!(passenger.get_contained_by(), None);
        assert_eq!(passenger.get_contained_by_frame(), 0);
    });
}

#[test]
fn same_id_observers_have_independent_sight_and_crc_state() {
    fn crc(object: &Object) -> u32 {
        let mut crc = WordCrc::new();
        object.write_crc(&mut crc);
        crc.digest()
    }
    let mut first = detached(12);
    let second = detached(12);
    assert_eq!(first.get_shroud_clearing_range(), first.get_vision_range());
    assert_eq!(first.get_construction_percent(), CONSTRUCTION_COMPLETE);
    let original = crc(&second);
    assert_eq!(crc(&first), original);
    first.set_vision_range(300.0);
    assert_ne!(first.get_vision_range(), second.get_vision_range());
    assert_eq!(
        first.get_shroud_clearing_range(),
        second.get_shroud_clearing_range()
    );
    first.set_undetected_defector(true);
    first.set_captured(true);
    assert!(first.is_undetected_defector());
    assert!(first.is_captured());
    assert_ne!(crc(&first), original);
    assert_eq!(crc(&second), original);
    first.set_undetected_defector(false);
    assert!(first.is_captured());
    first.set_captured(false);
    assert_eq!(crc(&first), original);
}

#[test]
fn xfer_and_fresh_bodies_are_independent_and_helpers_are_not_duplicated() {
    let mut restored = Object::new_for_xfer_load(42, 50.0);
    let fresh = Object::new_test(42, 50.0);
    assert!(!Arc::ptr_eq(
        &restored.get_body().unwrap(),
        &fresh.get_body().unwrap()
    ));
    let order = |object: &Object| {
        object
            .get_behavior_modules()
            .iter()
            .map(|handle| {
                let mut handle = handle.clone();
                handle.access().unwrap().get_module_name().to_owned()
            })
            .collect::<Vec<_>>()
    };
    let helpers = order(&restored);
    assert!(!helpers.is_empty());
    assert_eq!(helpers, order(&fresh));
    restored.install_ctor_helpers(Some(false));
    assert_eq!(helpers, order(&restored));
}

#[test]
#[cfg(target_pointer_width = "64")]
fn object_storage_stays_within_budget() {
    // Keep transient weapon observations and per-interface scratch lists
    // out of every instance, including inert objects with no behaviors.
    assert!(
        size_of::<WeaponSet>() <= 96,
        "WeaponSet is {} bytes",
        size_of::<WeaponSet>()
    );
    assert!(
        size_of::<Object>() <= 1056,
        "Object is {} bytes",
        size_of::<Object>()
    );
}
