//! Starting a campaign from the shell, with its difficulty and disc checks
//! (MainMenu.cpp).

use crate::gui::campaign_launch_host_bridge::{
    HostCampaignLaunchDescriptor, MenuHostRequest, MenuLaunchSource,
};
use crate::gui::campaign_manager::GameDifficulty;
use crate::gui::ui_effects::UiEffects;
use game_engine::common::user_preferences::UserPreferences;

/// MainMenu.cpp separates selecting a side from committing its difficulty.
/// A challenge prepares GameInfo for the general picker. Ordinary campaigns
/// can enqueue their first mission immediately.
pub fn launch_campaign(
    side: &str,
    difficulty: u8,
    challenge: bool,
    effects: &mut UiEffects<'_>,
) -> Result<(), String> {
    let level = match difficulty {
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
    if !game_data_present() {
        return Err("CD check failed".into());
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
    manager.set_game_difficulty(level);
    if challenge {
        manager.init_challenge_game_info();
    }
    record_campaign_difficulty(i32::from(difficulty), effects);
    if !challenge {
        let descriptor = campaign_descriptor(effects)
            .ok_or_else(|| "Campaign not selected".to_string())?;
        effects.request_menu_host(MenuHostRequest::StartCampaign {
            descriptor,
            clear_previous: effects.menu_world().in_game,
            source: MenuLaunchSource::MainMenu,
        });
    }
    Ok(())
}

fn record_campaign_difficulty(difficulty: i32, effects: &mut UiEffects<'_>) {
    let mut prefs = UserPreferences::new();
    let _ = prefs.load("Options.ini");
    prefs.set_int("CampaignDifficulty", difficulty);
    let _ = prefs.write();
    effects.request_menu_host(MenuHostRequest::SetDifficulty(difficulty));
}

fn campaign_descriptor(effects: &UiEffects<'_>) -> Option<HostCampaignLaunchDescriptor> {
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
    // Ordinary campaigns do not select a challenge template here.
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

/// C++ `quitCallback`: tell the shell script, then close the game.
pub fn quit_game(effects: &mut UiEffects<'_>) {
    if effects.menu_lifecycle_pending() {
        return;
    }
    effects.request_menu_host(MenuHostRequest::SignalUiInteract("ShellMainMenuExitPushed"));
    effects.request_menu_host(MenuHostRequest::Quit);
    if effects.menu_world().in_game {
        effects.emitted_messages.push(crate::message_stream::GameMessage::new(
            crate::message_stream::GameMessageType::ClearGameData,
        ));
    }
}

/// C++ `IsFirstCDPresent`: release builds look for `genseczh.big`.
pub fn game_data_present() -> bool {
    cfg!(any(debug_assertions, feature = "internal"))
        || game_engine::common::system::file_system::are_music_files_on_cd()
}


