//! Menu state owned by one receiving client.

use super::{
    diplomacy::DiplomacyCallbacks, quit_menu::QuitMenuState, score_screen::ScoreScreenState,
};
use crate::gui::challenge_generals::ChallengeGenerals;
use crate::helpers::PopupMessageData;
use crate::message_stream::command_map::MetaMap;

/// Construction is inert: it publishes nothing and opens nothing.
pub struct MenuManager {
    pub(crate) command_map: MetaMap,
    challenge_generals: ChallengeGenerals,
    diplomacy: DiplomacyCallbacks,
    score: ScoreScreenState,
    quit: QuitMenuState,
    popup: Option<PopupMessageData>,
}

impl Default for MenuManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MenuManager {
    pub fn new() -> Self {
        Self {
            command_map: Default::default(),
            challenge_generals: ChallengeGenerals::new(),
            diplomacy: Default::default(),
            score: Default::default(),
            quit: Default::default(),
            popup: None,
        }
    }

    pub(crate) fn popup_message(&self) -> Option<&PopupMessageData> {
        self.popup.as_ref()
    }

    pub(crate) fn quit_menu_visible(&self) -> bool {
        self.quit.is_visible()
    }

    pub fn diplomacy(&self) -> &DiplomacyCallbacks {
        &self.diplomacy
    }

    pub(crate) fn diplomacy_mut(&mut self) -> &mut DiplomacyCallbacks {
        &mut self.diplomacy
    }

    pub(crate) fn init_challenge_generals(&mut self) {
        self.challenge_generals.init();
    }

    pub fn challenge_generals(&self) -> &ChallengeGenerals {
        &self.challenge_generals
    }

    pub(crate) fn receiving_menus(&mut self) -> MenuCallbackRecipients<'_> {
        MenuCallbackRecipients {
            command_map: &self.command_map,
            challenge_generals: &self.challenge_generals,
            diplomacy: &mut self.diplomacy,
            score: &mut self.score,
            quit: &mut self.quit,
            popup: &mut self.popup,
        }
    }
}

/// Loans of the client's menu fields for one operation.
pub struct MenuCallbackRecipients<'a> {
    pub(crate) command_map: &'a MetaMap,
    pub(crate) challenge_generals: &'a ChallengeGenerals,
    pub(crate) diplomacy: &'a mut DiplomacyCallbacks,
    pub(crate) score: &'a mut ScoreScreenState,
    pub(crate) quit: &'a mut QuitMenuState,
    pub(crate) popup: &'a mut Option<PopupMessageData>,
}

impl MenuCallbackRecipients<'_> {
    pub fn reborrow(&mut self) -> MenuCallbackRecipients<'_> {
        MenuCallbackRecipients {
            command_map: self.command_map,
            challenge_generals: self.challenge_generals,
            diplomacy: &mut *self.diplomacy,
            score: &mut *self.score,
            quit: &mut *self.quit,
            popup: &mut *self.popup,
        }
    }
}
