pub use crate::gui::callbacks::ingame_callbacks::{InGameChatCallbacks, InGameChatType};
pub use crate::gui::callbacks::ingame_callbacks::{hide_in_game_chat, reset_in_game_chat, toggle_in_game_chat};

// PARITY_NOTE: the concrete chat state machine lives in `callbacks::ingame_callbacks`; this module
// keeps the original compilation unit entry points available at the legacy path.
