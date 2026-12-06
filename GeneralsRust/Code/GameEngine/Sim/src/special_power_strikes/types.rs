//! Shared special-power strike clock helpers and common imports.
pub(crate) use crate::command::SpecialPowerType;
pub(crate) use crate::damage::DeathOutcome as HostDeathType;
pub(crate) use generals_game_domain::{ObjectId, Team};
pub(crate) use glam::Vec3;
pub(crate) use serde::{Deserialize, Serialize};
pub(crate) use std::collections::HashMap;

/// Owned index-seeded stream using the same backend as Common's live streams.
///
/// Exact behavioral copy of Main's `host_rng_residual::HostRandomState`
/// (C++ `RandomValue.cpp` add-with-carry generator via Common): seeded scatter
/// draws stay stable across repeated planner re-queries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct HostRandomState {
    state: game_engine::common::random_value::RandomState,
}

impl HostRandomState {
    pub(crate) fn seeded(seed_value: u32) -> Self {
        let mut state = Self::default();
        state.state.seed_random(seed_value);
        state
    }

    pub(crate) fn next_u32(&mut self) -> u32 {
        self.state.next_u32()
    }

    /// C++ `GetGameLogicRandomValue` integer range (inclusive).
    pub(crate) fn next_int(&mut self, lo: i32, hi: i32) -> i32 {
        let delta = (hi.wrapping_sub(lo).wrapping_add(1)) as u32;
        if delta == 0 {
            return hi;
        }
        let random_val = self.next_u32();
        ((random_val % delta) as i32).wrapping_add(lo)
    }

    /// C++ `GetGameLogicRandomValueReal`.
    pub(crate) fn next_real(&mut self, lo: f32, hi: f32) -> f32 {
        const MULT_FACTOR: f32 = 1.0 / 4_294_967_295.0;
        let delta = hi - lo;
        if delta <= 0.0 {
            return hi;
        }
        let random_val = self.next_u32();
        (random_val as f32 * MULT_FACTOR) * delta + lo
    }
}

/// Logic frames per second (host fixed step).
pub const SP_LOGIC_FPS: f32 = 30.0;

/// C++ `ConvertDurationFromMsecsToFrames` residual (logic clock @ 30 FPS).
///
/// `ceil(msec * LOGICFRAMES_PER_SECOND / 1000)`. Used by LifetimeUpdate /
/// parseDurationUnsignedInt residual. Integer form: `(msec * 30 + 999) / 1000`.
#[inline]
pub fn duration_ms_to_logic_frames(msec: u32) -> u32 {
    if msec == 0 {
        return 0;
    }
    ((msec as u64 * 30 + 999) / 1000) as u32
}

/// Fixed LifetimeUpdate residual frames when MinLifetime == MaxLifetime (msec).
///
/// Host residual: deterministic die delay = parseDuration frames (ceil).
/// Fail-closed: not full GameLogicRandomValue range when min≠max.
#[inline]
pub fn lifetime_update_fixed_frames(min_ms: u32, max_ms: u32) -> u32 {
    let lo = min_ms.min(max_ms);
    let hi = min_ms.max(max_ms);
    // Equal min/max → fixed lifetime frames (PointDefense 95/95 → 3).
    let frames = duration_ms_to_logic_frames(if lo == hi { lo } else { lo });
    frames.max(1)
}

pub fn horizontal_distance(a: Vec3, b: Vec3) -> f32 {
    let dx = a.x - b.x;
    let dz = a.z - b.z;
    (dx * dx + dz * dz).sqrt()
}
