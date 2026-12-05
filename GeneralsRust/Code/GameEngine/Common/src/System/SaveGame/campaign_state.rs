//! Campaign and challenge records for the receiving save owner.

pub use crate::common::system::skirmish_game_info::{
    SKIRMISH_MAX_SLOTS as CHALLENGE_MAX_SLOTS, SkirmishGameInfo as ChallengeGameInfoXfer,
    SkirmishSlot as ChallengeSlotXfer,
};

/// C++ `CampaignManager::xfer` version 5 payload (CampaignManager.cpp).
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct CampaignManagerXferState {
    pub campaign: String,
    /// Localized campaign display label, derived from client definitions.
    pub campaign_label: String,
    pub mission: String,
    /// Resolved, zero-based definition index for header/UI metadata. This is
    /// derived runtime metadata and is not part of C++ v5 Xfer bytes.
    pub mission_number: Option<i32>,
    pub rank_points: i32,
    pub difficulty: i32,
    pub is_challenge: bool,
    pub challenge_info: Option<ChallengeGameInfoXfer>,
    pub generals_template: i32,
}
