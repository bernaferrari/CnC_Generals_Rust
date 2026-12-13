//! GPUI presentation of PopupSaveLoad.cpp. Both pause commands open the same
//! receiving WND, keeping its row identities and confirmation callbacks intact.
use super::{
    CnCGameEngine, GameState, MenuAction, MenuControl, MenuProjection, MenuScreen, active_menu,
};
use crate::gpui_menu::{SavePreview, save_map_label_with_text};
use game_client::core::GameClient;
use crate::save_load::{AvailableGameInfo, SaveFileType};
use std::path::PathBuf;

const SAVE: &str = "QuitMenu.wnd:ButtonSave";
const LOAD: &str = "QuitMenu.wnd:ButtonLoad";
const BOTH: &str = "QuitMenu.wnd:ButtonSaveLoad";
const CONTINUE: &str = "MainMenu.wnd:ButtonContinue";
const POPUP: &str = "popupsaveload.wnd";
const FULL: &str = "saveload.wnd";

#[derive(Default)]
pub(super) struct SaveBrowser {
    saving: bool,
    showing_main: bool,
    latest: Option<SaveCard>,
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
        client.window_manager_owner_ref().with_manager_ref(|manager| manager.fetch_game_text(key))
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
            image: capture.as_ref().and_then(|p| p.image.clone()),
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

impl CnCGameEngine {
    /// Build WND and GPUI rows from the same inventory snapshot. A rename or
    /// delete must never resolve a display index by re-reading the directory.
    fn refresh_save_cards(&mut self, open: bool) -> Result<(), String> {
        let saves = self
            .save_file_manager
            .list_saves()
            .map_err(|e| e.to_string())?;
        let entries = crate::save_load::popup_save_load_entries(&saves);
        let files = saves
            .into_iter()
            .map(|save| {
                let path = self.save_file_manager.get_save_path(&save.filename);
                SaveCard::new(save, path, &self.game_client)
            })
            .collect();
        if open {
            self.game_client.complete_popup_save_load_delete(entries);
        } else {
            self.game_client.publish_popup_save_load_entries(entries);
        }
        if let Some(host) = self.gpui_menu.as_mut() {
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
    ) -> Result<bool, String> {
        let Some(host) = self.gpui_menu.as_ref().filter(|h| !h.classic_buttons) else {
            return Ok(false);
        };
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
                if let Err(error) = self.save_file_manager.rename_save(&slot, value) {
                    log::warn!("Cannot rename {slot}: {error}");
                    if let Some(host) = self.gpui_menu.as_mut() {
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
                    #[cfg(target_os = "macos")]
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
                self.refresh_save_cards(false)?;
                if let Some(host) = self.gpui_menu.as_mut() {
                    host.browser.saving = saving;
                }
                *name = BOTH.into();
                Ok(false)
            }
            MenuAction::Press(name) if layout == "mainmenu.wnd" && name.ends_with("LoadGame") => {
                self.refresh_save_cards(false)?;
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    pub(super) fn project_save_browser(&mut self, screen: &mut MenuScreen) {
        let Some(host) = self.gpui_menu.as_mut().filter(|h| !h.classic_buttons) else {
            return;
        };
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
                host.browser.latest = self
                    .save_file_manager
                    .list_saves()
                    .ok()
                    .and_then(|saves| saves.into_iter().next())
                    .map(|save| {
                        let path = self.save_file_manager.get_save_path(&save.filename);
                        SaveCard::new(save, path, &self.game_client)
                    });
                host.browser.showing_main = true;
            }
            if let Some(card) = &host.browser.latest {
                screen.continue_save = Some(card.preview.clone());
                screen
                    .controls
                    .insert(index, command(CONTINUE, "CONTINUE", true));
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
        let current = popup.then(|| {
            let capture = self.current_save_preview();
            SavePreview {
                map: gallery_map_label(&self.game_client, &self.presentation_or_boot_map_name()),
                map_source: self.presentation_or_boot_map_name(),
                faction: faction_name(&capture.faction).to_owned(),
                mode: capture.mode,
                elapsed: Some(capture.elapsed_seconds),
                image: capture.image,
                ..SavePreview::default()
            }
        });
        let Some(host) = self.gpui_menu.as_mut() else {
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
