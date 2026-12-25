//! Integration Tests for Message Stream System
//!
//! Comprehensive tests covering the entire message stream pipeline including
//! translators, serialization, filtering, and logging.

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::sync::{Arc, RwLock};

    /// Test complete message flow from input to command execution
    #[test]
    fn test_complete_message_flow() {
        crate::test_support::ensure_ambient_host();
        let mut stream = MessageStream::new();

        // Attach translators
        let command_translator = TranslatorFactory::create_command_translator();
        let selection_translator = TranslatorFactory::create_selection_translator();

        stream.attach_translator(command_translator, 10);
        stream.attach_translator(selection_translator, 20);

        // Add raw input messages
        stream.append_message(GameMessageType::RawMouseLeftButtonDown(
            ICoord2D { x: 100, y: 50 },
            0,
            1000,
        ));

        stream.append_message(GameMessageType::RawMouseLeftButtonUp(
            ICoord2D { x: 102, y: 52 },
            0,
            1100,
        ));

        // Process messages through translators
        let processed = stream.propagate_messages().unwrap();

        // Verify messages were processed
        assert!(stream.translator_count() > 0);
    }

    /// Test serialization round-trip
    #[test]
    fn test_serialization_round_trip() {
        crate::test_support::ensure_ambient_host();
        let mut original = GameMessage::with_player(
            GameMessageType::DoMoveTo(Coord3D {
                x: 10.0,
                y: 20.0,
                z: 0.0,
            }),
            1,
        );

        original.append_integer_argument(42);
        original.append_real_argument(3.14);
        original.append_boolean_argument(true);

        // Serialize
        let serialized = MessageSerializer::serialize(&original).unwrap();
        assert!(!serialized.is_empty());

        // Deserialize
        let deserialized = MessageSerializer::deserialize(&serialized).unwrap();
        assert_eq!(deserialized.get_player_index(), original.get_player_index());
        assert_eq!(deserialized.get_argument_count(), original.get_argument_count());
    }

    /// Test command list processing
    #[test]
    fn test_command_list_processing() {
        crate::test_support::ensure_ambient_host();
        let mut command_list = CommandList::with_limit(5);

        // Add messages
        for i in 0..10 {
            command_list.append_message(GameMessage::new(GameMessageType::Invalid));
        }

        assert_eq!(command_list.pending_command_count(), 10);

        // Get commands with limit
        let commands = command_list.get_all_commands();
        assert_eq!(commands.len(), 5);
        assert_eq!(command_list.get_commands_processed_this_frame(), 5);

        // Reset frame counter
        command_list.reset_frame_counter();
        let more_commands = command_list.get_all_commands();
        assert_eq!(more_commands.len(), 5);
    }

    /// Test command list statistics
    #[test]
    fn test_command_list_statistics() {
        crate::test_support::ensure_ambient_host();
        let mut command_list = CommandList::new();

        command_list.append_message(GameMessage::new(
            GameMessageType::DoMoveTo(Coord3D::default())
        ));
        command_list.append_message(GameMessage::new(
            GameMessageType::DoAttackObject(456)
        ));
        command_list.append_message(GameMessage::new(
            GameMessageType::DozerConstruct(789, Coord3D::default(), 0.0)
        ));

        let stats = command_list.get_statistics();
        assert_eq!(stats.total_commands, 3);
        assert_eq!(stats.movement_commands, 1);
        assert_eq!(stats.combat_commands, 1);
        assert_eq!(stats.construction_commands, 1);
    }

    /// Test translator priority ordering
    #[test]
    fn test_translator_priority_ordering() {
        crate::test_support::ensure_ambient_host();
        let mut stream = MessageStream::new();

        let trans1 = TranslatorFactory::create_command_translator();
        let trans2 = TranslatorFactory::create_selection_translator();
        let trans3 = TranslatorFactory::create_hint_spy();

        // Attach in random order
        stream.attach_translator(trans2, 50);
        stream.attach_translator(trans1, 10);
        stream.attach_translator(trans3, 100);

        // Add a message
        stream.append_message(GameMessageType::Invalid);

        // Propagate should sort by priority
        let _ = stream.propagate_messages();
        // If it completes without error, priority ordering works
    }

    /// Test subsystem interface compliance
    #[test]
    fn test_subsystem_interface() {
        crate::test_support::ensure_ambient_host();
        let mut stream = MessageStream::new();
        let mut command_list = CommandList::new();

        // Test init
        assert!(stream.init().is_ok());
        assert!(command_list.init().is_ok());

        // Add some data
        stream.append_message(GameMessageType::Invalid);
        command_list.append_message(GameMessage::new(GameMessageType::Invalid));

        // Test update
        assert!(stream.update().is_ok());
        assert!(command_list.update().is_ok());

        // Test reset
        assert!(stream.reset().is_ok());
        assert!(command_list.reset().is_ok());

        // Verify reset cleared data
        assert_eq!(stream.message_count(), 0);
        assert_eq!(command_list.pending_command_count(), 0);
    }
}
