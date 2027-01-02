use super::*;
use crate::gui::WindowMessage;

/// C++ MainMenuInput `GWM_CHAR` first-run reveal (notShown → DROPDOWN_MAIN).
/// Does not skip first-run; this *is* the first human keypress.
pub fn reveal_main_menu_first_input_like_cpp(effects: &mut WindowEventEffects<'_>) -> bool {
    effects.with_main_menu(|menu, effects| {
        let ids = build_window_ids();

        let handled = menu.input(ids.main_menu_id, GWM_CHAR, 0, 0, effects);
        let (not_shown, drop_down) = {
            let state = &menu.state;
            (state.not_shown, state.drop_down)
        };
        // Host inject `soft_reveal` can clear `not_shown` without C++
        // `dropDownWindows[DROPDOWN_MAIN]->winHide(FALSE)` (MapBorder2).
        // After Solo Play, drop_down is Single — do not cover MapBorder.
        if matches!(drop_down, DropdownType::None | DropdownType::Main) {
            MainMenu::win_hide_dropdown_main_false(effects, None);
        }
        handled || !not_shown
    })
}

/// Test-only: C++ CHAR visibility (`winHide(FALSE)` DROPDOWN_MAIN). Skips
/// `transition_set_group` (that path can stall unit tests). Physical live
/// path still uses [`reveal_main_menu_first_input_like_cpp`].
#[cfg(test)]
pub fn apply_first_run_dropdown_reveal_visibility_for_tests(
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    effects.with_main_menu(|menu, effects| {
        let mut state = &mut menu.state;
        state.initial_gadget_delay = 1;
        state.drop_down = DropdownType::Main;
        // C++ winHide(FALSE) DROPDOWN_MAIN only — queued name lookup, no
        // transition_set_group / show_only_dropdown.
        MainMenu::win_hide_dropdown_main_false(effects, None);
        set_main_menu_cursor_visibility(true, effects);
        state.not_shown = false;
        true
    })
}

/// Reveal the receiving main dropdown for the host's first-input route.
/// The original also starts transition groups, which remain separate here.
pub fn soft_reveal_main_menu_for_host_inject(effects: &mut WindowEventEffects<'_>) -> bool {
    effects.with_main_menu(|menu, effects| {
        let mut state = &mut menu.state;
        if !state.not_shown {
            return true;
        }
        state.initial_gadget_delay = 1;
        state.drop_down = DropdownType::Main;
        MainMenu::win_hide_dropdown_main_false(effects, None);
        set_main_menu_cursor_visibility(true, effects);
        state.not_shown = false;
        true
    })
}

/// Apply shell pushes deferred from MainMenu system callbacks (see
/// `execute_pending_actions` PushShellScreen). Call from menu tick / after
/// host inject so process_mouse_event can return Used without hanging on
/// synchronous `Shell::push` / layout init.
pub fn drain_deferred_shell_pushes(effects: &mut WindowEventEffects<'_>) {
    let owner = effects
        .window_manager_owner
        .expect("MainMenu requires receiving owner");
    let screens = owner.drain_deferred_shell_pushes();
    for screen in screens {
        queue_shell_push(effects, screen, false);
    }
}

/// Advance MainMenu transition timers (used by drive_os_wnd_* and winit inject).
pub fn tick_main_menu_transitions(times: u32, effects: &mut WindowEventEffects<'_>) {
    let owner = effects
        .window_manager_owner
        .expect("menu tick requires receiving window owner");
    for _ in 0..times {
        if effects.menu_lifecycle_pending() {
            return;
        }
        effects.with_manager(|manager, effects| manager.update(effects));
        let dummy = ();
        effects.with_main_menu(|menu, effects| {
            let _ = menu.update(&dummy, None, effects);
        });
        owner.complete_event_callbacks(effects);
        if effects.menu_lifecycle_pending() {
            return;
        }
        drain_deferred_shell_pushes(effects);
    }
}

/// Host `start_game` residual: mark MainMenu as starting a match so
/// `MainMenuShutdown` skips reverse-animate (avoids shell re-borrow /
/// post-shutdown SIGSEGV on the windowed runtime-host path).
pub fn mark_host_match_start(effects: &mut WindowEventEffects<'_>) {
    effects.with_main_menu(|menu, _effects| {
        menu.state.host_match_starting = true;
    })
}

/// Record a live OS mouse hit on the WND tree (C++ WindowXlat getWindowUnderCursor).
/// Sets sticky `os_wnd_widget_tree_nav_ok` when an enabled gadget is under the cursor.
pub fn note_os_wnd_widget_tree_hit_for_owner(
    owner: &crate::gui::window_manager::WindowManagerOwner,
    x: i32,
    y: i32,
) -> Option<bool> {
    let hit = owner.try_with_manager_ref(|manager| {
        manager
            .get_window_under_cursor(x, y, false)
            .is_some_and(|window| match window.try_borrow() {
                Ok(guard) => {
                    if guard.is_hidden() || !guard.is_enabled() {
                        return false;
                    }
                    if let Some(layout) = guard.get_layout() {
                        if layout.borrow().is_hidden() {
                            return false;
                        }
                    }
                    true
                }
                Err(_) => false,
            })
    });
    if hit == Some(true) {
        owner.record_widget_tree_navigation();
    }
    hit
}

/// Name of the enabled, visible gadget under the cursor, if any.
pub fn os_wnd_widget_under_cursor_name_for_owner(
    owner: &crate::gui::window_manager::WindowManagerOwner,
    x: i32,
    y: i32,
) -> Option<Option<String>> {
    // Flush this receiver's queued hide/show work before hit-testing, matching
    // the public compatibility query without consulting the ambient selector.
    owner.try_with_manager(|_| {})?;
    owner.try_with_manager_ref(|manager| {
        let window = manager.get_window_under_cursor(x, y, false)?;
        let guard = window.try_borrow().ok()?;
        if guard.is_hidden() || !guard.is_enabled() {
            return None;
        }
        if let Some(layout) = guard.get_layout() {
            if layout.borrow().is_hidden() {
                return None;
            }
        }
        let name = guard.get_name().to_string();
        if name.is_empty() { None } else { Some(name) }
    })
}

#[cfg(test)]
pub fn reset_os_wnd_widget_tree_nav_for_tests(
    owner: &crate::gui::window_manager::WindowManagerOwner,
) {
    owner.reset_widget_tree_observations();
}

pub(super) fn window_is_named_or_descendant(
    named: &Rc<RefCell<crate::gui::game_window::GameWindow>>,
    hit: &Rc<RefCell<crate::gui::game_window::GameWindow>>,
) -> bool {
    if Rc::ptr_eq(named, hit) {
        return true;
    }
    let mut current = hit.borrow().get_parent();
    while let Some(parent) = current {
        if Rc::ptr_eq(&parent, named) {
            return true;
        }
        current = parent.borrow().get_parent();
    }
    false
}

/// OS LeftDown/Up at a live named window's screen center (C++ WindowXlat hit).
///
/// Honesty: `get_window_under_cursor` must hit the named gadget (or a descendant)
/// before LeftDown/Up are sent through `process_mouse_event`. Shell-active wrapping
/// of `dispatch_os_mouse_to_window_manager` is not treated as a successful click.
/// Return value is hit-test success; `last_os_wnd_widget_tree_click_ok` is Used.
/// Used is never latched without this hit-test.
pub fn dispatch_os_click_named_window(name: &str, effects: &mut WindowEventEffects<'_>) -> bool {
    dispatch_os_named_click(name, WindowMessage::LeftDown, WindowMessage::LeftUp, effects)
}

fn dispatch_os_named_click(
    name: &str,
    down_message: WindowMessage,
    up_message: WindowMessage,
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    if effects.menu_lifecycle_pending() {
        return false;
    }

    use crate::gui::game_window::WindowInputReturnCode;
    use crate::gui::WindowMsgData;

    let owner = effects
        .window_manager_owner
        .expect("named click requires receiving window owner");
    owner.record_widget_tree_click_used(false);

    // Use the receiving effects manager loan. `with_standalone` already holds
    // `owner.with_manager`, so a second owner borrow_mut panics (RefCell).
    let Some((x, y)) = effects.with_manager(|manager, _effects| {
        let window = manager.find_window_by_name(name)?;
        let (sx, sy, w, h) = {
            let guard = window.borrow();
            if guard.is_hidden() || !guard.is_enabled() {
                return None;
            }
            let (sx, sy) = guard.get_screen_position();
            let (w, h) = guard.get_size();
            (sx, sy, w, h)
        };
        let x = sx + w / 2;
        let y = sy + h / 2;
        let hit = manager.get_window_under_cursor(x, y, false)?;
        if !window_is_named_or_descendant(&window, &hit) {
            return None;
        }
        Some((x, y))
    }) else {
        return false;
    };

    let data = (((y as u32) << 16) | ((x as u32) & 0xFFFF)) as WindowMsgData;
    // Named dispatch and live OS mouse share the same sticky nav latch.
    // Prefer the effects loan — owner try_borrow is None while standalone holds it.
    let hit = effects.with_manager_ref(|manager| {
        manager
            .get_window_under_cursor(x, y, false)
            .is_some_and(|window| match window.try_borrow() {
                Ok(guard) => {
                    if guard.is_hidden() || !guard.is_enabled() {
                        return false;
                    }
                    if let Some(layout) = guard.get_layout() {
                        if layout.borrow().is_hidden() {
                            return false;
                        }
                    }
                    true
                }
                Err(_) => false,
            })
    });
    if hit {
        owner.record_widget_tree_navigation();
    }
    let (down, up) = effects.with_manager(|manager, effects| {
        let down = manager.process_mouse_event_with_delta_and_message_sink(
            down_message,
            x,
            y,
            data,
            None,
            effects,
        );
        let up = manager.process_mouse_event_with_delta_and_message_sink(
            up_message,
            x,
            y,
            data,
            None,
            effects,
        );
        (down, up)
    });
    let used = down == WindowInputReturnCode::Used || up == WindowInputReturnCode::Used;
    owner.record_widget_tree_click_used(used);
    if used {
        owner.record_widget_tree_navigation();
    }
    owner.complete_event_callbacks(effects);
    // Hit-test succeeded. Used is LAST_OS_WND_WIDGET_TREE_CLICK_OK only — never
    // without the get_window_under_cursor gate above.
    true
}

pub(super) fn campaign_start_latched(side: ShowSide, effects: &WindowEventEffects<'_>) -> bool {
    effects
        .main_menu
        .as_deref()
        .expect("menu observation requires receiving Menu")
        .campaign_start_latched(side)
}
