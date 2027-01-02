//! After-battle report: the score table, campaign progress and battle honors
//! (ScoreScreen.cpp).

mod honors;
mod rows;

pub use rows::{Row, rows, save_replay};

use crate::core::script_action_handler::{
    is_script_display_movie_playing, play_script_display_movie,
};
use crate::game_text::GameText;
use crate::gui::campaign_launch_host_bridge::{
    CampaignCheckpoint, HostCampaignLaunchDescriptor, MenuHostRequest, MenuLaunchSource,
};
use crate::gui::campaign_manager::{
    Campaign, CampaignManager, GameDifficulty as CampaignDifficulty,
};
use crate::gui::get_skirmish_setup;
use crate::gui::skirmish_setup::{SkirmishLobby, SkirmishSetup};
use crate::gui::ui_effects::UiEffects;
use game_engine::System::SaveGame::format_mission_save_description;
use game_engine::common::skirmish_battle_honors::{
    BATTLE_HONOR_CAMPAIGN_CHINA, BATTLE_HONOR_CAMPAIGN_GLA, BATTLE_HONOR_CAMPAIGN_USA,
    BATTLE_HONOR_CHALLENGE_MODE, SkirmishBattleHonors,
};
use generals_game_domain::primitives::GAME_SINGLE_PLAYER;

/// The finished match, captured before its world is reset.
#[derive(Clone)]
pub struct ScoreScreenAcademySnapshot {
    pub end_frame: u32,
    pub show_advice: bool,
    pub advice: game_engine::common::rts::AcademyAdviceInfo,
    pub player_roster: Option<Vec<ScoreScreenPlayerSnapshot>>,
    pub is_single_player: Option<bool>,
    pub is_skirmish: Option<bool>,
    /// Main's admitted difficulty for this session (0 easy, 1 medium, 2 hard,
    /// 3 brutal). A snapshot never consults another session's ScriptEngine.
    pub session_difficulty: Option<i32>,
    /// C++ Skirmish battle-honor decision captured from the receiving match.
    pub skirmish_outcome: Option<ScoreScreenSkirmishOutcome>,
    /// Replay mode and map must survive the world reset before score display.
    /// Some(false) is a solo replay, distinct from a live campaign.
    pub replay_multiplayer: Option<bool>,
    pub map_name: String,
    pub recorded_replay: Option<crate::gui::replay_menu::ReplayMenuInputs>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScoreScreenSkirmishOutcome {
    pub sandbox: bool,
    pub allied_victory: bool,
    pub allied_defeat: bool,
    pub local_player_active: bool,
}

#[derive(Clone)]
pub struct ScoreScreenPlayerSnapshot {
    pub id: i32,
    pub player_name: String,
    pub display_name: String,
    pub side: String,
    pub base_side: String,
    pub color_argb: u32,
    pub side_icon: String,
    pub score_screen_image: String,
    pub is_local: bool,
    pub is_observer: bool,
    pub is_human: bool,
    pub is_neutral: bool,
    pub is_active: bool,
    pub has_objects: bool,
    pub list_in_score_screen: bool,
    pub relationship_to_local: game_engine::common::game_common::Relationship,
    pub rank_points: i32,
    pub score_keeper: game_engine::common::rts::score_keeper::ScoreKeeper,
}

#[derive(Default)]
pub struct ScoreScreenState {
    single_player: bool,
    needs_campaign_result: bool,
    finishes_campaign: bool,
    waiting_for_final_movie: bool,
    play_music: bool,
}

pub fn begin(snapshot: &ScoreScreenAcademySnapshot, effects: &mut UiEffects<'_>) {
    let roster = snapshot.player_roster.as_deref().unwrap_or_default();
    let local = roster.iter().find(|p| p.is_local);
    let live = snapshot.replay_multiplayer.is_none();
    let single_player = live && snapshot.is_single_player == Some(true);
    if single_player {
        if let Some(manager) = effects.campaign_manager.as_deref_mut() {
            if let Some(player) = local {
                manager.set_rank_points(player.rank_points);
            }
            manager.set_game_difficulty(match snapshot.session_difficulty {
                Some(0) => CampaignDifficulty::Easy,
                Some(2) => CampaignDifficulty::Hard,
                _ => CampaignDifficulty::Normal,
            });
        }
    } else if live && snapshot.is_skirmish == Some(true) {
        if let (Some(player), Some(outcome)) =
            (local.filter(|p| !p.is_observer), snapshot.skirmish_outcome)
        {
            let setup = get_skirmish_setup(effects.ui_owner);
            let setup = match setup.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            honors::record_skirmish_result(
                setup.lobby(),
                player,
                &outcome,
                &player.score_keeper,
                snapshot.end_frame,
            );
        }
    }
    *effects.score_screen_mut() = ScoreScreenState {
        single_player,
        play_music: true,
        needs_campaign_result: single_player,
        ..Default::default()
    };
}

#[derive(Default)]
pub struct CampaignUpdate {
    pub checkpoint: Option<CampaignCheckpoint>,
    pub challenge: Option<(String, String)>,
    pub waiting: bool,
    pub next: Option<&'static str>,
}

pub fn tick(effects: &mut UiEffects<'_>) -> CampaignUpdate {
    let mut update = CampaignUpdate::default();
    if std::mem::take(&mut effects.score_screen_mut().needs_campaign_result) {
        finish_campaign_mission(effects, &mut update);
        if !effects.score_screen().waiting_for_final_movie {
            effects.ui_mut().free_message_resources();
        }
    }
    if effects.score_screen().waiting_for_final_movie
        && !is_script_display_movie_playing(effects.script_display())
    {
        effects.score_screen_mut().waiting_for_final_movie = false;
        effects.ui_mut().free_message_resources();
    }
    update.waiting = effects.score_screen().waiting_for_final_movie;
    if !update.waiting {
        update_score_screen_music(effects);
    }
    if effects.score_screen().single_player {
        update.next = effects.campaign_manager.as_deref().map(|manager| {
            if effects.score_screen().finishes_campaign {
                "GUI:EndCampaign"
            } else if manager.is_victorious() || update.checkpoint.is_some() {
                "GUI:SaveAndContinue"
            } else {
                "GUI:Retry"
            }
        });
    }
    update
}

pub fn leave(effects: &mut UiEffects<'_>, advance: bool) {
    if effects.has_menu_audio() {
        effects.stop_the_music_fade();
    }
    *effects.score_screen_mut() = ScoreScreenState::default();
    if advance {
        // The caller has already checked the installation.
        request_next_campaign_game(effects);
    } else if let Some(manager) = effects.campaign_manager.as_deref_mut() {
        manager.set_campaign("");
    }
}

fn final_victory_movie(campaign: &Campaign) -> Option<String> {
    let movie = campaign.get_final_victory_movie().trim();
    (!movie.is_empty()).then(|| movie.to_string())
}

/// Localized between-mission save description (not `GUI:AutoSave`).
fn current_mission_save_description(manager: &CampaignManager) -> String {
    let mission_number = manager.get_current_mission_number().unwrap_or(0) + 1;
    let campaign_label = manager
        .get_current_campaign()
        .map(|campaign| {
            let (text, exists) = GameText::fetch_with_exists(&campaign.campaign_name_label);
            if exists && !text.is_empty() {
                text
            } else if !campaign.campaign_name_label.is_empty() {
                campaign.campaign_name_label.clone()
            } else {
                campaign.name.clone()
            }
        })
        .unwrap_or_default();
    let (format, _) = GameText::fetch_with_exists("GUI:MissionSave");
    format_mission_save_description(&format, &campaign_label, mission_number)
}

/// C++ `finishSinglePlayerInit`: report the challenge verdict, then advance
/// the campaign and ask for its between-mission save, or close it.
fn finish_campaign_mission(effects: &mut UiEffects<'_>, report: &mut CampaignUpdate) {
    let Some(victorious) = effects
        .campaign_manager
        .as_deref()
        .map(|manager| manager.is_victorious())
    else {
        return;
    };
    let challenge_presentation = effects.campaign_manager.as_deref().and_then(|manager| {
        if !manager.get_current_campaign()?.is_challenge_campaign() {
            return None;
        }
        let mission = manager.get_current_mission()?;
        let generals = effects.challenge_generals();
        let general = generals.general_by_general_name(&mission.general_name)?;
        let (header_key, remarks, sound) = if victorious {
            (
                "GUI:ChallengeWinText",
                general.string_defeated(),
                general.win_sound(),
            )
        } else {
            (
                "GUI:ChallengeLossText",
                general.string_victorious(),
                general.loss_sound(),
            )
        };
        Some((
            GameText::fetch(header_key).replace("%s", &GameText::fetch(&mission.general_name)),
            GameText::fetch(remarks),
            sound.to_string(),
        ))
    });
    if let Some((header, remarks, sound)) = challenge_presentation {
        report.challenge = Some((header, remarks));
        effects.play_menu_audio(&sound);
    }
    if !victorious {
        return;
    }
    let Some(manager) = effects.campaign_manager.as_deref_mut() else {
        return;
    };
    let _ = manager.goto_next_mission();
    let next_map = manager.get_current_map().unwrap_or_default();
    if !next_map.is_empty() {
        // ScoreScreen.cpp:880 calls missionSave after advancing the campaign.
        report.checkpoint = Some(CampaignCheckpoint {
            next_map,
            description: current_mission_save_description(manager),
            state: manager.capture_logic_chunk_state(),
        });
        return;
    }
    let completed_difficulty = manager.get_game_difficulty();
    let completed_campaign = manager.get_current_campaign().cloned();
    if let Some(campaign) = completed_campaign.as_ref() {
        record_completed_campaign(campaign, completed_difficulty);
    }
    effects.score_screen_mut().finishes_campaign = true;
    if let Some(movie) = completed_campaign.as_ref().and_then(final_victory_movie) {
        effects.score_screen_mut().waiting_for_final_movie =
            play_script_display_movie(effects.script_display(), &movie);
    }
}

/// A finished campaign earns its completion mark and medal for good.
fn record_completed_campaign(campaign: &Campaign, difficulty: CampaignDifficulty) {
    let difficulty = match difficulty {
        CampaignDifficulty::Easy => 0,
        CampaignDifficulty::Normal => 1,
        CampaignDifficulty::Hard => 2,
    };
    let mut stats = SkirmishBattleHonors::new();
    let name = campaign.name.to_ascii_uppercase();
    match name.as_str() {
        "USA" => {
            stats.set_usa_campaign_complete(difficulty);
            stats.set_honors(BATTLE_HONOR_CAMPAIGN_USA as i32);
        }
        "CHINA" => {
            stats.set_china_campaign_complete(difficulty);
            stats.set_honors(BATTLE_HONOR_CAMPAIGN_CHINA as i32);
        }
        "GLA" => {
            stats.set_gla_campaign_complete(difficulty);
            stats.set_honors(BATTLE_HONOR_CAMPAIGN_GLA as i32);
        }
        _ => {}
    }
    if let Some(index) = name.strip_prefix("CHALLENGE_").and_then(|index| index.parse().ok()) {
        stats.set_challenge_campaign_complete(index, difficulty);
        stats.set_honors(BATTLE_HONOR_CHALLENGE_MODE as i32);
    }
    let _ = stats.write();
}

fn score_screen_music_from_game_info_slot(
    lobby: &std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>,
    manager: Option<&CampaignManager>,
) -> String {
    // C++ ScoreScreenUpdate: TheGameInfo slot template, FactionObserver if < 0.
    // Must not touch PlayerList — clearGameData runs before the first Update.
    game_engine::common::ini::ensure_player_templates_loaded();
    let store = game_engine::common::rts::player_template::get_player_template_store();
    let template_index = score_screen_local_slot_template_index(lobby, manager);
    let template = if template_index >= 0 {
        usize::try_from(template_index)
            .ok()
            .and_then(|index| store.get_nth_player_template(index))
    } else {
        store.find_template("FactionObserver")
    };
    template
        .map(|pt| pt.get_score_screen_music().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_default()
}

fn score_screen_local_slot_template_index(
    lobby: &std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>,
    manager: Option<&CampaignManager>,
) -> i32 {
    let from_info = |game: &SkirmishLobby| {
        if !game.is_in_game() {
            return None;
        }
        let slot_num = game.get_local_slot_num();
        if slot_num < 0 {
            return None;
        }
        game.get_slot(slot_num as usize)
            .map(|slot| slot.get_player_template())
    };
    let from_lobby = {
        let guard = match lobby.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        from_info(guard.lobby())
    };
    if let Some(index) = from_lobby {
        return index;
    }
    manager
        .and_then(|manager| {
            let index = manager.challenge_local_slot_index()?;
            let info = manager.challenge_game_info()?;
            Some(info.slots[index].player_template)
        })
        .unwrap_or(-1)
}

fn update_score_screen_music(effects: &mut UiEffects<'_>) {
    if !effects.score_screen().play_music {
        return;
    }
    effects.score_screen_mut().play_music = false;
    if !effects.has_menu_audio() {
        return;
    }
    let lobby = get_skirmish_setup(effects.ui_owner);
    let music_name =
        score_screen_music_from_game_info_slot(&lobby, effects.campaign_manager.as_deref());
    if !music_name.is_empty() {
        // C++ ScoreScreen.cpp: StopTheMusicFade, fading play, update, in this
        // client's menu audio service.
        effects.stop_the_music_fade();
        effects.play_fading_menu_audio(&music_name);
        effects.pump_menu_audio();
    }
}

fn request_next_campaign_game(effects: &mut UiEffects<'_>) {
    let Some(manager) = effects.campaign_manager.as_deref_mut() else {
        return;
    };
    let (pending_file, campaign_name, campaign_player_faction, is_challenge) = {
        let campaign = manager.get_current_campaign();
        (
            manager.get_current_map().unwrap_or_default(),
            campaign
                .map(|campaign| campaign.name.clone())
                .unwrap_or_default(),
            campaign
                .map(|campaign| campaign.player_faction_name.clone())
                .unwrap_or_default(),
            campaign
                .map(|campaign| campaign.is_challenge_campaign())
                .unwrap_or(false),
        )
    };

    let mut challenge_template_num = None;
    let mut game_info_starting_cash = None;
    if is_challenge {
        // C++ rematch: init/clearSlotList/reset/enterGame then set map+slot0.
        manager.init_challenge_game_info();
        let template_num = manager.get_xfer_challenge_generals_player_template_num();
        manager.set_challenge_slot0_and_map(pending_file.clone(), String::new(), template_num);
        challenge_template_num = Some(template_num);
        // C++ rematch initializes a new Challenge GameInfo. Retain that
        // new input, including zero, before the old match is cleared.
        game_info_starting_cash = manager
            .challenge_game_info()
            .map(|info| info.starting_cash);
    }

    if let Some(data) = game_engine::common::ini::get_global_data() {
        let mut data = data.write();
        data.pending_file = pending_file.clone();
    }
    game_engine::common::global_data::write().files.pending_file = pending_file.clone();

    let difficulty = manager.get_game_difficulty() as i32;
    let rank_points = manager.get_rank_points();

    // A continued Challenge can arrive after a shell/load transition where
    // the display path has not yet touched PlayerTemplate.ini. C++ resolves
    // the stored slot through its always-live PlayerTemplateStore here; load
    // the same exact store before converting the saved index back to identity.
    game_engine::common::ini::ensure_player_templates_loaded();
    let challenge_template_name = challenge_template_num.and_then(|template_num| {
        usize::try_from(template_num).ok().and_then(|index| {
            game_engine::common::rts::player_template::get_player_template_store()
                .get_nth_player_template(index)
                .map(|template| template.get_name().to_string())
        })
    });
    let descriptor = HostCampaignLaunchDescriptor {
        map_name: pending_file,
        campaign_name,
        campaign_player_faction,
        is_challenge,
        game_info_starting_cash,
        player_template_name: challenge_template_name,
        player_template_index: challenge_template_num,
        game_mode_code: GAME_SINGLE_PLAYER,
        difficulty_code: difficulty,
        rank_points,
        max_fps: None,
    };
    let clear_previous = is_challenge && effects.menu_world().in_game;
    effects.request_menu_host(MenuHostRequest::StartCampaign {
        descriptor,
        clear_previous,
        source: MenuLaunchSource::ScoreScreen,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mission_save_description_formats_campaign_and_number_like_cpp() {
        crate::test_support::ensure_ambient_host();
        // C++ GameState.cpp:616-618 UnicodeString::format(GUI:MissionSave, label, n).
        assert_eq!(
            format_mission_save_description("%s Mission %d", "USA Campaign", 2),
            "USA Campaign Mission 2"
        );
        let desc = current_mission_save_description(&CampaignManager::new());
        assert!(
            !desc.contains("GUI:AutoSave") || desc.contains('1'),
            "between-mission save must not be bare GUI:AutoSave: {desc}"
        );
    }

    #[test]
    fn final_victory_movie_includes_challenge_campaigns_like_cpp() {
        let mut campaign = Campaign::new();
        campaign.is_challenge_campaign = true;
        assert_eq!(final_victory_movie(&campaign), None);
        campaign.final_movie_name = "USACampaignVictory".into();
        assert_eq!(final_victory_movie(&campaign).as_deref(), Some("USACampaignVictory"));
    }
}
