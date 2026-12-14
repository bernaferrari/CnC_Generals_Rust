//! Responsive layout for the authored Options groups.

use gpui_kit::base::ColorTokens;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{AnyElement, FontWeight, IntoElement, SharedString, div, prelude::*, px, rgba};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub(crate) enum OptionsArea {
    Display,
    Audio,
    Controls,
    Network,
    Advanced,
    Footer,
    Shortcuts,
    Play,
    Keys,
    Access,
}

impl OptionsArea {
    pub(crate) fn heading_key(self) -> &'static str {
        match self {
            Self::Display => "GUI:DisplayOptions",
            Self::Audio => "GUI:AudioOptions",
            Self::Controls => "GUI:ControlOptions",
            Self::Network => "GUI:NetworkOptions",
            Self::Advanced => "GUI:AdvanceDisplayOptions",
            Self::Footer | Self::Shortcuts | Self::Play | Self::Keys | Self::Access => "",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct OptionsRow {
    pub index: usize,
    pub caption: Option<String>,
    pub compact: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct OptionsSection {
    pub area: OptionsArea,
    pub heading: String,
    pub rows: Vec<OptionsRow>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct BuildShortcuts {
    pub copy: char,
    pub rotate: char,
    pub grid: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct OptionsLayout {
    pub title: String,
    pub sections: Vec<OptionsSection>,
    pub footer: Vec<usize>,
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_shortcuts: Option<BuildShortcuts>,
}

impl OptionsLayout {
    fn active(&self, preferred: OptionsArea) -> Option<&OptionsSection> {
        self.sections
            .iter()
            .find(|section| section.area == preferred)
            .or_else(|| self.sections.first())
    }

    pub(super) fn navigation(
        &self,
        preferred: OptionsArea,
        cx: &mut gpui_kit::Context<super::MenuView>,
    ) -> Option<AnyElement> {
        if self.sections.len() < 2 {
            return None;
        }
        let active = self.active(preferred)?.area;
        let tabs = self.sections.iter().enumerate().map(|(index, section)| {
            let area = section.area;
            let selected = area == active;
            let previous = index.checked_sub(1).map(|i| self.sections[i].area);
            let next = self.sections.get(index + 1).map(|s| s.area);
            let label = section.heading.strip_suffix(" OPTIONS")
                .or_else(|| section.heading.strip_suffix(" Options"))
                .unwrap_or(&section.heading);
            let label = match label {
                "CONTROL" => "CONTROLS",
                "Control" => "Controls",
                _ => label,
            };
            let icon = match area {
                OptionsArea::Display | OptionsArea::Advanced => "icons/monitor.svg",
                OptionsArea::Audio => "icons/volume-2.svg",
                OptionsArea::Controls => "icons/mouse.svg",
                OptionsArea::Access => "icons/monitor.svg",
                OptionsArea::Play | OptionsArea::Keys | OptionsArea::Shortcuts => "icons/keyboard.svg",
                OptionsArea::Network => "icons/globe.svg",
                OptionsArea::Footer => "icons/ellipsis.svg",
            };
            div()
                .id(("settings-category", index))
                .role(gpui_kit::accesskit::Role::Tab)
                .aria_selected(selected)
                .aria_label(section.heading.clone())
                .tab_index(index as isize)
                .cursor_pointer()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .min_h(px(46.))
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .border_l_2()
                .border_color(if selected {
                    rgba(0xeac37cff)
                } else {
                    rgba(0x00000000)
                })
                .bg(if selected {
                    rgba(0x19334dff)
                } else {
                    rgba(0x00000000)
                })
                .text_color(if selected {
                    rgba(0xffdf9aff)
                } else {
                    rgba(0xc3d2e1ff)
                })
                .hover(|s| s.bg(rgba(0x203d57ff)))
                .focus_visible(|s| s.border_color(rgba(0xffffffff)).bg(rgba(0x254867ff)))
                .child(
                    gpui_kit::component::Icon::default()
                        .path(icon)
                        .size(px(17.)),
                )
                .child(
                    div()
                        .min_w(px(0.))
                        .flex_1()
                        .child(SharedString::from(label.to_owned())),
                )
                // Scope arrows to the focused category, leaving sliders,
                // combo boxes and text editing in the panel untouched.
                .on_key_down(cx.listener(move |view, event: &gpui_kit::KeyDownEvent, window, cx| {
                    let area = match event.keystroke.key.as_str() {
                        "up" => previous,
                        "down" => next,
                        _ => return,
                    };
                    if let Some(area) = area {
                        if event.keystroke.key == "up" {
                            window.focus_prev(cx);
                        } else {
                            window.focus_next(cx);
                        }
                        view.options_area = area;
                        view.open_picker = None;
                        view.dragging_slider = None;
                        cx.notify();
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if view.options_area != area {
                        view.options_area = area;
                        view.open_picker = None;
                        view.dragging_slider = None;
                        cx.notify();
                    }
                }))
        });
        Some(
            div()
                .w(px(180.))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .pt_3()
                .tab_group()
                .tab_index(0)
                .tab_stop(false)
                .bg(rgba(0x091626ff))
                .border_r_1()
                .border_color(rgba(0x49658388))
                .children(tabs)
                .into_any_element(),
        )
    }
}

pub(crate) const CAMERA_STYLE: &str = "GPUI:CameraStyle";

pub(crate) fn shows_camera_reference(control: &super::MenuControl) -> bool {
    // Read the projected choice, so the guide tracks the pending setting
    // before Accept without touching the active camera or its preferences.
    matches!(control, super::MenuControl::Choices(combo)
        if combo.name == CAMERA_STYLE && combo.selected == Some(0))
}

// Show one physical number key throughout. Shift changes the selection,
// while Control + Shift updates the stored group.
const GROUP_KEYS: [(&str, &str); 6] = [
    ("Ctrl + 1", "Assign selection"),
    ("1", "Select group"),
    ("1, 1", "Double-tap to focus"),
    ("Alt + 1", "View without selecting"),
    ("Shift + 1", "Add group to selection"),
    ("Ctrl + Shift + 1", "Add selection to group"),
];

const CAMERA_KEYS: [(&str, &str); 6] = [
    ("⌘ + / −", "Zoom in / out"),
    ("⌘ 0", "Reset zoom"),
    ("⌘ 1", "Frame all forces"),
    ("⌘ 2", "Frame selection"),
    ("⌘ 3", "Swap with previous view"),
    ("⌘ 4", "Follow / release unit"),
];

fn order_hint(right_orders: bool) -> &'static str {
    if right_orders {
        "Right-click to order. Shift + right-click queues moves. Esc cancels."
    } else {
        "Left-click to order. Right-click or Esc cancels."
    }
}

fn shortcut_column(title: &'static str, shortcuts: [(&'static str, &'static str); 6], key_width: f32, min_width: f32) -> AnyElement {
    div().flex().flex_col().flex_1().min_w(px(min_width)).gap(px(2.))
        .child(div().mb_1().font_weight(FontWeight::SEMIBOLD)
            .text_color(rgba(0xffdf9aff)).child(title))
        .children(shortcuts.into_iter().map(move |(keys, action)| {
            div().flex().items_center().gap_2().min_h(px(20.))
                .child(div().w(px(key_width)).flex_shrink_0().flex().justify_center()
                    .items_center().h(px(19.)).rounded_sm().border_1()
                    .border_color(rgba(0x507293cc)).bg(rgba(0x091626ff))
                    .font_weight(FontWeight::SEMIBOLD).text_color(rgba(0xe5f1ffff))
                    .child(keys))
                .child(div().min_w(px(0.)).flex_1().child(action))
        })).into_any_element()
}

fn camera_reference(right_orders: bool, keys: &BuildShortcuts) -> AnyElement {
    let copy = if keys.grid { "Alt + " } else { "" };
    let rotate = keys.rotate;
    // Keep both key lists side by side in the 800-point settings panel.
    // Below that, allow wrapping without squeezing the longer group keys.
    let guide = div()
        .flex().flex_col().gap_2()
        .mt_2().py_2().px_3()
        .bg(rgba(0x102338c9))
        .border_l_2().border_color(rgba(0x6489adcc))
        .text_xs().text_color(rgba(0xc7d7e7ff))
        .child(div().flex().flex_col().gap(px(2.))
            .children([
                ("Orders", SharedString::from(order_hint(right_orders))),
                ("Pan", "Right or middle drag, Space + left drag or two-finger scroll".into()),
                ("Rotate", "Alt + middle drag".into()),
                ("Zoom", "Pinch or scroll the mouse wheel".into()),
                ("Build", format!("{copy}{} over your building to copy it", keys.copy).into()),
                ("Rotate site", format!("{rotate} or Shift + {rotate} for a quarter turn").into()),
            ].into_iter().map(|(label, gesture)| {
                div().flex().items_center().gap_2()
                    .child(div().w(px(58.)).flex_shrink_0().font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xffdf9aff)).child(label))
                    .child(div().flex_1().min_w(px(0.)).child(gesture))
            })))
        .child(div().flex().flex_wrap().items_start().gap_3()
            .border_t_1().border_color(rgba(0x50729366)).pt_2()
            .child(shortcut_column("Camera", CAMERA_KEYS, 58., 215.))
            .child(shortcut_column("Control groups · 0–9", GROUP_KEYS, 98., 253.)));
    guide.flex_shrink_0().into_any_element()
}

pub(super) fn render(
    layout: &OptionsLayout,
    preferred: OptionsArea,
    right_orders: bool,
    navigation: Option<AnyElement>,
    backdrop: super::shell_style::StageBackdrop<'_>,
    colors: &ColorTokens,
    mut control: impl FnMut(usize) -> Option<AnyElement>,
) -> impl IntoElement {
    let border = rgba(0x597ca2cc);
    let section = layout.active(preferred);
    let mut content = div()
        .flex()
        .flex_1()
        .min_h(px(0.))
        .min_w(px(0.))
        .flex_col()
        .tab_group()
        .tab_index(1)
        .tab_stop(false)
        .gap_5()
        .p_5()
        .when(section.is_some_and(|s| s.area == OptionsArea::Controls), |panel| {
            panel.gap_3().py_3()
        })
        .when(section.is_some_and(|s| s.area == OptionsArea::Audio), |panel| {
            panel.gap_4().py_4()
        })
        .overflow_y_scrollbar()
        .id((
            "options-sections",
            section.map_or(0, |section| section.area as usize),
        ));
    if let Some(section) = section {
        if section.area == OptionsArea::Shortcuts
            && let Some(keys) = &layout.build_shortcuts
        {
            content = content.child(camera_reference(right_orders, keys));
        }
        if section.area == OptionsArea::Keys {
            content = content.child(div().text_xs().text_color(colors.muted_foreground)
                .child("Changing a letter swaps its shortcuts with the other key, including modified shortcuts."));
        }
        let mut full_rows = Vec::new();
        let mut compact_rows = Vec::new();
        // Allocate tab indices in paint order, including interleaved WND checkboxes.
        let rows = section.rows.iter();
        for row in rows
            .clone()
            .filter(|row| !row.compact)
            .chain(rows.filter(|row| row.compact))
        {
            let Some(element) = control(row.index) else {
                continue;
            };
            let cell = div()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap_1()
                .children(row.caption.as_ref().map(|caption| {
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.foreground)
                        .child(SharedString::from(caption.clone()))
                }))
                .child(element)
                .children(row.hint.as_ref().map(|hint| {
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(SharedString::from(hint.clone()))
                }));
            if row.compact {
                compact_rows.push(cell);
            } else {
                full_rows.push(cell);
            }
        }

        if navigation.is_none() && !section.heading.is_empty() && section.heading != layout.title {
            content = content.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xeac37cff))
                    .child(SharedString::from(section.heading.clone())),
            );
        }
        content = content
            .children(full_rows.into_iter().map(|row| row.flex_shrink_0()))
            .children((!compact_rows.is_empty()).then(|| {
                div()
                    .flex_shrink_0()
                    .grid()
                    .grid_cols(2)
                    .gap_2()
                    .children(compact_rows)
            }));
    }

    let mut footer = layout.footer.iter().filter_map(|index| control(*index));
    let back = (layout.footer.len() > 1).then(|| footer.next()).flatten();
    super::shell_style::stage(backdrop, colors).child(
        div()
            .relative()
            .size_full()
            .flex()
            .justify_center()
            .items_center()
            .px(px(24.))
            .py(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(800.))
                    .h(px(548.))
                    .max_w_full()
                    .max_h_full()
                    .bg(rgba(0x07101ef2))
                    .border_1()
                    .border_t_2()
                    .border_color(border)
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_between()
                            .px_5()
                            .py_3()
                            .bg(rgba(0x0d1b31e8))
                            .border_b_1()
                            .border_color(border)
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(colors.foreground)
                                    .child(SharedString::from(layout.title.clone())),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h(px(0.))
                            .children(navigation)
                            .child(content),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .flex_wrap()
                            .p(px(12.))
                            .bg(rgba(0x0b1628ea))
                            .border_t_1()
                            .border_color(border)
                            .tab_group()
                            .tab_index(2)
                            .tab_stop(false)
                            .children(back)
                            .child(
                                div()
                                    .flex_1()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .children(
                                        layout
                                            .version
                                            .as_ref()
                                            .map(|version| SharedString::from(version.clone())),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_wrap()
                                    .justify_end()
                                    .gap_2()
                                    .children(footer),
                            ),
                    ),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(areas: &[OptionsArea]) -> OptionsLayout {
        OptionsLayout {
            title: "Options".into(),
            sections: areas
                .iter()
                .map(|&area| OptionsSection {
                    area,
                    heading: area.heading_key().into(),
                    rows: Vec::new(),
                })
                .collect(),
            footer: Vec::new(),
            version: None,
            build_shortcuts: None,
        }
    }

    #[test]
    fn modern_guide_distinguishes_selection_from_group_changes() {
        let groups = std::collections::HashMap::from(GROUP_KEYS);
        assert_eq!(groups["Shift + 1"], "Add group to selection");
        assert_eq!(groups["Ctrl + Shift + 1"], "Add selection to group");
        assert_eq!(groups["Alt + 1"], "View without selecting");
        assert_eq!(groups["1, 1"], "Double-tap to focus");
        assert!(order_hint(true).contains("queues moves"));
        assert!(!order_hint(false).contains("queues moves"));
    }

    #[test]
    fn camera_reference_follows_pending_modern_choice_only() {
        let choice = |name: &str, selected| super::super::MenuControl::Choices(super::super::MenuChoices {
            name: name.into(), selected, enabled: true, items: Vec::new(),
            caption: None, current_text: String::new(),
        });
        assert!(shows_camera_reference(&choice(CAMERA_STYLE, Some(0))));
        assert!(!shows_camera_reference(&choice(CAMERA_STYLE, Some(1))));
        assert!(!shows_camera_reference(&choice(CAMERA_STYLE, None)));
        assert!(!shows_camera_reference(&choice("GPUI:RenderLimit", Some(0))));
    }

    #[test]
    fn settings_preserve_the_selected_category_across_advanced_display() {
        use OptionsArea::*;
        let options = layout(&[Display, Audio, Controls]);
        let advanced = layout(&[Advanced]);
        let selected = Audio;
        assert_eq!(options.active(selected).map(|s| s.area), Some(Audio));
        assert_eq!(advanced.active(selected).map(|s| s.area), Some(Advanced));
        assert_eq!(options.active(selected).map(|s| s.area), Some(Audio));
        assert_eq!(options.active(Network).map(|s| s.area), Some(Display));
        assert!(layout(&[]).active(Display).is_none());
    }
}
