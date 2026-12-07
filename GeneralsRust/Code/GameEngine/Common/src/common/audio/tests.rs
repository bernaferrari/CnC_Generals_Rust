use super::*;

#[path = "tests/audio_path_settings_owner_tests.rs"]
mod audio_path_settings_owner_tests;

#[path = "tests/receiving_instance_tests.rs"]
mod receiving_instance_tests;

#[test]
fn audio_affect_system_setting_combinations_match_cpp_flags() {
    assert_eq!(
        AudioAffect::from_bits(AudioAffect::Music.bits() | AudioAffect::SystemSetting.bits()),
        Some(AudioAffect::MusicSystemSetting)
    );
    assert_eq!(
        AudioAffect::from_bits(AudioAffect::Sound.bits() | AudioAffect::Sound3D.bits()),
        Some(AudioAffect::SoundEffects)
    );
    assert_eq!(
        AudioAffect::from_bits(AudioAffect::All.bits() | AudioAffect::SystemSetting.bits()),
        Some(AudioAffect::AllSystemSetting)
    );

    let mut audio_manager = AudioManager::new();
    audio_manager.set_volume(0.25, AudioAffect::AllSystemSetting);
    assert_eq!(audio_manager.system_music_volume, 0.25);
    assert_eq!(audio_manager.system_sound_volume, 0.25);
    assert_eq!(audio_manager.system_sound_3d_volume, 0.25);
    assert_eq!(audio_manager.system_speech_volume, 0.25);

    audio_manager.set_on(false, AudioAffect::SoundEffects);
    assert!(!audio_manager.is_on(AudioAffect::Sound));
    assert!(!audio_manager.is_on(AudioAffect::Sound3D));
    assert!(audio_manager.is_on(AudioAffect::Music));
}

#[test]
fn audio_manager_get_effective_volume_matches_miles_category_and_3d() {
    let mut manager = AudioManager::new();
    manager.init();

    let info = AudioEventInfo {
        sound_type: AudioType::SoundEffect,
        control: 0,
        audio_name: "Boom".to_string(),
        volume: 1.0,
        sounds_morning: Vec::new(),
        sounds: Vec::new(),
        sounds_night: Vec::new(),
        sounds_evening: Vec::new(),
        attack_sounds: Vec::new(),
        decay_sounds: Vec::new(),
        pitch_shift_min: 1.0,
        pitch_shift_max: 1.0,
        volume_shift: 0.0,
        min_volume: 0.0,
        limit: 0,
        loop_count: 1,
        delay_min: 0.0,
        delay_max: 0.0,
        filename: String::new(),
        sound_type_field: AudioType::SoundEffect,
        type_field: crate::common::audio::ST_WORLD,
        priority: AudioPriority::Normal,
        min_distance: 25.0,
        max_distance: 1000.0,
        ..Default::default()
    };

    let mut event = AudioEventRts::new();
    event.set_event_name("Boom".to_string());
    event.set_audio_event_info(std::sync::Arc::new(info));
    event.set_volume(1.0);
    event.set_volume_shift(1.0);
    event.set_position(&Coord3D {
        x: 50.0,
        y: 0.0,
        z: 0.0,
    });
    // preferred_3d 0.75 * 1/(50/25) = 0.375
    assert!((manager.get_effective_volume(&event) - 0.375).abs() < 1e-5);

    let mut music = AudioEventRts::new();
    music.set_event_name("Theme".to_string());
    music.set_audio_event_info(std::sync::Arc::new(AudioEventInfo {
        sound_type: AudioType::Music,
        control: 0,
        audio_name: "Theme".to_string(),
        volume: 0.8,
        sounds_morning: Vec::new(),
        sounds: Vec::new(),
        sounds_night: Vec::new(),
        sounds_evening: Vec::new(),
        attack_sounds: Vec::new(),
        decay_sounds: Vec::new(),
        pitch_shift_min: 1.0,
        pitch_shift_max: 1.0,
        volume_shift: 0.0,
        min_volume: 0.0,
        limit: 0,
        loop_count: 1,
        delay_min: 0.0,
        delay_max: 0.0,
        filename: String::new(),
        sound_type_field: AudioType::Music,
        type_field: 0,
        priority: AudioPriority::Normal,
        min_distance: 25.0,
        max_distance: 1000.0,
        ..Default::default()
    }));
    music.set_volume(0.8);
    music.set_volume_shift(1.0);
    // 0.8 * 1.0 * preferred_music 0.55 = 0.44
    assert!((manager.get_effective_volume(&music) - 0.44).abs() < 1e-5);
}

fn test_info(name: &str, sound_type: AudioType, control: u32, limit: Int) -> AudioEventInfo {
    AudioEventInfo {
        sound_type,
        control,
        audio_name: name.to_string(),
        volume: 1.0,
        sounds_morning: Vec::new(),
        sounds: vec![format!("{name}.wav")],
        sounds_night: Vec::new(),
        sounds_evening: Vec::new(),
        attack_sounds: Vec::new(),
        decay_sounds: Vec::new(),
        pitch_shift_min: 1.0,
        pitch_shift_max: 1.0,
        volume_shift: 0.0,
        min_volume: 0.0,
        limit,
        loop_count: 1,
        delay_min: 0.0,
        delay_max: 0.0,
        filename: format!("{name}.wav"),
        sound_type_field: sound_type,
        type_field: 0,
        priority: AudioPriority::Normal,
        min_distance: 25.0,
        max_distance: 1000.0,
        ..Default::default()
    }
}

fn event_with(info: AudioEventInfo, volume: Real) -> AudioEventRts {
    let mut event = AudioEventRts::with_event_name(&info.audio_name);
    event.set_audio_event_info(Arc::new(info));
    event.set_volume(volume);
    event
}

#[derive(Default)]
struct VoiceOrderPlayback {
    playing: std::sync::Mutex<std::collections::HashSet<AudioHandle>>,
}

impl SoundPlaybackHook for VoiceOrderPlayback {
    fn play(&self, event: &AudioEventRts) -> Result<(), String> {
        self.playing.lock().unwrap().insert(event.get_playing_handle());
        Ok(())
    }

    fn stop(&self, handle: AudioHandle) {
        self.playing.lock().unwrap().remove(&handle);
    }

    fn pause(&self, _: AudioHandle) {}
    fn resume(&self, _: AudioHandle) {}

    fn is_playing(&self, handle: AudioHandle) -> bool {
        self.playing.lock().unwrap().contains(&handle)
    }
}

#[test]
fn explicitly_empty_authored_sound_does_not_request_a_voice() {
    use crate::common::ini::ini::INI;

    let _services = crate::common::common_services::CommonServicesScope::new();
    let mut mixer = AudioManager::with_playback_hook(Box::new(VoiceOrderPlayback::default()));
    mixer.init();
    INI::new()
        .with_inline_source(
            "\
AudioEvent Silent
  Sounds =
End
AudioEvent NamedSample
  Sounds = actual_sample
End
AudioEvent AttackOnly
  Sounds =
  Attack = attack_sample
End
",
            |ini| ini.parse_current_file_into_audio(&mut mixer),
        )
        .expect("parse authored audio definitions");

    let silent = mixer.add_audio_event(&AudioEventRts::with_event_name("Silent"));
    let named = mixer.add_audio_event(&AudioEventRts::with_event_name("NamedSample"));
    let attack = mixer.add_audio_event(&AudioEventRts::with_event_name("AttackOnly"));

    assert_eq!(silent, AHSV_NO_SOUND);
    assert_eq!(mixer.pending_play_request_count(), 2);
    mixer.process_request_list();
    assert!(!mixer.is_currently_playing(silent));
    assert!(mixer.is_currently_playing(named));
    assert!(mixer.is_currently_playing(attack));

    let silent_event = AudioEventRts::with_event_name("Silent");
    mixer.friend_force_play_audio_event_rts(&silent_event);
    assert_eq!(mixer.force_played_count(), 0);
}

#[test]
fn receiving_shroud_controls_positional_playback_for_each_instance() {
    use crate::common::audio::{ST_SHROUDED, ST_WORLD};

    let _services = crate::common::common_services::CommonServicesScope::new();
    let mut mixer = AudioManager::with_playback_hook(Box::new(VoiceOrderPlayback::default()));
    mixer.init();
    let mut info = test_info("ScopedWorldCue", AudioType::SoundEffect, 0, 0);
    info.type_field = ST_WORLD | ST_SHROUDED;
    info.delay_min = 40.0;
    info.delay_max = 40.0;
    let mut cue = event_with(info, 1.0);
    cue.set_position(&Coord3D { x: 10.0, y: 0.0, z: 0.0 });

    let first = AudioInstance::default();
    let second = AudioInstance::default();
    let locality = AudioSubmissionLocality::without_player();
    let visible = locality.with_position_shroud_clear(Some(true));
    let hidden = locality.with_position_shroud_clear(Some(false));
    let handle = mixer.add_audio_event_for_instance(&cue, &visible, &first);
    assert!(handle >= AHSV_FIRST_HANDLE);
    assert_eq!(
        mixer.add_audio_event_for_instance(&cue, &hidden, &second),
        AHSV_NO_SOUND
    );
    mixer.process_request_list();
    assert!(!mixer.is_currently_playing(handle));
    mixer.process_request_list();
    assert!(!mixer.is_currently_playing(handle));
    assert!(mixer.contains_audio_handle(handle));
    let mut position = None;
    mixer.update_with_receiving_view(
        AudioViewObservation {
            ground_position: Coord3D::default(),
            heading: 0.0,
            camera_position: Coord3D::default(),
            ground_height: 0.0,
        },
        &mut |_| true,
        &first,
        &mut |cell| {
            position = Some(*cell);
            true
        },
    );
    assert_eq!(position.map(|cell| cell.x), Some(10.0));
    assert!(mixer.is_currently_playing(handle));

    // A clear cell still does not bypass the original distance cutoff.
    cue.set_position(&Coord3D { x: 2_000.0, y: 0.0, z: 0.0 });
    assert_eq!(
        mixer.add_audio_event_for_instance(&cue, &visible, &second),
        AHSV_NO_SOUND
    );
}

fn voice_order_event(name: &str, object: u32, voice: bool, interrupt: bool, delay: Real) -> AudioEventRts {
    let mut info = test_info(name, AudioType::SoundEffect, if interrupt { AC_INTERRUPT } else { 0 }, 1);
    info.type_field = if voice { 0x10 } else { 0 };
    info.delay_min = delay;
    info.delay_max = delay;
    let mut event = event_with(info, 1.0);
    event.set_object_id(object);
    event
}

#[test]
fn voice_shortcut_precedes_pending_limit_and_is_local_to_audio_owner() {
    let _services = crate::common::common_services::CommonServicesScope::new();
    let mut first = AudioManager::with_playback_hook(Box::new(VoiceOrderPlayback::default()));
    let mut second = AudioManager::with_playback_hook(Box::new(VoiceOrderPlayback::default()));
    first.init();
    second.init();

    let playing = first.add_audio_event(&voice_order_event("Voice", 7, true, false, 0.0));
    first.process_request_list();
    assert!(first.is_currently_playing(playing));

    let delayed = voice_order_event("Voice", 7, true, true, 40.0);
    let pending = first.add_audio_event(&delayed);
    assert!(pending >= AHSV_FIRST_HANDLE);
    assert_eq!(first.pending_play_request_count(), 1);

    let interrupted = first.add_audio_event(&voice_order_event("Voice", 7, true, true, 0.0));
    assert!(interrupted >= AHSV_FIRST_HANDLE);
    assert_eq!(first.add_audio_event(&voice_order_event("Voice", 7, true, false, 0.0)), AHSV_NO_SOUND);
    assert_eq!(first.add_audio_event(&voice_order_event("Voice", 8, true, true, 0.0)), AHSV_NO_SOUND);
    assert_eq!(first.add_audio_event(&voice_order_event("Voice", 7, false, true, 0.0)), AHSV_NO_SOUND);
    assert_eq!(first.pending_play_request_count(), 2);

    let second_pending = second.add_audio_event(&delayed);
    assert!(second_pending >= AHSV_FIRST_HANDLE);
    assert_eq!(second.add_audio_event(&voice_order_event("Voice", 7, true, true, 0.0)), AHSV_NO_SOUND);
    assert_eq!(second.pending_play_request_count(), 1);
    assert!(!second.is_currently_playing(playing));

    first.process_request_list();
    assert!(first.is_currently_playing(playing));
    assert!(first.is_currently_playing(interrupted));
    assert_eq!(first.pending_play_request_count(), 1);
    first.process_request_list();
    assert_eq!(first.pending_play_request_count(), 0);
    assert!(first.is_currently_playing(playing));
    assert!(first.is_currently_playing(interrupted));
    assert!(first.is_currently_playing(pending));
}

#[test]
fn delayed_voice_recheck_keeps_original_limit_victim() {
    let _services = crate::common::common_services::CommonServicesScope::new();
    let mut audio = AudioManager::with_playback_hook(Box::new(VoiceOrderPlayback::default()));
    audio.init();

    let victim = audio.add_audio_event(&voice_order_event("Shared", 8, true, false, 0.0));
    audio.process_request_list();
    assert!(audio.is_currently_playing(victim));

    let delayed = audio.add_audio_event(&voice_order_event("Shared", 7, true, true, 40.0));
    assert!(delayed >= AHSV_FIRST_HANDLE);
    let same_object = audio.add_audio_event(&voice_order_event("Other", 7, true, false, 0.0));
    audio.process_request_list();
    assert!(audio.is_currently_playing(same_object));
    assert_eq!(audio.pending_play_request_count(), 1);

    audio.process_request_list();
    assert_eq!(audio.pending_play_request_count(), 0);
    assert!(!audio.is_currently_playing(victim));
    assert!(audio.is_currently_playing(same_object));
    assert!(audio.is_currently_playing(delayed));
}

#[test]
fn delayed_noninterrupting_voice_is_discarded_when_object_starts_speaking() {
    let _services = crate::common::common_services::CommonServicesScope::new();
    let mut audio = AudioManager::with_playback_hook(Box::new(VoiceOrderPlayback::default()));
    audio.init();
    let delayed = audio.add_audio_event(&voice_order_event("Delayed", 7, true, false, 40.0));
    let speaking = audio.add_audio_event(&voice_order_event("Speaking", 7, true, false, 0.0));
    audio.process_request_list();
    assert_eq!(audio.pending_play_request_count(), 1);
    assert!(audio.is_currently_playing(speaking));

    audio.process_request_list();
    assert_eq!(audio.pending_play_request_count(), 0);
    assert!(!audio.is_currently_playing(delayed));
    assert!(audio.is_currently_playing(speaking));
}

#[test]
fn uninterruptable_streaming_stops_speech_and_sets_disallow() {
    // C++ MilesAudioManager::playAudioEvent (MilesAudioManager.cpp:663-709)
    // AT_Streaming + uninterruptable → stopAllSpeech + setDisallowSpeech(TRUE).
    let mut manager = AudioManager::new();
    manager.init();

    let mut playing = event_with(test_info("BriefingA", AudioType::Streaming, 0, 0), 1.0);
    playing.set_playing_handle(1001);
    manager.insert_playing_event_for_test(playing);
    assert_eq!(manager.active_event_count(), 1);

    let mut incoming = event_with(test_info("BriefingB", AudioType::Streaming, 0, 0), 1.0);
    incoming.set_uninterruptable(true);
    let handle = manager.add_audio_event(&incoming);
    assert_ne!(handle, AHSV_NO_SOUND);
    assert!(!manager.get_disallow_speech());
    assert_eq!(manager.pending_play_request_count(), 1);

    manager.process_request_list();
    assert!(manager.get_disallow_speech());
    assert_eq!(manager.active_event_count(), 1);
    assert!(manager.active_event_mut_for_test(1001).is_none());

    let blocked = event_with(test_info("BriefingC", AudioType::Streaming, 0, 0), 1.0);
    assert_eq!(manager.add_audio_event(&blocked), AHSV_NO_SOUND);

    assert!(!manager.force_notify_completion_for_test(handle));
    assert!(!manager.get_disallow_speech());
}

#[test]
fn delayed_play_request_defers_until_under_one_logic_frame() {
    // C++ MilesAudioManager::shouldProcessRequestThisFrame / adjustRequest
    // (MilesAudioManager.cpp:2477-2498): delay >= MSEC_PER_LOGICFRAME_REAL is
    // decremented per frame; checkForSample is armed on the deferred request.
    let mut manager = AudioManager::new();
    manager.init();

    let mut info = test_info("DelayedBoom", AudioType::SoundEffect, 0, 0);
    info.delay_min = 40.0;
    info.delay_max = 40.0;
    let event = event_with(info, 1.0);
    let _handle = manager.add_audio_event(&event);
    assert_eq!(manager.pending_play_request_count(), 1);
    assert_eq!(manager.active_event_count(), 0);
    assert!((manager.pending_play_delay().unwrap() - 40.0).abs() < 0.01);

    manager.process_request_list();
    assert_eq!(manager.pending_play_request_count(), 1);
    assert_eq!(manager.active_event_count(), 0);
    let remaining = manager.pending_play_delay().unwrap();
    assert!(remaining < 40.0);
    assert!(remaining >= 0.0);

    manager.process_request_list();
    assert_eq!(manager.pending_play_request_count(), 0);
    assert_eq!(manager.active_event_count(), 1);
}

#[test]
fn audio_handle_wrap_and_oldest_limit_victim_follow_unsigned_fifo_order() {
    // C++ AudioManager::allocateNewHandle post-increments an unsigned value
    // (GameAudio.cpp:1054); MilesAudioManager scans the playing list in order
    // (MilesAudioManager.cpp:1815-1830).
    let mut manager = AudioManager::new();
    manager.audio_handle_pool = u32::MAX;

    let wrapped_sequence = [
        manager.allocate_new_handle(),
        manager.allocate_new_handle(),
        manager.allocate_new_handle(),
    ];
    assert_eq!(wrapped_sequence, [u32::MAX, 0, 1]);

    // Do not activate any of those wrapped values: the separate
    // hq-x1j4u.1.1 issue tracks the Rust/C++ special-value mismatch. Verify
    // FIFO for handles admitted on either side of the Rust sentinel interval.
    manager.audio_handle_pool = 0xFFFF_FFEF;
    let last_pre_sentinel = manager.allocate_new_handle();
    assert_eq!(last_pre_sentinel, 0xFFFF_FFEF);
    manager.audio_handle_pool = AHSV_FIRST_HANDLE;
    let first_post_sentinel = manager.allocate_new_handle();
    assert_eq!(first_post_sentinel, AHSV_FIRST_HANDLE);
    let handles = [last_pre_sentinel, first_post_sentinel];

    let mut visible = |_: &Coord3D| true;
    for handle in handles {
        let mut playing = event_with(test_info("WrapBoom", AudioType::SoundEffect, 0, 1), 1.0);
        playing.set_playing_handle(handle);
        manager.play_audio_event(playing, &mut visible);
    }

    // Production play admission calls track_active_event after playback; the
    // normal frame pass must keep these registration slots in order too.
    manager.process_playing_list(&mut visible);
    assert_eq!(
        manager
            .active_audio_events
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        handles
    );

    let mut incoming = event_with(test_info("WrapBoom", AudioType::SoundEffect, 0, 1), 1.0);
    assert!(manager.does_violate_limit(&mut incoming));
    assert_eq!(incoming.get_handle_to_kill(), last_pre_sentinel);

    // The playback completion path removes both admitted handles in order and
    // leaves no stale event behind.
    manager.release_playing_handle(last_pre_sentinel);
    assert_eq!(
        manager
            .active_audio_events
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        [AHSV_FIRST_HANDLE]
    );
    let mut after_first_release =
        event_with(test_info("WrapBoom", AudioType::SoundEffect, 0, 1), 1.0);
    assert!(manager.does_violate_limit(&mut after_first_release));
    assert_eq!(after_first_release.get_handle_to_kill(), AHSV_FIRST_HANDLE);

    manager.release_playing_handle(first_post_sentinel);
    assert!(manager.active_audio_events.is_empty());
}

#[test]
fn does_violate_limit_sets_oldest_handle_and_interrupt_request_counts() {
    // C++ MilesAudioManager::doesViolateLimit (MilesAudioManager.cpp:1802-1882).
    let mut manager = AudioManager::new();
    manager.init();

    let mut first = event_with(test_info("Boom", AudioType::SoundEffect, 0, 1), 1.0);
    first.set_playing_handle(1001);
    manager.insert_playing_event_for_test(first);

    let mut probe = event_with(test_info("Boom", AudioType::SoundEffect, 0, 1), 1.0);
    assert!(manager.does_violate_limit(&mut probe));
    assert_eq!(probe.get_handle_to_kill(), 1001);

    let mut interrupt = event_with(
        test_info("Boom", AudioType::SoundEffect, AC_INTERRUPT, 1),
        1.0,
    );
    assert!(!manager.does_violate_limit(&mut interrupt));
    assert_eq!(interrupt.get_handle_to_kill(), 1001);

    // A noninterrupting request is rejected while the playing limit is full.
    let rejected = event_with(test_info("Boom", AudioType::SoundEffect, 0, 1), 1.0);
    assert_eq!(manager.add_audio_event(&rejected), AHSV_NO_SOUND);
    assert_eq!(manager.pending_play_request_count(), 0);
    // C++ permits one interrupting request to replace the oldest playing sound,
    // then rejects a second request in the same frame (pending count == limit).
    let queued = event_with(
        test_info("Boom", AudioType::SoundEffect, AC_INTERRUPT, 1),
        1.0,
    );
    assert!(manager.add_audio_event(&queued) >= AHSV_FIRST_HANDLE);
    assert_eq!(manager.pending_play_request_count(), 1);
    assert!(manager.active_event_mut_for_test(1001).is_some());
    let mut second_interrupt = event_with(
        test_info("Boom", AudioType::SoundEffect, AC_INTERRUPT, 1),
        1.0,
    );
    assert!(manager.does_violate_limit(&mut second_interrupt));
}

#[test]
fn next_music_track_stops_playing_and_queues_next() {
    // C++ MilesAudioManager::nextMusicTrack / getMusicTrackName
    // (MilesAudioManager.cpp:1313-1331, 1389-1416).
    let mut manager = AudioManager::new();
    manager.init();
    manager.add_track_name("TrackA".to_string());
    manager.add_track_name("TrackB".to_string());
    manager.register_audio_event_info(test_info("TrackA", AudioType::Music, 0, 0));
    manager.register_audio_event_info(test_info("TrackB", AudioType::Music, 0, 0));

    let mut playing = event_with(test_info("TrackA", AudioType::Music, 0, 0), 1.0);
    playing.set_playing_handle(1001);
    manager.insert_playing_event_for_test(playing);
    assert_eq!(manager.get_music_track_name(), "TrackA");

    let next = manager.next_music_track();
    assert_eq!(next, "TrackB");
    assert_eq!(manager.get_music_track_name(), "TrackB");
    assert_eq!(manager.active_event_count(), 0);
    assert_eq!(manager.pending_play_request_count(), 1);
}

#[test]
fn friend_force_play_uses_speech_slider_and_tracks_handle() {
    // C++ MilesAudioManager::friend_forcePlayAudioEventRTS
    // (MilesAudioManager.cpp:2971-3017).
    let mut manager = AudioManager::new();
    manager.init();
    manager.set_volume(0.5, AudioAffect::Speech);

    let briefing = event_with(test_info("MissionBrief", AudioType::Streaming, 0, 0), 0.8);
    manager.friend_force_play_audio_event_rts(&briefing);
    assert_eq!(manager.force_played_count(), 1);
    assert!((manager.force_played_volume().unwrap() - 0.8).abs() < 1e-5);

    manager.reset();
    assert_eq!(manager.force_played_count(), 0);
}

#[test]
fn wav_channel_count_reads_fmt_channels() {
    // C++ AudioFileCache::openFile stereo check (MilesAudioManager.cpp:3147-3152).
    let mut wav = vec![0u8; 24];
    wav[0..4].copy_from_slice(b"RIFF");
    wav[22..24].copy_from_slice(&2u16.to_le_bytes());
    assert_eq!(wav_channel_count(&wav), Some(2));
    assert_eq!(wav_channel_count(b"xxxx"), None);
}

#[test]
fn the_audio_singleton_registers_rodio_not_wwaudio() {
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "the_audio_singleton_registers_rodio_not_wwaudio",
    ) {
        return;
    }

    // C++ TheAudio (AudioManager) is created in GameEngine::init
    // (GameEngine.cpp createAudioManager / MilesAudioManager).
    // Live Rust analog is Common THE_AUDIO + rodio, not the leftover audio crate.
    let manager = initialize_global_audio_manager();
    let live = crate::common::common_services::common_services()
        .system
        .the_audio
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .expect("the_audio must be the live Common AudioManager singleton")
        .downcast::<std::sync::Mutex<AudioManager>>()
        .expect("the_audio type");
    assert!(Arc::ptr_eq(&manager, &live));
    assert!(
        sound_playback_hook_registered(),
        "boot must register the real playback hook"
    );
}

#[test]
fn initialize_global_audio_manager_applies_retail_slider_volumes() {
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "initialize_global_audio_manager_applies_retail_slider_volumes",
    ) {
        return;
    }

    // C++ AudioManager::init (GameAudio.cpp) copies preferred slider volumes.
    // Pre-fix `new()` left music/sound/speech at 0 so playback was muted.
    let manager = initialize_global_audio_manager();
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
    assert!(handle >= AHSV_FIRST_HANDLE);
    assert!(audio.pending_play_request_count() > 0);
    audio.update();
    assert_eq!(
        audio.pending_play_request_count(),
        0,
        "AudioManager::update must process AR_Play"
    );
}

#[test]
fn boot_equivalent_audio_ini_load_resolves_retail_event_names() {
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "boot_equivalent_audio_ini_load_resolves_retail_event_names",
    ) {
        return;
    }

    // C++ AudioManager::init (GameAudio.cpp:186-199) loads Music.ini,
    // SoundEffects.ini, Speech.ini, Voice.ini into m_allAudioEventInfo.
    // addAudioEvent returns AHSV_Error when the name is missing (line 393-395).
    let manager = initialize_global_audio_manager();
    load_audio_event_inis();
    let mut guard = manager.lock().expect("THE_AUDIO lock");
    assert!(
        guard.find_audio_event_info("GUIClick").is_some(),
        "SoundEffects.ini GUIClick must register on THE_AUDIO"
    );
    assert!(
        guard.find_audio_event_info("RangerVoiceSelect").is_some(),
        "Voice.ini RangerVoiceSelect must register on THE_AUDIO"
    );
    assert!(
        guard
            .find_audio_event_info("EvaGLA_AllyUnderAttack")
            .is_some(),
        "Speech.ini EvaGLA_AllyUnderAttack must register on THE_AUDIO"
    );
    assert!(
        guard.find_audio_event_info("Shell").is_some(),
        "Music.ini Shell must register on THE_AUDIO"
    );

    let event = AudioEventRts::with_event_name("GUIClick");
    let handle = guard.add_audio_event(&event);
    assert_ne!(
        handle, AHSV_ERROR,
        "known retail event must not return AHSV_Error after boot INI load"
    );
    assert!(handle >= AHSV_FIRST_HANDLE);
}

#[test]
fn stop_all_speech_hard_releases_streaming_handles() {
    // C++ MilesAudioManager::stopAllSpeech (MilesAudioManager.cpp:1243-1260)
    // releasePlayingAudio + erase, not requestStop.
    let mut manager = AudioManager::new();
    manager.init();
    let mut playing = event_with(test_info("BriefingA", AudioType::Streaming, 0, 0), 1.0);
    playing.set_playing_handle(1001);
    manager.insert_playing_event_for_test(playing);
    manager.stop_all_speech();
    assert!(manager.active_event_mut_for_test(1001).is_none());
    assert_eq!(manager.active_event_count(), 0);
}

#[test]
fn play_audio_event_kills_oldest_same_name_immediately() {
    // C++ MilesAudioManager::playAudioEvent handleToKill (MilesAudioManager.cpp:735-813)
    // releasePlayingAudio hard-stops the channel before reuse.
    let mut manager = AudioManager::new();
    manager.init();
    let mut first = event_with(test_info("Boom", AudioType::SoundEffect, 0, 1), 1.0);
    first.set_playing_handle(1001);
    manager.insert_playing_event_for_test(first);

    let incoming = event_with(
        test_info("Boom", AudioType::SoundEffect, AC_INTERRUPT, 1),
        1.0,
    );
    let handle = manager.add_audio_event(&incoming);
    assert_ne!(handle, AHSV_NO_SOUND);
    manager.process_request_list();
    assert!(
        manager.active_event_mut_for_test(1001).is_none(),
        "oldest same-name handle must be hard-released, not left requestStop"
    );
}

#[test]
fn stop_audio_releases_playing_events() {
    // C++ MilesAudioManager::stopAudio sets PS_Stopped; processPlayingList
    // releasePlayingAudio. Paused Rodio sinks must not stay as zombies.
    let mut manager = AudioManager::new();
    manager.init();
    let mut music = event_with(test_info("Theme", AudioType::Music, 0, 0), 1.0);
    music.set_playing_handle(1001);
    manager.insert_playing_event_for_test(music);
    manager.stop_audio(AudioAffect::Music);
    assert_eq!(manager.active_event_count(), 0);
}

#[test]
fn has_3d_sensitive_streams_ignores_positional_sfx() {
    // C++ has3DSensitiveStreamsPlaying walks streams only (2381-2404).
    let mut manager = AudioManager::new();
    manager.init();

    let mut sfx_info = test_info("Gun", AudioType::SoundEffect, 0, 0);
    sfx_info.type_field = ST_WORLD;
    let mut sfx = event_with(sfx_info, 1.0);
    sfx.set_position(&Coord3D {
        x: 10.0,
        y: 0.0,
        z: 0.0,
    });
    sfx.set_playing_handle(1001);
    manager.insert_playing_event_for_test(sfx);
    assert!(
        !manager.has_3d_sensitive_streams_playing(),
        "positional SFX are samples, not streams"
    );

    let mut speech = event_with(test_info("EvaAlert", AudioType::Streaming, 0, 0), 1.0);
    speech.set_playing_handle(1002);
    manager.insert_playing_event_for_test(speech);
    assert!(manager.has_3d_sensitive_streams_playing());
}

#[test]
fn game_underscore_music_is_not_3d_sensitive() {
    let mut manager = AudioManager::new();
    manager.init();
    let mut music = event_with(test_info("Game_Skirmish", AudioType::Music, 0, 0), 1.0);
    music.set_playing_handle(1001);
    manager.insert_playing_event_for_test(music);
    assert!(!manager.has_3d_sensitive_streams_playing());

    let mut cinematic = event_with(test_info("Cine_Intro", AudioType::Music, 0, 0), 1.0);
    cinematic.set_playing_handle(1002);
    manager.insert_playing_event_for_test(cinematic);
    assert!(manager.has_3d_sensitive_streams_playing());
}

#[test]
fn play_audio_event_steals_lowest_priority_when_pool_full() {
    // C++ getFirst3DSample empty → killLowestPrioritySoundImmediately.
    let mut manager = AudioManager::new();
    manager.init();
    manager.audio_settings.sample_count_3d = 1;

    let mut low_info = test_info("Ambient", AudioType::SoundEffect, 0, 0);

    low_info.type_field = ST_WORLD;
    low_info.priority = AudioPriority::Lowest;
    let mut low = event_with(low_info, 1.0);
    low.set_position(&Coord3D {
        x: 5.0,
        y: 0.0,
        z: 0.0,
    });
    low.set_playing_handle(1001);
    manager.insert_playing_event_for_test(low);
    let mut high_info = test_info("WeaponFire", AudioType::SoundEffect, 0, 0);
    high_info.type_field = ST_WORLD;
    high_info.priority = AudioPriority::High;
    let mut high = event_with(high_info, 1.0);
    high.set_position(&Coord3D {
        x: 8.0,
        y: 0.0,
        z: 0.0,
    });
    let handle = manager.add_audio_event(&high);
    assert_ne!(handle, AHSV_NO_SOUND);
    manager.process_request_list();
    assert!(
        manager.active_event_mut_for_test(1001).is_none(),
        "lowest-priority 3D sample must be evicted for the new higher-priority play"
    );
}

#[test]
fn is_playing_already_partitions_2d_from_3d() {
    // C++ MilesAudioManager::isPlayingAlready (1886-1905) scans only
    // m_playingSounds or m_playing3DSounds, never both.
    let mut manager = AudioManager::new();
    manager.init();

    let mut world = test_info("Boom", AudioType::SoundEffect, 0, 0);
    world.type_field = ST_WORLD;
    let mut playing_3d = event_with(world, 1.0);
    playing_3d.set_position(&Coord3D {
        x: 10.0,
        y: 0.0,
        z: 0.0,
    });
    playing_3d.set_playing_handle(1001);
    manager.insert_playing_event_for_test(playing_3d);

    let probe_2d = event_with(test_info("Boom", AudioType::SoundEffect, 0, 0), 1.0);
    assert!(
        !probe_2d.is_positional_audio(),
        "UI/2D probe must not be positional"
    );
    assert!(
        !manager.is_playing_already(&probe_2d),
        "same-name 3D must not count as already-playing for a 2D AC_INTERRUPT"
    );

    let mut world_probe = test_info("Boom", AudioType::SoundEffect, 0, 0);
    world_probe.type_field = ST_WORLD;
    let mut probe_3d = event_with(world_probe, 1.0);
    probe_3d.set_position(&Coord3D {
        x: 20.0,
        y: 0.0,
        z: 0.0,
    });
    assert!(probe_3d.is_positional_audio());
    assert!(
        manager.is_playing_already(&probe_3d),
        "same-name 3D must count as already-playing in the 3D partition"
    );
}

#[test]
fn should_play_locally_player_allies_enemies_match_cpp() {
    // Missing restriction bits default Everyone.
    assert!(should_play_locally_for_players(
        0,
        false,
        1,
        true,
        Some(0),
        true,
        None,
        true,
        AudioLocalityRelationship::Enemies,
    ));
    assert!(should_play_locally_for_players(
        ST_EVERYONE,
        false,
        1,
        true,
        Some(0),
        true,
        None,
        true,
        AudioLocalityRelationship::Enemies,
    ));
    assert!(should_play_locally_for_players(
        ST_PLAYER,
        true,
        1,
        true,
        Some(0),
        true,
        None,
        true,
        AudioLocalityRelationship::Enemies,
    ));

    // ST_PLAYER: only the owning local player hears it.
    assert!(should_play_locally_for_players(
        ST_PLAYER,
        false,
        0,
        true,
        Some(0),
        true,
        None,
        true,
        AudioLocalityRelationship::Allies,
    ));
    assert!(!should_play_locally_for_players(
        ST_PLAYER,
        false,
        1,
        true,
        Some(0),
        true,
        None,
        true,
        AudioLocalityRelationship::Enemies,
    ));

    // ST_PLAYER+ST_UI with no owner still plays.
    assert!(should_play_locally_for_players(
        ST_PLAYER | ST_UI,
        false,
        -1,
        false,
        Some(0),
        true,
        None,
        true,
        AudioLocalityRelationship::Neutral,
    ));
    // ST_PLAYER without owner (and without ST_UI) does not.
    assert!(!should_play_locally_for_players(
        ST_PLAYER,
        false,
        -1,
        false,
        Some(0),
        true,
        None,
        true,
        AudioLocalityRelationship::Neutral,
    ));

    // ST_ALLIES: ally hears it, owner does not (PLAYER was not set).
    assert!(should_play_locally_for_players(
        ST_ALLIES,
        false,
        1,
        true,
        Some(0),
        true,
        None,
        true,
        AudioLocalityRelationship::Allies,
    ));
    assert!(!should_play_locally_for_players(
        ST_ALLIES,
        false,
        0,
        true,
        Some(0),
        true,
        None,
        true,
        AudioLocalityRelationship::Allies,
    ));

    // ST_ENEMIES: only an enemy relationship plays.
    assert!(should_play_locally_for_players(
        ST_ENEMIES,
        false,
        1,
        true,
        Some(0),
        true,
        None,
        true,
        AudioLocalityRelationship::Enemies,
    ));
    assert!(!should_play_locally_for_players(
        ST_ENEMIES,
        false,
        1,
        true,
        Some(0),
        true,
        None,
        true,
        AudioLocalityRelationship::Allies,
    ));
}

#[test]
fn set_listener_position_stores_orientation() {
    let mut manager = AudioManager::new();
    let pos = Coord3D {
        x: 10.0,
        y: 20.0,
        z: 30.0,
    };
    let ori = Coord3D {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };
    manager.set_listener_position(&pos, &ori);
    assert_eq!(manager.get_listener_position().x, 10.0);
    assert_eq!(manager.get_listener_orientation().y, 1.0);
    assert!(
        (stereo_pan(
            &pos,
            0.0,
            1.0,
            &Coord3D {
                x: 20.0,
                y: 20.0,
                z: 30.0
            }
        ) - 1.0)
            .abs()
            < 1e-5
    );
}

#[test]
fn play_failure_session_set_logs_once_per_event() {
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "play_failure_session_set_logs_once_per_event",
    ) {
        return;
    }

    // C++ "Missing Audio File" (AudioFileCache::openFile,
    // MilesAudioManager.cpp:3134) is one line per missing file; the Rust
    // session set keeps the same one-line-per-event rate limit so a mute
    // game surfaces without per-frame spam.
    reset_play_failure_reports_for_tests();
    assert!(report_play_failure_once("MuteLoop", "no sample"));
    assert!(
        !report_play_failure_once("MuteLoop", "no sample"),
        "same event must not log twice per session"
    );
    assert!(
        !report_play_failure_once("MuteLoop", "different reason"),
        "rate limit is per event name, not per reason"
    );
    assert!(report_play_failure_once("OtherLoop", "no sample"));
    assert_eq!(
        play_failure_report_reason_for_tests("MuteLoop").as_deref(),
        Some("no sample"),
        "first reason is the one kept"
    );
    reset_play_failure_reports_for_tests();
    assert!(play_failure_report_reason_for_tests("MuteLoop").is_none());
}

#[test]
fn unresolved_add_audio_event_reports_failure_once() {
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "unresolved_add_audio_event_reports_failure_once",
    ) {
        return;
    }

    // C++ addAudioEvent returns AHSV_Error for unknown names
    // (GameAudio.cpp:393-395). Pre-fix the dropped handle was invisible;
    // now the resolve failure is reported once per event name.
    // Unique event name keeps this independent of the shared session set
    // (no reset, no race with the rate-limit test).
    let mut audio = AudioManager::new();
    audio.init();
    let handle = audio.add_audio_event(&AudioEventRts::with_event_name("NoSuchSoundEventAnywhere"));
    assert_eq!(handle, AHSV_ERROR);
    assert_eq!(
        play_failure_report_reason_for_tests("NoSuchSoundEventAnywhere").as_deref(),
        Some("addAudioEvent: event name unresolved")
    );
    // Second add of the same unresolved name must not grow the report set.
    let handle = audio.add_audio_event(&AudioEventRts::with_event_name("NoSuchSoundEventAnywhere"));
    assert_eq!(handle, AHSV_ERROR);
    assert_eq!(
        play_failure_report_reason_for_tests("NoSuchSoundEventAnywhere").as_deref(),
        Some("addAudioEvent: event name unresolved")
    );
}

#[test]
fn borrowed_owner_locality_uses_supplied_player_without_changing_event_identity() {
    let manager = AudioManager::new();
    let mut info = test_info("OwnerPromotion", AudioType::SoundEffect, 0, 0);
    info.type_field = ST_PLAYER;
    let mut event = event_with(info.clone(), 1.0);
    event.set_object_id(9090);
    event.set_player_index(99);
    assert!(manager.should_play_locally_with_resolver(
        &event,
        &info,
        &OwnerSubmissionLocality,
        Some(3),
    ));
    assert!(!manager.should_play_locally_with_resolver(
        &event,
        &info,
        &OwnerSubmissionLocality,
        Some(4),
    ));
    assert_eq!(event.get_object_id(), 9090);
    assert_eq!(event.player_index, 99);
}

#[test]
fn borrowed_owner_submission_keeps_object_identity_in_the_queued_sound() {
    let mut manager = AudioManager::new();
    manager.init();
    let mut info = test_info("OwnerPromotionQueued", AudioType::SoundEffect, 0, 0);
    info.type_field = ST_EVERYONE;
    let mut event = event_with(info, 1.0);
    event.set_object_id(9091);
    let handle = manager.add_audio_event_for_player(&event, 3);
    assert!(handle >= AHSV_FIRST_HANDLE);
    let queued = manager
        .audio_requests
        .last()
        .unwrap()
        .get_pending_event()
        .unwrap();
    assert_eq!(queued.get_object_id(), 9091);
    assert_eq!(event.get_object_id(), 9091);
}

#[derive(Clone, Copy)]
struct SubmissionLocalityPlayers {
    local: Option<Int>,
    active: Bool,
    observer: Option<Int>,
    existing: &'static [Int],
    teams: &'static [Int],
    relationship: AudioLocalityRelationship,
}

impl AudioLocalityResolver for SubmissionLocalityPlayers {
    fn get_local_player_index(&self) -> Option<Int> {
        self.local
    }
    fn get_observer_look_at_player_index(&self) -> Option<Int> {
        self.observer
    }
    fn is_player_active(&self, _: Int) -> Bool {
        self.active
    }
    fn player_exists(&self, index: Int) -> Bool {
        self.existing.contains(&index)
    }
    fn has_default_team(&self, index: Int) -> Bool {
        self.teams.contains(&index)
    }
    fn get_relationship_to_local_team(&self, _: Int, local: Int) -> AudioLocalityRelationship {
        assert_eq!(
            local,
            if self.active {
                self.local
            } else {
                self.observer.or(self.local)
            }
            .unwrap()
        );
        self.relationship
    }
}

#[test]
fn explicit_locality_admits_registered_events_with_complete_cpp_player_facts() {
    let mut logic_stream = crate::common::random_value::RandomState::default();
    let mut audio_stream = crate::common::random_value::RandomState::default();
    let mut selection = crate::common::audio::audio_event_rts::AudioSelectionStreams {
        logic: &mut logic_stream,
        audio: &mut audio_stream,
    };
    let active = SubmissionLocalityPlayers {
        local: Some(3),
        active: true,
        observer: None,
        existing: &[3, 4],
        teams: &[3, 4],
        relationship: AudioLocalityRelationship::Allies,
    };
    let observing = SubmissionLocalityPlayers {
        active: false,
        observer: Some(4),
        teams: &[4],
        ..active
    };
    let absent = SubmissionLocalityPlayers {
        local: None,
        existing: &[],
        teams: &[],
        ..active
    };
    let cases = [
        (
            "owner",
            active,
            3,
            ST_PLAYER,
            AudioType::SoundEffect,
            false,
            true,
        ),
        (
            "other",
            active,
            4,
            ST_PLAYER,
            AudioType::SoundEffect,
            false,
            false,
        ),
        (
            "ally",
            active,
            4,
            ST_ALLIES,
            AudioType::SoundEffect,
            false,
            true,
        ),
        (
            "ally excludes owner",
            active,
            3,
            ST_ALLIES,
            AudioType::SoundEffect,
            false,
            false,
        ),
        (
            "neutral",
            SubmissionLocalityPlayers {
                relationship: AudioLocalityRelationship::Neutral,
                ..active
            },
            4,
            ST_ALLIES,
            AudioType::SoundEffect,
            false,
            false,
        ),
        (
            "enemy",
            SubmissionLocalityPlayers {
                relationship: AudioLocalityRelationship::Enemies,
                ..active
            },
            4,
            ST_ENEMIES,
            AudioType::SoundEffect,
            false,
            true,
        ),
        (
            "enemy excludes ally",
            active,
            4,
            ST_ENEMIES,
            AudioType::SoundEffect,
            false,
            false,
        ),
        (
            "player precedes allies",
            active,
            4,
            ST_PLAYER | ST_ALLIES,
            AudioType::SoundEffect,
            false,
            false,
        ),
        (
            "observer owner",
            observing,
            4,
            ST_PLAYER,
            AudioType::SoundEffect,
            false,
            true,
        ),
        (
            "dead original owner",
            observing,
            3,
            ST_PLAYER,
            AudioType::SoundEffect,
            false,
            false,
        ),
        (
            "no observer",
            SubmissionLocalityPlayers {
                active: false,
                ..active
            },
            3,
            ST_PLAYER,
            AudioType::SoundEffect,
            false,
            false,
        ),
        (
            "no observed team",
            SubmissionLocalityPlayers {
                teams: &[3],
                ..observing
            },
            4,
            ST_PLAYER,
            AudioType::SoundEffect,
            false,
            false,
        ),
        (
            "no observed player",
            SubmissionLocalityPlayers {
                existing: &[3],
                ..observing
            },
            3,
            ST_PLAYER,
            AudioType::SoundEffect,
            false,
            false,
        ),
        (
            "no local",
            SubmissionLocalityPlayers {
                local: None,
                ..active
            },
            3,
            ST_PLAYER,
            AudioType::SoundEffect,
            false,
            false,
        ),
        (
            "no owner",
            active,
            99,
            ST_PLAYER,
            AudioType::SoundEffect,
            false,
            false,
        ),
        (
            "ownerless UI",
            absent,
            99,
            ST_PLAYER | ST_UI,
            AudioType::SoundEffect,
            false,
            true,
        ),
        (
            "no restrictions",
            absent,
            99,
            0,
            AudioType::SoundEffect,
            false,
            true,
        ),
        (
            "everyone",
            absent,
            99,
            ST_EVERYONE,
            AudioType::SoundEffect,
            false,
            true,
        ),
        (
            "music",
            absent,
            99,
            ST_PLAYER,
            AudioType::Music,
            false,
            true,
        ),
        (
            "uninterruptable",
            absent,
            99,
            ST_PLAYER,
            AudioType::Streaming,
            true,
            true,
        ),
    ];
    for (name, players, source, flags, sound_type, uninterruptable, expected) in cases {
        let mut manager = AudioManager::new();
        manager.init();
        let mut info = test_info(name, sound_type, 0, 0);
        info.type_field = flags;
        manager.register_audio_event_info(info.clone());
        let mut event = AudioEventRts::with_event_name(name);
        event.set_object_id(9092);
        event.set_player_index(99);
        event.set_uninterruptable(uninterruptable);
        let resolver_result =
            manager.should_play_locally_with_resolver(&event, &info, &players, Some(source));
        assert_eq!(
            resolver_result || uninterruptable,
            expected,
            "{name}: resolver oracle"
        );
        let facts = AudioSubmissionLocality::from_resolver(source, &players);
        let next_handle = manager.audio_handle_pool;
        let handle =
            manager.add_audio_event_with_locality_and_selection(&event, &facts, &mut selection);
        assert_eq!(
            manager.audio_handle_pool,
            next_handle + 1,
            "{name}: allocation precedes locality"
        );
        assert_eq!(
            manager.audio_requests.len(),
            usize::from(expected),
            "{name}: admission"
        );
        if expected {
            assert_eq!(handle, next_handle, "{name}");
            let queued = manager
                .audio_requests
                .last()
                .unwrap()
                .get_pending_event()
                .unwrap();
            assert_eq!(queued.get_object_id(), 9092, "{name}: object identity");
            assert_eq!(queued.player_index, 99, "{name}: event identity");
            assert_eq!(
                queued.get_playing_audio_index(),
                event.get_playing_audio_index(),
                "{name}: selected sound is written back"
            );
        } else {
            assert_eq!(handle, AHSV_NOT_FOR_LOCAL, "{name}");
        }
    }
}

#[path = "tests/positional_audio_divisor_tests.rs"]
mod positional_audio_divisor_tests;

struct OwnerSubmissionLocality;
impl AudioLocalityResolver for OwnerSubmissionLocality {
    fn get_local_player_index(&self) -> Option<Int> {
        Some(3)
    }
    fn is_player_active(&self, _: Int) -> Bool {
        true
    }
    fn player_exists(&self, index: Int) -> Bool {
        matches!(index, 3 | 4)
    }
    fn has_default_team(&self, _: Int) -> Bool {
        true
    }
    fn get_relationship_to_local_team(&self, source: Int, local: Int) -> AudioLocalityRelationship {
        if source == local {
            AudioLocalityRelationship::Allies
        } else {
            AudioLocalityRelationship::Enemies
        }
    }
}

#[test]
fn stream_initial_volume_omits_shift_but_adjusted_volume_includes_it() {
    // C++ MilesAudioManager::playAudioEvent stream branch
    // (MilesAudioManager.cpp:670-678): initial stream volume is
    // slider * event->getVolume() with NO getVolumeShift(). Samples
    // (initFilters/initFilters3D) and adjustPlayingVolume DO include shift.
    use crate::common::audio::rodio_spatial::{miles_initial_slider_volume, miles_slider_volume};

    for sound_type in [AudioType::Music, AudioType::Streaming] {
        let mut event = AudioEventRts::with_event_name("Streamed");
        event.set_audio_event_info(Arc::new(AudioEventInfo {
            sound_type,
            sound_type_field: sound_type,
            audio_name: "Streamed".to_string(),
            ..test_info("Streamed", sound_type, 0, 0)
        }));
        event.set_volume(0.8);
        event.set_volume_shift(0.5);

        let sliders = MilesVolumeSliders {
            music_volume: 0.55,
            speech_volume: 0.4,
            ..MilesVolumeSliders::default()
        };
        let slider = if sound_type == AudioType::Music { 0.55 } else { 0.4 };

        // Initial play: shift omitted → volume * slider.
        let initial = miles_initial_slider_volume(&event, &sliders);
        assert!(
            (initial - 0.8 * slider).abs() < 1e-5,
            "{sound_type:?} initial stream volume must omit volumeShift: {initial}"
        );
        // Slider-change adjustment: shift re-added → volume * shift * slider.
        let adjusted = miles_slider_volume(&event, &sliders);
        assert!(
            (adjusted - 0.8 * 0.5 * slider).abs() < 1e-5,
            "{sound_type:?} adjusted stream volume must include volumeShift: {adjusted}"
        );
    }

    // Samples keep volumeShift in the initial volume, matching initFilters.
    let mut sample = AudioEventRts::with_event_name("Boom");
    sample.set_audio_event_info(Arc::new(test_info("Boom", AudioType::SoundEffect, 0, 0)));
    sample.set_volume(0.8);
    sample.set_volume_shift(0.5);
    let sliders = MilesVolumeSliders::default();
    let initial = miles_initial_slider_volume(&sample, &sliders);
    assert!(
        (initial - 0.8 * 0.5 * sliders.sound_volume).abs() < 1e-5,
        "sample initial volume must include volumeShift: {initial}"
    );
}
