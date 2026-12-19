//! Game Window Manager Script System
//!
//! Central module for the INI-based UI layout and callback script system.
//! Bridges `.wnd` file parsing with callback resolution and script action
//! execution for the C&C Generals menu flow.
//!
//! C++ source: `GameWindowManagerScript.cpp`
//!
//! # Architecture
//!
//! The C++ code uses a `FunctionLexicon` to map callback name strings to
//! raw function pointers at load time. The Rust port stores callback names
//! as strings in the parsed definitions and resolves them at window-creation
//! time through the `ScriptCallbackRegistry`. This preserves behavioral
//! parity while using safe Rust patterns.
//!
//! # Key components
//!
//! - [`ScriptAction`] — enumerated UI script actions (ShowWindow, HideWindow, etc.)
//! - [`ScriptCallbackRegistry`] — maps callback name strings to typed handler closures
//! - [`WindowScriptEngine`] — orchestrates parsing, callback resolution, and action execution
//! - [`WindowDefaults`] — per-file default state (colors, fonts) matching C++ globals

use crate::gui::callbacks as cb;
use crate::gui::callbacks::menu_callbacks::MenuCallbacks;
use crate::gui::game_window::{
    GameWindow, WindowCallbacks as GwCallbacks, WindowInstanceData, WindowMessage, WindowMsgData,
    WindowMsgHandled, WindowWidget,
};

use crate::gui::window_manager::WindowLayout;
use crate::gui::window_script::{WindowLayoutDefinition, WindowScriptError, parse_window_script};
use std::any::Any;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, RwLock};

// WOL/GameSpy callback bodies are intentionally feature-gated while the
// non-network game remains the supported runtime.  Keep the callback names in
// the FunctionLexicon in both configurations, but bind the real C++-parity
// ports whenever `online_ui` is selected.  This prevents the registry from
// silently replacing an enabled online callback with the offline no-op table.
macro_rules! register_online_system {
    ($registry:expr, $name:literal, $callback:path) => {{
        #[cfg(feature = "online_ui")]
        $registry.register_win_system($name, $callback);
        #[cfg(not(feature = "online_ui"))]
        $registry.register_win_system(
            $name,
            |_window: &mut GameWindow,
             _message: WindowMessage,
             _data1: WindowMsgData,
             _data2: WindowMsgData| WindowMsgHandled::Ignored,
        );
    }};
}

macro_rules! register_online_input {
    ($registry:expr, $name:literal, $callback:path) => {{
        #[cfg(feature = "online_ui")]
        $registry.register_win_input($name, $callback);
        #[cfg(not(feature = "online_ui"))]
        $registry.register_win_input(
            $name,
            |_window: &mut GameWindow,
             _message: WindowMessage,
             _data1: WindowMsgData,
             _data2: WindowMsgData| WindowMsgHandled::Ignored,
        );
    }};
}

macro_rules! register_online_layout_init {
    ($registry:expr, $name:literal, $callback:path) => {{
        #[cfg(feature = "online_ui")]
        $registry.register_layout_init($name, |layout, effects| $callback(layout, None));
        #[cfg(not(feature = "online_ui"))]
        $registry.register_layout_init($name, |_layout, effects| {});
    }};
}

macro_rules! register_online_layout_update {
    ($registry:expr, $name:literal, $callback:path) => {{
        #[cfg(feature = "online_ui")]
        $registry.register_layout_update($name, |layout, effects| $callback(layout, None));
        #[cfg(not(feature = "online_ui"))]
        $registry.register_layout_update($name, |_layout, effects| {});
    }};
}

macro_rules! register_online_layout_shutdown {
    ($registry:expr, $name:literal, $callback:path) => {{
        #[cfg(feature = "online_ui")]
        $registry.register_layout_shutdown_without_data($name, |layout, effects| {
            $callback(layout, None)
        });
        #[cfg(not(feature = "online_ui"))]
        $registry.register_layout_shutdown_without_data($name, |_layout, effects| {});
    }};
}

include!("game_window_manager_script/constants_and_actions.rs");
include!("game_window_manager_script/registry.rs");
include!("game_window_manager_script/populate_tables.rs");
include!("game_window_manager_script/dispatch_adapters.rs");
include!("game_window_manager_script/callback_bridge.rs");
include!("game_window_manager_script/engine.rs");
include!("game_window_manager_script/tests.rs");
