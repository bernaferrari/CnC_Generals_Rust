//! AudioEventRTS.cpp:746-777 reads paths from the driving AudioManager.
use super::audio_event_rts::AudioType;
use super::game_audio::AudioSettings;

/// A synchronous configuration value; no manager handle escapes generation.
#[derive(Debug, Clone)]
pub(crate) struct AudioPathSettings {
    audio_root: String,
    sounds_folder: String,
    music_folder: String,
    streaming_folder: String,
    sounds_extension: String,
    #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
    pub(super) browser_content: Option<std::sync::Arc<super::game_audio::BrowserAudioContent>>,
}

impl AudioPathSettings {
    pub(super) fn from_settings(settings: &AudioSettings) -> Self {
        Self {
            audio_root: settings.audio_root.clone(),
            sounds_folder: settings.sounds_folder.clone(),
            music_folder: settings.music_folder.clone(),
            streaming_folder: settings.streaming_folder.clone(),
            sounds_extension: settings.sounds_extension.clone(),
            #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
            browser_content: None,
        }
    }

    #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
    pub(super) fn with_browser_content(
        mut self,
        content: Option<std::sync::Arc<super::game_audio::BrowserAudioContent>>,
    ) -> Self {
        self.browser_content = content;
        self
    }

    pub(super) fn uses_browser_content(&self) -> bool {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
        return self.browser_content.is_some();
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
        false
    }

    pub(super) fn prefix(&self, sound_type: AudioType, language: Option<&str>) -> String {
        let mut prefix = self.audio_root.clone();
        prefix.push('\\');
        prefix.push_str(match sound_type {
            AudioType::Music => &self.music_folder,
            AudioType::Streaming => &self.streaming_folder,
            _ => &self.sounds_folder,
        });
        prefix.push('\\');
        if let Some(language) = language {
            prefix.push_str(language);
            prefix.push('\\');
        }
        prefix
    }

    pub(super) fn extension(&self, sound_type: AudioType) -> String {
        if sound_type == AudioType::Music {
            return String::new();
        }
        let extension = self.sounds_extension.trim();
        if extension.starts_with('.') {
            extension.to_owned()
        } else {
            format!(".{extension}")
        }
    }
}

impl Default for AudioPathSettings {
    fn default() -> Self {
        Self {
            audio_root: "Data\\Audio".to_owned(),
            sounds_folder: "Sounds".to_owned(),
            music_folder: "Music".to_owned(),
            streaming_folder: "Speech".to_owned(),
            sounds_extension: "wav".to_owned(),
            #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
            browser_content: None,
        }
    }
}

/// Existing standalone/async adapter. Manager operations pass their own value
/// directly; they never reacquire this process handle or take its fallback.
pub(super) fn current_audio_path_settings() -> AudioPathSettings {
    let Some(manager) = super::game_audio::get_global_audio_manager() else {
        return AudioPathSettings::default();
    };
    let guard = match manager.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::Poisoned(_)) => panic!("AudioManager mutex poisoned"),
        Err(std::sync::TryLockError::WouldBlock) => return AudioPathSettings::default(),
    };
    AudioPathSettings::from_settings(guard.get_audio_settings())
}
