//! Client UI state and the operations the native interface runs on it.
//!
//! Main draws every screen with GPUI. This module owns what those screens
//! show and do: the control bar, in-game messages, menus and lobbies.

pub mod callbacks;
pub mod campaign_launch;
pub mod campaign_launch_host_bridge;
pub mod campaign_manager;
pub mod campaign_playthrough;
mod challenge_game_info;
pub mod challenge_generals;
pub mod command_hints;
pub mod command_panel;
pub mod control_bar;
pub mod custom_match_preferences;
pub mod display_string;
pub mod font;
pub mod game_font;
pub mod ingame_ui;
pub mod lan_preferences;
pub mod lan_setup;
pub mod load_screen;
pub mod menu_audio;
mod menu_preferences;
pub mod native_challenge;
pub mod native_skirmish;
pub mod options_host_bridge;
pub mod replay_menu;
pub mod skirmish_preferences;
pub mod skirmish_setup;
pub mod ui_effects;
pub mod ui_globals;
pub mod ui_renderer;
pub mod ui_state;
pub mod ui_types;
pub mod load_movies;

pub use callbacks::{
    DiplomacyCallbacks, InGameChatType, MenuManager, PlayerInfo, PlayerStatus,
};
pub use campaign_playthrough::{
    CampaignPlaythroughReport, CampaignPlaythroughStep, play_through_campaign,
    playable_challenge_campaign_names, resolve_campaign_map_file,
    run_retail_campaign_and_challenge_playthrough, start_challenge_playthrough,
};
pub use challenge_generals::NUM_GENERALS;
pub use command_panel::{
    CommandButton, CommandButtonState, CommandButtonType, CommandPanel, CommandPanelContext,
    CommandPanelError,
};
pub use display_string::{DisplayString, DisplayStringHandle, DisplayStringManager};
pub use font::{
    FontData, FontDesc, FontError, FontLibrary, FontMetrics, GameFont, get_font_library,
};
pub use ingame_ui::{
    DrawableID, HintData, HintType, InGameUI, InGameUIError, InGameUIIniSettings, MessageText,
    MilitarySubtitle, Minimap, MinimapIcon, MouseCursor, MouseMode, PlacementPreview,
    ResourceDisplay, SelectionBox, SelectionState,
};
pub use lan_preferences::LanPreferences;
pub use lan_setup::get_lan_setup;
pub use skirmish_preferences::SkirmishPreferences;
pub use skirmish_setup::get_skirmish_setup;
pub use ui_effects::UiEffects;
pub use ui_renderer::{RenderStats, UIBlendMode, UIDrawCommand, UIRect, UIRenderer, UIRendererError};
pub use ui_state::{UiOwner, UiState};
