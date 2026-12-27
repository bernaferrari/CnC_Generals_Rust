#![cfg(not(target_arch = "wasm32"))]

use super::*;
use rodio::Source;
use std::io::Read;
use std::num::{NonZeroU16, NonZeroU32};
use std::process::Stdio;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

const CHILD_MODE: &str = "GENERALS_RODIO_VOICE_OWNER_CHILD";
const CHILD_TIMEOUT: Duration = Duration::from_secs(20);

fn read_pipe(mut pipe: impl Read) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn run_exact_child(test_name: &str) {
    let module = module_path!()
        .strip_prefix(concat!(env!("CARGO_CRATE_NAME"), "::"))
        .unwrap_or(module_path!());
    let exact_name = format!("{module}::{test_name}");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(&exact_name)
        .arg("--nocapture")
        .env(CHILD_MODE, "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let out_reader = thread::spawn(move || read_pipe(stdout).unwrap());
    let err_reader = thread::spawn(move || read_pipe(stderr).unwrap());
    let deadline = Instant::now() + CHILD_TIMEOUT;
    let (status, timed_out) = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break (status, false);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            break (child.wait().unwrap(), true);
        }
        thread::sleep(Duration::from_millis(10));
    };
    let stdout = String::from_utf8_lossy(&out_reader.join().unwrap()).into_owned();
    let stderr = String::from_utf8_lossy(&err_reader.join().unwrap()).into_owned();
    assert!(
        !timed_out,
        "offline Rodio voice test timed out: {stdout}{stderr}"
    );
    assert!(
        status.success(),
        "offline Rodio voice test failed: {stdout}{stderr}"
    );
    assert!(
        stdout.contains("1 passed; 0 failed"),
        "child did not run exactly one test: {stdout}{stderr}"
    );
}

fn empty_hook() -> RodioPlaybackHook {
    RodioPlaybackHook::new(Arc::new(AudioFileCache::new(16 * 1024 * 1024)))
}

fn offline_mixer() -> (rodio::mixer::Mixer, rodio::mixer::MixerSource) {
    rodio::mixer::mixer(
        NonZeroU16::new(2).unwrap(),
        NonZeroU32::new(44_100).unwrap(),
    )
}

fn finite_pcm(sample: f32, frames: usize) -> rodio::buffer::SamplesBuffer {
    rodio::buffer::SamplesBuffer::new(
        NonZeroU16::new(1).expect("channels"),
        NonZeroU32::new(44_100).expect("sample_rate"),
        vec![sample; frames],
    )
}

#[cfg(feature = "audio")]
#[test]
fn presentation_regression_audio_cache_releases_failed_stopped_and_finished_voices() {
    let _services = crate::common::common_services::CommonServicesScope::new();
    let fixtures = tempfile::tempdir().unwrap();
    let mono = include_bytes!("../fixtures/ima_mono.wav");
    let cache = Arc::new(AudioFileCache::new(mono.len()));
    let (mixer, mut output) = offline_mixer();
    let mut hook = RodioPlaybackHook::new(Arc::clone(&cache));
    hook.offline_mixer = Some(mixer);

    let cue = |name: &str, bytes: &[u8], handle| {
        let path = fixtures.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let mut event = AudioEventRts::with_event_name("PlayingCue");
        event.set_playing_handle(handle);
        event.set_audio_event_info(AudioEventInfo {
            audio_name: "PlayingCue".into(),
            sound_type: AudioType::SoundEffect,
            volume: 1.0,
            ..Default::default()
        }.into());
        event.filename_to_load = path.to_string_lossy().into_owned();
        event
    };
    let bad = cue("broken.wav", b"not an audio stream", 1001);
    let first = cue("one.wav", mono, 1002);
    let second = cue("two.wav", mono, 1003);
    assert!(hook.play(&bad).is_err());
    hook.play(&first).unwrap();
    assert_eq!(cache.get_statistics().eviction_count, 1);
    assert!(hook.play(&second).is_err(), "active voice must pin its sample");

    // Reopening a filename after clear gives the new voice a different pin.
    cache.clear_cache();
    let mut same = first.clone();
    same.set_playing_handle(1004);
    hook.play(&same).unwrap();
    hook.stop(1002);
    assert!(hook.play(&second).is_err(), "retired voice released new sample");
    hook.stop(1004);
    hook.play(&second).unwrap();
    for _ in output.by_ref().take(44_100) {}
    assert!(!hook.is_playing(1003));
    hook.play(&first).unwrap();
    assert_eq!(cache.get_statistics().eviction_count, 3);
}

#[cfg(feature = "audio")]
#[test]
fn presentation_regression_ima_script_duration_matches_mono_and_stereo_playback() {
    let _services = crate::common::common_services::CommonServicesScope::new();
    let fixtures = tempfile::tempdir().unwrap();
    let manager = AudioManager::new();
    for (filename, bytes) in [
        ("mono.wav", &include_bytes!("../fixtures/ima_mono.wav")[..]),
        ("stereo.wav", &include_bytes!("../fixtures/ima_stereo.wav")[..]),
    ] {
        let path = fixtures.path().join(filename);
        std::fs::write(&path, bytes).unwrap();
        let path = path.to_str().unwrap();
        let samples = RodioPlaybackHook::decode_source(path, Arc::new(bytes.to_vec())).unwrap();
        // Both fixtures carry 160 usable frames at 8 kHz, excluding the
        // block padding specified by the fact chunk.
        assert_eq!(samples.total_duration().unwrap(), Duration::from_millis(20));
        assert_eq!(manager.get_file_length_ms(path), 20.0);
    }
}

#[test]
fn miles_lowpass_is_frequency_selective_not_scalar_gain() {
    fn sine_pcm(frequency: f32, frames: usize) -> rodio::buffer::SamplesBuffer {
        let sample_rate = 44_100.0;
        let samples = (0..frames)
            .map(|index| {
                (2.0 * std::f32::consts::PI * frequency * index as f32 / sample_rate).sin() * 0.8
            })
            .collect::<Vec<_>>();
        rodio::buffer::SamplesBuffer::new(
            NonZeroU16::new(1).expect("channels"),
            NonZeroU32::new(44_100).expect("sample_rate"),
            samples,
        )
    }
    fn steady_rms(source: MilesLowPassSource, frames: usize) -> f32 {
        let samples = source.take(frames).collect::<Vec<_>>();
        let steady = &samples[1_024..];
        (steady.iter().map(|sample| sample * sample).sum::<f32>() / steady.len() as f32).sqrt()
    }

    const FRAMES: usize = 8_192;
    // Cutoff is 25% of Nyquist (5512.5 Hz at 44.1 kHz). A 11 kHz tone is
    // attenuated strongly, while a 440 Hz tone remains essentially intact.
    let high = steady_rms(
        MilesLowPassSource::new(Box::new(sine_pcm(11_000.0, FRAMES)), 0.25),
        FRAMES,
    );
    let low = steady_rms(
        MilesLowPassSource::new(Box::new(sine_pcm(440.0, FRAMES)), 0.25),
        FRAMES,
    );
    assert!(
        high < low * 0.35,
        "occlusion did not selectively attenuate highs: high={high}, low={low}"
    );
    assert!(low > 0.45, "low-frequency passthrough RMS was {low}");
}

#[test]
fn cue_limits_and_interruptions_follow_each_managers_playing_list() {
    if std::env::var_os(CHILD_MODE).is_none() {
        run_exact_child("cue_limits_and_interruptions_follow_each_managers_playing_list");
        return;
    }
    let _services = crate::common::common_services::CommonServicesScope::new();
    let path = std::env::temp_dir().join(format!("generals-cue-owner-{}.wav", std::process::id()));
    let spec = hound::WavSpec {
        channels: 1, sample_rate: 8_000, bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, spec).unwrap();
    for _ in 0..8_000 {
        writer.write_sample(5_000_i16).unwrap();
    }
    writer.finalize().unwrap();

    fn manager() -> (AudioManager, rodio::mixer::MixerSource) {
        let (mixer, output) = offline_mixer();
        let mut hook = empty_hook();
        hook.offline_mixer = Some(mixer);
        let mut manager = AudioManager::with_playback_hook(Box::new(hook));
        manager.init();
        (manager, output)
    }
    fn event(path: &std::path::Path, interrupt: bool) -> AudioEventRts {
        let mut event = AudioEventRts::with_event_name("OwnedCue");
        event.set_audio_event_info(AudioEventInfo {
            audio_name: "OwnedCue".into(),
            sound_type: AudioType::SoundEffect,
            limit: 1,
            control: if interrupt { AC_INTERRUPT } else { 0 },
            volume: 1.0,
            ..Default::default()
        }.into());
        event.filename_to_load = path.to_string_lossy().into_owned();
        event.set_volume(1.0);
        event
    }
    fn add(manager: &mut AudioManager, event: &AudioEventRts) -> AudioHandle {
        let mut audio_random = std::mem::take(&mut manager.audio_random);
        let handle = manager.add_audio_event_with_submission_and_selection(
            event, AudioSubmission::Ambient(None),
            &mut crate::common::audio::audio_event_rts::AmbientAudioSelection(&mut audio_random),
            true, None,
        );
        manager.audio_random = audio_random;
        handle
    }
    let (mut a, mut out_a) = manager();
    let (mut b, mut out_b) = manager();
    // Exercise authored defaults through the same manager admission path as
    // playback. A negative authored limit is not the unlimited sentinel:
    // Miles only exempts zero and rejects -1 even with an empty playing list.
    for manager in [&mut a, &mut b] {
        crate::common::ini::INI::new()
            .with_inline_source(
                "AudioEvent DefaultSoundEffect\nEnd\n\
                 AudioEvent DefaultCue\nEnd\n\
                 AudioEvent ZeroCue\n Limit = 0\nEnd\n\
                 AudioEvent NegativeCue\n Limit = -1\nEnd\n",
                |ini| ini.parse_current_file_into_audio(manager),
            )
            .unwrap();
    }
    fn authored(manager: &AudioManager, name: &str, path: &std::path::Path) -> AudioEventRts {
        let mut event = AudioEventRts::with_event_name(name);
        event.set_audio_event_info(manager.find_audio_event_info(name).unwrap());
        event.filename_to_load = path.to_string_lossy().into_owned();
        event.set_volume(1.0);
        event
    }
    for manager in [&mut a, &mut b] {
        let default = authored(manager, "DefaultCue", &path);
        let zero = authored(manager, "ZeroCue", &path);
        let negative = authored(manager, "NegativeCue", &path);
        let mut direct = AudioEventRts::with_event_name("DirectDefaultCue");
        direct.set_audio_event_info(AudioEventInfo {
            audio_name: "DirectDefaultCue".into(),
            ..Default::default()
        }.into());
        direct.filename_to_load = path.to_string_lossy().into_owned();
        direct.set_volume(1.0);
        assert_eq!(add(manager, &negative), AHSV_NO_SOUND);
        let handles = [
            add(manager, &default), add(manager, &default),
            add(manager, &zero), add(manager, &zero),
            add(manager, &direct), add(manager, &direct),
        ];
        assert!(handles.iter().all(|&handle| handle >= AHSV_FIRST_HANDLE));
        manager.process_request_list();
        assert!(handles.iter().all(|&handle| manager.is_currently_playing(handle)));
        for handle in handles {
            manager.remove_audio_event(handle);
        }
        manager.process_request_list();
    }
    let normal = event(&path, false);
    let interrupt = event(&path, true);
    let a_first = add(&mut a, &normal);
    let b_first = add(&mut b, &normal);
    assert!(a_first >= AHSV_FIRST_HANDLE);
    assert_eq!(a_first, b_first);
    a.process_request_list();
    b.process_request_list();
    assert!(a.is_currently_playing(a_first));
    assert!(b.is_currently_playing(b_first));
    assert_eq!(add(&mut a, &normal), AHSV_NO_SOUND);
    assert_eq!(add(&mut b, &normal), AHSV_NO_SOUND);

    // The sink completes before the frame's playing-list sweep. Miles still
    // counts that list entry, and may select it as the interruption victim.
    for _ in out_a.by_ref().take(100_000) {}
    assert!(!a.is_currently_playing(a_first));
    assert!(a.is_playing_already(&normal));
    assert_eq!(add(&mut a, &normal), AHSV_NO_SOUND);
    let mut probe = interrupt.clone();
    assert!(!a.does_violate_limit(&mut probe));
    assert_eq!(probe.get_handle_to_kill(), a_first);
    let replacement = add(&mut a, &interrupt);
    assert!(replacement >= AHSV_FIRST_HANDLE);
    assert_eq!(add(&mut a, &interrupt), AHSV_NO_SOUND);
    a.process_request_list();
    assert!(a.is_currently_playing(replacement));
    assert!(b.is_currently_playing(b_first));
    assert_eq!(add(&mut b, &normal), AHSV_NO_SOUND);

    a.remove_audio_event(replacement);
    a.process_request_list();
    assert!(!a.is_currently_playing(replacement));
    assert!(b.is_currently_playing(b_first));
    assert!(add(&mut a, &normal) >= AHSV_FIRST_HANDLE);
    // Keep both offline mixers alive until all observations are complete.
    let _ = out_b.next();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn offline_managers_keep_live_stream_sliders_and_pause_on_the_receiving_sinks() {
    if std::env::var_os(CHILD_MODE).is_none() {
        run_exact_child("offline_managers_keep_live_stream_sliders_and_pause_on_the_receiving_sinks");
        return;
    }

    fn manager() -> (AudioManager, rodio::mixer::MixerSource) {
        let (mixer, output) = offline_mixer();
        let hook = empty_hook();
        let mut events = Vec::new();
        for (handle, kind) in [(1001, AudioType::Music), (1002, AudioType::Streaming)] {
            let sink = Player::connect_new(&mixer);
            sink.append(finite_pcm(0.1, 128).repeat_infinite());
            hook.sinks.lock().insert(
                handle,
                RodioSinkState::new(
                    RodioVoice::Flat(sink),
                    1.0,
                    None,
                    (10.0, 100.0),
                    None,
                ),
            );
            let mut event = AudioEventRts::with_event_name("Stream");
            event.set_playing_handle(handle);
            event.set_audio_event_info(
                AudioEventInfo {
                    audio_name: "Stream".into(),
                    sound_type: kind,
                    ..Default::default()
                }
                .into(),
            );
            event.set_volume(1.0);
            event.set_volume_shift(2.0);
            events.push(event);
        }
        let mut manager = AudioManager::with_playback_hook(Box::new(hook));
        for event in events {
            manager.active_audio_events.insert(event.get_playing_handle(), event);
        }
        (manager, output)
    }
    fn peak(output: &mut rodio::mixer::MixerSource) -> f32 {
        // Rodio applies Player controls every 5 ms; discard the transition,
        // then check the steady-state PCM rather than a peak from the old gain.
        for _ in output.by_ref().take(2048) {}
        output.by_ref().take(4096).map(f32::abs).fold(0.0, f32::max)
    }
    fn assert_peak(output: &mut rodio::mixer::MixerSource, expected: f32, tolerance: f32) {
        let actual = peak(output);
        assert!(
            (actual - expected).abs() < tolerance,
            "steady PCM peak {actual}, expected {expected} ± {tolerance}"
        );
    }
    fn service(manager: &mut AudioManager) {
        manager.process_playing_list(&mut |_| true);
    }

    // Real Rodio players and PCM, without a physical output device: this
    // cannot establish hardware routing or that a human heard the result.
    let (mut a, mut out_a) = manager();
    let (mut b, mut out_b) = manager();
    for manager in [&mut a, &mut b] {
        manager.set_volume(1.0, AudioAffect::MusicSystemSetting);
        manager.set_volume(1.0, AudioAffect::SpeechSystemSetting);
        manager.pause_audio(AudioAffect::Speech);
        service(manager);
    }
    assert_peak(&mut out_a, 0.2, 0.01);
    assert_peak(&mut out_b, 0.2, 0.01);

    a.set_volume(0.25, AudioAffect::MusicSystemSetting);
    service(&mut a);
    assert_peak(&mut out_a, 0.05, 0.01);
    assert_peak(&mut out_b, 0.2, 0.01);

    a.pause_audio(AudioAffect::Music);
    assert_peak(&mut out_a, 0.0, 1.0e-6);
    a.set_volume(0.75, AudioAffect::SpeechSystemSetting);
    service(&mut a);
    a.resume_audio(AudioAffect::Speech);
    assert_peak(&mut out_a, 0.15, 0.01);
    assert_peak(&mut out_b, 0.2, 0.01);
    a.pause_audio(AudioAffect::Speech);
    a.resume_audio(AudioAffect::Music);
    assert_peak(&mut out_a, 0.05, 0.01);
}

#[test]
fn offline_flat_voice_preserves_pause_volume_completion_and_registry_removal() {
    if std::env::var_os(CHILD_MODE).is_none() {
        run_exact_child(
            "offline_flat_voice_preserves_pause_volume_completion_and_registry_removal",
        );
        return;
    }

    // A real Player is driven by an in-memory Rodio mixer, not an output device.
    // The assertion checks generated PCM, not that sound was heard.
    let (mixer, mut output) = offline_mixer();
    let sink = Player::connect_new(&mixer);
    sink.append(finite_pcm(0.4, 4_096));
    let hook = Arc::new(empty_hook());
    hook.sinks.lock().insert(
        1_001,
        RodioSinkState::new(
            RodioVoice::Flat(sink),
            0.5,
            None,
            (10.0, 100.0),
            None,
        ),
    );

    hook.set_sink_volume(1_001, 0.5);
    assert!(hook.is_playing(1_001));
    hook.pause(1_001);
    assert!(hook.is_sink_paused(1_001));
    let paused = output.by_ref().take(256).collect::<Vec<_>>();
    assert_eq!(paused.len(), 256);
    assert!(paused.iter().all(|sample| sample.abs() <= 1.0e-7));

    hook.resume(1_001);
    assert!(!hook.is_sink_paused(1_001));
    let audible = output.by_ref().take(2_048).collect::<Vec<_>>();
    let peak = audible
        .iter()
        .map(|sample| sample.abs())
        .fold(0.0, Real::max);
    assert!(
        peak > 0.15 && peak < 0.25,
        "volume-scaled PCM peak was {peak}"
    );

    // Pump the finite source to completion on the test thread.
    for _ in output.by_ref().take(20_000) {}
    assert!(!hook.is_playing(1_001));
}

#[test]
fn offline_spatial_voice_preserves_listener_pan_and_volume_controls() {
    if std::env::var_os(CHILD_MODE).is_none() {
        run_exact_child("offline_spatial_voice_preserves_listener_pan_and_volume_controls");
        return;
    }

    let (mixer, mut output) = offline_mixer();
    let sink =
        SpatialPlayer::connect_new(&mixer, [0.0, 0.0, -1.0], [-0.1, 0.0, 0.0], [0.1, 0.0, 0.0]);
    sink.append(finite_pcm(0.4, 8_192));
    let hook = Arc::new(empty_hook());
    hook.sinks.lock().insert(
        1_002,
        RodioSinkState::new(
            RodioVoice::Spatial(sink),
            0.5,
            Some(Coord3D {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            }),
            (10.0, 100.0),
            None,
        ),
    );
    hook.set_listener_position(&Coord3D::ZERO);
    hook.set_listener_orientation(&Coord3D {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    });
    hook.set_sink_volume(1_002, 0.5);

    let samples = output.by_ref().take(16_384).collect::<Vec<_>>();
    let peak = samples
        .iter()
        .map(|sample| sample.abs())
        .fold(0.0, Real::max);
    assert!(
        peak > 0.05 && peak < 0.25,
        "spatial volume-scaled peak was {peak}"
    );
    let (left, right) = samples
        .chunks_exact(2)
        .fold((0.0, 0.0), |(left, right), pair| {
            (left + pair[0].abs(), right + pair[1].abs())
        });
    let total = left + right;
    assert!(
        total > 1.0,
        "offline spatial source produced too little PCM: {total}"
    );
    assert!(
        (left - right).abs() > total * 0.05,
        "listener pan did not measurably change channel balance: left={left}, right={right}"
    );
}

#[test]
fn offline_voice_registry_serializes_concurrent_hook_controls() {
    if std::env::var_os(CHILD_MODE).is_none() {
        run_exact_child("offline_voice_registry_serializes_concurrent_hook_controls");
        return;
    }

    let (mixer, mut output) = offline_mixer();
    let sink = Player::connect_new(&mixer);
    sink.append(finite_pcm(0.4, 128).repeat_infinite());
    let hook = Arc::new(empty_hook());
    hook.sinks.lock().insert(
        1_003,
        RodioSinkState::new(
            RodioVoice::Flat(sink),
            0.5,
            None,
            (10.0, 100.0),
            None,
        ),
    );

    let rendezvous = Arc::new(Barrier::new(3));
    let first_barrier = rendezvous.clone();
    let second_barrier = rendezvous.clone();
    let render_thread = thread::spawn(move || {
        for _ in 0..256 {
            rendezvous.wait();
            // Drive real Player callback state while other threads change controls.
            assert_eq!(output.by_ref().take(32).count(), 32);
        }
        output
    });
    let first = hook.clone();
    let first_thread = thread::spawn(move || {
        for index in 0..256 {
            first_barrier.wait();
            first.pause(1_003);
            first.resume(1_003);
            first.set_sink_volume(1_003, (index % 10) as Real / 10.0);
            assert!(first.is_playing(1_003));
        }
    });
    let second = hook.clone();
    let second_thread = thread::spawn(move || {
        for index in 0..256 {
            second_barrier.wait();
            second.set_listener_position(&Coord3D {
                x: index as Real,
                y: 0.0,
                z: 1.0,
            });
            second.set_listener_orientation(&Coord3D {
                x: 0.0,
                y: 1.0,
                z: (index % 5) as Real,
            });
            second.pause(1_003);
            second.resume(1_003);
            assert!(second.is_playing(1_003));
        }
    });
    first_thread.join().unwrap();
    second_thread.join().unwrap();
    let mut output = render_thread.join().unwrap();

    // Set deterministic final values after concurrent controls, then consume
    // real samples from the offline mixer while the source remains infinite.
    hook.set_sink_volume(1_003, 0.5);
    hook.pause(1_003);
    // Rodio applies controls every5ms; flush one full control interval.
    for _ in output.by_ref().take(512) {}
    let paused = output.by_ref().take(128).collect::<Vec<_>>();
    assert_eq!(paused.len(), 128);
    assert!(paused.iter().all(|sample| sample.abs() <= 1.0e-7));
    hook.resume(1_003);
    let audible = output.by_ref().take(2_048).collect::<Vec<_>>();
    let peak = audible
        .iter()
        .map(|sample| sample.abs())
        .fold(0.0, Real::max);
    assert!(
        peak > 0.15 && peak < 0.25,
        "concurrent voice PCM peak was {peak}"
    );

    hook.stop(1_003);
    assert!(!hook.is_playing(1_003));
}

#[test]
fn offline_positional_occlusion_survives_volume_refreshes() {
    if std::env::var_os(CHILD_MODE).is_none() {
        run_exact_child("offline_positional_occlusion_survives_volume_refreshes");
        return;
    }

    let _services = crate::common::common_services::CommonServicesScope::new();
    let path = std::env::temp_dir().join(format!(
        "generals-occluded-positional-{}.wav",
        std::process::id()
    ));
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 44_100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, spec).unwrap();
    for index in 0..44_100 {
        let phase = 2.0 * std::f32::consts::PI * 11_000.0 * index as f32 / 44_100.0;
        writer
            .write_sample((phase.sin() * 13_000.0) as i16)
            .unwrap();
    }
    writer.finalize().unwrap();

    let (mixer, mut output) = offline_mixer();
    let mut hook = empty_hook();
    hook.offline_mixer = Some(mixer);
    let mut event = AudioEventRts::with_event_name("OccludedPositional");
    event.set_playing_handle(1_004);
    event.set_position(&Coord3D::ZERO);
    event.set_audio_event_info(
        AudioEventInfo {
            audio_name: "OccludedPositional".into(),
            sound_type: AudioType::SoundEffect,
            type_field: crate::common::audio::audio_event_rts::ST_WORLD,
            volume: 1.0,
            low_pass_freq: 0.25,
            min_distance: 10.0,
            max_distance: 100.0,
            ..Default::default()
        }
        .into(),
    );
    event.filename_to_load = path.to_string_lossy().into_owned();
    event.set_volume(1.0);
    event.set_volume_shift(1.0);
    event.playback_sliders = Some(MilesVolumeSliders {
        sound_3d_volume: 1.0,
        ..Default::default()
    });
    hook.play_with_visibility(&event, false).unwrap();

    fn steady_peak(output: &mut rodio::mixer::MixerSource) -> f32 {
        // Rodio applies Player controls every 5 ms; discard the transition,
        // then measure steady-state PCM.
        for _ in output.by_ref().take(2_048) {}
        output
            .by_ref()
            .take(4_096)
            .map(f32::abs)
            .fold(0.0, Real::max)
    }
    fn assert_same_gain(occluded: f32, refreshed: f32) {
        assert!(
            (refreshed - occluded).abs() < occluded * 0.2 + 1.0e-4,
            "volume refresh changed occluded positional gain: before={occluded}, after={refreshed}"
        );
    }

    let occluded = steady_peak(&mut output);
    assert!(
        occluded > 0.005,
        "occluded positional playback produced no measurable PCM: {occluded}"
    );
    assert!(
        occluded < 0.20,
        "off-screen positional occlusion did not attenuate high-frequency PCM: {occluded}"
    );

    // The per-frame positional refresh must not erase the one-time occlusion term.
    hook.set_event_volume(&event);
    assert_same_gain(occluded, steady_peak(&mut output));

    // Direct volume adjustment/fading paths use the same independent mixer term.
    hook.set_sink_volume(1_004, 1.0);
    assert_same_gain(occluded, steady_peak(&mut output));

    // A distant impact should lose more high-frequency energy even on
    // screen. Replaying the unmodified event must recover its full attack.
    let play_peak = |event: &AudioEventRts| {
        let (mixer, mut output) = offline_mixer();
        let mut hook = empty_hook();
        hook.offline_mixer = Some(mixer);
        hook.play_with_visibility(event, true).unwrap();
        steady_peak(&mut output)
    };
    let mut distant = event.clone();
    distant.impact_cutoff_hz = Some(1800.);
    let filtered = play_peak(&distant.clone());
    assert!(filtered > 0. && filtered < occluded * 0.25);
    assert!(play_peak(&event) > occluded);

    std::fs::remove_file(path).unwrap();
}

#[test]
fn music_loop_queries_follow_only_samples_consumed_by_the_receiving_mixer() {
    fn music() -> (RodioPlaybackHook, rodio::mixer::MixerSource) {
        let (mixer, output) = offline_mixer();
        let voice = RodioVoice::Flat(Player::connect_new(&mixer));
        let loops = voice.append_event(finite_pcm(0.25, 441), true);
        let hook = empty_hook();
        hook.sinks.lock().insert(
            1001,
            RodioSinkState::new(voice, 1.0, None, (0.0, 0.0), loops),
        );
        (hook, output)
    }
    let (own, mut samples) = music();
    let (other, _other_samples) = music();
    assert_eq!(own.music_loop_count(1001), 0);
    // The offline mixer may emit silence before admitting its first voice.
    assert!(samples.by_ref().take(44_100).any(|sample| sample != 0.0));
    // 441 mono frames at 44.1 kHz become 882 stereo output samples per lap.
    assert_eq!(samples.by_ref().take(3 * 882 + 100).count(), 3 * 882 + 100);
    assert_eq!(own.music_loop_count(1001), 3);
    own.pause(1001);
    samples.by_ref().take(4 * 882).for_each(drop);
    let paused = own.music_loop_count(1001);
    samples.by_ref().take(4 * 882).for_each(drop);
    assert_eq!(own.music_loop_count(1001), paused);
    assert_eq!(other.music_loop_count(1001), 0);
    own.resume(1001);
    samples.by_ref().take(4 * 882).for_each(drop);
    assert!(own.music_loop_count(1001) > paused);
    own.stop(1001);
    assert_eq!(own.music_loop_count(1001), 0);
}
