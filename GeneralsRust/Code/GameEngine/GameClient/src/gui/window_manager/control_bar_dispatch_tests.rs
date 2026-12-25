//! Actual WND callback binding + hit-tested gadget input, with borrowed owners.
#[path = "camera_options_input_tests.rs"]
mod camera_options_input_tests;
use super::*;
use crate::gui::callbacks::control_bar_callbacks::ControlBarViewport;
use crate::gui::control_bar::{ControlBar, ControlBarStage};
use crate::gui::gadgets::PushButton;
use crate::gui::game_window::*;
use crate::gui::window_script::WindowDefinition;
use game_engine::common::name_key_generator::NameKeyGenerator;
use std::cell::RefCell;
use std::rc::Rc;

struct Viewport {
    width: u32,
    height: u32,
    view_height: i32,
    writes: Vec<i32>,
}
impl ControlBarViewport for Viewport {
    fn display_size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    fn set_height_px(&mut self, height: i32) {
        self.view_height = height;
        self.writes.push(height);
    }
}
fn click(
    manager: &mut WindowManager,
    button: &Rc<RefCell<GameWindow>>,
    bar: &mut ControlBar,
    viewport: &mut Viewport,
) {
    let (x, y) = button.borrow().get_screen_position();
    let (x, y) = (x + 5, y + 5);
    let data = (((y as u32) << 16) | ((x as u32) & 0xffff)) as WindowMsgData;
    let mut emitted_messages = Vec::new();
    let mut context = ControlBarInputContext {
            control_bar_observation:None,
            diplomacy_world: None,
            menu_audio: None,
            input_provenance: crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
            menus: None,
            ime:None,
            in_game_movies: None,
            script_display: None,
            window_videos: None,
            upgrade_tooltip: crate::gui::gui_callbacks::control_bar_popup_description::UpgradeTooltipSource::Standalone,
        replay_version: None,
        replay_menu: None,
        observer_roster: None,
        camera_options: None,
        control_bar: bar,
        viewport,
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
    for message in [WindowMessage::LeftDown, WindowMessage::LeftUp] {
        assert_eq!(
            manager.process_mouse_event_with_control_bar(message, x, y, data, &mut context),
            WindowInputReturnCode::Used
        );
    }
}
