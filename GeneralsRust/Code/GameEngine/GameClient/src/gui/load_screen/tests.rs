use super::mission::{Commander, Prelude, campaign_background};
use super::multiplayer::multiplayer_slot_contexts;
use super::*;
use crate::gui::load_movies::{LoadMovieLayer, tests::insert};
use crate::gui::menu_audio::{MenuAudioHandle, MenuAudioLifetime, MenuAudioStop};
use crate::gui::skirmish_setup::{LobbySlot, SkirmishLobby, SlotState};

#[derive(Default)]
struct Audio {
    lifetime: MenuAudioLifetime,
    log: Vec<String>,
}

impl MenuAudioEffects for Audio {
    fn is_bound(&self) -> bool {
        true
    }
    fn play(&mut self, name: &str) -> Option<MenuAudioHandle> {
        self.log.push(name.into());
        Some(self.lifetime.handle(self.log.len() as u32))
    }
    fn play_fading(&mut self, name: &str) -> Option<MenuAudioHandle> {
        self.log.push(format!("fade in {name}"));
        None
    }
    fn stop(&mut self, _: MenuAudioHandle) -> MenuAudioStop {
        self.log.push("stop".into());
        MenuAudioStop::Stopped
    }
    fn pump(&mut self) {}
    fn stop_the_music_fade(&mut self) {
        self.log.push("fade out".into());
    }
    fn set_system_volume(&mut self, _: f32, _: generals_game_domain::audio::AudioAffect) {}
}

fn with_load<R>(operation: impl FnOnce(&mut LoadScreen<'_>) -> R) -> (R, Vec<String>) {
    crate::test_support::ensure_ambient_host();
    let mut audio = Audio::default();
    let mut state = LoadScreenState::default();
    let result = operation(&mut LoadScreen {
        state: &mut state,
        campaign: &CampaignManager::new(),
        generals: &ChallengeGenerals::default(),
        audio: &mut audio,
    });
    (result, audio.log)
}

fn commanders() -> [Commander; 2] {
    ["Player", "Opponent"].map(|name| Commander {
        shown: MissionCommander { name: name.into(), ..Default::default() },
        name_sound: format!("{name}Name"),
        taunts: [1, 2, 3].map(|n| format!("{name}Taunt{n}")),
        ..Default::default()
    })
}

fn slot(name: &str, player_id: i32, is_ai: bool, visible: bool) -> LoadScreenSlotInitContext {
    LoadScreenSlotInitContext {
        player_id,
        player_name: name.into(),
        side_name: "USA".into(),
        team_number: player_id,
        apparent_color: None,
        apparent_text_color: None,
        is_ai,
        has_map: true,
        visible,
    }
}

#[test]
fn selection_follows_mode_campaign_and_save() {
    use LoadScreenGameMode as Mode;
    let select = |mode, loading_save_game, has_current_campaign, current_campaign_is_challenge| {
        select_load_screen(LoadScreenRequest {
            mode,
            loading_save_game,
            has_current_campaign,
            current_campaign_is_challenge,
        })
    };
    for mode in [Mode::Shell, Mode::Replay] {
        assert_eq!(select(mode, false, false, false), Some(LoadScreenKind::ShellGame));
    }
    for mode in [Mode::Skirmish, Mode::Lan, Mode::Multiplayer, Mode::Internet] {
        assert_eq!(select(mode, false, false, false), Some(LoadScreenKind::Multiplayer));
    }
    assert_eq!(select(Mode::None, false, true, false), None);
    let single = Mode::SinglePlayer;
    assert_eq!(select(single, false, true, false), Some(LoadScreenKind::SinglePlayer));
    assert_eq!(select(single, false, true, true), Some(LoadScreenKind::Challenge));
    assert_eq!(select(single, true, true, false), Some(LoadScreenKind::ShellGame));
    assert_eq!(select(single, false, false, false), Some(LoadScreenKind::ShellGame));
}

#[test]
fn campaign_backgrounds_follow_the_side() {
    assert_eq!(campaign_background("usa"), Some("MissionLoad_USA"));
    assert_eq!(campaign_background("GLA"), Some("MissionLoad_GLA"));
    assert_eq!(campaign_background("china"), Some("MissionLoad_China"));
    assert_eq!(campaign_background("Challenge"), None);
}

#[test]
fn campaign_movie_plays_to_its_end_before_the_ambient_sound() {
    let (_, log) = with_load(|load| {
        let (_, trace) = insert(&mut load.state.movies, LoadMovieLayer::Background);
        load.state.mission.prelude = Prelude::Movie;
        assert_eq!(load.advance_prelude(true), PreludeStep::Pending { frame_changed: true });
        assert!(load.movie_frame().is_some());
        assert_eq!(load.advance_prelude(true), PreludeStep::Finished);
        assert!(load.movie_frame().is_none());
        assert_eq!(trace.lock().unwrap().last(), Some(&("close", 2)));
        assert_eq!(load.advance_prelude(true), PreludeStep::Finished);
        load.end_mission();
    });
    assert_eq!(log, ["LoadScreenAmbient", "stop"]);
}

#[test]
fn campaign_movie_is_skipped_without_focus() {
    let (_, log) = with_load(|load| {
        insert(&mut load.state.movies, LoadMovieLayer::Background);
        load.state.mission.prelude = Prelude::Movie;
        assert_eq!(load.advance_prelude(false), PreludeStep::Finished);
    });
    assert_eq!(log, ["LoadScreenAmbient"]);
}

#[test]
fn challenge_cues_follow_the_movie_frames() {
    let (_, log) = with_load(|load| {
        insert(&mut load.state.movies, LoadMovieLayer::Background);
        load.state.mission.prelude = Prelude::Movie;
        load.state.mission.commanders = Some(commanders());
        load.show_challenge_frames(23);
        assert_eq!(load.movie_frame().unwrap().labels[1][1], "");
        load.show_challenge_frames(28);
        assert_eq!(load.movie_frame().unwrap().labels[1][1], "Op");
        load.show_challenge_frames(34);
        load.show_challenge_frames(150);
    });
    assert_eq!(log, ["PlayerName", "Taunts_GCAnnouncer12", "OpponentName"]);
}

#[test]
fn a_challenge_taunts_once_unless_its_movie_failed() {
    let (_, log) = with_load(|load| {
        load.state.mission.commanders = Some(commanders());
        load.state.mission.prelude = Prelude::Failed;
        load.finish_loading();
        load.state.mission.prelude = Prelude::Done;
        load.finish_loading();
        load.finish_loading();
    });
    assert_eq!(log.len(), 2);
    assert!(log[0].starts_with("OpponentTaunt"));
    assert_eq!(log[1], "LoadScreenAmbient");
}

#[test]
fn multiplayer_shows_occupied_slots_and_faction_fallbacks() {
    let (view, log) = with_load(|load| {
        let view = load.begin_multiplayer(&LoadScreenInitContext {
            local_template_name: "FactionChina".into(),
            local_general_name: String::new(),
            local_side_name: "China".into(),
            local_load_screen_music: "Load_China".into(),
            slots: vec![
                slot("CPU", 0, true, true),
                slot("Empty", 1, false, false),
                slot("Guest", 3, false, true),
            ],
            ..Default::default()
        });
        load.end_multiplayer();
        view
    });
    let names: Vec<_> = view.slots.iter().map(|slot| slot.player_name.as_str()).collect();
    assert_eq!(names, ["CPU", "Guest"]);
    assert_eq!(view.local_general_portrait.as_deref(), Some("SNFactionLogoLg_China"));
    assert_eq!(view.local_general_name, "China");
    assert_eq!(log, ["fade out", "fade in Load_China", "fade out"]);
}

#[test]
fn a_match_without_slots_still_lists_the_local_player() {
    let slots = multiplayer_slot_contexts(&LoadScreenInitContext {
        local_player_name: "Fallback".into(),
        local_side_name: "GLA".into(),
        local_team_number: 4,
        ..Default::default()
    });
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].player_name, "Fallback");
    assert_eq!(slots[0].side_name, "GLA");
    assert_eq!(slots[0].team_number, 4);
}

fn lobby_slot(state: SlotState, name: &str, ip: u32, start: i32) -> LobbySlot {
    let mut slot = LobbySlot::default();
    slot.set_state(state, name.into(), ip);
    slot.set_player_template(-1);
    slot.set_start_pos(start);
    slot
}

fn lobby(map: &str, local_ip: u32) -> SkirmishLobby {
    crate::test_support::ensure_ambient_host();
    let mut lobby = SkirmishLobby::default();
    lobby.set_in_game();
    lobby.set_local_ip(local_ip);
    lobby.set_map(map.into());
    lobby
}

#[test]
fn lobby_context_keeps_slot_numbers_and_colors() {
    let mut lobby = lobby("Maps/Test/Test.map", 1);
    let mut alice = lobby_slot(SlotState::Player, "Alice", 1, 1);
    alice.set_color(2);
    let mut cpu = lobby_slot(SlotState::BrutalAI, "", 0, 0);
    cpu.set_team_number(-1);
    cpu.set_color(5);
    *lobby.get_slot_mut(0).unwrap() = alice;
    *lobby.get_slot_mut(2).unwrap() = cpu;
    let context = load_screen_init_context_from_lobby(&lobby, &ChallengeGenerals::default());
    assert_eq!(context.map_name.as_deref(), Some("Maps/Test/Test.map"));
    assert_eq!(context.start_positions[..3], [Some(1), None, Some(0)]);
    assert_eq!(context.local_player_name, "Alice");
    assert_eq!(context.slots.len(), 2);
    assert_eq!(context.slots[1].player_id, 2);
    assert_eq!(context.slots[1].team_number, -1);
    assert_eq!(context.slots[1].apparent_color, Some(5));
    assert!(context.slots[1].is_ai);
}

#[test]
fn lobby_context_hides_the_map_until_the_local_player_has_it() {
    let map = "Maps/Missing/Missing.map";
    let mut lobby = lobby(map, 2);
    *lobby.get_slot_mut(0).unwrap() = lobby_slot(SlotState::Player, "Host", 1, 0);
    let generals = ChallengeGenerals::default();
    let context = load_screen_init_context_from_lobby(&lobby, &generals);
    assert_eq!(context.local_player_name, "Host");
    assert_eq!(context.map_name, None);

    let mut local = lobby_slot(SlotState::Player, "Local", 2, 1);
    local.set_map_availability(false);
    *lobby.get_slot_mut(1).unwrap() = local;
    let context = load_screen_init_context_from_lobby(&lobby, &generals);
    assert_eq!(context.local_player_name, "Local");
    assert_eq!(context.map_name, None);

    lobby.start_game(0);
    let context = load_screen_init_context_from_lobby(&lobby, &generals);
    assert_eq!(context.map_name.as_deref(), Some(map));
}
