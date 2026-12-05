use super::Player;
use game_engine::common::system::xfer::Xfer;

impl Player {
    /// Fields visited by C++ Player::crc (Player.cpp:3939).
    pub(crate) fn write_crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut has_battle_plan_bonus = self.battle_plan_bonuses.is_some();
        xfer.xfer_bool(&mut has_battle_plan_bonus)
            .map_err(|e| e.to_string())?;
        if let Some(bonuses) = self.battle_plan_bonuses {
            bonuses
                .write_retail_crc_payload(xfer)
                .map_err(|e| e.to_string())?;
        }

        let mut skill_points = self.skill_points;
        xfer.xfer_int(&mut skill_points)
            .map_err(|e| e.to_string())?;
        let mut science_purchase_points = self.science_purchase_points;
        xfer.xfer_int(&mut science_purchase_points)
            .map_err(|e| e.to_string())?;

        Ok(())
    }
}
