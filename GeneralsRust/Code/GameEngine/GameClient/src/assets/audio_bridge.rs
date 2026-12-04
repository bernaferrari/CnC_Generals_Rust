//! Audio bridge between the legacy GameAudio system and the Rust AssetManager.

#[cfg(not(target_arch = "wasm32"))]
use super::worker::AssetService;
use crate::assets::{AssetManager, AssetPriority};
use game_engine::common::audio::{
    AudioEventRts, AudioHandle, AudioType, SoundPlaybackHook, register_sound_playback_hook,
};
use glam::Vec3;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub fn register_audio_playback_bridge(asset_manager: Arc<AssetManager>) {
    // The native host owns its playback hook. This bridge is the asset fallback.
    if game_engine::common::audio::game_audio::sound_playback_hook_registered() {
        log::info!("Audio playback hook already registered; keeping TheAudio rodio backend");
        return;
    }
    let hook = Arc::new(AssetAudioPlaybackHook::new(asset_manager));
    if !register_sound_playback_hook(hook) {
        log::warn!("Audio playback hook already registered; ignoring duplicate");
    }
}

struct PlaybackRequest {
    token: Arc<()>,
    instance: Option<u64>,
}

struct AssetAudioPlaybackHook {
    asset_manager: Arc<AssetManager>,
    handle_map: Arc<Mutex<HashMap<AudioHandle, PlaybackRequest>>>,
    #[cfg(not(target_arch = "wasm32"))]
    workers: AssetService<futures::executor::ThreadPool>,
}

impl Drop for AssetAudioPlaybackHook {
    fn drop(&mut self) {
        let requests = std::mem::take(
            &mut *self
                .handle_map
                .lock()
                .unwrap_or_else(|err| err.into_inner()),
        );
        for instance in requests
            .into_values()
            .filter_map(|request| request.instance)
        {
            let _ = self.asset_manager.stop_audio_instance(instance);
        }
    }
}

#[cfg(target_arch = "wasm32")]
const _: fn() = {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<AssetAudioPlaybackHook>
};

impl AssetAudioPlaybackHook {
    fn new(asset_manager: Arc<AssetManager>) -> Self {
        Self {
            asset_manager,
            handle_map: Arc::new(Mutex::new(HashMap::new())),
            #[cfg(not(target_arch = "wasm32"))]
            workers: AssetService::default(),
        }
    }

    fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        self.workers
            .try_initialize(|| {
                futures::executor::ThreadPoolBuilder::new()
                    .pool_size(1)
                    .name_prefix("audio-playback-")
                    .create()
            })
            .map_err(|err| format!("Cannot start asset audio worker: {err}"))?
            .spawn_ok(task);
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(task);
        Ok(())
    }

    fn resolve_paths(&self, event: &AudioEventRts) -> Vec<PathBuf> {
        let audio_type = event
            .get_audio_event_info()
            .map(|info| info.sound_type)
            .unwrap_or(AudioType::SoundEffect);
        let prefix = event.generate_filename_prefix(audio_type, false);
        let extension = event.generate_filename_extension(audio_type);

        let mut paths = Vec::new();
        for candidate in event.sound_candidates() {
            let trimmed = candidate.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.contains('/') || trimmed.contains('\\') {
                paths.push(self.normalize_audio_path(trimmed));
            } else if trimmed.contains('.') {
                paths.push(self.normalize_audio_path(&format!("{prefix}{trimmed}")));
            } else {
                paths.push(self.normalize_audio_path(&format!("{prefix}{trimmed}{extension}")));
            }
        }

        if paths.is_empty() {
            if let Some(filename) = event.resolve_filename() {
                paths.push(self.normalize_audio_path(&filename));
            }
        }

        paths
    }

    fn normalize_audio_path(&self, raw: &str) -> PathBuf {
        let trimmed = raw.trim().trim_matches('"');
        let normalized = trimmed.replace('\\', "/");
        let mut path = PathBuf::from(normalized);

        if path.is_absolute() {
            return path;
        }

        let base = self.asset_manager.base_path();
        if let Some(base_name) = base.file_name().and_then(|name| name.to_str()) {
            if base_name.eq_ignore_ascii_case("data") {
                let mut iter = path.iter();
                if let Some(first) = iter.next() {
                    if first.to_string_lossy().eq_ignore_ascii_case("data") {
                        path = iter.collect();
                    }
                }
            }
        }

        base.join(path)
    }

    fn resolve_position(event: &AudioEventRts) -> Option<Vec3> {
        if event.is_positional() || event.object_id != 0 || event.drawable_id != 0 {
            event
                .get_position()
                .map(|pos| Vec3::new(pos.x, pos.y, pos.z))
        } else {
            None
        }
    }
}

impl SoundPlaybackHook for AssetAudioPlaybackHook {
    fn play(&self, event: &AudioEventRts) -> Result<(), String> {
        let handle = event.get_playing_handle();
        let paths = self.resolve_paths(event);
        if paths.is_empty() {
            return Err("No audio paths resolved".to_string());
        }
        let token = Arc::new(());
        let previous = self
            .handle_map
            .lock()
            .map_err(|error| error.to_string())?
            .insert(
                handle,
                PlaybackRequest {
                    token: Arc::clone(&token),
                    instance: None,
                },
            );
        if let Some(instance) = previous.and_then(|request| request.instance) {
            let _ = self.asset_manager.stop_audio_instance(instance);
        }
        let volume = if event.get_volume() >= 0.0 {
            Some(event.get_volume())
        } else {
            None
        };
        let pitch = if event.pitch_shift > 0.0 {
            Some(event.pitch_shift)
        } else {
            None
        };
        let position = Self::resolve_position(event);

        let asset_manager = Arc::clone(&self.asset_manager);
        let handle_map = Arc::clone(&self.handle_map);

        let request_token = Arc::clone(&token);
        let started = self.spawn(async move {
            for path in paths {
                if !handle_map
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .get(&handle)
                    .is_some_and(|request| Arc::ptr_eq(&request.token, &token))
                {
                    return;
                }
                let asset_handle =
                    match asset_manager.load_asset(&path, AssetPriority::Normal).await {
                        Ok(handle) => handle,
                        Err(error) => {
                            log::debug!("Audio asset load failed for {}: {error}", path.display());
                            continue;
                        }
                    };
                if !handle_map
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .get(&handle)
                    .is_some_and(|request| Arc::ptr_eq(&request.token, &token))
                {
                    asset_manager.release_asset(asset_handle);
                    return;
                }
                let decoded = asset_manager.decode_audio_asset(asset_handle).await;
                asset_manager.release_asset(asset_handle);
                let decoded = match decoded {
                    Ok(decoded) => decoded,
                    Err(error) => {
                        log::debug!("Audio decode failed for {}: {error}", path.display());
                        continue;
                    }
                };

                // The synchronous mixer start and publication are ordered with
                // stop on the same request. A stopped or superseded load is discarded.
                let mut requests = handle_map.lock().unwrap_or_else(|error| error.into_inner());
                let Some(request) = requests
                    .get_mut(&handle)
                    .filter(|request| Arc::ptr_eq(&request.token, &token))
                else {
                    return;
                };
                match asset_manager.play_decoded_audio_asset(decoded, volume, pitch, position) {
                    Ok(instance) => {
                        request.instance = Some(instance);
                        return;
                    }
                    Err(error) => {
                        log::debug!("Audio playback failed for {}: {error}", path.display())
                    }
                }
            }

            let mut requests = handle_map.lock().unwrap_or_else(|error| error.into_inner());
            if requests
                .get(&handle)
                .is_some_and(|request| Arc::ptr_eq(&request.token, &token))
            {
                requests.remove(&handle);
            }
        });
        if started.is_err() {
            let mut requests = self.handle_map.lock().unwrap_or_else(|e| e.into_inner());
            if requests
                .get(&handle)
                .is_some_and(|request| Arc::ptr_eq(&request.token, &request_token))
            {
                requests.remove(&handle);
            }
        }
        started
    }

    fn stop(&self, handle: AudioHandle) {
        let instance_id = {
            let Ok(mut map) = self.handle_map.lock() else {
                return;
            };
            map.remove(&handle).and_then(|request| request.instance)
        };
        if let Some(instance_id) = instance_id {
            let _ = self.asset_manager.stop_audio_instance(instance_id);
        }
    }

    fn pause(&self, handle: AudioHandle) {
        let instance_id = {
            let Ok(map) = self.handle_map.lock() else {
                return;
            };
            map.get(&handle).and_then(|request| request.instance)
        };

        let Some(instance_id) = instance_id else {
            return;
        };

        if let Err(err) = self.asset_manager.pause_audio_instance(instance_id) {
            log::debug!("Failed to pause audio instance {instance_id}: {err}");
        }
    }

    fn resume(&self, handle: AudioHandle) {
        let instance_id = {
            let Ok(map) = self.handle_map.lock() else {
                return;
            };
            map.get(&handle).and_then(|request| request.instance)
        };

        let Some(instance_id) = instance_id else {
            return;
        };

        if let Err(err) = self.asset_manager.resume_audio_instance(instance_id) {
            log::debug!("Failed to resume audio instance {instance_id}: {err}");
        }
    }

    fn is_playing(&self, handle: AudioHandle) -> bool {
        let Ok(mut requests) = self.handle_map.lock() else {
            return false;
        };
        let Some(request) = requests.get(&handle) else {
            return false;
        };
        let Some(instance_id) = request.instance else {
            return true;
        };
        let playing = self.asset_manager.is_audio_instance_playing(instance_id);
        if !playing {
            requests.remove(&handle);
        }
        playing
    }

    fn set_event_volume(&self, event: &AudioEventRts) {
        let instance_id = {
            let Ok(map) = self.handle_map.lock() else {
                return;
            };
            map.get(&event.get_playing_handle())
                .and_then(|request| request.instance)
        };

        let Some(instance_id) = instance_id else {
            return;
        };

        let volume = event.get_volume().clamp(0.0, 1.0);
        if let Err(err) = self
            .asset_manager
            .set_audio_instance_volume(instance_id, volume)
        {
            log::debug!("Failed to set audio instance {instance_id} volume to {volume}: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::AssetConfig;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn stopping_during_load_releases_the_asset_without_starting_the_mixer() {
        pollster::block_on(async {
            let root = tempfile::tempdir().unwrap();
            let sound = root.path().join("test.wav");
            std::fs::write(&sound, b"deliberately invalid audio").unwrap();
            let manager = Arc::new(
                AssetManager::new(AssetConfig {
                    base_path: root.path().into(),
                    enable_hot_reload: false,
                    enable_validation: false,
                    max_concurrent_loads: 1,
                    ..AssetConfig::default()
                })
                .unwrap(),
            );
            let permit = manager.loading_semaphore.acquire().await;
            let bridge = AssetAudioPlaybackHook::new(Arc::clone(&manager));
            let mut event = AudioEventRts::with_event_name(sound.to_str().unwrap());
            event.set_playing_handle(21);
            bridge.play(&event).unwrap();
            // A task submitted after playback on its single worker runs once
            // playback has polled the load and parked at the held permit.
            let (ready, worker_polled) = std::sync::mpsc::channel();
            bridge.spawn(async move {
                let _ = ready.send(());
            }).unwrap();
            worker_polled.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
            assert!(bridge.is_playing(21));
            assert_eq!(manager.get_stats().loads_completed, 0);

            bridge.stop(21);
            drop(permit);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while manager.get_stats().loads_completed == 0 {
                assert!(std::time::Instant::now() < deadline, "audio load did not finish");
                crate::assets::worker::delay(std::time::Duration::from_millis(1)).await;
            }
            assert!(!bridge.is_playing(21));
            assert!(manager.audio_loader.get().is_none());
            let handle = manager
                .load_asset(sound, AssetPriority::Normal)
                .await
                .unwrap();
            manager.release_asset(handle);
            // The worker records completion before releasing its cache reference.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while !manager.evict_asset(handle).await.is_ok_and(|size| size > 0) {
                assert!(std::time::Instant::now() < deadline, "audio asset stayed pinned");
                crate::assets::worker::delay(std::time::Duration::from_millis(1)).await;
            }
        });
    }
}
