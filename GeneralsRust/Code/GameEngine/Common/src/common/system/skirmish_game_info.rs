//! Original GameInfo.cpp:1488–1588 record. No runtime owner or ambient hooks.
//! Offline archives serialize this typed record directly.

/// C++ `GameInfo.h` / `NetworkDefs.h`: `MAX_SLOTS = 8`.
pub const SKIRMISH_MAX_SLOTS: usize = 8;

/// The rules this game adds to a skirmish, each a choice made before the match.
///
/// A match record has no room for new rules without breaking every saved replay,
/// so they travel in the spare bits of its superweapon number. Records written
/// before these rules existed hold 0 or 1 there and keep playing without them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MatchExtras {
    /// Planes drop contested crates while the match runs.
    pub air_drops: bool,
    /// A player down to the last few buildings can no longer hide them.
    pub reveal_last_bases: bool,
}

impl MatchExtras {
    const LIMIT_SUPERWEAPONS: u32 = 1;
    const AIR_DROPS: u32 = 2;
    const REVEAL_LAST_BASES: u32 = 4;

    /// What a player gets who never touched the setting.
    pub const ALL: Self = Self { air_drops: true, reveal_last_bases: true };

    /// The number a match record stores for these rules and the superweapon limit.
    pub fn pack(self, limit_superweapons: bool) -> u16 {
        let mut bits = 0;
        for (on, bit) in [
            (limit_superweapons, Self::LIMIT_SUPERWEAPONS),
            (self.air_drops, Self::AIR_DROPS),
            (self.reveal_last_bases, Self::REVEAL_LAST_BASES),
        ] {
            if on { bits |= bit; }
        }
        bits as u16
    }

    /// The superweapon limit and the added rules in a match record's number.
    pub fn unpack(record: u32) -> (bool, Self) {
        (
            record & Self::LIMIT_SUPERWEAPONS != 0,
            Self {
                air_drops: record & Self::AIR_DROPS != 0,
                reveal_last_bases: record & Self::REVEAL_LAST_BASES != 0,
            },
        )
    }
}

/// One slot of C++ `SkirmishGameInfo::xfer` (GameInfo.cpp:1488-1588).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SkirmishSlot {
    pub state: i32,
    pub name: String,
    pub is_accepted: bool,
    pub is_muted: bool,
    pub color: i32,
    pub start_pos: i32,
    pub player_template: i32,
    pub team_number: i32,
    pub orig_color: i32,
    pub orig_start_pos: i32,
    pub orig_player_template: i32,
}

impl SkirmishSlot {
    const CLOSED: i32 = 1;
    const EASY_AI: i32 = 2;
    const PLAYER: i32 = 5;

    pub fn closed() -> Self {
        Self {
            state: Self::CLOSED,
            color: -1,
            start_pos: -1,
            player_template: -1,
            team_number: -1,
            orig_color: -1,
            orig_start_pos: -1,
            orig_player_template: -1,
            ..Self::default()
        }
    }

    pub fn human(name: String, player_template: i32) -> Self {
        Self {
            state: Self::PLAYER,
            name,
            player_template,
            ..Self::closed()
        }
    }

    pub fn is_human(&self) -> bool {
        self.state == Self::PLAYER
    }

    pub fn is_occupied(&self) -> bool {
        matches!(self.state, Self::EASY_AI..=Self::PLAYER)
    }
}

/// C++ `SkirmishGameInfo::xfer` payload used as `TheChallengeGameInfo`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SkirmishGameInfo {
    pub preorder_mask: i32,
    pub crc_interval: i32,
    pub in_game: bool,
    pub in_progress: bool,
    pub surrendered: bool,
    pub game_id: i32,
    pub slots: [SkirmishSlot; SKIRMISH_MAX_SLOTS],
    pub local_ip: u32,
    pub map_name: String,
    pub map_crc: u32,
    pub map_size: u32,
    pub map_mask: i32,
    pub seed: i32,
    pub superweapon_restriction: u16,
    pub starting_cash: u32,
}

impl SkirmishGameInfo {
    /// Check the source GameInfo string limits before admitting a typed record.
    pub fn validate(&self) -> Result<(), String> {
        const MAX_STRING_UNITS: usize = u8::MAX as usize;
        if self.map_name.len() > MAX_STRING_UNITS {
            return Err("SkirmishGameInfo map name exceeds 255 bytes".into());
        }
        if let Some(index) = self
            .slots
            .iter()
            .position(|slot| slot.name.encode_utf16().count() > MAX_STRING_UNITS)
        {
            return Err(format!(
                "SkirmishGameInfo slot {index} name exceeds 255 UTF-16 code units"
            ));
        }
        Ok(())
    }
}

impl Default for SkirmishGameInfo {
    fn default() -> Self {
        Self {
            preorder_mask: 0,
            crc_interval: 0,
            in_game: false,
            in_progress: false,
            surrendered: false,
            game_id: 0,
            slots: Default::default(),
            local_ip: 0,
            map_name: String::new(),
            map_crc: 0,
            map_size: 0,
            map_mask: 0,
            seed: 0,
            superweapon_restriction: 0,
            starting_cash: 0,
        }
    }
}

#[cfg(test)]
mod extras_tests {
    use super::MatchExtras;

    #[test]
    fn every_choice_survives_the_match_record_and_old_records_have_none() {
        for bits in 0..8 {
            let (limit, extras) = MatchExtras::unpack(bits);
            assert_eq!(u32::from(extras.pack(limit)), bits);
        }
        assert_eq!(MatchExtras::unpack(1), (true, MatchExtras::default()));
        assert_eq!(MatchExtras::unpack(6), (false, MatchExtras::ALL));
    }
}
