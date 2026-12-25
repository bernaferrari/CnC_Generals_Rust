//! Receiving menu/definition ownership, not complete Challenge campaign acceptance.
use game_engine::common::common_services::CommonServicesScope;
use game_client_rust::core::game_client::{ClientInputAuthority, GameClient};
use game_client_rust::gui::callbacks::challenge_menu::*;
use game_client_rust::gui::challenge_generals::ChallengeGenerals;
use game_client_rust::gui::{GameWindow, WindowLayout, WindowMessage, WindowWidget};
use game_engine::common::name_key_generator::NameKeyGenerator;
use std::{cell::RefCell, rc::Rc};
type Window = Rc<RefCell<GameWindow>>;
fn id(name: &str) -> i32 {
    NameKeyGenerator::name_to_key(&format!("ChallengeMenu.wnd:{name}")) as i32
}
struct Scene {
    layout: WindowLayout,
    parent: Window,
    generals: [Window; 2],
    play: Window,
}
fn scene(client: &mut GameClient) -> Scene {
    client.with_window_event_effects(None, |effects| {
        effects.with_manager(|manager, effects| {
            let parent = manager
                .create_window_with_id(None, 0, 0, 400, 400, id("ParentChallengeMenu"), effects)
                .unwrap();
            parent
                .borrow_mut()
                .set_system_callback_with_message_sink(challenge_menu_system);
            let mut layout = WindowLayout::new("Menus/ChallengeMenu.wnd".into());
            layout.add_window(parent.clone());
            let mut generals = Vec::new();
            let mut play = None;
            for name in [
                "ButtonPlay",
                "ButtonBack",
                "GadgetParent",
                "GeneralsBioParent",
                "BioPortrait",
                "BioNameEntry",
                "BioDOBEntry",
                "BioBirthplaceEntry",
                "BioStrategyEntry",
                "GeneralPosition0",
                "GeneralPosition1",
            ] {
                let window = manager
                    .create_window_with_id(Some(&parent), 0, 0, 40, 40, id(name), effects)
                    .unwrap();
                window
                    .borrow_mut()
                    .set_name(&format!("ChallengeMenu.wnd:{name}"));
                window.borrow_mut().set_owner(Some(&parent));
                if name.starts_with("GeneralPosition") {
                    window.borrow_mut().set_widget(WindowWidget::CheckBox(
                        game_client_rust::gui::gadgets::CheckBox::new(id(name) as u32, 0, 0, 40),
                    ));
                    generals.push(window.clone());
                }
                if name == "ButtonPlay" {
                    play = Some(window.clone());
                }
                layout.add_window(window);
            }
            {
                let mut generals = generals.into_iter();
                Scene {
                    layout,
                    parent,
                    generals: [generals.next().unwrap(), generals.next().unwrap()],
                    play: play.unwrap(),
                }
            }
        })
    })
}
fn checked(window: &Window) -> bool {
    match window.borrow().widget() {
        Some(WindowWidget::CheckBox(checkbox)) => checkbox.is_checked(),
        _ => panic!("authored general checkbox"),
    }
}
