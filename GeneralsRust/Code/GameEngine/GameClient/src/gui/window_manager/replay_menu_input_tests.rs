//! Actual selected MessageBox WND notification retains its initiating replay.
use super::*;
use crate::gui::callbacks::control_bar_callbacks::ControlBarViewport;
use crate::gui::callbacks::message_box::WindowMessageBoxData;
use crate::gui::callbacks::replay_menu::ingress::{
    ReplayMenuOperation, ReplayMenuReceiver, ReplayPlayback,
};
use crate::gui::control_bar::ControlBar;
use crate::gui::gadgets::PushButton;
use crate::gui::game_window::*;
use crate::gui::window_script::WindowDefinition;
use game_engine::common::name_key_generator::NameKeyGenerator;

struct View;
impl ControlBarViewport for View {
    fn display_size(&self) -> (u32, u32) {
        (800, 600)
    }
    fn set_height_px(&mut self, _: i32) {}
}
#[derive(Default)]
struct Receiver(Vec<String>);
impl ReplayMenuReceiver for Receiver {
    fn version_differs(&mut self, _: &str) -> bool {
        panic!("confirmation must not recheck current menu")
    }
    fn playback_file(&mut self, filename: String) -> Result<(), String> {
        self.0.push(filename);
            Ok(())
    }
    fn restart(&mut self) -> Result<(), String> {
        self.0.push("restart".into());
            Ok(())
    }
}
fn select(
    manager: &mut WindowManager,
    button: &Rc<RefCell<GameWindow>>,
    allow_restart: bool,
) -> ReplayMenuOperation {
    let (x, y) = button.borrow().get_screen_position();
    let (x, y) = (x + 5, y + 5);
    let data = (((y as u32) << 16) | ((x as u32) & 0xffff)) as WindowMsgData;
    let mut operation = ReplayMenuOperation::new(allow_restart, crate::gui::window_manager::WindowManagerOwner::new().downgrade());
    let mut bar = ControlBar::new();
    let mut view = View;
    let mut emitted_messages = Vec::new();
    let mut menus = crate::gui::callbacks::menu_callbacks::MenuManager::new();
    let mut context = ControlBarInputContext {
            control_bar_observation:None,
            diplomacy_world: None,
            menu_audio: None,
            input_provenance: crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
            menus: Some(menus.receiving_menus(crate::core::game_client::ClientInputAuthority::NativeHosted)),
            ime:None,
            in_game_movies: None,
            script_display: None,
            window_videos: None,
            upgrade_tooltip: crate::gui::gui_callbacks::control_bar_popup_description::UpgradeTooltipSource::Standalone,
        replay_version: None,
        replay_menu: Some(&mut operation),
        camera_options: None,
        observer_roster: None,
        control_bar: &mut bar,
        viewport: &mut view,
        replay: false,
        game_ending: false,
        tooltips_disabled: false,
        cursor_mouse: None,
        emitted_messages: Some(&mut emitted_messages),
            campaign_manager: None,
            window_manager_owner: None,

                    client_frame: None,
            logic_frame: None,
            ui: None,
            menu_world: None,
            menu_host: None,
            main_menu: None,
    };
    for msg in [WindowMessage::LeftDown, WindowMessage::LeftUp] {
        assert_eq!(
            manager.process_mouse_event_with_control_bar(msg, x, y, data, &mut context),
            WindowInputReturnCode::Used
        );
    }
    drop(context);
    operation
}
