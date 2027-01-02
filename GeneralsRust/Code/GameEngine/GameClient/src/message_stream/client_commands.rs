//! Rules for messages that client UI code queues for the receiving world.
//!
//! The host turns mouse and keyboard input into orders itself. Only lifecycle
//! messages and orders raised by window callbacks travel through this stream.

use super::game_message::GameMessageType;
use crate::core::subsystems::InGameUISubsystem;
use crate::network::is_network_command_message;

/// Decide whether a queued message leaves the client. Accepted move orders also
/// mark their destination in `ui`.
pub(crate) fn admit(
    message: &GameMessageType,
    ui: &mut InGameUISubsystem,
    client_frame: u32,
) -> bool {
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

    // HintSpy.cpp:91-96: an accepted move order marks its destination.
    if let GameMessageType::DoMoveTo(position)
    | GameMessageType::DoAttackMoveTo(position)
    | GameMessageType::DoForceMoveTO(position)
    | GameMessageType::AddWaypoint(position) = message
    {
        ui.create_move_hint(position.clone(), position.clone(), 0, client_frame);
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
        let mut ui = InGameUISubsystem::default();
        for message in [
            GameMessageType::NewGame,
            GameMessageType::ClearGameData,
            GameMessageType::FrameTick(1),
            GameMessageType::DoMoveTo(Coord3D::new(1.0, 2.0, 3.0)),
        ] {
            assert!(admit(&message, &mut ui, 0), "{message:?}");
        }
    }

    #[test]
    fn client_only_messages_stay_in_the_client() {
        let mut ui = InGameUISubsystem::default();
        let click = GameMessageType::MouseLeftClick(
            IRegion2D { x: 0, y: 0, width: 0, height: 0 },
            0,
        );
        assert!(!admit(&click, &mut ui, 0));
        assert!(!admit(&GameMessageType::DoInvalidHint, &mut ui, 0));
    }

    #[test]
    fn disabled_input_stops_orders_but_not_the_match_teardown() {
        let mut ui = InGameUISubsystem::default();
        ui.set_input_enabled(false);
        let order = GameMessageType::DoMoveTo(Coord3D::new(1.0, 2.0, 3.0));
        assert!(!admit(&order, &mut ui, 0));
        assert!(admit(&GameMessageType::ClearGameData, &mut ui, 0));
        assert!(admit(&GameMessageType::FrameTick(1), &mut ui, 0));
    }
}
