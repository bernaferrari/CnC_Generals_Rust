//! Message order and the application stream.

use super::*;

#[test]
fn test_global_message_stream() {
    // Test that we can get the global stream
    let stream1 = get_message_stream();
    let stream2 = get_message_stream();

    // Both should point to the same instance
    assert!(Arc::ptr_eq(&stream1, &stream2));

    // Test convenience functions
    assert!(append_message_to_stream(GameMessageType::Invalid).is_ok());
    assert!(stream_contains_message_type(&GameMessageType::Invalid).unwrap());
    assert!(!stream_contains_message_type(&GameMessageType::NewGame).unwrap());
}
#[test]
fn meta_demo_instant_quit_appends_to_stream_like_winmain() {
    // hq-x14su / C++ WinMain.cpp:361,373 append MSG_META_DEMO_INSTANT_QUIT.
    // Platform push_message maps MetaInstantQuit -> MetaDemoInstantQuit via
    // append_message_to_stream; this proves the stream receives it.
    let stream = get_message_stream();
    {
        let mut guard = stream.write().unwrap();
        *guard = MessageStream::new();
    }
    assert!(append_message_to_stream(GameMessageType::MetaDemoInstantQuit).is_ok());
    assert!(
        stream_contains_message_type(&GameMessageType::MetaDemoInstantQuit).unwrap(),
        "close/session-end must deliver MetaDemoInstantQuit onto the stream"
    );
}

#[test]
fn taking_messages_keeps_their_order_and_empties_the_stream() {
    let mut stream = MessageStream::new();
    stream.append_message(GameMessageType::NewGame);
    stream.append_message(GameMessageType::FrameTick(3));
    let types: Vec<_> = stream.take_messages().iter().map(|m| m.get_type().clone()).collect();
    assert_eq!(types, [GameMessageType::NewGame, GameMessageType::FrameTick(3)]);
    assert_eq!(stream.message_count(), 0);
}
