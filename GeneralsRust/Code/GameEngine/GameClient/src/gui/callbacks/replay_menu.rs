//! ReplayMenu.cpp callback port.

use crate::game_text::GameText;
use crate::gui::shell::replay_menu::ReplayMenu as ShellReplayMenu;
use crate::gui::{
    Color as WindowColor, GLM_DOUBLE_CLICKED, GameWindow, KeyModifiers, WindowLayout,
    WindowMessage, WindowMsgData, WindowMsgHandled, message_box_ok, message_box_yes_no,
    queue_shell_pop, queue_shell_shutdown_complete, show_shell_map_if_available,
    write_input_focus_response,
};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::recorder::{init_recorder, with_recorder, with_recorder_mut};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

const KEY_ESC: usize = 0x1B;
const KEY_STATE_UP: usize = 0x0001;

pub(crate) struct ReplayMenuState {
    parent_id: i32,
    gadget_parent_id: i32,
    button_load_id: i32,
    button_back_id: i32,
    button_delete_id: i32,
    button_copy_id: i32,
    listbox_id: i32,
    parent: Option<Weak<RefCell<GameWindow>>>,
    listbox_window: Option<Rc<RefCell<GameWindow>>>,
    menu: ShellReplayMenu,
    is_shutting_down: bool,
    initial_gadget_delay: i32,
    just_entered: bool,
}

impl ReplayMenuState {
    pub(crate) fn refresh_receiving_policy(
        &mut self,
        inputs: &crate::gui::shell::replay_menu::ReplayMenuInputs,
    ) -> Result<(), &'static str> {
        if !self.menu.refresh_receiving_version_policy(inputs)? {
            return Ok(());
        }
        // Refresh only presentation colors. Never clear/repopulate the active
        // gadget, lose its selected filename, or interrupt a Down/Up operation.
        if let Some(window) = self.listbox_window.as_ref() {
            let mut window = window.borrow_mut();
            if let Some(list) = window.list_box_mut() {
                for (row, entry) in self.menu.get_replay_list().iter().enumerate() {
                    let color = WindowColor::new(
                        entry.color.r,
                        entry.color.g,
                        entry.color.b,
                        entry.color.a,
                    );
                    let _ = list.set_item_color(row, color);
                    for column in 0..4 {
                        let _ = list.set_item_column_color(row, column, Some(color));
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn new_owned(inputs: crate::gui::shell::replay_menu::ReplayMenuInputs) -> Self {
        Self::with_menu(ShellReplayMenu::new_owned(inputs))
    }

    pub(crate) fn new() -> Self {
        let (replay_dir, replay_ext) = replay_dir_and_ext();
        Self::with_menu(ShellReplayMenu::new(replay_dir, replay_ext))
    }

    fn with_menu(menu: ShellReplayMenu) -> Self {
        Self {
            parent_id: 0,
            gadget_parent_id: 0,
            button_load_id: 0,
            button_back_id: 0,
            button_delete_id: 0,
            button_copy_id: 0,
            listbox_id: 0,
            parent: None,
            listbox_window: None,
            menu,
            is_shutting_down: false,
            initial_gadget_delay: 2,
            just_entered: false,
        }
    }
}

// The application WindowManager owns the menu. Compatibility callbacks resolve
// that manager; native selected actions receive it directly and never use TLS.
fn replay_menu_state(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> Rc<RefCell<ReplayMenuState>> {
    let mut state = None;
    (|manager: &mut crate::gui::window_manager::WindowManager| {
        state = Some(manager.replay_menu_state())
    })(receiving_manager);
    state.expect("ReplayMenu manager operation must not re-enter")
}

fn replay_menu_layout_state(layout: &WindowLayout) -> Option<Rc<RefCell<ReplayMenuState>>> {
    layout.windows().iter().find_map(|window| {
        window
            .borrow()
            .get_user_data::<Rc<RefCell<ReplayMenuState>>>()
            .cloned()
    })
}

#[path = "replay_menu/ingress.rs"]
pub mod ingress;

fn name_to_id(name: &str) -> i32 {
    NameKeyGenerator::name_to_key(name) as i32
}

fn replay_dir_and_ext() -> (PathBuf, String) {
    init_recorder();
    with_recorder(|recorder| {
        (
            recorder.replay_dir(),
            recorder.replay_extension().to_string(),
        )
    })
    .unwrap_or_else(|| (PathBuf::from("Replays"), ".rep".to_string()))
}

fn sync_selected_index(state: &mut ReplayMenuState) {
    let Some(listbox) = state.listbox_window.as_ref() else {
        return;
    };
    let mut guard = listbox.borrow_mut();
    let Some(widget) = guard.list_box_mut() else {
        return;
    };
    let selected = widget
        .selected_indices()
        .first()
        .copied()
        .map(|idx| idx as i32);
    state.menu.set_selected_index(selected.unwrap_or(-1));
}

fn selected_replay_row_for_double_click(state: &mut ReplayMenuState) -> Option<i32> {
    let selected = state
        .listbox_window
        .as_ref()
        .and_then(|listbox| {
            let guard = listbox.borrow();
            guard.widget().and_then(|widget| match widget {
                crate::gui::WindowWidget::ListBox(listbox) => {
                    listbox.selected_indices().first().copied()
                }
                _ => None,
            })
        })
        .map(|idx| idx as i32);
    if let Some(row) = selected {
        state.menu.set_selected_index(row);
    }
    selected
}

fn populate_replay_listbox(state: &mut ReplayMenuState) {
    let Some(listbox) = state.listbox_window.as_ref() else {
        return;
    };
    let mut guard = listbox.borrow_mut();
    let Some(widget) = guard.list_box_mut() else {
        return;
    };

    widget.clear();
    for entry in state.menu.get_replay_list() {
        let color = WindowColor::new(entry.color.r, entry.color.g, entry.color.b, entry.color.a);
        let row = widget.add_item_with_data_and_color(0, &entry.name, None, Some(color));
        let _ = widget.set_item_column_data(
            row,
            1,
            crate::gui::gadgets::ListBoxItemData::Text(entry.date.clone()),
        );
        let _ = widget.set_item_column_color(row, 1, Some(color));
        let _ = widget.set_item_column_data(
            row,
            2,
            crate::gui::gadgets::ListBoxItemData::Text(entry.version.clone()),
        );
        let _ = widget.set_item_column_color(row, 2, Some(color));
        let _ = widget.set_item_column_data(
            row,
            3,
            crate::gui::gadgets::ListBoxItemData::Text(entry.map.clone()),
        );
        let _ = widget.set_item_column_color(row, 3, Some(color));
    }

    let selected = state.menu.get_selected_index();
    if selected >= 0 {
        let _ = widget.select_index(selected as usize, KeyModifiers::none());
    } else if !state.menu.get_replay_list().is_empty() {
        let _ = widget.select_index(0, KeyModifiers::none());
        state.menu.set_selected_index(0);
    }
}

fn playback_replay_row_direct(
    state_handle: Rc<RefCell<ReplayMenuState>>,
    row_selected: i32,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if row_selected < 0 {
        return;
    }
    let state = state_handle.borrow();
    let playback = ingress::ReplayPlayback::captured(
        state.menu.get_replay_filename_from_listbox(row_selected),
        state.parent.clone(),
        effects
            .window_manager_owner
            .expect("replay requires receiving tree")
            .downgrade(),
    );
    drop(state);
    effects.queue_compatibility_replay(ingress::ReplayMenuStep::Playback(playback));
}

fn playback_selected_replay(
    state_handle: Rc<RefCell<ReplayMenuState>>,
    ignore_version: bool,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let mut state = state_handle.borrow_mut();
    sync_selected_index(&mut state);
    let step = match state.menu.selected_replay_filename() {
        Ok(filename) => {
            let playback = ingress::ReplayPlayback::captured(
                filename,
                state.parent.clone(),
                effects
                    .window_manager_owner
                    .expect("replay requires receiving tree")
                    .downgrade(),
            );
            if ignore_version {
                ingress::ReplayMenuStep::Playback(playback)
            } else {
                ingress::ReplayMenuStep::CheckVersion(playback)
            }
        }
        Err(_) => ingress::ReplayMenuStep::NoSelection,
    };
    drop(state);
    effects.queue_compatibility_replay(step);
}

fn confirm_replay_file(
    state_handle: Rc<RefCell<ReplayMenuState>>,
    delete: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let selection = {
        let mut state = state_handle.borrow_mut();
        sync_selected_index(&mut state);
        state.menu.selected_replay_filename()
    };
    let Ok(filename) = selection else {
        let _ = message_box_ok(
            &receiving_manager.fetch_game_text("GUI:NoFileSelected"),
            &receiving_manager.fetch_game_text("GUI:PleaseSelectAFile"),
            None,
            receiving_manager,
            effects,
        );
        return;
    };
    let (title, question) = if delete {
        ("GUI:DeleteFile", "GUI:AreYouSureDelete")
    } else {
        ("GUI:CopyReplay", "GUI:AreYouSureCopy")
    };
    let target = filename.clone();
    let yes: super::message_box::MessageBoxFunc = Box::new(move |effects| {
        let mut state = state_handle.borrow_mut();
        let result = state.menu.apply_file_action(&target, delete);
        if delete {
            populate_replay_listbox(&mut state);
        }
        if let Err(error) = result {
            // Let the confirmation release its borrowed parent before opening
            // another modal. ReplayMenu.cpp:593–656 reports filesystem errors.
            let detail = format!("{target}\n{error}");
            effects.queue_window_operation(move |manager, effects| {
                let _ = message_box_ok(
                    &manager.fetch_game_text("GUI:Error"), &detail, None, manager, effects,
                );
            });
        }
    });
    if let Some(dialog) = message_box_yes_no(
        &receiving_manager.fetch_game_text(title),
        &receiving_manager.fetch_game_text(question),
        Some(yes), None, receiving_manager, effects,
    ) {
        super::message_box::WindowMessageBoxData::bind_replay_file(&dialog.borrow(), filename, delete);
    }
}

pub fn replay_menu_init(
    layout: &WindowLayout,
    _user_data: Option<&dyn std::any::Any>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let state_handle = replay_menu_layout_state(layout)
        .unwrap_or_else(|| effects.with_manager(|manager, _effects| replay_menu_state(manager)));
    let mut state = state_handle.borrow_mut();

    state.parent_id = name_to_id("ReplayMenu.wnd:ParentReplayMenu");
    state.gadget_parent_id = name_to_id("ReplayMenu.wnd:GadgetParent");
    state.button_load_id = name_to_id("ReplayMenu.wnd:ButtonLoadReplay");
    state.button_back_id = name_to_id("ReplayMenu.wnd:ButtonBack");
    state.button_delete_id = name_to_id("ReplayMenu.wnd:ButtonDeleteReplay");
    state.button_copy_id = name_to_id("ReplayMenu.wnd:ButtonCopyReplay");
    state.listbox_id = name_to_id("ReplayMenu.wnd:ListboxReplayFiles");
    state.menu.init();
    state.is_shutting_down = false;
    state.just_entered = true;
    state.initial_gadget_delay = 2;

    effects.with_manager(|manager, effects| {
        let parent = manager.get_window_by_id(state.parent_id);
        if let Some(parent) = parent.as_ref() {
            parent.borrow_mut().set_user_data(state_handle.clone());
        }
        state.parent = parent.as_ref().map(Rc::downgrade);
        state.listbox_window = manager.get_window_by_id(state.listbox_id);
        let gadget_parent_id = state.gadget_parent_id;
        // InputFocus re-enters the system callback on this same receiving menu.
        drop(state);
        if let Some(parent) = parent {
            let _ = manager.set_focus(Some(&parent), effects);
        }
        if let Some(gadget_parent) = manager.get_window_by_id(gadget_parent_id) {
            let _ = gadget_parent.borrow_mut().hide(true, manager);
        }
    });

    populate_replay_listbox(&mut state_handle.borrow_mut());
    show_shell_map_if_available(true, effects);
    layout.hide_receiving(false, effects);
}

pub fn replay_menu_shutdown(
    layout: &WindowLayout,
    user_data: Option<&dyn std::any::Any>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let pop_immediate = user_data
        .and_then(|data| data.downcast_ref::<bool>())
        .copied()
        .unwrap_or(false);

    if pop_immediate {
        layout.hide_receiving(true, effects);
        queue_shell_shutdown_complete(effects, false);
        return;
    }

    let Some(state_handle) = replay_menu_layout_state(layout) else {
        return;
    };
    let mut state = state_handle.borrow_mut();
    effects.with_manager(|manager, _effects| state.menu.shutdown(false, manager));
    state.is_shutting_down = true;
}

pub fn replay_menu_update(
    layout: &WindowLayout,
    _user_data: Option<&dyn std::any::Any>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let Some(state_handle) = replay_menu_layout_state(layout) else {
        return;
    };
    let mut state = state_handle.borrow_mut();
    if state.just_entered {
        if state.initial_gadget_delay == 1 {
            effects.with_manager(|manager, effects| {
                manager.transition_remove("MainMenuDefaultMenuLogoFade", false, None);
                manager.transition_set_group("ReplayMenuFade", false, None);
            });
            state.initial_gadget_delay = 2;
            state.just_entered = false;
        } else {
            state.initial_gadget_delay -= 1;
        }
    }

    if state.is_shutting_down
        && crate::gui::shell::base::shell_anim_finished_for_layout(effects)
        && effects.with_manager(|manager, effects| manager.transitions_finished())
    {
        state.is_shutting_down = false;
        layout.hide_receiving(true, effects);
        queue_shell_shutdown_complete(effects, false);
    }
}

pub fn replay_menu_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    let Some(state_handle) = window
        .get_user_data::<Rc<RefCell<ReplayMenuState>>>()
        .cloned()
    else {
        return WindowMsgHandled::Ignored;
    };
    let mut state = state_handle.borrow_mut();

    match msg {
        WindowMessage::InputFocus => write_input_focus_response(data1, _data2, true),
        WindowMessage::GadgetSelected | WindowMessage::GadgetValueChanged => {
            let control_id = data1 as i32;
            if control_id == state.listbox_id {
                sync_selected_index(&mut state);
                return WindowMsgHandled::Handled;
            }
            if control_id == state.button_load_id {
                drop(state);
                playback_selected_replay(state_handle.clone(), false, effects);
                return WindowMsgHandled::Handled;
            }
            if control_id == state.button_back_id {
                drop(state);
                queue_shell_pop(effects);
                return WindowMsgHandled::Handled;
            }
            if control_id == state.button_delete_id || control_id == state.button_copy_id {
                // Creating MessageBox.wnd relinks the roots, including the
                // currently borrowed replay parent. Wait for dispatch to return.
                let delete = control_id == state.button_delete_id;
                drop(state);
                effects.queue_window_operation(move |manager, effects| {
                    confirm_replay_file(state_handle, delete, manager, effects);
                });
                return WindowMsgHandled::Handled;
            }
            WindowMsgHandled::Handled
        }
        WindowMessage::User(code) if code == GLM_DOUBLE_CLICKED => {
            if data1 as i32 == state.listbox_id {
                if let Some(row_selected) = selected_replay_row_for_double_click(&mut state) {
                    drop(state);
                    playback_replay_row_direct(state_handle.clone(), row_selected, effects);
                }
                return WindowMsgHandled::Handled;
            }
            WindowMsgHandled::Ignored
        }
        _ => WindowMsgHandled::Ignored,
    }
}

pub fn replay_menu_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    if msg != WindowMessage::Char || data1 != KEY_ESC {
        return WindowMsgHandled::Ignored;
    }

    if (data2 & KEY_STATE_UP) != 0 {
        let Some(state_handle) = window
            .get_user_data::<Rc<RefCell<ReplayMenuState>>>()
            .cloned()
        else {
            return WindowMsgHandled::Handled;
        };
        let state = state_handle.borrow();
        let parent = state.parent.as_ref().and_then(Weak::upgrade);
        let button_back_id = state.button_back_id;
        drop(state);
        if let Some(parent) = parent {
            let _ = parent.borrow_mut().send_system_message(
                WindowMessage::GadgetSelected,
                button_back_id as WindowMsgData,
                0,
                effects,
            );
        }
    }

    WindowMsgHandled::Handled
}

#[cfg(test)]
mod tests {
    use super::*;
use crate::gui::game_window::WindowEventEffects;

    #[test]
    fn esc_char_is_consumed_before_key_up_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let mut window = GameWindow::new();

        assert_eq!(
            WindowEventEffects::with_standalone(|effects| replay_menu_input(&mut window, WindowMessage::Char, KEY_ESC as WindowMsgData, 0, effects)),
            WindowMsgHandled::Handled
        );
        assert_eq!(
            WindowEventEffects::with_standalone(|effects| replay_menu_input(&mut window, WindowMessage::Char, b'A' as WindowMsgData, 0, effects)),
            WindowMsgHandled::Ignored
        );
    }

    #[test]
    fn replay_double_click_uses_current_listbox_selection_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let mut state = ReplayMenuState::new();
        state.listbox_id = 42;

        let mut listbox = crate::gui::gadgets::ListBox::new(42, 0, 0, 200, 80);
        listbox.add_item("first");
        listbox.add_item("second");
        assert!(listbox.select_index(1, KeyModifiers::none()));

        let listbox_window = Rc::new(RefCell::new(GameWindow::new()));
        listbox_window
            .borrow_mut()
            .set_widget(crate::gui::WindowWidget::ListBox(listbox));
        state.listbox_window = Some(listbox_window.clone());

        assert_eq!(selected_replay_row_for_double_click(&mut state), Some(1));
        let selected = listbox_window
            .borrow()
            .widget()
            .and_then(|widget| match widget {
                crate::gui::WindowWidget::ListBox(listbox) => {
                    listbox.selected_indices().first().copied()
                }
                _ => None,
            });
        assert_eq!(selected, Some(1));
    }

    #[test]
    fn replay_file_prompts_wait_for_the_parent_callback_to_return() {
        crate::test_support::ensure_ambient_host();
        for button in [21, 22] {
            let owner = crate::gui::window_manager::WindowManagerOwner::new();
            let attempts = Rc::new(std::cell::Cell::new(0));
            let parent = owner.with_manager(|manager| {
                let parent = manager.test_create_window(None, 0, 0, 400, 300).unwrap();
                let state = replay_menu_state(manager);
                state.borrow_mut().button_copy_id = 21;
                state.borrow_mut().button_delete_id = 22;
                parent.borrow_mut().set_user_data(state);
                let observed = attempts.clone();
                let root = Rc::downgrade(&parent);
                manager.bind_layout_source(move |name| {
                    assert!(name.ends_with("MessageBox.wnd"));
                    assert!(root.upgrade().unwrap().try_borrow_mut().is_ok());
                    observed.set(observed.get() + 1);
                    Err("stop before opening the test dialog".into())
                });
                parent
            });
            let mut messages = Vec::new();
            let mut effects = WindowEventEffects::new(&mut messages);
            effects.window_manager_owner = Some(&owner);
            assert_eq!(
                replay_menu_system(&mut parent.borrow_mut(), WindowMessage::GadgetSelected,
                    button, 0, &mut effects),
                WindowMsgHandled::Handled
            );
            assert_eq!(attempts.get(), 0);
            owner.complete_window_callbacks(&mut effects);
            assert_eq!(attempts.get(), 1);
        }
    }

    #[test]
    fn replay_menu_system_handles_glm_double_clicked_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let listbox_id = 42;
        let listbox_window = Rc::new(RefCell::new(GameWindow::new()));
        listbox_window
            .borrow_mut()
            .set_widget(crate::gui::WindowWidget::ListBox(
                crate::gui::gadgets::ListBox::new(listbox_id as u32, 0, 0, 200, 80),
            ));

        let mut wm = crate::gui::window_manager::WindowManager::new();
        let state_handle = replay_menu_state(&mut wm);
        {
            let mut state = state_handle.borrow_mut();
            *state = ReplayMenuState::new();
            state.listbox_id = listbox_id;
            state.listbox_window = Some(listbox_window);
        }

        let mut window = GameWindow::new();
        window.set_user_data(replay_menu_state(&mut wm));
        assert_eq!(
            WindowEventEffects::with_standalone(|effects| replay_menu_system(
                &mut window,
                WindowMessage::User(GLM_DOUBLE_CLICKED),
                listbox_id as WindowMsgData,
                (-1isize) as WindowMsgData,
                effects,
            )),
            WindowMsgHandled::Handled
        );
    }
}

/// Residual: last ReplayMenu action requested by residual peels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ResidualReplayMenuAction {
    None = 0,
    SelectSlot = 1,
    Load = 2,
    Delete = 3,
    Copy = 4,
    Back = 5,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ReplayMenuResidualState {
    action: u8,
    slot: i32,
}

impl Default for ReplayMenuResidualState {
    fn default() -> Self {
        Self { action: 0, slot: -1 }
    }
}

#[cfg(test)]
mod os_wnd_tests {
    use super::*;
    use crate::gui::game_window::WindowEventEffects;

    fn with_fixture(operation: impl FnOnce(&mut WindowEventEffects<'_>)) {
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut menus = crate::gui::callbacks::menu_callbacks::MenuManager::new();
        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(&owner);
        effects.menus = Some(
            menus.receiving_menus(crate::core::game_client::ClientInputAuthority::NativeHosted),
        );
        operation(&mut effects);
    }

    fn install_named_button(name: &str, x: i32, y: i32, effects: &mut WindowEventEffects<'_>) {
        let owner = effects
            .window_manager_owner
            .expect("named button install requires receiving owner");
        owner.with_manager(|manager| {
            let button = manager.test_create_window(None, x, y, 80, 24).expect(name);
            button.borrow_mut().set_name(name);
            let _ = button.borrow_mut().hide_without_manager_side_effects(false);
        });
    }
}

#[cfg(test)]
mod residual_owner_tests {
    use super::*;
}
