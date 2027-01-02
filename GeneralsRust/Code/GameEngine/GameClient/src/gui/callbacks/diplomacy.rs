//! The briefing and diplomacy window of one client (Diplomacy.cpp).

use crate::gui::ui_effects::UiEffects;

/// Player status in the diplomacy list.
#[derive(Debug, Clone, PartialEq)]
pub enum PlayerStatus {
    Active,
    Defeated,
    Disconnected,
    Observer,
}

/// One player row.
#[derive(Debug, Clone)]
pub struct PlayerInfo {
    pub name: String,
    pub side: String,
    pub team: i32,
    pub status: PlayerStatus,
    pub is_muted: bool,
    pub is_human: bool,
    pub color: u32,
}

impl Default for PlayerInfo {
    fn default() -> Self {
        Self {
            name: String::new(),
            side: String::new(),
            team: -1,
            status: PlayerStatus::Observer,
            is_muted: false,
            is_human: true,
            color: 0xffff_ffff,
        }
    }
}

/// What the running match reports for the diplomacy window.
#[derive(Clone, Debug)]
pub struct DiplomacyWorldFacts {
    pub input_enabled: bool,
    pub intro_movie: bool,
    pub loading_map: bool,
    pub multiplayer: bool,
    pub local_slot: Option<i32>,
    pub players: std::collections::HashMap<i32, PlayerInfo>,
}

#[derive(Default)]
pub struct DiplomacyCallbacks {
    active: bool,
    briefing_list: Vec<String>,
}

impl DiplomacyCallbacks {
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Military briefing labels, oldest first.
    pub fn briefing_text_list(&self) -> &[String] {
        &self.briefing_list
    }

    /// C++ `UpdateDiplomacyBriefingText`: each label is listed once.
    pub fn update_briefing_text(&mut self, label: &str, clear: bool) {
        if clear {
            self.briefing_list.clear();
        }
        if !label.is_empty() && !self.briefing_list.iter().any(|entry| entry == label) {
            self.briefing_list.push(label.to_string());
        }
    }
}

/// C++ `ToggleDiplomacy`. It never opens during a movie, a load or while a
/// script has disabled input.
pub fn toggle_diplomacy(effects: &mut UiEffects<'_>) -> Result<(), String> {
    super::quit_menu::hide_quit_menu(effects);
    if effects.with_diplomacy(|owner| owner.active) {
        hide_diplomacy(effects);
        return Ok(());
    }
    let world = effects
        .diplomacy_world
        .ok_or("Diplomacy requires the running match")?;
    if world.input_enabled && !world.intro_movie && !world.loading_map {
        effects.with_diplomacy(|owner| owner.active = true);
    }
    Ok(())
}

pub fn hide_diplomacy(effects: &mut UiEffects<'_>) {
    effects.with_diplomacy(|owner| owner.active = false);
}

/// Close the window and forget the briefing of the previous match.
pub fn reset_diplomacy(effects: &mut UiEffects<'_>) {
    effects.with_diplomacy(|owner| *owner = DiplomacyCallbacks::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn briefing_history_tracks_unique_labels_and_reset_clears() {
        let mut owner = DiplomacyCallbacks::default();
        for label in ["SCRIPT:Intro", "SCRIPT:Intro", "", "SCRIPT:Second"] {
            owner.update_briefing_text(label, false);
        }
        assert_eq!(owner.briefing_text_list(), ["SCRIPT:Intro", "SCRIPT:Second"]);
        owner.update_briefing_text("SCRIPT:Replacement", true);
        assert_eq!(owner.briefing_text_list(), ["SCRIPT:Replacement"]);
        owner.update_briefing_text("", true);
        assert!(owner.briefing_text_list().is_empty());
    }

    #[test]
    fn toggle_opens_only_while_input_is_enabled() {
        crate::test_support::ensure_ambient_host();
        let mut world = DiplomacyWorldFacts {
            input_enabled: false,
            intro_movie: false,
            loading_map: false,
            multiplayer: false,
            local_slot: None,
            players: Default::default(),
        };
        UiEffects::with_standalone(|effects| {
            assert!(toggle_diplomacy(effects).is_err());
            for enabled in [false, true] {
                world.input_enabled = enabled;
                effects.with_diplomacy_facts(Some(&world), |effects| {
                    toggle_diplomacy(effects).unwrap();
                    assert_eq!(effects.with_diplomacy(|owner| owner.is_active()), enabled);
                });
            }
            toggle_diplomacy(effects).unwrap();
            assert!(!effects.with_diplomacy(|owner| owner.is_active()));
        });
    }
}
