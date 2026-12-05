#![allow(non_snake_case)]
// FILE: mod.rs (System module)
// Author: Ported from C++
// Desc: System subsystem module exports

pub mod SaveGame;
pub use SaveGame::{
    CHALLENGE_MAX_SLOTS, CampaignManagerXferState, ChallengeGameInfoXfer,
    ChallengeSlotXfer, GameState, SaveFileType,
    SaveLoadLayoutType, get_game_state, init_game_state,
};
