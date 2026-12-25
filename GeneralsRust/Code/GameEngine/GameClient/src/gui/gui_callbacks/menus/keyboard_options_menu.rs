// FILE: keyboard_options_menu.rs
// Author: Ported from C++ (Chris Brue, July 2002)
// Description: Keyboard options window control for keybinding management
//
// This is a faithful port from:
// GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GUICallbacks/Menus/KeyboardOptionsMenu.cpp

use std::collections::HashMap;

// Type aliases to match C++ naming
type Bool = bool;
type Int = i32;

/// Key modifier flags
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyModifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl Default for KeyModifiers {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyModifiers {
    pub fn new() -> Self {
        Self {
            shift: false,
            ctrl: false,
            alt: false,
        }
    }

    pub fn none() -> Self {
        Self::new()
    }

    pub fn has_any(&self) -> bool {
        self.shift || self.ctrl || self.alt
    }

    pub fn clear(&mut self) {
        self.shift = false;
        self.ctrl = false;
        self.alt = false;
    }
}

