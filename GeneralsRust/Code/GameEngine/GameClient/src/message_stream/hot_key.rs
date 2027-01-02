//! Window hot keys.

use crate::game_text::GameText;
use crate::gui::game_window::{GameWindow, WindowMessage, WindowMsgData};
use log::warn;
use std::collections::{HashMap, HashSet};
use std::rc::Weak;

#[derive(Default)]
pub struct HotKey {
    key: String,
    window: Weak<std::cell::RefCell<GameWindow>>,
}

#[derive(Default)]
pub struct HotKeyManager {
    hot_key_map: HashMap<String, HotKey>,
    // Rust diagnostic only; C++ addHotKey ignores duplicate registrations.
    // Dedup belongs to the same manager session as the map it observes.
    duplicate_warnings: HashSet<String>,
}

impl HotKeyManager {
    pub fn init(&mut self) {
        self.hot_key_map.clear();
        self.duplicate_warnings.clear();
    }

    pub fn reset(&mut self) {
        self.hot_key_map.clear();
        self.duplicate_warnings.clear();
    }

    pub fn add_hot_key(
        &mut self,
        window: std::rc::Rc<std::cell::RefCell<GameWindow>>,
        key_in: &str,
    ) {
        let mut key = key_in.to_ascii_lowercase();
        if key.is_empty() {
            return;
        }

        if let Some(existing) = self.hot_key_map.get(&key) {
            // C++ HotKey.cpp:130 DEBUG_ASSERTCRASH on duplicates, silent in
            // retail: the registration is ignored either way. Warn once per
            // key per session; repeats are debug-only.
            let should_warn = self.duplicate_warnings.insert(key.clone());
            if should_warn {
                warn!(
                    "Hotkey {} already mapped; ignoring new window registration",
                    existing.key
                );
            } else {
                log::debug!(
                    "Hotkey {} already mapped; ignoring new window registration (repeat)",
                    existing.key
                );
            }
            return;
        }

        let hot_key = HotKey {
            key: key.clone(),
            window: std::rc::Rc::downgrade(&window),
        };
        self.hot_key_map.insert(key, hot_key);
    }

    pub(crate) fn activation(&self, key_in: &str) -> Option<HotKeyActivation> {
        let entry = self.hot_key_map.get(&key_in.to_ascii_lowercase())?;
        let window = entry.window.upgrade()?;
        let (id, enabled, parent) = {
            let value = window.borrow();
            if value.is_hidden() {
                return None;
            }
            (value.get_id(), value.is_enabled(), value.get_parent())
        };
        Some(HotKeyActivation {
            window,
            parent,
            id,
            enabled,
        })
    }

    pub fn search_hot_key(&self, label: &str) -> String {
        let localized = GameText::fetch(label);
        self.search_hot_key_in_text(&localized)
    }

    pub fn search_hot_key_in_text(&self, text: &str) -> String {
        if text.is_empty() {
            return String::new();
        }
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '&' {
                if let Some(next) = chars.peek() {
                    return next.to_string();
                }
            }
        }
        String::new()
    }
}

pub(crate) struct HotKeyActivation {
    window: std::rc::Rc<std::cell::RefCell<GameWindow>>,
    parent: Option<std::rc::Rc<std::cell::RefCell<GameWindow>>>,
    id: i32,
    enabled: bool,
}
impl HotKeyActivation {
    pub(crate) fn execute(
        self,
        manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> bool {
        if !manager.owns_window_identity(&self.window) {
            return false;
        }
        if self.enabled {
            let target = self.parent.unwrap_or(self.window);
            manager.send_system_message(
                &target,
                WindowMessage::GadgetSelected,
                self.id as WindowMsgData,
                0,
                effects,
            );
        }
        effects.play_gui_sound(if self.enabled {
            "GUIClick"
        } else {
            "GUIClickDisabled"
        });
        self.enabled
    }
}

#[cfg(test)]
mod hot_key_dedup_tests {
    use super::*;

    #[test]
    fn duplicate_hotkey_registration_is_ignored_and_warns_once_per_session() {
        crate::test_support::ensure_ambient_host();
        let key = "z";
        let first_window = std::rc::Rc::new(std::cell::RefCell::new(GameWindow::new()));
        let second_window = std::rc::Rc::new(std::cell::RefCell::new(GameWindow::new()));
        let first_id = first_window.borrow().get_id();

        let mut manager = HotKeyManager::default();
        manager.add_hot_key(first_window.clone(), key);
        // A second window claiming the same key is ignored (C++ HotKey.cpp:128).
        manager.add_hot_key(second_window, key);

        assert_eq!(
            manager.hot_key_map.len(),
            1,
            "only the first registration may own the key"
        );
        let owner_id = manager
            .hot_key_map
            .get(key)
            .and_then(|hot_key| hot_key.window.upgrade())
            .map(|window| window.borrow().get_id());
        assert_eq!(owner_id, Some(first_id), "the first window stays mapped");
        assert!(
            manager.duplicate_warnings.contains(key),
            "the duplicate claim must record its once-per-session warn"
        );
    }

    #[test]
    fn duplicate_warn_records_exactly_one_session_entry_per_key() {
        crate::test_support::ensure_ambient_host();
        let key = "zz_dedup_probe";
        let mut manager = HotKeyManager::default();
        let window = std::rc::Rc::new(std::cell::RefCell::new(GameWindow::new()));
        manager.add_hot_key(window.clone(), key);
        for _ in 0..3 {
            manager.add_hot_key(window.clone(), key);
        }
        assert!(
            manager.duplicate_warnings.contains(key),
            "repeated duplicate claims stay recorded after the first warn"
        );
    }
    #[test]
    fn duplicate_warnings_follow_the_receiving_manager_lifetime() {
        crate::test_support::ensure_ambient_host();
        let window = std::rc::Rc::new(std::cell::RefCell::new(GameWindow::new()));
        let other = std::rc::Rc::new(std::cell::RefCell::new(GameWindow::new()));
        let mut first = HotKeyManager::default();
        first.add_hot_key(window.clone(), "Q");
        first.add_hot_key(other.clone(), "q");
        assert_eq!(first.duplicate_warnings.len(), 1);
        assert!(first.duplicate_warnings.contains("q"));

        let mut peer = HotKeyManager::default();
        assert!(peer.duplicate_warnings.is_empty());
        peer.add_hot_key(other.clone(), "Q");
        assert!(peer.duplicate_warnings.is_empty());
        peer.add_hot_key(window.clone(), "q");
        assert_eq!(peer.duplicate_warnings.len(), 1);
        assert_eq!(peer.hot_key_map.len(), 1);

        peer.init();
        assert!(peer.hot_key_map.is_empty());
        assert!(peer.duplicate_warnings.is_empty());
        assert_eq!(first.hot_key_map.len(), 1);
        assert!(first.duplicate_warnings.contains("q"));

        peer.add_hot_key(other.clone(), "Q");
        peer.add_hot_key(window.clone(), "q");
        peer.reset();
        assert!(peer.hot_key_map.is_empty());
        assert!(peer.duplicate_warnings.is_empty());
        assert_eq!(first.hot_key_map.len(), 1);
        assert!(first.duplicate_warnings.contains("q"));
    }
}
