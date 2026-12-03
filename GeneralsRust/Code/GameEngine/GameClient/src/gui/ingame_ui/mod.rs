//! # In-Game UI System
//!
//! Comprehensive in-game user interface system ported from C++ InGameUI.cpp
//! Handles all in-game UI elements including selection, minimap, resource display,
//! and building placement preview.
//!
//! Original C++ file: GameClient/InGameUI.cpp
//! Original Author: Michael S. Booth, March 2001
//!
//! Live `ingame_ui` module. `include!` keeps one logical module so field
//! privacy and the public API stay identical to the former dump.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, RwLock};
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use game_engine::common::recorder::with_recorder;
use game_engine::common::system::{Snapshotable, Xfer, XferVersion};
use glam::{Vec2, Vec3};
use thiserror::Error;
use wgpu::TextureView;

use super::ui_renderer::{UIRect, UIRenderer, UIRendererError};

use crate::display::view::{IPoint2, Point3, with_tactical_view, with_tactical_view_ref};
use crate::game_text::GameText;
use crate::gui::callbacks::diplomacy::update_diplomacy_briefing_text;
use crate::gui::game_window::{GameWindow, WindowStatus};
use crate::helpers::PendingCommand;
use crate::input::keyboard::KeyboardState;
use crate::input::mouse::{ButtonState, MouseButton, MouseState};
use crate::message_stream::game_message::{
    Coord3D as MsgCoord3D, GameMessageType, ICoord2D as MsgICoord2D,
};
use crate::message_stream::message_stream::append_message_to_stream;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::global_data;
use game_engine::common::ini::get_anim2d_collection;
use game_engine::common::ini::ini_language::{FontDesc, get_global_language_read};
use game_engine::common::thing::get_thing_factory;
use gamelogic::action_manager::ActionManager;
use game_engine::common::message_stream::CommandType;
use generals_game_domain::primitives::SelectionType;
use gamelogic::commands::selection::get_selection_manager;
use game_engine::common::game_common::CommandSourceType;
use gamelogic::common::audio::AudioEventRts;
use generals_game_domain::primitives::{IRegion2D, MAX_PLAYER_COUNT, ObjectID};
use generals_sim::kind_of::classic::KindOf;
use generals_sim::object::ObjectShroudStatus;
use glam::Vec3 as Coord3D;
use glam::IVec2 as ICoord2D;
use game_engine::common::game_common::Relationship;
use gamelogic::helpers::{TheAudio, TheGameLogic, TheScriptEngine, TheThingFactory};
use gamelogic::object::Object;
use gamelogic::object::production::construction::FoundationValidator;
use gamelogic::object::registry::OBJECT_REGISTRY;
use gamelogic::object::special_power_template::get_special_power_store;
use gamelogic::object::update::special_power_update::SpecialPowerCommandOption;
use gamelogic::player::{Player, player_list};
use gamelogic::system::disguise_manager::get_disguise_manager;
use generals_sim::shroud::{ShroudState, ShroudVisibility};

/// Re-export of the INI settings type from the Common crate's INI parser.
/// C++: InGameUI fieldParseTable settings (InGameUI.cpp:752-856, ini_in_game_ui.rs)
pub use game_engine::common::ini::ini_in_game_ui::{
    Coord2D as IniCoord2D, ICoord2D as IniICoord2D, InGameUISettings as InGameUIIniSettings,
    RGBAColorInt,
};

include!("types.rs");
include!("messages.rs");
include!("floating_text.rs");
include!("selection.rs");
include!("radius_cursor.rs");
include!("minimap.rs");
include!("world_anim.rs");
include!("impl_update.rs");
include!("impl_input.rs");
include!("snapshot.rs");
include!("leftover.rs");
include!("place_icons.rs");
include!("radar_map.rs");
include!("radius_cursor_ini.rs");
include!("select_all.rs");
mod superweapon_ready_flash;
pub use superweapon_ready_flash::*;
mod live_hud;
pub use live_hud::*;
include!("tests.rs");

mod tooltip_observation;
pub use tooltip_observation::{
    MouseoverObjectObservation, MouseoverPlayerObservation, ReceivingMouseoverFacts,
};
