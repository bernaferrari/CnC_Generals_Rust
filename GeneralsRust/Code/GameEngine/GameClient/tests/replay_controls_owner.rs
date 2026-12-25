//! Replay recorder controls are applied to the receiving client's WND tree.
use game_engine::common::common_services::CommonServicesScope;
use game_client_rust::core::game_client::GameClient;
use game_client_rust::gui::GameWindow;
use game_engine::common::name_key_generator::NameKeyGenerator;
use std::{cell::RefCell, rc::Rc};

const PARENT_REPLAY_CONTROL: &str = "ReplayControl.wnd:ParentReplayControl";

fn replay_control_window(client: &mut GameClient) -> Rc<RefCell<GameWindow>> {
    let id = NameKeyGenerator::name_to_key(PARENT_REPLAY_CONTROL) as i32;
    client.with_window_event_effects(None, |effects| {
        effects.with_manager(|manager, effects| {
            manager
                .create_window_with_id(None, 0, 0, 180, 32, id, effects)
                .expect("create receiving replay-controls window")
        })
    })
}

