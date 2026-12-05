//! C++ `GameLogic::xfer` always `xferSnapshot(TheCampaignManager)` after the
//! object list. GameLogic cannot depend on GameClient, so the live manager
//! is captured/applied through these hooks.

use super::super::xfer::{Xfer, XferMode, XferStatus};
use crate::common::system::skirmish_game_info::SKIRMISH_GAME_INFO_VERSION;

pub use crate::common::system::skirmish_game_info::{
    SKIRMISH_MAX_SLOTS as CHALLENGE_MAX_SLOTS, SkirmishGameInfo as ChallengeGameInfoXfer,
    SkirmishSlot as ChallengeSlotXfer,
};

impl ChallengeGameInfoXfer {
    /// C++ SkirmishGameInfo::xfer field order (GameInfo.cpp:1490–1588).
    pub fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        let mut version = SKIRMISH_GAME_INFO_VERSION;
        xfer.xfer_version(&mut version, SKIRMISH_GAME_INFO_VERSION)?;

        xfer.xfer_int(&mut self.preorder_mask)?;
        xfer.xfer_int(&mut self.crc_interval)?;
        xfer.xfer_bool(&mut self.in_game)?;
        xfer.xfer_bool(&mut self.in_progress)?;
        xfer.xfer_bool(&mut self.surrendered)?;
        xfer.xfer_int(&mut self.game_id)?;

        let mut slot_count = CHALLENGE_MAX_SLOTS as i32;
        xfer.xfer_int(&mut slot_count)?;
        if slot_count != CHALLENGE_MAX_SLOTS as i32 {
            return Err(XferStatus::InvalidData);
        }
        for slot in &mut self.slots {
            xfer.xfer_int(&mut slot.state)?;
            if version >= 2 {
                xfer.xfer_unicode_string(&mut slot.name)?;
            }
            xfer.xfer_bool(&mut slot.is_accepted)?;
            xfer.xfer_bool(&mut slot.is_muted)?;
            xfer.xfer_int(&mut slot.color)?;
            xfer.xfer_int(&mut slot.start_pos)?;
            xfer.xfer_int(&mut slot.player_template)?;
            xfer.xfer_int(&mut slot.team_number)?;
            xfer.xfer_int(&mut slot.orig_color)?;
            xfer.xfer_int(&mut slot.orig_start_pos)?;
            xfer.xfer_int(&mut slot.orig_player_template)?;
        }

        xfer.xfer_unsigned_int(&mut self.local_ip)?;
        xfer.xfer_ascii_string(&mut self.map_name)?;
        xfer.xfer_unsigned_int(&mut self.map_crc)?;
        xfer.xfer_unsigned_int(&mut self.map_size)?;
        xfer.xfer_int(&mut self.map_mask)?;
        xfer.xfer_int(&mut self.seed)?;

        if version >= 3 {
            xfer.xfer_unsigned_short(&mut self.superweapon_restriction)?;
            if version == 3 {
                let mut obsolete = false;
                xfer.xfer_bool(&mut obsolete)?;
            }
            let mut money_version: u8 = 1;
            xfer.xfer_version(&mut money_version, 1)?;
            xfer.xfer_unsigned_int(&mut self.starting_cash)?;
        } else if xfer.get_xfer_mode() == XferMode::Load {
            self.superweapon_restriction = 0;
            self.starting_cash = 0;
        }
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_v4_matches_literal_field_order() {
        let mut info = ChallengeGameInfoXfer::default();
        info.preorder_mask = 0x12345678;
        info.crc_interval = 77;
        info.in_game = true;
        info.surrendered = true;
        info.game_id = -17;
        info.slots[0] = ChallengeSlotXfer {
            state: 5,
            name: "AΩ".into(),
            is_accepted: true,
            is_muted: false,
            color: 3,
            start_pos: 2,
            player_template: 6,
            team_number: -1,
            orig_color: 4,
            orig_start_pos: -1,
            orig_player_template: -1,
        };
        info.local_ip = 0x01020304;
        info.map_name = "Map".into();
        info.map_crc = 91;
        info.map_size = 123;
        info.map_mask = -2;
        info.seed = -3;
        info.superweapon_restriction = 1;
        info.starting_cash = 0xf1234567;
        // Independently spell GameInfo.cpp1490–1588's scalar order, with the
        // original one-byte Xfer string lengths and Money.cpp version1.
        let mut expected = vec![4];
        let int = |out: &mut Vec<u8>, value: i32| out.extend_from_slice(&value.to_le_bytes());
        int(&mut expected, 0x12345678);
        int(&mut expected, 77);
        expected.extend_from_slice(&[1, 0, 1]);
        int(&mut expected, -17);
        int(&mut expected, 8);
        int(&mut expected, 5);
        expected.extend_from_slice(&[2, 65, 0, 0xa9, 3, 1, 0]);
        for v in [3, 2, 6, -1, 4, -1, -1] {
            int(&mut expected, v);
        }
        for _ in 1..8 {
            int(&mut expected, 0);
            expected.extend_from_slice(&[0, 0, 0]);
            for _ in 0..7 {
                int(&mut expected, 0);
            }
        }
        expected.extend_from_slice(&0x01020304u32.to_le_bytes());
        expected.extend_from_slice(&[3, b'M', b'a', b'p']);
        for v in [91, 123, -2, -3] {
            int(&mut expected, v);
        }
        expected.extend_from_slice(&1u16.to_le_bytes());
        expected.push(1);
        expected.extend_from_slice(&0xf1234567u32.to_le_bytes());
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("game-info.bin");
        let mut writer = crate::System::XferSave::new();
        writer.open(path.to_string_lossy().into_owned()).unwrap();
        let mut written = info.clone();
        written.xfer(&mut writer).unwrap();
        writer.close().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), expected);

        let mut reader = crate::System::XferLoad::new();
        reader.open(path.to_string_lossy().into_owned()).unwrap();
        let mut restored = ChallengeGameInfoXfer::default();
        restored.xfer(&mut reader).unwrap();
        reader.close().unwrap();
        assert_eq!(restored, info);
    }
    #[test]
    fn source_v4_rejects_changed_slot_count_and_truncation() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("game-info.bin");
        let identifier = path.to_string_lossy().into_owned();
        let mut writer = crate::System::XferSave::new();
        writer.open(identifier.clone()).unwrap();
        ChallengeGameInfoXfer::default().xfer(&mut writer).unwrap();
        writer.close().unwrap();
        let bytes = std::fs::read(&path).unwrap();

        let reject = |bad: &[u8]| {
            std::fs::write(&path, bad).unwrap();
            let mut reader = crate::System::XferLoad::new();
            reader.open(identifier.clone()).unwrap();
            assert!(ChallengeGameInfoXfer::default().xfer(&mut reader).is_err());
            reader.close().unwrap();
        };
        for count in [-1i32, 0, 7, 9, i32::MAX] {
            let mut bad = bytes.clone();
            bad[16..20].copy_from_slice(&count.to_le_bytes());
            reject(&bad);
        }
        for end in [0, 1, 19, bytes.len() - 1] {
            reject(&bytes[..end]);
        }
    }
}
