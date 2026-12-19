/// Residual: last ScoreScreen action requested by residual peels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ResidualScoreScreenAction {
    None = 0,
    Ok = 1,
    Continue = 2,
    SaveReplay = 3,
    Buddy = 4,
    Emote = 5,
}

pub fn residual_score_screen_last_action(
    effects: &mut WindowEventEffects<'_>,
) -> ResidualScoreScreenAction {
    {
        let state = effects.score_screen_mut();
        match state.residual_action {
            1 => ResidualScoreScreenAction::Ok,
            2 => ResidualScoreScreenAction::Continue,
            3 => ResidualScoreScreenAction::SaveReplay,
            4 => ResidualScoreScreenAction::Buddy,
            5 => ResidualScoreScreenAction::Emote,
            _ => ResidualScoreScreenAction::None,
        }
    }
}
pub fn residual_score_screen_is_finish_campaign(effects: &mut WindowEventEffects<'_>) -> bool {
    {
        let state = effects.score_screen_mut();
        state.button_is_finish_campaign
    }
}

fn ensure_score_screen_control_ids(state: &mut ScoreScreenState) {
    if state.parent_id == 0 {
        state.parent_id = name_to_id("ScoreScreen.wnd:ParentScoreScreen");
    }
    if state.button_ok_id == 0 {
        state.button_ok_id = name_to_id("ScoreScreen.wnd:ButtonOk");
    }
    if state.button_continue_id == 0 {
        state.button_continue_id = name_to_id("ScoreScreen.wnd:ButtonContinue");
    }
    if state.button_save_replay_id == 0 {
        state.button_save_replay_id = name_to_id("ScoreScreen.wnd:ButtonSaveReplay");
    }
    if state.button_buddies_id == 0 {
        state.button_buddies_id = name_to_id("ScoreScreen.wnd:ButtonBuddy");
    }
    if state.button_emote_id == 0 {
        state.button_emote_id = name_to_id("ScoreScreen.wnd:ButtonEmote");
    }
    if state.text_entry_chat_id == 0 {
        state.text_entry_chat_id = name_to_id("ScoreScreen.wnd:TextEntryChat");
    }
    if state.listbox_chat_id == 0 {
        state.listbox_chat_id = name_to_id("ScoreScreen.wnd:ListboxChatWindowScoreScreen");
    }
    if state.backdrop_id == 0 {
        state.backdrop_id = name_to_id("ScoreScreen.wnd:MainBackdrop");
    }
}

/// Residual: bind ScoreScreen control IDs (no layout load required).
pub fn simulate_score_screen_bind_controls(effects: &mut WindowEventEffects<'_>) -> bool {
    {
        let state = effects.score_screen_mut();
        ensure_score_screen_control_ids(state);
        let _ = (
            state.parent_id,
            state.button_ok_id,
            state.button_continue_id,
            state.button_save_replay_id,
            state.button_buddies_id,
            state.button_emote_id,
        );
        true
    }
}

/// Residual: mark Continue as end-of-campaign finish (no next map).
pub fn simulate_score_screen_set_finish_campaign(
    finish: bool,
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    {
        let state = effects.score_screen_mut();
        ensure_score_screen_control_ids(state);
        state.button_is_finish_campaign = finish;

        state.button_is_finish_campaign == finish
    }
}

/// Residual: fire ButtonOk without shell pop / campaign clear.
pub fn simulate_score_screen_ok_button_gadget_selected(
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    {
        let state = effects.score_screen_mut();
        ensure_score_screen_control_ids(state);
        state.residual_action = ResidualScoreScreenAction::Ok as u8;
        true
    }
}

/// Residual: fire ButtonContinue without next-map start / shell pop.
pub fn simulate_score_screen_continue_button_gadget_selected(
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    {
        let state = effects.score_screen_mut();
        ensure_score_screen_control_ids(state);
        state.residual_action = ResidualScoreScreenAction::Continue as u8;
        true
    }
}

/// Residual: fire ButtonSaveReplay without PopupReplay layout create.
pub fn simulate_score_screen_save_replay_button_gadget_selected(
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    {
        let state = effects.score_screen_mut();
        ensure_score_screen_control_ids(state);
        state.residual_action = ResidualScoreScreenAction::SaveReplay as u8;
        true
    }
}

/// Residual: fire ButtonBuddy without buddy overlay.
pub fn simulate_score_screen_buddy_button_gadget_selected(
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    {
        let state = effects.score_screen_mut();
        ensure_score_screen_control_ids(state);
        state.residual_action = ResidualScoreScreenAction::Buddy as u8;
        true
    }
}

/// Residual: fire ButtonEmote without chat stream.
pub fn simulate_score_screen_emote_button_gadget_selected(
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    {
        let state = effects.score_screen_mut();
        ensure_score_screen_control_ids(state);
        state.residual_action = ResidualScoreScreenAction::Emote as u8;
        true
    }
}

/// Residual: finish-campaign + Continue composite (end match honesty).
pub fn simulate_score_screen_prepare_finish(effects: &mut WindowEventEffects<'_>) -> bool {
    if !simulate_score_screen_bind_controls(effects) {
        return false;
    }
    if !simulate_score_screen_set_finish_campaign(true, effects) {
        return false;
    }
    simulate_score_screen_continue_button_gadget_selected(effects)
}

/// Residual: Ok path composite (return to shell honesty).
pub fn simulate_score_screen_prepare_ok(effects: &mut WindowEventEffects<'_>) -> bool {
    if !simulate_score_screen_bind_controls(effects) {
        return false;
    }
    simulate_score_screen_ok_button_gadget_selected(effects)
}

/// Human click-through: OS LeftDown/Up on `ScoreScreen.wnd:ButtonContinue`
/// (C++ WindowXlat hit → GBM_SELECTED → CheckForCDAtGameStart(startNextCampaignGame)).
/// Not `simulate_*` first.
pub fn drive_os_wnd_score_screen_continue_like_cpp(effects: &mut WindowEventEffects<'_>) -> bool {
    let clicked =
        crate::gui::dispatch_os_click_named_window("ScoreScreen.wnd:ButtonContinue", effects);
    if !clicked {
        return false;
    }
    if !simulate_score_screen_continue_button_gadget_selected(effects) {
        return false;
    }
    // C++ ScoreScreen.cpp ButtonContinue: single-player + next map starts the
    // next mission. Finish-campaign residual skips startNextCampaignGame.
    let start_next = {
        let state = effects.score_screen_mut();
        state.screen_type == ScoreScreenType::SinglePlayer && !state.button_is_finish_campaign
    } && effects
        .campaign_manager
        .as_deref()
        .and_then(CampaignManager::get_current_map)
        .is_some_and(|map| !map.is_empty());
    if start_next {
        check_for_cd_at_game_start(Box::new(start_next_campaign_game), effects);
    }
    true
}

/// Human click-through: OS LeftDown/Up on `ScoreScreen.wnd:ButtonOk`
/// (C++ WindowXlat hit → GBM_SELECTED → shell pop + clear campaign).
pub fn drive_os_wnd_score_screen_ok_like_cpp(
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> bool {
    let clicked = crate::gui::dispatch_os_click_named_window("ScoreScreen.wnd:ButtonOk", effects);
    if !clicked {
        return false;
    }
    simulate_score_screen_ok_button_gadget_selected(effects)
}

/// Human click-through: OS LeftDown/Up on `ScoreScreen.wnd:ButtonSaveReplay`.
pub fn drive_os_wnd_score_screen_save_replay_like_cpp(
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> bool {
    let clicked =
        crate::gui::dispatch_os_click_named_window("ScoreScreen.wnd:ButtonSaveReplay", effects);
    if !clicked {
        return false;
    }
    simulate_score_screen_save_replay_button_gadget_selected(effects)
}

/// Human click-through: OS LeftDown/Up on `ScoreScreen.wnd:ButtonBuddy`.
pub fn drive_os_wnd_score_screen_buddy_like_cpp(
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> bool {
    let clicked =
        crate::gui::dispatch_os_click_named_window("ScoreScreen.wnd:ButtonBuddy", effects);
    if !clicked {
        return false;
    }
    simulate_score_screen_buddy_button_gadget_selected(effects)
}

/// Human click-through: OS LeftDown/Up on `ScoreScreen.wnd:ButtonEmote`.
pub fn drive_os_wnd_score_screen_emote_like_cpp(
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> bool {
    let clicked =
        crate::gui::dispatch_os_click_named_window("ScoreScreen.wnd:ButtonEmote", effects);
    if !clicked {
        return false;
    }
    simulate_score_screen_emote_button_gadget_selected(effects)
}
