//! Generals Challenge launch for the native general picker.

use super::campaign_launch_host_bridge::{
    HostCampaignLaunchDescriptor, MenuHostRequest, MenuLaunchSource,
};
use super::game_window::WindowEventEffects;
use game_engine::common::{
    game_common::LOGICFRAMES_PER_SECOND, ini::ensure_player_templates_loaded,
    rts::player_template::get_player_template_store,
};
use generals_game_domain::primitives::GAME_SINGLE_PLAYER;

/// ChallengeMenu.cpp `ButtonPlay`. `index` is the general's place in the
/// catalog, which stays stable while other generals are hidden.
///
/// Returns false when the general cannot be started yet.
pub fn launch(index: usize, effects: &mut WindowEventEffects<'_>) -> bool {
    if effects.menu_lifecycle_pending() {
        return false;
    }
    let Some(general) = effects
        .challenge_generals()
        .challenge_generals()
        .get(index)
        .filter(|general| general.is_starting_enabled())
        .cloned()
    else {
        return false;
    };
    let Some(campaign) = effects.campaign_manager.as_deref_mut() else {
        return false;
    };
    // The selected GameInfo belongs to this queued launch. Freeze its money
    // before clearing the previous match can replace the shell's GameInfo.
    let Some(starting_cash) = campaign.challenge_game_info().map(|info| info.starting_cash) else {
        return false;
    };

    ensure_player_templates_loaded();
    let template_name = general.player_template_name();
    let (template_index, player_name) = {
        let store = get_player_template_store();
        let Some(template_index) = store.find_template_index(template_name) else {
            log::error!("Challenge general {index} names unknown player template {template_name:?}");
            return false;
        };
        let player_name = store
            .get_nth_player_template(template_index as usize)
            .map(|template| template.get_display_name().to_string())
            .unwrap_or_default();
        (template_index as i32, player_name)
    };

    campaign.set_xfer_challenge_generals_player_template_num(template_index);
    campaign.set_campaign(general.campaign());
    let Some(map) = campaign.get_current_map().filter(|map| !map.is_empty()) else {
        log::error!("Challenge campaign {:?} has no first map", general.campaign());
        return false;
    };
    campaign.set_challenge_slot0_and_map(map.clone(), player_name, template_index);
    let difficulty = campaign.get_game_difficulty() as i32;
    let rank_points = campaign.get_rank_points();

    effects.request_menu_host(MenuHostRequest::SetDifficulty(difficulty));
    let clear_previous = effects.menu_world().in_game;
    effects.request_menu_host(MenuHostRequest::StartCampaign {
        descriptor: HostCampaignLaunchDescriptor {
            map_name: map,
            campaign_name: general.campaign().to_string(),
            campaign_player_faction: String::new(),
            is_challenge: true,
            game_info_starting_cash: Some(starting_cash),
            player_template_name: Some(template_name.to_string()),
            player_template_index: Some(template_index),
            game_mode_code: GAME_SINGLE_PLAYER,
            difficulty_code: difficulty,
            rank_points,
            max_fps: Some(LOGICFRAMES_PER_SECOND as i32),
        },
        clear_previous,
        source: MenuLaunchSource::ChallengeMenu,
    });
    true
}
