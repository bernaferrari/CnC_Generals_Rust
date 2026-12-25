//! Audio Asset Management and Caching System
//!
//! This module provides comprehensive audio asset management including:
//! - Intelligent caching with memory management
//! - Multiple audio format support (WAV, MP3, OGG, FLAC)
//! - Streaming support for large audio files
//! - Compression and decompression
//! - Asset preloading and background loading
//! - Memory-mapped file support for large assets

use dashmap::DashMap;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::{File, metadata};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime};

#[cfg(feature = "audio")]
use hound::{WavReader, WavSpec};
#[cfg(feature = "audio")]
use symphonia::core::audio::conv::FromSample;
#[cfg(feature = "audio")]
use symphonia::core::audio::{Audio, GenericAudioBufferRef};
#[cfg(feature = "audio")]
use symphonia::core::codecs::audio::AudioDecoder;
#[cfg(feature = "audio")]
use symphonia::core::formats::probe::Hint;
#[cfg(feature = "audio")]
use symphonia::core::formats::{FormatReader, TrackType};
#[cfg(feature = "audio")]
use symphonia::core::io::{MediaSourceStream, ReadOnlySource};

use crate::common::audio::{AsciiString, AudioHandle, AudioType, Real, UnsignedInt};

/// Audio format enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioFormat {
    /// Waveform Audio File Format
    Wav,
    /// MPEG Audio Layer III
    Mp3,
    /// Ogg Vorbis
    OggVorbis,
    /// Free Lossless Audio Codec
    Flac,
    /// Advanced Audio Codec
    Aac,
    /// Windows Media Audio
    Wma,
    /// Unknown or unsupported format
    Unknown,
}

impl AudioFormat {
    /// Determine format from file extension
    pub fn from_extension(extension: &str) -> Self {
        match extension.to_lowercase().as_str() {
            "wav" | "wave" => Self::Wav,
            "mp3" | "mpeg" => Self::Mp3,
            "ogg" | "oga" => Self::OggVorbis,
            "flac" => Self::Flac,
            "aac" | "m4a" => Self::Aac,
            "wma" => Self::Wma,
            _ => Self::Unknown,
        }
    }

    /// Get supported format extensions
    pub fn supported_extensions() -> &'static [&'static str] {
        &["wav", "mp3", "ogg", "flac", "aac", "wma"]
    }

}

/// Audio sample format
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SampleFormat {
    /// 16-bit signed integer
    I16,
    /// 32-bit signed integer
    I32,
    /// 32-bit floating point
    F32,
    /// 64-bit floating point
    F64,
}

impl SampleFormat {
    pub fn bytes_per_sample(&self) -> usize {
        match self {
            Self::I16 => 2,
            Self::I32 => 4,
            Self::F32 => 4,
            Self::F64 => 8,
        }
    }
}

/// Audio metadata extracted from files
#[derive(Debug, Clone)]
pub struct AudioMetadata {
    /// Sample rate in Hz
    pub sample_rate: u32,
    /// Number of audio channels
    pub channels: u16,
    /// Sample format
    pub sample_format: SampleFormat,
    /// Total number of sample frames
    pub frame_count: Option<u64>,
    /// Duration in seconds
    pub duration: Option<f64>,
    /// Average bitrate
    pub bitrate: Option<u32>,
    /// File size in bytes
    pub file_size: u64,
    /// File modification time
    pub modified_time: SystemTime,
    /// Audio format
    pub format: AudioFormat,
    /// Title (from metadata)
    pub title: Option<String>,
    /// Artist (from metadata)
    pub artist: Option<String>,
    /// Album (from metadata)
    pub album: Option<String>,
}

/// Audio data storage
#[derive(Debug, Clone)]
pub enum AudioData {
    /// Fully loaded audio data in memory
    Loaded {
        samples: Vec<f32>,
        metadata: AudioMetadata,
    },
    /// Streaming audio data (file handle and metadata)
    Streaming {
        file_path: PathBuf,
        metadata: AudioMetadata,
        current_position: u64,
    },
    /// Compressed audio data (still encoded)
    Compressed {
        data: Vec<u8>,
        metadata: AudioMetadata,
    },
}

impl AudioData {
    pub fn metadata(&self) -> &AudioMetadata {
        match self {
            Self::Loaded { metadata, .. } => metadata,
            Self::Streaming { metadata, .. } => metadata,
            Self::Compressed { metadata, .. } => metadata,
        }
    }

    pub fn memory_usage(&self) -> usize {
        match self {
            Self::Loaded { samples, .. } => samples.len() * std::mem::size_of::<f32>(),
            Self::Streaming { .. } => std::mem::size_of::<Self>(),
            Self::Compressed { data, .. } => data.len(),
        }
    }

    pub fn is_streaming(&self) -> bool {
        matches!(self, Self::Streaming { .. })
    }

    pub fn is_loaded(&self) -> bool {
        matches!(self, Self::Loaded { .. })
    }
}

/// Cache entry for audio assets
#[derive(Debug)]
struct CacheEntry {
    /// Audio data
    data: AudioData,
    /// Last access time
    last_accessed: Instant,
    /// Reference count
    reference_count: Arc<std::sync::atomic::AtomicUsize>,
    /// Loading priority
    priority: CachePriority,
}

/// Cache priority levels
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CachePriority {
    /// Low priority (background music, ambient sounds)
    Low = 0,
    /// Normal priority (most sound effects)
    Normal = 1,
    /// High priority (UI sounds, important effects)
    High = 2,
    /// Critical priority (always keep in cache)
    Critical = 3,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    fn create_test_wav_file() -> PathBuf {
        let temp_dir = std::env::temp_dir();
        let file_path = temp_dir.join("test_audio.wav");

        // Create a minimal WAV file for testing
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };

        if let Ok(mut writer) = hound::WavWriter::create(&file_path, spec) {
            for _ in 0..44100 {
                // 1 second of silence
                writer.write_sample(0i16).unwrap();
                writer.write_sample(0i16).unwrap();
            }
            writer.finalize().unwrap();
        }

        file_path
    }

    #[test]
    fn test_audio_format_detection() {
        assert_eq!(AudioFormat::from_extension("wav"), AudioFormat::Wav);
        assert_eq!(AudioFormat::from_extension("mp3"), AudioFormat::Mp3);
        assert_eq!(AudioFormat::from_extension("ogg"), AudioFormat::OggVorbis);
        assert_eq!(AudioFormat::from_extension("flac"), AudioFormat::Flac);
        assert_eq!(AudioFormat::from_extension("unknown"), AudioFormat::Unknown);
    }

    #[test]
    fn test_sample_format_sizes() {
        assert_eq!(SampleFormat::I16.bytes_per_sample(), 2);
        assert_eq!(SampleFormat::I32.bytes_per_sample(), 4);
        assert_eq!(SampleFormat::F32.bytes_per_sample(), 4);
        assert_eq!(SampleFormat::F64.bytes_per_sample(), 8);
    }

    #[test]
    fn test_cache_priority_ordering() {
        assert!(CachePriority::Low < CachePriority::Normal);
        assert!(CachePriority::Normal < CachePriority::High);
        assert!(CachePriority::High < CachePriority::Critical);
    }

}
