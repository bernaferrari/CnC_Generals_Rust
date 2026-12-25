use game_engine::common::common_services::{with_common_services, CommonServices};
use std::sync::Arc;

fn with_test_common<R>(f: impl FnOnce() -> R) -> R {
    let s = Arc::new(CommonServices::new());
    with_common_services(&s, f)
}

use game_engine::common::audio::game_speech::{Speaker, Speech, SpeechInfo, SpeechManager};
use std::sync::{Mutex, OnceLock};

fn random_state_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn seeded(seed: u32) -> game_engine::common::random_value::RandomState {
    let mut rng = game_engine::common::random_value::RandomState::default();
    rng.seed_random(seed);
    rng
}

