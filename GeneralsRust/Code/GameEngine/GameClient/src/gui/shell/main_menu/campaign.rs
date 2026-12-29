//! Native and classic menu campaign launch, including difficulty and disc checks.

use super::*;

/// MainMenu.cpp separates selecting a side from committing its difficulty.
/// A native challenge prepares GameInfo for the general picker. Ordinary
/// campaigns can enqueue their first mission immediately.
pub fn launch_native_campaign(
    side: &str,
    difficulty: u8,
    challenge: bool,
    effects: &mut WindowEventEffects<'_>,
) -> Result<(), String> {
    launch_campaign_from_profile(side, difficulty, challenge, effects, "Options.ini")
}

fn launch_campaign_from_profile(
    side: &str,
    difficulty: u8,
    challenge: bool,
    effects: &mut WindowEventEffects<'_>,
    profile: &str,
) -> Result<(), String> {
    let diff = match difficulty {
        0 => GameDifficulty::Easy,
        1 => GameDifficulty::Normal,
        2 => GameDifficulty::Hard,
        _ => return Err("Unknown campaign difficulty".into()),
    };
    if effects.menu_lifecycle_pending() {
        return Ok(());
    }
    if effects.menu_host.is_none() || effects.menu_world.is_none() {
        return Err("Campaign host unavailable".into());
    }
    if !MainMenu::is_first_cd_present() {
        return Err(MainMenuError::CDCheckFailed.to_string());
    }
    let manager = effects
        .campaign_manager
        .as_deref_mut()
        .ok_or_else(|| "Campaign manager unavailable".to_string())?;
    if !challenge {
        let valid = matches!(side, "USA" | "GLA" | "China")
            && manager
                .find_campaign(side)
                .and_then(|campaign| campaign.get_next_mission(None))
                .is_some_and(|mission| !mission.map_name.is_empty());
        if !valid {
            return Err(format!("Missing first mission for {side}"));
        }
        manager.set_campaign(side);
    }
    manager.set_game_difficulty(MainMenu::to_campaign_difficulty(diff));
    MainMenu::record_campaign_difficulty(diff, effects, profile);
    if challenge {
        if let Some(manager) = effects.campaign_manager.as_deref_mut() {
            manager.init_challenge_game_info();
        }
    } else {
        let descriptor = MainMenu::campaign_descriptor(effects)
            .ok_or_else(|| MainMenuError::CampaignNotSelected.to_string())?;
        effects.request_menu_host(MenuHostRequest::StartCampaign {
            descriptor,
            clear_previous: effects.menu_world().in_game,
            source: MenuLaunchSource::MainMenu,
        });
    }
    Ok(())
}

impl MainMenu {
    pub(super) fn to_campaign_difficulty(diff: GameDifficulty) -> CampaignDifficulty {
        match diff {
            GameDifficulty::Easy => CampaignDifficulty::Easy,
            GameDifficulty::Normal => CampaignDifficulty::Normal,
            GameDifficulty::Hard => CampaignDifficulty::Hard,
        }
    }

    /// Setup game start
    /// Port of setupGameStart() - C++ lines 253-273
    fn setup_game_start(
        state: &mut MainMenuState,
        map_name: &str,
        diff: GameDifficulty,
        effects: &mut WindowEventEffects<'_>,
        mut selected: Option<&mut crate::gui::game_window::GameWindow>,
    ) {
        let Some(campaign_manager) = effects.campaign_manager.as_deref_mut() else {
            return;
        };
        campaign_manager.set_game_difficulty(Self::to_campaign_difficulty(diff));

        if state.launch_challenge_menu {
            state.campaign_selected = true;
            Self::queue_action(
                state,
                PendingMainMenuAction::PushShellScreen("Menus/ChallengeMenu.wnd"),
            );
            Self::queue_action(
                state,
                PendingMainMenuAction::ReverseTransitionGroup("MainMenuDifficultyMenuTraining"),
            );
            log::info!("Launching challenge menu with difficulty: {:?}", diff);
        } else {
            state.start_game = true;
            // Shell menus retain the INI GlobalData Arc, while AuthorityOnly Main
            // consumes NewGame from the runtime GlobalData singleton. C++ had one
            // TheWritableGlobalData, so keep the selected campaign map coherent in
            // both residences before the reverse animation can emit NewGame.
            let pending_file = map_name.to_string();
            if let Some(data) = get_global_data() {
                data.write().pending_file = pending_file.clone();
            }
            runtime_global_data::write().files.pending_file = pending_file;
            Self::queue_action(state, PendingMainMenuAction::ReverseAnimateWindow);
            Self::transition_set_group("FadeWholeScreen", false, effects, selected.as_deref_mut());
            log::info!("Starting game: {} with difficulty: {:?}", map_name, diff);
        }
    }

    /// Public wrapper used by external menu callbacks that must follow
    /// MainMenu::setupGameStart behavior (for example DifficultySelect popup flow).
    pub fn setup_game_start_from_callback(
        &mut self,
        map_name: &str,
        diff: GameDifficulty,
        effects: &mut WindowEventEffects<'_>,
    ) {
        let mut state = &mut self.state;
        Self::setup_game_start(&mut state, map_name, diff, effects, None);
    }

    fn record_campaign_difficulty(
        diff: GameDifficulty,
        effects: &mut WindowEventEffects<'_>,
        profile: &str,
    ) {
        let mut prefs = UserPreferences::new();
        let _ = prefs.load(profile);
        prefs.set_int("CampaignDifficulty", diff as i32);
        let _ = prefs.write();
        effects.request_menu_host(MenuHostRequest::SetDifficulty(diff as i32));
    }

    /// Prepare campaign game
    /// Port of prepareCampaignGame() - C++ lines 275-286
    fn prepare_campaign_game(
        state: &mut MainMenuState,
        diff: GameDifficulty,
        effects: &mut WindowEventEffects<'_>,
        mut selected: Option<&mut crate::gui::game_window::GameWindow>,
    ) {
        state.dont_allow_transitions = true;
        let map_name = {
            let Some(campaign_manager) = effects.campaign_manager.as_deref_mut() else {
                return;
            };
            campaign_manager.set_game_difficulty(Self::to_campaign_difficulty(diff));
            campaign_manager.get_current_map().unwrap_or_default()
        };
        Self::record_campaign_difficulty(diff, effects, "Options.ini");

        state.button_pushed = false;
        Self::transition_reverse(
            "MainMenuDifficultyMenuBack",
            effects,
            selected.as_deref_mut(),
        );
        // C++ setupGameStart(TheCampaignManager->getCurrentMap(), diff)
        // even when the map string is empty (Challenge uses launchChallengeMenu).
        Self::setup_game_start(state, &map_name, diff, effects, selected.as_deref_mut());

        log::info!("Preparing campaign game with difficulty: {:?}", diff);
    }

    fn run_campaign_start_after_cd_check(
        &mut self,
        diff: GameDifficulty,
        effects: &mut WindowEventEffects<'_>,
        mut selected: Option<&mut crate::gui::game_window::GameWindow>,
    ) {
        let mut state = &mut self.state;
        Self::prepare_campaign_game(&mut state, diff, effects, selected.as_deref_mut());
    }

    fn retry_campaign_start_after_cd_check(
        &mut self,
        diff: GameDifficulty,
        effects: &mut WindowEventEffects<'_>,
        mut selected: Option<&mut crate::gui::game_window::GameWindow>,
    ) -> ExMessageBoxReturnType {
        self.retry_campaign_start_after_cd_check_with_status(
            diff,
            Self::is_first_cd_present(),
            effects,
            selected.as_deref_mut(),
        )
    }

    pub(super) fn retry_campaign_start_after_cd_check_with_status(
        &mut self,
        diff: GameDifficulty,
        cd_present: bool,
        effects: &mut WindowEventEffects<'_>,
        mut selected: Option<&mut crate::gui::game_window::GameWindow>,
    ) -> ExMessageBoxReturnType {
        if !cd_present {
            return ExMessageBoxReturnType::KeepOpen;
        }

        self.run_campaign_start_after_cd_check(diff, effects, selected.as_deref_mut());
        ExMessageBoxReturnType::Close
    }

    fn cancel_campaign_start_after_cd_check(&mut self) {
        let mut state = &mut self.state;
        state.button_pushed = false;
    }

    fn is_first_cd_present() -> bool {
        // C++ IsFirstCDPresent (CDCheck.h) — not launcher copy-protection.
        crate::cd_check::is_first_cd_present()
    }

    /// Check CD before starting campaign
    /// Port of checkCDBeforeCampaign() - C++ lines 323-335
    pub(super) fn check_cd_before_campaign(
        state: &mut MainMenuState,
        diff: GameDifficulty,
        effects: &mut WindowEventEffects<'_>,
        mut selected: Option<&mut crate::gui::game_window::GameWindow>,
    ) {
        if !Self::is_first_cd_present() {
            state.button_pushed = false;
            effects
                .pending_main_menu_actions
                .push((PendingMainMenuAction::CampaignCdDialog(diff), None));
            return;
        }

        Self::prepare_campaign_game(state, diff, effects, selected.as_deref_mut());
        log::info!("Checking CD before campaign start");
    }

    pub(super) fn show_campaign_cd_dialog(
        diff: GameDifficulty,
        effects: &mut WindowEventEffects<'_>,
    ) {
        let ok: ExtendedMessageBoxFunc = Box::new(move |_user_data, effects| {
            effects.with_main_menu(|menu, effects| {
                menu.retry_campaign_start_after_cd_check(diff, effects, None)
            })
        });
        let cancel: ExtendedMessageBoxFunc = Box::new(|_user_data, effects| {
            effects.with_main_menu(|menu, _| menu.cancel_campaign_start_after_cd_check());
            ExMessageBoxReturnType::Close
        });
        let _ = effects.with_manager(|manager, effects| {
            ex_message_box_ok_cancel(
                &crate::game_text::GameText::fetch("GUI:InsertCDPrompt"),
                &crate::game_text::GameText::fetch("GUI:InsertCDMessage"),
                None,
                Some(ok),
                Some(cancel),
                manager,
                effects,
            )
        });
    }

    fn campaign_descriptor(
        effects: &WindowEventEffects<'_>,
    ) -> Option<HostCampaignLaunchDescriptor> {
        let campaign_manager = effects.campaign_manager.as_deref()?;
        let (difficulty, rank_points, campaign_name, campaign_player_faction, map_name) = {
            let campaign = campaign_manager.get_current_campaign();
            (
                campaign_manager.get_game_difficulty() as i32,
                campaign_manager.get_rank_points(),
                campaign
                    .map(|campaign| campaign.name.clone())
                    .unwrap_or_default(),
                campaign
                    .map(|campaign| campaign.player_faction_name.clone())
                    .unwrap_or_default(),
                campaign_manager.get_current_map().unwrap_or_default(),
            )
        };
        // C++ has one GameInfo/GlobalData path from MainMenu through
        // GameLogic.  Main's AuthorityOnly host needs the same campaign
        // identity at the moment this exact MSG_NEW_GAME is enqueued; a later
        // HUD faction is not a valid substitute.  Normal campaigns do not
        // select a challenge template here.
        Some(HostCampaignLaunchDescriptor {
            map_name,
            campaign_name,
            campaign_player_faction,
            is_challenge: false,
            game_info_starting_cash: None,
            player_template_name: None,
            player_template_index: None,
            game_mode_code: generals_game_domain::primitives::GAME_SINGLE_PLAYER,
            difficulty_code: difficulty,
            rank_points,
            max_fps: None,
        })
    }

    /// Do game start
    /// Port of doGameStart() - C++ lines 306-321
    pub(super) fn do_game_start(
        state: &mut MainMenuState,
        layout: &dyn std::any::Any,
        effects: &mut WindowEventEffects<'_>,
    ) -> MainMenuResult<()> {
        state.start_game = false;

        let Some(descriptor) = Self::campaign_descriptor(effects) else {
            return Ok(());
        };
        let clear_previous = effects.menu_world().in_game;
        let source_layout = layout
            .downcast_ref::<ManagerWindowLayout>()
            .and_then(|layout| layout.get_first_window())
            .and_then(|window| window.borrow().get_layout())
            .map(|layout| Rc::downgrade(&layout));
        Self::queue_action(
            state,
            PendingMainMenuAction::StartCampaign(QueuedMenuHostRequest::from_wnd_campaign_launch(
                descriptor,
                clear_previous,
                source_layout,
            )),
        );
        log::info!("Starting new game");
        Ok(())
    }
}
