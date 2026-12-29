use game_client_rust::core::game_client::{ClientInputAuthority, GameClient};
use game_client_rust::gui::WindowMessage;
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
fn interleaved_wnd_events_keep_cursor_and_tooltip_render_with_their_client() {
    use game_client_rust::input::MouseCursor;

    fn install(client: &mut GameClient, text: &'static str, cursor: MouseCursor) {
        client.input_mouse_mut().unwrap().set_visibility(true);
        client.with_window_event_effects(None, |effects| {
            effects.with_manager(|manager, effects| {
                let window = manager
                    .create_window(None, 0, 0, 100, 100, effects)
                    .unwrap();
                let mut window = window.borrow_mut();
                window.set_id(42);
                window.set_tooltip_callback(move |_, _, _, mouse| {
                    mouse.set_cursor(cursor);
                    mouse.set_cursor_tooltip(text.into(), Some(0), None, None);
                });
            });
        });
    }
    fn move_and_dispatch(client: &mut GameClient, x: i32, y: i32) {
        client
            .input_mouse_mut()
            .unwrap()
            .handle_mouse_move(x as f32, y as f32);
        client.with_window_event_effects(None, |effects| {
            effects.with_manager(|manager, effects| {
                manager.process_mouse_event(WindowMessage::MousePos, x, y, 0, effects);
            });
        });
    }
    fn draw(client: &mut GameClient) -> (MouseCursor, String, f32, f32) {
        let mouse = client.input_mouse_mut().unwrap();
        mouse.update();
        mouse.update();
        let info = mouse.compute_tooltip_draw_info(800.0, 600.0).unwrap();
        (mouse.get_cursor(), info.text, info.x, info.y)
    }

    let mut owner = MouseClient::new();
    let mut peer = MouseClient::new();
    owner.with(|client| install(client, "owner", MouseCursor::Selecting));
    peer.with(|client| install(client, "peer", MouseCursor::AttackObject));
    owner.with(|client| move_and_dispatch(client, 10, 15));
    peer.with(|client| move_and_dispatch(client, 30, 35));
    owner.with(|client| move_and_dispatch(client, 20, 25));
    assert_eq!(
        owner.with(draw),
        (MouseCursor::Selecting, "owner".into(), 40.0, 25.0)
    );
    assert_eq!(
        peer.with(draw),
        (MouseCursor::AttackObject, "peer".into(), 50.0, 35.0)
    );
    let moved_peer = Box::new(peer);
    drop(moved_peer);
    owner.with(|client| move_and_dispatch(client, 40, 45));
    assert_eq!(
        owner.with(draw),
        (MouseCursor::Selecting, "owner".into(), 60.0, 45.0)
    );
}

#[test]
fn generic_and_callback_tooltips_target_only_the_receiving_mouse() {
    let mut owner = MouseClient::new();
    let mut peer = MouseClient::new();
    for (client, text) in [(&mut owner, "owner"), (&mut peer, "peer")] {
        client.with(|client| {
            client.with_window_event_effects(None, |effects| {
                effects.with_manager(|manager, effects| {
                    let window = manager
                        .create_window(None, 0, 0, 100, 100, effects)
                        .unwrap();
                    window.borrow_mut().set_tooltip(text);
                    manager.process_mouse_event(WindowMessage::MousePos, 10, 10, 0, effects);
                });
            })
        });
    }
    assert_eq!(owner.tooltip(), "owner");
    assert_eq!(peer.tooltip(), "peer");
    peer.with(|client| {
        client.with_window_event_effects(None, |effects| {
            effects.with_manager(|manager, effects| {
                manager.destroy_all_windows(effects);
                let window = manager
                    .create_window(None, 0, 0, 100, 100, effects)
                    .unwrap();
                window.borrow_mut().set_tooltip_callback(|_, _, _, mouse| {
                    mouse.set_cursor_tooltip("callback peer".into(), Some(7), None, None);
                });
                manager.process_mouse_event(WindowMessage::MousePos, 10, 10, 0, effects);
            });
        })
    });
    assert_eq!(owner.tooltip(), "owner");
    assert_eq!(peer.tooltip(), "callback peer");
    drop(peer);
    assert_eq!(owner.tooltip(), "owner");
}

#[test]
fn receiving_device_mode_changes_only_its_own_mouse_limits() {
    let mut owner = MouseClient::new();
    let mut peer = MouseClient::new();
    for (client, width, height) in [(&mut owner, 800, 600), (&mut peer, 1024, 768)] {
        client.with(|client| {
            client.with_window_event_effects(None, |effects| {
                let (display, mouse) = effects.script_display_and_mouse();
                assert!(
                    game_client_rust::core::script_action_handler::apply_script_display_mode(
                        display, width, height, 32, true, mouse
                    )
                );
            })
        });
    }
    for client in [&mut owner, &mut peer] {
        client.with(|client| {
            client
                .input_mouse_mut()
                .unwrap()
                .handle_mouse_move(1000.0, 700.0)
        });
    }
    let position = |client: &mut GameClient| client.input_mouse().unwrap().state().position();
    assert_eq!(owner.with(position), (800.0, 600.0));
    assert_eq!(peer.with(position), (1000.0, 700.0));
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
