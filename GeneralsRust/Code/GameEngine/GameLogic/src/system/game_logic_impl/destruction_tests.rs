use super::*;
use crate::common::INVALID_ID;
use crate::system::engine_stores::{new_world_services, with_world_services};

fn actor(id: ObjectID) -> Arc<RwLock<Object>> {
    Arc::new(RwLock::new(Object::new_test(id, 100.0)))
}

#[test]
fn destruction_notifies_now_and_retires_only_the_receiving_actor_at_frame_end() {
    let world = new_world_services();
    let peer = new_world_services();
    let victim = actor(41);
    let other = actor(41);
    let driver = world.game_logic_mutex();
    world.object_registry().register_object(41, &victim);
    peer.object_registry().register_object(41, &other);
    with_world_services(&peer, || {
        world.destroy_logic_object(41);
        world.destroy_logic_object(41);
        assert!(victim.read().unwrap().is_destroyed());
        assert_eq!(victim.read().unwrap().get_id(), 41);
        assert!(Arc::ptr_eq(
            &world.object_registry().get_object(41).unwrap(),
            &victim
        ));
        driver.lock().unwrap().update(1, || None).unwrap();
        assert_eq!(victim.read().unwrap().get_id(), INVALID_ID);
        assert!(world.object_registry().get_object(41).is_none());
        assert!(!other.read().unwrap().is_destroyed());
        assert!(Arc::ptr_eq(
            &peer.object_registry().get_object(41).unwrap(),
            &other
        ));
    });
}

#[test]
fn queued_destruction_never_retires_a_replacement_with_the_same_id() {
    let world = new_world_services();
    let driver = world.game_logic_mutex();
    let original = actor(31);
    let replacement = actor(31);
    world.object_registry().register_object(31, &original);
    world.destroy_logic_object(31);
    world.object_registry().register_object(31, &replacement);
    driver.lock().unwrap().process_destroy_list().unwrap();
    assert_eq!(original.read().unwrap().get_id(), INVALID_ID);
    assert!(!replacement.read().unwrap().is_destroyed());
    assert!(Arc::ptr_eq(
        &world.object_registry().get_object(31).unwrap(),
        &replacement
    ));
}

#[test]
fn borrowed_destruction_does_not_relock_the_caller_or_lose_its_neighbors() {
    let mut logic = GameLogic::new();
    let victim = actor(12);
    for actor in [actor(11), Arc::clone(&victim), actor(13)] {
        logic.register_object(actor).unwrap();
    }
    assert_eq!(logic.get_all_object_ids(), &[13, 12, 11]);
    {
        let mut guard = victim.write().unwrap();
        logic.destroy_object_with_borrowed_owner(&mut guard);
        assert!(guard.is_destroyed());
    }
    logic.process_destroy_list().unwrap();
    assert_eq!(logic.get_all_object_ids(), &[13, 11]);
    assert!(logic.find_object_by_id(12).is_none());
    assert_eq!(victim.read().unwrap().get_id(), INVALID_ID);
}

#[test]
fn construction_silently_retires_overlapping_neutral_mines_only() {
    use crate::common::{DefaultThingTemplate, KindOf, ObjectStatusTypes};

    let world = new_world_services();
    let driver = world.game_logic_mutex();
    let scaffold = actor(10);
    let mut template = DefaultThingTemplate::new("Mine".into());
    template.add_kind_of(KindOf::Mine);
    let mine = Arc::new(RwLock::new(Object::new_test_from_template(
        11,
        100.0,
        Arc::new(template),
    )));
    let neighbor = actor(12);
    for handle in [&scaffold, &mine, &neighbor] {
        driver
            .lock()
            .unwrap()
            .register_object(Arc::clone(handle))
            .unwrap();
    }
    let mut logic = driver.lock().unwrap();
    {
        scaffold
            .write()
            .unwrap()
            .set_status(ObjectStatusTypes::UnderConstruction.into(), true);
    }
    assert!(mine.read().unwrap().is_destroyed());
    assert_eq!(mine.read().unwrap().get_health(), 100.0);
    logic.set_game_paused(true, false);
    logic.update(1, || None).unwrap();
    assert!(logic.find_object_by_id(11).is_some());
    logic.set_game_paused(false, false);
    logic.update(1, || None).unwrap();
    assert!(logic.find_object_by_id(11).is_none());
    assert!(logic.partition_manager().get_object_info(11).is_none());
    assert_eq!(logic.get_all_object_ids(), &[12, 10]);
    assert!(!neighbor.read().unwrap().is_destroyed());
}

#[test]
fn borrowed_die_callback_uses_its_owner_while_logic_is_locked_and_peer_is_active() {
    let world = new_world_services();
    let peer = new_world_services();
    let victim = actor(21);
    let other = actor(21);
    let driver = world.game_logic_mutex();
    let mut logic = driver.lock().unwrap();
    logic.register_object(Arc::clone(&victim)).unwrap();
    peer.object_registry().register_object(21, &other);
    with_world_services(&peer, || {
        crate::helpers::TheGameLogic::destroy_borrowed_object(&mut victim.write().unwrap());
    });
    assert!(victim.read().unwrap().is_destroyed());
    logic.process_destroy_list().unwrap();
    assert!(!world.object_registry().contains(21));
    assert!(!other.read().unwrap().is_destroyed());
}

#[test]
fn held_query_defers_notification_and_a_failed_drain_keeps_the_request() {
    let world = new_world_services();
    let driver = world.game_logic_mutex();
    let mut logic = driver.lock().unwrap();
    let victim = actor(22);
    logic.register_object(Arc::clone(&victim)).unwrap();
    assert!(logic.register_object(actor(22)).is_err());
    assert_eq!(logic.allocate_object_id(), 23);
    let query = victim.read().unwrap();
    logic.destroy_object(22);
    assert!(logic.update(1, || None).is_err());
    assert_eq!(logic.get_frame(), 0);
    drop(query);
    logic.update(1, || None).unwrap();
    assert_eq!(victim.read().unwrap().get_id(), INVALID_ID);
    assert_eq!(logic.get_object_count(), 0);
}
