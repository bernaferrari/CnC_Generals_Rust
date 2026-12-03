//! Control Bar Implementation
//!
//! Rust conversion of ControlBar.cpp + ControlBarCommand.cpp - the main control bar system
//! that provides context-sensitive command interface for the game.
//!
//! Original C++ files:
//!   GameClient/GUI/ControlBar/ControlBar.cpp
//!   GameClient/GUI/ControlBar/ControlBarCommand.cpp
//! Original Author: Colin Day, March 2002

use game_engine::common::ini::ini_control_bar_scheme::DEFAULT_BUILD_UP_CLOCK_COLOR;
use std::cell::RefCell;
use std::collections::HashMap;
use std::error::Error;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use super::{
    BuildQueueEntry, CommandAvailability, CommandButton, CommandOption, CommandSourceType,
    ControlBarContext, ControlBarState, MAX_BUILD_QUEUE_BUTTONS, ProductionItem, ProductionType,
    QueueProductionType,
};
use crate::game_text::GameText;
use crate::gui::{GameWindow, WindowManager};

use crate::helpers::{drain_live_control_bar_events, set_live_control_bar_observer_look_at};
use crate::message_stream::game_message::GameMessageType;
use crate::system::SubsystemInterface;
use game_engine::common::ini::ini_command_button::CommandButton as IniCommandButton;
use game_engine::common::ini::ini_multiplayer::with_multiplayer_settings;
use game_engine::common::rts::{SCIENCE_INVALID, ScienceType, WeaponSlotType, get_science_store};
use game_engine::common::system::upgrade::{UpgradeCenter, UpgradeTemplate, UpgradeType};
use game_engine::common::ini::ini_command_button::map_gui_command_to_command_type;
use game_engine::common::message_stream::CommandType;
use gamelogic::commands::{Command, CommandPriority, QueuedCommand, get_command_queue_manager};
use gamelogic::common::GameError;
use generals_sim::kind_of::classic::KindOf;
use generals_sim::object::ObjectStatusTypes;
use gamelogic::helpers::{TheGameLogic, TheThingFactory};
use gamelogic::object::registry::OBJECT_REGISTRY;
use generals_game_domain::primitives::PlayerIndex;
use gamelogic::player::player_list as logic_player_list;
use gamelogic::system::beacon_manager::snapshot_beacons;
use gamelogic::upgrade::center::with_upgrade_center;

// Live `control_bar` module via `#[path = "control_bar_impl/mod.rs"]`.
// `include!` keeps one logical module so field privacy and the public API
// stay identical to the former dump.

include!("types.rs");
include!("impl_presentation_availability.rs");
include!("impl_lifecycle.rs");
include!("impl_context.rs");
include!("impl_command_context.rs");
include!("impl_execute.rs");
include!("impl_buttons.rs");
include!("impl_contexts.rs");
include!("impl_portrait.rs");
include!("impl_science.rs");
include!("traits.rs");
include!("tests.rs");
