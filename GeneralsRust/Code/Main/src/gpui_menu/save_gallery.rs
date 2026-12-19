//! Presentation over the retail list indices. Selection, overwrite, load and
//! delete confirmations continue to go through the active WND callbacks.
use super::*;
use gpui::{Animation, AnimationExt, AnyElement, ClickEvent, Div, component::Icon};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) const RENAME_FIELD: &str = "save-gallery-rename";
pub(super) const SEARCH_FIELD: &str = "save-gallery-search";
const GOLD: u32 = 0xffd38a;
const MUTED: u32 = 0xb3c0cf;

#[derive(Default)]
pub(super) struct Gallery {
    search: Option<Entity<text_input::TextInput>>,
    order: SaveOrder,
    managing: Option<usize>,
    rename: Option<(usize, Entity<text_input::TextInput>)>,
    hovered: Option<usize>,
    selected_title: String,
    focused_name: bool,
    invalid_name: bool,
}

#[derive(Copy, Clone, Default, PartialEq, Eq)]
enum SaveOrder {
    #[default]
    Newest,
    Oldest,
    Name,
    Map,
}

impl SaveOrder {
    fn next(self) -> Self {
        match self {
            Self::Newest => Self::Oldest,
            Self::Oldest => Self::Name,
            Self::Name => Self::Map,
            Self::Map => Self::Newest,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Newest => "Newest first",
            Self::Oldest => "Oldest first",
            Self::Name => "Name A–Z",
            Self::Map => "Map A–Z",
        }
    }
}

impl Gallery {
    fn query<'a>(&self, cx: &'a App) -> &'a str {
        self.search
            .as_ref()
            .map_or("", |input| input.read(cx).value().trim())
    }

    pub(super) fn clear_search(&mut self, cx: &App) -> bool {
        if self.query(cx).is_empty() {
            return false;
        }
        self.search = None;
        self.hovered = None;
        true
    }

    fn search_field(&mut self, cx: &mut Context<MenuView>) -> Entity<text_input::TextInput> {
        self.search
            .get_or_insert_with(|| {
                let field = MenuText {
                    name: SEARCH_FIELD.into(),
                    label: "Search saves".into(),
                    value: String::new(),
                    placeholder: "Search by name, map or faction".into(),
                    enabled: true,
                    max_bytes: 128,
                    validation: ValidationMode::None,
                };
                let input = cx.new(|cx| text_input::TextInput::new(&field, 0, cx.focus_handle()));
                cx.observe(&input, |view, _, cx| {
                    view.gallery.hovered = None;
                    view.gallery.managing = None;
                    cx.notify();
                })
                .detach();
                input
            })
            .clone()
    }

    pub(super) fn reset_overlay(&mut self) {
        self.dismiss();
        self.hovered = None;
        self.focused_name = false;
    }

    pub(super) fn dismiss(&mut self) -> bool {
        let open = self.managing.is_some() || self.rename.is_some();
        self.invalid_name = false;
        self.managing = None;
        self.rename = None;
        open
    }
}

pub(super) fn valid_name(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 128 && !value.chars().any(char::is_control)
}

fn age(seconds: u64, absolute: &str) -> String {
    match seconds {
        0..60 => "Just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..7200 => "1 hour ago".into(),
        7200..86400 => format!("{} hours ago", seconds / 3600),
        86400..172800 => "1 day ago".into(),
        172800..604800 => format!("{} days ago", seconds / 86400),
        _ => absolute.to_owned(),
    }
}

#[derive(Clone, Copy)]
struct Slot<'a> {
    index: usize,
    action: &'a MenuAction,
    title: &'a str,
    detail: &'a str,
    preview: &'a SavePreview,
    new: bool,
    selected: bool,
}

fn slots(screen: &MenuScreen) -> Vec<Slot<'_>> {
    screen
        .controls
        .iter()
        .filter_map(|c| match c {
            MenuControl::SaveRow {
                action: action @ MenuAction::Select { index, .. },
                text,
                detail,
                new_save,
                enabled: true,
                selected,
                preview,
            } => Some(Slot {
                index: *index,
                action,
                title: text,
                detail,
                preview,
                new: *new_save,
                selected: *selected == Some(true),
            }),
            _ => None,
        })
        .collect()
}

// The projection retains each original row action, even on later pages.
// Filtering cannot silently redirect overwrite or delete to a different slot.
fn filter_and_sort(rows: &mut Vec<Slot<'_>>, query: &str, order: SaveOrder) {
    let query = query.trim().to_lowercase();
    if !query.is_empty() {
        rows.retain(|slot| {
            if slot.new {
                return false;
            }
            let text = [
                slot.title,
                slot.detail,
                &slot.preview.map,
                &slot.preview.faction,
                &slot.preview.mode,
            ]
            .join(" ")
            .to_lowercase();
            query.split_whitespace().all(|word| text.contains(word))
        });
    }
    rows.sort_by_cached_key(|slot| {
        let name = match order {
            SaveOrder::Name => slot.title.to_lowercase(),
            SaveOrder::Map => slot.preview.map.to_lowercase(),
            _ => String::new(),
        };
        let time = slot.preview.timestamp;
        let stamp = if order == SaveOrder::Oldest {
            time
        } else {
            time.map(|t| u64::MAX - t)
        };
        (!slot.new, name, stamp.is_none(), stamp)
    });
}

fn button(screen: &MenuScreen, suffix: &str) -> Option<MenuAction> {
    screen.controls.iter().find_map(|control| match control {
        MenuControl::Action {
            action: action @ MenuAction::Press(name),
            enabled: true,
            ..
        } if name.rsplit(':').next() == Some(suffix) => Some(action.clone()),
        _ => None,
    })
}

pub(super) fn confirming(screen: &MenuScreen) -> bool {
    [
        "ButtonLoadConfirm",
        "ButtonOverwriteConfirm",
        "ButtonDeleteConfirm",
    ]
    .into_iter()
    .any(|name| button(screen, name).is_some())
}

fn primary(screen: &MenuScreen) -> Option<MenuAction> {
    button(
        screen,
        if screen.save_mode == Some(true) {
            "ButtonSave"
        } else {
            "ButtonLoad"
        },
    )
}

fn start_rename(view: &mut MenuView, window: &mut Window, cx: &mut Context<MenuView>) {
    let Some(slot) = slots(&view.frame.screen)
        .into_iter()
        .find(|s| s.selected && !s.new)
    else {
        return;
    };
    let field = MenuText {
        name: RENAME_FIELD.into(),
        label: "Save name".into(),
        value: slot.title.to_owned(),
        placeholder: "Save name".into(),
        enabled: true,
        max_bytes: 128,
        validation: ValidationMode::None,
    };
    let input =
        cx.new(|cx| text_input::TextInput::new(&field, view.frame.revision, cx.focus_handle()));
    input.update(cx, |input, cx| input.focus_and_select(window, cx));
    view.gallery.managing = None;
    view.gallery.rename = Some((slot.index, input));
    cx.notify();
}

fn submit(view: &mut MenuView, window: &mut Window, cx: &mut Context<MenuView>) {
    let field = view
        .gallery
        .rename
        .as_ref()
        .map(|(_, input)| input)
        .or_else(|| view.text_fields.values().next());
    if field.is_none_or(|input| !valid_name(input.read(cx).value())) {
        view.gallery.invalid_name = true;
        cx.notify();
        return;
    }
    if let Some((index, input)) = &view.gallery.rename {
        let value = input.read(cx).value().trim().to_owned();
        let action = MenuAction::RenameSave {
            index: *index,
            value,
        };
        if !view
            .frame
            .screen
            .controls
            .iter()
            .any(|c| c.permits(&action))
        {
            return;
        }
        activate(cx, view.frame.revision, action, Vec::new());
        view.gallery.dismiss();
        view.focus.focus(window, cx);
        cx.notify();
    } else if let Some(action) = button(&view.frame.screen, "ButtonSaveDescConfirm") {
        activate(cx, view.frame.revision, action, view.text_edits(cx));
    }
}

#[derive(Clone, Copy)]
struct Grid {
    cols: usize,
    count: usize,
    width: f32,
    image_h: f32,
}

fn grid(w: f32, h: f32) -> Grid {
    let width = (w - 48.).clamp(240., 1160.);
    let cols = if width >= 830. {
        3
    } else if width >= 524. {
        2
    } else {
        1
    };
    let rows = if h >= 668. { 2 } else { 1 };
    let image_h = ((width - 48.) / cols as f32 * 0.54)
        .min((h - 286.) / rows as f32 - 94.)
        .clamp(76., 194.);
    Grid {
        cols,
        count: cols * rows,
        width,
        image_h,
    }
}

fn target(key: &str, pos: usize, len: usize, grid: Grid) -> Option<usize> {
    let last = len.checked_sub(1)?;
    // At a row or page boundary, keep the selection in place. Clamp to
    // the last slot only when entering a shorter final row or page.
    let forward = |step: usize| {
        if pos / step == last / step {
            pos
        } else {
            (pos + step).min(last)
        }
    };
    Some(match key {
        "left" => pos.saturating_sub(1),
        "right" => (pos + 1).min(last),
        "up" => pos.checked_sub(grid.cols).unwrap_or(pos),
        "down" => forward(grid.cols),
        "pageup" => pos.checked_sub(grid.count).unwrap_or(pos),
        "pagedown" => forward(grid.count),
        "home" => 0,
        "end" => last,
        _ => return None,
    })
}

pub(super) fn handle_key(
    view: &mut MenuView,
    event: &gpui::KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<MenuView>,
) -> bool {
    let key = event.keystroke.key.as_str();
    if view.gallery.invalid_name && key != "enter" {
        view.gallery.invalid_name = false;
        cx.notify();
    }
    if let Some(field) = view
        .gallery
        .rename
        .as_ref()
        .map(|(_, f)| f)
        .or_else(|| view.text_fields.values().next())
    {
        if key == "enter" && field.read(cx).can_submit(window) {
            submit(view, window, cx);
            return true;
        }
        return false;
    }

    if view.gallery.managing.is_some() {
        return false;
    }
    let screen = &view.frame.screen;
    // A separate key press confirms the load. Repeats are filtered by the
    // parent so holding Enter cannot dismiss the unsaved progress warning.
    if key == "enter"
        && view.focus.is_focused(window)
        && let Some(action) = button(screen, "ButtonLoadConfirm")
    {
        activate(cx, view.frame.revision, action, Vec::new());
        return true;
    }
    if confirming(screen) {
        return false;
    }
    if let Some(search) = &view.gallery.search
        && (event.keystroke.modifiers.platform || event.keystroke.modifiers.control)
        && key == "f"
    {
        search.update(cx, |input, cx| input.focus_and_select(window, cx));
        return true;
    }
    let editing = view
        .gallery
        .search
        .as_ref()
        .is_some_and(|search| search.read(cx).can_submit(window));
    if editing && !matches!(key, "enter" | "down" | "up") {
        return false;
    }
    let mut rows = slots(screen);
    filter_and_sort(&mut rows, view.gallery.query(cx), view.gallery.order);
    let pos = rows.iter().position(|s| s.selected);
    if editing || pos.is_none() {
        if matches!(
            key,
            "enter" | "down" | "up" | "home" | "end" | "left" | "right"
        ) {
            if let Some(row) = if matches!(key, "end" | "up") {
                rows.last()
            } else {
                rows.first()
            } {
                view.focus.focus(window, cx);
                if !row.selected {
                    activate(cx, view.frame.revision, row.action.clone(), Vec::new());
                }
            }
            return true;
        }
        return false;
    }
    if key == "f2" {
        start_rename(view, window, cx);
        return true;
    }
    let Some(pos) = pos else {
        return false;
    };
    let viewport = window.viewport_size();
    let grid = grid(viewport.width.into(), viewport.height.into());
    let action = if let Some(to) = target(key, pos, rows.len(), grid) {
        view.focus.focus(window, cx);
        if to == pos {
            return true;
        }
        Some(rows[to].action.clone())
    } else if key == "enter" && view.focus.is_focused(window) {
        primary(screen)
    } else {
        None
    };
    if let Some(action) = action {
        activate(cx, view.frame.revision, action, Vec::new());
        true
    } else {
        false
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Quiet,
    Primary,
    Danger,
}

fn command(
    id: &'static str,
    label: &'static str,
    icon: Option<&'static str>,
    style: Style,
    cx: &mut Context<MenuView>,
    run: impl Fn(&mut MenuView, &mut Window, &mut Context<MenuView>) + 'static,
) -> AnyElement {
    let gold = style == Style::Primary;
    let danger = style == Style::Danger;
    div()
        .id(id)
        .tab_index(0)
        .role(gpui::accesskit::Role::Button)
        .aria_label(label.to_owned())
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .h(px(36.))
        .px_4()
        .rounded(px(2.))
        .border_1()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .border_color(if gold {
            rgb(0xffdfa0)
        } else if danger {
            rgb(0x8a3a2e)
        } else {
            rgba(0x000000e0)
        })
        .bg(if gold {
            gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(rgb(0xffda92), 0.),
                gpui::linear_color_stop(rgb(0xdba553), 1.),
            )
        } else if danger {
            gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(rgb(0x4a1a14), 0.),
                gpui::linear_color_stop(rgb(0x1e0907), 1.),
            )
        } else {
            super::console::glass(false)
        })
        .text_color(if gold {
            rgb(0x101d2c)
        } else if danger {
            rgb(0xffb1a6)
        } else {
            rgba(super::console::TEXT)
        })
        .hover(move |d| {
            if gold {
                d.bg(rgb(0xffdf9e)).border_color(rgb(0xffebc5))
            } else if danger {
                d.border_color(rgb(0xff8a78))
            } else {
                d.border_color(rgba(super::console::CYAN_EDGE))
            }
        })
        .focus(move |d| {
            d.border_color(if gold {
                rgb(0xffffff)
            } else {
                rgba(super::console::CYAN_EDGE)
            })
        })
        .active(|d| d.opacity(0.8))
        .children(icon.map(|path| Icon::default().path(path).size(px(16.))))
        .child(label)
        .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| run(view, window, cx)))
        .into_any_element()
}

fn dispatch(action: MenuAction) -> impl Fn(&mut MenuView, &mut Window, &mut Context<MenuView>) {
    move |view, _, cx| {
        view.gallery.dismiss();
        activate(cx, view.frame.revision, action.clone(), Vec::new());
        cx.notify();
    }
}

fn metadata(info: &SavePreview, title: &str) -> String {
    [info.map.as_str(), info.faction.as_str(), info.mode.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty() && !part.eq_ignore_ascii_case(title))
        .collect::<Vec<_>>()
        .join("  ·  ")
}

fn picture(info: &SavePreview, height: f32) -> Div {
    div()
        .relative()
        .w_full()
        .h(px(height))
        .flex_shrink_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(0x172635))
        .children(
            info.image
                .as_deref()
                .map(|path| img(path).size_full().object_fit(ObjectFit::Cover)),
        )
        .children(info.image.is_none().then(|| {
            Icon::default()
                .path("icons/map.svg")
                .size(px(36.))
                .text_color(rgb(0x7c93a8))
        }))
        .child(div().absolute().inset_0().bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(rgba(0x03081000), 0.45),
            gpui::linear_color_stop(rgba(0x030810cc), 1.),
        )))
        .children(info.emblem.as_deref().map(|path| {
            div()
                .absolute()
                .bottom_2()
                .left_3()
                .child(img(path).size(px(36.)).object_fit(ObjectFit::Contain))
        }))
        .children(info.elapsed.map(|time| {
            div()
                .absolute()
                .bottom_2()
                .right_3()
                .flex()
                .items_center()
                .gap_1()
                .text_color(rgb(0xffffff))
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .child(Icon::default().path("icons/clock.svg").size(px(13.)))
                .child(SharedString::from(match_clock(time)))
        }))
}

fn card(
    slot: Slot<'_>,
    grid: Grid,
    hovered: bool,
    now: u64,
    cx: &mut Context<MenuView>,
) -> AnyElement {
    let index = slot.index;
    let fresh = slot.new;
    let selected = slot.selected;
    let select = slot.action.clone();
    let right = select.clone();
    let details = metadata(slot.preview, slot.title);
    let when = slot
        .preview
        .timestamp
        .filter(|_| !hovered)
        .map(|stamp| age(now.saturating_sub(stamp), slot.detail))
        .unwrap_or_else(|| slot.detail.to_owned());
    let title = if fresh { "New save" } else { slot.title };
    div()
        .id(("save-card", index))
        .role(gpui::accesskit::Role::ListBoxOption)
        .aria_label(format!("{title}, {details}, {}", slot.detail))
        .aria_selected(selected)
        .tab_index(0)
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .cursor_pointer()
        .rounded(px(2.))
        .overflow_hidden()
        .border_2()
        .border_color(if selected {
            rgba(super::console::GOLD_EDGE)
        } else {
            rgba(0x000000ff)
        })
        .bg(super::console::glass(selected))
        .hover(move |d| {
            d.border_color(if selected {
                rgb(0xfff0b0)
            } else {
                rgba(super::console::CYAN_EDGE)
            })
        })
        .focus(|d| d.border_color(rgba(super::console::CYAN_EDGE)))
        .child(
            picture(slot.preview, grid.image_h)
                .children(hovered.then(|| {
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0xffdda31a))
                        .with_animation(
                            ("save-hover", index),
                            Animation::new(Duration::from_millis(140)),
                            |d, t| d.opacity(t),
                        )
                }))
                .children((fresh || selected).then(|| {
                    div()
                        .absolute()
                        .top_2()
                        .left_2()
                        .rounded(px(2.))
                        .p_1()
                        .bg(if selected { rgb(GOLD) } else { rgb(0x061017) })
                        .text_color(if selected { rgb(0x101820) } else { rgb(GOLD) })
                        .child(
                            Icon::default()
                                .path(if fresh {
                                    "icons/plus.svg"
                                } else {
                                    "icons/check.svg"
                                })
                                .size(px(16.)),
                        )
                })),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .px_3()
                .py_2()
                .gap_1()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_base()
                        .text_color(if selected || fresh {
                            rgb(GOLD)
                        } else {
                            rgb(0xf5f7fa)
                        })
                        .child(SharedString::from(title.to_owned())),
                )
                .child(
                    div()
                        .text_xs()
                        .truncate()
                        .text_color(rgb(MUTED))
                        .child(SharedString::from(if details.is_empty() && !fresh {
                            slot.detail.to_owned()
                        } else {
                            details
                        })),
                )
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(rgb(if fresh { GOLD } else { 0x9bacbe }))
                        .child(SharedString::from(if fresh {
                            "Current game".to_owned()
                        } else {
                            when
                        })),
                ),
        )
        .on_hover(cx.listener(move |view, over: &bool, _, cx| {
            if *over {
                view.gallery.hovered = Some(index);
            } else if view.gallery.hovered == Some(index) {
                view.gallery.hovered = None;
            }
            cx.notify();
        }))
        .on_mouse_up(
            gpui::MouseButton::Right,
            cx.listener(move |view, _, window, cx| {
                if !fresh {
                    if !selected {
                        activate(cx, view.frame.revision, right.clone(), Vec::new());
                    }
                    view.gallery.managing = Some(index);
                    view.focus.focus(window, cx);
                    cx.notify();
                }
            }),
        )
        .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
            view.gallery.dismiss();
            view.focus.focus(window, cx);
            if selected
                && (event.click_count() >= 2 || matches!(event, ClickEvent::Keyboard(_)) || fresh)
            {
                if let Some(action) = primary(&view.frame.screen) {
                    activate(cx, view.frame.revision, action, Vec::new());
                }
            } else {
                activate(cx, view.frame.revision, select.clone(), Vec::new());
            }
            cx.notify();
        }))
        .into_any_element()
}

fn cancel(view: &mut MenuView, window: &mut Window, cx: &mut Context<MenuView>) {
    if view.gallery.dismiss() {
        view.focus.focus(window, cx);
        cx.notify();
    } else if let Some(action) = view.frame.screen.escape_action() {
        activate(cx, view.frame.revision, action, Vec::new());
    }
}

fn dialog(
    view: &mut MenuView,
    window: &mut Window,
    cx: &mut Context<MenuView>,
) -> Option<AnyElement> {
    let screen = &view.frame.screen;
    let renaming = view.gallery.rename.is_some();
    let field = view
        .gallery
        .rename
        .as_ref()
        .map(|(_, field)| field.clone())
        .or_else(|| {
            view.text_fields
                .iter()
                .find(|(key, _)| key.ends_with(":EntryDesc"))
                .map(|(_, field)| field.clone())
        });
    let (heading, label, description, action, danger) = if field.is_some() {
        if !view.gallery.focused_name && !renaming {
            view.gallery.focused_name = true;
            if let Some(input) = &field {
                input.update(cx, |input, cx| input.focus_and_select(window, cx));
            }
        }
        if renaming {
            ("Rename save", "Rename", "", None, false)
        } else {
            ("Save game", "Save game", "", None, false)
        }
    } else if let Some(a) = button(screen, "ButtonDeleteConfirm") {
        (
            "Delete save?",
            "Delete",
            "This permanently removes the selected save.",
            Some(a),
            true,
        )
    } else if let Some(a) = button(screen, "ButtonOverwriteConfirm") {
        (
            "Overwrite save?",
            "Overwrite",
            "The current game will replace this save.",
            Some(a),
            true,
        )
    } else if let Some(a) = button(screen, "ButtonLoadConfirm") {
        (
            "Load game?",
            "Load game",
            "Unsaved progress in the current game will be lost.",
            Some(a),
            false,
        )
    } else {
        return None;
    };
    let preview = if renaming {
        slots(screen)
            .into_iter()
            .find(|s| s.selected)
            .map(|s| s.preview)
    } else {
        screen.current_save.as_ref()
    };
    let commit = if let Some(a) = action {
        command(
            "accept-save",
            label,
            None,
            if danger {
                Style::Danger
            } else {
                Style::Primary
            },
            cx,
            dispatch(a),
        )
    } else {
        command("accept-save", label, None, Style::Primary, cx, submit)
    };
    let compact = window.viewport_size().height < px(560.);
    Some(
        div()
            .flex()
            .flex_col()
            .w(px(474.))
            .max_w_full()
            .max_h_full()
            .rounded(px(3.))
            .overflow_hidden()
            .bg(rgba(0x061017fa))
            .border_1()
            .border_color(rgb(0x5a666d))
            .shadow_lg()
            .children(preview.map(|p| picture(p, if compact { 102. } else { 194. })))
            .child(
                div()
                    .id("save-details")
                    .overflow_y_scrollbar()
                    .flex()
                    .flex_col()
                    .min_h(px(0.))
                    .gap_3()
                    .p_5()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading),
                    )
                    .children(
                        preview
                            .map(|p| metadata(p, ""))
                            .filter(|v| !v.is_empty())
                            .map(|detail| {
                                div()
                                    .text_sm()
                                    .truncate()
                                    .text_color(rgb(MUTED))
                                    .child(SharedString::from(detail))
                            }),
                    )
                    .children((!description.is_empty()).then(|| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(GOLD))
                                    .child(SharedString::from(view.gallery.selected_title.clone())),
                            )
                            .child(div().text_sm().text_color(rgb(MUTED)).child(description))
                    }))
                    .children(field.map(|field| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_sm().text_color(rgb(MUTED)).child("Save name"))
                            .children(view.gallery.invalid_name.then(|| {
                                div()
                                    .text_xs()
                                    .text_color(rgb(0xffb4a9))
                                    .child("Enter a name for this save.")
                            }))
                            .child(field)
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .mt_2()
                            .child(command(
                                "dismiss-save",
                                "Cancel",
                                None,
                                Style::Quiet,
                                cx,
                                cancel,
                            ))
                            .child(commit),
                    ),
            )
            .into_any_element(),
    )
}

pub(super) fn render(
    view: &mut MenuView,
    saving: bool,
    window: &mut Window,
    cx: &mut Context<MenuView>,
) -> AnyElement {
    let viewport = window.viewport_size();
    let mut grid = grid(viewport.width.into(), viewport.height.into());
    let stage = div()
        .relative()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p_4()
        .children(
            view.frame
                .screen
                .shell_backdrop
                .as_deref()
                .filter(|_| view.shell_backdrop_ready)
                .map(|path| {
                    div()
                        .absolute()
                        .inset_0()
                        .child(img(path).size_full().object_fit(ObjectFit::Cover))
                }),
        )
        .child(div().absolute().inset_0().bg(rgba(0x040912b8)));
    if let Some(d) = dialog(view, window, cx) {
        return stage.child(d).into_any_element();
    }
    let screen = &view.frame.screen;
    let mut rows = slots(screen);
    let full_len = rows.len();
    let has_saves = rows.iter().any(|row| !row.new);
    let search = has_saves.then(|| view.gallery.search_field(cx));
    let filtering = !view.gallery.query(cx).is_empty();
    filter_and_sort(&mut rows, view.gallery.query(cx), view.gallery.order);
    if rows.len() <= grid.cols {
        grid.image_h = (f32::from(viewport.height) - 362.)
            .clamp(90., if rows.len() == 1 { 224. } else { 184. });
    }
    let selected = rows.iter().position(|s| s.selected);
    let active = selected.map(|i| rows[i]);
    if let Some(slot) = active {
        view.gallery.selected_title = slot.title.to_owned();
    }
    let page = selected.unwrap_or_default() / grid.count;
    let pages = rows.len().div_ceil(grid.count);
    let visible = &rows[page * grid.count..((page + 1) * grid.count).min(rows.len())];
    let count = rows.iter().filter(|s| !s.new).count();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut body = div()
        .id("save-grid")
        .min_h(px(0.))
        .overflow_y_scrollbar()
        .flex()
        .flex_col()
        .gap_3()
        .p_4();
    if rows.is_empty() {
        body = body.child(
            div()
                .flex()
                .flex_col()
                .h(px(190.))
                .items_center()
                .justify_center()
                .gap_2()
                .text_color(rgb(MUTED))
                .child(Icon::default().path("icons/folder-open.svg").size(px(32.)))
                .child(
                    div()
                        .text_lg()
                        .text_color(rgb(0xf2f5fa))
                        .child(if filtering {
                            "No matching saves"
                        } else {
                            "No saved games"
                        }),
                )
                .child(div().text_sm().child(if filtering {
                    "Try a different name, map or faction."
                } else {
                    "Save a game from the pause menu to see it here."
                })),
        );
    }
    for chunk in visible.chunks(grid.cols) {
        let mut line = div().flex().w_full().flex_shrink_0().gap_3();
        for slot in chunk {
            line = line.child(card(
                *slot,
                grid,
                view.gallery.hovered == Some(slot.index),
                now,
                cx,
            ));
        }
        if rows.len() > grid.cols {
            for _ in chunk.len()..grid.cols {
                line = line.child(div().flex_1().border_2().border_color(rgba(0)));
            }
        }
        body = body.child(line);
    }
    let managing = active.is_some_and(|s| !s.new && view.gallery.managing == Some(s.index));
    let mut tools = div().flex().items_center().gap_2();
    if managing {
        tools = tools
            .child(command(
                "close-tools",
                "Done",
                None,
                Style::Quiet,
                cx,
                cancel,
            ))
            .child(command(
                "rename-save",
                "Rename",
                None,
                Style::Quiet,
                cx,
                start_rename,
            ));
        if let Some(delete) = button(screen, "ButtonDelete") {
            tools = tools.child(command(
                "delete-save",
                "Delete",
                None,
                Style::Danger,
                cx,
                dispatch(delete),
            ));
        }
    } else {
        if let Some(slot) = active.filter(|s| !s.new) {
            let index = slot.index;
            tools = tools.child(command(
                "manage-save",
                "Manage…",
                None,
                Style::Quiet,
                cx,
                move |view, window, cx| {
                    view.gallery.managing = Some(index);
                    view.focus.focus(window, cx);
                    cx.notify();
                },
            ));
        }
        if let Some(action) = primary(screen).filter(|_| active.is_some()) {
            let overwrite = saving && active.is_some_and(|s| !s.new);
            let label = if overwrite {
                "Overwrite…"
            } else if saving {
                "New save"
            } else {
                "Load game"
            };
            tools = tools.child(command(
                "use-save",
                label,
                Some(if saving {
                    "icons/save.svg"
                } else {
                    "icons/play.svg"
                }),
                Style::Primary,
                cx,
                dispatch(action),
            ));
        }
    }
    let mut paging = div()
        .flex()
        .items_center()
        .gap_2()
        .text_sm()
        .text_color(rgb(MUTED));
    if pages > 1 {
        if page > 0 {
            paging = paging.child(command(
                "previous-saves",
                "Previous",
                None,
                Style::Quiet,
                cx,
                dispatch(rows[(page - 1) * grid.count].action.clone()),
            ));
        }
        paging = paging.child(SharedString::from(format!("{} / {pages}", page + 1)));
        if page + 1 < pages {
            paging = paging.child(command(
                "next-saves",
                "Next",
                None,
                Style::Quiet,
                cx,
                dispatch(rows[(page + 1) * grid.count].action.clone()),
            ));
        }
    } else {
        paging = paging.child(SharedString::from(format!(
            "{count} {}",
            if count == 1 { "save" } else { "saves" }
        )));
    }
    let heading = if saving { "Save game" } else { "Load game" };
    let width = if full_len <= 1 {
        grid.width.min(490.)
    } else if full_len == 2 {
        grid.width.min(760.)
    } else {
        grid.width
    };
    let header = div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .flex_wrap()
        .gap_3()
        .px(px(12.))
        .py(px(8.))
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(rgb(0x23627b), 0.),
            gpui::linear_color_stop(rgb(0x0e3246), 1.),
        ))
        .border_b_1()
        .border_color(rgb(0x000000))
        .child(command(
            "leave-saves",
            "Back",
            Some("icons/arrow-left.svg"),
            Style::Quiet,
            cx,
            cancel,
        ))
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::BOLD)
                .child(SharedString::from(heading.to_string().to_uppercase())),
        )
        .child(div().flex_1())
        .child(paging);
    let content = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(header)
        .children(search.map(|field| {
            let mut bar = div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .px_4()
                .pt_3()
                .gap_2()
                .child(div().flex_1().min_w(px(0.)).child(field));
            if filtering {
                bar = bar.child(command(
                    "clear-save-search",
                    "Clear",
                    None,
                    Style::Quiet,
                    cx,
                    |view, window, cx| {
                        view.gallery.clear_search(cx);
                        view.focus.focus(window, cx);
                        cx.notify();
                    },
                ));
            }
            bar.child(command(
                "sort-saves",
                view.gallery.order.label(),
                None,
                Style::Quiet,
                cx,
                |view, window, cx| {
                    view.gallery.dismiss();
                    view.gallery.order = view.gallery.order.next();
                    view.focus.focus(window, cx);
                    cx.notify();
                },
            ))
        }))
        .children(screen.save_error.as_ref().map(|error| {
            div()
                .px_4()
                .pt_3()
                .text_sm()
                .text_color(rgb(0xffb4a9))
                .child(SharedString::from(error.clone()))
        }))
        .child(body)
        .children((!rows.is_empty()).then(|| {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_2()
                .p_4()
                .border_t_1()
                .border_color(rgb(0x000000))
                .bg(rgb(0x040b10))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .min_w(px(0.))
                        .text_sm()
                        .text_color(rgb(MUTED))
                        .child(SharedString::from(
                            active
                                .map_or("", |s| {
                                    if s.new {
                                        s.preview.map.as_str()
                                    } else {
                                        s.detail
                                    }
                                })
                                .to_owned(),
                        )),
                )
                .child(tools)
        }));
    let panel = super::console::panel(content)
        .relative()
        .w(px(width))
        .max_w_full()
        .max_h_full();
    stage.child(panel).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paging_keeps_the_last_partial_page_reachable() {
        let grid = grid(1024., 720.);
        assert_eq!(grid.count, 6);
        assert_eq!(target("pagedown", 4, 8, grid), Some(7));
        assert_eq!(target("up", 7, 8, grid), Some(4));
        assert_eq!(target("left", 0, 8, grid), Some(0));
        assert_eq!(target("down", 0, 0, grid), None);
    }

    #[test]
    fn navigation_stops_at_edges_without_moving_sideways() {
        let grid = grid(1024., 720.);
        assert_eq!(target("up", 2, 8, grid), Some(2));
        assert_eq!(target("down", 5, 8, grid), Some(7));
        assert_eq!(target("down", 6, 8, grid), Some(6));
        assert_eq!(target("pageup", 4, 8, grid), Some(4));
        assert_eq!(target("pagedown", 6, 8, grid), Some(6));
        assert_eq!(target("pageup", 7, 8, grid), Some(1));
    }

    #[test]
    fn rename_requires_a_selected_existing_slot() {
        let row = |new_save, selected| MenuControl::SaveRow {
            action: MenuAction::Select {
                name: "PopupSaveLoad.wnd:ListboxGames".into(),
                index: 2,
            },
            text: "Base".into(),
            detail: String::new(),
            new_save,
            enabled: true,
            selected: Some(selected),
            preview: SavePreview::default(),
        };
        let rename = MenuAction::RenameSave {
            index: 2,
            value: "Expansion".into(),
        };
        assert!(row(false, true).permits(&rename));
        assert!(!row(true, true).permits(&rename));
        assert!(!row(false, false).permits(&rename));
        assert!(!row(false, true).permits(&MenuAction::RenameSave {
            index: 1,
            value: "Wrong".into()
        }));
    }

    #[test]
    fn preview_details_avoid_repeating_a_default_map_title() {
        let preview = SavePreview {
            map: "Lone Eagle".into(),
            faction: "China".into(),
            mode: "Skirmish".into(),
            ..Default::default()
        };
        assert_eq!(metadata(&preview, "Lone Eagle"), "China  ·  Skirmish");
        assert_eq!(
            metadata(&preview, "Expansion"),
            "Lone Eagle  ·  China  ·  Skirmish"
        );
    }

    #[test]
    fn save_gallery_search_and_sort_preserve_original_row_actions() {
        let fixture = [
            ("New save", "", None),
            ("Zulu", "Alpine", Some(15)),
            ("Água", "Dust", Some(25)),
            ("Bravo", "Alpine", Some(5)),
        ];
        let fields = fixture.map(|(name, map, stamp)| {
            (
                name,
                SavePreview {
                    map: map.into(),
                    timestamp: stamp,
                    faction: "China".into(),
                    ..Default::default()
                },
            )
        });
        let actions: Vec<_> = (0..4)
            .map(|index| MenuAction::Select {
                name: "SaveLoad.wnd:ListboxGames".into(),
                index,
            })
            .collect();
        let mut rows: Vec<_> = fields
            .iter()
            .enumerate()
            .map(|(index, (title, preview))| Slot {
                index,
                action: &actions[index],
                title,
                detail: "",
                preview,
                new: index == 0,
                selected: index == 1,
            })
            .collect();
        let indices = |rows: &[Slot<'_>]| rows.iter().map(|s| s.index).collect::<Vec<_>>();
        filter_and_sort(&mut rows, "", SaveOrder::Newest);
        assert_eq!(indices(&rows), [0, 2, 1, 3]);
        filter_and_sort(&mut rows, "", SaveOrder::Oldest);
        assert_eq!(indices(&rows), [0, 3, 1, 2]);
        let mut unicode = rows.clone();
        filter_and_sort(&mut unicode, " ÁGUa  ", SaveOrder::Map);
        assert_eq!(indices(&unicode), [2]);
        assert!(!unicode[0].selected);
        filter_and_sort(&mut rows, "CHINA alpi", SaveOrder::Name);
        assert_eq!(indices(&rows), [3, 1]);
        assert_eq!(rows[0].action, &actions[3]);
        assert!(rows[1].selected);
        filter_and_sort(&mut rows, "not found", SaveOrder::Newest);
        assert!(rows.is_empty());
    }

    #[test]
    fn age_and_names() {
        assert_eq!(age(22, "date"), "Just now");
        assert_eq!(age(3600, "date"), "1 hour ago");
        assert_eq!(age(604800, "date"), "date");
        assert!(!valid_name("  "));
        assert!(!valid_name(&"α".repeat(65)));
        assert!(valid_name("First base"));
    }
}
