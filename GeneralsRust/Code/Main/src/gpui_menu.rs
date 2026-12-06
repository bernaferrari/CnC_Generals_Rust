//! Native menu presentation. The game process owns the receiving menu and world.
pub(crate) mod menu_button;
pub(crate) mod options_style;
pub(crate) mod score;
mod shell_style;
pub(crate) mod skirmish;
mod text_input;

use game_client::gui::gadgets::text::ValidationMode;
use gpui_kit::base::{ColorTokens, Theme, actions::Cancel};
use gpui_kit::component::{
    Disableable, Selectable, Sizable, Size, Theme as KitTheme, ThemeMode,
    button::{Button, ButtonVariants}, checkbox::Checkbox, popover::Popover,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    self as gpui, App, Bounds, Context, Entity, FocusHandle, SharedString, Window, WindowBounds,
    WindowOptions, ObjectFit, div, img, px, rgb, rgba, size,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::time::Duration;

const CHILD_ARGUMENT: &str = "--generals-gpui-menu-process";
// A full eight-slot roster includes labels and artwork for each picker.
const MAX_MESSAGE: usize = 128 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum MenuAction {
    Press(String),
    RightPress(String),
    SubmitText(String),
    DismissCredits,
    Select { name: String, index: usize },
    SetSlider { name: String, value: i32 },
}

impl MenuAction {
    fn element_id(&self) -> SharedString {
        match self {
            Self::DismissCredits => SharedString::from("credits-back"),
            Self::Press(name) | Self::RightPress(name) | Self::SubmitText(name) => {
                SharedString::from(name.clone())
            }
            Self::Select { name, index } => SharedString::from(format!("{name}/{index}")),
            Self::SetSlider { name, .. } => SharedString::from(name.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MenuChoice {
    pub text: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swatch_rgb: Option<u32>,
    #[serde(skip)]
    pub icon_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MenuChoices {
    pub name: String,
    pub current_text: String,
    #[serde(default)]
    pub caption: Option<String>,
    pub selected: Option<usize>,
    pub enabled: bool,
    pub items: Vec<MenuChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MenuSlider {
    pub name: String,
    pub text: String,
    pub enabled: bool,
    pub min: i32,
    pub max: i32,
    pub value: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MenuText {
    pub name: String,
    pub label: String,
    pub value: String,
    pub placeholder: String,
    pub enabled: bool,
    pub max_bytes: usize,
    pub validation: ValidationMode,
}

impl MenuText {
    fn permits(&self, edit: &MenuTextEdit) -> bool {
        self.enabled
            && self.name == edit.name
            && edit.value.len() <= self.max_bytes
            && edit
                .value
                .chars()
                .all(|ch| !ch.is_control() && self.validation.accepts(ch))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct MenuTextEdit {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CreditLine {
    pub text: String,
    pub second: Option<String>,
    pub y_thousandths: u16,
    pub rgba: u32,
    pub emphasized: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StartPosition {
    pub name: String,
    pub text: String,
    pub x_thousandths: u16,
    pub y_thousandths: u16,
    pub enabled: bool,
    pub occupied: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MapPreview {
    #[serde(skip)]
    pub image_name: Option<String>,
    pub image: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub positions: Vec<StartPosition>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum MenuControl {
    Label(String),
    ScreenTitle(String),
    MapCaption(String),
    LobbyHeading { column: u8, text: String },
    ScoreSummary(score::ScoreSummary),
    Choices(MenuChoices),
    Slider(MenuSlider),
    Text(MenuText),
    Credits(Vec<CreditLine>),
    MapPreview(MapPreview),
    BattleHonors(Vec<skirmish::BattleHonor>),
    CareerStats(Vec<(String, String)>),
    Progress {
        label: String,
        percent: u8,
    },
    Action {
        action: MenuAction,
        alternate: Option<MenuAction>,
        text: String,
        enabled: bool,
        selected: Option<bool>,
        #[serde(default)]
        checkbox: bool,
    },
}

impl MenuControl {
    fn permits(&self, requested: &MenuAction) -> bool {
        match (self, requested) {
            (Self::Credits(_), MenuAction::DismissCredits) => true,
            (
                Self::MapPreview(MapPreview { positions, .. }),
                MenuAction::Press(name) | MenuAction::RightPress(name),
            ) => positions
                .iter()
                .any(|position| position.enabled && &position.name == name),

            (
                Self::Action {
                    action,
                    alternate,
                    enabled: true,
                    ..
                },
                _,
            ) => action == requested || alternate.as_ref() == Some(requested),
            (Self::Choices(choices), MenuAction::Select { name, index }) => {
                choices.enabled
                    && &choices.name == name
                    && choices.items.get(*index).is_some_and(|item| item.enabled)
            }
            (Self::Text(field), MenuAction::SubmitText(name)) => {
                field.enabled && &field.name == name
            }
            (Self::Slider(slider), MenuAction::SetSlider { name, value }) => {
                slider.enabled && &slider.name == name && (slider.min..=slider.max).contains(value)
            }
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MenuScreen {
    pub layout: String,
    pub controls: Vec<MenuControl>,
    pub shell_backdrop: Option<PathBuf>,
    #[serde(default)]
    pub shell_logo: Option<PathBuf>,
    #[serde(default)]
    pub frame_art: Option<PathBuf>,
    #[serde(default)]
    pub button_art: Option<menu_button::ButtonArtwork>,
    #[serde(default)]
    pub options: Option<options_style::OptionsLayout>,
}

enum MenuRow<'a> {
    Control(&'a MenuControl),
    Lobby {
        headings: [Option<&'a str>; 4],
        slots: Vec<[Option<&'a MenuControl>; 4]>,
    },
}

fn lobby_slot_cell(control: &MenuControl) -> Option<(usize, usize)> {
    let name = match control {
        MenuControl::Choices(choices) => &choices.name,
        MenuControl::Text(text) => &text.name,
        _ => return None,
    };
    let name = name.strip_prefix("SkirmishGameOptionsMenu.wnd:")?;
    if name == "TextEntryPlayerName" {
        return Some((0, 0));
    }
    ["ComboBoxPlayer", "ComboBoxColor", "ComboBoxPlayerTemplate", "ComboBoxTeam"]
        .into_iter()
        .enumerate()
        .find_map(|(column, prefix)| {
            let row = name.strip_prefix(prefix)?.parse::<usize>().ok()?;
            (row < 8).then_some((row, column))
        })
}

impl MenuScreen {
    pub(super) fn uses_skirmish_layout(&self) -> bool {
        matches!(self.layout.as_str(), "skirmishgameoptionsmenu.wnd" | "skirmishmapselectmenu.wnd")
    }

    pub(crate) fn uses_shell_scene(&self) -> bool {
        matches!(self.layout.as_str(), "mainmenu.wnd" | "singleplayermenu.wnd" | "difficultyselect.wnd")
    }

    fn shell_backdrop_is_ready(&self) -> bool {
        self.shell_backdrop.as_ref().is_some_and(|path| path.is_file())
    }

    fn rows(&self) -> Vec<MenuRow<'_>> {
        let mut rows = Vec::new();
        let mut headings = [None; 4];
        let mut slots = [[None; 4]; 8];
        let mut lobby_index = None;
        for control in &self.controls {
            if let MenuControl::LobbyHeading { column, text } = control {
                if let Some(heading) = headings.get_mut(usize::from(*column)) {
                    *heading = Some(text.as_str());
                }
            } else if let Some((row, column)) = lobby_slot_cell(control)
                && slots[row][column].is_none()
            {
                slots[row][column] = Some(control);
                lobby_index.get_or_insert(rows.len());
            } else {
                rows.push(MenuRow::Control(control));
            }
        }
        if let Some(index) = lobby_index {
            rows.insert(index, MenuRow::Lobby {
                headings,
                slots: slots.into_iter().filter(|row| row.iter().any(Option::is_some)).collect(),
            });
        }
        rows
    }

    fn escape_action(&self) -> Option<MenuAction> {
        // The original screens handle Escape by selecting these authored buttons.
        let action = match self.layout.as_str() {
            "creditsmenu.wnd" => MenuAction::DismissCredits,
            "optionsmenu.wnd" => {
                let advanced_back = MenuAction::Press("OptionsMenu.wnd:ButtonAdvanceBack".into());
                if self.controls.iter().any(|control| control.permits(&advanced_back)) {
                    advanced_back
                } else {
                    MenuAction::Press("OptionsMenu.wnd:ButtonBack".into())
                }
            }
            "challengemenu.wnd" => MenuAction::Press("ChallengeMenu.wnd:ButtonBack".into()),
            "replaymenu.wnd" => MenuAction::Press("ReplayMenu.wnd:ButtonBack".into()),
            "skirmishgameoptionsmenu.wnd" => MenuAction::Press("SkirmishGameOptionsMenu.wnd:ButtonBack".into()),
            "skirmishmapselectmenu.wnd" => MenuAction::Press("SkirmishMapSelectMenu.wnd:ButtonBack".into()),
            "mapselectmenu.wnd" => MenuAction::Press("MapSelectMenu.wnd:ButtonBack".into()),
            "scorescreen.wnd" => MenuAction::Press("ScoreScreen.wnd:ButtonOk".into()),
            _ => return None,
        };
        self.controls
            .iter()
            .any(|control| control.permits(&action))
            .then_some(action)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct MenuFrame {
    revision: u64,
    screen: MenuScreen,
}

#[derive(Debug, Serialize, Deserialize)]
enum MenuEvent {
    Presented(u64),
    Escape(u64),
    Activate {
        revision: u64,
        action: MenuAction,
        edits: Vec<MenuTextEdit>,
    },
}

fn activate(revision: u64, action: MenuAction, edits: Vec<MenuTextEdit>) {
    let _ = write_message(
        io::stdout().lock(),
        &MenuEvent::Activate {
            revision,
            action,
            edits,
        },
    );
}

fn write_message(mut writer: impl Write, message: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(message)?;
    if bytes.len() >= MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("menu message is {} bytes (limit {MAX_MESSAGE})", bytes.len()),
        ));
    }
    writer.write_all(&bytes)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

fn receive_messages<T: serde::de::DeserializeOwned>(
    mut reader: impl BufRead,
    sender: SyncSender<T>,
) {
    use std::io::Read;
    let mut line = Vec::new();
    loop {
        line.clear();
        let result = reader
            .by_ref()
            .take(MAX_MESSAGE as u64)
            .read_until(b'\n', &mut line);
        if !matches!(result, Ok(1..)) || line.last() != Some(&b'\n') {
            return;
        }
        let Ok(message) = serde_json::from_slice(&line) else {
            return;
        };
        if sender.send(message).is_err() {
            return;
        }
    }
}

/// The engine holds one child and delivers a new view only when the menu changes.
pub(crate) struct MenuWindow {
    child: Child,
    outgoing: SyncSender<MenuFrame>,
    incoming: Receiver<MenuEvent>,
    screen: Option<MenuScreen>,
    revision: u64,
    layout_start: u64,
    presented: bool,
}

impl MenuWindow {
    pub fn open() -> io::Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg(CHILD_ARGUMENT)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut writer = child.stdin.take().expect("child stdin configured as piped");
        let reader = child
            .stdout
            .take()
            .expect("child stdout configured as piped");
        let (outgoing, frames) = mpsc::sync_channel::<MenuFrame>(1);
        let (receipts, incoming) = mpsc::sync_channel(16);
        std::thread::spawn(move || {
            while let Ok(frame) = frames.recv() {
                if let Err(error) = write_message(&mut writer, &frame) {
                    log::warn!("Could not send GPUI menu frame {}: {error}", frame.revision);
                    break;
                }
            }
        });
        std::thread::spawn(move || receive_messages(BufReader::new(reader), receipts));
        Ok(Self {
            child,
            outgoing,
            incoming,
            screen: None,
            revision: 0,
            layout_start: 0,
            presented: false,
        })
    }

    pub fn publish(&mut self, screen: &MenuScreen) -> io::Result<()> {
        if self.screen.as_ref() == Some(screen) {
            return Ok(());
        }
        let revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| io::Error::other("menu revision exhausted"))?;
        let frame = MenuFrame {
            revision,
            screen: screen.clone(),
        };
        match self.outgoing.try_send(frame) {
            Ok(()) => {
                self.revision = revision;
                if self.screen.as_ref().map(|prior| prior.layout.as_str()) != Some(&screen.layout) {
                    self.layout_start = revision;
                    log::debug!("GPUI menu received layout {}", screen.layout);
                }
                self.screen = Some(screen.clone());
                Ok(())
            }
            Err(TrySendError::Full(_)) => Ok(()),
            Err(TrySendError::Disconnected(_)) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    pub fn receive(
        &mut self,
        current: &MenuScreen,
    ) -> io::Result<Option<(MenuAction, Vec<MenuTextEdit>)>> {
        if self.child.try_wait()?.is_some() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        for event in self.incoming.try_iter() {
            match event {
                MenuEvent::Presented(revision)
                    if (self.layout_start..=self.revision).contains(&revision) =>
                {
                    self.presented = true
                }
                // Escape describes the current layout's back action. It can
                // arrive while animation or settings stamps update the view.
                MenuEvent::Escape(revision)
                    if (self.layout_start..=self.revision).contains(&revision)
                        && self.screen.as_ref().is_some_and(|screen| screen.layout == current.layout) =>
                {
                    if let Some(action) = current.escape_action() {
                        return Ok(Some((action, Vec::new())));
                    }
                }
                // The roll advances even while the child processes its back button.
                MenuEvent::Activate {
                    action: MenuAction::DismissCredits,
                    edits,
                    revision,
                } if (self.layout_start..=self.revision).contains(&revision)
                    && edits.is_empty()
                    && current
                        .controls
                        .iter()
                        .any(|control| matches!(control, MenuControl::Credits(_))) =>
                {
                    return Ok(Some((MenuAction::DismissCredits, edits)));
                }
                MenuEvent::Activate {
                    revision,
                    action,
                    edits,
                } if revision == self.revision
                    && self.screen.as_ref() == Some(current)
                    && current
                        .controls
                        .iter()
                        .any(|control| control.permits(&action))
                    && edits.iter().enumerate().all(|(index, edit)| {
                        !edits[..index].iter().any(|prior| prior.name == edit.name)
                                && current.controls.iter().any(|control| {
                                    matches!(control, MenuControl::Text(text) if text.permits(edit))
                                })
                    }) =>
                {
                    return Ok(Some((action, edits)));
                }
                _ => {}
            }
        }
        Ok(None)
    }

    pub fn is_presented(&self) -> bool {
        self.presented
    }
}

impl Drop for MenuWindow {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct MenuView {
    frame: MenuFrame,
    last_presented: Option<u64>,
    open_picker: Option<String>,
    shell_backdrop_ready: bool,
    focus: FocusHandle,
    text_fields: BTreeMap<String, Entity<text_input::TextInput>>,
}

impl MenuView {
    fn sync_text_fields(&mut self, cx: &mut Context<Self>) {
        self.text_fields.retain(|name, _| {
            self.frame
                .screen
                .controls
                .iter()
                .any(|control| matches!(control, MenuControl::Text(text) if &text.name == name))
        });
        for control in &self.frame.screen.controls {
            if let MenuControl::Text(text) = control {
                let input = self
                    .text_fields
                    .entry(text.name.clone())
                    .or_insert_with(|| {
                        cx.new(|cx| text_input::TextInput::new(text, cx.focus_handle()))
                    });
                input.update(cx, |input, cx| input.sync(text, cx));
            }
        }
    }

    fn text_edits(&self, cx: &App) -> Vec<MenuTextEdit> {
        self.text_fields
            .values()
            .filter_map(|field| field.read(cx).edit())
            .collect()
    }
}

impl Render for MenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let revision = self.frame.revision;
        let shell_screen = self.frame.screen.uses_shell_scene();
        let score = self.frame.screen.controls.iter().find_map(|control| match control {
            MenuControl::ScoreSummary(score) => Some(score),
            _ => None,
        });
        let options = self.frame.screen.options.as_ref();
        let skirmish_screen = self.frame.screen.uses_skirmish_layout();
        let colors = Theme::global(cx).tokens.colors;
        let text_fields = &self.text_fields;
        if self.last_presented != Some(revision) {
            self.last_presented = Some(revision);
            window.on_next_frame(move |_, _| {
                let _ = write_message(io::stdout().lock(), &MenuEvent::Presented(revision));
            });
        }
        let pane = div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .when(!shell_screen, |body| body.h_full())
            .when(shell_screen, |body| body.min_h(px(0.)))
            .when(options.is_none() && score.is_none() && !skirmish_screen, |body| body.p_6())
            .when(score.is_some(), |body| body.px(px(46.)).py(px(30.)))
            .when(!shell_screen && score.is_none() && !skirmish_screen, |body| body.bg(colors.background))
            .text_color(colors.foreground)
            .id("menu-controls")
            .key_context("GeneralsMenu")
            .track_focus(&self.focus)
            .tab_group()
            .tab_index(0)
            .tab_stop(false)
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" {
                    if let Some((name, _)) = view
                        .text_fields
                        .iter()
                        .find(|(_, field)| field.read(cx).can_submit(window))
                    {
                        activate(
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
            }))
            .on_action(cx.listener(|view, _: &Cancel, _, cx| {
                if view.open_picker.take().is_some() {
                    cx.notify();
                } else if view.frame.screen.escape_action().is_some() {
                    let _ = write_message(io::stdout().lock(), &MenuEvent::Escape(view.frame.revision));
                } else {
                    cx.propagate();
                }
            }))
            .when(options.is_none() && !skirmish_screen, |body| body.overflow_y_scroll());

        let mut render_row = |index: usize, row: MenuRow<'_>| {
            let control = match row {
                MenuRow::Control(control) => control,
                MenuRow::Lobby { headings, slots } => {
                    return render_lobby(
                        &headings, &slots, text_fields, index, revision,
                        self.open_picker.as_deref(), &colors, cx,
                    );
                }
            };
            let (event, alternate, text, enabled, selected, checkbox) = match control {
                MenuControl::Label(text)
                | MenuControl::ScreenTitle(text)
                | MenuControl::MapCaption(text)
                | MenuControl::LobbyHeading { text, .. } => {
                    return div()
                        .px_4()
                        .py_2()
                        .child(SharedString::from(text.clone()))
                        .into_any_element();
                }
                MenuControl::ScoreSummary(score) => return score.render(&colors),
                MenuControl::BattleHonors(honors) => return skirmish::render_honors(honors),
                MenuControl::CareerStats(stats) => return skirmish::render_stats(stats, &colors),
                MenuControl::MapPreview(preview) => {
                    return render_map_preview(preview, index, revision, &colors, cx);
                }
                MenuControl::Credits(lines) => {
                    return render_credits(lines, revision, &colors);
                }
                MenuControl::Progress { label, percent } => {
                    return div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(
                            (!label.is_empty())
                                .then(|| SharedString::from(label.clone())),
                        )
                        .child(
                            div()
                                .h_2()
                                .overflow_hidden()
                                .rounded_md()
                                .bg(colors.surface)
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(f32::from(*percent) / 100.0))
                                        .bg(colors.primary),
                                ),
                        )
                        .child(SharedString::from(format!("{percent}%")))
                        .into_any_element();
                }
                MenuControl::Text(text) => {
                    return div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .tab_group()
                        .tab_index(index as isize)
                        .tab_stop(false)
                        .children(
                            (!text.label.is_empty())
                                .then(|| SharedString::from(text.label.clone())),
                        )
                        .children(text_fields.get(&text.name).cloned())
                        .into_any_element();
                }
                MenuControl::Slider(slider) => {
                    return render_slider(slider, index, revision, &colors);
                }
                MenuControl::Choices(choices) => {
                    return render_choices(choices, index, revision, false, self.open_picker.as_deref(), cx);
                }
                MenuControl::Action {
                    action,
                    alternate,
                    text,
                    enabled,
                    selected,
                    checkbox,
                } => (action, alternate, text, enabled, selected, *checkbox),
            };
            let event = event.clone();
            if checkbox {
                return Checkbox::new(event.element_id())
                    .label(SharedString::from(text.clone()))
                    .checked(*selected == Some(true))
                    .disabled(!*enabled)
                    .tab_index(index as isize)
                    .on_change(cx.listener(move |view, _, _, cx| {
                        activate(revision, event.clone(), view.text_edits(cx));
                    }))
                    .into_any_element();
            }

            let list_row = matches!(event, MenuAction::Select { .. });
            let map_filter = matches!(&event, MenuAction::Press(name)
                if name.ends_with("SkirmishMapSelectMenu.wnd:RadioButtonSystemMaps")
                || name.ends_with("SkirmishMapSelectMenu.wnd:RadioButtonUserMaps"));
            let skirmish_action = matches!(&event, MenuAction::Press(name)
                if matches!(name.as_str(),
                    "SkirmishGameOptionsMenu.wnd:ButtonStart"
                    | "SkirmishGameOptionsMenu.wnd:ButtonBack"
                    | "SkirmishGameOptionsMenu.wnd:ButtonSelectMap"
                ));
            let indicator = match selected.filter(|_| !list_row && !map_filter) {
                Some(true) => "● ",
                Some(false) => "○ ",
                None => "",
            };
            let button_art = (selected.is_none() && matches!(event, MenuAction::Press(_)))
                .then_some(self.frame.screen.button_art.as_ref())
                .flatten();
            let action = div()
                .id(event.element_id())
                .px_4()
                .py_2()
                .bg(colors.surface)
                .rounded_sm()
                .when(!list_row && (shell_screen || score.is_some() || skirmish_screen), |button| {
                    button
                        .rounded_none()
                        .border_t_1()
                        .border_b_1()
                        .border_color(colors.primary)
                        .bg(rgba(0x101d32de))
                        .text_center()
                })
                .when(skirmish_action, |button| button.min_w(px(180.)))
                .when(map_filter, |tab| {
                    tab.px_3().py_1().text_sm().border_t_0().border_b_2()
                        .border_color(if *selected == Some(true) { rgba(0x58a5faff) } else { rgba(0x00000000) })
                        .bg(rgba(0x00000000))
                        .text_color(if *selected == Some(true) { colors.foreground } else { colors.muted_foreground })
                })
                .when(list_row, |row| {
                    row.w_full()
                        .px_3()
                        .py_1()
                        .rounded_none()
                        .text_sm()
                        .text_left()
                        .border_l_2()
                        .border_color(if *selected == Some(true) { rgba(0x58a5faff) } else { rgba(0x00000000) })
                        .bg(if *selected == Some(true) { rgba(0x304b7199) } else { rgba(0x0b15251f) })
                })
                .when_some(button_art, |button, artwork| {
                    button.relative().group(menu_button::GROUP)
                        .bg(rgba(0x00000000))
                        .border_color(rgba(0x00000000))
                        .child(artwork.render(*enabled))
                })
                .child(div().relative().child(SharedString::from(format!("{indicator}{text}"))));
            if *enabled {
                let alternate = alternate.clone();
                action
                    .tab_index(index as isize)
                    .cursor_pointer()
                    .when(button_art.is_none(), |button| {
                        button.focus(|style| style.bg(colors.accent).border_color(colors.primary))
                            .hover(|style| style.bg(colors.accent))
                    })
                    .when(button_art.is_some(), |button| {
                        button.focus(|style| style.text_color(rgb(0xbaff0c)))
                            .hover(|style| style.text_color(rgb(0xbaff0c)))
                    })
                    .on_mouse_up(
                        gpui::MouseButton::Right,
                        cx.listener(move |view, _, _, cx| {
                            if let Some(action) = &alternate {
                                activate(revision, action.clone(), view.text_edits(cx));
                            }
                        }),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        activate(revision, event.clone(), view.text_edits(cx));
                    }))
                    .into_any_element()
            } else {
                action.text_color(if button_art.is_some() { rgb(0x3e405c).into() } else { colors.muted_foreground })
                    .into_any_element()
            }
        };
        let backdrop = self.frame.screen.shell_backdrop.as_deref()
            .filter(|_| self.shell_backdrop_ready);
        if let Some(options) = options {
            let mut tab_index = 0;
            pane.child(options_style::render(options, backdrop, &colors, |index| {
                let control = self.frame.screen.controls.get(index)?;
                let element = render_row(tab_index, MenuRow::Control(control));
                tab_index += 1;
                Some(element)
            }))
            .into_any_element()
        } else if let Some(score) = score {
            let mut content = Vec::new();
            let mut actions = Vec::new();
            for (index, control) in self.frame.screen.controls.iter().enumerate() {
                let element = render_row(index, MenuRow::Control(control));
                if matches!(control, MenuControl::Action { .. }) {
                    actions.push(element);
                } else {
                    content.push(element);
                }
            }
            let footer = div().flex().gap_3();
            let footer = if actions.len() > 1 {
                footer.justify_between()
            } else {
                footer.justify_end()
            };
            div()
                .relative()
                .size_full()
                .bg(colors.background)
                .children(score.backdrop_art().map(|path| {
                    img(path).absolute().inset_0().size_full().object_fit(ObjectFit::Fill)
                }))
                .children(score.frame_art().map(|path| {
                    img(path).absolute().inset_0().size_full().object_fit(ObjectFit::Fill)
                }))
                .child(pane.relative().children(content).child(footer.children(actions)))
                .into_any_element()
        } else if skirmish_screen {
            pane.child(skirmish::render(&self.frame.screen, backdrop, &colors, render_row))
                .into_any_element()
        } else {
            let controls = pane.children(self.frame.screen.rows().into_iter().enumerate()
                .map(|(index, row)| render_row(index, row)));
            if shell_screen {
                shell_style::render(
                    controls,
                    backdrop,
                    self.frame.screen.shell_logo.as_deref(),
                    &colors,
                ).into_any_element()
            } else {
                controls.into_any_element()
            }
        }
    }
}

fn render_lobby(
    headings: &[Option<&str>; 4],
    slots: &[[Option<&MenuControl>; 4]],
    text_fields: &BTreeMap<String, Entity<text_input::TextInput>>,
    section: usize,
    revision: u64,
    open_picker: Option<&str>,
    colors: &ColorTokens,
    cx: &mut Context<MenuView>,
) -> gpui::AnyElement {
    let cell = |column: usize| {
        div().min_w(px(0.)).flex_basis(px(0.)).flex_grow([1.35, 0.8, 1.45, 0.65][column])
    };
    let row = || div().flex().items_start().gap_2();
    div()
        .flex()
        .flex_col()
        .border_1()
        .border_color(rgba(0x5268d850))
        .tab_group()
        .tab_index(section as isize)
        .tab_stop(false)
        .child(row().bg(rgba(0x21304f66)).children(headings.iter().enumerate().map(|(column, label)| {
            cell(column)
                .px_2()
                .py_1()
                .text_sm()
                .text_color(colors.surface_foreground)
                .child(SharedString::from(label.unwrap_or_default().to_owned()))
        })))
        .children(slots.iter().enumerate().map(|(index, slot)| {
            row().border_t_1().border_color(rgba(0x5268d834))
                .children(slot.iter().enumerate().map(|(column, control)| {
                let cell = cell(column);
                let tab_index = index * slot.len() + column;
                match control {
                    Some(MenuControl::Choices(choices)) => cell.child(render_choices(
                        choices, tab_index, revision, true, open_picker, cx,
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

fn render_map_preview(
    preview: &MapPreview,
    section: usize,
    revision: u64,
    colors: &ColorTokens,
    cx: &mut Context<MenuView>,
) -> gpui::AnyElement {
    let width = preview.width as f32;
    let height = preview.height as f32;
    let scale = (250.0 / width.max(1.0)).min(218.0 / height.max(1.0));
    div()
        .relative()
        .w(px(width * scale))
        .h(px(height * scale))
        .max_w_full()
        .border_1()
        .border_color(colors.border)
        .bg(colors.input)
        .tab_group()
        .tab_index(section as isize)
        .tab_stop(false)
        .children(preview.image.as_deref().map(|path| {
            img(path).absolute().inset_0().size_full().object_fit(ObjectFit::Fill)
        }))
        .children(preview.positions.iter().enumerate().map(|(index, position)| {
            let name = position.name.clone();
            let background = if position.occupied {
                0x576c8e
            } else {
                0x2a3849
            };
            let button = div()
                .id(SharedString::from(name.clone()))
                .absolute()
                .left(gpui::relative(f32::from(position.x_thousandths) / 1000.0))
                .top(gpui::relative(f32::from(position.y_thousandths) / 1000.0))
                .ml(px(-12.))
                .mt(px(-12.))
                .size(px(24.))
                .rounded_full()
                .bg(rgb(background))
                .text_sm()
                .text_center()
                .child(SharedString::from(position.text.clone()));
            if position.enabled {
                let context_name = name.clone();
                button
                    .tab_index(index as isize)
                    .focus(|style| style.bg(colors.ring))
                    .hover(|style| style.bg(colors.ring))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        activate(
                            revision,
                            MenuAction::Press(name.clone()),
                            view.text_edits(cx),
                        );
                    }))
                    .on_mouse_up(
                        gpui::MouseButton::Right,
                        cx.listener(move |view, _, _, cx| {
                            activate(
                                revision,
                                MenuAction::RightPress(context_name.clone()),
                                view.text_edits(cx),
                            );
                        }),
                    )
            } else {
                button.text_color(colors.muted_foreground)
            }
        }))
        .into_any_element()
}

fn render_credits(lines: &[CreditLine], revision: u64, colors: &ColorTokens) -> gpui::AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .size_full()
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
                        row.text_lg()
                    } else {
                        row.text_sm()
                    };
                    if let Some(second) = &line.second {
                        row.flex()
                            .child(div().flex_1().child(SharedString::from(line.text.clone())))
                            .child(div().flex_1().child(SharedString::from(second.clone())))
                    } else {
                        row.child(SharedString::from(line.text.clone()))
                    }
                })),
        )
        .child(
            div()
                .id(MenuAction::DismissCredits.element_id())
                .tab_index(0)
                .rounded_md()
                .px_4()
                .py_2()
                .bg(colors.surface)
                .focus(|style| style.bg(colors.accent))
                .hover(|style| style.bg(colors.accent))
                .child("Back")
                .on_click(move |_, _, _| {
                    activate(revision, MenuAction::DismissCredits, Vec::new())
                }),
        )
        .into_any_element()
}

fn choice_label(text: &str, option: Option<&MenuChoice>, reserve_marker: bool) -> gpui::Div {
    let marker = div()
        .size(px(16.))
        .flex_shrink_0()
        .children(option.and_then(|item| item.swatch_rgb).map(|color| {
            div()
                .size_full()
                .rounded_full()
                .border_1()
                .border_color(rgba(0xffffff35))
                .bg(rgb(color))
        }))
        .children(option.and_then(|item| item.icon.as_deref()).map(|path| {
            img(path).size_full().object_fit(ObjectFit::Contain)
        }));
    div()
        .flex()
        .items_center()
        .flex_1()
        .min_w(px(0.))
        .gap_2()
        .when(reserve_marker, |label| label.child(marker))
        .child(div().min_w(px(0.)).text_ellipsis().child(SharedString::from(text.to_owned())))
}

fn render_choices(
    choices: &MenuChoices,
    index: usize,
    revision: u64,
    roster: bool,
    open_picker: Option<&str>,
    cx: &Context<MenuView>,
) -> gpui::AnyElement {
    let enabled = choices.enabled && choices.items.iter().any(|item| item.enabled);
    let current = choices.selected.and_then(|index| choices.items.get(index));
    let label = if choices.current_text.is_empty() { "Choose…" } else { &choices.current_text };
    let has_badges = choices.items.iter().any(|item| item.icon.is_some());
    let has_swatches = choices.items.iter().any(|item| item.swatch_rgb.is_some());
    let reserve_marker = has_badges || has_swatches;
    let trigger = Button::new(SharedString::from(choices.name.clone()))
        .ghost()
        .with_size(Size::Small)
        .when(roster, |button| button.compact())
        .disabled(!enabled)
        .dropdown_caret(true)
        .tab_index(index as isize)
        .w_full()
        .child(choice_label(label, current, reserve_marker));
    let picker = if enabled {
        let owner = cx.entity().downgrade();
        let name = choices.name.clone();
        let open_name = name.clone();
        let open_owner = owner.clone();
        let items = choices.items.clone();
        let selected = choices.selected;
        let width = if has_badges { 240. } else if has_swatches { 152. } else { 176. };
        let anchor = if (roster && index >= 16) || (!roster && choices.caption.is_some()) {
            gpui::Anchor::BottomLeft
        } else {
            gpui::Anchor::TopLeft
        };
        Popover::new(SharedString::from(format!("{name}/picker")))
            .trigger_style(gpui::StyleRefinement::default().w_full())
            .anchor(anchor)
            .offset(px(4.))
            .p_1()
            .open(open_picker == Some(choices.name.as_str()))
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
            .content(move |_, _, cx| {
                div()
                    .id("choices")
                    .w(px(width))
                    .max_h(px(276.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(items.iter().enumerate().map(|(row, item)| {
                        let event = MenuAction::Select {
                            name: name.clone(),
                            index: row,
                        };
                        let owner = owner.clone();
                        Button::new(event.element_id())
                            .ghost()
                            .with_size(Size::Small)
                            .selected(selected == Some(row))
                            .disabled(!item.enabled)
                            .w_full()
                            .flex_shrink_0()
                            .child(choice_label(&item.text, Some(item), reserve_marker))
                            .on_click(cx.listener(move |state, _, window, cx| {
                                let edits = owner
                                    .upgrade()
                                    .map(|view| view.read(cx).text_edits(cx))
                                    .unwrap_or_default();
                                activate(revision, event.clone(), edits);
                                state.dismiss(window, cx);
                            }))
                    }))
            })
            .into_any_element()
    } else {
        div()
            .id(SharedString::from(choices.name.clone()))
            .child(trigger)
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .children(choices.caption.as_ref().map(|caption| {
            div().text_sm().child(SharedString::from(caption.clone()))
        }))
        .child(picker)
        .into_any_element()
}

fn render_slider(slider: &MenuSlider, index: usize, revision: u64, colors: &ColorTokens) -> gpui::AnyElement {
    let name = slider.name.clone();
    let min = slider.min;
    let max = slider.max;
    let span = f64::from(max) - f64::from(min);
    let fraction = if span > 0.0 {
        ((f64::from(slider.value) - f64::from(min)) / span).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let enabled = slider.enabled && min < max;
    let track = div()
        .relative()
        .flex_1()
        .h(px(18.))
        .rounded_md()
        .bg(colors.surface)
        .child(
            div()
                .h_full()
                .w(gpui::relative(fraction))
                .rounded_md()
                .bg(rgb(0x587ca3)),
        )
        .child(
            gpui::canvas(
                |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
                move |bounds, hitbox, window, _| {
                    window.on_mouse_event(
                        move |event: &gpui::MouseDownEvent, phase, window, cx| {
                            let width = f64::from(f32::from(bounds.size.width));
                            if enabled
                                && phase.bubble()
                                && event.button == gpui::MouseButton::Left
                                && width > 0.0
                                && hitbox.is_hovered(window)
                            {
                                let offset =
                                    f64::from(f32::from(event.position.x - bounds.origin.x));
                                let value = (f64::from(min)
                                    + span * (offset / width).clamp(0.0, 1.0))
                                .round() as i32;
                                let action = MenuAction::SetSlider {
                                    name: name.clone(),
                                    value,
                                };
                                let _ = write_message(
                                    io::stdout().lock(),
                                    &MenuEvent::Activate {
                                        revision,
                                        action,
                                        edits: Vec::new(),
                                    },
                                );
                                cx.stop_propagation();
                            }
                        },
                    );
                },
            )
            .absolute()
            .inset_0(),
        );
    let stepper = |suffix, label, offset: i32, tab| {
        let name = slider.name.clone();
        let value = slider.value.saturating_add(offset).clamp(min, max);
        let step = div()
            .id(SharedString::from(format!("{name}/{suffix}")))
            .px_3()
            .py_1()
            .rounded_md()
            .bg(colors.surface)
            .child(label);
        if enabled && slider.value != value {
            step.tab_index(tab)
                .focus(|style| style.bg(colors.accent))
                .hover(|style| style.bg(colors.accent))
                .on_click(move |_, _, _| {
                    let action = MenuAction::SetSlider {
                        name: name.clone(),
                        value,
                    };
                    let _ = write_message(
                        io::stdout().lock(),
                        &MenuEvent::Activate {
                            revision,
                            action,
                            edits: Vec::new(),
                        },
                    );
                })
        } else {
            step.text_color(colors.muted_foreground)
        }
    };
    let mut group = div()
        .flex()
        .flex_col()
        .gap_1()
        .tab_group()
        .tab_index(index as isize)
        .tab_stop(false);
    if !slider.text.is_empty() {
        group = group.child(SharedString::from(slider.text.clone()));
    }
    group
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(stepper("decrement", "−", -1, 0))
                .child(track)
                .child(stepper("increment", "+", 1, 1))
                .child(SharedString::from(slider.value.to_string())),
        )
        .into_any_element()
}

fn configure_menu_theme(app: &mut App) {
    KitTheme::change(ThemeMode::Dark, None, app);
    KitTheme::update(app, |theme| {
        theme.background = rgb(0x101923).into();
        theme.border = rgb(0x38536b).into();
        theme.foreground = rgb(0xe8edf4).into();
        theme.popover = rgb(0x142033).into();
        theme.popover_foreground = theme.foreground;
        theme.primary = rgb(0x7acef5).into();
        theme.primary_foreground = rgb(0x071421).into();
        theme.secondary = rgb(0x32445b).into();
        theme.accent = rgb(0x315674).into();
        theme.accent_foreground = theme.foreground;
        theme.muted_foreground = rgb(0x8795a7).into();
        theme.input = rgb(0x38536b).into();
        theme.ring = rgb(0x738abb).into();
        theme.selection = rgb(0x596b98).into();
        theme.radius = px(4.);
    });
}

/// Child entry point, before the engine creates its Winit event loop.
pub fn run_child_if_requested() -> bool {
    if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new(CHILD_ARGUMENT)) {
        return false;
    }
    let (send, frames) = mpsc::sync_channel::<MenuFrame>(1);
    std::thread::spawn(move || receive_messages(io::stdin().lock(), send));
    let Ok(initial) = frames.recv() else {
        return true;
    };
    gpui::application().with_assets(gpui_kit::assets::Assets).run(move |app: &mut App| {
        gpui::init(app);
        configure_menu_theme(app);
        app.bind_keys([gpui::KeyBinding::new("escape", Cancel, Some("GeneralsMenu"))]);
        let bounds = Bounds::centered(None, size(px(1024.), px(680.)), app);
        let (handle, menu) = match gpui::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            app,
            |window, app| {
                app.new(|cx| {
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    let mut view = MenuView {
                        shell_backdrop_ready: initial.screen.shell_backdrop_is_ready(),
                        frame: initial,
                        last_presented: None,
                        open_picker: None,
                        focus,
                        text_fields: BTreeMap::new(),
                    };
                    view.sync_text_fields(cx);
                    view
                })
            },
        ) {
            Ok(handle) => handle,
            Err(error) => {
                eprintln!("Could not open GPUI menu: {error}");
                app.quit();
                return;
            }
        };
        app.activate(true);
        let timer = app.background_executor().clone();
        app.spawn(async move |app| {
            loop {
                match frames.try_recv() {
                    Ok(frame) => {
                        if handle
                            .update(app, |_, window, app| menu.update(app, |model, cx| {
                                if model.frame.screen.layout != frame.screen.layout {
                                    model.open_picker = None;
                                    model.text_fields.clear();
                                    model.focus.focus(window, cx);
                                }
                                if model.frame.screen.shell_backdrop != frame.screen.shell_backdrop {
                                    model.shell_backdrop_ready = frame.screen.shell_backdrop_is_ready();
                                }
                                model.frame = frame;
                                model.sync_text_fields(cx);
                                window.refresh();
                                cx.notify();
                            }))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(mpsc::TryRecvError::Disconnected) => break,
                }
                let _ = handle.update(app, |_, window, app| menu.update(app, |model, cx| {
                    if !model.shell_backdrop_ready && model.frame.screen.shell_backdrop_is_ready() {
                        model.shell_backdrop_ready = true;
                        window.refresh();
                        cx.notify();
                    }
                }));
                timer.timer(Duration::from_millis(16)).await;
            }
            let _ = app.update(|app| app.quit());
        })
        .detach();
        app.on_window_closed(|app, _| app.quit()).detach();
    });
    true
}
