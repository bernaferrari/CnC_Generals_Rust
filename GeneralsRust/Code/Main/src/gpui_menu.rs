//! Native menu presentation. The game process owns the receiving menu and world.
pub(crate) mod console;
pub(crate) mod lan;
pub(crate) mod menu_button;
pub(crate) mod options_style;
pub(crate) mod score;
mod replay;
mod save_gallery;
mod shell_style;
pub(crate) mod skirmish;
mod text_input;
#[cfg(test)]
mod tests;
mod challenge;
mod child;
mod keys;
mod labels;
mod loading;
mod row;
mod screens;
mod widgets;

use challenge::*;
pub use child::run_child_if_requested;
pub(crate) use child::configure_menu_theme;
pub(crate) use labels::*;
use loading::*;
use widgets::*;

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
                keys::on_key_down(view, event, &replay_keys, &roster_keys, window, cx);
            }))
            .on_action(cx.listener(|view, _: &Cancel, window, cx| {
                keys::on_cancel(view, window, cx);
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
        let row_scope = row::RowScope {
            revision, shell_screen, command_rail, compact, alert_dialog, destructive_dialog, pause_menu,
            file_browser, replay_scroll: &replay_scroll, roster: &roster, save_browser, loading_screen,
            load_available, score, score_tabs: &score_tabs, options, skirmish_screen, colors, skirmish_viewport,
        };
        let mut render_row = |index: usize, row: MenuRow<'_>| self.render_row(&row_scope, index, row, &*window, cx);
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
            self.render_score_screen(pane, score, colors, compact, &*window, &mut render_row)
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
            self.render_loading_screen(pane, backdrop, colors, compact, &mut render_row)
        } else if alert_dialog {
            self.render_alert_screen(pane, backdrop, colors, &mut render_row)
        } else if pause_menu {
            self.render_pause_screen(pane, backdrop, colors, &mut render_row)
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
            let screen = screens::CommandFrameScreen {
                challenge, file_browser, replay_scroll: &replay_scroll, roster: &roster, save_browser, naming_save,
            };
            self.render_command_frame_screen(pane, screen, backdrop, colors, compact, &mut render_row)
        }
    }
}
