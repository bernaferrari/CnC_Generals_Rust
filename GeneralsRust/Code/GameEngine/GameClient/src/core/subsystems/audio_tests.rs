//! Cues play on the mixer of the client they were given to.

use super::*;
use crate::message_stream::game_message::Coord3D;
use game_engine::common::audio::{
    AudioEventInfo, AudioEventRts, AudioManager, SoundPlaybackHook, ST_GLOBAL,
};
use std::sync::{Arc, Mutex};

struct Receipt(Arc<Mutex<Vec<(u32, f32, Option<(f32, f32, f32)>)>>>);

impl SoundPlaybackHook for Receipt {
    fn play(&self, event: &AudioEventRts) -> Result<(), String> {
        let position = event.get_position().map(|p| (p.x, p.y, p.z));
        self.0.lock().unwrap().push((
            event.get_playing_handle(),
            event.get_audio_event_info().unwrap().volume,
            position,
        ));
        Ok(())
    }
    fn stop(&self, _: u32) {}
    fn pause(&self, _: u32) {}
    fn resume(&self, _: u32) {}
    fn is_playing(&self, _: u32) -> bool {
        true
    }
}

fn receiving_audio(
    volume: f32,
    receipts: Arc<Mutex<Vec<(u32, f32, Option<(f32, f32, f32)>)>>>,
) -> Arc<Mutex<AudioManager>> {
    let mut manager = AudioManager::with_playback_hook(Box::new(Receipt(receipts)));
    manager.init();
    manager.register_audio_event_info(AudioEventInfo {
        audio_name: "OwnedDirectCue".into(),
        sounds: vec!["owned_sample".into()],
        type_field: ST_GLOBAL,
        volume,
        limit: 1,
        ..Default::default()
    });
    Arc::new(Mutex::new(manager))
}

#[test]
fn direct_cues_use_receiving_manager_definition_and_playback() {
    crate::test_support::ensure_ambient_host();
    let receipts_a = Arc::new(Mutex::new(Vec::new()));
    let receipts_b = Arc::new(Mutex::new(Vec::new()));
    let device_a = receiving_audio(0.4, Arc::clone(&receipts_a));
    let device_b = receiving_audio(0.8, Arc::clone(&receipts_b));
    let mut a = AudioSubsystem::new().unwrap();
    let mut b = AudioSubsystem::new().unwrap();
    a.bind_common_audio_device(Arc::clone(&device_a));
    b.bind_common_audio_device(Arc::clone(&device_b));
    a.play_event("OwnedDirectCue", Some(Coord3D::new(1.0, 2.0, 3.0)))
        .unwrap();
    assert_eq!(
        device_a
            .lock()
            .unwrap()
            .pending_play_request_count_for("OwnedDirectCue"),
        1
    );
    assert_eq!(
        device_b
            .lock()
            .unwrap()
            .pending_play_request_count_for("OwnedDirectCue"),
        0
    );
    b.play_event("OwnedDirectCue", Some(Coord3D::new(4.0, 5.0, 6.0)))
        .unwrap();
    a.play_event("OwnedDirectCue", None).unwrap();
    assert_eq!(
        device_a
            .lock()
            .unwrap()
            .pending_play_request_count_for("OwnedDirectCue"),
        1
    );
    device_a.lock().unwrap().process_request_list();
    device_b.lock().unwrap().process_request_list();
    let first = receipts_a.lock().unwrap();
    let second = receipts_b.lock().unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 1);
    assert!(first[0].0 >= 1000 && second[0].0 >= 1000);
    assert_eq!((first[0].1, first[0].2), (0.4, Some((1.0, 2.0, 3.0))));
    assert_eq!((second[0].1, second[0].2), (0.8, Some((4.0, 5.0, 6.0))));
    assert!(device_a.lock().unwrap().is_currently_playing(first[0].0));
    assert!(device_b.lock().unwrap().is_currently_playing(second[0].0));
}

#[test]
fn gui_cues_use_no_player_locality_on_their_receiving_mixer() {
    use game_engine::common::audio::{AudioEventInfo, ST_PLAYER, ST_UI};

    crate::test_support::ensure_ambient_host();
    let receipts = Arc::new(Mutex::new(Vec::new()));
    let device = receiving_audio(0.4, Arc::clone(&receipts));
    {
        let mut mixer = device.lock().unwrap();
        for (name, flags) in [
            ("UnownedUiCue", ST_PLAYER | ST_UI),
            ("PlayerCue", ST_PLAYER),
        ] {
            mixer.register_audio_event_info(AudioEventInfo {
                audio_name: name.into(),
                sounds: vec!["owned_sample".into()],
                type_field: flags,
                volume: 1.0,
                ..Default::default()
            });
        }
    }
    let mut client = AudioSubsystem::new().unwrap();
    client.bind_common_audio_device(Arc::clone(&device));
    client.play_event("UnownedUiCue", None).unwrap();
    client.play_event("PlayerCue", None).unwrap();
    let mut mixer = device.lock().unwrap();
    assert_eq!(mixer.pending_play_request_count_for("UnownedUiCue"), 1);
    assert_eq!(mixer.pending_play_request_count_for("PlayerCue"), 0);
    mixer.process_request_list();
    assert_eq!(receipts.lock().unwrap().len(), 1);
}
