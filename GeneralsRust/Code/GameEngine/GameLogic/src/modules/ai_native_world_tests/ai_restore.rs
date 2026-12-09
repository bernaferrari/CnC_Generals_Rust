//! Actual cached serializer restores mood policy and links receiving definitions.
use super::*;
use std::io::Cursor;
fn ready_idle(game: &mut NativeMatch, frame: u32) {
    game.issue_enter(frame);
    let ai = game
        .source
        .read()
        .unwrap()
        .get_ai_update_interface()
        .unwrap();
    game.operate(frame + 1, |world| {
        ai.lock()
            .unwrap()
            .execute_command_with_world(
                &AiCommandParams::new(AiCommandType::Idle, CommandSourceType::FromScript),
                world,
            )
            .unwrap()
    });
}
