//! GPUI owns both the shell and pause galleries. The classic menu keeps
//! the retail popup callback path.
use super::{
    CnCGameEngine, GameState, MenuAction, MenuControl, MenuProjection, MenuScreen, active_menu,
};
use crate::gpui_menu::{MenuImage, MenuText, MenuTextEdit, SavePreview, save_map_label_with_text};
use crate::save_load::{AvailableGameInfo, SaveFileType};
use game_client::core::GameClient;
use std::path::PathBuf;

const SAVE: &str = "QuitMenu.wnd:ButtonSave";
const LOAD: &str = "QuitMenu.wnd:ButtonLoad";
const BOTH: &str = "QuitMenu.wnd:ButtonSaveLoad";
const CONTINUE: &str = "MainMenu.wnd:ButtonContinue";
const POPUP: &str = "popupsaveload.wnd";
const FULL: &str = "saveload.wnd";

#[derive(Default)]
pub(super) struct SaveBrowser {
    native: Option<NativeGallery>,
    saving: bool,
    showing_main: bool,
    latest: Option<SaveCard>,
    recovering: bool,
    files: Vec<SaveCard>,
    error: Option<String>,
    selected: Option<usize>,
}

pub(super) struct SaveCard {
    slot: String,
    pub(super) preview: SavePreview,
}

fn press(control: &MenuControl) -> Option<&str> {
    match control {
        MenuControl::Action {
            action: MenuAction::Press(name),
            ..
        } => Some(name),
        _ => None,
    }
}

fn command(name: &str, text: &str, enabled: bool) -> MenuControl {
    MenuControl::Action {
        action: MenuAction::Press(name.into()),
        text: text.into(),
        enabled,
        selected: None,
        alternate: None,
        checkbox: false,
    }
}

fn faction_name(side: &str) -> &str {
    let lower = side.to_ascii_lowercase();
    if lower.contains("america") || lower.contains("usa") {
        "USA"
    } else if lower.contains("china") {
        "China"
    } else if lower.contains("gla") {
        "GLA"
    } else {
        side
    }
}

pub(super) fn emblem(faction: &str) -> Option<&'static str> {
    match faction {
        "USA" => Some("SAFactionLogo96_US"),
        "China" => Some("SNFactionLogo96_China"),
        "GLA" => Some("SUFactionLogo96_GLA"),
        _ => None,
    }
}

pub(super) fn gallery_map_label(client: &GameClient, map: &str) -> String {
    save_map_label_with_text(map, |key| {
        client
            .window_manager_owner_ref()
            .with_manager_ref(|manager| manager.fetch_game_text(key))
    })
}

impl SaveCard {
    pub(super) fn new(save: AvailableGameInfo, path: PathBuf, client: &GameClient) -> Self {
        let info = save.save_info;
        let capture = super::super::save_preview::read(&path, &info);
        let side = capture
            .as_ref()
            .map(|p| p.faction.as_str())
            .filter(|s| !s.is_empty())
            .or(info.campaign_side.as_deref())
            .unwrap_or_default();
        let mode = capture
            .as_ref()
            .map(|p| p.mode.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if info.campaign_side.is_some() || info.save_type == SaveFileType::Mission {
                    "Campaign"
                } else {
                    "Skirmish"
                }
            });
        let map_path = info
            .pristine_map_name
            .as_deref()
            .filter(|v| !v.is_empty())
            .unwrap_or(&info.map_name)
            .to_owned();
        let preview = SavePreview {
            image: capture.as_ref().and_then(|p| p.image.clone()).map(MenuImage::File),
            faction: faction_name(side).to_owned(),
            mode: mode.to_owned(),
            map: gallery_map_label(client, &map_path),
            elapsed: capture.as_ref().map(|p| p.elapsed_seconds).or_else(|| {
                u32::try_from(info.play_time.as_secs())
                    .ok()
                    .filter(|&s| s != 0)
            }),
            timestamp: info
                .save_date
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|d| d.as_secs()),
            emblem: None,
            map_source: map_path,
        };
        Self {
            slot: save.filename,
            preview,
        }
    }
}

const LIST: &str = "SaveLoad.wnd:ListboxGames";
const LOAD_SLOT: &str = "SaveLoad.wnd:ButtonLoad";
const DELETE: &str = "SaveLoad.wnd:ButtonDelete";
const CONFIRM: &str = "SaveLoad.wnd:ButtonDeleteConfirm";
const CANCEL: &str = "SaveLoad.wnd:ButtonDeleteCancel";
const BACK: &str = "SaveLoad.wnd:ButtonBack";

struct NativeSave {
    card: SaveCard,
    title: String,
    detail: String,
}

const DESCRIPTION: &str = "PopupSaveLoad.wnd:EntryDesc";
const SAVE_SLOT: &str = "SaveLoad.wnd:ButtonSave";

#[derive(Default)]
enum Mode {
    #[default]
    Shell,
    Load,
    Save {
        suggestion: String,
    },
}

enum Prompt {
    Name,
    Overwrite(String),
    Load(String),
}

impl Prompt {
    fn buttons(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Name => (
                "PopupSaveLoad.wnd:ButtonSaveDescCancel",
                "PopupSaveLoad.wnd:ButtonSaveDescConfirm",
                "Save",
            ),
            Self::Overwrite(_) => (
                "PopupSaveLoad.wnd:ButtonOverwriteCancel",
                "PopupSaveLoad.wnd:ButtonOverwriteConfirm",
                "Overwrite",
            ),
            Self::Load(_) => (
                "PopupSaveLoad.wnd:ButtonLoadCancel",
                "PopupSaveLoad.wnd:ButtonLoadConfirm",
                "Load",
            ),
        }
    }
}

#[derive(Default)]
struct NativeGallery {
    mode: Mode,
    prompt: Option<Prompt>,
    rows: Vec<NativeSave>,
    selected: usize,
    deleting: Option<String>,
    error: Option<String>,
}

impl SaveBrowser {
    pub(super) fn close_native_saves(&mut self) {
        self.native = None;
    }
}

impl NativeGallery {
    fn layout(&self) -> &'static str {
        if matches!(self.mode, Mode::Shell) {
            FULL
        } else {
            POPUP
        }
    }

    fn screen(&self) -> MenuScreen {
        let saving = matches!(self.mode, Mode::Save { .. });
        let popup = self.layout() == POPUP;
        let selected = self.rows.get(self.selected);
        let mut controls = Vec::with_capacity(self.rows.len() + 3);
        let mut current_save = saving
            .then(|| self.rows.first().map(|r| r.card.preview.clone()))
            .flatten();
        if let Some(prompt) = &self.prompt {
            if let (Prompt::Name, Mode::Save { suggestion }) = (prompt, &self.mode) {
                controls.push(MenuControl::Text(MenuText {
                    name: DESCRIPTION.into(),
                    label: "Save name".into(),
                    value: suggestion.clone(),
                    placeholder: "Save name".into(),
                    enabled: true,
                    max_bytes: 128,
                    validation: game_client::gui::gadgets::text::ValidationMode::None,
                }));
            }
            let (cancel, confirm, text) = prompt.buttons();
            controls.push(command(cancel, "Cancel", true));
            controls.push(command(confirm, text, true));
            current_save = selected.map(|row| row.card.preview.clone());
        } else if self.deleting.is_some() {
            controls.push(command(CANCEL, "Cancel", true));
            controls.push(command(CONFIRM, "Delete", true));
            current_save = selected.map(|row| row.card.preview.clone());
        } else {
            for (index, row) in self.rows.iter().enumerate() {
                controls.push(MenuControl::SaveRow {
                    action: MenuAction::Select {
                        name: LIST.into(),
                        index,
                    },
                    text: row.title.clone(),
                    detail: row.detail.clone(),
                    new_save: saving && index == 0,
                    preview: row.card.preview.clone(),
                    enabled: true,
                    selected: Some(self.selected == index),
                });
            }
            controls.push(if saving {
                command(SAVE_SLOT, "Save game", selected.is_some())
            } else {
                command(LOAD_SLOT, "Load game", selected.is_some())
            });
            controls.push(command(
                DELETE,
                "Delete",
                selected.is_some_and(|row| !row.card.slot.is_empty()),
            ));
            controls.push(command(BACK, "Back", true));
        }
        // Keep the same action identifiers used by keyboard navigation and
        // accessibility for both galleries.
        if popup && self.prompt.is_none() {
            for control in &mut controls {
                match control {
                    MenuControl::Action {
                        action: MenuAction::Press(name),
                        ..
                    }
                    | MenuControl::SaveRow {
                        action: MenuAction::Select { name, .. },
                        ..
                    } => name.insert_str(0, "Popup"),
                    _ => {}
                }
            }
        }
        MenuScreen {
            layout: self.layout().into(),
            controls,
            shell_backdrop: None,
            shell_logo: None,
            campaign_emblems: Default::default(),
            frame_art: None,
            button_art: None,
            options: None,
            elapsed_seconds: None,
            save_mode: Some(saving),
            continue_save: None,
            current_save,
            save_error: self.error.clone(),
            capacity_warning: None,
        }
    }

    // A confirmation is single-use and names a file from this snapshot.
    // No list movement, including a second click, may retarget it.
    fn confirm_delete(&mut self) -> Option<String> {
        let target = self.deleting.take()?;
        (self.rows.get(self.selected)?.card.slot == target).then_some(target)
    }
}

impl CnCGameEngine {
    pub(super) fn open_native_saves(&mut self) -> Result<(), String> {
        let mut gallery = NativeGallery::default();
        match self.saves.save_file_manager.list_saves() {
            Ok(saves) => {
                let labels = crate::save_load::popup_save_load_entries(&saves);
                gallery.rows = saves
                    .into_iter()
                    .zip(labels)
                    .map(|(save, label)| {
                        let path = self.saves.save_file_manager.get_save_path(&save.filename);
                        NativeSave {
                            card: SaveCard::new(save, path, &self.control.game_client),
                            title: label.description,
                            detail: format!("{} · {}", label.display_time, label.display_date),
                        }
                    })
                    .collect();
            }
            Err(error) => {
                log::warn!("Cannot open save gallery: {error}");
                gallery.error = Some("Couldn’t read saved games. Go back and try again.".into());
            }
        }
        let browser = &mut self.application.gpui_menu.as_mut().ok_or("Missing GPUI host")?.browser;
        browser.showing_main = false;
        browser.native = Some(gallery);
        Ok(())
    }

    pub(super) fn native_saves_screen(&self) -> Option<MenuScreen> {
        Some(self.application.gpui_menu.as_ref()?.browser.native.as_ref()?.screen())
    }

    fn gallery_preview(&self) -> SavePreview {
        let capture = self.current_save_preview();
        let map_source = self.presentation_or_boot_map_name();
        SavePreview {
            map: gallery_map_label(&self.control.game_client, &map_source),
            map_source,
            faction: faction_name(&capture.faction).to_owned(),
            mode: capture.mode,
            elapsed: Some(capture.elapsed_seconds),
            image: capture.image.map(MenuImage::File),
            ..SavePreview::default()
        }
    }

    fn open_native_popup(&mut self, saving: bool) -> Result<(), String> {
        self.open_native_saves()?;
        let new_save = saving.then(|| {
            let preview = self.gallery_preview();
            let suggestion = self.default_ui_save_description(&preview.map_source);
            (preview, suggestion)
        });
        let Some(gallery) = self
            .application.gpui_menu
            .as_mut()
            .and_then(|h| h.browser.native.as_mut())
        else {
            return Ok(());
        };
        gallery.mode = if let Some((preview, suggestion)) = new_save {
            gallery.rows.insert(
                0,
                NativeSave {
                    card: SaveCard {
                        slot: String::new(),
                        preview,
                    },
                    title: "New save".into(),
                    detail: String::new(),
                },
            );
            Mode::Save { suggestion }
        } else {
            Mode::Load
        };
        Ok(())
    }

    pub(in crate::cnc_game_engine) fn finish_native_popup_gallery(&mut self, success: bool) {
        let Some(browser) = self.application.gpui_menu.as_mut().map(|host| &mut host.browser) else {
            return;
        };
        if let Some(gallery) = browser.native.as_mut().filter(|g| g.layout() == POPUP) {
            if success {
                browser.close_native_saves();
            } else {
                gallery.error = Some("Couldn’t load this save. Choose another saved game.".into());
            }
        }
    }

    fn handle_native_save(
        &mut self,
        action: &MenuAction,
        edits: &[MenuTextEdit],
    ) -> Result<(), String> {
        let Some(host) = self.application.gpui_menu.as_mut() else {
            return Ok(());
        };
        let Some(gallery) = host.browser.native.as_mut() else {
            return Ok(());
        };
        if let Some(prompt) = &gallery.prompt {
            let (cancel, confirm, _) = prompt.buttons();
            let MenuAction::Press(name) = action else {
                return Ok(());
            };
            if name == cancel {
                gallery.prompt = None;
                gallery.error = None;
                return Ok(());
            }
            if name != confirm {
                return Ok(());
            }
            let Some(row) = gallery.rows.get(gallery.selected) else {
                return Ok(());
            };
            let (slot, title) = match (gallery.prompt.take(), &gallery.mode) {
                (Some(Prompt::Load(slot)), Mode::Load) if slot == row.card.slot => {
                    // Retire the pause only after restore succeeds. Native input
                    // must never count as a physical WND confirmation.
                    self.queue_gpui_restore(&slot, Some(false));
                    return Ok(());
                }
                (Some(Prompt::Name), Mode::Save { suggestion }) if row.card.slot.is_empty() => {
                    let value = edits
                        .iter()
                        .find(|e| e.name == DESCRIPTION)
                        .map_or(suggestion.as_str(), |e| e.value.as_str());
                    if value.trim().is_empty()
                        || value.len() > 128
                        || value.chars().any(char::is_control)
                    {
                        gallery.prompt = Some(Prompt::Name);
                        gallery.error = Some("Enter a valid save name.".into());
                        return Ok(());
                    }
                    (None, value.trim().to_owned())
                }
                (Some(Prompt::Overwrite(slot)), Mode::Save { .. })
                    if slot == row.card.slot && !slot.is_empty() =>
                {
                    (Some(slot), row.title.clone())
                }
                _ => return Ok(()),
            };
            let new = slot.is_none();
            let slot = slot.unwrap_or_else(|| self.next_popup_save_slot());
            let result = if self.saves.save_file_manager.save_exists(&slot) == new {
                Err("Save inventory changed".to_owned())
            } else {
                self.save_game_from_ui(&slot, &title)
            };
            if let Some(host) = self.application.gpui_menu.as_mut() {
                if let Err(error) = result {
                    log::warn!("Cannot save {slot}: {error}");
                    if let Some(gallery) = host.browser.native.as_mut() {
                        gallery.error = Some(
                            "Couldn’t save the game. Check available space and try again.".into(),
                        );
                        if new {
                            gallery.mode = Mode::Save { suggestion: title };
                        }
                    }
                } else {
                    host.browser.close_native_saves();
                }
            }
            return Ok(());
        }
        let popup = gallery.layout() == POPUP;
        let matches_name = |name: &str, expected: &str| {
            if popup {
                name.strip_prefix("Popup") == Some(expected)
            } else {
                name == expected
            }
        };
        if gallery.deleting.is_some() {
            match action {
                MenuAction::Press(name) if matches_name(name, CANCEL) => gallery.deleting = None,
                MenuAction::Press(name) if matches_name(name, CONFIRM) => {
                    let Some(slot) = gallery.confirm_delete() else {
                        return Ok(());
                    };
                    match self.saves.save_file_manager.delete_existing_save(&slot) {
                        Ok(()) => {
                            gallery.rows.remove(gallery.selected);
                            gallery.selected =
                                gallery.selected.min(gallery.rows.len().saturating_sub(1));
                        }
                        Err(error) => {
                            log::warn!("Cannot delete {slot}: {error}");
                            gallery.error = Some("Couldn’t delete this save.".into());
                        }
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        match action {
            MenuAction::Press(name) if matches_name(name, BACK) => {
                host.browser.close_native_saves()
            }
            MenuAction::Select { name, index }
                if matches_name(name, LIST) && *index < gallery.rows.len() =>
            {
                gallery.selected = *index;
                gallery.error = None;
            }
            MenuAction::RenameSave { index, value } if *index == gallery.selected => {
                let Some(row) = gallery
                    .rows
                    .get_mut(*index)
                    .filter(|r| !r.card.slot.is_empty())
                else {
                    return Ok(());
                };
                match self.saves.save_file_manager.rename_save(&row.card.slot, value) {
                    Ok(()) => {
                        row.title = value.trim().into();
                        gallery.error = None;
                    }
                    Err(error) => {
                        log::warn!("Cannot rename {}: {error}", row.card.slot);
                        gallery.error =
                            Some("Couldn’t rename this save. The original is unchanged.".into());
                    }
                }
            }
            MenuAction::Press(name) if matches_name(name, DELETE) => {
                gallery.deleting = gallery
                    .rows
                    .get(gallery.selected)
                    .filter(|r| !r.card.slot.is_empty())
                    .map(|row| row.card.slot.clone());
                gallery.error = None;
            }
            MenuAction::Press(name)
                if matches_name(name, SAVE_SLOT) && matches!(gallery.mode, Mode::Save { .. }) =>
            {
                gallery.error = None;
                gallery.prompt = gallery.rows.get(gallery.selected).map(|row| {
                    if row.card.slot.is_empty() {
                        Prompt::Name
                    } else {
                        Prompt::Overwrite(row.card.slot.clone())
                    }
                });
            }
            MenuAction::Press(name)
                if matches_name(name, LOAD_SLOT) && !matches!(gallery.mode, Mode::Save { .. }) =>
            {
                let Some(row) = gallery.rows.get(gallery.selected) else {
                    return Ok(());
                };
                let slot = row.card.slot.clone();
                if popup {
                    gallery.error = None;
                    gallery.prompt = Some(Prompt::Load(slot));
                } else if !self.queue_gpui_restore(&slot, None) {
                    self.load_game_from_ui(&slot)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl CnCGameEngine {
    /// Build WND and GPUI rows from the same inventory snapshot. A rename or
    /// delete must never resolve a display index by re-reading the directory.
    fn refresh_save_cards(&mut self, open: bool) -> Result<(), String> {
        let saves = self
            .saves.save_file_manager
            .list_saves()
            .map_err(|e| e.to_string())?;
        let entries = crate::save_load::popup_save_load_entries(&saves);
        let files = saves
            .into_iter()
            .map(|save| {
                let path = self.saves.save_file_manager.get_save_path(&save.filename);
                SaveCard::new(save, path, &self.control.game_client)
            })
            .collect();
        if open {
            self.control.game_client.complete_popup_save_load_delete(entries);
        } else {
            self.control.game_client.publish_popup_save_load_entries(entries);
        }
        if let Some(host) = self.application.gpui_menu.as_mut() {
            host.browser.error = None;
            host.browser.files = files;
            host.browser.selected = None;
        }
        Ok(())
    }

    pub(super) fn handle_save_action(
        &mut self,
        layout: &str,
        action: &mut MenuAction,
        edits: &[MenuTextEdit],
    ) -> Result<bool, String> {
        let Some(host) = self.application.gpui_menu.as_ref().filter(|h| !h.classic_buttons) else {
            return Ok(false);
        };
        if let Some(gallery) = &host.browser.native {
            if layout == gallery.layout() {
                self.handle_native_save(action, edits)?;
            }
            return Ok(true);
        }
        match action {
            MenuAction::RenameSave { index, value } => {
                if !matches!(layout, FULL | POPUP) {
                    return Ok(true);
                }
                let selected = matches!(active_menu(self), MenuProjection::Active(screen)
                    if screen.layout == layout && screen.controls.iter().any(|row| matches!(row,
                        MenuControl::SaveRow { action: MenuAction::Select { index: row_index, .. },
                            new_save: false, selected: Some(true), enabled: true, .. } if row_index == index)));
                if !selected {
                    return Ok(true);
                }
                let Some(slot) = index
                    .checked_sub(usize::from(layout == POPUP))
                    .and_then(|i| host.browser.files.get(i))
                    .map(|card| card.slot.clone())
                else {
                    return Ok(true);
                };
                if let Err(error) = self.saves.save_file_manager.rename_save(&slot, value) {
                    log::warn!("Cannot rename {slot}: {error}");
                    if let Some(host) = self.application.gpui_menu.as_mut() {
                        host.browser.error =
                            Some("Couldn’t rename this save. The original is unchanged.".into());
                    }
                    return Ok(true);
                }
                self.refresh_save_cards(true)?;
                Ok(true)
            }
            MenuAction::Press(name) if layout == "mainmenu.wnd" && name == CONTINUE => {
                if self.get_state() == GameState::Menu
                    && host.browser.showing_main
                    && let Some(slot) = host.browser.latest.as_ref().map(|card| card.slot.clone())
                {
                    if self.queue_gpui_restore(&slot, None) {
                        return Ok(true);
                    }
                    self.load_game_from_ui(&slot)?;
                }
                Ok(true)
            }
            MenuAction::Press(name)
                if layout == "quitmenu.wnd" && matches!(name.as_str(), SAVE | LOAD) =>
            {
                let saving = name == SAVE;
                if self.control.game_client.quit_menu_visible() {
                    self.open_native_popup(saving)?;
                    return Ok(true);
                }
                self.refresh_save_cards(false)?;
                if let Some(host) = self.application.gpui_menu.as_mut() {
                    host.browser.saving = saving;
                }
                *name = BOTH.into();
                Ok(false)
            }
            MenuAction::Press(name) if layout == "mainmenu.wnd" && name.ends_with("LoadGame") => {
                if !self.control.game_client.host_presents_startup() {
                    self.refresh_save_cards(false)?;
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    pub(super) fn project_save_browser(&mut self, screen: &mut MenuScreen) {
        let Some(host) = self.application.gpui_menu.as_mut().filter(|h| !h.classic_buttons) else {
            return;
        };
        if matches!(screen.layout.as_str(), FULL | POPUP) && host.browser.native.is_some() {
            return;
        }
        let main = (screen.layout == "mainmenu.wnd")
            .then(|| {
                screen
                    .controls
                    .iter()
                    .position(|c| press(c) == Some("MainMenu.wnd:ButtonSinglePlayer"))
            })
            .flatten();
        if let Some(index) = main {
            if !host.browser.showing_main {
                host.browser.recovering = false;
                host.browser.latest = self
                    .saves.save_file_manager
                    .list_saves()
                    .ok()
                    .and_then(|saves| saves.into_iter().next())
                    .map(|save| {
                        let path = self.saves.save_file_manager.get_save_path(&save.filename);
                        host.browser.recovering = save.save_info.save_type == SaveFileType::AutoSave
                            && super::super::autosave::interrupted_checkpoint(&path);
                        SaveCard::new(save, path, &self.control.game_client)
                    });
                host.browser.showing_main = true;
            }
            if let Some(card) = &host.browser.latest {
                screen.continue_save = Some(card.preview.clone());
                screen
                    .controls
                    .insert(index, command(CONTINUE, if host.browser.recovering { "RECOVER GAME" } else { "CONTINUE" }, true));
            }
            return;
        }
        host.browser.showing_main = false;
        if screen.layout == "quitmenu.wnd" {
            if let Some(i) = screen.controls.iter().position(|c| press(c) == Some(BOTH)) {
                let enabled = matches!(
                    screen.controls[i],
                    MenuControl::Action { enabled: true, .. }
                );
                screen.controls.splice(
                    i..=i,
                    [
                        command(SAVE, "SAVE GAME", enabled),
                        command(LOAD, "LOAD GAME", enabled),
                    ],
                );
            }
            return;
        }
        if !matches!(screen.layout.as_str(), FULL | POPUP) {
            return;
        }
        let popup = screen.layout == POPUP;
        let saving = popup && host.browser.saving;
        screen.save_mode = Some(saving);
        let confirming = screen
            .controls
            .iter()
            .filter_map(press)
            .any(|name| name.ends_with("Confirm"));
        let existing = screen
            .controls
            .iter()
            .filter(|c| {
                matches!(
                    c,
                    MenuControl::SaveRow {
                        new_save: false,
                        ..
                    }
                )
            })
            .count();
        if !confirming && existing != host.browser.files.len() {
            // A delete was confirmed and the native bridge rebuilt its list.
            if let Err(err) = self.refresh_save_cards(true) {
                log::warn!("Unable to refresh save gallery: {err}");
            }
        }
        // The retail popup always selects its virtual New Save row initially.
        // In Load, move the real WND selection too, so its Load and Delete
        // callbacks target the file highlighted by GPUI.
        if popup
            && !saving
            && !confirming
            && existing > 0
            && !screen.controls.iter().any(|c| {
                matches!(
                    c,
                    MenuControl::SaveRow {
                        new_save: false,
                        selected: Some(true),
                        ..
                    }
                )
            })
        {
            let result = self.with_receiving_menu_effects(|effects| {
                game_client::gui::game_window::select_named_menu_item(
                    "PopupSaveLoad.wnd:ListboxGames",
                    1,
                    effects,
                )
            });
            if matches!(result, Ok(true))
                && let MenuProjection::Active(updated) = active_menu(self)
                && updated.layout == POPUP
            {
                screen.controls = updated.controls;
            }
        }
        let current = popup.then(|| self.gallery_preview());
        let Some(host) = self.application.gpui_menu.as_mut() else {
            return;
        };
        let browser = &mut host.browser;
        screen.save_error.clone_from(&browser.error);
        if !confirming {
            browser.selected = None;
        }
        screen.controls.retain_mut(|control| {
            if let MenuControl::SaveRow {
                new_save,
                selected,
                action: MenuAction::Select { index, .. },
                preview,
                ..
            } = control
            {
                if *new_save {
                    if let Some(current) = &current {
                        *preview = current.clone();
                    }
                    return saving;
                }
                if let Some(i) = index.checked_sub(usize::from(popup))
                    && let Some(card) = browser.files.get(i)
                {
                    *preview = card.preview.clone();
                    if *selected == Some(true) {
                        browser.selected = Some(i);
                    }
                }
            }
            !press(control).is_some_and(|name| {
                name.ends_with(if saving { ":ButtonLoad" } else { ":ButtonSave" })
            })
        });
        screen.current_save = if confirming {
            browser
                .selected
                .and_then(|i| browser.files.get(i))
                .map(|card| card.preview.clone())
                .or(current)
        } else {
            current
        };
    }
}

#[cfg(test)]
mod native_gallery_tests {
    use super::*;

    fn save(slot: &str, title: &str) -> NativeSave {
        NativeSave {
            card: SaveCard {
                slot: slot.into(),
                preview: SavePreview {
                    map: title.into(),
                    ..Default::default()
                },
            },
            title: title.into(),
            detail: String::new(),
        }
    }

    #[test]
    fn popup_new_save_has_editable_name_and_no_delete_action() {
        let mut gallery = NativeGallery {
            mode: Mode::Save {
                suggestion: "Supply lines".into(),
            },
            rows: vec![save("", "Current"), save("stored", "Previous")],
            ..Default::default()
        };
        let screen = gallery.screen();
        assert_eq!(screen.layout, POPUP);
        assert_eq!(screen.save_mode, Some(true));
        assert!(matches!(
            &screen.controls[0],
            MenuControl::SaveRow {
                new_save: true,
                selected: Some(true),
                ..
            }
        ));
        assert!(
            screen
                .controls
                .iter()
                .any(|c| press(c) == Some("PopupSaveLoad.wnd:ButtonDelete")
                    && matches!(c, MenuControl::Action { enabled: false, .. }))
        );
        gallery.prompt = Some(Prompt::Name);
        let screen = gallery.screen();
        assert!(
            matches!(&screen.controls[0], MenuControl::Text(field) if field.name == DESCRIPTION && field.value == "Supply lines")
        );
        assert_eq!(
            screen.controls.iter().filter_map(press).collect::<Vec<_>>(),
            [
                "PopupSaveLoad.wnd:ButtonSaveDescCancel",
                "PopupSaveLoad.wnd:ButtonSaveDescConfirm"
            ]
        );
        gallery.selected = 1;
        gallery.prompt = Some(Prompt::Overwrite("stored".into()));
        let screen = gallery.screen();
        assert_eq!(screen.current_save.unwrap().map, "Previous");
        assert_eq!(
            screen.controls.iter().filter_map(press).collect::<Vec<_>>(),
            [
                "PopupSaveLoad.wnd:ButtonOverwriteCancel",
                "PopupSaveLoad.wnd:ButtonOverwriteConfirm"
            ]
        );
    }

    #[test]
    fn popup_load_selects_first_real_slot_and_confirms_before_restore() {
        let mut gallery = NativeGallery {
            mode: Mode::Load,
            rows: vec![save("one", "Existing")],
            ..Default::default()
        };
        let screen = gallery.screen();
        assert_eq!(screen.save_mode, Some(false));
        assert!(
            matches!(&screen.controls[0], MenuControl::SaveRow {new_save:false, selected:Some(true),action:MenuAction::Select{name,index:0},..} if name=="PopupSaveLoad.wnd:ListboxGames")
        );
        gallery.prompt = Some(Prompt::Load("one".into()));
        let screen = gallery.screen();
        assert_eq!(screen.current_save.unwrap().map, "Existing");
        assert_eq!(
            screen.controls.iter().filter_map(press).collect::<Vec<_>>(),
            [
                "PopupSaveLoad.wnd:ButtonLoadCancel",
                "PopupSaveLoad.wnd:ButtonLoadConfirm"
            ]
        );
    }

    #[test]
    fn empty_gallery_only_allows_returning_to_the_shell() {
        let screen = NativeGallery::default().screen();
        assert!(screen.controls.iter().any(|control| {
            matches!(control, MenuControl::Action { enabled: true, .. })
                && press(control) == Some(BACK)
        }));
        assert!(screen.controls.iter().all(|control| matches!(
            control,
            MenuControl::Action { enabled: false, .. }
        ) || press(control) == Some(BACK)));
    }

    #[test]
    fn delete_confirmation_replaces_row_actions_and_preserves_the_exact_slot() {
        let mut gallery = NativeGallery {
            rows: vec![save("a", "First"), save("b", "Second")],
            selected: 1,
            ..Default::default()
        };
        assert_eq!(gallery.confirm_delete(), None);
        let screen = gallery.screen();
        assert!(matches!(
            &screen.controls[1],
            MenuControl::SaveRow {
                action: MenuAction::Select { index: 1, .. },
                selected: Some(true),
                ..
            }
        ));
        gallery.deleting = Some("b".into());
        let screen = gallery.screen();
        assert_eq!(
            screen.controls.iter().filter_map(press).collect::<Vec<_>>(),
            [CANCEL, CONFIRM]
        );
        assert_eq!(screen.current_save.unwrap().map, "Second");
        assert_eq!(gallery.confirm_delete().as_deref(), Some("b"));
        assert_eq!(gallery.confirm_delete(), None);
        gallery.deleting = Some("b".into());
        gallery.rows.swap(0, 1);
        assert_eq!(gallery.confirm_delete(), None);
    }
}
