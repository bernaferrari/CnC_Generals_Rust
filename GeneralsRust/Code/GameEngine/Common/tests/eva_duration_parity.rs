//! Execute Common's actual local EVA block parser against frozen original C++
//! unsigned-duration results. No client registration, singleton, audio or ticks.
//! Common is the fallback parser; this does not claim live-client coverage.

use game_engine::common::ini::ini_eva_event::{EvaCheckInfo, EvaEventStore, EvaMessage};
use game_engine::common::ini::{INI, INIError, INIResult};

const ORIGINAL: &str = include_str!("fixtures/eva_duration_original.txt");

