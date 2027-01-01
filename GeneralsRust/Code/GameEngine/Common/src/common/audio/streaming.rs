//! Advanced Audio Streaming System
//!
//! This module provides efficient streaming capabilities for large audio files:
//! - Adaptive bitrate streaming
//! - Multi-threaded streaming with ring buffers
//! - Seamless looping for background music
//! - Crossfading between streams
//! - Network streaming support
//! - Compressed audio streaming

use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use parking_lot::RwLock;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use crate::common::clock::Instant;
use std::time::Duration;

use crate::common::audio::{AudioFormat, AudioHandle, AudioMetadata, Bool, Real, UnsignedInt};

