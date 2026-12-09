use super::Player;
use game_engine::common::crc::WordCrc;

impl Player {
    /// Fields visited by C++ Player::crc (Player.cpp:3939).
    pub(crate) fn write_crc(&self, crc: &mut WordCrc) {
        crc.write_bool(self.battle_plan_bonuses.is_some());
        if let Some(bonuses) = self.battle_plan_bonuses {
            bonuses.write_retail_crc_payload(crc);
        }

        crc.write_i32(self.skill_points);
        crc.write_i32(self.science_purchase_points);
    }
}
