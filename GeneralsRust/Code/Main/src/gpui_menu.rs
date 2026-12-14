//! Native menu presentation. The game process owns the receiving menu and world.
pub(crate) mod lan;
pub(crate) mod menu_button;
pub(crate) mod options_style;
pub(crate) mod score;
mod replay;
mod save_gallery;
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
// A full save inventory includes thumbnail paths and metadata, never pixels.
const MAX_MESSAGE: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum MenuAction {
    Lan(lan::LanAction),
    Press(String),
    RightPress(String),
    ChallengeHover { name: String, entering: bool },
    EditText,
    RenameSave { index: usize, value: String },
    SubmitText(String),
    DismissCredits,
    Select { name: String, index: usize },
    SetSlider { name: String, value: i32 },
}

impl MenuAction {
    fn element_id(&self) -> SharedString {
        match self {
            Self::Lan(action) => action.element_id(),
            Self::DismissCredits => SharedString::from("credits-back"),
            Self::RenameSave { index, .. } => SharedString::from(format!("rename/{index}")),
            Self::EditText => SharedString::from("text-edit"),
            Self::Press(name) | Self::RightPress(name) | Self::SubmitText(name)
            | Self::ChallengeHover { name, .. } => {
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MapPreview {
    #[serde(skip)]
    pub image_name: Option<String>,
    pub image: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub positions: Vec<StartPosition>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LoadImage {
    #[serde(skip)]
    pub name: Option<String>,
    pub path: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LoadPersona {
    pub portrait: LoadImage,
    pub name: String,
    pub rank: String,
    pub strategy: String,
}

/// One row per original slot. AI rows have no progress bar by design.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LoadSlot {
    pub name: String,
    pub side: String,
    pub team: String,
    pub percent: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LoadingBriefing {
    #[serde(default)]
    pub battlefield: String,
    pub background: LoadImage,
    pub map: MapPreview,
    pub commanders: [LoadPersona; 2],
    pub slots: BTreeMap<u8, LoadSlot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChallengeCard {
    pub name: String,
    pub enabled: bool,
    pub selected: bool,
    pub title: String,
    pub strategy: String,
    pub branch: String,
    pub rank: String,
    #[serde(skip)]
    pub portraits: Vec<String>,
    pub image: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum MenuControl {
    Lan(Box<lan::LanScreen>),
    LoadingBriefing(Box<LoadingBriefing>),
    ChallengeRoster(Vec<ChallengeCard>),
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
    MapTile {
        action: MenuAction,
        text: String,
        enabled: bool,
        selected: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        favorite: Option<bool>,
        #[serde(skip)]
        map_path: String,
        image: Option<PathBuf>,
    },
    ReplayFile {
        filename: String,
        destructive: bool,
    },
    ReplayRow {
        action: MenuAction,
        text: String,
        detail: String,
        mismatch: bool,
        enabled: bool,
        selected: Option<bool>,
    },
    SaveRow {
        action: MenuAction,
        text: String,
        detail: String,
        new_save: bool,
        #[serde(default)]
        preview: SavePreview,
        enabled: bool,
        selected: Option<bool>,
    },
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
            (Self::Lan(screen), MenuAction::Lan(action)) => screen.permits(action),
            (Self::Credits(_), MenuAction::DismissCredits) => true,
            (Self::ChallengeRoster(cards), MenuAction::Press(name) | MenuAction::ChallengeHover { name, .. }) => {
                cards.iter().any(|card| card.enabled && card.name == *name)
            }
            (Self::SaveRow { action: MenuAction::Select { index, .. }, new_save: false,
                enabled: true, selected: Some(true), .. }, MenuAction::RenameSave { index: requested, value }) =>
                index == requested && save_gallery::valid_name(value),
            (Self::MapTile { action: MenuAction::Select { index, .. }, favorite: Some(_), enabled: true, .. },
                MenuAction::Select { name, index: target }) if name == skirmish::TOGGLE_FAVORITE => index == target,
            (Self::MapTile { action, enabled: true, .. }
                | Self::ReplayRow { action, enabled: true, .. }
                | Self::SaveRow { action, enabled: true, .. }, _) => action == requested,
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SavePreview {
    // Retained by the host only for looking up legacy map artwork.
    #[serde(skip)]
    pub map_source: String,
    pub image: Option<PathBuf>,
    pub faction: String,
    pub mode: String,
    pub map: String,
    pub elapsed: Option<u32>,
    pub timestamp: Option<u64>,
    pub emblem: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MenuScreen {
    pub layout: String,
    pub controls: Vec<MenuControl>,
    pub shell_backdrop: Option<PathBuf>,
    #[serde(default)]
    pub shell_logo: Option<PathBuf>,
    #[serde(default)]
    pub campaign_emblems: BTreeMap<String, PathBuf>,
    #[serde(default)]
    pub frame_art: Option<PathBuf>,
    #[serde(default)]
    pub button_art: Option<menu_button::ButtonArtwork>,
    #[serde(default)]
    pub options: Option<options_style::OptionsLayout>,
    #[serde(default)]
    pub elapsed_seconds: Option<u32>,
    #[serde(default)]
    pub save_mode: Option<bool>,
    #[serde(default)]
    pub continue_save: Option<SavePreview>,
    #[serde(default)]
    pub current_save: Option<SavePreview>,
    #[serde(default)]
    pub save_error: Option<String>,
    #[serde(default)]
    pub capacity_warning: Option<String>,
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

pub(crate) fn is_loading_layout(layout: &str) -> bool {
    matches!(
        layout,
        "challengeloadscreen.wnd"
            | "legalpage.wnd"
            | "multiplayerloadscreen.wnd"
            | "shellgameloadscreen.wnd"
            | "singleplayerloadscreen.wnd"
    )
}

impl MenuScreen {
    pub(super) fn uses_skirmish_layout(&self) -> bool {
        matches!(self.layout.as_str(), "skirmishgameoptionsmenu.wnd" | "skirmishmapselectmenu.wnd")
    }

    pub(crate) fn uses_shell_scene(&self) -> bool {
        matches!(self.layout.as_str(), "mainmenu.wnd" | "singleplayermenu.wnd" | "difficultyselect.wnd")
    }

    fn is_alert_dialog(&self) -> bool {
        matches!(self.layout.as_str(), "quitmessagebox.wnd" | "messagebox.wnd" | "ingamepopupmessage.wnd")
    }

    // Assign tab indices after arranging the footer. Retail message boxes
    // can declare Yes before No even when No is the leftmost visible button.
    fn alert_rows(&self, classic: bool) -> [Vec<MenuRow<'_>>; 3] {
        let mut body = Vec::new();
        let mut dismiss = Vec::new();
        let mut accept = Vec::new();
        for row in self.rows() {
            match &row {
                MenuRow::Control(MenuControl::Action {
                    action: MenuAction::Press(name),
                    checkbox: false,
                    ..
                }) => {
                    if !classic && (name.ends_with(":ButtonNo") || name.ends_with(":ButtonCancel")) {
                        dismiss.push(row);
                    } else {
                        accept.push(row);
                    }
                }
                _ => body.push(row),
            }
        }
        [body, dismiss, accept]
    }

    fn is_pause_menu(&self) -> bool {
        matches!(self.layout.as_str(), "quitmenu.wnd" | "quitnosave.wnd")
    }

    fn is_loading_screen(&self) -> bool {
        is_loading_layout(&self.layout)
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

    // Only act on Enter when the menu itself owns focus. Focused buttons
    // already activate on key release, and confirmations require a choice.
    fn enter_action(&self) -> Option<MenuAction> {
        match self.layout.as_str() {
            "quitmenu.wnd" | "quitnosave.wnd" | "creditsmenu.wnd" | "ingamepopupmessage.wnd" =>
                self.escape_action(),
            "messagebox.wnd" if !self.controls.iter().any(|c| matches!(c,
                MenuControl::ReplayFile { destructive: true, .. }
                | MenuControl::Text(_)
            )) => {
                let ok = MenuAction::Press("MessageBox.wnd:ButtonOk".into());
                let mut actions = self.controls.iter().filter(|c| matches!(c, MenuControl::Action { .. }));
                (actions.next()?.permits(&ok) && actions.next().is_none()).then_some(ok)
            }
            _ => None,
        }
    }

    fn escape_action(&self) -> Option<MenuAction> {
        if self.layout == "ingamepopupmessage.wnd"
            && let Some(action) = self.controls.iter().find_map(|control| match control {
                MenuControl::Action { action: MenuAction::Press(id), enabled: true, .. }
                    if id.starts_with("mission-notice/") => Some(MenuAction::Press(id.clone())),
                _ => None,
            })
        {
            return Some(action);
        }
        // The original screens handle Escape by selecting these authored buttons.
        let candidates: &[&str] = match self.layout.as_str() {
            lan::LAYOUT => return Some(MenuAction::Lan(lan::LanAction::Back)),
            "creditsmenu.wnd" => {
                let action = MenuAction::DismissCredits;
                return self
                    .controls
                    .iter()
                    .any(|control| control.permits(&action))
                    .then_some(action);
            }
            "mainmenu.wnd" => &[
                "MainMenu.wnd:ButtonDiffBack",
                "MainMenu.wnd:ButtonLoadReplayBack",
                "MainMenu.wnd:ButtonSingleBack",
                "MainMenu.wnd:ButtonMultiBack",
            ],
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
                "SaveLoad.wnd:ButtonSaveDescCancel",
                "SaveLoad.wnd:ButtonLoadCancel",
                "SaveLoad.wnd:ButtonOverwriteCancel",
                "SaveLoad.wnd:ButtonDeleteCancel",
                "SaveLoad.wnd:ButtonCancel",
                "SaveLoad.wnd:ButtonBack",
            ],
            "popupsaveload.wnd" => &[
                "PopupSaveLoad.wnd:ButtonSaveDescCancel",
                "PopupSaveLoad.wnd:ButtonLoadCancel",
                "PopupSaveLoad.wnd:ButtonOverwriteCancel",
                "PopupSaveLoad.wnd:ButtonDeleteCancel",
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
            "ingamepopupmessage.wnd" => &["InGamePopupMessage.wnd:ButtonOk"],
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
    // LAN drafts stay local until the player submits an action. Announcing each keystroke
    // to the legacy shell could replace an in-progress edit with an echo.
    if !lan::is_field(&edit.name) {
        activate(cx, revision, MenuAction::EditText, vec![edit]);
    }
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
    gallery: save_gallery::Gallery,
    map_capacity: Option<u8>,
    /// Active slider drag: `(control_name, last_sent_optimistic_value)`.
    dragging_slider: Option<(String, i32)>,
    shell_backdrop_ready: bool,
    /// True when GPUI renders directly over a live 3D `wgpu` subview in the
    /// same window; keeps shell/dialog backdrops transparent instead of opaque.
    live_3d_backdrop: bool,
    classic: bool,
    options_area: options_style::OptionsArea,
    options_search: Option<Entity<text_input::TextInput>>,
    focus: FocusHandle,
    text_fields: BTreeMap<String, Entity<text_input::TextInput>>,
}

// Read once per window. The child inherits the same preference as the host.
pub(crate) fn classic_style() -> bool {
    std::env::var("GENERALS_GPUI_STYLE").is_ok_and(|style| style.eq_ignore_ascii_case("classic"))
}

impl MenuView {
    pub(crate) fn revision(&self) -> u64 {
        self.frame.revision
    }

    pub(crate) fn new_in_process(
        initial: MenuScreen,
        live_3d_backdrop: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let mut view = Self {
            shell_backdrop_ready: initial.shell_backdrop_is_ready(),
            live_3d_backdrop,
            classic: classic_style(),
            options_area: options_style::OptionsArea::Display,
            options_search: None,
            frame: MenuFrame {
                revision: 1,
                screen: initial,
            },
            last_presented: None,
            open_picker: None,
            gallery: Default::default(),
            map_capacity: None,
            dragging_slider: None,
            focus,
            text_fields: BTreeMap::new(),
        };
        view.sync_text_fields(cx);
        view.focus_menu(window, cx);
        view
    }

    /// Advanced Display replaces the controls inside the same Options WND.
    /// Re-anchor focus when the old children disappear, not on slider updates.
    pub(crate) fn replaces_controls(&self, screen: &MenuScreen) -> bool {
        let areas = |s: &MenuScreen| {
            s.options.as_ref().and_then(|layout| layout.sections.first()).map(|s| s.area)
        };
        self.current_layout() != screen.layout || areas(&self.frame.screen) != areas(screen)
            || lan::phase(&self.frame.screen) != lan::phase(screen)
            // Shell subpages and save dialogs can remove the focused button
            // without changing the layout name. Re-anchor keyboard navigation.
            || (matches!(screen.layout.as_str(), "mainmenu.wnd" | "saveload.wnd" | "popupsaveload.wnd")
                && self.frame.screen.escape_action() != screen.escape_action())
    }

    pub(crate) fn update_screen(&mut self, screen: MenuScreen, cx: &mut Context<Self>) {
        if self.frame.screen == screen {
            return;
        }
        let layout_changed = self.replaces_controls(&screen);
        if screen.layout == "skirmishmapselectmenu.wnd"
            && self.map_capacity.is_some()
            && skirmish::selection_hidden(&screen.controls, self.map_capacity)
        {
            self.map_capacity = None;
        }
        if self.current_layout() != screen.layout {
            self.options_area = options_style::OptionsArea::Display;
            self.map_capacity = None;
            self.gallery = Default::default();
        }
        self.frame.revision = self.frame.revision.saturating_add(1);
        self.shell_backdrop_ready = screen.shell_backdrop_is_ready();
        self.frame.screen = screen;
        if layout_changed {
            self.options_search = None;
            self.gallery.reset_overlay();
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
        if let Some(field) = self.text_fields.get(lan::ADDRESS) {
            field.update(cx, |input, cx| input.focus_and_select(window, cx));
        } else if !self.classic && let Some(field) = self.text_fields.get("PopupReplay.wnd:TextEntryReplayName") {
            field.update(cx, |input, cx| input.focus_and_select(window, cx));
        } else {
            self.focus.focus(window, cx);
        }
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
                        let field = cx.new(|cx| text_input::TextInput::new(text, revision, cx.focus_handle()));
                        if lan::affects_buttons(&text.name) {
                            cx.observe(&field, |_, _, cx| cx.notify()).detach();
                        }
                        field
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
        let command_rail = shell_screen && !self.classic;
        let compact = window.viewport_size().height < px(700.);
        let alert_dialog = self.frame.screen.is_alert_dialog();
        let destructive_dialog = alert_dialog && !self.classic
            && (self.frame.screen.layout == "quitmessagebox.wnd"
                || self.frame.screen.controls.iter().any(|control|
                    matches!(control, MenuControl::ReplayFile { destructive: true, .. })));
        let pause_menu = self.frame.screen.is_pause_menu();
        let challenge = self.frame.screen.layout == "challengemenu.wnd";
        let file_browser = !self.classic && matches!(self.frame.screen.layout.as_str(),
            "saveload.wnd" | "popupsaveload.wnd" | "popupreplay.wnd" | "replaymenu.wnd");
        let replay_scroll = (file_browser && self.frame.screen.layout == "replaymenu.wnd").then(|| {
            window.use_keyed_state("replay-library-scroll", cx, |_, _| gpui::ScrollHandle::default())
                .read(cx).clone()
        });
        let replay_keys = replay_scroll.clone();
        let roster = self.frame.screen.controls.iter().find_map(|control| {
            let MenuControl::ChallengeRoster(cards) = control else { return None };
            let columns = roster_columns(window.viewport_size().width.into());
            let handles = cards.iter().enumerate().map(|(i, card)| card.enabled.then(|| {
                window.use_keyed_state(("challenge-card", i), cx, |_, cx| cx.focus_handle())
                    .read(cx).clone()
            })).collect();
            Some(RosterKeys { columns, handles, grid: gpui::ScrollHandle::default(),
                body: window.use_keyed_state("challenge-scroll", cx, |_, _| gpui::ScrollHandle::default())
                    .read(cx).clone() })
        });
        let roster_keys = roster.clone();
        let save_browser = file_browser && self.frame.screen.layout.ends_with("saveload.wnd");
        let naming_save = save_browser && self.frame.screen.controls.iter().any(|control| {
            matches!(control, MenuControl::Text(field) if field.name.ends_with(":EntryDesc"))
        });
        let loading_screen = self.frame.screen.is_loading_screen();
        let credits_screen = self.frame.screen.layout == "creditsmenu.wnd";
        let load_available = file_browser && self.frame.screen.controls.iter().any(|item| {
            matches!(item, MenuControl::Action { action: MenuAction::Press(name), enabled: true, .. }
                if name.ends_with(":ButtonLoad"))
        });
        let score = self.frame.screen.controls.iter().find_map(|control| match control {
            MenuControl::ScoreSummary(score) => Some(score),
            _ => None,
        });
        let score_tabs = score.filter(|report| !self.classic && report.has_comparisons()).map(|_| {
            let state = window.use_keyed_state("report-comparison", cx, |_, _| score::ReportTab::default());
            (*state.read(cx), state)
        });
        let search = self.frame.screen.options.as_ref().map(|layout| {
            self.options_search.get_or_insert_with(|| {
                let prompt = if layout.build_shortcuts.is_some() {
                    "Search settings and shortcuts"
                } else {
                    "Search settings"
                };
                let field = MenuText {
                    name: options_style::SEARCH_FIELD.into(),
                    label: prompt.into(),
                    placeholder: prompt.into(),
                    value: String::new(),
                    enabled: true,
                    max_bytes: 96,
                    validation: ValidationMode::None,
                };
                let input = cx.new(|cx| text_input::TextInput::new(&field, 0, cx.focus_handle()));
                cx.observe(&input, |view, _, cx| {
                    view.open_picker = None;
                    cx.notify();
                }).detach();
                input
            }).clone()
        });
        let results = self.frame.screen.options.as_ref().and_then(|layout| {
            layout.search_results(search.as_ref()?.read(cx).value(), &self.frame.screen.controls)
        });
        let (filtered, guide) = match results {
            Some((layout, shortcuts)) => (Some(layout), shortcuts),
            None => {
                let guide = self.frame.screen.options.as_ref().and_then(|layout| {
                    layout.shortcut_guide(self.options_area, &self.frame.screen.controls, window, cx)
                });
                (None, guide)
            }
        };
        let options = filtered.as_ref().or(self.frame.screen.options.as_ref());
        let skirmish_screen = self.frame.screen.uses_skirmish_layout();
        let structured_screen = self.current_layout() == lan::LAYOUT
            || shell_screen
            || options.is_some()
            || score.is_some()
            || skirmish_screen
            || file_browser
            || alert_dialog
            || pause_menu
            || challenge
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
            .when(command_rail, |body| body.gap(px(3.)))
            .when(!shell_screen && (score.is_none() || self.classic), |body| body.h_full())
            .when(shell_screen, |body| body.min_h(px(0.)))
            .when(score.is_some() && self.classic, |body| body.px(px(42.)).py(px(28.)))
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
            .on_key_down(cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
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
            }))
            .on_action(cx.listener(|view, _: &Cancel, window, cx| {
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
            }));

        if let Some(MenuControl::Lan(screen)) = self.frame.screen.controls.first() {
            return pane.child(lan::render(self, screen, window, cx)).into_any_element();
        }
        if !self.classic && let Some(saving) = self.frame.screen.save_mode {
            return pane.child(save_gallery::render(self, saving, window, cx)).into_any_element();
        }

        let navigation = options.and_then(|layout| layout.navigation(self.options_area, cx));
        let skirmish_viewport = window.viewport_size();
        let capacity = (self.current_layout() == "skirmishmapselectmenu.wnd" && !self.classic)
            .then(|| skirmish::capacity_filter(&self.frame.screen, self.map_capacity, cx))
            .flatten();
        // GPUI sends Enter and Space through on_click on key release. A second
        // activation on key down would submit twice or toggle a checkbox back.
        let mut render_row = |index: usize, row: MenuRow<'_>| {
            let control = match row {
                MenuRow::Control(control) => control,
                MenuRow::Lobby { headings, slots } => {
                    return render_lobby(
                        &headings, &slots, text_fields, index, revision,
                        self.open_picker.as_deref(), &colors, skirmish_viewport.height.into(), cx,
                    );
                }
            };
            let (event, alternate, text, enabled, selected, checkbox) = match control {
                MenuControl::Lan(_) => return div().into_any_element(),
                MenuControl::ScreenTitle(text) => {
                    return div()
                        .when(!loading_screen && !alert_dialog, |d| d.px_2().py_1())
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .text_color(colors.foreground)
                        .child(SharedString::from(text.clone()))
                        .into_any_element();
                }
                MenuControl::ReplayFile { filename, .. } => {
                    return div().flex().items_center().gap_2().px_3().py_2()
                        .bg(rgb(0x10243b)).text_sm().font_weight(FontWeight::SEMIBOLD)
                        .child(gpui_kit::component::Icon::default().path("icons/play.svg")
                            .size(px(16.)).text_color(rgb(0xeac37c)))
                        .child(div().flex_1().min_w(px(0.)).child(SharedString::from(filename.clone())))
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
                        .when(!loading_screen && !alert_dialog, |d| d.px_2().py_1())
                        .text_sm()
                        .when(loading_screen, |d| d.text_lg().font_weight(FontWeight::SEMIBOLD))
                        .when(alert_dialog, |d| d.text_base())
                        .text_color(colors.foreground)
                        .child(SharedString::from(text.clone()))
                        .into_any_element();
                }
                MenuControl::LoadingBriefing(briefing) => {
                    return render_briefing(briefing, &colors, compact);
                }
                MenuControl::ChallengeRoster(cards) => {
                    return render_challenge_roster(cards, revision, roster.as_ref().unwrap(), compact, cx);
                }
                MenuControl::ScoreSummary(score) => return score.render(&colors, self.classic, window, score_tabs.clone()),
                MenuControl::BattleHonors(honors) => return skirmish::render_honors(
                    honors, skirmish_viewport.width.into(),
                ),
                MenuControl::CareerStats(stats) => return skirmish::render_stats(stats, &colors),
                MenuControl::MapTile { action, text, selected, enabled, image, favorite, .. } => {
                    let event = action.clone();
                    let tile = skirmish::map_tile(text, image.as_deref(), *selected)
                        .id(event.element_id())
                        .role(gpui::accesskit::Role::ListBoxOption)
                        .aria_label(text.clone())
                        .aria_selected(*selected);
                    let tile = if *enabled {
                        tile.tab_index(index as isize)
                            .cursor_pointer()
                            .focus_visible(|s| s.border_color(rgb(0xffffff)))
                            .hover(|s| s.border_color(rgb(0xffdd9a)).bg(rgb(0x1d3449)))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                activate(cx, revision, event.clone(), view.text_edits(cx));
                            }))
                            .into_any_element()
                    } else {
                        tile.opacity(0.5).into_any_element()
                    };
                    if *enabled && let (Some(starred), MenuAction::Select { index: row, .. }) = (favorite, action) {
                        return skirmish::with_favorite(tile, *row, *starred, text, index, revision, cx);
                    }
                    return tile;
                }
                MenuControl::MapPreview(preview) => {
                    let sidebar = skirmish::sidebar_width(
                        skirmish_viewport.width.into(),
                        self.frame.screen.layout == "skirmishmapselectmenu.wnd",
                    );
                    return render_map_preview(preview, index, revision, &colors, sidebar, cx);
                }
                MenuControl::Credits(lines) => {
                    return render_credits(lines, revision, &colors, self.frame.screen.shell_logo.as_deref());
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
                MenuControl::ReplayRow { action, text, enabled, selected, .. }
                | MenuControl::SaveRow { action, text, enabled, selected, .. } =>
                    (action, &None, text, enabled, selected, false),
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
                    .role(gpui::accesskit::Role::CheckBox)
                    .aria_label(text.clone())
                    .aria_toggled(if checked {
                        gpui::accesskit::Toggled::True
                    } else {
                        gpui::accesskit::Toggled::False
                    })
                    .flex()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .min_h(px(36.))
                    .px_3()
                    .py_2()
                    .rounded_sm()
                    .border_1()
                    .border_color(rgba(0x00000000))
                    .child(indicator)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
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
                        .active(|style| style.bg(rgba(0x1a3f66ff)).text_color(rgb(0xffffff)))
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
                || name.ends_with("SkirmishMapSelectMenu.wnd:RadioButtonUserMaps")
                || name.ends_with("SkirmishMapSelectMenu.wnd:RadioButtonFavoriteMaps")
                || name.ends_with("SkirmishMapSelectMenu.wnd:RadioButtonRecentMaps"));
            let button_short_name = match &event {
                MenuAction::Press(name) => name.rsplit(':').next().unwrap_or(name.as_str()),
                _ => "",
            };
            let report_button = score.is_some() && !self.classic;
            let command;
            let text = if report_button && matches!(button_short_name, "ButtonContinue" | "ButtonOk") {
                command = score::action_label(text).to_owned();
                &command
            } else {
                text
            };
            let confirm_destructive = destructive_dialog && matches!(button_short_name, "ButtonYes" | "ButtonOk" | "ButtonOK");
            let primary_cta = if confirm_destructive {
                false
            } else if report_button {
                button_short_name == "ButtonContinue" || (button_short_name == "ButtonOk"
                    && !self.frame.screen.controls.iter().any(|control| matches!(control,
                        MenuControl::Action { action: MenuAction::Press(name), enabled: true, .. }
                        if name.ends_with(":ButtonContinue"))))
            } else { !(load_available && button_short_name == "ButtonSave") && matches!(
                button_short_name,
                "ButtonStart"
                    | "ButtonPlay"
                    | "ButtonOK"
                    | "ButtonOk"
                    | "ButtonAccept"
                    | "ButtonAdvanceAccept"
                    | "ButtonLoad"
                    | "ButtonSave"
                    | "ButtonYes"
                    | "ButtonSaveDescConfirm"
                    | "ButtonLoadConfirm"
                    | "ButtonLoadReplay"
            ) };
            let destructive_cta = confirm_destructive || matches!(
                button_short_name,
                "ButtonExit" | "ButtonQuit" | "ButtonDelete" | "ButtonExitGame"
                    | "ButtonDeleteReplay" | "ButtonDeleteConfirm" | "ButtonOverwriteConfirm"
            );
            let skirmish_action = matches!(&event, MenuAction::Press(name)
                if matches!(name.as_str(),
                    "SkirmishGameOptionsMenu.wnd:ButtonStart"
                    | "SkirmishGameOptionsMenu.wnd:ButtonBack"
                    | "SkirmishGameOptionsMenu.wnd:ButtonSelectMap"
                    | "SkirmishMapSelectMenu.wnd:ButtonOK"
                    | "SkirmishMapSelectMenu.wnd:ButtonBack"
                ));
            let button_art = (self.classic && selected.is_none() && matches!(event, MenuAction::Press(_)))
                .then_some(self.frame.screen.button_art.as_ref())
                .flatten();

            let shell_command = (command_rail || (pause_menu && !self.classic)) && !radio_button && !list_row;
            let back = !self.classic && (button_short_name.ends_with("Back")
                || button_short_name.ends_with("Cancel"));
            let modern_pause = pause_menu && !self.classic;
            let lead = matches!(button_short_name, "ButtonContinue" | "ButtonReturn")
                || (button_short_name == "ButtonSinglePlayer" && !self.frame.screen.controls.iter().any(|c|
                    matches!(c, MenuControl::Action { action: MenuAction::Press(name), .. } if name.ends_with(":ButtonContinue"))));
            let save_replay = report_button && button_short_name == "ButtonSaveReplay";
            let gold_action = *enabled && !self.classic && primary_cta && (skirmish_action
                || options.is_some() || file_browser || alert_dialog || report_button);
            let label_content = if save_replay {
                div().flex().items_center().gap_2().text_sm().font_weight(FontWeight::SEMIBOLD)
                    .child(gpui_kit::component::Icon::default().path("icons/save.svg").size(px(16.)))
                    .child(SharedString::from(text.clone()))
            } else if shell_command {
                shell_style::command_label(
                    button_short_name, text, *enabled, self.frame.screen.continue_save.as_ref(),
                    self.frame.screen.campaign_emblems.get(button_short_name).map(PathBuf::as_path),
                )
            } else if (file_browser && list_row) || matches!(control, MenuControl::ReplayRow { .. }) {
                let (title, detail, new_save) = match control {
                    MenuControl::ReplayRow { detail, .. } => (text.as_str(), detail.as_str(), false),
                    MenuControl::SaveRow { detail, new_save, .. } => (text.as_str(), detail.as_str(), *new_save),
                    _ => {
                        let (title, detail) = text.split_once(" · ").unwrap_or((text.as_str(), ""));
                        (title, detail, false)
                    }
                };
                let replay = self.frame.screen.layout.contains("replay");
                let clock = self.frame.screen.elapsed_seconds.filter(|_| new_save);
                div()
                    .flex().w_full().min_w(px(0.)).items_center().gap_3()
                    .child(gpui_kit::component::Icon::default()
                        .path(if new_save { "icons/plus.svg" } else if replay { "icons/play.svg" } else { "icons/save.svg" })
                        .size(px(18.)).text_color(if *selected == Some(true) {
                            rgba(0xffd489ff).into()
                        } else { colors.muted_foreground }))
                    .child(div().flex().flex_1().min_w(px(0.)).flex_col()
                        .child(div().truncate().font_weight(FontWeight::SEMIBOLD)
                            .when(new_save, |label| label.text_color(rgb(0xffda94)))
                            .child(SharedString::from(title.to_owned())))
                        .children((!detail.is_empty() && (new_save || replay || compact)).then(|| div().truncate().text_xs()
                            .text_color(colors.muted_foreground)
                            .child(SharedString::from(detail.to_owned())))))
                    .children(matches!(control, MenuControl::ReplayRow { mismatch: true, .. }).then(|| {
                        div().flex_shrink_0().rounded_sm().px_2().py_1().text_xs()
                            .bg(rgba(0xffbd5820)).text_color(rgb(0xffd58e))
                            .child("Version mismatch")
                    }))
                    .children(clock.map(|seconds| div().flex().items_center().gap_2().text_sm()
                        .text_color(rgb(0xffda94))
                        .child(gpui_kit::component::Icon::default().path("icons/clock.svg").size(px(15.)))
                        .child(SharedString::from(match_clock(seconds)))))
                    .children((save_browser && !new_save && !compact).then(|| div().text_sm()
                        .text_color(colors.muted_foreground).child(SharedString::from(detail.to_owned()))))
                    .child(div().w(px(16.)).flex_shrink_0()
                        .children((*selected == Some(true)).then(|| gpui_kit::component::Icon::default()
                            .path("icons/check.svg").size(px(16.)))))
            } else if back {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(gpui_kit::component::Icon::default().path("icons/arrow-left.svg").size(px(18.)))
                    .child(SharedString::from(text.clone()))
            } else if radio_button && !map_filter {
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
                .role(if list_row {
                    gpui::accesskit::Role::ListBoxOption
                } else if radio_button {
                    gpui::accesskit::Role::RadioButton
                } else {
                    gpui::accesskit::Role::Button
                })
                .aria_label(match control {
                    MenuControl::ReplayRow { detail, mismatch, .. } => {
                        let mut label = text.clone();
                        if !detail.is_empty() { label.push_str(&format!(", {detail}")); }
                        if *mismatch { label.push_str(", Version mismatch"); }
                        label
                    }
                    MenuControl::SaveRow { detail, .. } if !detail.is_empty() => format!("{text}, {detail}"),
                    _ => text.clone(),
                })
                .when_some(*selected, |item, active| item.aria_selected(active))
                .flex()
                .items_center()
                .when(!list_row && !radio_button && !shell_command && !back, |d| d.justify_center())
                .when(back || shell_command, |d| d.justify_start().text_left())
                .px_4()
                .py_2()
                .min_h(if list_row || map_filter { px(34.) } else { px(40.) })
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
                .when(skirmish_action, |button| button.min_w(px(152.)))
                .when((file_browser || alert_dialog || report_button) && !self.classic && !list_row, |button| {
                    button.min_w(px(104.)).min_h(px(42.)).rounded_none()
                        .border_color(if destructive_cta { rgba(0xc8717199) } else { rgba(0x6287a7aa) })
                        .when(destructive_cta, |button| button.text_color(rgb(0xffb2aa)))
                })
                .when(gold_action, |button| {
                    button.bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(rgb(0xffda92), 0.),
                        gpui::linear_color_stop(rgb(0xdba553), 1.),
                    )).border_color(rgb(0xffdfa0)).text_color(rgb(0x101d2c))
                })
                .when(skirmish_action && !self.classic && !primary_cta, |button| {
                    button.bg(rgba(0x15293fe6)).border_color(rgba(0x6484a6bb))
                })
                .when(map_filter, |tab| {
                    tab.px(px(if f32::from(skirmish_viewport.width) < 920. { 6. } else { 12. }))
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
                            rgba(0x1c384fff)
                        } else {
                            rgba(0x0b152540)
                        })
                })
                .when(matches!(control, MenuControl::ReplayRow { .. }), |row| {
                    row.flex_shrink_0().min_h(px(54.))
                })
                .when(save_browser && list_row, |row| {
                    let new_save = matches!(control, MenuControl::SaveRow { new_save: true, .. });
                    row.flex_shrink_0().min_h(px(if new_save { 64. } else { 48. }))
                        .when(new_save, |row| row.border_1().border_l_2()
                            .border_color(rgba(0xd4ac6977))
                            .bg(if *selected == Some(true) { rgba(0x303139ff) } else { rgba(0x1b2230ff) }))
                })
                .when(shell_command, |button| {
                    button
                        .min_h(px(if button_short_name == "ButtonContinue" { 62. } else if compact { 44. } else { 52. }))
                        .flex_shrink_0()
                        .border_1()
                        .border_l_2()
                        .border_color(if lead { rgba(0xe6bd72ff) } else { rgba(0x506f8d4d) })
                        .text_left()
                        .text_color(if lead { rgb(0xffdfa0) } else { rgb(0xe5eff9) })
                        .bg(if lead { rgba(0x25364bff) } else { rgba(0x13263bc9) })
                })
                .when(pause_menu && !self.classic, |button| {
                    button.rounded_none()
                        .when(lead, |button| button.bg(gpui::linear_gradient(
                            180., gpui::linear_color_stop(rgb(0xffda92), 0.),
                            gpui::linear_color_stop(rgb(0xdba553), 1.),
                        )).border_color(rgb(0xffdfa0)).text_color(rgb(0x101d2c)))
                        .when(!lead, |button| button.bg(rgba(0x13263b80))
                            .border_color(rgba(0x6083a145)))
                        .when(destructive_cta, |button| button.text_color(rgb(0xffb4a8)))
                })
                .when(save_replay, |button| button
                    .px_3().py_1().min_h(px(32.)).flex_shrink_0()
                    .text_color(rgb(0xd5e6f5)).bg(rgb(0x162f48)).border_color(rgb(0x42617a)))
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
                let replay_row = replay_scroll.is_some() && matches!(control, MenuControl::ReplayRow { .. });
                action
                    .tab_index(index as isize)
                    .cursor_pointer()
                    .when(button_art.is_none(), |button| {
                        button
                            .focus(|style| style.bg(colors.accent).text_color(rgb(0xffffff)).border_color(rgb(0xf5f8ff)))
                            .hover(|style| {
                                if gold_action || (modern_pause && lead) {
                                    style.bg(rgb(0xffdf9e)).text_color(rgb(0x101d2c)).border_color(rgb(0xffebc5))
                                } else if destructive_cta {
                                    style.bg(rgba(0x521d24ee)).border_color(rgba(0xe06c75ff))
                                } else if primary_cta {
                                    style.bg(rgba(0x1e4a7aee)).text_color(rgb(0xffffff)).border_color(rgba(0xf2cd85ff))
                                } else {
                                    style.bg(colors.accent).border_color(colors.primary)
                                }
                            })
                            .active(|style| style.bg(rgba(0x1a3f66ff)).text_color(rgb(0xffffff)))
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
                    .on_mouse_up(
                        gpui::MouseButton::Right,
                        cx.listener(move |view, _, _, cx| {
                            if let Some(action) = &alternate {
                                activate(cx, revision, action.clone(), view.text_edits(cx));
                            }
                        }),
                    )
                    .on_click(cx.listener(move |view, click: &gpui::ClickEvent, window, cx| {
                        if replay_row {
                            view.focus.focus(window, cx);
                            if (click.click_count() >= 2 || matches!(click, gpui::ClickEvent::Keyboard(_)))
                                && let Some(load) = replay::selected_load(&view.frame.screen.controls, Some(&event))
                            {
                                activate(cx, revision, load, Vec::new());
                                return;
                            }
                        }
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
        // In-game settings hide the control bar. The tactical viewport stops
        // at its top edge, so continue the full pause backdrop behind settings.
        let backdrop = if (loading_screen || ((pause_menu || alert_dialog || options.is_some()) && !self.classic))
            && self.shell_backdrop_ready
            && let Some(path) = self.frame.screen.shell_backdrop.as_deref() {
            shell_style::StageBackdrop::Image(path)
        } else if loading_screen {
            // During synchronous startup Metal still holds the previous WND scene.
            shell_style::StageBackdrop::Solid
        } else if self.live_3d_backdrop {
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
            pane.child(options_style::render(options, self.options_area, guide, navigation, search.map(|s| s.into_any_element()), backdrop, &colors, |index| {
                let control = self.frame.screen.controls.get(index)?;
                let element = render_row(tab_index, MenuRow::Control(control));
                tab_index += 1;
                Some(element)
            }))
            .into_any_element()
        } else if let Some(score) = score {
            let mut content = Vec::new();
            let mut actions = Vec::new();
            let mut save_replay = None;
            for (index, control) in self.frame.screen.controls.iter().enumerate() {
                let element = render_row(index, MenuRow::Control(control));
                if !self.classic && matches!(control, MenuControl::Action {
                    action: MenuAction::Press(name), ..
                } if name.ends_with(":ButtonSaveReplay")) {
                    save_replay = Some(element);
                } else if matches!(control, MenuControl::Action { .. }) {
                    actions.push(element);
                } else {
                    content.push(element);
                }
            }
            let footer = div().flex().items_center().gap_3();
            if !self.classic {
                let viewport = window.viewport_size();
                let width = (viewport.width - px(if compact { 24. } else { 64. })).min(px(1120.));
                let height = viewport.height - px(32.);
                let footer = footer.p_4().flex_shrink_0().border_t_1().border_color(rgb(0x36516c))
                    .when(actions.len() > 1, |row| row.justify_between())
                    .when(actions.len() <= 1, |row| row.justify_end())
                    .children(actions);
                return div().relative().size_full().bg(rgb(0x07121f))
                    .children(score.backdrop_art().map(|path| {
                        img(path).absolute().inset_0().size_full().object_fit(ObjectFit::Cover)
                    }))
                    .child(div().relative().size_full().bg(rgba(0x040c19aa))
                        .flex().items_center().justify_center()
                        .child(pane.relative().w(width).max_h(height).gap_0().overflow_hidden()
                            .bg(rgba(0x091829f5)).border_1().border_t_2().border_color(rgb(0x526f8a))
                            .shadow_lg().child(score.heading(save_replay)).children(content).child(footer)))
                    .into_any_element();
            }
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
            pane.child(skirmish::render(
                &self.frame.screen,
                backdrop,
                &colors,
                (skirmish_viewport.width.into(), skirmish_viewport.height.into()),
                capacity,
                render_row,
            ))
            .into_any_element()
        } else if loading_screen {
            let mut body = Vec::new();
            let mut progress = Vec::new();
            for (index, row) in self.frame.screen.rows().into_iter().enumerate() {
                if matches!(&row, MenuRow::Control(MenuControl::LoadingBriefing(info))
                    if info.battlefield.is_empty() && info.slots.is_empty() && info.map.image.is_none() && info.map.positions.is_empty()
                        && info.commanders.iter().all(|c| c == &LoadPersona::default())) {
                    continue;
                }
                let is_progress = matches!(&row, MenuRow::Control(MenuControl::Progress { .. }));
                let el = render_row(index, row);
                if is_progress { progress.push(el); } else { body.push(el); }
            }
            let shell = matches!(self.frame.screen.layout.as_str(), "shellgameloadscreen.wnd" | "legalpage.wnd");
            let logo = self.frame.screen.shell_logo.as_deref()
                .filter(|_| matches!(backdrop, shell_style::StageBackdrop::Solid));
            pane.child(shell_style::stage(backdrop, &colors).bg(rgb(0x081524)).child(
                div().relative().size_full().flex().flex_col().items_center().justify_end()
                    .children(logo.map(|path| {
                        div().flex_1().min_h(px(0.)).w_full().flex().items_center().justify_center()
                            .overflow_hidden().child(img(path).w(px(if compact { 300. } else { 394. }))
                                .max_w_full().h(px(142.)).max_h_full().object_fit(ObjectFit::Contain))
                    }))
                    .p(px(if compact { 18. } else { 36. }))
                    .child(div().w(px(660.)).max_w_full().max_h_full().flex().flex_col()
                        .gap_3().bg(rgba(0x081524f5)).border_1().border_color(rgb(0x42627d))
                        .p(px(if compact { 16. } else { 22. })).shadow_lg()
                        .when(shell && self.frame.screen.controls.iter().any(|control|
                            matches!(control, MenuControl::LoadingBriefing(info) if !info.battlefield.is_empty())),
                            |card| card.child(div().text_xs().font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffd68c)).child("LOADING REPLAY")))
                        .when(!shell, |card| card.child(div().text_xs().font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffd68c)).child(if self.frame.screen.layout == "multiplayerloadscreen.wnd" {
                                "LOADING BATTLEFIELD"
                            } else { "DEPLOYING MISSION" })))
                        .when(!body.is_empty(), |card| card.child(
                            div().min_h(px(0.)).flex().flex_col().gap_2()
                                .overflow_y_scrollbar().id("loading-briefing").children(body)))
                        .children(progress))
            )).into_any_element()
        } else if alert_dialog {
            let mut index = 0;
            let [body_items, dismiss, action_items] = self.frame.screen.alert_rows(self.classic)
                .map(|rows| rows.into_iter().map(|row| {
                    let element = render_row(index, row);
                    index += 1;
                    element
                }).collect::<Vec<_>>());
            pane.child(
                shell_style::stage(backdrop, &colors).child(
                    div()
                        .relative()
                        .size_full()
                        .bg(rgba(0x040912aa))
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
                                .border_color(rgba(0x6287a7bb))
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
                                        .p_3()
                                        .bg(rgba(0x0b172bea))
                                        .border_t_1()
                                        .border_color(rgba(0x6287a766))
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_end()
                                        .gap_2()
                                        .children(dismiss)
                                        .children((!self.classic && !action_items.is_empty()).then(|| div().flex_1()))
                                        .children(action_items),
                                ),
                        ),
                ),
            )
            .into_any_element()
        } else if pause_menu {
            let mut items = Vec::new();
            let mut rows = self.frame.screen.rows();
            let mut separated = false;
            if !self.classic {
                rows.sort_by_key(|row| match row {
                    MenuRow::Control(MenuControl::Action { action: MenuAction::Press(name), .. })
                        if name.ends_with(":ButtonReturn") => 0,
                    MenuRow::Control(MenuControl::Action { action: MenuAction::Press(name), .. })
                        if name.ends_with(":ButtonRestart") => 2,
                    MenuRow::Control(MenuControl::Action { action: MenuAction::Press(name), .. })
                        if name.ends_with(":ButtonExit") => 3,
                    _ => 1,
                });
            }
            for (index, row) in rows.into_iter().enumerate() {
                if !self.classic && !separated && matches!(&row,
                    MenuRow::Control(MenuControl::Action { action: MenuAction::Press(name), .. })
                    if name.ends_with(":ButtonRestart") || name.ends_with(":ButtonExit"))
                {
                    separated = true;
                    items.push(div().flex_shrink_0().my_1().h(px(1.)).bg(rgba(0x6287a760)).into_any_element());
                }
                items.push(render_row(index, row));
            }
            pane.child(
                shell_style::stage(backdrop, &colors).child(
                    div()
                        .relative()
                        .size_full()
                        .bg(rgba(0x04091299))
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_6()
                        .child(
                            div()
                                .w(px(384.))
                                .max_w_full()
                                .max_h_full()
                                .overflow_hidden()
                                .border_1()
                                .border_t_2()
                                .border_color(rgba(0x6287a7cc))
                                .bg(rgba(0x081324fa))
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
                                        .border_color(rgba(0x6287a788))
                                        .child(
                                            div()
                                                .flex().items_center().gap_2()
                                                .children((!self.classic).then(|| gpui_kit::component::Icon::default()
                                                    .path("icons/pause.svg").size(px(18.))))
                                                .text_base()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgba(0xe0b86cff))
                                                .child("GAME PAUSED"),
                                        )
                                        .children(self.frame.screen.elapsed_seconds.filter(|_| !self.classic).map(|seconds| {
                                            div().flex().items_center().gap_2().text_sm()
                                                .text_color(colors.muted_foreground)
                                                .child(gpui_kit::component::Icon::default().path("icons/clock.svg").size(px(15.)))
                                                .child(SharedString::from(match_clock(seconds)))
                                        })),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h(px(0.))
                                        .p_3()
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
            let logo = self.frame.screen.shell_logo.as_deref();
            if self.classic {
                shell_style::render(controls, backdrop, logo, &colors).into_any_element()
            } else {
                shell_style::command_rail(controls, backdrop, logo, &colors, compact).into_any_element()
            }
        } else {
            // Structured Generals command frame for Replay, Challenge, Save/Load, and Map Select screens.
            let mut header_title: Option<SharedString> = None;
            let mut content_items = Vec::new();
            let mut footer_actions = Vec::new();
            let mut back_actions = Vec::new();
            let mut file_count = 0usize;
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
                if matches!(&row, MenuRow::Control(MenuControl::Action { action: MenuAction::Select { .. }, .. }
                    | MenuControl::ReplayRow { .. }
                    | MenuControl::SaveRow { new_save: false, .. })) {
                    file_count += 1;
                }
                let is_back = (file_browser || challenge) && matches!(&row,
                    MenuRow::Control(MenuControl::Action { action: MenuAction::Press(name), .. })
                    if name.ends_with("Back") || name.ends_with("Cancel"));
                if naming_save && matches!(&row, MenuRow::Control(MenuControl::Text(_))) {
                    content_items.push(div().text_sm().font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.muted_foreground).child("Save name").into_any_element());
                }
                let el = render_row(index, row);
                if is_back {
                    back_actions.push(el);
                } else if is_footer_button {
                    footer_actions.push(el);
                } else {
                    content_items.push(el);
                }
            }
            if replay_scroll.is_some() && file_count == 0 && !back_actions.is_empty() {
                footer_actions.clear();
                content_items.push(replay::empty(&colors));
            }
            let border = rgba(0x6287a7a0);
            if challenge && header_title.is_none() {
                header_title = Some("Generals’ Challenge".into());
            }
            let library = file_browser && (file_count > 0 || self.frame.screen.controls.iter()
                .any(|control| matches!(control, MenuControl::SaveRow { .. })));
            let replay = self.frame.screen.layout.contains("replay");
            let naming_replay = file_browser && self.frame.screen.layout == "popupreplay.wnd";
            if save_browser && library && header_title.as_deref().is_some_and(|t| t.eq_ignore_ascii_case("Select Game")) {
                header_title = Some(if self.frame.screen.elapsed_seconds.is_some() { "SAVE / LOAD" } else { "LOAD GAME" }.into());
            } else if naming_save && header_title.as_deref().is_some_and(|t| t.eq_ignore_ascii_case("Enter game description")) {
                header_title = Some("SAVE GAME".into());
            }
            pane.child(
                shell_style::stage(backdrop, &colors).child(
                    div()
                        .relative()
                        .size_full()
                        .flex()
                        .justify_center()
                        .items_center()
                        .when(file_browser || challenge, |d| d.bg(rgba(0x04091299)))
                        .px(px(24.))
                        .py(px(28.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .w(px(if file_browser && !library { 500. } else if save_browser || naming_replay { 680. } else { 820. }))
                                .when(challenge, |d| d.w(px(1020.)).h(px(if compact { 498. } else { 572. })))
                                .when(library && save_browser, |d| d.h(px((235. + 56. * file_count as f32).min(540.))))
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
                                        .gap_3()
                                        .children(file_browser.then(|| gpui_kit::component::Icon::default()
                                            .path(if replay { "icons/play.svg" } else if naming_save { "icons/save.svg" } else { "icons/folder-open.svg" })
                                            .size(px(20.)).text_color(rgb(0xeac37c))))
                                        .child(
                                            div()
                                                .flex_1()
                                                .text_xl()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(colors.foreground)
                                                .child(title),
                                        )
                                        .children(self.frame.screen.elapsed_seconds.filter(|_| naming_save).map(|seconds|
                                            div().flex().items_center().gap_2().text_sm().text_color(colors.muted_foreground)
                                                .child(gpui_kit::component::Icon::default().path("icons/clock.svg").size(px(15.)))
                                                .child(SharedString::from(match_clock(seconds)))))
                                        .children(library.then(|| div().text_sm().text_color(colors.muted_foreground)
                                            .child(SharedString::from(format!("{} {}", file_count,
                                                if file_count == 1 { "file" } else { "files" })))))
                                }))
                                .child({
                                    let body = div()
                                        .when(!replay || self.classic, |d| d.flex_1())
                                        .when(replay && !self.classic, |d| d.max_h(px(398.)))
                                        .min_h(px(0.))
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .p_4()
                                        .children(content_items);
                                    let id = SharedString::from(format!("menu-screen-body/{}", self.frame.screen.layout));
                                    if let Some(scroll) = replay_scroll.as_ref().or_else(|| roster.as_ref().map(|r| &r.body)) {
                                        body.relative().vertical_scrollbar(scroll).id(id)
                                            .track_scroll(scroll).overflow_y_scroll().into_any_element()
                                    } else {
                                        body.overflow_y_scrollbar().id(id).into_any_element()
                                    }
                                })
                                .children((!footer_actions.is_empty() || !back_actions.is_empty()).then(|| {
                                    div()
                                        .flex_shrink_0()
                                        .p_3()
                                        .when(replay && !self.classic, |d| d.p_4())
                                        .bg(rgba(0x0a1527eb))
                                        .border_t_1()
                                        .border_color(border)
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_end()
                                        .gap_2()
                                        .children(back_actions)
                                        .children((file_browser || challenge).then(|| div().flex_1()))
                                        .children(footer_actions)
                                })),
                        ),
                ),
            )
            .into_any_element()
        }
    }
}

fn has_bio_detail(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty() && !["Unknown", "Not Applicable", "N/A"].iter()
        .any(|placeholder| value.eq_ignore_ascii_case(placeholder))
}

fn render_loading_map(map: &MapPreview, compact: bool) -> Option<gpui::AnyElement> {
    if (map.image.is_none() && map.positions.is_empty()) || map.width == 0 || map.height == 0 {
        return None;
    }
    let edge = if compact { 112. } else { 156. };
    let scale = edge / map.width.max(map.height) as f32;
    Some(div().relative().flex_shrink_0()
        .w(px(map.width as f32 * scale)).h(px(map.height as f32 * scale))
        .bg(rgb(0x0d2032)).border_1().border_color(rgb(0x54748c))
        .children(map.image.as_deref().map(|path| {
            img(path).absolute().inset_0().size_full().object_fit(ObjectFit::Fill)
        }))
        .children(map.positions.iter().map(|pin| {
            let diameter = if pin.occupied { if compact { 16. } else { 20. } } else { 8. };
            div().absolute()
                .left(gpui::relative(f32::from(pin.x_thousandths) / 1000.))
                .top(gpui::relative(f32::from(pin.y_thousandths) / 1000.))
                .ml(px(-diameter / 2.)).mt(px(-diameter / 2.)).size(px(diameter))
                .flex().items_center().justify_center().rounded_full()
                .bg(if pin.occupied { rgb(0xffd68c) } else { rgb(0x102338) })
                .border_1().border_color(if pin.occupied { rgb(0x101923) } else { rgb(0xc0dbed) })
                .text_color(rgb(0x101923)).font_weight(FontWeight::BOLD).text_xs()
                .shadow_sm().child(pin.text.clone())
        })).into_any_element())
}

fn render_briefing(info: &LoadingBriefing, colors: &ColorTokens, compact: bool) -> gpui::AnyElement {
    if !info.battlefield.is_empty() {
        // Offline map admission is synchronous. The network transfer bar
        // would stay at zero for the entire briefing.
        let general = &info.commanders[0];
        let features: Vec<_> = general.strategy.lines().map(str::trim)
            .filter(|s| !s.is_empty()).map(str::to_owned).collect();
        return div().flex().flex_col().w_full().gap_4()
            .child(div().flex().items_center().gap_5().w_full()
                .children(render_loading_map(&info.map, compact))
                .child(div().flex().flex_col().min_w(px(0.)).flex_1().gap_2()
                    .child(div().text_xl().font_weight(FontWeight::BOLD)
                        .text_color(colors.foreground).truncate().child(info.battlefield.clone()))
                    .children(info.slots.values().filter(|slot| !slot.name.is_empty()).map(|slot| {
                        let mut side = slot.side.clone();
                        if !slot.team.is_empty() && !slot.team.eq_ignore_ascii_case("none") {
                            if !side.is_empty() { side.push_str("  ·  "); }
                            side.push_str(&slot.team);
                        }
                        div().flex().items_center().justify_between().gap_2().w_full()
                            .border_t_1().border_color(rgb(0x284057)).pt_2().text_sm()
                            .child(div().min_w(px(0.)).truncate().text_color(colors.foreground).child(slot.name.clone()))
                            .child(div().truncate().text_color(rgb(0xb2c9df)).child(side))
                    }))))
            .when(!features.is_empty(), |card| card.child(
                div().flex().items_center().gap_3().pt_3().border_t_1().border_color(rgb(0x284057))
                    .children(general.portrait.path.clone().map(|path| {
                        img(path).size(px(46.)).flex_shrink_0().object_fit(ObjectFit::Contain)
                    }))
                    .child(div().flex().flex_col().flex_1().min_w(px(0.)).gap_1()
                        .child(div().text_xs().font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffd68c)).child(general.name.clone()))
                        .child(div().w_full().flex().flex_wrap().gap_x_3().gap_y_1()
                            .text_sm().text_color(rgb(0xb2c9df))
                            .children(features.into_iter().map(|feature| div().child(feature)))))))
            .into_any_element();
    }
    let portraits = info.commanders.iter().filter(|p| **p != LoadPersona::default());
    let height = if compact { 56. } else { 78. };
    div().flex().flex_col().gap_3().w_full().flex_shrink_0()
        .child(div().flex().w_full().gap_3().items_center()
            .children(portraits.map(|general| {
                div().flex().flex_1().min_w(px(0.)).items_center().gap_3()
                    .children(general.portrait.path.clone().map(|path| {
                        img(path).size(px(height)).object_fit(ObjectFit::Cover).flex_shrink_0()
                    }))
                    .child(div().flex().flex_1().min_w(px(0.)).flex_col().gap_1()
                        .child(div().text_base().font_weight(FontWeight::BOLD)
                            .text_color(colors.foreground).child(general.name.clone()))
                        .when(has_bio_detail(&general.rank), |d| d.child(div().text_xs()
                            .text_color(colors.muted_foreground).child(general.rank.clone())))
                        .child(div().text_sm().text_color(rgb(0xffd68c)).child(general.strategy.clone())))
            }))
            .children(render_loading_map(&info.map, compact)))
        .children(info.slots.values().map(|slot| {
            let label = [&slot.name, &slot.side, &slot.team].into_iter()
                .filter(|s| !s.is_empty()).map(String::as_str).collect::<Vec<_>>().join("  ·  ");
            if let Some(percent) = slot.percent {
                render_progress(&label, percent, colors)
            } else {
                div().text_sm().text_color(colors.muted_foreground).child(label).into_any_element()
            }
        }))
        .into_any_element()
}

fn roster_columns(width: f32) -> u16 {
    if width >= 884. { 3 } else if width >= 580. { 2 } else { 1 }
}

#[derive(Clone)]
struct RosterKeys {
    columns: u16,
    handles: Vec<Option<FocusHandle>>,
    grid: gpui::ScrollHandle,
    body: gpui::ScrollHandle,
}

fn roster_target(key: &str, current: Option<usize>, cols: usize, len: usize, enabled: impl Fn(usize) -> bool) -> Option<usize> {
    match key {
        "home" => (0..len).find(|&i| enabled(i)),
        "end" => (0..len).rev().find(|&i| enabled(i)),
        "right" | "down" if current.is_none() => (0..len).find(|&i| enabled(i)),
        "left" | "up" if current.is_none() => (0..len).rev().find(|&i| enabled(i)),
        "left" | "up" | "right" | "down" => {
            let i = current?;
            match key {
                "left" => (i / cols * cols..i).rev().find(|&j| enabled(j)),
                "right" => (i + 1..len.min((i / cols + 1) * cols)).find(|&j| enabled(j)),
                "up" => (0..i).rev().skip(cols - 1).step_by(cols).find(|&j| enabled(j)),
                _ => (i + cols..len).step_by(cols).find(|&j| enabled(j)),
            }
        }
        _ => None,
    }
}

impl RosterKeys {
    fn navigate(&self, key: &str, root: &FocusHandle, window: &mut Window, cx: &mut Context<MenuView>) -> bool {
        let current = self.handles.iter().position(|h| h.as_ref().is_some_and(|h| h.is_focused(window)));
        if current.is_none() && !root.is_focused(window) {
            return false;
        }
        let Some(i) = roster_target(key, current, self.columns.into(), self.handles.len(),
            |i| self.handles[i].is_some()) else { return false };
        self.handles[i].as_ref().unwrap().focus(window, cx);
        if let Some(tile) = self.grid.bounds_for_item(i) {
            let bounds = self.body.bounds();
            let mut offset = self.body.offset();
            offset.y += (bounds.top() - tile.top()).max(px(0.)) + (bounds.bottom() - tile.bottom()).min(px(0.));
            self.body.set_offset(offset);
        }
        cx.notify();
        true
    }
}

fn render_challenge_roster(
    cards: &[ChallengeCard],
    revision: u64,
    roster: &RosterKeys,
    compact: bool,
    cx: &mut Context<MenuView>,
) -> gpui::AnyElement {
    let height = if compact { 100. } else { 120. };
    div()
        .grid()
        .grid_cols(roster.columns)
        .id("challenge-grid")
        .track_scroll(&roster.grid)
        .gap_3()
        .w_full()
        .flex_shrink_0()
        .children(cards.iter().enumerate().map(|(i, card)| {
            let event = MenuAction::Press(card.name.clone());
            let details = [card.branch.as_str(), card.rank.as_str()].into_iter()
                .filter(|s| has_bio_detail(s))
                .collect::<Vec<_>>();
            let portrait = div()
                .relative()
                .h_full()
                .w(px(if compact { 78. } else { 92. }))
                .flex_shrink_0()
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x102237))
                .children(card.image.as_ref().map(|path| {
                    img(path.clone()).size_full().object_fit(ObjectFit::Cover)
                }))
                .children(card.image.is_none().then(|| {
                    div().text_xl().font_weight(FontWeight::BOLD).text_color(rgb(0xb2ccdf))
                        .child(card.title.split_whitespace().filter_map(|s| s.chars().next()).take(3).collect::<String>())
                }))
                .children(card.selected.then(|| {
                    div().absolute().bottom_0().right_0().size(px(24.))
                        .flex().items_center().justify_center()
                        .bg(rgb(0xffd68c)).text_color(rgb(0x112238))
                        .child(gpui_kit::component::Icon::default().path("icons/check.svg").size(px(16.)))
                }));
            let tile = div()
                .id(event.element_id())
                .role(gpui::accesskit::Role::RadioButton)
                .aria_label([card.title.as_str(), card.strategy.as_str()].into_iter().chain(details.iter().copied()).collect::<Vec<_>>().join(", "))
                .aria_selected(card.selected)
                .min_w(px(0.))
                .h(px(height))
                .border_1()
                .border_color(if card.selected { rgb(0xf8ca7c) } else { rgb(0x35516c) })
                .bg(if card.selected { rgb(0x23364c) } else { rgb(0x0e1e31) })
                .flex()
                .items_center()
                .child(portrait)
                .child(div()
                    .flex().flex_col().flex_1().min_w(px(0.)).px_3().gap_1()
                    .child(div().truncate().text_xs().font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0xffd68c)).child(card.strategy.clone()))
                    .child(div().truncate().text_base().font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xf2f6fc)).child(card.title.clone()))
                    .children(details.into_iter().map(|text| div().truncate().text_xs()
                        .text_color(rgb(0xb1c6dd)).child(text.to_owned()))));
            if let Some(handle) = &roster.handles[i] {
                let name = card.name.clone();
                tile.track_focus(handle).tab_index(i as isize)
                    .cursor_pointer()
                    .focus_visible(|s| s.border_color(rgb(0xffffff)))
                    .hover(|s| s.border_color(rgb(0xffdc99)).bg(rgb(0x203b56)))
                    .active(|s| s.bg(rgb(0x2a465d)))
                    .on_hover(cx.listener(move |_, over: &bool, _, cx| {
                        activate(cx, revision, MenuAction::ChallengeHover {
                            name: name.clone(), entering: *over,
                        }, Vec::new());
                    }))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        activate(cx, revision, event.clone(), view.text_edits(cx));
                    }))
                    .into_any_element()
            } else {
                tile.opacity(0.5).into_any_element()
            }
        }))
        .into_any_element()
}

#[cfg(test)]
fn save_map_label(map: &str) -> String {
    save_map_label_with_text(map, |_| String::new())
}

pub(crate) fn save_map_label_with_text(map: &str, fetch: impl Fn(&str) -> String) -> String {
    let file = map.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    // Campaign.ini uses MD_USA01 .. MD_CHI05. Keep custom map names
    // intact, even if their prefixes look like retail campaign identifiers.
    let id = stem.to_ascii_uppercase();
    if let [b'M', b'D', b'_', _, _, _, b'0', mission @ b'1'..=b'5'] = id.as_bytes()
        && let Some(side) = match &id.as_bytes()[3..6] {
            b"USA" => Some("USA"),
            b"GLA" => Some("GLA"),
            b"CHI" => Some("China"),
            _ => None,
        }
    {
        // Some retail titles have the location on the first line and
        // the quoted operation name on the second. Cards have one line.
        // The shipped CSF uses several generations of mission identifiers.
        // Preserve a map-local title override before trying the retail alias.
        // GLA01 has two conflicting unused Intro_Title strings, so retain its
        // numbered fallback unless the map provides a title.
        let alias = match id.as_str() {
            "MD_USA02" => Some("MAP:USAX02MissionStart"),
            "MD_USA03" => Some("MAP:USA03xOpenAlt"),
            "MD_USA04" => Some("MAP:MD-USA04_LOCALE"),
            "MD_USA05" => Some("MAP:MD_USA06Open"),
            "MD_GLA02" => Some("MDGLA02:TITLE"),
            "MD_GLA03" => Some("MDGLA03:Title-01"),
            "MD_GLA05" => Some("MD_GLA05-MilitaryBriefing:String_30"),
            "MD_CHI01" => Some("MAP:CHI01xOpen"),
            "MD_CHI02" => Some("MAP:CHI02xOpen"),
            "MD_CHI03" => Some("MAP:MD_CHI03-Title-01"),
            "MD_CHI04" => Some("MAP:MD_CHI04Open"),
            "MD_CHI05" => Some("MAP:MD-CHI05_LOCALE"),
            _ => None,
        };
        let primary = format!("MAP:{id}Title");
        for key in std::iter::once(primary.as_str()).chain(alias) {
            let title = fetch(key);
            if !title.trim_start().starts_with("MISSING:") && !title.trim().eq_ignore_ascii_case(key)
                && let Some(name) = title.lines().rev().map(str::trim).find(|line| !line.is_empty())
            {
                return name.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')).unwrap_or(name).to_owned();
            }
        }
        let campaign = fetch(&format!("CAMPAIGN:{side}"));
        let label = campaign.trim();
        let label = if label.is_empty() || label.starts_with("MISSING:") { side } else { label };
        return format!("{label} · Mission {}", mission - b'0');
    }
    stem.split_whitespace().map(|word| {
        let mut chars = word.chars();
        chars.next().unwrap().to_uppercase().chain(chars).collect::<String>()
    }).collect::<Vec<_>>().join(" ")
}

pub(crate) fn match_clock(seconds: u32) -> String {
    let hours = seconds / 3600;
    let minutes = seconds / 60 % 60;
    let seconds = seconds % 60;
    if hours == 0 {
        format!("{minutes:02}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}

pub(crate) fn render_progress(label: &str, percent: u8, colors: &ColorTokens) -> gpui::AnyElement {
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
                        .text_color(rgb(0xffd18b))
                        .child(SharedString::from(format!("{clamped}%"))),
                ),
        )
        .child(
            div()
                .h(px(10.))
                .w_full()
                .overflow_hidden()
                .rounded_sm()
                .border_1()
                .border_color(rgba(0x6287a799))
                .bg(rgba(0x0b1628ff))
                .p(px(2.))
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(f32::from(clamped) / 100.0))
                        .rounded_sm()
                        .bg(gpui::linear_gradient(
                            180., gpui::linear_color_stop(rgb(0xffda92), 0.),
                            gpui::linear_color_stop(rgb(0xdba553), 1.),
                        )),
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
    height: f32,
    cx: &mut Context<MenuView>,
) -> gpui::AnyElement {
    let cell = |column: usize| {
        div()
            .min_w(px(0.))
            .flex_basis(px(0.))
            .flex_grow([1.28, 0.86, 1.55, 0.61][column])
    };
    let row = || div().flex().flex_shrink_0().items_center().gap_2().px_2().py_1();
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
                        .child(SharedString::from(
                            label.unwrap_or_default().to_uppercase(),
                        ))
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

fn render_map_preview(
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
        .children(preview.positions.iter().enumerate().map(|(index, position)| {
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
        }));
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

fn render_credits(
    lines: &[CreditLine],
    revision: u64,
    colors: &ColorTokens,
    logo: Option<&std::path::Path>,
) -> gpui::AnyElement {
    use gpui_kit::{linear_color_stop, linear_gradient};
    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(linear_gradient(
            145.,
            linear_color_stop(rgb(0x0c2036), 0.),
            linear_color_stop(rgb(0x030812), 0.85),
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
                        row.text_base().line_height(px(19.)).font_weight(FontWeight::SEMIBOLD)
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
                .bg(rgb(0x0a1527))
                .border_t_1()
                .border_color(rgba(0x6287a7a0))
                .child(
                    div()
                        .id(MenuAction::DismissCredits.element_id())
                        .tab_index(0)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_4()
                        .h(px(44.))
                        .aria_label("Back")
                        .border_1()
                        .border_color(rgba(0x6287a7a0))
                        .bg(rgba(0x0e1b2eee))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.foreground)
                        .focus(|style| {
                            style.bg(colors.accent).border_color(colors.primary)
                        })
                        .hover(|style| {
                            style.bg(colors.accent).border_color(colors.primary)
                        })
                        .child(gpui_kit::component::Icon::default()
                            .path("icons/arrow-left.svg").size(px(18.)))
                        .child("BACK")
                        .on_click(move |_, _, cx| {
                            activate(cx, revision, MenuAction::DismissCredits, Vec::new())
                        }),
                )
                .children(logo.map(|path| {
                    img(path).w(px(160.)).h(px(44.)).object_fit(ObjectFit::Contain)
                })),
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
        if enabled { "Choose…" } else { "Unavailable" }
    } else {
        &choices.current_text
    };
    let has_badges = choices.items.iter().any(|item| item.icon.is_some());
    let has_swatches = choices.items.iter().any(|item| item.swatch_rgb.is_some());
    let reserve_marker = has_badges || has_swatches;
    let trigger = Button::new(SharedString::from(choices.name.clone()))
        .ghost()
        .with_size(Size::Small)
        .when(roster, |button| button.compact().min_h(px(30.)))
        .disabled(!enabled)
        .dropdown_caret(enabled)
        .tab_stop(enabled)
        .aria_expanded(is_open)
        .accessibility_label(label.to_owned())
        .when(label.chars().count() > 16, |button| button.tooltip(label.to_owned()))
        .tab_index(index as isize)
        .w_full()
        .when(!roster, |button| button.min_h(px(36.)))
        .rounded_sm()
        .border_1()
        .border_color(if is_open {
            colors.primary
        } else if enabled {
            rgba(0x547799cc).into()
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
        .child(choice_label(label, current, reserve_marker && (!roster || enabled)));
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
                let handles: Vec<_> = items.iter().enumerate().map(|(row, _)| {
                    window.use_keyed_state((list_id.clone(), row), cx, |_, cx| cx.focus_handle())
                        .read(cx).clone()
                }).collect();
                let rows: Vec<_> = items.iter().enumerate()
                    .filter(|(_, item)| item.enabled)
                    .map(|(row, _)| (row, handles[row].clone()))
                    .collect();
                // Only move focus on opening. Preserve the highlighted row on redraw.
                let popup = cx.entity().downgrade();
                let scroll = window.use_keyed_state(list_id.clone(), cx, |window, _| {
                    let scroll = gpui::ScrollHandle::default();
                    if let Some((row, handle)) = rows.iter()
                        .find(|(row, _)| Some(*row) == selected).or_else(|| rows.first())
                    {
                        scroll.scroll_to_item(*row);
                        let handle = handle.clone();
                        window.on_next_frame(move |window, cx| {
                            if popup.upgrade().is_some_and(|popup| popup.read(cx).is_open()) {
                                handle.focus(window, cx);
                            }
                        });
                    }
                    scroll
                }).read(cx).clone();
                let key_scroll = scroll.clone();
                // Outer non-scrolling wrapper holds border/bg/shadow so borders never scroll off.
                div()
                    .relative()
                    .w(px(width))
                    .max_w(window.viewport_size().width - px(16.))
                    .max_h(px(268.).min(window.viewport_size().height - px(24.)))
                    .on_key_down(move |event, window, cx| {
                        let current = rows.iter().position(|(_, handle)| handle.is_focused(window));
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
                    .rounded_sm()
                    .border_1()
                    .border_color(rgba(0x6691b7ff))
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
                                Button::new(event.element_id())
                                    .ghost()
                                    .with_size(Size::Small)
                                    .track_focus(&handles[row])
                                    .tab_stop(item.enabled)
                                    .accessibility_label(item.text.clone())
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
fn game_speed_label(rate: i32) -> String {
    match rate {
        15 => "Slow (0.5×)".into(),
        30 => "Normal (1×)".into(),
        45 => "Fast (1.5×)".into(),
        60 => "Very Fast (2×)".into(),
        61.. => "Unlimited".into(),
        _ => format!("{:.2}×", rate as f64 / 30.),
    }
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
    let metal = |top, bottom| linear_gradient(
        180.,
        linear_color_stop(rgba(top), 0.),
        linear_color_stop(rgba(bottom), 1.),
    );
    let track = div()
        .id(SharedString::from(format!("{name}/track")))
        .role(gpui::accesskit::Role::Slider)
        .aria_label(slider.text.clone())
        .when(game_speed, |track| track.aria_value(game_speed_label(display_value)))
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
                .on_key_down(cx.listener(move |view, key: &gpui::KeyDownEvent, window, cx| {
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
                    }.clamp(min, max);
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
                        .bg(if major { rgba(0x85a2baa0) } else { rgba(0x70899e77) })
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
                                    div().w(px(2.)).h(px(10.)).bg(rgb(0x745020))
                                        .border_r_1().border_color(rgb(0xffde9b))
                                })),
                        ),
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
                            let name = name.clone();
                            window.on_mouse_event(
                                move |event: &gpui::MouseUpEvent, phase, _, cx| {
                                    if phase.bubble() && event.button == gpui::MouseButton::Left {
                                        let _ = up_owner.update(cx, |view, cx| {
                                            if view.dragging_slider.as_ref().is_some_and(|(n, _)| n == &name) {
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
                    gpui_kit::component::Icon::default().path(path).size(px(16.)).text_color(accent)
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
                        .text_color(if enabled { accent } else { colors.muted_foreground })
                        .child(SharedString::from(value)),
                ),
        )
        .child(div().flex().items_center().when(!enabled, |d| d.opacity(0.45)).child(track))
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
        theme.muted_foreground = rgb(0xb0c2d7).into();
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
    gpui::application().with_assets(gpui_kit::assets::AllAssets).run(move |app: &mut App| {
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
                        classic: classic_style(),
                        options_area: options_style::OptionsArea::Display,
                        options_search: None,
                        frame: initial,
                        last_presented: None,
                        open_picker: None,
                        gallery: Default::default(),
                        map_capacity: None,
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
                                if model.replaces_controls(&frame.screen) {
                                    if model.current_layout() != frame.screen.layout {
                                        model.options_search = None;
                                        model.options_area = options_style::OptionsArea::Display;
                                        model.gallery = Default::default();
                                    }
                                    model.gallery.reset_overlay();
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

    #[test]
    fn save_map_labels_prefer_mission_titles_and_preserve_custom_maps() {
        let path = r"Maps\MD_USA01\MD_USA01.map";
        assert_eq!(save_map_label_with_text(path, |key| {
            assert_eq!(key, "MAP:MD_USA01Title");
            "Baikonur Cosmodrome \n 'Operation Global Security'".into()
        }), "Operation Global Security");
        assert_eq!(save_map_label("maps/md_chi05/md_chi05.map"), "China · Mission 5");
        assert_eq!(save_map_label_with_text("MD_GLA03", |key| match key {
            "CAMPAIGN:GLA" => "GLA local".into(),
            _ => "MISSING: 'MAP:MD_GLA03Title'".into(),
        }), "GLA local · Mission 3");
        assert_eq!(save_map_label("MD_USA01_custom.map"), "MD_USA01_custom");
        assert_eq!(save_map_label("MD_USA09.map"), "MD_USA09");
        assert_eq!(save_map_label("Maps/alpine assault.map"), "Alpine Assault");
    }

    #[test]
    fn campaign_aliases_use_receiving_strings_and_keep_embedded_apostrophes() {
        for (map, key, title) in [
            ("MD_CHI05", "MAP:MD-CHI05_LOCALE", "The Dragon's Destiny"),
            ("MD_USA05", "MAP:MD_USA06Open", "Operation: Eagle's Strike"),
            ("MD_GLA03", "MDGLA03:Title-01", "On the Waterfront"),
        ] {
            assert_eq!(save_map_label_with_text(map, |lookup| {
                if lookup == key { format!("Location \n  '{title}' ") } else { lookup.to_owned() }
            }), title);
            assert_eq!(save_map_label_with_text(map, |lookup| {
                assert_eq!(lookup, format!("MAP:{map}Title"));
                "Local mission title".into()
            }), "Local mission title");
        }
        assert_eq!(save_map_label("MD_GLA01"), "GLA · Mission 1");
    }

    #[test]
    fn replay_mismatch_is_selectable_and_cannot_rename_a_save() {
        let select = MenuAction::Select { name: "ReplayMenu.wnd:ListboxReplayFiles".into(), index: 2 };
        let row = MenuControl::ReplayRow {
            action: select.clone(), text: "Match · two".into(), detail: "Lone Eagle · 1.04".into(),
            mismatch: true, enabled: true, selected: Some(true),
        };
        assert!(row.permits(&select));
        assert!(!row.permits(&MenuAction::RenameSave { index: 2, value: "Test".into() }));
        let wire = serde_json::to_vec(&row).unwrap();
        assert_eq!(serde_json::from_slice::<MenuControl>(&wire).unwrap(), row);
    }

    fn empty_screen(layout: &str) -> MenuScreen {
        MenuScreen {
            layout: layout.to_owned(),
            controls: Vec::new(),
            shell_backdrop: None,
            shell_logo: None,
            campaign_emblems: BTreeMap::new(),
            frame_art: None,
            button_art: None,
            elapsed_seconds: None,
            save_mode: None,
            continue_save: None,
            current_save: None,
            save_error: None,
            capacity_warning: None,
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
    fn alert_tab_order_matches_the_visible_footer_without_changing_callbacks() {
        for prefix in ["MessageBox.wnd", "QuitMessageBox.wnd"] {
            let mut screen = empty_screen(&prefix.to_lowercase());
            let press = |label: &str| MenuAction::Press(format!("{prefix}:Button{label}"));
            let button = |label: &str| MenuControl::Action {
                action: press(label), alternate: None, text: label.into(),
                enabled: true, selected: None, checkbox: false,
            };
            screen.controls = vec![button("Yes"), MenuControl::Label("Confirm?".into()), button("No")];
            let order = |classic| screen.alert_rows(classic).into_iter().flatten()
                .map(|row| match row {
                    MenuRow::Control(MenuControl::Action { text, .. } | MenuControl::Label(text)) => text.as_str(),
                    _ => panic!("unexpected row"),
                }).collect::<Vec<_>>();
            assert_eq!(order(false), ["Confirm?", "No", "Yes"]);
            assert_eq!(order(true), ["Confirm?", "Yes", "No"]);
            assert_eq!(screen.escape_action(), Some(press("No")));
        }
    }

    #[test]
    fn mission_notice_can_only_dismiss_through_its_visible_ok_button() {
        let mut screen = empty_screen("ingamepopupmessage.wnd");
        assert!(screen.is_alert_dialog());
        let action = MenuAction::Press("InGamePopupMessage.wnd:ButtonOk".into());
        for enabled in [false, true] {
            screen.controls = vec![MenuControl::Action {
                action: action.clone(), alternate: None, text: "OK".into(),
                enabled, selected: None, checkbox: false,
            }];
            assert_eq!(screen.escape_action(), enabled.then(|| action.clone()));
        }
    }

    #[test]
    fn roster_arrows_follow_responsive_columns_without_activating_cards() {
        for (width, cols) in [(560., 1), (740., 2), (1024., 3)] {
            assert_eq!(usize::from(roster_columns(width)), cols);
            let go = |key, start| roster_target(key, start, cols, 9, |i| i != cols);
            assert_eq!(go("down", None), Some(0));
            assert_eq!(go("down", Some(0)), Some(2 * cols));
            assert_eq!(go("up", Some(2 * cols)), Some(0));
            assert_eq!(go("left", Some(2 * cols)), None);
            assert_eq!(go("right", Some(cols - 1)), None);
            assert_eq!(go("end", None), Some(8));
            assert_eq!(go("enter", Some(0)), None);
        }
    }

    #[test]
    fn root_enter_dismisses_notices_but_never_confirms_a_choice() {
        let mut screen = empty_screen("messagebox.wnd");
        let button = |label: &str| MenuControl::Action {
            action: MenuAction::Press(format!("MessageBox.wnd:Button{label}")),
            alternate: None, text: label.into(), enabled: true, selected: None, checkbox: false,
        };
        screen.controls = vec![button("Ok")];
        assert_eq!(screen.enter_action(), screen.escape_action());
        screen.controls.push(button("Cancel"));
        assert_eq!(screen.enter_action(), None);
        screen.controls = vec![button("Yes"), button("No")];
        assert_eq!(screen.enter_action(), None);
        screen.controls = vec![button("Ok"), MenuControl::ReplayFile {
            filename: "Replay.rep".into(), destructive: true,
        }];
        assert_eq!(screen.enter_action(), None);
    }

    #[test]
    fn challenge_roster_dispatches_only_visible_enabled_personas() {
        let card = |i, enabled| ChallengeCard {
            name: format!("ChallengeMenu.wnd:GeneralPosition{i}"),
            enabled,
            selected: false,
            title: String::new(),
            strategy: String::new(),
            rank: String::new(),
            branch: String::new(),
            image: None,
            portraits: Vec::new(),
        };
        let control = MenuControl::ChallengeRoster(vec![card(1, false), card(7, true)]);
        assert!(control.permits(&MenuAction::Press(card(7, true).name)));
        assert!(!control.permits(&MenuAction::Press(card(1, true).name)));
        assert!(!control.permits(&MenuAction::Press(card(6, true).name)));
        assert!(!control.permits(&MenuAction::RightPress(card(7, true).name)));
        for entering in [true, false] {
            let hover = |slot| MenuAction::ChallengeHover { name: card(slot, true).name, entering };
            assert!(control.permits(&hover(7)));
            assert!(!control.permits(&hover(1)));
            assert!(!control.permits(&hover(6)));
        }
    }

    #[test]
    fn pause_clock_and_file_dialog_cancel() {
        assert_eq!(match_clock(0), "00:00");
        assert_eq!(match_clock(3599), "59:59");
        assert_eq!(match_clock(3601), "1:00:01");
        let mut screen = empty_screen("popupsaveload.wnd");
        let action = MenuAction::Press("PopupSaveLoad.wnd:ButtonDeleteCancel".into());
        screen.controls.push(MenuControl::Action {
            action: action.clone(), alternate: None, text: "Cancel".into(),
            enabled: true, selected: None, checkbox: false,
        });
        assert_eq!(screen.escape_action(), Some(action));
    }

    #[test]
    fn skirmish_speed_labels_keep_original_tick_values() {
        for (rate, label) in [
            (15, "Slow (0.5×)"), (25, "0.83×"), (30, "Normal (1×)"),
            (45, "Fast (1.5×)"), (60, "Very Fast (2×)"), (61, "Unlimited"),
        ] {
            assert_eq!(game_speed_label(rate), label);
        }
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
