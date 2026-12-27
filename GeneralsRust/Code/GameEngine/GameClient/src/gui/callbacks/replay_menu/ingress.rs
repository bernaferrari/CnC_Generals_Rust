//! Replay admission owns its source identity and holds no window/tree loan.
use super::*;
use std::rc::Weak;

#[derive(Debug)]
pub struct ReplayPlayback {
    filename: String,
    parent: Option<Weak<RefCell<GameWindow>>>,
    owner: crate::gui::window_manager::WindowManagerReceipt,
}
impl ReplayPlayback {
    pub(crate) fn captured(
        filename: String,
        parent: Option<Weak<RefCell<GameWindow>>>,
        owner: crate::gui::window_manager::WindowManagerReceipt,
    ) -> Self {
        Self {
            filename,
            parent,
            owner,
        }
    }
    pub fn filename(&self) -> &str {
        &self.filename
    }
    /// ReplayMenu.cpp412–417/474–479/542–547 hide after playback even on failure.
    pub fn playback(self, receiver: &mut dyn ReplayMenuReceiver) -> Result<(), String> {
        let result = receiver.playback_file(self.filename);
        if let Some(parent) = self.parent {
            self.owner.hide_registered_window(parent);
        }
        result
    }
}

/// UI delivery belongs to the receiving application, just like replay admission.
/// Headless receivers explicitly reject unsupported UI actions.
pub trait ReplayMenuReceiver {
    fn version_differs(&mut self, filename: &str) -> bool;
    fn playback_file(&mut self, filename: String) -> Result<(), String>;
    fn confirm_older(&mut self, _playback: ReplayPlayback) -> Result<(), String> {
        Err("replay confirmation requires receiving UI".into())
    }
    fn no_selection(&mut self) -> Result<(), String> {
        Err("replay selection feedback requires receiving UI".into())
    }
    fn confirm_restart(&mut self) -> Result<(), String> {
        Err("replay restart confirmation requires receiving UI".into())
    }
    fn restart(&mut self) -> Result<(), String>;
}
#[derive(Debug)]
pub enum ReplayMenuStep {
    CheckVersion(ReplayPlayback),
    Playback(ReplayPlayback),
    Restart,
    ConfirmRestart,
    NoSelection,
}
impl ReplayMenuStep {
    pub(crate) fn complete_compatibility(
        self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let result = self.complete(&mut CompatibilityReplayReceiver { effects });
        if let Err(error) = result {
            effects.with_manager(|manager, effects| {
                let _ = message_box_ok(
                    &GameText::fetch("GUI:Error"),
                    &error,
                    None,
                    manager,
                    effects,
                );
            });
        }
    }
    /// Same admitted operation, after the selected Window and manager loan end.
    pub fn complete(self, receiver: &mut dyn ReplayMenuReceiver) -> Result<(), String> {
        match self {
            Self::CheckVersion(playback) if receiver.version_differs(playback.filename()) => {
                receiver.confirm_older(playback)
            }
            Self::CheckVersion(playback) | Self::Playback(playback) => playback.playback(receiver),
            Self::Restart => receiver.restart(),
            Self::ConfirmRestart => receiver.confirm_restart(),
            Self::NoSelection => receiver.no_selection(),
        }
    }
}

pub struct ReplayMenuOperation {
    pending: Option<ReplayMenuStep>,
    allow_offline_restart: bool,
    owner: crate::gui::window_manager::WindowManagerReceipt,
}
impl ReplayMenuOperation {
    /// Supplied from the driving host's actual non-network mode. Multiplayer
    /// surrender remains its separate callback and never enters this route.
    pub fn new(
        allow_offline_restart: bool,
        owner: crate::gui::window_manager::WindowManagerReceipt,
    ) -> Self {
        Self {
            pending: None,
            owner,
            allow_offline_restart,
        }
    }
    pub(crate) fn allow_offline_restart(&self) -> bool {
        self.allow_offline_restart
    }
    pub(crate) fn capture_restart(&mut self) {
        self.pending = Some(ReplayMenuStep::ConfirmRestart);
    }

    pub fn take(&mut self) -> Option<ReplayMenuStep> {
        self.pending.take()
    }

    pub(crate) fn capture_menu(
        &mut self,
        manager: &mut crate::gui::window_manager::WindowManager,
        direct: bool,
    ) {
        let Some(state) = manager.replay_menu.as_ref() else {
            log::warn!("native ReplayMenu requires receiving application policy before init");
            return;
        };
        let mut state = state.borrow_mut();
        sync_selected_index(&mut state);
        match state.menu.selected_replay_filename() {
            Ok(filename) => {
                let playback = ReplayPlayback {
                    filename,
                    parent: state.parent.clone(),
                    owner: self.owner.clone(),
                };
                self.pending = Some(if direct {
                    ReplayMenuStep::Playback(playback)
                } else {
                    ReplayMenuStep::CheckVersion(playback)
                });
            }
            Err(_) => {
                // Dialog creation re-enters the manager, so defer only the
                // owned domain response until the outer loan has ended.
                self.pending = Some(ReplayMenuStep::NoSelection);
            }
        }
    }

    /// Native dialog decisions run at the selected notification while the
    /// actual manager is explicitly borrowed. Only playback/YES returns to
    /// Main after this loan; no ambient manager is rediscovered by completion.
    pub(crate) fn complete_ui_in(
        &mut self,
        manager: &mut crate::gui::window_manager::WindowManager,
        version: Option<&mut dyn FnMut(&str) -> bool>,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.pending = match self.pending.take() {
            Some(ReplayMenuStep::CheckVersion(playback)) => {
                if let Some(version) = version {
                    if version(playback.filename()) {
                        super::super::message_box::replay_version_confirmation_in(
                            manager, playback, effects,
                        );
                        None
                    } else {
                        Some(ReplayMenuStep::Playback(playback))
                    }
                } else {
                    log::warn!("native replay Load has no receiving Recorder version capability");
                    None
                }
            }
            Some(ReplayMenuStep::NoSelection) => {
                super::super::message_box::replay_no_selection_in(manager, effects);
                None
            }
            Some(ReplayMenuStep::ConfirmRestart) => {
                super::super::message_box::restart_confirmation_in(manager, effects);
                None
            }
            other => other,
        };
    }

    pub(crate) fn capture_confirmation(&mut self, owner: &GameWindow) {
        self.pending = owner
            .get_user_data::<std::rc::Rc<super::super::message_box::WindowMessageBoxData>>()
            .and_then(|data| data.take_owned_replay());
    }
}

/// Core-only adapter. Its pending step has already left all WND callbacks.
struct CompatibilityReplayReceiver<'a, 'effects> {
    effects: &'a mut crate::gui::game_window::WindowEventEffects<'effects>,
}
impl ReplayMenuReceiver for CompatibilityReplayReceiver<'_, '_> {
    fn version_differs(&mut self, filename: &str) -> bool {
        with_recorder_mut(|recorder| recorder.test_version_playback(filename.into()))
            .and_then(Result::ok)
            .unwrap_or(false)
    }
    fn playback_file(&mut self, filename: String) -> Result<(), String> {
        with_recorder_mut(|recorder| recorder.playback_file(filename))
            .ok_or_else(|| "standalone replay requires configured Recorder".to_string())?
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    fn confirm_older(&mut self, playback: ReplayPlayback) -> Result<(), String> {
        let mut playback = Some(playback);
        let callback: super::super::message_box::MessageBoxFunc = Box::new(move |effects| {
            if let Some(playback) = playback.take() {
                effects.queue_compatibility_replay(ReplayMenuStep::Playback(playback));
            }
        });
        self.effects.with_manager(|manager, effects| {
            let _ = super::super::message_box::message_box_ok_cancel(
                &GameText::fetch("GUI:OlderReplayVersionTitle"),
                &GameText::fetch("GUI:OlderReplayVersion"),
                Some(callback),
                None,
                manager,
                effects,
            );
        });
        Ok(())
    }
    fn no_selection(&mut self) -> Result<(), String> {
        self.effects.with_manager(|manager, effects| {
            let _ = message_box_ok(
                &GameText::fetch("GUI:NoFileSelected"),
                &GameText::fetch("GUI:PleaseSelectAFile"),
                None,
                manager,
                effects,
            );
        });
        Ok(())
    }
    fn confirm_restart(&mut self) -> Result<(), String> {
        let callback: super::super::message_box::MessageBoxFunc =
            Box::new(|effects| effects.queue_compatibility_replay(ReplayMenuStep::Restart));
        self.effects.with_manager(|manager, effects| {
            let _ = super::super::message_box::message_box_yes_no(
                &GameText::fetch("GUI:RestartConfirmationTitle"),
                &GameText::fetch("GUI:RestartConfirmation"),
                Some(callback),
                None,
                manager,
                effects,
            );
        });
        Ok(())
    }
    fn restart(&mut self) -> Result<(), String> {
        Err("Core replay requires an explicit receiving restart service".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Receiver {
        files: Vec<String>,
        version_queries: Vec<String>,
        playback_error: Option<String>,
    }
    impl ReplayMenuReceiver for Receiver {
        fn version_differs(&mut self, filename: &str) -> bool {
            self.version_queries.push(filename.into());
            false
        }
        fn playback_file(&mut self, filename: String) -> Result<(), String> {
            self.files.push(filename);
            self.playback_error.take().map_or(Ok(()), Err)
        }
        fn restart(&mut self) -> Result<(), String> {
            panic!("unexpected restart")
        }
    }
    #[test]
    fn captured_filename_survives_other_menu_and_parent_reset() {
        crate::test_support::ensure_ambient_host();
        let owner_a = crate::gui::window_manager::WindowManagerOwner::new();
        let owner_b = crate::gui::window_manager::WindowManagerOwner::new();
        let parent_a = owner_a.with_manager(|manager| {
            manager
                .test_create_window(None, 0, 0, 40, 20)
                .expect("parent_a")
        });
        let parent_b = owner_b.with_manager(|manager| {
            manager
                .test_create_window(None, 0, 0, 40, 20)
                .expect("parent_b")
        });
        let first = ReplayPlayback::captured(
            "A.rep".into(),
            Some(Rc::downgrade(&parent_a)),
            owner_a.downgrade(),
        );
        let second = ReplayPlayback::captured(
            "B.rep".into(),
            Some(Rc::downgrade(&parent_b)),
            owner_b.downgrade(),
        );
        drop(parent_a);
        drop(owner_a);
        let mut receiver = Receiver::default();
        second.playback(&mut receiver).unwrap();
        first.playback(&mut receiver).unwrap();
        assert_eq!(receiver.files, ["B.rep", "A.rep"]);
        assert!(parent_b.borrow().is_hidden());
    }
    #[test]
    fn failed_playback_call_still_hides_only_captured_parent() {
        crate::test_support::ensure_ambient_host();
        // Receiver deliberately admits no successful game: source hides after
        // the call regardless of header Boolean/error, hq-ae0hh.
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let foreign_owner = crate::gui::window_manager::WindowManagerOwner::new();
        let parent = owner.with_manager(|manager| {
            manager
                .test_create_window(None, 0, 0, 40, 20)
                .expect("parent")
        });
        let foreign = foreign_owner.with_manager(|manager| {
            manager
                .test_create_window(None, 0, 0, 40, 20)
                .expect("foreign")
        });
        parent.borrow_mut().hide_without_manager_side_effects(false).unwrap();
        foreign.borrow_mut().hide_without_manager_side_effects(false).unwrap();
        let mut receiver = Receiver {
            playback_error: Some("missing replay".into()),
            ..Default::default()
        };
        let error = ReplayPlayback::captured(
            "missing.rep".into(),
            Some(Rc::downgrade(&parent)),
            owner.downgrade(),
        )
        .playback(&mut receiver)
        .unwrap_err();
        assert_eq!(error, "missing replay");
        assert_eq!(receiver.files, ["missing.rep"]);
        assert!(parent.borrow().is_hidden());
        assert!(!foreign.borrow().is_hidden());
    }
    #[test]
    fn direct_double_click_does_not_add_version_query() {
        crate::test_support::ensure_ambient_host();
        let mut receiver = Receiver::default();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let capture = |name: &str| ReplayPlayback::captured(name.into(), None, owner.downgrade());
        ReplayMenuStep::Playback(capture("direct.rep"))
            .complete(&mut receiver)
            .unwrap();
        assert_eq!(receiver.files, ["direct.rep"]);
        assert!(receiver.version_queries.is_empty());
        ReplayMenuStep::CheckVersion(capture("checked.rep"))
            .complete(&mut receiver)
            .unwrap();
        assert_eq!(receiver.version_queries, ["checked.rep"]);
        assert_eq!(receiver.files, ["direct.rep", "checked.rep"]);
    }
}

#[cfg(test)]
#[path = "policy_refresh_tests.rs"]
mod policy_refresh_tests;
