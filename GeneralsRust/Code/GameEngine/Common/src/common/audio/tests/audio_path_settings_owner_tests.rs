use super::*;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;

const CHILD_MODE: &str = "GENERALS_AUDIO_PATH_SETTINGS_OWNER_CHILD";

struct TempAudioRoot(PathBuf);

impl Drop for TempAudioRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_pcm_wav(path: &Path, sample_count: usize) {
    std::fs::create_dir_all(path.parent().expect("fixture parent")).unwrap();
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    for _ in 0..sample_count {
        writer.write_sample(0_i16).unwrap();
    }
    writer.finalize().unwrap();
}

fn event_info(name: &str, sound_type: AudioType, filename: &str) -> AudioEventInfo {
    AudioEventInfo {
        audio_name: name.to_string(),
        sound_type,
        sound_type_field: sound_type,
        type_field: ST_GLOBAL,
        filename: filename.to_string(),
        sounds: Vec::new(),
        attack_sounds: Vec::new(),
        decay_sounds: Vec::new(),
        pitch_shift_min: 1.0,
        pitch_shift_max: 1.0,
        delay_min: 0.0,
        delay_max: 0.0,
        volume_shift: 0.0,
        loop_count: 1,
        ..Default::default()
    }
}

// CPP adjustForLocalization appends a suffix starting with a backslash to
// a localized prefix already ending with one (AudioEventRTS.cpp781-798).
fn expected_path(root: &Path, folder: &str, filename: &str) -> String {
    format!(
        "{}\\{}\\English\\\\{}",
        root.to_string_lossy(),
        folder,
        filename
    )
}

fn queued_event(manager: &AudioManager) -> &AudioEventRts {
    manager
        .audio_requests
        .last()
        .and_then(AudioRequest::get_pending_event)
        .expect("add_audio_event queues its admitted event")
}

fn normalized_extension(extension: &str) -> String {
    if extension.starts_with('.') {
        extension.to_string()
    } else {
        format!(".{extension}")
    }
}

fn read_output(mut pipe: impl Read) -> std::io::Result<Vec<u8>> {
    let mut output = Vec::new();
    pipe.read_to_end(&mut output)?;
    Ok(output)
}

#[test]
fn audio_random_streams_are_per_audio_manager() {
    let mut a = AudioManager::new();
    let mut b = AudioManager::new();
    let before = b.audio_random_mut().seed_words();
    for _ in 0..3 {
        a.audio_random_mut().next_int(0, 100);
    }
    assert_ne!(a.audio_random_mut().seed_words(), before);
    assert_eq!(b.audio_random_mut().seed_words(), before);
}
