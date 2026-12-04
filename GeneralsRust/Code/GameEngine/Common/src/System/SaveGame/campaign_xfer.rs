//! C++ `GameLogic::xfer` always `xferSnapshot(TheCampaignManager)` after the
//! object list. GameLogic cannot depend on GameClient, so the live manager
//! is captured/applied through these hooks.

use super::super::xfer::{Xfer, XferMode, XferStatus, XferVersion};

pub use crate::common::system::skirmish_game_info::{
    SKIRMISH_MAX_SLOTS as CHALLENGE_MAX_SLOTS, SkirmishGameInfo as ChallengeGameInfoXfer,
    SkirmishSlot as ChallengeSlotXfer,
};

impl ChallengeGameInfoXfer {
    /// C++ `SkirmishGameInfo::xfer` field order (GameInfo.cpp:1490-1588).
    pub fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        self.transfer(&mut SystemFields(xfer))
    }
}

struct SystemFields<'a>(&'a mut dyn Xfer);
impl crate::common::system::skirmish_game_info::GameInfoFields for SystemFields<'_> {
    type Error = XferStatus;
    fn loading(&self) -> bool {
        self.0.get_xfer_mode() == XferMode::Load
    }
    fn invalid(&self, _: &str) -> XferStatus {
        XferStatus::InvalidData
    }
    fn xfer_version(&mut self, value: &mut u8, maximum: u8) -> Result<(), XferStatus> {
        self.0.xfer_version(value, maximum)
    }
    fn xfer_int(&mut self, value: &mut i32) -> Result<(), XferStatus> {
        self.0.xfer_int(value)
    }
    fn xfer_unsigned_int(&mut self, value: &mut u32) -> Result<(), XferStatus> {
        self.0.xfer_unsigned_int(value)
    }
    fn xfer_unsigned_short(&mut self, value: &mut u16) -> Result<(), XferStatus> {
        self.0.xfer_unsigned_short(value)
    }
    fn xfer_bool(&mut self, value: &mut bool) -> Result<(), XferStatus> {
        self.0.xfer_bool(value)
    }
    fn xfer_ascii_string(&mut self, value: &mut String) -> Result<(), XferStatus> {
        self.0.xfer_ascii_string(value)
    }
    fn xfer_unicode_string(&mut self, value: &mut String) -> Result<(), XferStatus> {
        self.0.xfer_unicode_string(value)
    }
}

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
