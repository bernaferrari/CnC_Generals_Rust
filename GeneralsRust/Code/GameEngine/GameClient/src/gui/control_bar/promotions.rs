//! The promotion screen, where the player spends science points
//! (ControlBar.cpp:143-485).

use super::{ButtonPress, CommandButton, ControlBar, ScienceButtonState};
use game_engine::common::ini::ini_command_button::map_gui_command_to_command_type;
use game_engine::common::message_stream::CommandType;

/// Something outside the bar asks for the screen before its next frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromotionScreenRequest {
    Hide,
    Toggle,
}

/// Rank and purchase buttons of the local player in one frame.
#[derive(Debug, Clone, Default)]
pub struct PromotionFacts {
    /// The buttons of ranks 1, 3 and 8.
    pub rows: [Vec<ScienceButtonState>; 3],
    pub points: i32,
    pub rank: i32,
    pub progress_percent: i32,
}

#[derive(Debug, Clone, Default)]
pub struct PromotionScreen {
    pub is_visible: bool,
    pub rows: [Vec<ScienceButtonState>; 3],
    pub available_points: i32,
    pub rank_level: i32,
    /// Progress to the next rank, from 0 to 1.
    pub experience_progress: f32,
}

impl PromotionScreen {
    pub fn rank_title_label(&self) -> String {
        format!("SCIENCE:Rank{}", self.rank_level)
    }

    pub(super) fn show(&mut self, facts: &PromotionFacts) {
        self.rows.clone_from(&facts.rows);
        self.available_points = facts.points;
        self.rank_level = facts.rank;
        self.experience_progress = facts.progress_percent.clamp(0, 100) as f32 / 100.;
    }
}

impl ControlBar {
    pub fn get_science_state(&self) -> &PromotionScreen {
        &self.promotions
    }

    pub fn hide_purchase_science(&mut self) {
        self.promotions.is_visible = false;
    }

    /// A finished match can close the screen but not open it.
    pub fn toggle_purchase_science(&mut self, game_ending: bool) {
        self.promotions.is_visible = !self.promotions.is_visible && !game_ending;
    }

    /// Scripts can change the points before the next frame arrives.
    pub fn on_rank_or_points_changed(&mut self, purchase_points: i32) {
        self.promotions.available_points = purchase_points;
    }

    pub fn promotion_command(&self, name: &str) -> Option<CommandButton> {
        self.authored_button(name).filter(|button| {
            map_gui_command_to_command_type(&button.command) == CommandType::PurchaseScience
        })
    }

    pub fn press_promotion(&self, name: &str, player_id: u32) -> Option<ButtonPress> {
        if !self.promotions.is_visible || self.observer_mode {
            return None;
        }
        self.promotions.rows.iter().flatten().find(|button| {
            button.command_name == name
                && button.is_enabled
                && !button.is_purchased
                && !button.is_hidden
        })?;
        Some(ButtonPress {
            button: self.promotion_command(name)?,
            player_id,
            casters: Vec::new(),
            passenger: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finished_match_can_close_the_promotion_screen_but_not_open_it() {
        let mut bar = ControlBar::new();
        bar.toggle_purchase_science(true);
        assert!(!bar.get_science_state().is_visible);
        bar.toggle_purchase_science(false);
        assert!(bar.get_science_state().is_visible);
        bar.toggle_purchase_science(true);
        assert!(!bar.get_science_state().is_visible);
    }

    #[test]
    fn a_frame_fills_the_promotion_screen() {
        let mut screen = PromotionScreen::default();
        screen.show(&PromotionFacts { points: 2, rank: 3, progress_percent: 250, ..Default::default() });
        assert_eq!((screen.available_points, screen.rank_level), (2, 3));
        assert_eq!(screen.experience_progress, 1.);
        assert_eq!(screen.rank_title_label(), "SCIENCE:Rank3");
    }
}
