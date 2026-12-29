//! ReplayMenu.cpp's library and confirmations. Decorated names are GPUI command
//! identifiers only. The receiving Recorder owns compatibility and playback.
use super::{CnCGameEngine, MenuAction, MenuControl, MenuScreen, MenuTextEdit};
use game_client::gui::{
    callbacks::replay_menu::ingress::ReplayMenuReceiver,
    shell::replay_menu::{Color, ReplayListEntry, ReplayMenu},
};

const LIBRARY: &str = "replaymenu.wnd";
const DIALOG: &str = "messagebox.wnd";
const LIST: &str = "ReplayMenu.wnd:ListboxReplayFiles";
const LOAD: &str = "ReplayMenu.wnd:ButtonLoadReplay";
const COPY: &str = "ReplayMenu.wnd:ButtonCopyReplay";
const DELETE: &str = "ReplayMenu.wnd:ButtonDeleteReplay";
const BACK: &str = "ReplayMenu.wnd:ButtonBack";
const YES: &str = "MessageBox.wnd:ButtonYes";
const NO: &str = "MessageBox.wnd:ButtonNo";
const OK: &str = "MessageBox.wnd:ButtonOk";
const CANCEL: &str = "MessageBox.wnd:ButtonCancel";

pub(super) struct Browser {
    menu: ReplayMenu,
    prompt: Option<Prompt>,
}

#[derive(Debug, PartialEq)]
enum Prompt {
    Older(String),
    Delete(String),
    Copy(String),
    Error(String),
}

pub(super) fn button(id: &str, text: String, enabled: bool) -> MenuControl {
    MenuControl::Action {
        action: MenuAction::Press(id.into()),
        alternate: None,
        text,
        enabled,
        selected: None,
        checkbox: false,
    }
}

pub(super) fn screen(layout: &str, controls: Vec<MenuControl>) -> MenuScreen {
    MenuScreen {
        layout: layout.into(),
        controls,
        shell_backdrop: None,
        shell_logo: None,
        campaign_emblems: Default::default(),
        frame_art: None,
        button_art: None,
        options: None,
        elapsed_seconds: None,
        save_mode: None,
        continue_save: None,
        current_save: None,
        save_error: None,
        capacity_warning: None,
    }
}

fn library(
    entries: &[ReplayListEntry],
    selected: i32,
    mut label: impl FnMut(&str, &str) -> String,
) -> MenuScreen {
    let mut controls = vec![MenuControl::ScreenTitle(label(
        "GUI:MainMenuLoadReplay",
        "Load replay",
    ))];
    controls.extend(entries.iter().enumerate().map(|(index, entry)| {
        let detail = [&entry.map, &entry.date, &entry.version]
            .into_iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        MenuControl::ReplayRow {
            action: MenuAction::Select {
                name: LIST.into(),
                index,
            },
            text: entry.name.clone(),
            detail,
            mismatch: entry.color == Color::gray(),
            selected: Some(selected == index as i32),
            enabled: true,
        }
    }));
    let selected = selected >= 0 && (selected as usize) < entries.len();
    controls.extend([
        button(BACK, label("GUI:Back", "Back"), true),
        button(DELETE, label("GUI:Delete", "Delete"), selected),
        button(COPY, label("GUI:CopyReplay", "Copy replay"), selected),
        button(LOAD, label("GUI:LoadReplay", "Load replay"), selected),
    ]);
    screen(LIBRARY, controls)
}

impl Prompt {
    fn screen(&self, mut label: impl FnMut(&str, &str) -> String) -> MenuScreen {
        let (title, question, filename) = match self {
            Self::Older(file) => (
                label("GUI:OlderReplayVersionTitle", "Different game version"),
                label(
                    "GUI:OlderReplayVersion",
                    "This recording may play differently. Continue?",
                ),
                file,
            ),
            Self::Delete(file) => (
                label("GUI:DeleteFile", "Delete replay"),
                label("GUI:AreYouSureDelete", "Delete this recording?"),
                file,
            ),
            Self::Copy(file) => (
                label("GUI:CopyReplay", "Copy replay"),
                label("GUI:AreYouSureCopy", "Copy this recording to the desktop?"),
                file,
            ),
            Self::Error(message) => {
                return screen(
                    DIALOG,
                    vec![
                        MenuControl::ScreenTitle(label("GUI:Error", "Error")),
                        MenuControl::Label(message.clone()),
                        button(OK, label("GUI:Ok", "OK"), true),
                    ],
                );
            }
        };
        let mut controls = vec![
            MenuControl::ScreenTitle(title),
            MenuControl::Label(question),
            MenuControl::ReplayFile {
                filename: filename.clone(),
                destructive: matches!(self, Self::Delete(_)),
            },
        ];
        if matches!(self, Self::Older(_)) {
            controls.extend([
                button(CANCEL, label("GUI:Cancel", "Cancel"), true),
                button(OK, label("GUI:Ok", "OK"), true),
            ]);
        } else {
            controls.extend([
                button(NO, label("GUI:No", "No"), true),
                button(YES, label("GUI:Yes", "Yes"), true),
            ]);
        }
        screen(DIALOG, controls)
    }
}

impl CnCGameEngine {
    pub(super) fn open_native_replay(&mut self) -> Result<(), String> {
        let mut menu = ReplayMenu::new_owned(self.receiving_replay_menu_inputs());
        menu.populate_replay_listbox();
        self.application.gpui_menu
            .as_mut()
            .ok_or("Missing GPUI host")?
            .replay_browser = Some(Browser { menu, prompt: None });
        Ok(())
    }

    pub(super) fn native_replay_screen(&self) -> Option<MenuScreen> {
        let browser = self.application.gpui_menu.as_ref()?.replay_browser.as_ref()?;
        self.control.game_client
            .window_manager_owner_ref()
            .with_manager_ref(|manager| {
                let label = |key: &str, fallback: &str| {
                    let value = manager.fetch_game_text(key);
                    if !value.trim().is_empty() && !value.starts_with("MISSING:") && value != key {
                        value.replace('&', "")
                    } else {
                        fallback.into()
                    }
                };
                Some(match browser.prompt.as_ref() {
                    Some(prompt) => prompt.screen(label),
                    None => library(
                        browser.menu.get_replay_list(),
                        browser.menu.get_selected_index(),
                        label,
                    ),
                })
            })
    }

    pub(super) fn handle_native_replay(
        &mut self,
        layout: &str,
        action: &MenuAction,
        edits: &[MenuTextEdit],
    ) -> Result<bool, String> {
        let Some(host) = self.application.gpui_menu.as_mut() else {
            return Ok(false);
        };
        let Some(browser) = host.replay_browser.as_mut() else {
            return Ok(false);
        };
        if !edits.is_empty() {
            return Ok(true);
        }
        // Bind modal decisions to the captured filename, even for a named
        // replay whose title is identical to the localized "Last replay".
        let filename = match (layout, &browser.prompt, action) {
            (LIBRARY, None, MenuAction::Select { name, index }) if name == LIST => {
                if *index < browser.menu.get_replay_list().len() {
                    browser.menu.set_selected_index(*index as i32);
                }
                return Ok(true);
            }
            (LIBRARY, None, MenuAction::Press(name)) if name == BACK => {
                host.replay_browser = None;
                return Ok(true);
            }
            (LIBRARY, None, MenuAction::Press(name)) => {
                let Ok(filename) = browser.menu.selected_replay_filename() else {
                    return Ok(true);
                };
                match name.as_str() {
                    LOAD => filename,
                    DELETE | COPY => {
                        browser.prompt = Some(if name == DELETE {
                            Prompt::Delete(filename)
                        } else {
                            Prompt::Copy(filename)
                        });
                        return Ok(true);
                    }
                    _ => return Ok(true),
                }
            }
            (DIALOG, Some(Prompt::Older(file)), MenuAction::Press(name)) if name == OK => {
                file.clone()
            }
            (DIALOG, Some(Prompt::Delete(file) | Prompt::Copy(file)), MenuAction::Press(name))
                if name == YES =>
            {
                let delete = matches!(browser.prompt, Some(Prompt::Delete(_)));
                browser.prompt = browser
                    .menu
                    .apply_file_action(file, delete)
                    .err()
                    .map(|error| Prompt::Error(format!("{file}\n{error}")));
                return Ok(true);
            }
            (DIALOG, Some(prompt), MenuAction::Press(name)) => {
                if matches!(
                    (prompt, name.as_str()),
                    (Prompt::Delete(_) | Prompt::Copy(_), NO)
                        | (Prompt::Older(_), CANCEL)
                        | (Prompt::Error(_), OK)
                ) {
                    browser.prompt = None;
                }
                return Ok(true);
            }
            _ => return Ok(true),
        };
        // End all menu borrows before Recorder admission can reset the world.
        if layout == LIBRARY && self.version_differs(&filename) {
            if let Some(browser) = self
                .application.gpui_menu
                .as_mut()
                .and_then(|h| h.replay_browser.as_mut())
            {
                browser.prompt = Some(Prompt::Older(filename));
            }
        } else {
            let result = self.playback_file(filename);
            if let Some(host) = self.application.gpui_menu.as_mut() {
                match result {
                    Ok(()) => host.replay_browser = None,
                    Err(error) => {
                        if let Some(browser) = host.replay_browser.as_mut() {
                            browser.prompt = Some(Prompt::Error(error));
                        }
                    }
                }
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_preserves_selection_and_compatibility_without_windows() {
        let entries = [Color::white(), Color::gray()].map(|color| {
            ReplayListEntry::new(
                "Last replay".into(),
                "12:30".into(),
                "1.04".into(),
                "Bay".into(),
                color,
                "Bay.rep".into(),
            )
        });
        let page = library(&entries, 1, |_, fallback| fallback.into());
        assert!(matches!(&page.controls[2], MenuControl::ReplayRow {
            action: MenuAction::Select { index: 1, .. }, detail, selected: Some(true),
            mismatch: true, enabled: true, ..
        } if detail == "Bay · 12:30 · 1.04"));
        let empty = library(&[], -1, |_, fallback| fallback.into());
        assert_eq!(
            empty
                .controls
                .iter()
                .filter(|item| matches!(item, MenuControl::Action { enabled: true, .. }))
                .count(),
            1
        );
    }

    #[test]
    fn only_delete_marks_the_captured_filename_as_destructive() {
        for (prompt, expected) in [
            (Prompt::Delete("real.rep".into()), true),
            (Prompt::Copy("real.rep".into()), false),
            (Prompt::Older("real.rep".into()), false),
        ] {
            let page = prompt.screen(|_, fallback| fallback.into());
            assert!(
                matches!(&page.controls[2], MenuControl::ReplayFile { filename, destructive }
                if filename == "real.rep" && *destructive == expected)
            );
        }
    }
}
