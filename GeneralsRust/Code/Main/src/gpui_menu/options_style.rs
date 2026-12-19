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
    Mods,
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
            Self::Mods
            | Self::Footer
            | Self::Shortcuts
            | Self::Play
            | Self::Keys
            | Self::Access => "",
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
    #[serde(default)]
    pub wasd: bool,
    #[serde(default = "default_pause_key")]
    pub pause: char,
    #[serde(default)]
    pub planning: bool,
    #[serde(default)]
    pub attack_move: bool,
}

fn default_pause_key() -> char {
    'P'
}

impl BuildShortcuts {
    pub(crate) fn copy_chord(&self) -> String {
        if self.grid {
            format!("Alt + {}", self.copy)
        } else {
            self.copy.to_string()
        }
    }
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

pub(super) const SEARCH_FIELD: &str = "options-search";

pub(crate) fn binding_caption(key: char) -> String {
    let action = match key {
        'G' => "Placement grid",
        'P' => "Planning pause",
        'Q' => "Copy building",
        'R' => "Rotate building",
        _ => return format!("Original {key} shortcuts"),
    };
    format!("{action} · original {key}")
}

fn grid_chord(controls: &[super::MenuControl]) -> &str {
    // Original G is entry six in the zero-based letter map. The grid and
    // WASD layouts omit these controls and leave G in its default position.
    controls
        .iter()
        .find_map(|item| match item {
            super::MenuControl::Choices(c) if c.name == "GPUI:Play:Letter6" => {
                Some(c.current_text.as_str())
            }
            _ => None,
        })
        .unwrap_or("G")
}

impl OptionsLayout {
    // Keep original indices so a filtered row dispatches to its real control.
    pub(super) fn filtered(&self, query: &str, controls: &[super::MenuControl]) -> Option<Self> {
        use super::MenuControl;
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return None;
        }
        let single_key = query.len() == 1
            && query.as_bytes()[0].is_ascii_alphabetic()
            && self.sections.iter().any(|s| s.area == OptionsArea::Keys);
        let mut rows = Vec::new();
        for section in &self.sections {
            if single_key && section.area != OptionsArea::Keys {
                continue;
            }
            for row in &section.rows {
                let mut text = format!(
                    "{} {} {}",
                    section.heading,
                    row.caption.as_deref().unwrap_or_default(),
                    row.hint.as_deref().unwrap_or_default()
                );
                match controls.get(row.index) {
                    Some(MenuControl::Action { text: name, .. }) => {
                        text.push_str(&format!(" {name}"))
                    }
                    Some(MenuControl::Slider(slider)) => {
                        text.push_str(&format!(" {}", slider.text))
                    }
                    Some(MenuControl::Text(field)) => text.push_str(&format!(" {}", field.label)),
                    Some(MenuControl::Choices(choices)) if section.area == OptionsArea::Keys => {
                        // All 26 letters are offered in every picker. Only index
                        // the active binding, never the potential swap targets.
                        let assigned = choices.current_text.to_lowercase();
                        if single_key && query != assigned {
                            continue;
                        }
                        text.push_str(" shortcuts ");
                        text.push_str(&assigned);
                    }
                    Some(MenuControl::Choices(choices)) => {
                        for item in &choices.items {
                            text.push(' ');
                            text.push_str(&item.text);
                        }
                    }
                    _ => {}
                }
                let text = text.to_lowercase();
                if query.split_whitespace().all(|word| text.contains(word)) {
                    rows.push(row.clone());
                }
            }
        }
        let heading = match rows.len() {
            0 => "No matching settings".into(),
            1 => "1 matching setting".into(),
            n => format!("{n} matching settings"),
        };
        Some(Self {
            title: self.title.clone(),
            sections: vec![OptionsSection {
                area: OptionsArea::Play,
                heading,
                rows,
            }],
            version: self.version.clone(),
            footer: self.footer.clone(),
            build_shortcuts: None,
        })
    }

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
            let label = section
                .heading
                .strip_suffix(" OPTIONS")
                .or_else(|| section.heading.strip_suffix(" Options"))
                .unwrap_or(&section.heading);
            let label = match label {
                "CONTROL" => "CONTROLS",
                "Control" => "Controls",
                _ => label,
            };
            let icon = match area {
                OptionsArea::Display => "icons/monitor.svg",
                OptionsArea::Advanced => "icons/sliders-horizontal.svg",
                OptionsArea::Audio => "icons/volume-2.svg",
                OptionsArea::Controls => "icons/mouse.svg",
                OptionsArea::Access => "icons/accessibility.svg",
                OptionsArea::Play => "icons/gamepad-2.svg",
                OptionsArea::Keys => "icons/keyboard.svg",
                OptionsArea::Shortcuts => "icons/command.svg",
                OptionsArea::Network => "icons/network.svg",
                OptionsArea::Mods => "icons/puzzle.svg",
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
                .border_color(rgba(if selected {
                    super::console::GOLD_EDGE
                } else {
                    0x00000000
                }))
                .when(selected, |tab| tab.bg(super::console::glass(true)))
                .text_color(rgba(if selected {
                    super::console::GOLD
                } else {
                    0xb9cfdbff
                }))
                .hover(move |s| {
                    if selected {
                        s
                    } else {
                        s.bg(super::console::glass(false))
                            .text_color(rgba(super::console::TEXT))
                    }
                })
                .focus_visible(|s| s.border_color(rgba(super::console::CYAN_EDGE)))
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
                .on_key_down(cx.listener(
                    move |view, event: &gpui_kit::KeyDownEvent, window, cx| {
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
                    },
                ))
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
                .bg(rgba(0x03090dff))
                .border_r_1()
                .border_color(rgba(0x000000ff))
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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum GuidePage {
    #[default]
    Orders,
    Building,
    Plans,
    Camera,
    Groups,
}

impl GuidePage {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Orders, "Orders"),
        (Self::Building, "Building"),
        (Self::Plans, "Plans"),
        (Self::Camera, "Camera"),
        (Self::Groups, "Groups"),
    ];

    fn rows(
        self,
        right: bool,
        keys: &BuildShortcuts,
        grid_key: &str,
    ) -> (Vec<(String, &'static str)>, &'static str) {
        match self {
            Self::Orders => {
                let mut rows = vec![
                    ("Left drag".into(), "Select units in a rectangle"),
                    (
                        "Shift + left-click".into(),
                        "Add or remove one of your units",
                    ),
                    ("Shift + left drag".into(), "Add units to your selection"),
                    ("Double-click".into(), "Select units of the same type"),
                    (
                        "Alt + double-click".into(),
                        "Select matching units across the map",
                    ),
                    (
                        if right { "Right-click" } else { "Left-click" }.into(),
                        if keys.attack_move {
                            "Attack-move on open ground with combat units"
                        } else {
                            "Move to open ground or interact with a target"
                        },
                    ),
                ];
                if right {
                    rows.push((
                        "Ctrl + left drag".into(),
                        "Remove boxed units from your selection",
                    ));
                    rows.push((
                        "Shift + right-click".into(),
                        "Queue moves and preview the next leg",
                    ));
                    rows.push((
                        "Alt + right-click".into(),
                        "Add a waypoint without dragging",
                    ));
                    rows.push((
                        "Alt + right drag".into(),
                        "Draw a formation for two or more ground units",
                    ));
                }
                rows.extend([
                    ("Esc".into(), "Cancel placement or a formation drag"),
                    ("Space".into(), "Jump to the last radar event"),
                    (
                        keys.pause.to_string(),
                        if keys.planning {
                            "Pause to issue orders, then resume"
                        } else {
                            "Pause or resume the game"
                        },
                    ),
                    (
                        "Ctrl + Shift + H".into(),
                        "Switch between the modern and classic HUD",
                    ),
                ]);
                let tip = if right {
                    "In single player or skirmish, select a squad and Alt + right drag across open ground. Release to confirm the preview."
                } else {
                    "Turn on Right-click orders in Controls to draw formations in single player and skirmish. With left-click orders, right-click cancels."
                };
                (rows, tip)
            }
            Self::Building => {
                let mut rows = vec![
                    (
                        "Period / Comma".into(),
                        "Cycle idle builders forward or backward",
                    ),
                    (keys.copy_chord(), "Copy your building under the pointer"),
                    ("Left drag".into(), "Turn the building before placing it"),
                    (
                        format!("{} / Shift + {}", keys.rotate, keys.rotate),
                        "Turn the preview by 90° in either direction",
                    ),
                    ("Shift + place".into(), "Queue a building and keep placing"),
                    ("Shift + click".into(), "Train five of the selected unit"),
                    (
                        "Ctrl + click".into(),
                        "Train up to nine of the selected unit",
                    ),
                ];
                if keys.grid {
                    rows.push((
                        "QWERTYU / ASDFGHJ".into(),
                        "Use the top or bottom command row",
                    ));
                }
                (
                    rows,
                    "In single player or skirmish, hover over your building and use Copy. The nearest available builder picks up the plan.",
                )
            }
            Self::Camera => {
                let system = if cfg!(target_os = "macos") {
                    "⌘"
                } else {
                    "Super"
                };
                let rows = vec![
                    (
                        if keys.wasd { "W A S D" } else { "Arrow keys" }.into(),
                        "Pan the camera",
                    ),
                    ("Right or middle drag".into(), "Pan with the mouse"),
                    ("Space + left drag".into(), "Grab the terrain and pan"),
                    ("Alt + middle drag".into(), "Rotate the view"),
                    ("Wheel / pinch".into(), "Zoom at the pointer"),
                    ("Two-finger scroll".into(), "Pan with a trackpad"),
                    ("Ctrl + plus / minus".into(), "Zoom in or out"),
                    (
                        format!("{system} + 0 / 1 / 2"),
                        "Reset zoom, frame all forces or frame selection",
                    ),
                    (
                        format!("{system} + 3 / 4"),
                        "Return to the previous view or toggle follow",
                    ),
                ];
                (
                    rows,
                    if keys.wasd {
                        "WASD and the arrow keys trade places. Use the arrow keys for the original W, A, S and D commands."
                    } else {
                        "Hold Shift while scrolling to pan sideways. To bookmark a location, see Groups."
                    },
                )
            }
            Self::Plans => (
                vec![
                    (grid_key.into(), "Cycle snap, guides and free placement"),
                    ("Shift + drag".into(), "Queue a row and skip blocked sites"),
                    ("Ctrl + Alt + 1–4".into(), "Pin a building and its facing"),
                    ("Alt + Shift + 1–4".into(), "Place a favorite"),
                    (
                        "Ctrl + Alt + C / V".into(),
                        "Copy a layout or plan it at the pointer",
                    ),
                    ("Ctrl + Alt + [ / ]".into(), "Browse copied layouts"),
                    (
                        "Ctrl + Alt + S / L".into(),
                        "Save a plan or open the library",
                    ),
                    (
                        if cfg!(target_os = "macos") {
                            "⌘ + C / V"
                        } else {
                            "Ctrl + C / V"
                        }
                        .into(),
                        "Copy or paste a blueprint code",
                    ),
                    ("R / F".into(), "Rotate or mirror a plan"),
                    ("Ctrl + Z".into(), "Undo an edit or the last waiting order"),
                    ("Ctrl + Shift + Z".into(), "Redo a plan edit"),
                ],
                "Offline, click a site number to build it first. Queue layout keeps blocked sites for another try. Undo leaves active construction alone.",
            ),
            Self::Groups => {
                let mut rows: Vec<_> = GROUP_KEYS
                    .into_iter()
                    .map(|(key, action)| (key.to_owned(), action))
                    .collect();
                rows.extend([
                    ("Ctrl + ↑ / ↓".into(), "Cycle builders"),
                    ("Ctrl + ← / →".into(), "Cycle units"),
                    (
                        "Ctrl + Alt + arrows".into(),
                        "Damaged units ↑ ↓ or buildings ← →",
                    ),
                    ("Ctrl + F1–F8".into(), "Save this camera view"),
                    ("F1–F8".into(), "Recall a saved camera view"),
                ]);
                (
                    rows,
                    "Use any digit from 0 to 9. Offline, click Nearby to include ungrouped units, then + Group to save the selection in a free slot.",
                )
            }
        }
    }
}

fn right_click_orders(controls: &[super::MenuControl]) -> bool {
    controls.iter().any(|item| matches!(item,
        super::MenuControl::Action { action: super::MenuAction::Press(name), selected: Some(true), .. }
            if name == "OptionsMenu.wnd:CheckAlternateMouse"
    ))
}

fn shortcut_rows(rows: Vec<(String, &'static str)>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .children(rows.into_iter().map(|(key, action)| {
            div()
                .flex()
                .items_center()
                .min_h(px(29.))
                .gap_3()
                .child(
                    div()
                        .w(px(158.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(super::console::GOLD))
                        .min_h(px(23.))
                        .rounded(px(2.))
                        .border_1()
                        .border_color(rgba(0x000000ff))
                        .bg(super::console::glass(false))
                        .child(SharedString::from(key)),
                )
                .child(div().flex_1().min_w(px(0.)).child(action))
        }))
}

fn matching_shortcuts(
    query: &str,
    keys: &BuildShortcuts,
    right: bool,
    grid_key: &str,
) -> Vec<(String, &'static str)> {
    // Keep the existing single-letter search dedicated to key assignment.
    // A chord such as Ctrl+Z must match an actual Z key, not "zoom".
    let query = query.trim().to_lowercase();
    if query.len() == 1 && query.as_bytes()[0].is_ascii_alphabetic() {
        return Vec::new();
    }
    let words: Vec<_> = query
        .split(|c: char| c.is_whitespace() || matches!(c, '+' | '-'))
        .filter(|s| !s.is_empty())
        .map(|s| match s {
            "control" => "ctrl",
            "command" | "cmd" if cfg!(target_os = "macos") => "⌘",
            _ => s,
        })
        .collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    for (page, label) in GuidePage::ALL {
        for (key, action) in page.rows(right, keys, grid_key).0 {
            let chord = key.to_lowercase();
            let text = format!("shortcuts {label} {action} {key}").to_lowercase();
            if words.iter().all(|&word| {
                if word.len() == 1 && word.as_bytes()[0].is_ascii_alphanumeric() {
                    chord
                        .split(|c: char| !c.is_alphanumeric())
                        .any(|k| k == word)
                } else {
                    text.contains(word)
                }
            }) {
                matches.push((key, action));
            }
        }
    }
    matches
}

impl OptionsLayout {
    pub(super) fn search_results(
        &self,
        query: &str,
        controls: &[super::MenuControl],
    ) -> Option<(Self, Option<AnyElement>)> {
        let mut settings = self.filtered(query, controls)?;
        let shortcuts = self.shortcut_results(query, controls);
        if shortcuts.is_some()
            && let Some(section) = settings.sections.first_mut()
            && section.rows.is_empty()
        {
            section.heading.clear();
        }
        Some((settings, shortcuts))
    }

    fn shortcut_results(&self, query: &str, controls: &[super::MenuControl]) -> Option<AnyElement> {
        let rows = matching_shortcuts(
            query,
            self.build_shortcuts.as_ref()?,
            right_click_orders(controls),
            grid_chord(controls),
        );
        if rows.is_empty() {
            return None;
        }
        let heading = match rows.len() {
            1 => "1 matching shortcut".to_string(),
            n => format!("{n} matching shortcuts"),
        };
        Some(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .gap_2()
                .text_sm()
                .text_color(rgba(0xc7d7e7ff))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xeac37cff))
                        .child(SharedString::from(heading)),
                )
                .child(shortcut_rows(rows))
                .into_any_element(),
        )
    }
}

impl OptionsLayout {
    pub(super) fn shortcut_guide(
        &self,
        preferred: OptionsArea,
        controls: &[super::MenuControl],
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<super::MenuView>,
    ) -> Option<AnyElement> {
        if self.active(preferred)?.area != OptionsArea::Shortcuts {
            return None;
        }
        let keys = self.build_shortcuts.as_ref()?;
        let right = right_click_orders(controls);
        let state = window.use_keyed_state("shortcut-guide", cx, |_, _| GuidePage::default());
        let active = *state.read(cx);
        let (rows, tip) = active.rows(right, keys, grid_chord(controls));
        let tabs = GuidePage::ALL
            .into_iter()
            .enumerate()
            .map(|(index, (page, label))| {
                let selected = page == active;
                let click = state.clone();
                let keyboard = state.clone();
                div()
                    .id(("shortcut-tab", index))
                    .tab_index(index as isize)
                    .role(gpui_kit::accesskit::Role::Tab)
                    .aria_label(label)
                    .aria_selected(selected)
                    .flex()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .h(px(34.))
                    .min_w(px(85.))
                    .cursor_pointer()
                    .font_weight(FontWeight::SEMIBOLD)
                    .border_b_2()
                    .border_color(rgba(if selected {
                        super::console::GOLD_EDGE
                    } else {
                        0x1d3440ff
                    }))
                    .when(selected, |d| {
                        d.bg(super::console::glass(true))
                            .text_color(rgba(super::console::GOLD))
                    })
                    .hover(|d| d.text_color(rgba(super::console::TEXT)))
                    .focus_visible(|d| d.border_color(rgba(super::console::CYAN_EDGE)))
                    .child(label)
                    .on_click(move |_, window, cx| {
                        click.update(cx, |current, cx| {
                            *current = page;
                            cx.notify();
                        });
                        window.refresh();
                    })
                    .on_key_down(move |event: &gpui_kit::KeyDownEvent, window, cx| {
                        let next = match event.keystroke.key.as_str() {
                            "left" if index > 0 => {
                                window.focus_prev(cx);
                                index - 1
                            }
                            "right" if index + 1 < GuidePage::ALL.len() => {
                                window.focus_next(cx);
                                index + 1
                            }
                            _ => return,
                        };
                        keyboard.update(cx, |current, cx| {
                            *current = GuidePage::ALL[next].0;
                            cx.notify();
                        });
                        window.prevent_default();
                        cx.stop_propagation();
                        window.refresh();
                    })
            });
        Some(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .gap_2()
                .text_sm()
                .text_color(rgba(0xc7d7e7ff))
                .child(
                    div()
                        .tab_group()
                        .tab_index(0)
                        .tab_stop(false)
                        .flex()
                        .flex_wrap()
                        .children(tabs),
                )
                .child(shortcut_rows(rows))
                .child(
                    div()
                        .px_3()
                        .py_2()
                        .border_l_2()
                        .border_color(rgba(super::console::GOLD_EDGE))
                        .bg(rgba(0x0a1822ff))
                        .text_sm()
                        .child(tip),
                )
                .into_any_element(),
        )
    }
}

pub(super) fn render(
    layout: &OptionsLayout,
    preferred: OptionsArea,
    guide: Option<AnyElement>,
    navigation: Option<AnyElement>,
    search: Option<AnyElement>,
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
        .when(
            section.is_some_and(|s| s.area == OptionsArea::Controls),
            |panel| panel.gap_3().py_3(),
        )
        .when(
            section.is_some_and(|s| s.area == OptionsArea::Audio),
            |panel| panel.gap_4().py_4(),
        )
        .overflow_y_scrollbar()
        .id((
            "options-sections",
            section.map_or(0, |section| section.area as usize),
        ));
    if let Some(section) = section {
        content = content.children(guide);
        if section.area == OptionsArea::Keys {
            content = content.child(div().text_xs().text_color(colors.muted_foreground)
                .child("Choose a key to swap two bindings. Search a letter to find its current assignment. Blueprint and HUD shortcuts stay fixed."));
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
                // The console's panel: gunmetal rim, teal header band with
                // the search field, glass body.
                super::console::panel(
                    div()
                        .flex()
                        .flex_col()
                        .size_full()
                        .min_h(px(0.))
                        .child(super::console::header(layout.title.clone(), None).children(
                            search.map(|input| div().w(px(240.)).min_w(px(0.)).child(input)),
                        ))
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
                                .bg(rgba(0x040b10ff))
                                .border_t_1()
                                .border_color(rgba(0x000000ff))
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
                )
                .w(px(800.))
                .h(px(628.))
                .max_w_full()
                .max_h_full(),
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
    fn binding_search_and_grid_guide_follow_pending_swaps() {
        use super::super::{MenuChoice, MenuChoices, MenuControl};
        let mut original = layout(&[OptionsArea::Keys]);
        let mut controls = Vec::new();
        for (letter, assigned) in [('G', "Q"), ('Q', "G")] {
            original.sections[0].rows.push(OptionsRow {
                index: controls.len(),
                caption: Some(binding_caption(letter)),
                compact: true,
                hint: None,
            });
            controls.push(MenuControl::Choices(MenuChoices {
                name: format!("GPUI:Play:Letter{}", letter as u8 - b'A'),
                current_text: assigned.into(),
                selected: None,
                enabled: true,
                caption: None,
                items: vec![MenuChoice {
                    text: "R · swap with Rotate building".into(),
                    enabled: true,
                    swatch_rgb: None,
                    icon_name: None,
                    icon: None,
                }],
            }));
        }
        let hits = |q: &str| {
            original.filtered(q, &controls).unwrap().sections[0]
                .rows
                .iter()
                .map(|row| row.index)
                .collect::<Vec<_>>()
        };
        assert_eq!(hits("q"), vec![0]);
        assert_eq!(hits("G"), vec![1]);
        assert_eq!(hits("copy building"), vec![1]);
        assert!(hits("rotate").is_empty());
        assert_eq!(grid_chord(&controls), "Q");
        assert_eq!(grid_chord(&[]), "G");
    }

    #[test]
    fn search_matches_across_categories_and_preserves_dispatch() {
        let mut original = layout(&[OptionsArea::Display, OptionsArea::Audio]);
        original.footer = vec![9, 10];
        original.sections[1].rows.push(OptionsRow {
            index: 7,
            caption: Some("Unit chatter".into()),
            compact: false,
            hint: Some("Quiet".into()),
        });
        assert!(original.filtered("  ", &[]).is_none());
        let found = original.filtered(" QUIET audio UNIT ", &[]).unwrap();
        assert_eq!(found.sections[0].rows[0].index, 7);
        assert_eq!(found.footer, original.footer);
        assert!(
            original.filtered("xyz", &[]).unwrap().sections[0]
                .rows
                .is_empty()
        );
    }

    #[test]
    fn modern_guide_distinguishes_selection_from_group_changes() {
        let groups = std::collections::HashMap::from(GROUP_KEYS);
        assert_eq!(groups["Shift + 1"], "Add group to selection");
        assert_eq!(groups["Ctrl + Shift + 1"], "Add selection to group");
        assert_eq!(groups["Alt + 1"], "View without selecting");
        assert_eq!(groups["1, 1"], "Double-tap to focus");
    }

    #[test]
    fn shortcut_search_uses_pending_keys_and_mouse_layout() {
        let keys = BuildShortcuts {
            copy: 'P',
            rotate: 'X',
            grid: false,
            wasd: false,
            pause: 'Q',
            planning: true,
            attack_move: false,
        };
        let hits = |q, right| matching_shortcuts(q, &keys, right, "J");
        assert!(
            hits("  CONTROL+drag ", true)
                .iter()
                .any(|(k, _)| k == "Ctrl + left drag")
        );
        assert!(hits("ctrl drag", false).is_empty());
        assert!(hits("formation draw", false).is_empty());
        assert_eq!(hits("formation draw", true)[0].0, "Alt + right drag");
        assert_eq!(hits("pause orders", true)[0].0, "Q");
        assert_eq!(hits("cycle snap", true)[0].0, "J");
        assert_eq!(hits("ctrl+z undo", true)[0].0, "Ctrl + Z");
        assert!(hits("ctrl+z zoom", true).is_empty());
        assert!(hits("Q", true).is_empty());
        assert!(hits(" + ", true).is_empty());
    }

    #[test]
    fn shortcut_guide_reflects_orders_layout_and_remapped_keys() {
        let mut keys = BuildShortcuts {
            copy: 'P',
            rotate: 'X',
            grid: false,
            wasd: false,
            pause: 'Q',
            planning: true,
            attack_move: true,
        };
        let (right, _) = GuidePage::Orders.rows(true, &keys, "G");
        assert!(right.iter().any(|(k, _)| k == "Alt + right drag"));
        assert!(
            right
                .iter()
                .any(|(k, a)| k == "Q" && a.contains("issue orders"))
        );
        assert!(
            right
                .iter()
                .any(|(k, a)| k == "Right-click" && a.contains("Attack-move"))
        );
        let (left, hint) = GuidePage::Orders.rows(false, &keys, "G");
        assert!(!left.iter().any(|(k, _)| k.contains("right")));
        assert!(hint.contains("Right-click orders"));
        let (building, _) = GuidePage::Building.rows(true, &keys, "G");
        assert!(building.iter().any(|(k, _)| k == "P"));
        assert!(building.iter().any(|(k, _)| k == "X / Shift + X"));
        keys.grid = true;
        keys.copy = 'Q';
        let (grid, _) = GuidePage::Building.rows(true, &keys, "G");
        assert!(grid.iter().any(|(k, _)| k == "Alt + Q"));
        assert!(!grid.iter().any(|(k, _)| k == "Q"));
        keys.grid = false;
        keys.wasd = true;
        let (camera, _) = GuidePage::Camera.rows(true, &keys, "G");
        assert!(camera.iter().any(|(k, _)| k == "W A S D"));
        let (plans, _) = GuidePage::Plans.rows(true, &keys, "X");
        assert!(plans.iter().any(|(k, _)| k == "X"));
        assert!(plans.iter().any(|(_, a)| a.contains("blueprint code")));
        assert!(plans.iter().any(|(k, _)| k == "Shift + drag"));
        let (groups, _) = GuidePage::Groups.rows(true, &keys, "G");
        assert!(groups.iter().any(|(k, _)| k == "Ctrl + ↑ / ↓"));
        assert!(groups.iter().any(|(k, _)| k == "Ctrl + F1–F8"));
    }

    #[test]
    fn camera_reference_follows_pending_modern_choice_only() {
        let choice = |name: &str, selected| {
            super::super::MenuControl::Choices(super::super::MenuChoices {
                name: name.into(),
                selected,
                enabled: true,
                items: Vec::new(),
                caption: None,
                current_text: String::new(),
            })
        };
        assert!(shows_camera_reference(&choice(CAMERA_STYLE, Some(0))));
        assert!(!shows_camera_reference(&choice(CAMERA_STYLE, Some(1))));
        assert!(!shows_camera_reference(&choice(CAMERA_STYLE, None)));
        assert!(!shows_camera_reference(&choice(
            "GPUI:RenderLimit",
            Some(0)
        )));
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
