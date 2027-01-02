//! Selection info helpers for UI/context command decisions.

use crate::gui::ingame_ui::InGameUi;
use game_engine::common::ini::ini_game_data::get_global_data;
use gamelogic::commands::selection::get_selection_manager;
use generals_game_domain::primitives::ObjectID;
use glam::Vec3 as Coord3D;

