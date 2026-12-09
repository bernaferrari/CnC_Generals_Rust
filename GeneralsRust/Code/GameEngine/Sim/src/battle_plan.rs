//! Player-owned Strategy Center plan bonuses and the retail x86 CRC payload.

use game_engine::common::system::xfer::{Xfer, XferVersion};
use serde::{Deserialize, Serialize};

/// The C++ BattlePlanBonuses row used by Player and BattlePlanUpdate.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BattlePlanBonuses {
    pub armor_scalar: f32,
    pub sight_range_scalar: f32,
    pub bombardment: i32,
    pub hold_the_line: i32,
    pub search_and_destroy: i32,
    pub valid_kind_of: u128,
    pub invalid_kind_of: u128,
}

impl BattlePlanBonuses {
    /// Invert a departing plan's deltas before applying them (Player.cpp:3444–3458).
    pub fn inverted_for_removal(self) -> Self {
        Self {
            armor_scalar: 1.0 / self.armor_scalar.max(0.01),
            sight_range_scalar: 1.0 / self.sight_range_scalar.max(0.01),
            bombardment: if self.bombardment > 0 {
                -1
            } else {
                self.bombardment
            },
            hold_the_line: if self.hold_the_line > 0 {
                -1
            } else {
                self.hold_the_line
            },
            search_and_destroy: if self.search_and_destroy > 0 {
                -1
            } else {
                self.search_and_destroy
            },
            ..self
        }
    }

    /// Invert accumulated scalars and remove all plan conditions (Player.cpp:3575–3582).
    pub fn inverted_for_team_departure(self) -> Self {
        Self {
            armor_scalar: 1.0 / self.armor_scalar.max(0.01),
            sight_range_scalar: 1.0 / self.sight_range_scalar.max(0.01),
            bombardment: -1,
            hold_the_line: -1,
            search_and_destroy: -1,
            ..self
        }
    }

    /// The battle-plan block of Player::crc (Player.cpp:3948–3954).
    pub fn write_retail_crc_payload(self, xfer: &mut dyn Xfer) -> std::io::Result<()> {
        let Self {
            mut armor_scalar,
            mut sight_range_scalar,
            mut bombardment,
            mut hold_the_line,
            mut search_and_destroy,
            valid_kind_of,
            invalid_kind_of,
        } = self;
        xfer.xfer_real(&mut armor_scalar)?;
        xfer.xfer_real(&mut sight_range_scalar)?;
        xfer.xfer_int(&mut bombardment)?;
        xfer.xfer_int(&mut hold_the_line)?;
        xfer.xfer_int(&mut search_and_destroy)?;
        write_kind_of_crc(xfer, valid_kind_of)?;
        write_kind_of_crc(xfer, invalid_kind_of)
    }
}

fn write_kind_of_crc(xfer: &mut dyn Xfer, mask: u128) -> std::io::Result<()> {
    let mut version: XferVersion = 1;
    xfer.xfer_version(&mut version, 1)?;
    // BitFlagsIO.h passes sizeof(this) in CRC mode. Retail x86 transfers the
    // first four bytes of the bitset, even on hosts with wider pointers.
    xfer.xfer_readonly(&(mask as u32).to_le_bytes())
}
