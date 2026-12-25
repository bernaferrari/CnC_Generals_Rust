//! Real INI blocks must target only the receiving audio manager.
use game_engine::common::{
    audio::game_audio::{AudioManager, get_global_audio_manager},
    ini::INI,
};

fn admit(manager: &mut AudioManager, source: &str) {
    INI::new()
        .with_inline_source(source, |ini| ini.parse_current_file_into_audio(manager))
        .unwrap();
}

