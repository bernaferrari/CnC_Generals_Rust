use super::{KindOfMaskType, Player};
use game_engine::common::system::xfer::{Xfer, XferVersion};

/// Keep Core's versioned 128-bit mask fold. BitFlagsIO.h uses the pointer
/// width for the original CRC transfer, which is four bytes on retail x86.
fn write_kind_of_crc(xfer: &mut dyn Xfer, mask: KindOfMaskType) -> Result<(), String> {
    let mut version: XferVersion = 1;
    xfer.xfer_version(&mut version, 1)
        .map_err(|error| format!("KindOfMask version xfer failed: {error}"))?;
    let mut bits = mask as u128;
    xfer.xfer_u128(&mut bits)
        .map_err(|error| format!("KindOfMask crc failed: {error}"))
}

impl Player {
    /// Fields visited by C++ Player::crc (Player.cpp:3939).
    pub(crate) fn write_crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut has_battle_plan_bonus = self.battle_plan_bonuses.is_some();
        xfer.xfer_bool(&mut has_battle_plan_bonus)
            .map_err(|e| e.to_string())?;
        if let Some(bonuses) = &self.battle_plan_bonuses {
            let mut armor_scalar = bonuses.armor_scalar;
            xfer.xfer_real(&mut armor_scalar)
                .map_err(|e| e.to_string())?;
            let mut sight_range_scalar = bonuses.sight_range_scalar;
            xfer.xfer_real(&mut sight_range_scalar)
                .map_err(|e| e.to_string())?;
            let mut bombardment = bonuses.bombardment;
            xfer.xfer_int(&mut bombardment).map_err(|e| e.to_string())?;
            let mut hold_the_line = bonuses.hold_the_line;
            xfer.xfer_int(&mut hold_the_line)
                .map_err(|e| e.to_string())?;
            let mut search_and_destroy = bonuses.search_and_destroy;
            xfer.xfer_int(&mut search_and_destroy)
                .map_err(|e| e.to_string())?;
            write_kind_of_crc(xfer, bonuses.valid_kind_of)?;
            write_kind_of_crc(xfer, bonuses.invalid_kind_of)?;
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
