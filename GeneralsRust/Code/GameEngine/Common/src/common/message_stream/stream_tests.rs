//! Message propagation order, routing, and translator registration.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

struct TestTranslator {
    id: String,
    call_count: AtomicUsize,
    should_destroy: bool,
}

impl TestTranslator {
    fn new(id: &str, should_destroy: bool) -> Self {
        Self {
            id: id.to_string(),
            call_count: AtomicUsize::new(0),
            should_destroy,
        }
    }

    fn get_call_count(&self) -> usize {
        self.call_count.load(Ordering::SeqCst)
    }
}

impl GameMessageTranslator for TestTranslator {
    fn translate_game_message(&mut self, _msg: &GameMessage) -> GameMessageDisposition {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        if self.should_destroy {
            GameMessageDisposition::DestroyMessage
        } else {
            GameMessageDisposition::KeepMessage
        }
    }
}

#[test]
fn test_message_propagation() {
    let mut stream = MessageStream::new();

    let translator1 = Arc::new(RwLock::new(TestTranslator::new("keeper", false)));
    let translator2 = Arc::new(RwLock::new(TestTranslator::new("destroyer", true)));

    // Attach in reverse priority order to test sorting
    stream.attach_translator(translator2.clone(), 20); // Higher priority, runs later
    stream.attach_translator(translator1.clone(), 10); // Lower priority, runs first

    // Add some messages
    stream.append_message(GameMessageType::Invalid);
    stream.append_message(GameMessageType::NewGame);

    assert_eq!(stream.message_count(), 2);

    // Propagate messages
    let completed_messages = stream.propagate_messages().unwrap();

    // Both translators should have been called for each message
    assert_eq!(translator1.read().unwrap().get_call_count(), 2);
    assert_eq!(translator2.read().unwrap().get_call_count(), 2);

    // Since translator2 destroys messages, no messages should remain
    assert_eq!(completed_messages.len(), 0);
}

#[test]
fn test_message_propagation_keep() {
    let mut stream = MessageStream::new();

    let translator1 = Arc::new(RwLock::new(TestTranslator::new("keeper1", false)));
    let translator2 = Arc::new(RwLock::new(TestTranslator::new("keeper2", false)));

    stream.attach_translator(translator1.clone(), 10);
    stream.attach_translator(translator2.clone(), 20);

    stream.append_message(GameMessageType::Invalid);

    let completed_messages = stream.propagate_messages().unwrap();

    // Both translators should have been called
    assert_eq!(translator1.read().unwrap().get_call_count(), 1);
    assert_eq!(translator2.read().unwrap().get_call_count(), 1);

    // Message should be kept
    assert_eq!(completed_messages.len(), 1);
}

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
fn test_priority_ordering() {
    let mut stream = MessageStream::new();

    let high_priority = Arc::new(RwLock::new(TestTranslator::new("high", false)));
    let low_priority = Arc::new(RwLock::new(TestTranslator::new("low", false)));
    let medium_priority = Arc::new(RwLock::new(TestTranslator::new("medium", false)));

    // Attach in random order
    stream.attach_translator(medium_priority.clone(), 50);
    stream.attach_translator(high_priority.clone(), 10); // Should run first
    stream.attach_translator(low_priority.clone(), 100); // Should run last

    stream.append_message(GameMessageType::Invalid);
    let _result = stream.propagate_messages().unwrap();

    // All should have been called exactly once
    assert_eq!(high_priority.read().unwrap().get_call_count(), 1);
    assert_eq!(medium_priority.read().unwrap().get_call_count(), 1);
    assert_eq!(low_priority.read().unwrap().get_call_count(), 1);
}

struct EmittingTranslator {
    emit_on: GameMessageType,
    emitted: GameMessageType,
    seen: Vec<GameMessageType>,
}

impl GameMessageTranslator for EmittingTranslator {
    fn translate_game_message(&mut self, _msg: &GameMessage) -> GameMessageDisposition {
        panic!("emitting translator requires its receiving sink")
    }
    fn translate_game_message_with_context(
        &mut self,
        msg: &GameMessage,
        _client: TranslatorClientObservation,
        _dispatch: &mut WindowInputDispatchFn<'_>,
        emitted: &mut Vec<GameMessage>,
        _pick_view: Option<&TranslatorPickObjectView>,
        _ui: &mut dyn std::any::Any,
        _drawable_owner: Option<&mut dyn std::any::Any>,
    ) -> GameMessageDisposition {
        self.seen.push(msg.get_type().clone());
        if std::mem::discriminant(msg.get_type()) == std::mem::discriminant(&self.emit_on) {
            emitted.push(GameMessage::new(self.emitted.clone()));
        }
        GameMessageDisposition::KeepMessage
    }
}

/// C++ MessageStream.cpp:1059-1081 — translator-outer, message-inner.
/// A message appended during translator A's pass is seen by later iterations
/// of that same pass, then by translator B.
#[test]
fn detaching_stale_registrations_preserves_other_owners_across_reset() {
    let mut stream = MessageStream::new();
    let handler = || Arc::new(RwLock::new(TestTranslator::new("handler", false)));
    let old = stream.attach_translator(handler(), 10);
    stream.reset().unwrap();
    stream.attach_translator(handler(), 10);
    let current = stream.attach_translator(handler(), 20);
    stream.detach_translators(&[old, current]);
    assert_eq!(stream.translator_count(), 1);
}

#[test]
fn propagate_is_translator_major_and_same_pass_sees_appended() {
    let mut stream = MessageStream::new();
    let first = Arc::new(RwLock::new(EmittingTranslator {
        emit_on: GameMessageType::Invalid,
        emitted: GameMessageType::NewGame,
        seen: Vec::new(),
    }));
    let second = Arc::new(RwLock::new(EmittingTranslator {
        emit_on: GameMessageType::ClearGameData,
        emitted: GameMessageType::ClearGameData,
        seen: Vec::new(),
    }));
    stream.attach_translator(first.clone(), 10);
    stream.attach_translator(second.clone(), 20);
    stream.append_message(GameMessageType::Invalid);

    let survivors = stream.propagate_messages().unwrap();
    assert_eq!(survivors.len(), 2);

    let first_seen = first.read().unwrap().seen.clone();
    let second_seen = second.read().unwrap().seen.clone();
    assert_eq!(
        first_seen,
        vec![GameMessageType::Invalid, GameMessageType::NewGame],
        "same translator pass must see messages it appended (MessageStream.cpp:1062-1081)"
    );
    assert_eq!(
        second_seen,
        vec![GameMessageType::Invalid, GameMessageType::NewGame],
        "later translators must see survivors including same-pass appends"
    );
}

#[test]
fn menu_owner_host_yield_releases_message_and_reset_discards_old_tail() {
    if matches!(
        crate::test_process::run_bounded(
            module_path!(),
            "menu_owner_host_yield_releases_message_and_reset_discards_old_tail"
        ),
        crate::test_process::TestProcess::ParentVerified
    ) {
        return;
    }
    let mut stream = MessageStream::new();
    let first = Arc::new(RwLock::new(EmittingTranslator {
        emit_on: GameMessageType::Invalid,
        emitted: GameMessageType::NewGame,
        seen: Vec::new(),
    }));
    let second = Arc::new(RwLock::new(EmittingTranslator {
        emit_on: GameMessageType::ClearGameData,
        emitted: GameMessageType::ClearGameData,
        seen: Vec::new(),
    }));
    // The second translator must not emit during this regression test.
    second.write().unwrap().emit_on = GameMessageType::LogicCRC(99);
    stream.attach_translator(first.clone(), 10);
    stream.attach_translator(second.clone(), 20);
    stream.append_message(GameMessageType::Invalid);
    stream.append_message(GameMessageType::LogicCRC(7));
    let cursor = match stream
        .propagate_messages_until_host_boundary(
            &mut |_, _, _| None,
            None,
            &mut || true,
            &mut || Some(TranslatorClientObservation::default()),
            &mut (),
            None,
            None,
        )
        .unwrap()
    {
        PropagationProgress::HostBoundary(cursor) => cursor,
        PropagationProgress::Complete(_) => {
            panic!("source message must yield before the old tail")
        }
    };
    assert_eq!(first.read().unwrap().seen, vec![GameMessageType::Invalid]);
    assert!(second.read().unwrap().seen.is_empty());
    stream.clear_messages();
    stream.append_message(GameMessageType::ClearGameData);
    let complete = stream
        .propagate_messages_until_host_boundary(
            &mut |_, _, _| None,
            Some(cursor.after_world_reset()),
            &mut || false,
            &mut || Some(TranslatorClientObservation::default()),
            &mut (),
            None,
            None,
        )
        .unwrap();
    let PropagationProgress::Complete(messages) = complete else {
        panic!("resumed source pass did not finish");
    };
    assert_eq!(messages.len(), 1);
    assert_eq!(
        first.read().unwrap().seen,
        vec![GameMessageType::Invalid, GameMessageType::ClearGameData]
    );
    assert_eq!(
        second.read().unwrap().seen,
        vec![GameMessageType::ClearGameData]
    );
}
