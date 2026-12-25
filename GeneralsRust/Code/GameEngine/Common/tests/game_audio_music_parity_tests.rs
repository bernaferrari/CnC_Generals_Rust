use game_engine::common::audio::{
    AC_INTERRUPT, AC_LOOP, AHSV_STOP_THE_MUSIC_FADE, AudioEventInfo, AudioEventRts,
    AudioFileCache, AudioManager, AudioPriority, AudioRequest, AudioType, Coord3D, OwnerType,
    PortionToPlay, RequestType, ST_GLOBAL, ST_WORLD, music_repeats_source_infinitely,
};
use generals_game_domain::audio::AudioAffect;
use std::sync::Arc;

fn info(
    name: &str,
    sound_type: AudioType,
    control: u32,
    type_field: u32,
    loop_count: i32,
) -> AudioEventInfo {
    AudioEventInfo {
        sound_type,
        control,
        audio_name: name.to_string(),
        volume: 1.0,
        sounds_morning: Vec::new(),
        sounds: vec!["loop.wav".to_string()],
        sounds_night: Vec::new(),
        sounds_evening: Vec::new(),
        attack_sounds: Vec::new(),
        decay_sounds: Vec::new(),
        pitch_shift_min: 1.0,
        pitch_shift_max: 1.0,
        volume_shift: 0.0,
        min_volume: 0.0,
        limit: 0,
        loop_count,
        delay_min: 0.0,
        delay_max: 0.0,
        filename: "theme.wav".to_string(),
        sound_type_field: sound_type,
        type_field,
        priority: AudioPriority::Normal,
        min_distance: 25.0,
        max_distance: 100.0,
        ..Default::default()
    }
}

fn event_from(info: AudioEventInfo, handle: u32) -> AudioEventRts {
    let mut event = AudioEventRts::new();
    event.set_event_name(info.audio_name.clone());
    event.set_playing_handle(handle);
    event.set_volume(1.0);
    event.set_volume_shift(1.0);
    event.set_loop_count(info.loop_count);
    event.set_next_play_portion(PortionToPlay::Sound);
    event.set_audio_event_info(Arc::new(info));
    event
}

#[test]
fn music_track_navigation_updates_audio_manager_current_track() {
    let mut audio = AudioManager::new();
    audio.add_track_name("TrackA".to_string());
    audio.add_track_name("TrackB".to_string());
    audio.add_track_name("TrackC".to_string());

    audio.set_music_track_name("TrackA".to_string());
    assert_eq!(audio.next_music_track(), "TrackB");
    assert_eq!(audio.get_music_track_name(), "TrackB");

    assert_eq!(audio.prev_music_track(), "TrackA");
    assert_eq!(audio.get_music_track_name(), "TrackA");

    audio.set_music_track_name("Unknown".to_string());
    assert_eq!(audio.next_music_track(), "TrackA");
    assert_eq!(audio.prev_music_track(), "TrackC");
}

#[test]
fn music_source_is_marked_infinite_loop_like_miles_play_stream() {
    // C++ MilesAudioManager::playStream (MilesAudioManager.cpp:2762-2764)
    // AIL_set_stream_loop_count(stream, INFINITE_LOOP_COUNT) for AT_Music.
    let music = event_from(info("Theme", AudioType::Music, 0, 0, 1), 1001);
    let sfx = event_from(info("Boom", AudioType::SoundEffect, 0, 0, 1), 1002);
    assert!(music_repeats_source_infinitely(&music));
    assert!(!music_repeats_source_infinitely(&sfx));
}

#[test]
fn pause_audio_discards_pending_play_requests() {
    // C++ MilesAudioManager::pauseAudio (MilesAudioManager.cpp:569-583)
    // erases AR_Play from m_audioRequests.
    let mut audio = AudioManager::new();
    let event = event_from(info("Boom", AudioType::SoundEffect, 0, 0, 1), 1001);
    audio.append_audio_request(AudioRequest::new_with_event(RequestType::Play, event));
    assert_eq!(audio.pending_play_request_count(), 1);

    audio.pause_audio(AudioAffect::All);
    assert_eq!(audio.pending_play_request_count(), 0);
}

fn event_named(info: AudioEventInfo, volume: f32) -> AudioEventRts {
    let mut event = AudioEventRts::with_event_name(&info.audio_name);
    event.set_audio_event_info(Arc::new(info));
    event.set_volume(volume);
    event
}

#[test]
fn ui_sfx_add_audio_event_queues_play_like_the_audio() {
    // C++ AudioManager::addAudioEvent (GameAudio.cpp) is TheAudio's one play API.
    // Pre-fix Main host_play_sound_effect / assets::audio::play_sound_effect
    // opened a local rodio sink and never queued AR_Play here.
    let mut audio = AudioManager::new();
    let before = audio.pending_play_request_count();
    let _ = audio.new_audio_event_info("UnitSelect".to_string());
    let event = AudioEventRts::with_event_name("UnitSelect");
    let handle = audio.add_audio_event(&event);
    assert!(
        handle >= 1000,
        "C++ AHSV_FIRST_HANDLE is 1000; got {handle}"
    );
    assert!(
        audio.pending_play_request_count() > before,
        "UI SFX must queue AR_Play on Common AudioManager"
    );
}

#[test]
fn initialize_global_audio_manager_applies_retail_slider_volumes() {
    // C++ AudioManager::init (GameAudio.cpp) copies preferred slider volumes.
    // Pre-fix `new()` left music/sound/speech at 0 so playback was muted.
    let manager = game_engine::common::audio::game_audio::initialize_global_audio_manager();
    let guard = manager.lock().expect("THE_AUDIO lock");
    assert!(
        guard.get_volume(AudioAffect::Music) > 0.0
            && guard.get_volume(AudioAffect::Sound) > 0.0
            && guard.get_volume(AudioAffect::Sound3D) > 0.0
            && guard.get_volume(AudioAffect::Speech) > 0.0,
        "live THE_AUDIO must init retail sliders, not stay at 0"
    );
}

#[test]
fn update_drains_queued_play_requests_like_miles_process_request_list() {
    // C++ MilesAudioManager::update (MilesAudioManager.cpp:460-468)
    // processRequestList plays queued AR_Play. Live run_loop must call this.
    let mut audio = AudioManager::new();
    audio.init();
    let _ = audio.new_audio_event_info("UnitSelect".to_string());
    let event = AudioEventRts::with_event_name("UnitSelect");
    let handle = audio.add_audio_event(&event);
    assert!(handle >= 1000);
    assert!(audio.pending_play_request_count() > 0);
    audio.update();
    assert_eq!(
        audio.pending_play_request_count(),
        0,
        "AudioManager::update must process AR_Play"
    );
}
