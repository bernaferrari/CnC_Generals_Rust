//! The line of chat a player is typing (`InGameChat.cpp`).

use winit::keyboard::{Key, NamedKey};

/// Longest message in bytes.
const MAX_LENGTH: usize = 200;
const LAST_PLAYER: u8 = 7;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum ChatTarget {
    #[default]
    All,
    Allies,
    Player(u8),
}

impl ChatTarget {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "[All]",
            Self::Allies => "[Allies]",
            Self::Player(_) => "[Whisper]",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::All => Self::Allies,
            Self::Allies => Self::Player(0),
            Self::Player(LAST_PLAYER) => Self::All,
            Self::Player(player) => Self::Player(player + 1),
        }
    }
}

/// While it is open, the chat line takes every key.
#[derive(Debug, Default)]
pub(super) struct ChatEntry {
    open: bool,
    target: ChatTarget,
    /// The line on either side of the caret.
    before: String,
    after: String,
}

impl ChatEntry {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn target(&self) -> ChatTarget {
        self.target
    }

    /// The line on either side of the caret.
    pub(super) fn text(&self) -> (&str, &str) {
        (&self.before, &self.after)
    }

    pub(super) fn open(&mut self, target: ChatTarget) {
        *self = Self { open: true, target, ..Self::default() };
    }

    pub(super) fn close(&mut self) {
        *self = Self::default();
    }

    /// Edit the line. Returns a finished message and who it is for.
    pub(super) fn press(&mut self, key: &Key) -> Option<(String, ChatTarget)> {
        match key {
            Key::Named(NamedKey::Enter) => {
                let Self { target, before, after, .. } = std::mem::take(self);
                let message = (before + &after).trim().to_owned();
                return (!message.is_empty()).then_some((message, target));
            }
            Key::Named(NamedKey::Escape) => self.close(),
            Key::Named(NamedKey::Tab) => self.target = self.target.next(),
            Key::Named(NamedKey::Space) => self.insert(" "),
            Key::Named(NamedKey::Backspace) => {
                self.before.pop();
            }
            Key::Named(NamedKey::Delete) => {
                self.after = self.after.chars().skip(1).collect();
            }
            Key::Named(NamedKey::ArrowLeft) => {
                if let Some(letter) = self.before.pop() {
                    self.after.insert(0, letter);
                }
            }
            Key::Named(NamedKey::ArrowRight) => {
                if let Some(letter) = self.after.chars().next() {
                    self.before.push(letter);
                    self.after.remove(0);
                }
            }
            Key::Named(NamedKey::Home) => {
                self.after.insert_str(0, &self.before);
                self.before.clear();
            }
            Key::Named(NamedKey::End) => self.before.push_str(&std::mem::take(&mut self.after)),
            Key::Character(text) => self.insert(text),
            _ => {}
        }
        None
    }

    fn insert(&mut self, text: &str) {
        for letter in text.chars().filter(|letter| !letter.is_control()) {
            if self.before.len() + self.after.len() + letter.len_utf8() <= MAX_LENGTH {
                self.before.push(letter);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_keys(chat: &mut ChatEntry, text: &str) {
        for letter in text.chars() {
            assert_eq!(chat.press(&Key::Character(letter.to_string().into())), None);
        }
    }

    #[test]
    fn the_caret_edits_inside_the_line() {
        let mut chat = ChatEntry::default();
        chat.open(ChatTarget::Allies);
        type_keys(&mut chat, "hélo");
        for key in [NamedKey::ArrowLeft, NamedKey::ArrowLeft] {
            chat.press(&Key::Named(key));
        }
        type_keys(&mut chat, "l");
        assert_eq!(chat.text(), ("hél", "lo"));
        chat.press(&Key::Named(NamedKey::Home));
        chat.press(&Key::Named(NamedKey::Delete));
        chat.press(&Key::Named(NamedKey::End));
        chat.press(&Key::Named(NamedKey::Backspace));
        chat.press(&Key::Named(NamedKey::Space));
        assert_eq!(chat.text(), ("éll ", ""));
        let sent = chat.press(&Key::Named(NamedKey::Enter));
        assert_eq!(sent, Some(("éll".to_owned(), ChatTarget::Allies)));
        assert!(!chat.is_open());
    }

    #[test]
    fn escape_and_an_empty_line_send_nothing() {
        let mut chat = ChatEntry::default();
        for key in [NamedKey::Escape, NamedKey::Enter] {
            chat.open(ChatTarget::All);
            chat.press(&Key::Named(NamedKey::Space));
            assert_eq!(chat.press(&Key::Named(key)), None);
            assert!(!chat.is_open());
        }
    }

    #[test]
    fn a_message_has_a_length_limit_and_tab_visits_every_target() {
        let mut chat = ChatEntry::default();
        chat.open(ChatTarget::All);
        type_keys(&mut chat, &"é".repeat(MAX_LENGTH));
        assert_eq!(chat.text().0.len(), MAX_LENGTH);
        for _ in 0..10 {
            chat.press(&Key::Named(NamedKey::Tab));
        }
        assert_eq!(chat.target(), ChatTarget::All);
    }
}
