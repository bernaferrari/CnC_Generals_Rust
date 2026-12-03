//! Browser output and already-fetched authored audio files.

use super::*;
use crate::common::system::{
    file::{File, FileAccess},
    file_system::FileSystem,
};
use std::collections::HashSet;

/// An application opens one output synchronously from its browser input callback.
#[derive(Clone)]
pub struct BrowserAudioOutput {
    pub(super) device: OutputStreamHandle,
}

impl BrowserAudioOutput {
    /// Call directly from a trusted click or key callback, before yielding.
    pub fn open_from_user_gesture() -> Result<Self, String> {
        let (_stream, device) = OutputStream::try_default()
            .map_err(|error| format!("Cannot open browser audio: {error}"))?;
        // The handle retains the CPAL stream even after the constructor returns.
        Ok(Self { device })
    }
}

/// Authored audio available to this application's receiving manager.
pub struct BrowserAudioContent {
    language: String,
    source: BrowserAudioSource,
}

enum BrowserAudioSource {
    InMemory(HashMap<String, Arc<Vec<u8>>>),
    Mounted(Arc<Mutex<FileSystem>>),
}

impl std::fmt::Debug for BrowserAudioContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserAudioContent")
            .field("language", &self.language)
            .finish_non_exhaustive()
    }
}

impl BrowserAudioContent {
    pub fn new(language: String, files: impl IntoIterator<Item = (String, Vec<u8>)>) -> Self {
        Self {
            language,
            source: BrowserAudioSource::InMemory(
                files
                    .into_iter()
                    .map(|(name, bytes)| (virtual_key(&name), Arc::new(bytes)))
                    .collect(),
            ),
        }
    }

    /// Borrow the receiving application's BIG mounts on demand.
    pub fn from_mounted_files(language: String, file_system: Arc<Mutex<FileSystem>>) -> Self {
        Self {
            language,
            source: BrowserAudioSource::Mounted(file_system),
        }
    }

    pub(in crate::common::audio) fn language(&self) -> &str {
        &self.language
    }

    fn open_mounted(file_system: &Mutex<FileSystem>, filename: &str) -> Option<Box<dyn File>> {
        file_system
            .lock()
            .ok()?
            .open_mounted_file(filename, FileAccess::READ.combine(FileAccess::BINARY))
    }

    pub(in crate::common::audio) fn contains(&self, filename: &str) -> bool {
        match &self.source {
            BrowserAudioSource::InMemory(files) => files.contains_key(&virtual_key(filename)),
            BrowserAudioSource::Mounted(file_system) => {
                Self::open_mounted(file_system, filename).is_some()
            }
        }
    }

    pub(in crate::common::audio) fn file(&self, filename: &str) -> Option<Arc<Vec<u8>>> {
        match &self.source {
            BrowserAudioSource::InMemory(files) => files.get(&virtual_key(filename)).cloned(),
            BrowserAudioSource::Mounted(file_system) => Self::open_mounted(file_system, filename)?
                .read_entire_and_close()
                .ok()
                .map(Arc::new),
        }
    }
}

fn virtual_key(path: &str) -> String {
    path.split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("/")
        .to_ascii_lowercase()
}

pub(super) struct BrowserPlayback {
    pub(super) output: BrowserAudioOutput,
    pub(super) content: Arc<BrowserAudioContent>,
}

impl AudioManager {
    /// Build an inert receiving manager around a browser application's open output.
    /// The host service submits explicit locality and audio selection, and advances
    /// requests through `update_with_view` with its own view observation.
    pub fn with_browser_audio(
        output: &BrowserAudioOutput,
        content: Arc<BrowserAudioContent>,
    ) -> Self {
        let mut manager = Self::new();
        manager.install_browser_output(output, content);
        manager
    }

    /// Install output into the existing manager during a trusted input event.
    /// The event catalog, mixer settings, and logical receipts keep their owner.
    pub fn enable_browser_output(
        &mut self,
        content: impl FnOnce() -> BrowserAudioContent,
    ) -> Result<bool, String> {
        if self.browser_audio_content.is_some() {
            return Ok(false);
        }
        let output = BrowserAudioOutput::open_from_user_gesture()?;
        self.install_browser_output(&output, Arc::new(content()));
        Ok(true)
    }

    fn install_browser_output(
        &mut self,
        output: &BrowserAudioOutput,
        content: Arc<BrowserAudioContent>,
    ) {
        self.playback_recipient = playback::PlaybackRecipient::owned(Box::new(
            RodioPlaybackHook::with_browser(BrowserPlayback {
                output: output.clone(),
                content: Arc::clone(&content),
            }),
        ));
        self.movie_pcm_output = Some(movie_pcm::MoviePcmOutput::from_device(
            output.device.clone(),
        ));
        self.browser_audio_content = Some(content);
    }

    pub(super) fn log_browser_play_failure(&mut self, event: &str, reason: &str) {
        if self.browser_play_failures.insert(event.to_owned()) {
            log::warn!("Browser audio play failed {event}: {reason}");
        }
    }
}

pub(super) type FailureLog = HashSet<String>;
