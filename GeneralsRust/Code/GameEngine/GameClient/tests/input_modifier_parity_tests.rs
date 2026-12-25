#![cfg(feature = "internal")]

use game_client_rust::core::subsystems::InGameUISubsystem;
use game_client_rust::input::{KeyCode, KeyModifiers};
use game_client_rust::message_stream::{
    GameMessage, GameMessageType, InputEvent, InputProcessor, ReceivingUi,
};
use std::time::Instant;

fn no_window_query(_x: i32, _y: i32, _ui: &mut ReceivingUi<'_>) -> bool {
    false
}

fn has_message(
    messages: &[game_client_rust::message_stream::GameMessage],
    expected: GameMessageType,
) -> bool {
    messages
        .iter()
        .any(|message| *message.get_type() == expected)
}

