use super::*;

struct ForeignAttachedAudioOwner;
impl crate::common::audio::audio_event_rts::AudioEventOwnerResolver for ForeignAttachedAudioOwner {
    fn resolve_object_position(&self, _: u32) -> Option<Coord3D> {
        panic!("receiving attached event queried a foreign object position")
    }
    fn resolve_drawable_position(&self, _: u32) -> Option<Coord3D> {
        panic!("receiving attached event queried a foreign drawable position")
    }
    fn resolve_object_player_index(&self, _: u32) -> Option<i32> {
        panic!("receiving attached event queried a foreign object owner")
    }
    fn resolve_drawable_player_index(&self, _: u32) -> Option<i32> {
        panic!("receiving attached event queried a foreign drawable owner")
    }
}

struct ForeignView;
impl AudioViewResolver for ForeignView {
    fn get_tactical_view_position(&self) -> Coord3D {
        panic!("foreign camera read")
    }
    fn get_tactical_view_angle(&self) -> Real {
        panic!("foreign heading read")
    }
    fn get_3d_camera_position(&self) -> Coord3D {
        panic!("foreign camera read")
    }
    fn get_ground_height(&self, _: Real, _: Real) -> Real {
        panic!("foreign terrain read")
    }
}
#[test]
fn explicit_audio_view_uses_receiving_camera_and_terrain_not_foreign_resolver() {
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "explicit_audio_view_uses_receiving_camera_and_terrain_not_foreign_resolver",
    ) {
        return;
    }
    assert!(register_audio_view_resolver(Arc::new(ForeignView)));
    let mut owner = AudioManager::new();
    owner.audio_settings.microphone_desired_height_above_terrain = 100.;
    owner
        .audio_settings
        .microphone_max_percentage_between_ground_and_camera = 0.5;
    owner.update_with_view(
        AudioViewObservation {
            ground_position: Coord3D {
                x: 10.,
                y: 20.,
                z: 30.,
            },
            heading: 0.,
            camera_position: Coord3D {
                x: 110.,
                y: 220.,
                z: 430.,
            },
            ground_height: 17.,
        },
        &mut |_| true,
    );
    let listener = owner.get_listener_position();
    assert_eq!((listener.x, listener.y, listener.z), (35., 70., 117.));
    let mut peer = AudioManager::new();
    peer.update_with_view(
        AudioViewObservation {
            ground_position: Coord3D {
                x: -10.,
                y: -20.,
                z: 0.,
            },
            heading: 1.,
            camera_position: Coord3D {
                x: -10.,
                y: -20.,
                z: 10.,
            },
            ground_height: 3.,
        },
        &mut |_| true,
    );
    let listener = owner.get_listener_position();
    assert_eq!((listener.x, listener.y, listener.z), (35., 70., 117.));
}
struct ExplicitPlayback(std::sync::atomic::AtomicUsize);
impl SoundPlaybackHook for ExplicitPlayback {
    fn play(&self, _: &AudioEventRts) -> Result<(), String> {
        panic!("legacy playback selected")
    }
    fn play_with_visibility(&self, _: &AudioEventRts, visible: bool) -> Result<(), String> {
        assert!(!visible);
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn stop(&self, _: AudioHandle) {}
    fn pause(&self, _: AudioHandle) {}
    fn resume(&self, _: AudioHandle) {}
    fn is_playing(&self, _: AudioHandle) -> bool {
        false
    }
}