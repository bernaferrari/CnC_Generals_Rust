//! PlayerList.cpp:66-75 indexes fixed slots, independent of admission order.
use super::*;
use crate::system::engine_stores::{new_world_services, with_world_services};

#[test]
fn player_access_uses_the_receiving_roster_even_while_the_player_is_borrowed() {
    let world = new_world_services();
    let peer = new_world_services();
    let player = Arc::new(RwLock::new(Player::new(3)));
    let other = Arc::new(RwLock::new(Player::new(3)));
    world.players().write().unwrap().add_player(player.clone());
    peer.players().write().unwrap().add_player(other.clone());
    let driver = world.game_logic_mutex();
    let mut logic = driver.lock().unwrap();
    with_world_services(&peer, || {
        let _borrow = player.write().unwrap();
        assert!(Arc::ptr_eq(&logic.get_player(3).unwrap(), &player));
        assert!(Arc::ptr_eq(&logic.get_player_mut(3).unwrap(), &player));
        assert!(logic.get_player(0).is_none());
        assert!(logic.get_player(u32::MAX).is_none());
        assert!(logic.get_player_mut(u32::MAX).is_none());
    });
    world.players().write().unwrap().clear();
    assert!(logic.get_player(3).is_none());
    assert!(Arc::ptr_eq(
        &peer
            .game_logic_mutex()
            .lock()
            .unwrap()
            .get_player(3)
            .unwrap(),
        &other
    ));
}

#[test]
fn rank_changes_apply_to_the_roster_that_drives_level_ups() {
    let world = new_world_services();
    let peer = new_world_services();
    let default = peer.players().read().unwrap().rank_level_limit();
    let driver = world.game_logic_mutex();
    let mut logic = driver.lock().unwrap();
    with_world_services(&peer, || {
        logic.set_rank_level_limit(0);
        assert_eq!(world.players().read().unwrap().rank_level_limit(), 1);
        logic.set_rank_level_limit(3);
        assert_eq!(world.players().read().unwrap().rank_level_limit(), 3);
    });
    assert_eq!(peer.players().read().unwrap().rank_level_limit(), default);
}

#[test]
fn local_player_switch_stamps_only_the_receiving_applications_commands() {
    use crate::helpers::ClientMetaEventPort;
    use game_engine::common::common_services::ApplicationChannels;
    use game_engine::common::message_stream::{GameMessage, GameMessageType};
    let world = Arc::new(WorldServices::in_application(Arc::new(
        ApplicationChannels::new(),
    )));
    let peer = Arc::new(WorldServices::in_application(Arc::new(
        ApplicationChannels::new(),
    )));
    let sender = || GameMessage::new(GameMessageType::ClearGameData).get_player_index();
    with_world_services(&peer, || {
        assert!(ClientMetaEventPort::new(&peer).set_local_player_index(6));
        assert!(ClientMetaEventPort::new(&world).set_local_player_index(2));
        assert_eq!(sender(), 6);
    });
    with_world_services(&world, || assert_eq!(sender(), 2));
}
