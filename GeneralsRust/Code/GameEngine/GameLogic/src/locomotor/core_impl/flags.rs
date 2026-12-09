impl Locomotor {
    // ========================================================================
    // SNAPSHOTABLE (Xfer / CRC / LoadPostProcess)
    // Matches C++ Locomotor.cpp:712-758
    // ========================================================================

    /// CRC — checksum for save game validation.
    /// Matches C++ Locomotor::crc (Locomotor.cpp:712-715)

    /// Xfer — serialize/deserialize locomotor state for save/load.
    /// Matches C++ Locomotor::xfer (Locomotor.cpp:722-750)
    /// Version 2 adds donutTimer.

    /// Load post-process — no-op, matches C++ Locomotor::loadPostProcess (Locomotor.cpp:755-758)
    pub fn loco_load_post_process(&mut self) -> Result<(), String> {
        // C++ implementation is empty
        Ok(())
    }

    // Flag helpers
    fn set_flag(&mut self, flag: u32, value: bool) {
        if value {
            self.flags |= flag;
        } else {
            self.flags &= !flag;
        }
    }

    fn get_flag(&self, flag: u32) -> bool {
        (self.flags & flag) != 0
    }

    pub fn is_braking(&self) -> bool {
        self.get_flag(FLAG_IS_BRAKING)
    }

    pub fn is_moving_backwards(&self) -> bool {
        self.get_flag(FLAG_MOVING_BACKWARDS)
    }

    pub fn is_climbing(&self) -> bool {
        self.get_flag(FLAG_CLIMBING)
    }

    pub fn is_offset_increasing(&self) -> bool {
        self.get_flag(FLAG_OFFSET_INCREASING)
    }

    // Setters
    pub fn set_max_speed(&mut self, speed: Real) {
        self.max_speed = speed;
    }

    pub fn set_max_turn_rate(&mut self, rate: Real) {
        self.max_turn_rate = rate;
    }

    pub fn set_max_acceleration(&mut self, accel: Real) {
        self.max_accel = accel;
    }

    pub fn set_max_lift(&mut self, lift: Real) {
        self.max_lift = lift;
    }

    pub fn set_preferred_height(&mut self, height: Real) {
        self.preferred_height = height;
    }

    pub fn set_close_enough_dist(&mut self, dist: Real) {
        self.close_enough_dist = dist;
    }

    pub fn get_close_enough_dist(&self) -> Real {
        self.close_enough_dist
    }

    pub fn set_precise_z_pos(&mut self, enable: bool) {
        if enable {
            self.flags |= FLAG_PRECISE_Z_POS;
        } else {
            self.flags &= !FLAG_PRECISE_Z_POS;
        }
    }

    pub fn set_no_slow_down(&mut self, enable: bool) {
        if enable {
            self.flags |= FLAG_NO_SLOW_DOWN;
        } else {
            self.flags &= !FLAG_NO_SLOW_DOWN;
        }
    }

    pub fn set_allow_invalid_position(&mut self, enable: bool) {
        if enable {
            self.flags |= FLAG_ALLOW_INVALID_POS;
        } else {
            self.flags &= !FLAG_ALLOW_INVALID_POS;
        }
    }

    pub fn is_allowing_invalid_positions(&self) -> bool {
        (self.flags & FLAG_ALLOW_INVALID_POS) != 0
    }

    pub fn set_ultra_accurate(&mut self, enable: bool) {
        if enable {
            self.flags |= FLAG_ULTRA_ACCURATE;
        } else {
            self.flags &= !FLAG_ULTRA_ACCURATE;
        }
    }

    // Getters for flags
    pub fn uses_precise_z_pos(&self) -> bool {
        (self.flags & FLAG_PRECISE_Z_POS) != 0
    }

    pub fn no_slow_down_approaching_dest(&self) -> bool {
        (self.flags & FLAG_NO_SLOW_DOWN) != 0
    }

    pub fn allows_invalid_position(&self) -> bool {
        (self.flags & FLAG_ALLOW_INVALID_POS) != 0
    }

    pub fn is_ultra_accurate(&self) -> bool {
        (self.flags & FLAG_ULTRA_ACCURATE) != 0
    }
}
