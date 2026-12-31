use super::*;

impl AudioManager {
    pub fn get_audio_length_ms(&mut self, event: &AudioEventRts) -> Real {
        // C++ parity: clone event, resolve concrete filenames, then sum attack/main/decay lengths.
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
        if self.browser_audio_content.is_some() && event.get_is_logical_audio() {
            return 0.0;
        }
        let mut tmp_event = event.clone();
        if tmp_event.get_audio_event_info().is_none() {
            if let Some(info) = self.find_audio_event_info(event.get_event_name()) {
                tmp_event.set_audio_event_info(info);
            } else {
                return 0.0;
            }
        }

        let paths = self.audio_paths();
        tmp_event.generate_filename_with_settings(&paths, &mut self.audio_random);
        tmp_event.generate_play_info_with_settings(&paths, &mut self.audio_random);

        self.get_file_length_ms(tmp_event.get_attack_filename())
            + self.get_file_length_ms(tmp_event.get_filename())
            + self.get_file_length_ms(tmp_event.get_decay_filename())
    }

    pub(super) fn get_file_length_ms(&self, file_path: &str) -> Real {
        let normalized = file_path.trim();
        if normalized.is_empty() {
            return 0.0;
        }

        if let Some(length) = self
            .file_length_cache
            .lock()
            .get(normalized)
            .copied()
        {
            return length;
        }

        let length = self.measure_audio_file_ms(normalized).unwrap_or(0.0);

        self.file_length_cache
            .lock()
            .insert(normalized.to_string(), length);

        length
    }

    fn measure_audio_file_ms(&self, normalized: &str) -> Option<Real> {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
        if let Some(content) = self.browser_audio_content.as_ref() {
            let (name, bytes) = RodioPlaybackHook::read_browser_audio(content, normalized)?;
            let source = RodioPlaybackHook::decode_source(&name, bytes).ok()?;
            return source.total_duration().map(|duration| duration.as_secs_f32() * 1000.0);
        }
        let bytes = Self::build_path_candidates(normalized)
            .iter()
            .find_map(|path| Self::read_audio_candidate(path))?;
        #[cfg(any(not(target_arch = "wasm32"), feature = "audio"))]
        if crate::common::audio::retail_adpcm::is_ima_wave(&bytes) {
            // Count the same decoded frames as playback, excluding final block
            // padding via the WAV fact chunk. Hound accepts PCM, not IMA ADPCM.
            let wave = crate::common::audio::retail_adpcm::decode(Arc::new(bytes)).ok()?;
            let frames = wave.samples.len() / wave.channels as usize;
            return Some((frames as f64 * 1000.0 / f64::from(wave.sample_rate)) as Real);
        }
        Self::duration_ms_from_audio_data(&bytes)
    }

    /// Preserve the same candidate order for script timing and playback.
    pub(super) fn build_path_candidates(filename: &str) -> Vec<String> {
        let trimmed = filename.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        #[cfg(not(target_arch = "wasm32"))]
        let extracted = crate::common::audio::audio_event_rts::resolve_extracted_audiozh_path(trimmed);
        #[cfg(not(target_arch = "wasm32"))]
        let trimmed = extracted.as_deref().unwrap_or(trimmed);
        let normalized = trimmed.replace('\\', "/");
        let mut candidates = vec![trimmed.to_string()];
        if normalized != trimmed {
            candidates.push(normalized.clone());
        }

        if std::path::Path::new(trimmed).extension().is_none() {
            for ext in [".wav", ".mp3", ".ogg"] {
                candidates.push(format!("{trimmed}{ext}"));
                if normalized != trimmed {
                    candidates.push(format!("{normalized}{ext}"));
                }
            }
        }

        candidates.sort();
        candidates.dedup();
        candidates
    }

    pub(super) fn read_audio_candidate(path: &str) -> Option<Vec<u8>> {
        Self::read_from_virtual_file_system(path).or_else(|| std::fs::read(path).ok())
    }

    pub(super) fn read_from_virtual_file_system(path: &str) -> Option<Vec<u8>> {
        let file_system = get_file_system();
        let Ok(mut guard) = file_system.lock() else {
            return None;
        };
        let mut file = guard.open_file(path, FileAccess::READ.combine(FileAccess::BINARY))?;
        file.read_entire_and_close().ok()
    }

    pub(super) fn duration_ms_from_audio_data(data: &[u8]) -> Option<Real> {
        Self::duration_ms_from_wav(data)
            .or_else(|| Self::duration_ms_from_mp3(data))
            .or_else(|| Self::duration_ms_from_ogg(data))
    }

    pub(super) fn duration_ms_from_wav(data: &[u8]) -> Option<Real> {
        let reader = WavReader::new(Cursor::new(data)).ok()?;
        let spec = reader.spec();
        if spec.sample_rate == 0 {
            return None;
        }

        Some((f64::from(reader.duration()) * 1000.0 / f64::from(spec.sample_rate)) as Real)
    }

    pub(super) fn duration_ms_from_mp3(data: &[u8]) -> Option<Real> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = data;
            return None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            use symphonia::core::codecs::audio::{AudioDecoderOptions, well_known::CODEC_ID_MP3};
            use symphonia::core::errors::Error;
            use symphonia::core::formats::{TrackType, probe::Hint};
            use symphonia::core::io::{MediaSourceStream, ReadOnlySource};

            let source = ReadOnlySource::new(Cursor::new(data));
            let stream = MediaSourceStream::new(Box::new(source), Default::default());
            let mut reader = symphonia::default::get_probe()
                .probe(&Hint::new(), stream, Default::default(), Default::default())
                .ok()?;
            let track = reader.default_track(TrackType::Audio)?;
            let params = track.codec_params.as_ref()?.audio()?;
            if params.codec != CODEC_ID_MP3 {
                return None;
            }
            let track_id = track.id;
            let options = AudioDecoderOptions::default().gapless(false);
            let mut decoder = symphonia::default::get_codecs()
                .make_audio_decoder(params, &options)
                .ok()?;
            let mut total_ms = 0.0;
            while let Some(packet) = reader.next_packet().ok()? {
                if packet.track_id != track_id {
                    continue;
                }
                match decoder.decode(&packet) {
                    Ok(audio) => {
                        total_ms += audio.frames() as f64 * 1000.0 / f64::from(audio.spec().rate())
                    }
                    Err(Error::DecodeError(_)) => continue,
                    Err(_) => return None,
                }
            }

            (total_ms > 0.0).then_some(total_ms as Real)
        }
    }

    pub(super) fn duration_ms_from_ogg(data: &[u8]) -> Option<Real> {
        let mut reader = OggStreamReader::new(Cursor::new(data)).ok()?;
        let sample_rate = reader.ident_hdr.audio_sample_rate;
        if sample_rate == 0 {
            return None;
        }

        let channels = reader.ident_hdr.audio_channels.max(1) as f64;
        let mut total_frames = 0.0f64;
        loop {
            match reader.read_dec_packet_itl() {
                Ok(Some(packet)) => {
                    total_frames += packet.len() as f64 / channels;
                }
                Ok(None) => break,
                Err(_) => return None,
            }
        }

        (total_frames > 0.0).then_some((total_frames * 1000.0 / sample_rate as f64) as Real)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::AudioManager;

    #[test]
    fn mp3_duration_counts_decoded_sample_frames() {
        // MPEG-1 Layer III, 128 kbps, 44.1 kHz, stereo. Empty side
        // information and spectral data decode to silence.
        let mut frame = [0; 417];
        frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
        let duration = AudioManager::duration_ms_from_mp3(&frame.repeat(4)).unwrap();
        assert!((duration - 4.0 * 1152.0 * 1000.0 / 44_100.0).abs() < 0.001);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn script_duration_counts_ima_frames_without_a_playback_device() {
    // ScriptEngine.cpp:7280,7315 uses these lengths to set completion frames.
    // The fact chunk excludes padding. Both files have 160 frames at 8 kHz.
    let _scope = crate::common::common_services::CommonServicesScope::new();
    let manager = AudioManager::new();
    for path in ["ima_mono.wav", "ima_stereo.wav"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/common/audio/fixtures")
            .join(path);
        assert_eq!(manager.get_file_length_ms(path.to_str().unwrap()), 20.0);
    }
}
