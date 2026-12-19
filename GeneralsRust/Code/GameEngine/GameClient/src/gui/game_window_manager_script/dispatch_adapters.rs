// ---------------------------------------------------------------------------
// Gadget system dispatch functions
// PARITY_NOTE: Each mirrors the C++ GadgetXxx::System() / GadgetXxx::Input()
// pattern — verify widget type, allow built-in widget dispatch to process.
// Returning Ignored allows GameWindow::handle_widget_system/input to run.
// ---------------------------------------------------------------------------

fn gadget_push_button_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::PushButton(_)) => {}
        _ => return WindowMsgHandled::Ignored,
    }
    match msg {
        WindowMessage::GadgetSelected
        | WindowMessage::GadgetMouseEntering
        | WindowMessage::GadgetMouseLeaving
        | WindowMessage::GadgetRightClick
        | WindowMessage::InputFocus => {}
        _ => {}
    }
    WindowMsgHandled::Ignored
}

fn gadget_check_box_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::CheckBox(_)) => {}
        _ => return WindowMsgHandled::Ignored,
    }
    let _ = msg;
    WindowMsgHandled::Ignored
}

fn gadget_radio_button_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::RadioButton(_)) => {}
        _ => return WindowMsgHandled::Ignored,
    }
    let _ = msg;
    WindowMsgHandled::Ignored
}

fn gadget_tab_control_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::TabControl(_)) => {}
        _ => return WindowMsgHandled::Ignored,
    }
    let _ = msg;
    WindowMsgHandled::Ignored
}

fn gadget_list_box_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::ListBox(_)) => {}
        _ => return WindowMsgHandled::Ignored,
    }
    let _ = msg;
    WindowMsgHandled::Ignored
}

fn gadget_combo_box_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::ComboBox(_)) => {}
        _ => return WindowMsgHandled::Ignored,
    }
    let _ = msg;
    WindowMsgHandled::Ignored
}

fn gadget_horizontal_slider_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::HorizontalSlider(_)) => {}
        _ => return WindowMsgHandled::Ignored,
    }
    let _ = msg;
    WindowMsgHandled::Ignored
}

fn gadget_vertical_slider_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::VerticalSlider(_)) => {}
        _ => return WindowMsgHandled::Ignored,
    }
    let _ = msg;
    WindowMsgHandled::Ignored
}

fn gadget_progress_bar_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::ProgressBar(_)) => {}
        _ => return WindowMsgHandled::Ignored,
    }
    let _ = msg;
    WindowMsgHandled::Ignored
}

fn gadget_static_text_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::StaticText(_)) => {}
        _ => return WindowMsgHandled::Ignored,
    }
    let _ = msg;
    WindowMsgHandled::Ignored
}

fn gadget_text_entry_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::TextEntry(_)) => {}
        _ => return WindowMsgHandled::Ignored,
    }
    let _ = msg;
    WindowMsgHandled::Ignored
}

fn legacy_main_menu_message(msg: WindowMessage) -> u32 {
    use crate::gui::game_window::{GBM_MOUSE_ENTERING, GBM_MOUSE_LEAVING, GBM_SELECTED};

    match msg {
        WindowMessage::None => 0,
        WindowMessage::Create => 1,
        WindowMessage::Destroy => 2,
        WindowMessage::Activate => 3,
        WindowMessage::Enable => 4,
        WindowMessage::LeftDown => 5,
        WindowMessage::LeftUp => 6,
        WindowMessage::LeftDoubleClick => 7,
        WindowMessage::LeftDrag => 8,
        WindowMessage::MiddleDown => 9,
        WindowMessage::MiddleUp => 10,
        WindowMessage::MiddleDoubleClick => 11,
        WindowMessage::MiddleDrag => 12,
        WindowMessage::RightDown => 13,
        WindowMessage::RightUp => 14,
        WindowMessage::RightDoubleClick => 15,
        WindowMessage::RightDrag => 16,
        WindowMessage::MouseEntering => 17,
        WindowMessage::MouseLeaving => 18,
        WindowMessage::WheelUp => 19,
        WindowMessage::WheelDown => 20,
        WindowMessage::Char => 21,
        WindowMessage::ScriptCreate => 22,
        WindowMessage::InputFocus => 23,
        WindowMessage::MousePos => 24,
        WindowMessage::ImeChar => 25,
        WindowMessage::ImeString => 26,
        WindowMessage::GadgetSelected => GBM_SELECTED,
        WindowMessage::GadgetMouseEntering => GBM_MOUSE_ENTERING,
        WindowMessage::GadgetMouseLeaving => GBM_MOUSE_LEAVING,
        WindowMessage::GadgetEditDone => 0x0080,
        WindowMessage::GadgetValueChanged => 0x0081,
        WindowMessage::GadgetRightClick => 0x0082,
        WindowMessage::User(value) => value,
    }
}

fn main_menu_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    if effects.with_main_menu_for_window(window, |menu, effects, window| {
        menu.system_for_window(window, legacy_main_menu_message(msg), data1, data2, effects)
    }) {
        WindowMsgHandled::Handled
    } else {
        WindowMsgHandled::Ignored
    }
}

fn main_menu_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    if effects.with_main_menu_for_window(window, |menu, effects, window| {
        menu.input_for_window(window, legacy_main_menu_message(msg), data1, data2, effects)
    }) {
        WindowMsgHandled::Handled
    } else {
        WindowMsgHandled::Ignored
    }
}

fn with_arc_write<T, R>(lock: &Arc<RwLock<T>>, f: impl FnOnce(&mut T) -> R) -> R {
    let mut guard = match lock.write() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    f(&mut *guard)
}

fn control_bar_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    cb::receiving_control_bar_system(window, msg, data1, data2, effects)
}

fn control_bar_observer_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    crate::gui::control_bar::control_bar_observer::control_bar_observer_system(
        window, msg, data1, data2, effects,
    )
}

fn control_bar_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    cb::receiving_control_bar_system(window, msg, data1, data2, effects)
}

fn left_hud_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    cb::left_hud_input(window, msg, data1, data2, effects)
}

fn diplomacy_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    cb::diplomacy_system_receiving(window, msg, data1, data2, effects)
}

fn diplomacy_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    cb::diplomacy_input_receiving(window, msg, data1, data2, effects)
}

fn in_game_chat_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    cb::in_game_chat_system_receiving(window, msg, data1, data2, effects)
}

fn in_game_chat_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    cb::in_game_chat_input_receiving(window, msg, data1, data2, effects)
}

fn idle_worker_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    cb::idle_worker_system_receiving(window, msg, data1, data2, effects)
}

fn message_box_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    cb::message_box_system_receiving(window, msg, data1, data2, effects)
}

fn extended_message_box_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    cb::extended_message_box_system_receiving(window, msg, data1, data2, effects)
}

fn quit_message_box_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    cb::quit_message_box_system_receiving(window, msg, data1, data2, effects)
}

fn disconnect_control_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    if !matches!(
        msg,
        WindowMessage::GadgetSelected | WindowMessage::GadgetEditDone
    ) {
        return WindowMsgHandled::Ignored;
    }
    effects.with_disconnect_menu(|menu, effects| menu.system(window, msg, data1, data2, effects))
}

fn establish_connections_control_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    if !matches!(msg, WindowMessage::GadgetSelected) {
        return WindowMsgHandled::Ignored;
    }
    effects.with_establish_connections_menu(|menu, effects| {
        menu.system(window, msg, data1, data2, effects)
    })
}

fn default_input_callback(
    _window: &mut GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
) -> WindowMsgHandled {
    WindowMsgHandled::Ignored
}

fn single_player_menu_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_single_player_menu(|menu, effects| {
        menu.system_with_effects(window, msg, data1, data2, effects)
    })
}

fn options_menu_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_options_menu(|menu, effects| {
        menu.system_with_effects(window, msg, data1, data2, effects)
    })
}

fn map_select_menu_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_map_select_menu(|menu, effects| {
        menu.system_with_effects(window, msg, data1, data2, effects)
    })
}

fn credits_menu_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_credits_menu(|menu, effects| {
        menu.system_with_effects(window, msg, data1, data2, effects)
    })
}

fn lan_lobby_menu_system(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_lan_lobby_menu(|menu, effects| {
        menu.system_with_effects(window, msg, data1, data2, effects)
    })
}

fn single_player_menu_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_single_player_menu(|menu, effects| {
        menu.input_with_effects(window, msg, data1, data2, effects)
    })
}

fn options_menu_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_options_menu(|menu, effects| {
        menu.input_with_effects(window, msg, data1, data2, effects)
    })
}

fn map_select_menu_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_map_select_menu(|menu, effects| {
        menu.input_with_effects(window, msg, data1, data2, effects)
    })
}

fn credits_menu_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_credits_menu(|menu, effects| {
        menu.input_with_effects(window, msg, data1, data2, effects)
    })
}

fn lan_lobby_menu_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_lan_lobby_menu(|menu, effects| {
        menu.input_with_effects(window, msg, data1, data2, effects)
    })
}

fn single_player_menu_init(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) = effects
        .with_single_player_menu(|menu, effects| menu.init_with_effects(layout, None, effects))
    {
        log::warn!("single_player_menu_init failed: {}", error);
    }
}

fn options_menu_init(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) =
        effects.with_options_menu(|menu, effects| menu.init_with_effects(layout, None, effects))
    {
        log::warn!("options_menu_init failed: {}", error);
    }
}

fn map_select_menu_init(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) =
        effects.with_map_select_menu(|menu, effects| menu.init_with_effects(layout, None, effects))
    {
        log::warn!("map_select_menu_init failed: {}", error);
    }
}

fn credits_menu_init(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) =
        effects.with_credits_menu(|menu, effects| menu.init_with_effects(layout, None, effects))
    {
        log::warn!("credits_menu_init failed: {}", error);
    }
}

fn lan_lobby_menu_init(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) =
        effects.with_lan_lobby_menu(|menu, effects| menu.init_with_effects(layout, None, effects))
    {
        log::warn!("lan_lobby_menu_init failed: {}", error);
    }
}

fn single_player_menu_update(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) = effects
        .with_single_player_menu(|menu, effects| menu.update_with_effects(layout, None, effects))
    {
        log::warn!("single_player_menu_update failed: {}", error);
    }
}

fn options_menu_update(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) =
        effects.with_options_menu(|menu, effects| menu.update_with_effects(layout, None, effects))
    {
        log::warn!("options_menu_update failed: {}", error);
    }
}

fn map_select_menu_update(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) = effects
        .with_map_select_menu(|menu, effects| menu.update_with_effects(layout, None, effects))
    {
        log::warn!("map_select_menu_update failed: {}", error);
    }
}

fn credits_menu_update(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) =
        effects.with_credits_menu(|menu, effects| menu.update_with_effects(layout, None, effects))
    {
        log::warn!("credits_menu_update failed: {}", error);
    }
}

fn lan_lobby_menu_update(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) =
        effects.with_lan_lobby_menu(|menu, effects| menu.update_with_effects(layout, None, effects))
    {
        log::warn!("lan_lobby_menu_update failed: {}", error);
    }
}

fn single_player_menu_shutdown(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) = effects
        .with_single_player_menu(|menu, effects| menu.shutdown_with_effects(layout, None, effects))
    {
        log::warn!("single_player_menu_shutdown failed: {}", error);
    }
}

fn options_menu_shutdown(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) =
        effects.with_options_menu(|menu, effects| menu.shutdown_with_effects(layout, None, effects))
    {
        log::warn!("options_menu_shutdown failed: {}", error);
    }
}

fn map_select_menu_shutdown(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) = effects
        .with_map_select_menu(|menu, effects| menu.shutdown_with_effects(layout, None, effects))
    {
        log::warn!("map_select_menu_shutdown failed: {}", error);
    }
}

fn credits_menu_shutdown(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) =
        effects.with_credits_menu(|menu, effects| menu.shutdown_with_effects(layout, None, effects))
    {
        log::warn!("credits_menu_shutdown failed: {}", error);
    }
}

fn lan_lobby_menu_shutdown(
    layout: &WindowLayout,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Err(error) = effects
        .with_lan_lobby_menu(|menu, effects| menu.shutdown_with_effects(layout, None, effects))
    {
        log::warn!("lan_lobby_menu_shutdown failed: {}", error);
    }
}

// ---------------------------------------------------------------------------
// Gadget input dispatch functions
// PARITY_NOTE: Each mirrors the C++ GadgetXxx::Input() pattern. Returns
// Ignored so GameWindow::handle_widget_input converts the message to an
// InputEvent and dispatches to the widget's handle_input method.
// ---------------------------------------------------------------------------

fn gadget_push_button_input(
    window: &mut GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::PushButton(_)) => WindowMsgHandled::Ignored,
        _ => WindowMsgHandled::Ignored,
    }
}

fn gadget_check_box_input(
    window: &mut GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::CheckBox(_)) => WindowMsgHandled::Ignored,
        _ => WindowMsgHandled::Ignored,
    }
}

fn gadget_radio_button_input(
    window: &mut GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::RadioButton(_)) => WindowMsgHandled::Ignored,
        _ => WindowMsgHandled::Ignored,
    }
}

fn gadget_tab_control_input(
    window: &mut GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::TabControl(_)) => WindowMsgHandled::Ignored,
        _ => WindowMsgHandled::Ignored,
    }
}

fn gadget_list_box_input(
    window: &mut GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::ListBox(_)) => WindowMsgHandled::Ignored,
        _ => WindowMsgHandled::Ignored,
    }
}

fn gadget_list_box_multi_input(
    window: &mut GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::ListBox(_)) => WindowMsgHandled::Ignored,
        _ => WindowMsgHandled::Ignored,
    }
}

fn gadget_combo_box_input(
    window: &mut GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::ComboBox(_)) => WindowMsgHandled::Ignored,
        _ => WindowMsgHandled::Ignored,
    }
}

fn gadget_horizontal_slider_input(
    window: &mut GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::HorizontalSlider(_)) => WindowMsgHandled::Ignored,
        _ => WindowMsgHandled::Ignored,
    }
}

fn gadget_vertical_slider_input(
    window: &mut GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::VerticalSlider(_)) => WindowMsgHandled::Ignored,
        _ => WindowMsgHandled::Ignored,
    }
}

fn gadget_static_text_input(
    window: &mut GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    WindowMsgHandled::Ignored
}

fn gadget_text_entry_input(
    window: &mut GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match window.widget() {
        Some(WindowWidget::TextEntry(_)) => WindowMsgHandled::Ignored,
        _ => WindowMsgHandled::Ignored,
    }
}
