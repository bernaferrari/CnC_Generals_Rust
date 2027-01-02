//! Authored AI definitions, separated from per-match AI orchestration.
//! C++ AI.cpp TAiData/SkillSet/AISideInfo; mutations require the owning AI borrow.
use super::Real;
use crate::build_list_info::BuildListInfo;
mod snapshot;

// Parsed side definitions already own all five skill sets. AIPlayer.cpp:2963
// consumes only the populated prefix of each set.
pub(crate) use game_engine::common::ini::AiSideInfo;

// AI side build list

// AI configuration data

