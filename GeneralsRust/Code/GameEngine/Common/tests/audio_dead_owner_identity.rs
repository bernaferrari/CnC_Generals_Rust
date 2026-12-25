use std::sync::Arc;

use game_engine::common::audio::Coord3D;
use game_engine::common::audio::audio_event_rts::AudioEventRts;

#[test]
fn retired_audio_owner_stops_resolving_without_retiring_peer_identity() {
    let owner = Arc::new(());
    let peer = Arc::new(());
    let mut first = AudioEventRts::new();
    let mut second = AudioEventRts::new();
    let first_position = Coord3D {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    let second_position = Coord3D {
        x: 4.0,
        y: 5.0,
        z: 6.0,
    };
    first.set_receiving_object_spatial_owner(7, &owner, first_position);
    second.set_receiving_object_spatial_owner(7, &peer, second_position);
    drop(owner);

    // C++ getCurrentPosition (AudioEventRTS.cpp:737-740) keeps returning the
    // last pose for OT_Dead — never NULL — so the sample finishes its Decay.
    assert_eq!(first.get_current_position().copied(), Some(first_position));
    assert!(first.is_dead());
    assert_eq!(first.get_current_position().copied(), Some(first_position));
    assert_eq!(
        second.get_current_position().copied(),
        Some(second_position)
    );
    assert!(!second.is_dead());
}

