//! # Shell GUI Components
//!
//! This module contains shell-specific GUI components including menu systems,
//! dialogs, and screen transitions.
//!
//! ## Modules
//! - `base`: Base shell system for menu navigation (original shell.rs)
//! - `main_menu`: Main menu UI system with all callbacks and state management
//! - `replay_menu`: Replay browsing and playback menu
//! - `replay_controls`: Replay playback control UI

pub mod base;
pub mod main_menu;
pub mod replay_controls;
pub mod replay_menu;
pub mod shell;

// Re-export base shell types
pub use base::{AnimateWindowManager, AnimationType, BasicWindowLayout, Color, Coord2D, LayoutState, ResidualShellMapAction, Shell, ShellError, ShellHandle, ShellMenuScheme, ShellMenuSchemeImage, ShellMenuSchemeLine, ShellMenuSchemeManager, WindowLayout, WindowRect, queue_shell_hide, queue_shell_operation, queue_shell_pop, queue_shell_push, queue_shell_reverse_animate_window, queue_shell_shutdown_complete, queue_shell_window_animation, shell_anim_finished_for_layout, show_shell_map_if_available, };

// Re-export main menu types
pub use main_menu::{DisplaySettings, DropdownType, GameDifficulty, MainMenu, MainMenuError, MainMenuResult, MainMenuState, ShowSide, dispatch_os_click_named_window, drain_deferred_shell_pushes, mark_host_match_start, note_os_wnd_widget_tree_hit_for_owner, os_wnd_widget_under_cursor_name_for_owner, reveal_main_menu_first_input_like_cpp, simulate_main_menu_options_button_gadget_selected, soft_reveal_main_menu_for_host_inject, tick_main_menu_transitions};

// Re-export replay menu types
pub use replay_menu::{
    KeyCode as ReplayKeyCode, KeyState as ReplayKeyState, ReplayGameInfo, ReplayHeader,
    ReplayListEntry, ReplayMenu, SystemTimeValue, get_unicode_time_buffer,
    parse_ascii_string_to_game_info as replay_parse_game_info, 
};

// Re-export replay controls types
pub use replay_controls::{GameWindow as ReplayGameWindow, ReplayControls};
