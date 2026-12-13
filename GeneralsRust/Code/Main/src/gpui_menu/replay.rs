//! Navigation for the replay library only. The named WND callbacks own
//! selection, compatibility policy, launch and file operations.
use super::*;
use gpui::{AnyElement, ScrollHandle};

const LOAD: &str = "ReplayMenu.wnd:ButtonLoadReplay";

pub(super) fn selected_load(
    controls: &[MenuControl],
    clicked: Option<&MenuAction>,
) -> Option<MenuAction> {
    // Never load a previous selection while the new row is still in flight.
    if !controls.iter().any(|control| {
        matches!(control,
        MenuControl::ReplayRow { action, enabled: true, selected: Some(true), .. }
        if clicked.is_none_or(|click| action == click))
    }) {
        return None;
    }
    let load = MenuAction::Press(LOAD.into());
    controls
        .iter()
        .any(|control| control.permits(&load))
        .then_some(load)
}

fn target(controls: &[MenuControl], key: &str) -> Option<(usize, MenuAction)> {
    let rows = controls.iter().filter_map(|control| {
        if let MenuControl::ReplayRow {
            action,
            selected,
            enabled,
            ..
        } = control
        {
            Some((action, *selected == Some(true), *enabled))
        } else {
            None
        }
    });
    let current = rows.clone().position(|(_, selected, _)| selected);
    let mut enabled = rows.enumerate().filter(|(_, (_, _, enabled))| *enabled);
    let (index, (action, _, _)) = match key {
        "home" => enabled.next(),
        "end" => enabled.last(),
        "down" => enabled.find(|(i, _)| current.is_none_or(|pos| *i > pos)),
        "up" => enabled
            .filter(|(i, _)| current.is_none_or(|pos| *i < pos))
            .last(),
        _ => None,
    }?;
    Some((index, action.clone()))
}

pub(super) fn handle_key(
    view: &mut MenuView,
    event: &gpui::KeyDownEvent,
    scroll: &ScrollHandle,
    window: &mut Window,
    cx: &mut Context<MenuView>,
) -> bool {
    let key = event.keystroke.key.as_str();
    let controls = &view.frame.screen.controls;
    if key == "enter" && view.focus.is_focused(window) {
        if !event.is_held
            && let Some(action) = selected_load(controls, None)
        {
            activate(cx, view.frame.revision, action, Vec::new());
        }
        return true;
    }
    if let Some((row, action)) = target(controls, key) {
        view.focus.focus(window, cx);
        scroll.scroll_to_item(row);
        activate(cx, view.frame.revision, action, Vec::new());
        cx.notify();
        return true;
    }
    false
}

pub(super) fn empty(colors: &ColorTokens) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .py_5()
        .px_3()
        .text_center()
        .child(
            gpui::component::Icon::default()
                .path("icons/play.svg")
                .size(px(28.))
                .text_color(rgb(0xffd489)),
        )
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.foreground)
                .child("No replays yet"),
        )
        .child(
            div()
                .max_w(px(334.))
                .text_sm()
                .text_color(colors.muted_foreground)
                .child(
                    "Play a skirmish, then save a replay from the results screen to watch it here.",
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select(index: usize) -> MenuAction {
        MenuAction::Select {
            name: "ReplayMenu.wnd:ListboxReplayFiles".into(),
            index,
        }
    }
    fn row(index: usize, selected: bool, enabled: bool) -> MenuControl {
        MenuControl::ReplayRow {
            action: select(index),
            text: format!("Recording {index}"),
            detail: String::new(),
            mismatch: index == 2,
            enabled,
            selected: Some(selected),
        }
    }
    #[test]
    fn replay_navigation_preserves_list_indices_and_skips_disabled_rows() {
        let rows = [
            row(0, true, true),
            row(1, false, false),
            row(2, false, true),
        ];
        assert_eq!(target(&rows, "down"), Some((2, select(2))));
        assert_eq!(target(&rows, "end"), Some((2, select(2))));
        assert_eq!(target(&rows, "up"), None);
        assert_eq!(target(&rows, "delete"), None);
        assert_eq!(target(&[], "down"), None);
        let rows = [
            row(0, false, true),
            row(1, false, false),
            row(2, true, true),
        ];
        assert_eq!(target(&rows, "up"), Some((0, select(0))));
        assert_eq!(target(&rows, "home"), Some((0, select(0))));
        assert_eq!(target(&rows, "down"), None);
    }

    #[test]
    fn replay_activation_requires_selected_row_and_current_enabled_load_action() {
        let load = MenuAction::Press(LOAD.into());
        let button = |enabled| MenuControl::Action {
            action: load.clone(),
            text: "Load".into(),
            enabled,
            checkbox: false,
            selected: None,
            alternate: None,
        };
        let rows = [row(0, false, true), row(2, true, true), button(true)];
        assert_eq!(selected_load(&rows, Some(&select(0))), None);
        assert_eq!(selected_load(&rows, Some(&select(2))), Some(load.clone()));
        assert_eq!(selected_load(&rows, None), Some(load.clone()));
        assert_eq!(selected_load(&[button(true)], None), None);
        assert_eq!(
            selected_load(&[row(0, true, true), button(false)], None),
            None
        );
    }
}
