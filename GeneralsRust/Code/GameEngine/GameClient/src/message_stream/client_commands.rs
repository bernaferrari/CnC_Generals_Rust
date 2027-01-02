//! Rules for messages that client UI code queues for the receiving world.
//!
//! The host turns mouse and keyboard input into orders itself. Only lifecycle
//! messages and orders raised by window callbacks travel through this stream.

use super::game_message::GameMessageType;
use crate::gui::ingame_ui::InGameUi;
use crate::network::is_network_command_message;

/// Decide whether a queued message leaves the client.
pub(crate) fn admit(message: &GameMessageType, ui: &InGameUi) -> bool {
    // CommandXlat.cpp:2322-2326: scripts that disable input stop every order.
    let ignores_input_lock = matches!(
        message,
        GameMessageType::ClearGameData
            | GameMessageType::DestroySelectedGroup(_)
            | GameMessageType::LogicCRC(_)
            | GameMessageType::SetReplayCamera(..)
            | GameMessageType::FrameTick(_)
    );
    if !ui.get_input_enabled() && !ignores_input_lock {
        return false;
    }

    // GameClientMessageDispatcher: nothing else leaves the client.
    is_network_command_message(message)
        || matches!(
            message,
            GameMessageType::NewGame
                | GameMessageType::ClearGameData
                | GameMessageType::FrameTick(_)
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message_stream::game_message::{Coord3D, IRegion2D};

    #[test]
    fn orders_and_lifecycle_messages_reach_the_world() {
        let ui = InGameUi::default();
        for message in [
            GameMessageType::NewGame,
            GameMessageType::ClearGameData,
            GameMessageType::FrameTick(1),
            GameMessageType::DoMoveTo(Coord3D::new(1.0, 2.0, 3.0)),
        ] {
            assert!(admit(&message, &ui), "{message:?}");
        }
    }

    #[test]
    fn client_only_messages_stay_in_the_client() {
        let ui = InGameUi::default();
        let click = GameMessageType::MouseLeftClick(
            IRegion2D { x: 0, y: 0, width: 0, height: 0 },
            0,
        );
        assert!(!admit(&click, &ui));
        assert!(!admit(&GameMessageType::DoInvalidHint, &ui));
    }

    #[test]
    fn disabled_input_stops_orders_but_not_the_match_teardown() {
        let mut ui = InGameUi::default();
        ui.set_input_enabled(false);
        let order = GameMessageType::DoMoveTo(Coord3D::new(1.0, 2.0, 3.0));
        assert!(!admit(&order, &ui));
        assert!(admit(&GameMessageType::ClearGameData, &ui));
        assert!(admit(&GameMessageType::FrameTick(1), &ui));
    }
}
