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

include!("game_window_manager_script/constants_and_actions.rs");
include!("game_window_manager_script/registry.rs");
include!("game_window_manager_script/populate_tables.rs");
include!("game_window_manager_script/dispatch_adapters.rs");
include!("game_window_manager_script/callback_bridge.rs");
include!("game_window_manager_script/engine.rs");
include!("game_window_manager_script/tests.rs");
