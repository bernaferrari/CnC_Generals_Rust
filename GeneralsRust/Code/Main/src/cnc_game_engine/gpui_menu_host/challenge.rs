//! Text of the Generals Challenge pages.
use super::UiState;

pub(super) fn challenge_text(manager: &UiState, key: &str) -> String {
    if key.is_empty() {
        return String::new();
    }
    let text = manager.fetch_game_text(key);
    if !text.starts_with("MISSING:") {
        text
    } else if key.contains(':') {
        String::new()
    } else {
        key.to_owned()
    }
}
