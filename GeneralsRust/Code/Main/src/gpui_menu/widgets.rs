//! Shell menu widgets: lobby slots, map preview, credits, choice lists and sliders.
use super::console;
use super::*;
use gpui_kit::{linear_color_stop, linear_gradient};

pub(super) fn render_lobby(
    headings: &[Option<&str>; 4],
    slots: &[[Option<&MenuControl>; 4]],
    text_fields: &BTreeMap<String, Entity<text_input::TextInput>>,
    section: usize,
    revision: u64,
    open_picker: Option<&str>,
    colors: &ColorTokens,
    height: f32,
    cx: &mut Context<MenuView>,
) -> gpui::AnyElement {
    let cell = |column: usize| {
        div()
            .min_w(px(0.))
            .flex_basis(px(0.))
            .flex_grow([1.28, 0.86, 1.55, 0.61][column])
    };
    let row = || {
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
    };
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .min_w(px(480.))
        .rounded_sm()
        .border_1()
        .border_color(rgba(0x6287a766))
        .bg(rgba(0x081222b8))
        .tab_group()
        .tab_index(section as isize)
        .tab_stop(false)
        .child(
            row()
                .py_2()
                .bg(rgba(0x182e42ee))
                .border_b_1()
                .border_color(rgba(0x6287a766))
                .children(headings.iter().enumerate().map(|(column, label)| {
                    cell(column)
                        .px_1()
                        .truncate()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(0xe0b86cff))
                        .child(SharedString::from(label.unwrap_or_default().to_uppercase()))
                })),
        )
        .children(slots.iter().enumerate().map(|(index, slot)| {
            let stripe = if index % 2 == 0 {
                rgba(0x09132248)
            } else {
                rgba(0x172e4666)
            };
            row()
                // Leave the career summary visible below all eight slots at 800p.
                .min_h(px(((height - 466.) / 8.).clamp(36., 54.)))
                .bg(stripe)
                .border_t_1()
                .border_color(rgba(0x6287a72a))
                .hover(|style| style.bg(rgba(0x24445dbb)))
                .children(slot.iter().enumerate().map(|(column, control)| {
                    let cell = cell(column);
                    let tab_index = index * slot.len() + column;
                    match control {
                        Some(MenuControl::Choices(choices)) => cell.child(render_choices(
                            choices,
                            tab_index,
                            revision,
                            true,
                            open_picker,
                            colors,
                            cx,
                        )),
                        Some(MenuControl::Text(text)) => cell
                            .tab_group()
                            .tab_index(tab_index as isize)
                            .tab_stop(false)
                            .children(text_fields.get(&text.name).cloned()),
                        _ => cell,
                    }
                }))
        }))
        .into_any_element()
}

pub(super) fn render_map_preview(
    preview: &MapPreview,
    section: usize,
    revision: u64,
    colors: &ColorTokens,
    sidebar: f32,
    cx: &mut Context<MenuView>,
) -> gpui::AnyElement {
    let width = preview.width as f32;
    let height = preview.height as f32;
    // Leave space for edge pins and preserve the native aspect ratio.
    let scale = (sidebar - 54.) / width.max(height).max(1.);
    let has_interactive_pins = preview.positions.iter().any(|p| p.enabled);
    let canvas = div()
        .relative()
        .w(px(width * scale))
        .h(px(height * scale))
        .flex_shrink_0()
        .max_w_full()
        .rounded_sm()
        .border_1()
        .border_color(rgba(0x6287a7aa))
        .bg(rgba(0x091426ff))
        .shadow_md()
        .tab_group()
        .tab_index(section as isize)
        .tab_stop(false)
        // Clip only the map image so start-position pins near map edges are never cut in half.
        .child(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .rounded_sm()
                .children(preview.image.as_deref().map(|path| {
                    img(path)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Fill)
                })),
        )
        .children(
            preview
                .positions
                .iter()
                .enumerate()
                .map(|(index, position)| {
                    let name = position.name.clone();
                    let (bg_color, border_color, text_color) = if position.occupied {
                        (rgba(0xe0b86cff), rgba(0xffe4a6ff), rgb(0x101c29).into())
                    } else {
                        (rgba(0x071421ef), rgba(0xa2c8e3ef), colors.foreground)
                    };
                    let button = div()
                        .id(SharedString::from(name.clone()))
                        .absolute()
                        .left(gpui::relative(f32::from(position.x_thousandths) / 1000.0))
                        .top(gpui::relative(f32::from(position.y_thousandths) / 1000.0))
                        .ml(px(-13.))
                        .mt(px(-13.))
                        .size(px(26.))
                        .rounded_full()
                        .border_2()
                        .border_color(border_color)
                        .bg(bg_color)
                        .shadow_sm()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(text_color)
                        .child(SharedString::from(position.text.clone()));
                    if position.enabled {
                        let context_name = name.clone();
                        button
                            .tab_index(index as isize)
                            .cursor_pointer()
                            .focus(|style| {
                                style
                                    .bg(rgba(0x215478ff))
                                    .text_color(rgb(0xffffff))
                                    .border_color(rgba(0xffdeb0ff))
                            })
                            .hover(|style| {
                                style
                                    .bg(rgba(0x215478ff))
                                    .text_color(rgb(0xffffff))
                                    .border_color(rgba(0xffdeb0ff))
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                activate(
                                    cx,
                                    revision,
                                    MenuAction::Press(name.clone()),
                                    view.text_edits(cx),
                                );
                            }))
                            .on_mouse_up(
                                gpui::MouseButton::Right,
                                cx.listener(move |view, _, _, cx| {
                                    activate(
                                        cx,
                                        revision,
                                        MenuAction::RightPress(context_name.clone()),
                                        view.text_edits(cx),
                                    );
                                }),
                            )
                    } else {
                        button.opacity(0.85)
                    }
                }),
        );
    div()
        .flex()
        .flex_col()
        .items_center()
        .flex_shrink_0()
        .w_full()
        .gap_2()
        .child(canvas)
        .children(has_interactive_pins.then(|| {
            div()
                .text_size(px(13.))
                .text_color(rgb(0xc5d4e3))
                .text_center()
                .child("Click to assign · Right-click to clear")
        }))
        .into_any_element()
}

pub(super) fn render_credits(
    lines: &[CreditLine],
    revision: u64,
    _colors: &ColorTokens,
    logo: Option<&std::path::Path>,
) -> gpui::AnyElement {
    use gpui_kit::{linear_color_stop, linear_gradient};
    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgb(0x0a2230), 0.),
            linear_color_stop(rgb(0x02070b), 0.85),
        ))
        .child(
            div()
                .relative()
                .flex_1()
                .overflow_hidden()
                .children(lines.iter().map(|line| {
                    let row = div()
                        .absolute()
                        .w_full()
                        .top(gpui::relative(f32::from(line.y_thousandths) / 1_000.0))
                        .text_color(gpui::rgba(line.rgba))
                        .text_center();
                    let row = if line.emphasized {
                        row.text_base()
                            .line_height(px(19.))
                            .font_weight(FontWeight::SEMIBOLD)
                    } else {
                        row.text_sm().line_height(px(16.))
                    };
                    if let Some(second) = &line.second {
                        // Credits.cpp centers columns on the screen thirds.
                        row.flex()
                            .px(gpui::relative(1. / 6.))
                            .child(div().flex_1().child(SharedString::from(line.text.clone())))
                            .child(div().flex_1().child(SharedString::from(second.clone())))
                    } else {
                        row.px_8().child(SharedString::from(line.text.clone()))
                    }
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .flex_shrink_0()
                .p_3()
                .bg(rgb(0x040b10))
                .border_t_1()
                .border_color(rgba(0x000000ff))
                .child(
                    div()
                        .id(MenuAction::DismissCredits.element_id())
                        .tab_index(0)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_4()
                        .h(px(40.))
                        .aria_label("Back")
                        .rounded(px(2.))
                        .border_1()
                        .border_color(rgba(0x000000e0))
                        .bg(console::glass(false))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(console::TEXT))
                        .focus(|style| style.border_color(rgba(console::CYAN_EDGE)))
                        .hover(|style| style.border_color(rgba(console::CYAN_EDGE)))
                        .child(
                            gpui_kit::component::Icon::default()
                                .path("icons/arrow-left.svg")
                                .size(px(18.)),
                        )
                        .child("BACK")
                        .on_click(move |_, _, cx| {
                            activate(cx, revision, MenuAction::DismissCredits, Vec::new())
                        }),
                )
                .children(logo.map(|path| {
                    img(path)
                        .w(px(160.))
                        .h(px(44.))
                        .object_fit(ObjectFit::Contain)
                })),
        )
        .into_any_element()
}

/// Hover group shared by each dropdown Button and its console face.
const CHOICE_GROUP: &str = "console-choice";

/// The console face of a dropdown trigger or row: glass with a black edge
/// that lights cyan under the pointer or keyboard focus, gold when `chosen`.
/// Rows mark the chosen entry with a gold strip on the left instead of a
/// full gold frame.
fn choice_face(chosen: bool, enabled: bool, focused: bool, row: bool) -> gpui::Div {
    let edge = if !enabled {
        0x00000080
    } else if chosen && !row {
        console::GOLD_EDGE
    } else if focused {
        console::CYAN_EDGE
    } else if row {
        0x00000000
    } else {
        0x000000e0
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .w_full()
        .rounded(px(2.))
        .border_1()
        .border_color(rgba(edge))
        .when(row && chosen, |face| {
            face.border_l_2().border_color(rgba(console::GOLD_EDGE))
        })
        .map(|face| {
            if row && !chosen {
                face.bg(rgba(0x00000000))
            } else if enabled {
                face.bg(console::glass(chosen))
            } else {
                face.bg(rgba(0x050c11cc))
            }
        })
        .text_sm()
        .text_color(rgba(if !enabled {
            0x5f7884ff
        } else if chosen {
            console::GOLD
        } else {
            console::TEXT
        }))
        .when(enabled, |face| {
            face.group_hover(CHOICE_GROUP, move |style| {
                let style = style.border_color(rgba(if chosen && !row {
                    0xfff0b0ff
                } else {
                    console::CYAN_EDGE
                }));
                if row && !chosen {
                    style.bg(console::glass(false))
                } else {
                    style
                }
            })
        })
}

fn choice_label(text: &str, option: Option<&MenuChoice>, reserve_marker: bool) -> gpui::Div {
    let has_swatch = option.and_then(|item| item.swatch_rgb).is_some();
    let has_icon = option.and_then(|item| item.icon.as_deref()).is_some();
    let fallback_random = reserve_marker && !has_swatch && !has_icon;
    let marker = div()
        .size(px(18.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .children(option.and_then(|item| item.swatch_rgb).map(|color| {
            div()
                .size(px(12.))
                .rounded(px(1.))
                .border_1()
                .border_color(rgba(0x000000ff))
                .bg(rgb(color))
        }))
        .children(
            option
                .and_then(|item| item.icon.as_deref())
                .map(|path| img(path).size_full().object_fit(ObjectFit::Contain)),
        )
        .children(fallback_random.then(|| {
            div()
                .size(px(16.))
                .rounded(px(2.))
                .border_1()
                .border_color(rgba(0xc9a24aff))
                .bg(rgba(0x2a2108ff))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xe0b86cff))
                .child("?")
        }));
    div()
        .flex()
        .items_center()
        .flex_1()
        .min_w(px(0.))
        .overflow_hidden()
        .gap_2()
        .when(reserve_marker, |label| label.child(marker))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(SharedString::from(text.to_owned())),
        )
}

pub(super) fn render_choices(
    choices: &MenuChoices,
    index: usize,
    revision: u64,
    roster: bool,
    open_picker: Option<&str>,
    colors: &ColorTokens,
    cx: &Context<MenuView>,
) -> gpui::AnyElement {
    let enabled = choices.enabled && choices.items.iter().any(|item| item.enabled);
    let is_open = open_picker == Some(choices.name.as_str());
    let current = choices.selected.and_then(|index| choices.items.get(index));
    let label = if choices.current_text.is_empty() {
        if enabled { "Choose…" } else { "Unavailable" }
    } else {
        &choices.current_text
    };
    let has_badges = choices.items.iter().any(|item| item.icon.is_some());
    let has_swatches = choices.items.iter().any(|item| item.swatch_rgb.is_some());
    let reserve_marker = has_badges || has_swatches;
    // The Button stays invisible and keeps focus, keys and aria; the console
    // face inside it draws the glass so the kit's ghost hover never shows.
    let face = choice_face(is_open, enabled, false, false)
        .min_h(px(if roster { 30. } else { 36. }))
        .pl(px(8.))
        .pr(px(6.))
        .child(choice_label(
            label,
            current,
            reserve_marker && (!roster || enabled),
        ))
        .children(enabled.then(|| {
            div()
                .flex_none()
                .text_size(px(9.))
                .text_color(rgba(if is_open {
                    console::GOLD
                } else {
                    console::MUTED
                }))
                .child(if is_open { "▲" } else { "▼" })
        }));
    let trigger = Button::new(SharedString::from(choices.name.clone()))
        .ghost()
        .with_size(Size::Small)
        .when(roster, |button| button.compact())
        .disabled(!enabled)
        .tab_stop(enabled)
        .aria_expanded(is_open)
        .accessibility_label(label.to_owned())
        .when(label.chars().count() > 16, |button| {
            button.tooltip(label.to_owned())
        })
        .tab_index(index as isize)
        .w_full()
        .h_auto()
        .p_0()
        .rounded(px(2.))
        .group(CHOICE_GROUP)
        .when(enabled, |button| button.cursor_pointer())
        .child(face);
    let picker = if enabled {
        let owner = cx.entity().downgrade();
        let name = choices.name.clone();
        let open_name = name.clone();
        let open_owner = owner.clone();
        let items = choices.items.clone();
        let selected = choices.selected;
        let width = if has_swatches {
            172.
        } else if has_badges {
            256.
        } else {
            188.
        };
        let anchor = if (roster && index >= 16) || (!roster && choices.caption.is_some()) {
            gpui::Anchor::BottomLeft
        } else {
            gpui::Anchor::TopLeft
        };
        Popover::new(SharedString::from(format!("{name}/picker")))
            .appearance(false)
            .trigger_style(gpui::StyleRefinement::default().w_full())
            .anchor(anchor)
            .offset(px(4.))
            .open(is_open)
            .on_open_change(move |open, _, cx| {
                let _ = open_owner.update(cx, |view, cx| {
                    if *open {
                        view.open_picker = Some(open_name.clone());
                    } else if view.open_picker.as_deref() == Some(open_name.as_str()) {
                        view.open_picker = None;
                    }
                    cx.notify();
                });
            })
            .trigger(trigger)
            .content(move |_, window, cx| {
                let list_id = SharedString::from(format!("choices/{name}"));
                let handles: Vec<_> = items
                    .iter()
                    .enumerate()
                    .map(|(row, _)| {
                        window
                            .use_keyed_state((list_id.clone(), row), cx, |_, cx| cx.focus_handle())
                            .read(cx)
                            .clone()
                    })
                    .collect();
                let rows: Vec<_> = items
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.enabled)
                    .map(|(row, _)| (row, handles[row].clone()))
                    .collect();
                // Only move focus on opening. Preserve the highlighted row on redraw.
                let popup = cx.entity().downgrade();
                let scroll = window
                    .use_keyed_state(list_id.clone(), cx, |window, _| {
                        let scroll = gpui::ScrollHandle::default();
                        if let Some((row, handle)) = rows
                            .iter()
                            .find(|(row, _)| Some(*row) == selected)
                            .or_else(|| rows.first())
                        {
                            scroll.scroll_to_item(*row);
                            let handle = handle.clone();
                            window.on_next_frame(move |window, cx| {
                                if popup
                                    .upgrade()
                                    .is_some_and(|popup| popup.read(cx).is_open())
                                {
                                    handle.focus(window, cx);
                                }
                            });
                        }
                        scroll
                    })
                    .read(cx)
                    .clone();
                let key_scroll = scroll.clone();
                // Outer non-scrolling wrapper holds border/bg/shadow so borders never scroll off.
                div()
                    .relative()
                    .w(px(width))
                    .max_w(window.viewport_size().width - px(16.))
                    .max_h(px(268.).min(window.viewport_size().height - px(24.)))
                    .on_key_down(move |event, window, cx| {
                        let current = rows
                            .iter()
                            .position(|(_, handle)| handle.is_focused(window));
                        let last = rows.len().saturating_sub(1);
                        let next = match event.keystroke.key.as_str() {
                            "home" => 0,
                            "end" => last,
                            "up" => current.map_or(last, |i| i.saturating_sub(1)),
                            "down" => current.map_or(0, |i| (i + 1).min(last)),
                            _ => return,
                        };
                        if let Some((row, handle)) = rows.get(next) {
                            key_scroll.scroll_to_item(*row);
                            handle.focus(window, cx);
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    })
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .p(px(3.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(rgba(0x0a0d10ff))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgba(0x5a666dff), 0.),
                        linear_color_stop(rgba(0x262e33ff), 1.),
                    ))
                    .shadow_lg()
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .p(px(3.))
                            .rounded(px(2.))
                            .border_1()
                            .border_color(rgba(0x000000ff))
                            .bg(rgba(0x061017fa))
                            .id(list_id)
                            .track_scroll(&scroll)
                            .overflow_y_scroll()
                            .children(items.iter().enumerate().map(|(row, item)| {
                                let event = MenuAction::Select {
                                    name: name.clone(),
                                    index: row,
                                };
                                let owner = owner.clone();
                                let is_selected = selected == Some(row);
                                let focused = handles[row].is_focused(window);
                                Button::new(event.element_id())
                                    .ghost()
                                    .with_size(Size::Small)
                                    .track_focus(&handles[row])
                                    .tab_stop(item.enabled)
                                    .accessibility_label(item.text.clone())
                                    .selected(is_selected)
                                    .disabled(!item.enabled)
                                    .w_full()
                                    .h_auto()
                                    .p_0()
                                    .rounded(px(2.))
                                    .flex_shrink_0()
                                    .group(CHOICE_GROUP)
                                    .when(item.enabled, |button| button.cursor_pointer())
                                    .child(
                                        choice_face(is_selected, item.enabled, focused, true)
                                            .min_h(px(28.))
                                            .pl(px(6.))
                                            .pr(px(8.))
                                            .child(choice_label(
                                                &item.text,
                                                Some(item),
                                                reserve_marker,
                                            ))
                                            .children(is_selected.then(|| {
                                                div()
                                                    .flex_none()
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgba(console::GOLD))
                                                    .child("✓")
                                            })),
                                    )
                                    .on_click(cx.listener(move |state, _, window, cx| {
                                        let edits = owner
                                            .upgrade()
                                            .map(|view| view.read(cx).text_edits(cx))
                                            .unwrap_or_default();
                                        activate(cx, revision, event.clone(), edits);
                                        state.dismiss(window, cx);
                                    }))
                            })),
                    )
                    .vertical_scrollbar(&scroll)
            })
            .into_any_element()
    } else {
        trigger.into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .children(choices.caption.as_ref().map(|caption| {
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.foreground)
                .child(SharedString::from(caption.clone()))
        }))
        .child(picker)
        .into_any_element()
}

// The WND and saved Skirmish preferences still use ticks per second.
pub(super) fn game_speed_label(rate: i32) -> String {
    match rate {
        15 => "Slow (0.5×)".into(),
        30 => "Normal (1×)".into(),
        45 => "Fast (1.5×)".into(),
        60 => "Very Fast (2×)".into(),
        61.. => "Unlimited".into(),
        _ => format!("{:.2}×", rate as f64 / 30.),
    }
}

pub(super) fn render_slider(
    slider: &MenuSlider,
    index: usize,
    revision: u64,
    dragging_slider: Option<&(String, i32)>,
    colors: &ColorTokens,
    cx: &Context<MenuView>,
) -> gpui::AnyElement {
    let name = slider.name.clone();
    let min = slider.min;
    let max = slider.max.max(min);
    let span = f64::from(max) - f64::from(min);
    // Use optimistic local value while dragging to prevent rubber-banding and IPC spam.
    let display_value = dragging_slider
        .filter(|(drag_name, _)| drag_name == &name)
        .map(|(_, val)| (*val).clamp(min, max))
        .unwrap_or(slider.value.clamp(min, max));
    let fraction = if span > 0.0 {
        ((f64::from(display_value) - f64::from(min)) / span).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let enabled = slider.enabled && min < max;
    let step_size = if max.saturating_sub(min) >= 1000 {
        100
    } else if max.saturating_sub(min) >= 100 {
        5
    } else {
        1
    };
    let owner = cx.entity().downgrade();
    let move_owner = owner.clone();
    let up_owner = owner.clone();
    let down_name = name.clone();
    let move_name = name.clone();
    let key_track_name = name.clone();
    // Inset by the thumb radius so the endpoints stay inside the hit area.
    let game_speed = name == "SkirmishGameOptionsMenu.wnd:SliderGameSpeed";
    use gpui::{linear_color_stop, linear_gradient};
    let accent = gpui::Hsla::from(rgb(0xf5ce86));
    let icon = match name.rsplit(':').next().unwrap_or_default() {
        "SliderMusicVolume" => Some("icons/music.svg"),
        "SliderSFXVolume" => Some("icons/audio-lines.svg"),
        "SliderVoiceVolume" => Some("icons/mic.svg"),
        "SliderGamma" => Some("icons/sun.svg"),
        "SliderScrollSpeed" => Some("icons/mouse.svg"),
        "SliderGameSpeed" => Some("icons/gauge.svg"),
        _ => None,
    };
    let metal = |top, bottom| {
        linear_gradient(
            180.,
            linear_color_stop(rgba(top), 0.),
            linear_color_stop(rgba(bottom), 1.),
        )
    };
    let track = div()
        .id(SharedString::from(format!("{name}/track")))
        .role(gpui::accesskit::Role::Slider)
        .aria_label(slider.text.clone())
        .when(game_speed, |track| {
            track.aria_value(game_speed_label(display_value))
        })
        .aria_numeric_value(f64::from(display_value))
        .aria_min_numeric_value(f64::from(min))
        .aria_max_numeric_value(f64::from(max))
        .aria_numeric_value_step(f64::from(step_size))
        .relative()
        .flex_1()
        .h(px(36.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded_sm()
        .border_1()
        .border_color(rgba(0x00000000))
        .when(enabled, |d| {
            d.cursor_pointer()
                .tab_index(1)
                .focus_visible(|style| style.border_color(accent))
                .on_key_down(
                    cx.listener(move |view, key: &gpui::KeyDownEvent, window, cx| {
                        let next = match key.keystroke.key.as_str() {
                            "left" => display_value.saturating_sub(step_size),
                            "right" => display_value.saturating_add(step_size),
                            "pageup" if game_speed => (display_value / 15 + 1) * 15,
                            "pagedown" if game_speed => (display_value - 1) / 15 * 15,
                            "pageup" => display_value.saturating_add(step_size * 5),
                            "pagedown" => display_value.saturating_sub(step_size * 5),
                            "home" => min,
                            "end" => max,
                            "up" | "down" => {
                                if key.keystroke.key == "up" {
                                    window.focus_prev(cx);
                                } else {
                                    window.focus_next(cx);
                                }
                                window.prevent_default();
                                cx.stop_propagation();
                                return;
                            }
                            _ => return,
                        }
                        .clamp(min, max);
                        if next != display_value {
                            activate(
                                cx,
                                view.frame.revision,
                                MenuAction::SetSlider {
                                    name: key_track_name.clone(),
                                    value: next,
                                },
                                view.text_edits(cx),
                            );
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                    }),
                )
        })
        .child(
            div()
                .relative()
                .w_full()
                .h(px(32.))
                .flex()
                .items_center()
                // Tick positions share the same endpoints as pointer input.
                .children((1..if game_speed { 15 } else { 20 }).map(|tick| {
                    // Every five minor ticks is half the original game speed.
                    let position = if game_speed {
                        3. * tick as f32 / span.max(1.) as f32
                    } else {
                        tick as f32 / 20.
                    };
                    let major = tick % 5 == 0;
                    div()
                        .absolute()
                        .left(gpui::relative(position))
                        .w(px(1.))
                        .h(px(if major { 22. } else { 14. }))
                        .bg(if major {
                            rgba(0x85a2baa0)
                        } else {
                            rgba(0x70899e77)
                        })
                }))
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(10.))
                        .rounded(px(2.))
                        .border_1()
                        .border_color(rgb(0x485d70))
                        .bg(metal(0x010610ff, 0x233649ff))
                        .p(px(2.))
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(fraction))
                                .bg(metal(0xffdd91ff, 0xc48832ff)),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .left(gpui::relative(fraction))
                        .ml(px(-10.))
                        .w(px(20.))
                        .h(px(22.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(rgb(0x030a12))
                        .shadow_md()
                        .child(
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(2.))
                                .rounded(px(2.))
                                .border_1()
                                .border_color(rgb(0xffdc97))
                                .bg(metal(0xffdc94ff, 0xb47b30ff))
                                .children((0..3).map(|_| {
                                    div()
                                        .w(px(2.))
                                        .h(px(10.))
                                        .bg(rgb(0x745020))
                                        .border_r_1()
                                        .border_color(rgb(0xffde9b))
                                })),
                        ),
                )
                .child(
                    gpui::canvas(
                        |bounds, window, _| {
                            window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal)
                        },
                        move |bounds, hitbox, window, _| {
                            let down_name = down_name.clone();
                            let down_owner = owner.clone();
                            window.on_mouse_event(
                                move |event: &gpui::MouseDownEvent, phase, window, cx| {
                                    let width = f64::from(f32::from(bounds.size.width));
                                    if enabled
                                        && phase.bubble()
                                        && event.button == gpui::MouseButton::Left
                                        && width > 0.0
                                        && hitbox.is_hovered(window)
                                    {
                                        let offset = f64::from(f32::from(
                                            event.position.x - bounds.origin.x,
                                        ));
                                        let value = (f64::from(min)
                                            + span * (offset / width).clamp(0.0, 1.0))
                                        .round()
                                            as i32;
                                        let (live_revision, edits) = down_owner
                                            .upgrade()
                                            .map(|entity| {
                                                let mut rev = revision;
                                                let mut edits = Vec::new();
                                                entity.update(cx, |view, cx| {
                                                    view.dragging_slider =
                                                        Some((down_name.clone(), value));
                                                    rev = view.frame.revision;
                                                    edits = view.text_edits(cx);
                                                    cx.notify();
                                                });
                                                (rev, edits)
                                            })
                                            .unwrap_or((revision, Vec::new()));
                                        activate(
                                            cx,
                                            live_revision,
                                            MenuAction::SetSlider {
                                                name: down_name.clone(),
                                                value,
                                            },
                                            edits,
                                        );
                                        // Bubble to the focusable track so arrow keys work after a click.
                                    }
                                },
                            );
                            let move_name = move_name.clone();
                            let move_owner = move_owner.clone();
                            window.on_mouse_event(
                                move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                                    let width = f64::from(f32::from(bounds.size.width));
                                    if !enabled || !phase.bubble() || width <= 0.0 {
                                        return;
                                    }
                                    let Some(entity) = move_owner.upgrade() else {
                                        return;
                                    };
                                    // Clear drag if left button was released outside the window.
                                    if event.pressed_button != Some(gpui::MouseButton::Left) {
                                        if entity
                                            .read(cx)
                                            .dragging_slider
                                            .as_ref()
                                            .is_some_and(|(n, _)| n == &move_name)
                                        {
                                            entity.update(cx, |view, cx| {
                                                view.dragging_slider = None;
                                                cx.notify();
                                            });
                                        }
                                        return;
                                    }
                                    let last_sent = {
                                        let view = entity.read(cx);
                                        match &view.dragging_slider {
                                            Some((n, val)) if n == &move_name => *val,
                                            _ => return,
                                        }
                                    };
                                    let offset =
                                        f64::from(f32::from(event.position.x - bounds.origin.x));
                                    let value = (f64::from(min)
                                        + span * (offset / width).clamp(0.0, 1.0))
                                    .round() as i32;
                                    if value != last_sent {
                                        let mut live_revision = revision;
                                        let mut edits = Vec::new();
                                        entity.update(cx, |view, cx| {
                                            view.dragging_slider = Some((move_name.clone(), value));
                                            live_revision = view.frame.revision;
                                            edits = view.text_edits(cx);
                                            cx.notify();
                                        });
                                        activate(
                                            cx,
                                            live_revision,
                                            MenuAction::SetSlider {
                                                name: move_name.clone(),
                                                value,
                                            },
                                            edits,
                                        );
                                    }
                                },
                            );
                            let up_owner = up_owner.clone();
                            let name = name.clone();
                            window.on_mouse_event(
                                move |event: &gpui::MouseUpEvent, phase, _, cx| {
                                    if phase.bubble() && event.button == gpui::MouseButton::Left {
                                        let _ = up_owner.update(cx, |view, cx| {
                                            if view
                                                .dragging_slider
                                                .as_ref()
                                                .is_some_and(|(n, _)| n == &name)
                                            {
                                                view.dragging_slider = None;
                                                cx.notify();
                                            }
                                        });
                                    }
                                },
                            );
                        },
                    )
                    .absolute()
                    .inset_0(),
                ),
        );
    let value = if game_speed {
        game_speed_label(display_value)
    } else if min == 0 && max == 100 {
        format!("{display_value}%")
    } else {
        display_value.to_string()
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .tab_group()
        .tab_index(index as isize)
        .tab_stop(false)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .text_sm()
                .children(icon.map(|path| {
                    gpui_kit::component::Icon::default()
                        .path(path)
                        .size(px(16.))
                        .text_color(accent)
                }))
                .child(
                    div()
                        .flex_1()
                        .text_color(colors.foreground)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(slider.text.clone())),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if enabled {
                            accent
                        } else {
                            colors.muted_foreground
                        })
                        .child(SharedString::from(value)),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .when(!enabled, |d| d.opacity(0.45))
                .child(track),
        )
        .into_any_element()
}
