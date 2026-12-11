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
    button::{Button, ButtonVariants},
    popover::Popover,
    scroll::ScrollableElement,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    self as gpui, App, Bounds, Context, Entity, FocusHandle, FontWeight, ObjectFit, SharedString,
    Window, WindowBounds, WindowOptions, div, img, px, rgb, rgba, size,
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
    EditText,
    SubmitText(String),
    DismissCredits,
    Select { name: String, index: usize },
    SetSlider { name: String, value: i32 },
}

impl MenuAction {
    fn element_id(&self) -> SharedString {
        match self {
            Self::DismissCredits => SharedString::from("credits-back"),
            Self::EditText => SharedString::from("text-edit"),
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

    fn is_alert_dialog(&self) -> bool {
        matches!(self.layout.as_str(), "quitmessagebox.wnd" | "messagebox.wnd")
    }

    fn is_pause_menu(&self) -> bool {
        matches!(self.layout.as_str(), "quitmenu.wnd" | "quitnosave.wnd")
    }

    fn is_loading_screen(&self) -> bool {
        matches!(
            self.layout.as_str(),
            "challengeloadscreen.wnd"
                | "multiplayerloadscreen.wnd"
                | "shellgameloadscreen.wnd"
                | "singleplayerloadscreen.wnd"
        )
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
        let candidates: &[&str] = match self.layout.as_str() {
            "creditsmenu.wnd" => {
                let action = MenuAction::DismissCredits;
                return self
                    .controls
                    .iter()
                    .any(|control| control.permits(&action))
                    .then_some(action);
            }
            "optionsmenu.wnd" => &[
                "OptionsMenu.wnd:ButtonAdvanceBack",
                "OptionsMenu.wnd:ButtonBack",
            ],
            "singleplayermenu.wnd" => &["SinglePlayerMenu.wnd:ButtonBack"],
            "difficultyselect.wnd" => &[
                "DifficultySelect.wnd:ButtonCancel",
                "DifficultySelect.wnd:ButtonBack",
            ],
            "challengemenu.wnd" => &["ChallengeMenu.wnd:ButtonBack"],
            "replaymenu.wnd" => &["ReplayMenu.wnd:ButtonBack"],
            "saveload.wnd" => &[
                "SaveLoad.wnd:ButtonCancel",
                "SaveLoad.wnd:ButtonBack",
            ],
            "popupsaveload.wnd" => &[
                "PopupSaveLoad.wnd:ButtonCancel",
                "PopupSaveLoad.wnd:ButtonBack",
            ],
            "popupreplay.wnd" => &["PopupReplay.wnd:ButtonBack"],
            "quitmenu.wnd" => &["QuitMenu.wnd:ButtonReturn"],
            "quitnosave.wnd" => &["QuitNoSave.wnd:ButtonReturn"],
            "messagebox.wnd" => &[
                "MessageBox.wnd:ButtonCancel",
                "MessageBox.wnd:ButtonNo",
                "MessageBox.wnd:ButtonOk",
            ],
            "quitmessagebox.wnd" => &[
                "QuitMessageBox.wnd:ButtonCancel",
                "QuitMessageBox.wnd:ButtonNo",
            ],
            "skirmishgameoptionsmenu.wnd" => &["SkirmishGameOptionsMenu.wnd:ButtonBack"],
            "skirmishmapselectmenu.wnd" => &["SkirmishMapSelectMenu.wnd:ButtonBack"],
            "mapselectmenu.wnd" => &["MapSelectMenu.wnd:ButtonBack"],
            "scorescreen.wnd" => &["ScoreScreen.wnd:ButtonOk"],
            _ => return None,
        };
        candidates.iter().find_map(|name| {
            let action = MenuAction::Press((*name).to_owned());
            self.controls
                .iter()
                .any(|control| control.permits(&action))
                .then_some(action)
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct MenuFrame {
    pub(crate) revision: u64,
    pub(crate) screen: MenuScreen,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum MenuEvent {
    Presented(u64),
    Escape(u64),
    Activate {
        revision: u64,
        action: MenuAction,
        edits: Vec<MenuTextEdit>,
    },
}

/// Per-`gpui::App` in-process menu event channel (zero Rust process globals).
/// Present when GPUI hosts the single game window directly; absent only in the
/// legacy non-macOS child-process fallback.
#[derive(Clone)]
pub(crate) struct MenuEventDispatcher {
    pub(crate) tx: SyncSender<MenuEvent>,
}

impl gpui::Global for MenuEventDispatcher {}

fn emit_menu_event(cx: &App, event: MenuEvent) {
    if let Some(dispatcher) = cx.try_global::<MenuEventDispatcher>() {
        let _ = dispatcher.tx.try_send(event);
    } else {
        let _ = write_message(io::stdout().lock(), &event);
    }
}

fn activate(cx: &App, revision: u64, action: MenuAction, edits: Vec<MenuTextEdit>) {
    emit_menu_event(
        cx,
        MenuEvent::Activate {
            revision,
            action,
            edits,
        },
    );
}

fn notify_text_edit(cx: &App, revision: u64, edit: MenuTextEdit) {
    activate(cx, revision, MenuAction::EditText, vec![edit]);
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
                } if (self.layout_start..=self.revision).contains(&revision)
                    && self.screen.as_ref().is_some_and(|s| s.layout == current.layout)
                    && (matches!(action, MenuAction::EditText)
                        || current
                            .controls
                            .iter()
                            .any(|control| control.permits(&action)))
                    && edits.iter().enumerate().all(|(index, edit)| {
                        !edits[..index].iter().any(|prior| prior.name == edit.name)
                            && current.controls.iter().any(|control| {
                                matches!(control, MenuControl::Text(text) if text.permits(edit))
                            })
                    }) =>
                {
                    // Coalesce consecutive SetSlider events for the same slider so rapid drags never rubber-band.
                    let mut final_action = action;
                    let mut final_edits = edits;
                    if let MenuAction::SetSlider { ref name, .. } = final_action {
                        let target_name = name.clone();
                        while let Ok(MenuEvent::Activate {
                            revision: next_rev,
                            action: next_action,
                            edits: next_edits,
                        }) = self.incoming.try_recv()
                        {
                            if (self.layout_start..=self.revision).contains(&next_rev)
                                && matches!(&next_action, MenuAction::SetSlider { name: n, .. } if n == &target_name)
                                && current.controls.iter().any(|c| c.permits(&next_action))
                            {
                                final_action = next_action;
                                final_edits = next_edits;
                            } else {
                                break;
                            }
                        }
                    }
                    return Ok(Some((final_action, final_edits)));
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

pub(crate) struct MenuView {
    frame: MenuFrame,
    last_presented: Option<u64>,
    open_picker: Option<String>,
    /// Active slider drag: `(control_name, last_sent_optimistic_value)`.
    dragging_slider: Option<(String, i32)>,
    shell_backdrop_ready: bool,
    /// True when GPUI renders directly over a live 3D `wgpu` subview in the
    /// same window; keeps shell/dialog backdrops transparent instead of opaque.
    live_3d_backdrop: bool,
    focus: FocusHandle,
    text_fields: BTreeMap<String, Entity<text_input::TextInput>>,
}

impl MenuView {
    pub(crate) fn new_in_process(
        initial: MenuScreen,
        live_3d_backdrop: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            shell_backdrop_ready: initial.shell_backdrop_is_ready(),
            live_3d_backdrop,
            frame: MenuFrame {
                revision: 1,
                screen: initial,
            },
            last_presented: None,
            open_picker: None,
            dragging_slider: None,
            focus,
            text_fields: BTreeMap::new(),
        };
        view.sync_text_fields(cx);
        view
    }

    pub(crate) fn update_screen(&mut self, screen: MenuScreen, cx: &mut Context<Self>) {
        if self.frame.screen == screen {
            return;
        }
        let layout_changed = self.frame.screen.layout != screen.layout;
        self.frame.revision = self.frame.revision.saturating_add(1);
        self.shell_backdrop_ready = screen.shell_backdrop_is_ready();
        self.frame.screen = screen;
        if layout_changed {
            self.open_picker = None;
            self.dragging_slider = None;
        }
        self.sync_text_fields(cx);
        cx.notify();
    }

    pub(crate) fn current_layout(&self) -> &str {
        &self.frame.screen.layout
    }

    pub(crate) fn escape_action(&self) -> Option<MenuAction> {
        self.frame.screen.escape_action()
    }

    pub(crate) fn focus_menu(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
    }

    fn sync_text_fields(&mut self, cx: &mut Context<Self>) {
        let revision = self.frame.revision;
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
                        cx.new(|cx| text_input::TextInput::new(text, revision, cx.focus_handle()))
                    });
                input.update(cx, |input, cx| input.sync(text, revision, cx));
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
        let alert_dialog = self.frame.screen.is_alert_dialog();
        let pause_menu = self.frame.screen.is_pause_menu();
        let loading_screen = self.frame.screen.is_loading_screen();
        let credits_screen = self.frame.screen.layout == "creditsmenu.wnd";
        let has_escape = self.frame.screen.escape_action().is_some();
        let score = self.frame.screen.controls.iter().find_map(|control| match control {
            MenuControl::ScoreSummary(score) => Some(score),
            _ => None,
        });
        let options = self.frame.screen.options.as_ref();
        let skirmish_screen = self.frame.screen.uses_skirmish_layout();
        let structured_screen = shell_screen
            || options.is_some()
            || score.is_some()
            || skirmish_screen
            || alert_dialog
            || pause_menu
            || loading_screen
            || credits_screen;
        let colors = Theme::global(cx).tokens.colors;
        let text_fields = &self.text_fields;
        if self.last_presented != Some(revision) {
            self.last_presented = Some(revision);
            window.on_next_frame(move |_, cx| {
                emit_menu_event(cx, MenuEvent::Presented(revision));
            });
        }
        let pane = div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .when(!shell_screen, |body| body.h_full())
            .when(shell_screen, |body| body.min_h(px(0.)))
            .when(score.is_some(), |body| body.px(px(42.)).py(px(28.)))
            .when(!structured_screen, |body| body.bg(colors.background))
            .text_color(colors.foreground)
            .id("menu-controls")
            .key_context("GeneralsMenu")
            .track_focus(&self.focus)
            .tab_group()
            .tab_index(0)
            .tab_stop(false)
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|view, _: &gpui::MouseUpEvent, _, _| {
                    view.dragging_slider = None;
                }),
            )
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" {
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
            }))
            .on_action(cx.listener(|view, _: &Cancel, _, cx| {
                if view.open_picker.take().is_some() {
                    cx.notify();
                } else if view.frame.screen.escape_action().is_some() {
                    emit_menu_event(cx, MenuEvent::Escape(view.frame.revision));
                } else {
                    cx.propagate();
                }
            }));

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
                MenuControl::ScreenTitle(text) => {
                    return div()
                        .px_2()
                        .py_1()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .text_color(colors.foreground)
                        .child(SharedString::from(text.clone()))
                        .into_any_element();
                }
                MenuControl::MapCaption(text) => {
                    return div()
                        .w_full()
                        .px_2()
                        .py_1()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xe0b86cff))
                        .text_center()
                        .truncate()
                        .child(SharedString::from(text.clone()))
                        .into_any_element();
                }
                MenuControl::Label(text) | MenuControl::LobbyHeading { text, .. } => {
                    return div()
                        .px_2()
                        .py_1()
                        .text_sm()
                        .text_color(colors.foreground)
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
                    return render_progress(label, *percent, &colors);
                }
                MenuControl::Text(text) => {
                    return div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .tab_group()
                        .tab_index(index as isize)
                        .tab_stop(false)
                        .children((!text.label.is_empty()).then(|| {
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.muted_foreground)
                                .child(SharedString::from(text.label.clone()))
                        }))
                        .children(text_fields.get(&text.name).cloned())
                        .into_any_element();
                }
                MenuControl::Slider(slider) => {
                    return render_slider(
                        slider,
                        index,
                        revision,
                        self.dragging_slider.as_ref(),
                        &colors,
                        cx,
                    );
                }
                MenuControl::Choices(choices) => {
                    return render_choices(
                        choices,
                        index,
                        revision,
                        false,
                        self.open_picker.as_deref(),
                        &colors,
                        cx,
                    );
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
                let checked = *selected == Some(true);
                let key_event = event.clone();
                let indicator = div()
                    .size(px(18.))
                    .flex_shrink_0()
                    .rounded_sm()
                    .border_2()
                    .border_color(if checked {
                        colors.primary
                    } else if *enabled {
                        rgba(0x7acef599).into()
                    } else {
                        rgba(0x3a4d6877).into()
                    })
                    .bg(if checked {
                        colors.primary
                    } else {
                        rgba(0x060e1bff).into()
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0x071421))
                    .children(checked.then_some("✓"));
                let toggle = div()
                    .id(event.element_id())
                    .flex()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .min_h(px(36.))
                    .px_3()
                    .py_2()
                    .rounded_sm()
                    .border_1()
                    .border_color(if checked {
                        rgba(0x7acef5cc)
                    } else if *enabled {
                        rgba(0x5268d888)
                    } else {
                        rgba(0x3a4d6855)
                    })
                    .bg(if checked {
                        rgba(0x163457e6)
                    } else if *enabled {
                        rgba(0x0c182ce6)
                    } else {
                        rgba(0x0a132299)
                    })
                    .child(indicator)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_sm()
                            .font_weight(if checked {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if *enabled {
                                colors.foreground
                            } else {
                                colors.muted_foreground
                            })
                            .child(SharedString::from(text.clone())),
                    );
                return if *enabled {
                    toggle
                        .tab_index(index as isize)
                        .cursor_pointer()
                        .focus(|style| {
                            style
                                .border_color(colors.primary)
                                .bg(rgba(0x1d4069ee))
                        })
                        .hover(|style| {
                            style
                                .border_color(rgba(0x7acef5ff))
                                .bg(if checked {
                                    rgba(0x1e4a7aee)
                                } else {
                                    rgba(0x142845ee)
                                })
                        })
                        .active(|style| style.bg(rgba(0x1a3f66ff)))
                        .on_key_down(cx.listener(move |view, key: &gpui::KeyDownEvent, window, cx| {
                            if matches!(key.keystroke.key.as_str(), "enter" | "space") {
                                activate(cx, revision, key_event.clone(), view.text_edits(cx));
                                window.prevent_default();
                                cx.stop_propagation();
                            }
                        }))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            activate(cx, revision, event.clone(), view.text_edits(cx));
                        }))
                        .into_any_element()
                } else {
                    toggle.opacity(0.55).into_any_element()
                };
            }

            let list_row = matches!(event, MenuAction::Select { .. });
            let radio_button = !list_row && selected.is_some();
            let map_filter = matches!(&event, MenuAction::Press(name)
                if name.ends_with("SkirmishMapSelectMenu.wnd:RadioButtonSystemMaps")
                || name.ends_with("SkirmishMapSelectMenu.wnd:RadioButtonUserMaps"));
            let button_short_name = match &event {
                MenuAction::Press(name) => name.rsplit(':').next().unwrap_or(name.as_str()),
                _ => "",
            };
            let primary_cta = matches!(
                button_short_name,
                "ButtonStart"
                    | "ButtonOK"
                    | "ButtonOk"
                    | "ButtonAccept"
                    | "ButtonAdvanceAccept"
                    | "ButtonLoad"
                    | "ButtonSave"
                    | "ButtonYes"
            );
            let destructive_cta = matches!(
                button_short_name,
                "ButtonExit" | "ButtonQuit" | "ButtonDelete" | "ButtonExitGame"
            );
            let skirmish_action = matches!(&event, MenuAction::Press(name)
                if matches!(name.as_str(),
                    "SkirmishGameOptionsMenu.wnd:ButtonStart"
                    | "SkirmishGameOptionsMenu.wnd:ButtonBack"
                    | "SkirmishGameOptionsMenu.wnd:ButtonSelectMap"
                ));
            let button_art = (selected.is_none() && matches!(event, MenuAction::Press(_)))
                .then_some(self.frame.screen.button_art.as_ref())
                .flatten();

            let label_content = if radio_button && !map_filter {
                let is_on = *selected == Some(true);
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .size(px(14.))
                            .rounded_full()
                            .border_2()
                            .border_color(if is_on { colors.primary } else { colors.border })
                            .flex()
                            .items_center()
                            .justify_center()
                            .children(is_on.then(|| {
                                div().size(px(6.)).rounded_full().bg(colors.primary)
                            })),
                    )
                    .child(SharedString::from(text.clone()))
            } else {
                div()
                    .relative()
                    .when(!list_row && !map_filter, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(SharedString::from(text.clone()))
            };

            let action = div()
                .id(event.element_id())
                .flex()
                .items_center()
                .when(!list_row && !radio_button, |d| d.justify_center())
                .px_4()
                .py_2()
                .min_h(if list_row || map_filter { px(30.) } else { px(38.) })
                .rounded_sm()
                .border_1()
                .border_color(if primary_cta {
                    rgba(0x7acef5cc)
                } else if destructive_cta {
                    rgba(0xc2545488)
                } else {
                    rgba(0x5268d888)
                })
                .bg(if primary_cta {
                    rgba(0x163457ee)
                } else {
                    rgba(0x101d32e2)
                })
                .when(!list_row && !radio_button && (shell_screen || score.is_some() || skirmish_screen), |button| {
                    button
                        .rounded_none()
                        .border_t_1()
                        .border_b_1()
                        .border_color(if primary_cta {
                            rgba(0xe0b86cee).into()
                        } else {
                            colors.primary
                        })
                        .bg(if primary_cta { rgba(0x173558ec) } else { rgba(0x101d32de) })
                        .text_center()
                })
                .when(radio_button && !map_filter, |button| {
                    button
                        .px_3()
                        .py_1()
                        .min_h(px(32.))
                        .border_1()
                        .border_color(if *selected == Some(true) {
                            colors.primary
                        } else {
                            rgba(0x5268d855).into()
                        })
                        .bg(if *selected == Some(true) {
                            rgba(0x183254cc)
                        } else {
                            rgba(0x0b1628aa)
                        })
                        .text_sm()
                })
                .when(skirmish_action, |button| button.min_w(px(176.)))
                .when(map_filter, |tab| {
                    tab.px_3()
                        .py_2()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .rounded_none()
                        .border_0()
                        .border_b_2()
                        .border_color(if *selected == Some(true) {
                            rgba(0x7acef5ff)
                        } else {
                            rgba(0x00000000)
                        })
                        .bg(if *selected == Some(true) {
                            rgba(0x1a315266)
                        } else {
                            rgba(0x00000000)
                        })
                        .text_color(if *selected == Some(true) {
                            colors.foreground
                        } else {
                            colors.muted_foreground
                        })
                })
                .when(list_row, |row| {
                    row.w_full()
                        .px_3()
                        .py_2()
                        .rounded_none()
                        .text_sm()
                        .text_left()
                        .border_0()
                        .border_l_2()
                        .border_color(if *selected == Some(true) {
                            rgba(0x7acef5ff)
                        } else {
                            rgba(0x00000000)
                        })
                        .bg(if *selected == Some(true) {
                            rgba(0x1d3b63cc)
                        } else {
                            rgba(0x0b152540)
                        })
                })
                .when_some(button_art, |button, artwork| {
                    button
                        .relative()
                        .group(menu_button::GROUP)
                        .bg(rgba(0x00000000))
                        .border_color(rgba(0x00000000))
                        .child(artwork.render(*enabled))
                })
                .child(label_content);

            if *enabled {
                let alternate = alternate.clone();
                let key_event = event.clone();
                action
                    .tab_index(index as isize)
                    .cursor_pointer()
                    .when(button_art.is_none(), |button| {
                        button
                            .focus(|style| style.bg(colors.accent).border_color(colors.primary))
                            .hover(|style| {
                                if destructive_cta {
                                    style.bg(rgba(0x521d24ee)).border_color(rgba(0xe06c75ff))
                                } else if primary_cta {
                                    style.bg(rgba(0x1e4a7aee)).border_color(rgba(0xbaff0cff))
                                } else {
                                    style.bg(colors.accent).border_color(colors.primary)
                                }
                            })
                            .active(|style| style.bg(rgba(0x1a3f66ff)))
                    })
                    .when(button_art.is_some(), |button| {
                        button
                            .focus(|style| {
                                style
                                    .text_color(rgb(0xbaff0c))
                                    .border_color(rgba(0xbaff0ccc))
                            })
                            .hover(|style| style.text_color(rgb(0xbaff0c)))
                            .active(|style| style.text_color(rgb(0xffffff)))
                    })
                    .on_key_down(cx.listener(move |view, key_down: &gpui::KeyDownEvent, window, cx| {
                        if matches!(key_down.keystroke.key.as_str(), "enter" | "space") {
                            activate(cx, revision, key_event.clone(), view.text_edits(cx));
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    }))
                    .on_mouse_up(
                        gpui::MouseButton::Right,
                        cx.listener(move |view, _, _, cx| {
                            if let Some(action) = &alternate {
                                activate(cx, revision, action.clone(), view.text_edits(cx));
                            }
                        }),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        activate(cx, revision, event.clone(), view.text_edits(cx));
                    }))
                    .into_any_element()
            } else {
                action
                    .opacity(0.55)
                    .text_color(if button_art.is_some() {
                        rgb(0x6b708f).into()
                    } else {
                        colors.muted_foreground
                    })
                    .into_any_element()
            }
        };
        let backdrop = if self.live_3d_backdrop {
            shell_style::StageBackdrop::Live3D
        } else if let Some(path) = self
            .frame
            .screen
            .shell_backdrop
            .as_deref()
            .filter(|_| self.shell_backdrop_ready)
        {
            shell_style::StageBackdrop::Image(path)
        } else {
            shell_style::StageBackdrop::Solid
        };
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
            let footer = div().flex().items_center().gap_3();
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
        } else if loading_screen {
            let mut titles = Vec::new();
            let mut progress_items = Vec::new();
            for (index, row) in self.frame.screen.rows().into_iter().enumerate() {
                let is_progress = matches!(&row, MenuRow::Control(MenuControl::Progress { .. }));
                let el = render_row(index, row);
                if is_progress {
                    progress_items.push(el);
                } else {
                    titles.push(el);
                }
            }
            pane.child(
                shell_style::stage(backdrop, &colors).child(
                    div()
                        .relative()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_8()
                        .child(
                            div()
                                .w(px(560.))
                                .max_w_full()
                                .p_6()
                                .border_1()
                                .border_t_2()
                                .border_color(rgba(0x5268d8cc))
                                .bg(rgba(0x07101ef2))
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .gap_4()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgba(0xe0b86cff))
                                        .child("DEPLOYING MISSION"),
                                )
                                .children(titles)
                                .children(progress_items),
                        ),
                ),
            )
            .into_any_element()
        } else if alert_dialog {
            let mut body_items = Vec::new();
            let mut action_items = Vec::new();
            for (index, row) in self.frame.screen.rows().into_iter().enumerate() {
                let is_action = matches!(
                    &row,
                    MenuRow::Control(MenuControl::Action {
                        action: MenuAction::Press(_),
                        checkbox: false,
                        ..
                    })
                );
                let el = render_row(index, row);
                if is_action {
                    action_items.push(el);
                } else {
                    body_items.push(el);
                }
            }
            pane.child(
                shell_style::stage(backdrop, &colors).child(
                    div()
                        .relative()
                        .size_full()
                        .bg(rgba(0x040912c8))
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_6()
                        .child(
                            div()
                                .w(px(480.))
                                .max_w_full()
                                .max_h_full()
                                .overflow_hidden()
                                .border_1()
                                .border_t_2()
                                .border_color(rgba(0x5268d8cc))
                                .bg(rgba(0x081324f7))
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h(px(0.))
                                        .p_5()
                                        .flex()
                                        .flex_col()
                                        .gap_3()
                                        .overflow_y_scrollbar()
                                        .id(SharedString::from(format!(
                                            "alert-body/{}",
                                            self.frame.screen.layout
                                        )))
                                        .children(body_items),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .px_5()
                                        .py_3()
                                        .bg(rgba(0x0b172bea))
                                        .border_t_1()
                                        .border_color(rgba(0x5268d866))
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_end()
                                        .gap_2()
                                        .children(action_items),
                                ),
                        ),
                ),
            )
            .into_any_element()
        } else if pause_menu {
            let mut items = Vec::new();
            for (index, row) in self.frame.screen.rows().into_iter().enumerate() {
                items.push(render_row(index, row));
            }
            pane.child(
                shell_style::stage(backdrop, &colors).child(
                    div()
                        .relative()
                        .size_full()
                        .bg(rgba(0x040912c8))
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_6()
                        .child(
                            div()
                                .w(px(360.))
                                .max_w_full()
                                .max_h_full()
                                .overflow_hidden()
                                .border_1()
                                .border_t_2()
                                .border_color(rgba(0x5268d8cc))
                                .bg(rgba(0x081324f7))
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .px_5()
                                        .py_3()
                                        .bg(rgba(0x0d1b31ea))
                                        .border_b_1()
                                        .border_color(rgba(0x5268d888))
                                        .child(
                                            div()
                                                .text_base()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgba(0xe0b86cff))
                                                .child("GAME PAUSED"),
                                        )
                                        .children(has_escape.then(|| {
                                            div()
                                                .text_xs()
                                                .text_color(colors.muted_foreground)
                                                .child("ESC to resume")
                                        })),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h(px(0.))
                                        .p_4()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .overflow_y_scrollbar()
                                        .id(SharedString::from(format!(
                                            "pause-menu/{}",
                                            self.frame.screen.layout
                                        )))
                                        .children(items),
                                ),
                        ),
                ),
            )
            .into_any_element()
        } else if credits_screen {
            let controls = pane.children(
                self.frame
                    .screen
                    .rows()
                    .into_iter()
                    .enumerate()
                    .map(|(index, row)| render_row(index, row)),
            );
            controls.into_any_element()
        } else if shell_screen {
            let controls = pane.children(
                self.frame
                    .screen
                    .rows()
                    .into_iter()
                    .enumerate()
                    .map(|(index, row)| render_row(index, row)),
            );
            shell_style::render(
                controls,
                backdrop,
                self.frame.screen.shell_logo.as_deref(),
                &colors,
            )
            .into_any_element()
        } else {
            // Structured Generals command frame for Replay, Challenge, Save/Load, and Map Select screens.
            let mut header_title: Option<SharedString> = None;
            let mut content_items = Vec::new();
            let mut footer_actions = Vec::new();
            for (index, row) in self.frame.screen.rows().into_iter().enumerate() {
                if header_title.is_none() {
                    if let MenuRow::Control(
                        MenuControl::ScreenTitle(text) | MenuControl::Label(text),
                    ) = &row
                    {
                        header_title = Some(SharedString::from(text.clone()));
                        continue;
                    }
                }
                let is_footer_button = matches!(
                    &row,
                    MenuRow::Control(MenuControl::Action {
                        action: MenuAction::Press(_),
                        checkbox: false,
                        selected: None,
                        ..
                    })
                );
                let el = render_row(index, row);
                if is_footer_button {
                    footer_actions.push(el);
                } else {
                    content_items.push(el);
                }
            }
            let border = rgba(0x5268d8b8);
            pane.child(
                shell_style::stage(backdrop, &colors).child(
                    div()
                        .relative()
                        .size_full()
                        .flex()
                        .justify_center()
                        .items_center()
                        .px(px(42.))
                        .py(px(28.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .w(px(820.))
                                .max_w_full()
                                .max_h_full()
                                .border_1()
                                .border_t_2()
                                .border_color(border)
                                .bg(rgba(0x07101ef2))
                                .shadow_lg()
                                .children(header_title.map(|title| {
                                    div()
                                        .flex()
                                        .flex_shrink_0()
                                        .items_center()
                                        .justify_between()
                                        .px_5()
                                        .py_3()
                                        .bg(rgba(0x0d1b31ea))
                                        .border_b_1()
                                        .border_color(border)
                                        .child(
                                            div()
                                                .text_xl()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(colors.foreground)
                                                .child(title),
                                        )
                                        .children(has_escape.then(|| {
                                            div()
                                                .text_xs()
                                                .text_color(colors.muted_foreground)
                                                .child("ESC to go back")
                                        }))
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h(px(0.))
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .p_4()
                                        .overflow_y_scrollbar()
                                        .id(SharedString::from(format!(
                                            "menu-screen-body/{}",
                                            self.frame.screen.layout
                                        )))
                                        .children(content_items),
                                )
                                .children((!footer_actions.is_empty()).then(|| {
                                    div()
                                        .flex_shrink_0()
                                        .px_5()
                                        .py_3()
                                        .bg(rgba(0x0a1527eb))
                                        .border_t_1()
                                        .border_color(border)
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_end()
                                        .gap_2()
                                        .children(footer_actions)
                                })),
                        ),
                ),
            )
            .into_any_element()
        }
    }
}

fn render_progress(label: &str, percent: u8, colors: &ColorTokens) -> gpui::AnyElement {
    let clamped = percent.min(100);
    div()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.foreground)
                        .child(SharedString::from(if label.is_empty() {
                            "Loading battlefield…".to_owned()
                        } else {
                            label.to_owned()
                        })),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(colors.primary)
                        .child(SharedString::from(format!("{clamped}%"))),
                ),
        )
        .child(
            div()
                .h(px(14.))
                .w_full()
                .overflow_hidden()
                .rounded_sm()
                .border_1()
                .border_color(rgba(0x5268d899))
                .bg(rgba(0x0b1628ff))
                .p(px(2.))
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(f32::from(clamped) / 100.0))
                        .rounded_sm()
                        .bg(colors.primary),
                ),
        )
        .into_any_element()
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
        div()
            .min_w(px(0.))
            .flex_basis(px(0.))
            .flex_grow([1.35, 0.8, 1.45, 0.65][column])
    };
    let row = || div().flex().items_center().gap_2().px_2().py_1();
    div()
        .flex()
        .flex_col()
        .rounded_sm()
        .border_1()
        .border_color(rgba(0x5268d866))
        .bg(rgba(0x081222b8))
        .tab_group()
        .tab_index(section as isize)
        .tab_stop(false)
        .child(
            row()
                .py_2()
                .bg(rgba(0x162742cc))
                .border_b_1()
                .border_color(rgba(0x5268d866))
                .children(headings.iter().enumerate().map(|(column, label)| {
                    cell(column)
                        .px_1()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(0xe0b86cff))
                        .child(SharedString::from(
                            label.unwrap_or_default().to_uppercase(),
                        ))
                })),
        )
        .children(slots.iter().enumerate().map(|(index, slot)| {
            let stripe = if index % 2 == 0 {
                rgba(0x09132248)
            } else {
                rgba(0x11223d40)
            };
            row()
                .bg(stripe)
                .border_t_1()
                .border_color(rgba(0x5268d82a))
                .hover(|style| style.bg(rgba(0x19315466)))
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

fn render_map_preview(
    preview: &MapPreview,
    section: usize,
    revision: u64,
    colors: &ColorTokens,
    cx: &mut Context<MenuView>,
) -> gpui::AnyElement {
    let width = preview.width as f32;
    let height = preview.height as f32;
    let scale = (248.0 / width.max(1.0)).min(200.0 / height.max(1.0));
    let has_interactive_pins = preview.positions.iter().any(|p| p.enabled);
    let canvas = div()
        .relative()
        .w(px(width * scale))
        .h(px(height * scale))
        .max_w_full()
        .rounded_sm()
        .border_1()
        .border_color(rgba(0x5268d8aa))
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
        .children(preview.positions.iter().enumerate().map(|(index, position)| {
            let name = position.name.clone();
            let (bg_color, border_color, text_color) = if position.occupied {
                (rgba(0x1d4d82f2), rgba(0xe0b86cff), rgb(0xffffff).into())
            } else {
                (rgba(0x0f1d32e6), rgba(0x7acef5cc), colors.foreground)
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
                let key_name = name.clone();
                button
                    .tab_index(index as isize)
                    .cursor_pointer()
                    .focus(|style| {
                        style
                            .bg(rgba(0x2864a8ff))
                            .border_color(rgba(0xbaff0cff))
                    })
                    .hover(|style| {
                        style
                            .bg(rgba(0x2864a8ff))
                            .border_color(rgba(0xbaff0cff))
                    })
                    .on_key_down(cx.listener(move |view, key: &gpui::KeyDownEvent, window, cx| {
                        if matches!(key.keystroke.key.as_str(), "enter" | "space") {
                            activate(
                                cx,
                                revision,
                                MenuAction::Press(key_name.clone()),
                                view.text_edits(cx),
                            );
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    }))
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
                button.opacity(0.6).text_color(colors.muted_foreground)
            }
        }));
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .child(canvas)
        .children(has_interactive_pins.then(|| {
            div()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child("Click pin to assign • Right-click to clear")
        }))
        .into_any_element()
}

fn render_credits(lines: &[CreditLine], revision: u64, colors: &ColorTokens) -> gpui::AnyElement {
    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(rgba(0x050b16ff))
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
                        row.text_lg().font_weight(FontWeight::BOLD)
                    } else {
                        row.text_sm()
                    };
                    if let Some(second) = &line.second {
                        row.flex()
                            .px_8()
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
                .px_6()
                .py_3()
                .bg(rgba(0x0a1426ee))
                .border_t_1()
                .border_color(rgba(0x5268d866))
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child("ESC to return to main menu"),
                )
                .child(
                    div()
                        .id(MenuAction::DismissCredits.element_id())
                        .tab_index(0)
                        .cursor_pointer()
                        .rounded_sm()
                        .px_5()
                        .py_2()
                        .border_1()
                        .border_color(rgba(0x5268d8aa))
                        .bg(rgba(0x101d32ee))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.foreground)
                        .focus(|style| {
                            style.bg(colors.accent).border_color(colors.primary)
                        })
                        .hover(|style| {
                            style.bg(colors.accent).border_color(colors.primary)
                        })
                        .on_key_down(move |key: &gpui::KeyDownEvent, window, cx| {
                            if matches!(key.keystroke.key.as_str(), "enter" | "space") {
                                activate(cx, revision, MenuAction::DismissCredits, Vec::new());
                                window.prevent_default();
                                cx.stop_propagation();
                            }
                        })
                        .child("Back")
                        .on_click(move |_, _, cx| {
                            activate(cx, revision, MenuAction::DismissCredits, Vec::new())
                        }),
                ),
        )
        .into_any_element()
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
                .size(px(14.))
                .rounded_full()
                .border_1()
                .border_color(rgba(0xffffff77))
                .bg(rgb(color))
        }))
        .children(option.and_then(|item| item.icon.as_deref()).map(|path| {
            img(path).size_full().object_fit(ObjectFit::Contain)
        }))
        .children(fallback_random.then(|| {
            div()
                .size(px(16.))
                .rounded_sm()
                .border_1()
                .border_color(rgba(0xe0b86cbb))
                .bg(rgba(0x1b2c46ee))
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

fn render_choices(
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
        "Choose…"
    } else {
        &choices.current_text
    };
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
        .when(!roster, |button| button.min_h(px(36.)))
        .rounded_sm()
        .border_1()
        .border_color(if is_open {
            colors.primary
        } else if enabled {
            rgba(0x5268d888).into()
        } else {
            rgba(0x3a4d6855).into()
        })
        .bg(if is_open {
            rgba(0x163254f2)
        } else if enabled {
            rgba(0x0c182ce6)
        } else {
            rgba(0x0a132299)
        })
        .when(enabled, |button| {
            button.cursor_pointer()
        })
        .child(choice_label(label, current, reserve_marker));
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
            .content(move |_, _, cx| {
                let list_id = SharedString::from(format!("choices/{name}"));
                // Outer non-scrolling wrapper holds border/bg/shadow so borders never scroll off.
                div()
                    .w(px(width))
                    .max_h(px(268.))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded_sm()
                    .border_1()
                    .border_color(rgba(0x5268d8cc))
                    .bg(rgba(0x0b1628fa))
                    .shadow_lg()
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .p_1()
                            .overflow_y_scrollbar()
                            .id(list_id)
                            .children(items.iter().enumerate().map(|(row, item)| {
                                let event = MenuAction::Select {
                                    name: name.clone(),
                                    index: row,
                                };
                                let owner = owner.clone();
                                let is_selected = selected == Some(row);
                                Button::new(event.element_id())
                                    .ghost()
                                    .with_size(Size::Small)
                                    .selected(is_selected)
                                    .disabled(!item.enabled)
                                    .w_full()
                                    .flex_shrink_0()
                                    .when(is_selected, |button| {
                                        button
                                            .border_l_2()
                                            .border_color(rgba(0x7acef5ff))
                                            .bg(rgba(0x1b3a60cc))
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .w_full()
                                            .gap_2()
                                            .child(choice_label(
                                                &item.text,
                                                Some(item),
                                                reserve_marker,
                                            ))
                                            .children(is_selected.then(|| {
                                                div()
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgba(0x7acef5ff))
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
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.muted_foreground)
                .child(SharedString::from(caption.clone()))
        }))
        .child(picker)
        .into_any_element()
}

fn render_slider(
    slider: &MenuSlider,
    index: usize,
    revision: u64,
    dragging_slider: Option<&(String, i32)>,
    colors: &ColorTokens,
    cx: &Context<MenuView>,
) -> gpui::AnyElement {
    let name = slider.name.clone();
    let min = slider.min;
    let max = slider.max;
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
    // Inset inner rail by 7px horizontally so the 14px thumb stays inside bounds and never overlaps steppers.
    let track = div()
        .id(SharedString::from(format!("{name}/track")))
        .relative()
        .flex_1()
        .h(px(26.))
        .px(px(7.))
        .flex()
        .items_center()
        .rounded_sm()
        .border_1()
        .border_color(rgba(0x00000000))
        .when(enabled, |d| {
            d.cursor_pointer()
                .tab_index(1)
                .focus(|style| style.border_color(colors.primary))
                .on_key_down(cx.listener(move |view, key: &gpui::KeyDownEvent, window, cx| {
                    let delta = match key.keystroke.key.as_str() {
                        "left" => -step_size,
                        "right" => step_size,
                        "pageup" => step_size * 5,
                        "pagedown" => -(step_size * 5),
                        "home" => min.saturating_sub(display_value),
                        "end" => max.saturating_sub(display_value),
                        _ => return,
                    };
                    let next = display_value.saturating_add(delta).clamp(min, max);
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
                }))
        })
        .child(
            div()
                .relative()
                .w_full()
                .h(px(24.))
                .flex()
                .items_center()
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(6.))
                        .rounded_full()
                        .border_1()
                        .border_color(rgba(0x5268d888))
                        .bg(rgba(0x0c1728ff))
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(fraction))
                                .rounded_full()
                                .bg(if enabled {
                                    colors.primary
                                } else {
                                    colors.muted_foreground
                                }),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .left(gpui::relative(fraction))
                        .ml(px(-7.))
                        .size(px(14.))
                        .rounded_full()
                        .border_2()
                        .border_color(if enabled {
                            colors.primary
                        } else {
                            colors.border
                        })
                        .bg(rgb(0xe8edf4))
                        .shadow_sm(),
                )
                .child(
                    gpui::canvas(
                        |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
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
                                        cx.stop_propagation();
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
                                    let offset = f64::from(f32::from(
                                        event.position.x - bounds.origin.x,
                                    ));
                                    let value = (f64::from(min)
                                        + span * (offset / width).clamp(0.0, 1.0))
                                    .round()
                                        as i32;
                                    if value != last_sent {
                                        let mut live_revision = revision;
                                        let mut edits = Vec::new();
                                        entity.update(cx, |view, cx| {
                                            view.dragging_slider =
                                                Some((move_name.clone(), value));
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
                            window.on_mouse_event(
                                move |event: &gpui::MouseUpEvent, phase, _, cx| {
                                    if phase.bubble() && event.button == gpui::MouseButton::Left {
                                        let _ = up_owner.update(cx, |view, cx| {
                                            if view.dragging_slider.take().is_some() {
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
    let stepper = |suffix, label, offset: i32, tab| {
        let name = slider.name.clone();
        let value = display_value.saturating_add(offset).clamp(min, max);
        let step = div()
            .id(SharedString::from(format!("{name}/{suffix}")))
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_sm()
            .border_1()
            .border_color(rgba(0x5268d888))
            .bg(rgba(0x101d32e0))
            .text_sm()
            .font_weight(FontWeight::BOLD)
            .child(label);
        if enabled && display_value != value {
            let key_name = name.clone();
            step.tab_index(tab)
                .cursor_pointer()
                .focus(|style| style.bg(colors.accent).border_color(colors.primary))
                .hover(|style| style.bg(colors.accent).border_color(colors.primary))
                .on_key_down(cx.listener(move |view, key: &gpui::KeyDownEvent, window, cx| {
                    if matches!(key.keystroke.key.as_str(), "enter" | "space") {
                        activate(
                            cx,
                            view.frame.revision,
                            MenuAction::SetSlider {
                                name: key_name.clone(),
                                value,
                            },
                            view.text_edits(cx),
                        );
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }))
                .on_click(cx.listener(move |view, _, _, cx| {
                    activate(
                        cx,
                        view.frame.revision,
                        MenuAction::SetSlider {
                            name: name.clone(),
                            value,
                        },
                        view.text_edits(cx),
                    );
                }))
        } else {
            step.opacity(0.45).text_color(colors.muted_foreground)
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
        group = group.child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.muted_foreground)
                .child(SharedString::from(slider.text.clone())),
        );
    }
    group
        .child(
            div()
                .flex()
                .items_center()
                .min_h(px(36.))
                .px_2()
                .rounded_sm()
                .border_1()
                .border_color(rgba(0x5268d855))
                .bg(rgba(0x0c182ce6))
                .gap_2()
                .child(stepper("decrement", "−", -step_size, 0))
                .child(track)
                .child(stepper("increment", "+", step_size, 2))
                .child(
                    div()
                        .w(px(44.))
                        .text_right()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.foreground)
                        .child(SharedString::from(display_value.to_string())),
                ),
        )
        .into_any_element()
}

pub(crate) fn configure_menu_theme(app: &mut App) {
    KitTheme::change(ThemeMode::Dark, None, app);
    KitTheme::update(app, |theme| {
        theme.background = rgb(0x09111d).into();
        theme.border = rgb(0x3f5b85).into();
        theme.foreground = rgb(0xedf2fa).into();
        theme.popover = rgb(0x0b1628).into();
        theme.popover_foreground = theme.foreground;
        theme.primary = rgb(0x7acef5).into();
        theme.primary_foreground = rgb(0x071421).into();
        theme.secondary = rgb(0x283b56).into();
        theme.accent = rgb(0x21456e).into();
        theme.accent_foreground = theme.foreground;
        theme.muted_foreground = rgb(0x94a6bd).into();
        theme.input = rgb(0x3f5b85).into();
        theme.ring = rgb(0x7acef5).into();
        theme.selection = rgb(0x3b659e).into();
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
        let bounds = Bounds::centered(None, size(px(1120.), px(720.)), app);
        let (handle, menu) = match gpui::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(860.), px(600.))),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(SharedString::from(
                        "Command & Conquer: Generals — Zero Hour",
                    )),
                    ..Default::default()
                }),
                ..Default::default()
            },
            app,
            |window, app| {
                app.new(|cx| {
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    let mut view = MenuView {
                        shell_backdrop_ready: initial.screen.shell_backdrop_is_ready(),
                        live_3d_backdrop: false,
                        frame: initial,
                        last_presented: None,
                        open_picker: None,
                        dragging_slider: None,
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
            let mut waiting_for_backdrop = false;
            loop {
                match frames.try_recv() {
                    Ok(frame) => {
                        let backdrop_pending = frame.screen.shell_backdrop.is_some()
                            && !frame.screen.shell_backdrop_is_ready();
                        waiting_for_backdrop = backdrop_pending;
                        if handle
                            .update(app, |_, window, app| menu.update(app, |model, cx| {
                                if model.frame.screen.layout != frame.screen.layout {
                                    model.open_picker = None;
                                    model.dragging_slider = None;
                                    model.text_fields.clear();
                                    model.focus.focus(window, cx);
                                } else if let Some(open) = model.open_picker.as_deref() {
                                    // Prune stale open_picker if the combo was removed or disabled.
                                    let still_openable = frame.screen.controls.iter().any(|c| {
                                        matches!(
                                            c,
                                            MenuControl::Choices(ch)
                                                if ch.name == open
                                                    && ch.enabled
                                                    && ch.items.iter().any(|i| i.enabled)
                                        )
                                    });
                                    if !still_openable {
                                        model.open_picker = None;
                                    }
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
                if waiting_for_backdrop {
                    let _ = handle.update(app, |_, window, app| menu.update(app, |model, cx| {
                        if !model.shell_backdrop_ready && model.frame.screen.shell_backdrop_is_ready() {
                            model.shell_backdrop_ready = true;
                            waiting_for_backdrop = false;
                            window.refresh();
                            cx.notify();
                        }
                    }));
                }
                timer.timer(Duration::from_millis(8)).await;
            }
            let _ = app.update(|app| app.quit());
        })
        .detach();
        app.on_window_closed(|app, _| app.quit()).detach();
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_screen(layout: &str) -> MenuScreen {
        MenuScreen {
            layout: layout.to_owned(),
            controls: Vec::new(),
            shell_backdrop: None,
            shell_logo: None,
            frame_art: None,
            button_art: None,
            options: None,
        }
    }

    #[test]
    fn classifies_modal_loading_shell_and_skirmish_screens() {
        for alert in ["quitmessagebox.wnd", "messagebox.wnd"] {
            let screen = empty_screen(alert);
            assert!(screen.is_alert_dialog(), "{alert} should be alert dialog");
            assert!(!screen.is_pause_menu());
            assert!(!screen.is_loading_screen());
        }

        for pause in ["quitmenu.wnd", "quitnosave.wnd"] {
            let screen = empty_screen(pause);
            assert!(screen.is_pause_menu(), "{pause} should be pause menu");
            assert!(!screen.is_alert_dialog());
        }

        for popup_browser in ["popupsaveload.wnd", "popupreplay.wnd"] {
            let screen = empty_screen(popup_browser);
            assert!(!screen.is_alert_dialog());
            assert!(!screen.is_pause_menu());
        }

        for loading in [
            "challengeloadscreen.wnd",
            "multiplayerloadscreen.wnd",
            "shellgameloadscreen.wnd",
            "singleplayerloadscreen.wnd",
        ] {
            let screen = empty_screen(loading);
            assert!(screen.is_loading_screen(), "{loading} should be loading");
            assert!(!screen.is_alert_dialog());
        }

        assert!(empty_screen("mainmenu.wnd").uses_shell_scene());
        assert!(empty_screen("singleplayermenu.wnd").uses_shell_scene());
        assert!(empty_screen("difficultyselect.wnd").uses_shell_scene());
        assert!(empty_screen("skirmishgameoptionsmenu.wnd").uses_skirmish_layout());
        assert!(empty_screen("skirmishmapselectmenu.wnd").uses_skirmish_layout());
    }

    #[test]
    fn slider_permits_only_in_range_enabled_values() {
        let slider = MenuControl::Slider(MenuSlider {
            name: "OptionsMenu.wnd:SliderMusicVolume".to_owned(),
            text: "Music Volume".to_owned(),
            enabled: true,
            min: 0,
            max: 100,
            value: 50,
        });
        assert!(slider.permits(&MenuAction::SetSlider {
            name: "OptionsMenu.wnd:SliderMusicVolume".to_owned(),
            value: 0,
        }));
        assert!(slider.permits(&MenuAction::SetSlider {
            name: "OptionsMenu.wnd:SliderMusicVolume".to_owned(),
            value: 100,
        }));
        assert!(!slider.permits(&MenuAction::SetSlider {
            name: "OptionsMenu.wnd:SliderMusicVolume".to_owned(),
            value: 101,
        }));
        assert!(!slider.permits(&MenuAction::SetSlider {
            name: "OptionsMenu.wnd:SliderSFXVolume".to_owned(),
            value: 50,
        }));
    }
}
