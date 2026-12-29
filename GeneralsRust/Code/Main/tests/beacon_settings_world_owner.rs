#[path = "common/beacon.rs"]
mod beacon;

use beacon::{remove, world};
use generals_main::command_executor::{
    host_beacon_caption, host_local_player_can_place_beacon, host_object_is_beacon,
};
use generals_main::command_system::CommandResult;
use generals_main::game_logic::{GameLogic, GameMode, PlayerTemplateIdentity};

fn place(logic: &mut GameLogic, x: f32, text: &str) -> CommandResult {
    beacon::place(logic, glam::Vec3::new(x, 0.0, 12.0), text)
}

#[test]
fn authored_beacon_cap_and_template_are_session_owned_through_admission_and_reset() {
    let one_root = tempfile::tempdir().unwrap();
    let two_root = tempfile::tempdir().unwrap();
    let mut one = world(one_root.path(), "one.map", "SignalGlyph", 1);
    let mut two = world(two_root.path(), "two.map", "RallyMarker", 2);

    assert!(place(&mut one, 11.0, "one") == CommandResult::Success);
    assert!(place(&mut two, 11.0, "two") == CommandResult::Success);
    let id = *one.host_objects().registered_keys().next().unwrap();
    assert_eq!(*two.host_objects().registered_keys().next().unwrap(), id);
    assert_eq!(
        one.host_object(id).unwrap().identity.template_name,
        "SignalGlyph"
    );
    assert_eq!(
        two.host_object(id).unwrap().identity.template_name,
        "RallyMarker"
    );
    assert!(host_object_is_beacon(&one, id));
    assert!(host_object_is_beacon(&two, id));
    assert_eq!(host_beacon_caption(&one, id).as_deref(), Some("one"));
    assert_eq!(host_beacon_caption(&two, id).as_deref(), Some("two"));
    assert!(!host_local_player_can_place_beacon(&one, 1));
    assert!(host_local_player_can_place_beacon(&two, 1));

    assert!(place(&mut one, 21.0, "overflow") == CommandResult::InvalidCommand);
    // C++ countObjectsByThingTemplate is called with ignoreDead=false. A
    // beacon retained as effectively dead and awaiting destruction still
    // consumes its authored slot until the owning store retires it.
    {
        let beacon = two.host_object_mut(id).unwrap();
        beacon.status.effectively_dead = true;
        beacon.status.death.started = true;
    }
    two.destroy_object(id).unwrap();
    assert!(two.host_object(id).is_some(), "destruction remains pending");
    assert!(host_local_player_can_place_beacon(&two, 1));
    assert!(place(&mut two, 21.0, "second") == CommandResult::Success);
    assert!(!host_local_player_can_place_beacon(&two, 1));
    assert!(place(&mut two, 26.0, "third") == CommandResult::InvalidCommand);
    assert!(remove(&mut one, id) == CommandResult::Success);
    assert!(
        one.host_object(id).unwrap().status.destroyed,
        "C++ destroyObject marks the beacon before deferred physical removal"
    );
    assert!(two.host_object(id).is_some());
    assert_eq!(host_beacon_caption(&two, id).as_deref(), Some("two"));

    // Restart preserves this receiving session's admitted application rule.
    assert!(
        one.start_new_game_with_player_template(
            GameMode::SinglePlayer,
            1,
            PlayerTemplateIdentity {
                template_name: "BeaconOwner".into(),
                template_index: None,
            },
        )
        .unwrap()
    );
    assert!(one.load_map(one_root.path().join("one.map").to_str().unwrap()));
    assert!(place(&mut one, 31.0, "after reset") == CommandResult::Success);
    assert!(place(&mut one, 41.0, "still capped") == CommandResult::InvalidCommand);
}
