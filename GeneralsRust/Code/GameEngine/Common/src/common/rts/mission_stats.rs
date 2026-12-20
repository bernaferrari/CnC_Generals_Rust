//! Mission statistics tracking system.
//!
//! Accumulates per-mission unit and building kill/loss counts for a player.
//!
//! # C++ Reference
//! - `GeneralsMD/Code/GameEngine/Include/Common/MissionStats.h`
//! - `GeneralsMD/Code/GameEngine/Source/Common/RTS/MissionStats.cpp`

pub use crate::common::game_common::MAX_PLAYER_COUNT;

/// Current Xfer serialization version for `MissionStats`.
///
/// C++ equivalent: `currentVersion = 1` (`MissionStats.cpp` line 57).
pub const MISSION_STATS_XFER_VERSION: u8 = 1;

/// Exact byte length of a version-1 `MissionStats` Xfer payload.
///
/// Layout (`MissionStats.cpp` lines 57-71):
/// - `1` byte: `XferVersion` (`u8`, value `1`)
/// - `sizeof(i32) * MAX_PLAYER_COUNT` (64) bytes: `m_unitsKilled` (little-endian)
/// - `sizeof(i32)` (4) bytes: `m_unitsLost` (little-endian)
/// - `sizeof(i32) * MAX_PLAYER_COUNT` (64) bytes: `m_buildingsKilled` (little-endian)
/// - `sizeof(i32)` (4) bytes: `m_buildingsLost` (little-endian)
pub const MISSION_STATS_XFER_SIZE: usize = 1
    + (std::mem::size_of::<i32>() * MAX_PLAYER_COUNT)
    + std::mem::size_of::<i32>()
    + (std::mem::size_of::<i32>() * MAX_PLAYER_COUNT)
    + std::mem::size_of::<i32>();

/// Accumulates stats during a mission.
///
/// Some of this is intended for scoring purposes and some for AI decision-making.
///
/// # C++ Reference
/// `class MissionStats : public Snapshot` (`MissionStats.h` lines 31-55).
///
/// Note: `m_whoLastHurtMe` (`MissionStats.h` line 54, `MissionStats.cpp` line 37)
/// is commented out in the C++ source and therefore omitted here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissionStats {
    /// How many units for each player were killed by us.
    /// C++ equivalent: `Int m_unitsKilled[MAX_PLAYER_COUNT]` (`MissionStats.h` line 50).
    units_killed: [i32; MAX_PLAYER_COUNT],
    /// How many of our units were destroyed.
    /// C++ equivalent: `Int m_unitsLost` (`MissionStats.h` line 51).
    units_lost: i32,
    /// How many buildings for each player were killed by us.
    /// C++ equivalent: `Int m_buildingsKilled[MAX_PLAYER_COUNT]` (`MissionStats.h` line 52).
    buildings_killed: [i32; MAX_PLAYER_COUNT],
    /// How many of our buildings were destroyed.
    /// C++ equivalent: `Int m_buildingsLost` (`MissionStats.h` line 53).
    buildings_lost: i32,
}

impl MissionStats {
    /// Create a new `MissionStats` instance initialized to zero.
    ///
    /// C++ equivalent: `MissionStats::MissionStats()` (`MissionStats.cpp` lines 20-23).
    pub fn new() -> Self {
        let mut stats = Self {
            units_killed: [0; MAX_PLAYER_COUNT],
            units_lost: 0,
            buildings_killed: [0; MAX_PLAYER_COUNT],
            buildings_lost: 0,
        };
        stats.init();
        stats
    }

    /// Reset all stats to zero ("nothing").
    ///
    /// C++ equivalent: `MissionStats::init()` (`MissionStats.cpp` lines 26-38).
    pub fn init(&mut self) {
        // C++ MissionStats.cpp lines 30-34
        self.units_killed.fill(0);
        self.buildings_killed.fill(0);
        // C++ MissionStats.cpp lines 35-36
        self.units_lost = 0;
        self.buildings_lost = 0;
        // C++ MissionStats.cpp line 37: //m_whoLastHurtMe = PLAYER_NONE;
    }

    /// Get the number of units killed for a given player index.
    ///
    /// Rust accessor for private C++ field `m_unitsKilled[player_index]`.
    pub fn units_killed(&self, player_index: usize) -> Option<i32> {
        self.units_killed.get(player_index).copied()
    }

    /// Borrow the full per-player units-killed table.
    ///
    /// Rust accessor for private C++ field `m_unitsKilled`.
    pub fn units_killed_all(&self) -> &[i32; MAX_PLAYER_COUNT] {
        &self.units_killed
    }

    /// Set the number of units killed for a given player index.
    ///
    /// Returns `false` if `player_index >= MAX_PLAYER_COUNT`.
    pub fn set_units_killed(&mut self, player_index: usize, count: i32) -> bool {
        if let Some(slot) = self.units_killed.get_mut(player_index) {
            *slot = count;
            true
        } else {
            false
        }
    }

    /// Get how many of our units were destroyed.
    ///
    /// Rust accessor for private C++ field `m_unitsLost`.
    pub fn units_lost(&self) -> i32 {
        self.units_lost
    }

    /// Set how many of our units were destroyed.
    pub fn set_units_lost(&mut self, count: i32) {
        self.units_lost = count;
    }

    /// Get the number of buildings killed for a given player index.
    ///
    /// Rust accessor for private C++ field `m_buildingsKilled[player_index]`.
    pub fn buildings_killed(&self, player_index: usize) -> Option<i32> {
        self.buildings_killed.get(player_index).copied()
    }

    /// Borrow the full per-player buildings-killed table.
    ///
    /// Rust accessor for private C++ field `m_buildingsKilled`.
    pub fn buildings_killed_all(&self) -> &[i32; MAX_PLAYER_COUNT] {
        &self.buildings_killed
    }

    /// Set the number of buildings killed for a given player index.
    ///
    /// Returns `false` if `player_index >= MAX_PLAYER_COUNT`.
    pub fn set_buildings_killed(&mut self, player_index: usize, count: i32) -> bool {
        if let Some(slot) = self.buildings_killed.get_mut(player_index) {
            *slot = count;
            true
        } else {
            false
        }
    }

    /// Get how many of our buildings were destroyed.
    ///
    /// Rust accessor for private C++ field `m_buildingsLost`.
    pub fn buildings_lost(&self) -> i32 {
        self.buildings_lost
    }

    /// Set how many of our buildings were destroyed.
    pub fn set_buildings_lost(&mut self, count: i32) {
        self.buildings_lost = count;
    }

    // ========== Snapshot / Xfer Methods ==========

    /// Compute CRC for this `MissionStats` instance.
    ///
    /// C++ equivalent: `MissionStats::crc(Xfer *xfer)` (`MissionStats.cpp` lines 43-46).
    /// The C++ implementation is empty.
    pub fn crc(&self) -> u32 {
        0
    }

    /// Serialize mission stats using the exact C++ Xfer version-1 binary layout.
    ///
    /// C++ equivalent: `MissionStats::xfer(Xfer *xfer)` (`MissionStats.cpp` lines 53-73).
    pub fn xfer_save(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(MISSION_STATS_XFER_SIZE);

        // C++ MissionStats.cpp lines 57-59: version
        data.push(MISSION_STATS_XFER_VERSION);

        // C++ MissionStats.cpp line 62: units killed
        for &count in &self.units_killed {
            data.extend_from_slice(&count.to_le_bytes());
        }

        // C++ MissionStats.cpp line 65: units lost
        data.extend_from_slice(&self.units_lost.to_le_bytes());

        // C++ MissionStats.cpp line 68: buildings killed
        for &count in &self.buildings_killed {
            data.extend_from_slice(&count.to_le_bytes());
        }

        // C++ MissionStats.cpp line 71: buildings lost
        data.extend_from_slice(&self.buildings_lost.to_le_bytes());

        data
    }

    /// Deserialize mission stats from the exact C++ Xfer version-1 binary layout.
    ///
    /// On error, `self` is left unmodified.
    ///
    /// C++ equivalent: `MissionStats::xfer(Xfer *xfer)` (`MissionStats.cpp` lines 53-73).
    pub fn xfer_load(&mut self, data: &[u8]) -> Result<(), &'static str> {
        if data.len() < MISSION_STATS_XFER_SIZE {
            return Err("Invalid mission stats data: too short");
        }

        // C++ MissionStats.cpp lines 57-59: read and validate version
        let version = *data
            .first()
            .ok_or("Invalid mission stats data: too short")?;
        if version != MISSION_STATS_XFER_VERSION {
            return Err("Unsupported mission stats data version");
        }
        let mut offset = 1usize;

        // C++ MissionStats.cpp line 62: units killed
        let mut units_killed = [0i32; MAX_PLAYER_COUNT];
        for count in &mut units_killed {
            *count = read_i32_le(data, &mut offset)?;
        }

        // C++ MissionStats.cpp line 65: units lost
        let units_lost = read_i32_le(data, &mut offset)?;

        // C++ MissionStats.cpp line 68: buildings killed
        let mut buildings_killed = [0i32; MAX_PLAYER_COUNT];
        for count in &mut buildings_killed {
            *count = read_i32_le(data, &mut offset)?;
        }

        // C++ MissionStats.cpp line 71: buildings lost
        let buildings_lost = read_i32_le(data, &mut offset)?;

        self.units_killed = units_killed;
        self.units_lost = units_lost;
        self.buildings_killed = buildings_killed;
        self.buildings_lost = buildings_lost;

        Ok(())
    }

    /// Post-load processing.
    ///
    /// C++ equivalent: `MissionStats::loadPostProcess()` (`MissionStats.cpp` lines 78-81).
    /// The C++ implementation is empty.
    pub fn load_post_process(&mut self) {}
}

impl Default for MissionStats {
    fn default() -> Self {
        Self::new()
    }
}

fn read_i32_le(data: &[u8], offset: &mut usize) -> Result<i32, &'static str> {
    let end = offset
        .checked_add(std::mem::size_of::<i32>())
        .ok_or("Invalid mission stats data offset")?;
    let slice = data
        .get(*offset..end)
        .ok_or("Invalid mission stats data: too short")?;
    let bytes: [u8; 4] = slice
        .try_into()
        .map_err(|_| "Invalid mission stats data format")?;
    *offset = end;
    Ok(i32::from_le_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn populated_stats() -> MissionStats {
        let mut stats = MissionStats::new();
        for i in 0..MAX_PLAYER_COUNT {
            assert!(stats.set_units_killed(i, (i as i32) * 10 + 1));
            assert!(stats.set_buildings_killed(i, (i as i32) * 100 - 25));
        }
        stats.set_units_lost(42);
        stats.set_buildings_lost(-7);
        stats
    }

    #[test]
    fn defaults_and_new_are_zeroed() {
        assert_eq!(MAX_PLAYER_COUNT, 16);
        assert_eq!(MISSION_STATS_XFER_VERSION, 1);
        assert_eq!(MISSION_STATS_XFER_SIZE, 137);

        let stats = MissionStats::new();
        let default_stats = MissionStats::default();
        assert_eq!(stats, default_stats);
        assert_eq!(stats.units_killed_all(), &[0; MAX_PLAYER_COUNT]);
        assert_eq!(stats.buildings_killed_all(), &[0; MAX_PLAYER_COUNT]);
        assert_eq!(stats.units_lost(), 0);
        assert_eq!(stats.buildings_lost(), 0);
        assert_eq!(stats.crc(), 0);
    }

    #[test]
    fn counter_accessors_track_per_player_and_reject_oob() {
        let mut stats = MissionStats::new();

        for i in 0..MAX_PLAYER_COUNT {
            let unit_val = (i as i32) + 1;
            let building_val = -((i as i32) * 3 + 2);
            assert!(stats.set_units_killed(i, unit_val));
            assert!(stats.set_buildings_killed(i, building_val));
            assert_eq!(stats.units_killed(i), Some(unit_val));
            assert_eq!(stats.buildings_killed(i), Some(building_val));
        }

        stats.set_units_lost(19);
        stats.set_buildings_lost(8);
        assert_eq!(stats.units_lost(), 19);
        assert_eq!(stats.buildings_lost(), 8);

        assert!(!stats.set_units_killed(MAX_PLAYER_COUNT, 5));
        assert!(!stats.set_buildings_killed(MAX_PLAYER_COUNT, 5));
        assert_eq!(stats.units_killed(MAX_PLAYER_COUNT), None);
        assert_eq!(stats.buildings_killed(MAX_PLAYER_COUNT), None);
        assert_eq!(stats.units_killed(usize::MAX), None);
        assert_eq!(stats.buildings_killed(usize::MAX), None);
    }

    #[test]
    fn init_resets_all_fields_to_zero() {
        let mut stats = populated_stats();
        stats.init();

        assert_eq!(stats.units_killed_all(), &[0; MAX_PLAYER_COUNT]);
        assert_eq!(stats.buildings_killed_all(), &[0; MAX_PLAYER_COUNT]);
        assert_eq!(stats.units_lost(), 0);
        assert_eq!(stats.buildings_lost(), 0);
        assert_eq!(stats, MissionStats::new());
    }

    #[test]
    fn xfer_save_matches_cpp_field_order_and_bytes() {
        let stats = populated_stats();
        let saved = stats.xfer_save();
        assert_eq!(saved.len(), MISSION_STATS_XFER_SIZE);

        let mut expected = Vec::with_capacity(MISSION_STATS_XFER_SIZE);
        expected.push(1u8);
        for i in 0..MAX_PLAYER_COUNT {
            expected.extend_from_slice(&((i as i32) * 10 + 1).to_le_bytes());
        }
        expected.extend_from_slice(&42i32.to_le_bytes());
        for i in 0..MAX_PLAYER_COUNT {
            expected.extend_from_slice(&((i as i32) * 100 - 25).to_le_bytes());
        }
        expected.extend_from_slice(&(-7i32).to_le_bytes());

        assert_eq!(saved, expected);
    }

    #[test]
    fn xfer_round_trip_and_post_process_preserve_state() {
        let original = populated_stats();
        let mut bytes = original.xfer_save();

        let mut loaded = MissionStats::new();
        assert_eq!(loaded.xfer_load(&bytes), Ok(()));
        loaded.load_post_process();
        assert_eq!(loaded, original);

        // Trailing stream bytes after the 137-byte payload are ignored.
        bytes.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        let mut loaded_from_stream = MissionStats::new();
        assert_eq!(loaded_from_stream.xfer_load(&bytes), Ok(()));
        assert_eq!(loaded_from_stream, original);
    }

    #[test]
    fn xfer_load_rejects_short_or_invalid_version_without_mutating() {
        let baseline = populated_stats();

        let mut target = baseline.clone();
        assert!(target.xfer_load(&[]).is_err());
        assert_eq!(target, baseline);

        let short = vec![1u8; MISSION_STATS_XFER_SIZE - 1];
        assert!(target.xfer_load(&short).is_err());
        assert_eq!(target, baseline);

        for bad_version in [0u8, 2u8, 99u8] {
            let mut bad = baseline.xfer_save();
            bad[0] = bad_version;
            assert!(target.xfer_load(&bad).is_err());
            assert_eq!(target, baseline);
        }
    }

    #[test]
    fn instances_are_independent() {
        let mut first = MissionStats::new();
        let second = MissionStats::new();

        assert!(first.set_units_killed(3, 7));
        first.set_units_lost(4);
        assert!(first.set_buildings_killed(15, 2));
        first.set_buildings_lost(1);

        assert_eq!(second, MissionStats::new());
        assert_ne!(first, second);
    }
}
