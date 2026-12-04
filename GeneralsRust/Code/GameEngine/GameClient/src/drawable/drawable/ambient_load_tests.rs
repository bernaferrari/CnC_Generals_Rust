//! Hosted archive restore resolves sound overrides through the receiving catalog.
use super::*;
use game_engine::common::audio::audio_event_rts::AudioEventInfo;
use game_engine::common::audio::dynamic_audio_event_info::DynamicAudioEventInfo;
use std::sync::Arc;

fn definition() -> AudioEventInfo {
    AudioEventInfo {
        audio_name: "OwnedAmbientBase".into(),
        control: 1,
        loop_count: 0,
        sounds: vec!["OwnedAmbientLoop".into()],
        ..AudioEventInfo::default()
    }
}
#[test]
fn native_archive_resolves_custom_ambient_from_receiving_catalog() {
    crate::test_support::ensure_ambient_host();
    let source_base = definition();
    let mut receiving_base = definition();
    receiving_base.sounds = vec!["ReceivingLoop".into()];
    let mut source_audio = game_engine::common::audio::AudioManager::new();
    source_audio.register_audio_event_info(source_base.clone());
    let mut receiving_audio = game_engine::common::audio::AudioManager::new();
    receiving_audio.register_audio_event_info(receiving_base.clone());
    let source_audio = Arc::new(std::sync::Mutex::new(source_audio));
    let receiving_audio = Arc::new(std::sync::Mutex::new(receiving_audio));

    let mut saved = BasicDrawable::new(DrawableId(77));
    let mut custom = DynamicAudioEventInfo::from_base_info(&source_base);
    custom.override_audio_name(" CUSTOM 77 OwnedAmbientBase");
    custom.override_volume(0.75);
    saved.custom_sound_ambient_base_name = Some(source_base.audio_name.clone());
    saved.custom_sound_ambient_dynamic_info = Some(custom);
    let archive = saved.capture_archive().unwrap();

    let mut loaded = BasicDrawable::new(DrawableId(0));
    loaded
        .apply_archive(
            &archive,
            Some(&receiving_audio),
            true,
            DisabledIconContent::Compatibility,
        )
        .unwrap();
    let loaded = loaded.custom_sound_ambient_dynamic_info.as_ref().unwrap();
    assert_eq!(loaded.get_original_name(), "OwnedAmbientBase");
    assert_eq!(loaded.get_audio_event_info().audio_name, " CUSTOM 77 OwnedAmbientBase");
    assert_eq!((loaded.get_audio_event_info().control, loaded.get_audio_event_info().loop_count), (1, 0));
    assert_eq!(loaded.get_audio_event_info().sounds, receiving_base.sounds);
    assert_eq!(loaded.get_audio_event_info().volume, 0.75);
    assert!(
        source_audio
            .lock()
            .unwrap()
            .find_audio_event_info(" CUSTOM 77 OwnedAmbientBase")
            .is_none()
    );
    assert!(
        receiving_audio
            .lock()
            .unwrap()
            .find_audio_event_info(" CUSTOM 77 OwnedAmbientBase")
            .is_none()
    );
}
