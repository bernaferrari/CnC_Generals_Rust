//! Offline navigation from MainMenu.cpp. The decorated button names are
//! stable action IDs for keyboard navigation, artwork and the save gallery.
//! No retail window or transition manager is required to build a page.
use super::{MenuAction, MenuControl, MenuScreen};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::cnc_game_engine) enum ShellAction {
    Navigate,
    Multiplayer,
    Continue,
    Options,
    Skirmish,
    Challenge {
        difficulty: u8,
    },
    LoadGame,
    Replay,
    Credits,
    Exit,
    Campaign {
        faction: &'static str,
        difficulty: u8,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::cnc_game_engine) enum NativeShell {
    #[default]
    Main,
    Solo,
    Load,
    Difficulty(Option<&'static str>),
}

#[derive(Clone, Copy)]
enum Target {
    Page(NativeShell),
    Launch(ShellAction),
    Difficulty(u8),
}

struct Button {
    name: &'static str,
    key: &'static str,
    fallback: &'static str,
    target: Target,
}

const fn button(
    name: &'static str,
    key: &'static str,
    fallback: &'static str,
    target: Target,
) -> Button {
    Button {
        name,
        key,
        fallback,
        target,
    }
}

const MAIN: &[Button] = &[
    button(
        "SinglePlayer",
        "GUI:SinglePlayer",
        "Solo Play",
        Target::Page(NativeShell::Solo),
    ),
    button(
        "Multiplayer",
        "GUI:Multiplayer",
        "Multiplayer",
        Target::Launch(ShellAction::Multiplayer),
    ),
    button(
        "LoadReplay",
        "GUI:ReplayMenu",
        "Load",
        Target::Page(NativeShell::Load),
    ),
    button(
        "Options",
        "GUI:Options",
        "Options",
        Target::Launch(ShellAction::Options),
    ),
    button(
        "Credits",
        "GUI:Credits",
        "Credits",
        Target::Launch(ShellAction::Credits),
    ),
    button(
        "Exit",
        "GUI:Exit",
        "Exit",
        Target::Launch(ShellAction::Exit),
    ),
];

const SOLO: &[Button] = &[
    button(
        "USA",
        "GUI:USA",
        "USA",
        Target::Page(NativeShell::Difficulty(Some("USA"))),
    ),
    button(
        "GLA",
        "GUI:GLA",
        "GLA",
        Target::Page(NativeShell::Difficulty(Some("GLA"))),
    ),
    button(
        "China",
        "GUI:CHINA_Caps",
        "China",
        Target::Page(NativeShell::Difficulty(Some("China"))),
    ),
    button(
        "Challenge",
        "GUI:Generals_Challenge",
        "Generals Challenge",
        Target::Page(NativeShell::Difficulty(None)),
    ),
    button(
        "Skirmish",
        "GUI:Skirmish",
        "Skirmish",
        Target::Launch(ShellAction::Skirmish),
    ),
    button(
        "SingleBack",
        "GUI:Back",
        "Back",
        Target::Page(NativeShell::Main),
    ),
];

const LOAD: &[Button] = &[
    button(
        "LoadGame",
        "GUI:MainMenuLoadGame",
        "Load Game",
        Target::Launch(ShellAction::LoadGame),
    ),
    button(
        "Replay",
        "GUI:MainMenuLoadReplay",
        "Load Replay",
        Target::Launch(ShellAction::Replay),
    ),
    button(
        "LoadReplayBack",
        "GUI:Back",
        "Back",
        Target::Page(NativeShell::Main),
    ),
];

const DIFFICULTY: &[Button] = &[
    button("Easy", "GUI:EasyCaps", "Easy", Target::Difficulty(0)),
    button(
        "Medium",
        "GUI:MediumDifficultyCaps",
        "Medium",
        Target::Difficulty(1),
    ),
    button("Hard", "GUI:HardCaps", "Hard", Target::Difficulty(2)),
    button(
        "DiffBack",
        "GUI:Back",
        "Back",
        Target::Page(NativeShell::Solo),
    ),
];

const PREFIX: &str = "MainMenu.wnd:Button";

impl NativeShell {
    fn buttons(self) -> &'static [Button] {
        match self {
            Self::Main => MAIN,
            Self::Solo => SOLO,
            Self::Load => LOAD,
            Self::Difficulty(_) => DIFFICULTY,
        }
    }

    pub(in crate::cnc_game_engine) fn screen(
        self,
        mut fetch: impl FnMut(&str) -> String,
    ) -> MenuScreen {
        let controls = self
            .buttons()
            .iter()
            .map(|button| {
                let label = fetch(button.key);
                let label = label.trim();
                let text =
                    if label.is_empty() || label == button.key || label.starts_with("MISSING:") {
                        button.fallback.to_owned()
                    } else {
                        // Render2DSentence.cpp treats '&' before a visible glyph
                        // as a hotkey marker, preserving literal "Save & Load".
                        label
                            .char_indices()
                            .filter_map(|(i, ch)| {
                                (ch != '&' || !label[i + 1..].starts_with(|next: char| next > ' '))
                                    .then_some(ch)
                            })
                            .collect()
                    };
                MenuControl::Action {
                    action: MenuAction::Press(format!("{PREFIX}{}", button.name)),
                    text,
                    enabled: true,
                    selected: None,
                    alternate: None,
                    checkbox: false,
                }
            })
            .collect();
        MenuScreen {
            layout: "mainmenu.wnd".into(),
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

    pub(in crate::cnc_game_engine) fn press(&mut self, name: &str) -> Option<ShellAction> {
        let id = name.strip_prefix(PREFIX)?;
        // Only the save gallery knows whether a resume slot exists. The
        // receiver validates it again before opening a saved world.
        if *self == Self::Main && id == "Continue" {
            return Some(ShellAction::Continue);
        }
        let button = self.buttons().iter().find(|button| button.name == id)?;
        Some(match button.target {
            Target::Page(next) => {
                *self = next;
                ShellAction::Navigate
            }
            Target::Launch(action) => action,
            Target::Difficulty(difficulty) => match *self {
                Self::Difficulty(Some(faction)) => ShellAction::Campaign {
                    faction,
                    difficulty,
                },
                Self::Difficulty(None) => ShellAction::Challenge { difficulty },
                _ => return None,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(shell: &mut NativeShell, id: &str) -> Option<ShellAction> {
        shell.press(&format!("{PREFIX}{id}"))
    }

    #[test]
    fn native_navigation_honors_scope_and_localization() {
        let mut shell = NativeShell::default();
        let screen = shell.screen(|key| {
            if key == "GUI:SinglePlayer" {
                "&Jouer".into()
            } else if key == "GUI:ReplayMenu" {
                "Saves & Replays".into()
            } else {
                format!("MISSING: '{key}'")
            }
        });
        assert!(
            matches!(&screen.controls[0], MenuControl::Action { text, enabled: true, .. } if text == "Jouer")
        );
        assert!(matches!(
            &screen.controls[1],
            MenuControl::Action { enabled: true, .. }
        ));
        assert!(
            matches!(&screen.controls[2], MenuControl::Action { text, .. } if text == "Saves & Replays")
        );
        assert_eq!(press(&mut shell, "Multiplayer"), Some(ShellAction::Multiplayer));
        assert_eq!(press(&mut shell, "Options"), Some(ShellAction::Options));
        assert_eq!(press(&mut shell, "Continue"), Some(ShellAction::Continue));
        assert_eq!(press(&mut shell, "LoadReplay"), Some(ShellAction::Navigate));
        assert_eq!(press(&mut shell, "Continue"), None);
        assert_eq!(press(&mut shell, "LoadGame"), Some(ShellAction::LoadGame));
        assert_eq!(press(&mut shell, "Replay"), Some(ShellAction::Replay));
        let screen = shell.screen(|_| String::new());
        let Some(MenuControl::Action {
            action: MenuAction::Press(back),
            ..
        }) = screen.controls.last()
        else {
            panic!("missing back button")
        };
        assert_eq!(shell.press(back), Some(ShellAction::Navigate));
        assert_eq!(shell, NativeShell::Main);
        assert_eq!(shell.press(back), None);
    }

    #[test]
    fn difficulty_is_local_to_the_selected_solo_game() {
        let mut shell = NativeShell::default();
        press(&mut shell, "SinglePlayer");
        for faction in ["USA", "GLA", "China", "Challenge"] {
            assert_eq!(press(&mut shell, faction), Some(ShellAction::Navigate));
            assert_eq!(press(&mut shell, "Skirmish"), None);
            for (choice, difficulty) in [("Easy", 0), ("Medium", 1), ("Hard", 2)] {
                let expected = if faction == "Challenge" {
                    ShellAction::Challenge { difficulty }
                } else {
                    ShellAction::Campaign {
                        faction,
                        difficulty,
                    }
                };
                assert_eq!(press(&mut shell, choice), Some(expected));
            }
            assert_eq!(press(&mut shell, "DiffBack"), Some(ShellAction::Navigate));
            assert_eq!(press(&mut shell, "Easy"), None);
        }
        assert_eq!(press(&mut shell, "Skirmish"), Some(ShellAction::Skirmish));
        assert_eq!(press(&mut shell, "SingleBack"), Some(ShellAction::Navigate));
        assert_eq!(shell, NativeShell::Main);
    }
}
