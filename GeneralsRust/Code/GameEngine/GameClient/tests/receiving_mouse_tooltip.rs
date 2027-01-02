use game_client_rust::core::game_client::{ClientInputAuthority, GameClient};
use gamelogic::system::engine_stores::{WorldServices, new_world_services, with_world_services};
use std::sync::Arc;

/// Keep every input operation, including client teardown, in the receiving world.
struct MouseClient {
    world: Arc<WorldServices>,
    client: Option<GameClient>,
}

impl MouseClient {
    fn new() -> Self {
        let world = new_world_services();
        let client = with_world_services(&world, || {
            let mut client =
                GameClient::new_with_input_authority(ClientInputAuthority::NativeHosted).unwrap();
            client.init_input_subsystems().unwrap();
            client
        });
        Self {
            world,
            client: Some(client),
        }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut GameClient) -> R) -> R {
        with_world_services(&self.world, || f(self.client.as_mut().unwrap()))
    }

    fn tooltip(&mut self) -> String {
        self.with(|client| {
            client
                .input_mouse()
                .unwrap()
                .cursor_tooltip_state()
                .tooltip_text
                .clone()
        })
    }
}

impl Drop for MouseClient {
    fn drop(&mut self) {
        with_world_services(&self.world, || drop(self.client.take()));
    }
}

#[test]
fn native_hover_clear_updates_only_its_actual_client_mouse() {
    let mut owner = MouseClient::new();
    let mut peer = MouseClient::new();
    for (client, text) in [(&mut owner, "owner stale"), (&mut peer, "peer retained")] {
        client.with(|client| {
            client.set_in_game_ui_subsystem(
                game_client_rust::core::subsystems::InGameUISubsystem::default(),
            );
            client
                .input_mouse_mut()
                .unwrap()
                .set_cursor_tooltip(text.into(), Some(0), None, None);
        });
    }
    owner.with(|client| client.create_mouseover_hint(None, true, 17, &Default::default()));
    assert_eq!(owner.tooltip(), "");
    assert_eq!(peer.tooltip(), "peer retained");
    assert_eq!(
        owner.with(|client| client
            .in_game_ui_subsystem()
            .unwrap()
            .get_moused_over_drawable_id()),
        0
    );
}
