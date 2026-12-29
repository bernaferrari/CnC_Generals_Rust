//! Post-match GPUI keeps an immutable report across the outgoing world reset.
//! A save prompt owns the replay list and captures its destination before confirmation.
use super::{
    CnCGameEngine, GameState, MenuAction, MenuControl, MenuScreen, MenuTextEdit,
    native_replay::{button, screen},
};
use crate::gpui_menu::{MenuText, score::ScoreSummary};
use game_client::gui::{
    callbacks::score_screen::{ScoreScreenAcademySnapshot, native},
    gadgets::text::ValidationMode,
    shell::replay_menu::{ReplayMenu, ReplayMenuInputs},
};

const REPORT: &str = "scorescreen.wnd";
const POPUP: &str = "popupreplay.wnd";
const ALERT: &str = "messagebox.wnd";
const EXIT: &str = "ScoreScreen.wnd:ButtonOk";
const NEXT: &str = "ScoreScreen.wnd:ButtonContinue";
const REPLAY: &str = "ScoreScreen.wnd:ButtonSaveReplay";
const NAME: &str = "PopupReplay.wnd:TextEntryReplayName";
const LIST: &str = "PopupReplay.wnd:ListboxGames";
const SAVE: &str = "PopupReplay.wnd:ButtonSave";
const BACK: &str = "PopupReplay.wnd:ButtonBack";
const OK: &str = "MessageBox.wnd:ButtonOk";
const CANCEL: &str = "MessageBox.wnd:ButtonCancel";

pub(super) struct Report {
    summary: ScoreSummary,
    replay: Option<ReplayMenuInputs>,
    naming: Option<Naming>,
    pending: bool,
    next: Option<&'static str>,
    saved: bool,
    notice: Option<(&'static str, &'static str)>,
    skirmish: bool,
}

struct Naming {
    library: ReplayMenu,
    name: String,
    alert: Option<Alert>,
}

enum Alert {
    Overwrite(String),
    Failed(String),
}

impl Naming {
    fn screen(&self, inputs: &ReplayMenuInputs) -> MenuScreen {
        if let Some(alert) = &self.alert {
            return screen(
                ALERT,
                match alert {
                    Alert::Overwrite(name) => vec![
                        MenuControl::ScreenTitle("Replace replay".into()),
                        MenuControl::Label("Replace the existing recording?".into()),
                        MenuControl::ReplayFile {
                            filename: format!("{}{}", name, inputs.replay_extension),
                            destructive: true,
                        },
                        button(CANCEL, "Cancel".into(), true),
                        button(OK, "Replace".into(), true),
                    ],
                    Alert::Failed(message) => vec![
                        MenuControl::ScreenTitle("Couldn’t save replay".into()),
                        MenuControl::Label(message.clone()),
                        button(OK, "OK".into(), true),
                    ],
                },
            );
        }
        let mut controls = vec![
            MenuControl::ScreenTitle("Save replay".into()),
            MenuControl::Text(MenuText {
                name: NAME.into(),
                label: String::new(),
                value: self.name.clone(),
                placeholder: "Replay name".into(),
                enabled: true,
                max_bytes: 128,
                validation: ValidationMode::None,
            }),
        ];
        controls.extend(
            self.library
                .get_replay_list()
                .iter()
                .enumerate()
                .map(|(index, entry)| MenuControl::ReplayRow {
                    action: MenuAction::Select {
                        name: LIST.into(),
                        index,
                    },
                    text: entry.name.clone(),
                    detail: [entry.map.as_str(), entry.date.as_str()]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · "),
                    mismatch: false,
                    selected: Some(self.library.get_selected_index() == index as i32),
                    enabled: entry.filename
                        != format!("{}{}", inputs.last_replay_filename, inputs.replay_extension),
                }),
        );
        controls.extend([
            button(BACK, "Cancel".into(), true),
            button(SAVE, "Save replay".into(), true),
        ]);
        screen(POPUP, controls)
    }

    fn apply(
        &mut self,
        inputs: &ReplayMenuInputs,
        layout: &str,
        action: &MenuAction,
        edits: &[MenuTextEdit],
    ) -> bool {
        let (name, overwrite) = match (layout, &self.alert, action) {
            (ALERT, Some(Alert::Overwrite(name)), MenuAction::Press(id)) if id == OK => {
                (name.clone(), true)
            }
            (ALERT, Some(_), MenuAction::Press(id)) if id == CANCEL || id == OK => {
                self.alert = None;
                return false;
            }
            (POPUP, None, action) => {
                for edit in edits {
                    if edit.name != NAME || edit.value.len() > 128 {
                        return false;
                    }
                    self.name.clone_from(&edit.value);
                }
                match action {
                    MenuAction::Select { name, index } if name == LIST => {
                        if let Some(entry) = self.library.get_replay_list().get(*index) {
                            self.name.clone_from(&entry.name);
                            self.library.set_selected_index(*index as i32);
                        }
                        return false;
                    }
                    MenuAction::Press(id) if id == SAVE => {}
                    MenuAction::SubmitText(id) if id == NAME => {}
                    _ => return false,
                }
                (self.name.trim().to_owned(), false)
            }
            _ => return false,
        };
        self.alert = Some(match native::save_replay(inputs, &name, overwrite) {
            Ok(true) => return true,
            Ok(false) => Alert::Overwrite(name),
            Err(error) => Alert::Failed(error.to_string()),
        });
        false
    }
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn open_native_score(
        &mut self,
        snapshot: &ScoreScreenAcademySnapshot,
    ) -> Result<bool, String> {
        if !self.control.game_client.host_presents_startup()
            || !self
                .application.gpui_menu
                .as_ref()
                .is_some_and(|host| host.in_process_mode && !host.classic_buttons)
        {
            return Ok(false);
        }
        let summary = self
            .control.game_client
            .window_manager_owner_ref()
            .with_manager_ref(|manager| ScoreSummary::from_snapshot(snapshot, manager));
        let facts = self.receiving_menu_world_facts();
        // Do not drain host requests recursively during clearGameData.
        self.control.game_client
            .with_receiving_shell(Some(facts), |shell, effects| {
                shell.set_shell_active(true);
                native::begin(snapshot, effects);
            })
            .ok_or("Score report requires the receiving shell")?;
        self.reset_native_navigation();
        let host = self
            .application.gpui_menu
            .as_mut()
            .ok_or("Score report requires the GPUI menu host")?;
        host.score = Some(Report {
            summary,
            replay: if snapshot.is_single_player == Some(true)
                || snapshot.replay_multiplayer.is_some()
            {
                None
            } else {
                snapshot.recorded_replay.clone()
            },
            naming: None,
            pending: true,
            next: None,
            saved: false,
            notice: None,
            skirmish: snapshot.is_skirmish == Some(true) && snapshot.replay_multiplayer.is_none(),
        });
        Ok(true)
    }

    pub(in crate::cnc_game_engine) fn tick_native_score(&mut self) -> Result<(), String> {
        if !self
            .application.gpui_menu
            .as_ref()
            .and_then(|host| host.score.as_ref())
            .is_some_and(|report| report.pending)
        {
            return Ok(());
        }
        let update = self.with_receiving_menu_effects(native::tick)?;
        let checkpoint_failed = update
            .checkpoint
            .is_some_and(|checkpoint| !self.host_save_campaign_checkpoint(checkpoint));
        if let Some(report) = self.application.gpui_menu.as_mut().and_then(|host| host.score.as_mut()) {
            if checkpoint_failed {
                report.notice = Some((
                    "Checkpoint not saved",
                    "You can continue to the next mission. Exiting now will lose your progress.",
                ));
            }
            if let Some((title, remarks)) = update.challenge {
                report.summary.challenge_result(title, remarks);
            }
            report.pending = update.waiting;
            report.next = update.next;
        }
        Ok(())
    }

    pub(super) fn native_score_screen(&self) -> Option<MenuScreen> {
        let report = self.application.gpui_menu.as_ref()?.score.as_ref()?;
        if report.pending {
            return None;
        }
        if let Some((title, body)) = report.notice {
            return Some(screen(
                ALERT,
                vec![
                    MenuControl::ScreenTitle(title.into()),
                    MenuControl::Label(body.into()),
                    button(OK, "OK".into(), true),
                ],
            ));
        }
        if let (Some(naming), Some(inputs)) = (&report.naming, &report.replay) {
            return Some(naming.screen(inputs));
        }
        let mut controls = vec![MenuControl::ScoreSummary(report.summary.clone())];
        if let Some(key) = report.next {
            let fallback = match key {
                "GUI:EndCampaign" => "End campaign",
                "GUI:Retry" => "Retry",
                _ => "Continue",
            };
            let text = self
                .control.game_client
                .window_manager_owner_ref()
                .with_manager_ref(|manager| manager.fetch_game_text(key));
            controls.push(button(
                NEXT,
                if text.is_empty() || text.starts_with("MISSING:") || text == key {
                    fallback.into()
                } else {
                    text.replace('&', "")
                },
                true,
            ));
        } else if report.skirmish {
            controls.push(button(NEXT, "Play again".into(), true));
        }
        if report.replay.is_some() {
            controls.push(button(
                REPLAY,
                if report.saved {
                    "Replay saved"
                } else {
                    "Save replay"
                }
                .into(),
                true,
            ));
        }
        controls.push(button(EXIT, "Exit".into(), true));
        Some(screen(REPORT, controls))
    }

    pub(super) fn handle_native_score(
        &mut self,
        layout: &str,
        action: &MenuAction,
        edits: &[MenuTextEdit],
    ) -> Result<bool, String> {
        let Some(report) = self.application.gpui_menu.as_mut().and_then(|host| host.score.as_mut()) else {
            return Ok(false);
        };
        if report.pending {
            return Ok(true);
        }
        if report.notice.is_some() {
            if layout == ALERT && matches!(action, MenuAction::Press(id) if id == OK) {
                report.notice = None;
            }
            return Ok(true);
        }
        if let (Some(naming), Some(inputs)) = (&mut report.naming, &report.replay) {
            if layout == POPUP
                && naming.alert.is_none()
                && matches!(action,MenuAction::Press(id) if id==BACK)
            {
                report.naming = None;
            } else if naming.apply(inputs, layout, action, edits) {
                report.saved = true;
                report.naming = None;
            }
            return Ok(true);
        }
        let MenuAction::Press(id) = action else {
            return Ok(true);
        };
        if layout != REPORT {
            return Ok(true);
        }
        if id == REPLAY {
            if let Some(inputs) = &report.replay {
                let mut library = ReplayMenu::new_owned(inputs.clone());
                library.populate_replay_listbox();
                report.naming = Some(Naming {
                    library,
                    name: String::new(),
                    alert: None,
                });
            }
            return Ok(true);
        }
        if id != EXIT && id != NEXT {
            return Ok(true);
        }
        let skirmish = id == NEXT && report.skirmish;
        let advance = id == NEXT && report.next.is_some_and(|key| key != "GUI:EndCampaign");
        if advance && !game_client::cd_check::is_first_cd_present() {
            report.notice = Some((
                "Game data unavailable",
                "Check the installation before continuing this campaign.",
            ));
            return Ok(true);
        }
        if let Some(host) = self.application.gpui_menu.as_mut() {
            host.score = None;
        }
        self.set_runtime_host_ui_screen_override(None);
        self.with_receiving_menu_effects(|effects| native::leave(effects, advance))?;
        if !advance {
            if self.get_state() != GameState::Menu {
                self.transition_to_state(GameState::Menu)?;
            } else {
                self.show_shell_menu()?;
            }
            if skirmish {
                self.open_native_skirmish()?;
            }
        }
        Ok(true)
    }
}
