//! Campaign-popup ownership and callback order, not full campaign-playability acceptance.
use game_engine::common::common_services::CommonServicesScope;
use game_client_rust::core::game_client::{ClientInputAuthority, GameClient};
use game_client_rust::gui::callbacks::difficulty_select::*;
use game_client_rust::gui::campaign_launch_host_bridge::MenuWorldFacts;
use game_client_rust::gui::{GameWindow, WindowLayout, WindowMessage};
use game_engine::common::name_key_generator::NameKeyGenerator;
use std::{cell::RefCell, rc::Rc};
type Window = Rc<RefCell<GameWindow>>;
fn facts() -> MenuWorldFacts {
    MenuWorldFacts {
        script_engine_available: false,
        chat: None,
        game_mode: gamelogic::system::game_logic::GAME_NONE,
        client_frame: 0,
        logic_frame: 0,
        in_game: false,
        in_shell_game: false,
    }
}
fn id(name: &str) -> i32 {
    NameKeyGenerator::name_to_key(&format!("DifficultySelect.wnd:{name}")) as i32
}
fn client() -> GameClient {
    GameClient::new_with_input_authority(ClientInputAuthority::NativeHosted).unwrap()
}
struct Scene {
    layout: Rc<RefCell<WindowLayout>>,
    parent: Window,
}
fn scene(c: &mut GameClient, events: Rc<RefCell<Vec<&'static str>>>) -> Scene {
    c.with_window_event_effects(Some(facts()), |effects| {
        effects.with_manager(|manager, effects| {
            let parent = manager
                .create_window_with_id(None, 0, 0, 200, 200, id("DifficultySelectParent"), effects)
                .unwrap();
            parent
                .borrow_mut()
                .set_name("DifficultySelect.wnd:DifficultySelectParent");
            let e = events.clone();
            parent.borrow_mut().set_system_callback_with_message_sink(
                move |window, msg, a, b, effects| {
                    if msg == WindowMessage::Destroy {
                        e.borrow_mut().push("parent");
                    }
                    if msg == WindowMessage::InputFocus {
                        e.borrow_mut().push("focus");
                    }
                    difficulty_select_system(window, msg, a, b, effects)
                },
            );
            let layout = Rc::new(RefCell::new(WindowLayout::new(
                "Menus/DifficultySelect.wnd".into(),
            )));
            layout.borrow_mut().add_window(parent.clone());
            parent.borrow_mut().set_layout(Some(&layout));
            for name in [
                "ButtonOk",
                "ButtonCancel",
                "RadioButtonEasy",
                "RadioButtonMedium",
                "RadioButtonHard",
            ] {
                let w = manager
                    .create_window_with_id(Some(&parent), 0, 0, 20, 20, id(name), effects)
                    .unwrap();
                w.borrow_mut()
                    .set_name(&format!("DifficultySelect.wnd:{name}"));
                w.borrow_mut().set_layout(Some(&layout));
                let e = events.clone();
                w.borrow_mut()
                    .set_system_callback_with_message_sink(move |_, msg, _, _, _| {
                        if msg == WindowMessage::Destroy {
                            e.borrow_mut().push("child");
                        }
                        game_client_rust::gui::WindowMsgHandled::Handled
                    });
                layout.borrow_mut().add_window(w);
            }
            Scene { layout, parent }
        })
    })
}
fn init(c: &mut GameClient, s: &Scene) {
    c.with_window_event_effects(Some(facts()), |effects| {
        difficulty_select_init(&s.layout.borrow(), None, effects)
    });
}
fn select(c: &mut GameClient, s: &Scene, name: &str) {
    c.with_window_event_effects(Some(facts()), |effects| {
        let _ = s.parent.borrow_mut().send_system_message(
            WindowMessage::GadgetSelected,
            id(name) as usize,
            0,
            effects,
        );
    });
}
