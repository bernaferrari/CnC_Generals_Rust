//! Native ChallengeMenu.cpp roster. The decorated action IDs retain authored
//! persona indices, including holes left by disabled generals.
use super::{
    ChallengeCard, CnCGameEngine, GENERAL_POSITION, MenuAction, MenuControl, MenuScreen,
    WindowManager, challenge_text,
};
use game_client::gui::{
    callbacks::challenge_menu::launch_native_general,
    challenge_generals::{ChallengeGenerals, GeneralPersona},
    menu_audio::MenuAudioHandle,
    shell::main_menu,
};

const LAYOUT: &str = "challengemenu.wnd";
const PLAY: &str = "ChallengeMenu.wnd:ButtonPlay";
const BACK: &str = "ChallengeMenu.wnd:ButtonBack";

#[derive(Default)]
pub(super) struct GeneralPicker {
    selected: Option<usize>,
    preview: Option<MenuAudioHandle>,
    intro_ticks: u8,
}

pub(super) fn card(
    manager: &WindowManager,
    general: &GeneralPersona,
    index: usize,
    enabled: bool,
    selected: bool,
) -> ChallengeCard {
    let localize = |key: &str| challenge_text(manager, key);
    let title = localize(general.bio_name());
    ChallengeCard {
        name: format!("{GENERAL_POSITION}{index}"),
        enabled,
        selected,
        title: if title.trim().is_empty() {
            format!("General {}", index + 1)
        } else {
            title
        },
        strategy: localize(general.bio_strategy()),
        branch: localize(general.bio_branch()),
        rank: localize(general.bio_rank()),
        portraits: [general.bio_portrait_small(), general.bio_portrait_large()]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        image: None,
    }
}

fn persona(catalog: &ChallengeGenerals, name: &str) -> Option<usize> {
    let suffix = name.strip_prefix(GENERAL_POSITION)?;
    let index = suffix.parse::<usize>().ok()?;
    (suffix == index.to_string()
        && catalog
            .challenge_generals()
            .get(index)?
            .is_starting_enabled())
    .then_some(index)
}

impl GeneralPicker {
    fn screen(&self, manager: &WindowManager, catalog: &ChallengeGenerals) -> MenuScreen {
        let label = |key: &str, fallback: &str| {
            let text = challenge_text(manager, key);
            if text.trim().is_empty() || text == key {
                fallback.to_owned()
            } else {
                text.replace('&', "")
            }
        };
        let button = |id: &str, text: String| MenuControl::Action {
            action: MenuAction::Press(id.into()),
            text,
            alternate: None,
            selected: None,
            enabled: true,
            checkbox: false,
        };
        let cards: Vec<_> = catalog
            .challenge_generals()
            .iter()
            .enumerate()
            .filter(|(_, general)| general.is_starting_enabled())
            .map(|(index, general)| {
                card(manager, general, index, true, self.selected == Some(index))
            })
            .collect();
        let mut controls = vec![
            MenuControl::ScreenTitle(label("GUI:GeneralsChallenge", "Choose your general")),
            button(BACK, label("GUI:Back", "Back")),
        ];
        if cards.iter().any(|card| card.selected) {
            controls.push(button(PLAY, label("GUI:Start", "Start")));
        }
        controls.push(MenuControl::ChallengeRoster(cards));
        MenuScreen {
            layout: LAYOUT.into(),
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
}

impl CnCGameEngine {
    pub(super) fn open_native_general(&mut self, difficulty: u8) -> Result<(), String> {
        self.with_receiving_menu_effects(|effects| {
            main_menu::launch_native_campaign("", difficulty, true, effects)
        })??;
        if let Some(host) = self.application.gpui_menu.as_mut() {
            host.navigation.general = Some(GeneralPicker::default());
        }
        Ok(())
    }

    pub(super) fn native_general_screen(&self) -> Option<MenuScreen> {
        let picker = self.application.gpui_menu.as_ref()?.navigation.general.as_ref()?;
        let catalog = self.control.game_client.challenge_generals();
        self.control.game_client
            .window_manager_owner_ref()
            .with_manager_ref(|manager| {
                manager
                    .modal_window()
                    .is_none()
                    .then(|| picker.screen(manager, catalog))
            })
    }

    pub(super) fn tick_native_general(&mut self) -> Result<(), String> {
        let Some(picker) = self
            .application.gpui_menu
            .as_mut()
            .and_then(|h| h.navigation.general.as_mut())
        else {
            return Ok(());
        };
        // ChallengeMenu.cpp plays the announcer on the tenth roster update.
        if picker.intro_ticks < 10 {
            picker.intro_ticks += 1;
            if picker.intro_ticks == 10 {
                self.with_receiving_menu_effects(|effects| {
                    effects.play_menu_audio("Taunts_GCAnnouncer01");
                })?;
            }
        }
        Ok(())
    }

    pub(super) fn handle_native_general(
        &mut self,
        layout: &str,
        action: &MenuAction,
    ) -> Result<bool, String> {
        if layout != LAYOUT {
            return Ok(false);
        }
        let Some(picker) = self
            .application.gpui_menu
            .as_mut()
            .and_then(|h| h.navigation.general.as_mut())
        else {
            return Ok(false);
        };
        let catalog = self.control.game_client.challenge_generals();
        match action {
            MenuAction::ChallengeHover {
                name,
                entering: true,
            } => {
                if let Some(index) = persona(catalog, name)
                    && picker.selected != Some(index)
                {
                    self.with_receiving_menu_effects(|effects| {
                        effects.play_menu_audio("GUILogoMouseOver");
                    })?;
                }
            }
            MenuAction::Press(name) if name == BACK => {
                let preview = picker.preview.take();
                self.with_receiving_menu_effects(|effects| {
                    if let Some(handle) = preview {
                        effects.stop_menu_audio(handle);
                    }
                    if let Some(manager) = effects.receiving_campaign_manager_mut() {
                        manager.clear_challenge_game_info();
                    }
                })?;
                if let Some(host) = self.application.gpui_menu.as_mut() {
                    host.navigation.general = None;
                }
            }
            MenuAction::Press(name) if name == PLAY => {
                if let Some(index) = picker.selected
                    && self.with_receiving_menu_effects(|effects| {
                        launch_native_general(index, effects)
                    })?
                    && let Some(host) = self.application.gpui_menu.as_mut()
                {
                    host.navigation.general = None;
                }
            }
            MenuAction::Press(name) => {
                if let Some(index) = persona(catalog, name) {
                    let previous = picker.preview.take();
                    let sound = catalog.challenge_generals()[index]
                        .preview_sound()
                        .to_owned();
                    let preview = self.with_receiving_menu_effects(|effects| {
                        if let Some(handle) = previous {
                            effects.stop_menu_audio(handle);
                        }
                        effects.play_menu_audio(&sound)
                    })?;
                    if let Some(picker) = self
                        .application.gpui_menu
                        .as_mut()
                        .and_then(|h| h.navigation.general.as_mut())
                    {
                        picker.preview = preview;
                        picker.selected = Some(index);
                    }
                }
            }
            _ => {}
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roster_needs_no_windows_and_keeps_authored_selection() {
        let manager = WindowManager::new();
        let mut catalog = ChallengeGenerals::new();
        for (index, general) in catalog.challenge_generals_mut().iter_mut().enumerate() {
            general.set_starts_enabled(matches!(index, 2 | 10));
        }
        let mut picker = GeneralPicker::default();
        let before = picker.screen(&manager, &catalog);
        let play = |screen: &MenuScreen| {
            screen.controls.iter().any(|c| {
                matches!(c,
            MenuControl::Action { action: MenuAction::Press(name), .. } if name == PLAY)
            })
        };
        assert!(!play(&before));
        for suffix in ["1", "010", "10x", "99"] {
            assert_eq!(
                persona(&catalog, &format!("{GENERAL_POSITION}{suffix}")),
                None
            );
        }
        picker.selected = persona(&catalog, &format!("{GENERAL_POSITION}10"));
        let after = picker.screen(&manager, &catalog);
        assert!(play(&after));
        let Some(MenuControl::ChallengeRoster(cards)) = after.controls.last() else {
            panic!()
        };
        assert_eq!(cards.len(), 2);
        assert!(!cards[0].selected);
        assert!(cards[1].selected);
        assert_eq!(cards[1].name, "ChallengeMenu.wnd:GeneralPosition10");
        assert!(manager.get_window_list().is_empty());
    }
}
