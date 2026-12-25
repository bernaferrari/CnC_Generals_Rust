#![allow(missing_docs)]

//! Message Logging and Debugging Utilities
//!
//! This module provides comprehensive logging, debugging, and analysis tools
//! for the message stream system, including replay recording and diagnostics.

use super::game_message::*;
use super::message_serialization::*;
use log::{debug, error, info, warn};
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn decode_hex(input: &str) -> io::Result<Vec<u8>> {
    fn nibble(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(10 + (b - b'a')),
            b'A'..=b'F' => Some(10 + (b - b'A')),
            _ => None,
        }
    }

    if !input.len().is_multiple_of(2) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "hex payload has odd length",
        ));
    }

    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0usize;
    while i < bytes.len() {
        let hi = nibble(bytes[i])
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid hex payload"))?;
        let lo = nibble(bytes[i + 1])
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid hex payload"))?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Ok(out)
}

