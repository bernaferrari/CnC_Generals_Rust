//! Keyboard and Cancel handling for the menu pane.
use super::*;

pub(super) fn on_key_down(
    view: &mut MenuView,
    event: &gpui::KeyDownEvent,
    replay_keys: &Option<gpui::ScrollHandle>,
    roster_keys: &Option<RosterKeys>,
    window: &mut Window,
    cx: &mut Context<MenuView>,
) {
    let key = event.keystroke.key.as_str();
    if key == "f" && event.keystroke.modifiers == Default::default()
        && view.current_layout() == "skirmishmapselectmenu.wnd"
        && let Some(action) = skirmish::favorite_selected(&view.frame.screen.controls)
    {
        if !event.is_held {
            activate(cx, view.frame.revision, action, view.text_edits(cx));
        }
        window.prevent_default();
        cx.stop_propagation();
        return;
    }
    if key == "f" && (event.keystroke.modifiers.platform || event.keystroke.modifiers.control)
        && view.frame.screen.options.is_some()
        && let Some(search) = &view.options_search
    {
        search.update(cx, |input, cx| input.focus_and_select(window, cx));
        window.prevent_default();
        cx.stop_propagation();
        return;
    }
    if key == "enter" && view.current_layout() == lan::LAYOUT
        && lan::submit_field(view, event.is_held, window, cx)
    {
        window.prevent_default();
        cx.stop_propagation();
        return;
    }
    if let Some(scroll) = &replay_keys
        && replay::handle_key(view, event, scroll, window, cx)
    {
        window.prevent_default();
        cx.stop_propagation();
        return;
    }
    if !view.classic && view.frame.screen.save_mode.is_some()
        && ((key == "enter" && event.is_held) || save_gallery::handle_key(view, event, window, cx)) {
        window.prevent_default();
        cx.stop_propagation();
        return;
    }
    let screen = &view.frame.screen;
    if let Some(roster) = &roster_keys
        && view.open_picker.is_none() && view.text_fields.is_empty()
        && roster.navigate(key, &view.focus, window, cx)
    {
        window.prevent_default();
        cx.stop_propagation();
    } else if key == "enter" && view.focus.is_focused(window)
        && view.open_picker.is_none() && view.text_fields.is_empty()
        && let Some(action) = screen.enter_action()
    {
        if !event.is_held {
            activate(cx, view.frame.revision, action, Vec::new());
        }
        window.prevent_default();
        cx.stop_propagation();
    } else if (screen.uses_shell_scene() || screen.is_pause_menu() || screen.is_alert_dialog()
        || screen.layout == "scorescreen.wnd")
        && view.open_picker.is_none()
        && view.text_fields.is_empty()
        && (matches!(key, "up" | "down")
            || ((screen.is_alert_dialog() || screen.layout == "scorescreen.wnd") && matches!(key, "left" | "right")))
    {
        if matches!(key, "up" | "left") {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        window.prevent_default();
        cx.stop_propagation();
    } else if key == "enter" {
        if let Some((name, _)) = view
            .text_fields
            .iter()
            .find(|(_, field)| field.read(cx).can_submit(window))
        {
            activate(
                cx,
                view.frame.revision,
                MenuAction::SubmitText(name.clone()),
                view.text_edits(cx),
            );
            window.prevent_default();
            cx.stop_propagation();
        }
    } else if event.keystroke.key == "tab" {
        if event.keystroke.modifiers.shift {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

pub(super) fn on_cancel(view: &mut MenuView, window: &mut Window, cx: &mut Context<MenuView>) {
    if view.gallery.dismiss()
        || (view.frame.screen.save_mode.is_some()
            && view.text_fields.is_empty()
            && !save_gallery::confirming(&view.frame.screen)
            && view.gallery.clear_search(cx))
    {
        view.focus.focus(window, cx);
        cx.notify();
    } else if view.open_picker.take().is_some() {
        cx.notify();
    } else if view.frame.screen.options.is_some()
        && view.options_search.as_ref().is_some_and(|search| !search.read(cx).value().is_empty())
    {
        view.options_search = None;
        view.focus.focus(window, cx);
        cx.notify();
    } else if view.frame.screen.escape_action().is_some() {
        emit_menu_event(cx, MenuEvent::Escape(view.frame.revision));
    } else {
        cx.propagate();
    }
}
