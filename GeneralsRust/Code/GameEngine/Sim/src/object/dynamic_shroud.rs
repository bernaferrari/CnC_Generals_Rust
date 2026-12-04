//! Dynamic shroud-clearing range update decisions.
//!
//! This is the simulation-owned core of C++
//! `Object/Update/DynamicShroudClearingRangeUpdate.cpp`: constructor deadline
//! arithmetic, the countdown state machine, range mutation cadence, grid-decal
//! planar arithmetic, and the module's xfer field order. Object mutation,
//! terrain/partition maintenance, player colors, and concrete radius-decal
//! handles remain host effects.

use game_engine::common::system::Xfer;

/// C++ `GRID_FX_DECAL_COUNT`.
pub const GRID_FX_DECAL_COUNT: usize = 30;
/// C++ grid snapping modulus used by `animateGridDecals`.
pub const GRID_FX_DECAL_SPACING: i32 = 23;

/// C++ `DSCRU_STATE` ordinal order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DynamicShroudState {
    NotStartedYet,
    Growing,
    Sustaining,
    Shrinking,
    DoneForever,
    Sleeping,
}

/// Authored module timing in logic frames. INI parsing/conversion remains in
/// the host module-data layer; this configuration is already frame-based.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicShroudConfig {
    pub shrink_delay: u32,
    pub shrink_time: u32,
    pub grow_delay: u32,
    pub grow_time: u32,
    pub final_vision: f32,
    pub change_interval: u32,
    pub grow_interval: u32,
}

impl Default for DynamicShroudState {
    fn default() -> Self {
        Self::NotStartedYet
    }
}

impl DynamicShroudConfig {
    fn grow_frames(self) -> f32 {
        self.grow_time.max(1) as f32
    }

    fn shrink_frames(self) -> f32 {
        self.shrink_time.max(1) as f32
    }
}

/// Grid-decal animation inputs captured at the exact C++ call point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicShroudGridFrame {
    /// `m_currentClearingRange + ((m_totalFrames - m_stateCountdown) * 2)`.
    pub radius: f32,
    /// `1.0 - m_currentClearingRange / m_nativeClearingRange`.
    pub opacity: f32,
}

/// Effects produced by one C++ update. The host executes these against the
/// concrete object and draw/decal services in the same order it received them.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DynamicShroudUpdateEffects {
    pub create_grid_decals: bool,
    pub animate_grid_decals: Option<DynamicShroudGridFrame>,
    pub kill_grid_decals: bool,
    pub apply_clearing_range: Option<f32>,
}

/// Mutable runtime state serialized by C++ `DynamicShroudClearingRangeUpdate`.
///
/// `state` itself is deliberately outside the wire fields, matching C++; it is
/// reclassified from the serialized countdown/deadlines on the next update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicShroudRuntime {
    pub state: DynamicShroudState,
    pub state_countdown: i32,
    pub total_frames: i32,
    pub grow_start_deadline: u32,
    pub sustain_deadline: u32,
    pub shrink_start_deadline: u32,
    pub done_forever_frame: u32,
    pub change_interval_countdown: u32,
    pub decals_created: bool,
    pub vision_change_per_interval: f32,
    pub native_clearing_range: f32,
    pub current_clearing_range: f32,
}

impl DynamicShroudRuntime {
    /// C++ constructor timeline arithmetic. Unsigned deadline subtraction is
    /// wrapping because the original uses `UnsignedInt` even for inconsistent
    /// authored timing combinations.
    pub fn new(
        config: DynamicShroudConfig,
        current_frame: u32,
        native_clearing_range: f32,
    ) -> Self {
        let total_unsigned = config.shrink_delay.wrapping_add(config.shrink_time);
        let state_countdown = total_unsigned as i32;
        let total_frames = state_countdown.max(1);
        let shrink_start_deadline = total_unsigned.wrapping_sub(config.shrink_delay);
        let grow_start_deadline = total_unsigned.wrapping_sub(config.grow_delay);
        let sustain_deadline = grow_start_deadline.wrapping_sub(config.grow_time);
        Self {
            state: DynamicShroudState::NotStartedYet,
            state_countdown,
            total_frames,
            grow_start_deadline,
            sustain_deadline,
            shrink_start_deadline,
            done_forever_frame: current_frame.wrapping_add(total_unsigned),
            change_interval_countdown: 0,
            decals_created: false,
            vision_change_per_interval: 0.0,
            native_clearing_range,
            current_clearing_range: 0.0,
        }
    }

    /// Grid animation inputs at the exact pre-mutation C++ call point.
    pub fn grid_frame(&self) -> DynamicShroudGridFrame {
        DynamicShroudGridFrame {
            radius: self.current_clearing_range
                + ((self.total_frames - self.state_countdown) as f32 * 2.0),
            opacity: 1.0 - (self.current_clearing_range / self.native_clearing_range),
        }
    }

    /// C++ `DynamicShroudClearingRangeUpdate::update`. The returned effects are
    /// in original execution order: first-update decal creation, state-branch
    /// animation/kill/range mutation, countdowns, then object range application.
    pub fn update(
        &mut self,
        config: DynamicShroudConfig,
        current_frame: u32,
    ) -> DynamicShroudUpdateEffects {
        if self.state == DynamicShroudState::Sleeping {
            return DynamicShroudUpdateEffects::default();
        }

        let mut effects = DynamicShroudUpdateEffects::default();
        if !self.decals_created {
            self.decals_created = true;
            effects.create_grid_decals = true;
        }

        if self.state_countdown <= 0 || current_frame > self.done_forever_frame {
            self.state = DynamicShroudState::DoneForever;
        } else if self.state_countdown <= self.shrink_start_deadline as i32 {
            self.state = DynamicShroudState::Shrinking;
        } else if self.state_countdown <= self.sustain_deadline as i32 {
            self.state = DynamicShroudState::Sustaining;
        } else if self.state_countdown <= self.grow_start_deadline as i32 {
            self.state = DynamicShroudState::Growing;
        }

        match self.state {
            DynamicShroudState::NotStartedYet => {
                effects.animate_grid_decals = Some(self.grid_frame());
            }
            DynamicShroudState::Growing => {
                // C++ animates with the pre-increment range/countdown.
                effects.animate_grid_decals = Some(self.grid_frame());
                self.current_clearing_range += self.native_clearing_range / config.grow_frames();
                if self.current_clearing_range >= self.native_clearing_range {
                    self.state = DynamicShroudState::Sustaining;
                }
            }
            DynamicShroudState::Sustaining => {
                self.current_clearing_range = self.native_clearing_range;
                effects.kill_grid_decals = true;
            }
            DynamicShroudState::Shrinking => {
                self.current_clearing_range -=
                    (self.native_clearing_range - config.final_vision) / config.shrink_frames();
            }
            DynamicShroudState::DoneForever => {
                effects.kill_grid_decals = true;
                self.current_clearing_range = config.final_vision;
            }
            DynamicShroudState::Sleeping => {}
        }

        if self.state_countdown > 0 {
            self.state_countdown -= 1;
        }

        if self.change_interval_countdown > 0 {
            self.change_interval_countdown -= 1;
        } else {
            self.change_interval_countdown = if self.state == DynamicShroudState::Growing {
                config.grow_interval
            } else {
                config.change_interval
            };
            effects.apply_clearing_range = Some(self.current_clearing_range);
            if self.state == DynamicShroudState::DoneForever {
                self.state = DynamicShroudState::Sleeping;
            }
        }

        effects
    }

    /// Xfer fields in the exact C++ order after the base UpdateModule fields.
    /// Versioning remains with the module adapter because the base class owns
    /// the leading version token.
    pub fn xfer_fields(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        xfer.xfer_i32(&mut self.state_countdown)
            .map_err(|e| e.to_string())?;
        xfer.xfer_i32(&mut self.total_frames)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.grow_start_deadline)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.sustain_deadline)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.shrink_start_deadline)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.done_forever_frame)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.change_interval_countdown)
            .map_err(|e| e.to_string())?;
        xfer.xfer_bool(&mut self.decals_created)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut self.vision_change_per_interval)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut self.native_clearing_range)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut self.current_clearing_range)
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// C++ `animateGridDecals` planar positions in decal order. `center_x` and
/// `center_y` are the caller's original ground-plane coordinates; the function
/// deliberately does not impose the host's vertical axis convention.
pub fn grid_decal_planar_positions(
    center_x: f32,
    center_y: f32,
    radius: f32,
) -> impl ExactSizeIterator<Item = (f32, f32)> {
    let angle_increment = std::f32::consts::TAU / GRID_FX_DECAL_COUNT as f32;
    let mut angle = 0.0_f32;
    (0..GRID_FX_DECAL_COUNT).map(move |_| {
        let x = center_x + angle.sin() * radius;
        let y = center_y + angle.cos() * radius;
        angle += angle_increment;
        (
            x - (x as i32 % GRID_FX_DECAL_SPACING) as f32,
            y - (y as i32 % GRID_FX_DECAL_SPACING) as f32,
        )
    })
}

/// Deterministic replay result for host residuals that persist activation
/// frames rather than duplicating the module runtime in their save format.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicShroudReplay {
    pub runtime: DynamicShroudRuntime,
    /// Effects produced by the most recent replayed update.
    pub last_effects: DynamicShroudUpdateEffects,
    /// Last range actually applied to the object through the C++ interval gate.
    pub applied_range: f32,
}

/// Replay the deterministic per-frame module update. The replay starts at
/// logic frame zero with a zero applied range; callers pass the number of
/// module updates elapsed since construction.
pub fn replay_after_updates(
    config: DynamicShroudConfig,
    native_clearing_range: f32,
    updates: u32,
) -> DynamicShroudReplay {
    let mut runtime = DynamicShroudRuntime::new(config, 0, native_clearing_range);
    let mut applied_range = 0.0;
    let mut last_effects = DynamicShroudUpdateEffects::default();
    for frame in 0..updates {
        last_effects = runtime.update(config, frame);
        if let Some(range) = last_effects.apply_clearing_range {
            applied_range = range;
        }
    }
    DynamicShroudReplay {
        runtime,
        last_effects,
        applied_range,
    }
}

/// Replay the deterministic per-frame module update and return the last range
/// actually applied to the object. This is used by host residuals that retain
/// only activation-frame bookkeeping; because the countdown is deterministic
/// and frame-based, replay preserves the same wire format instead of adding a
/// duplicate runtime-state serialization channel.
pub fn applied_range_after_updates(
    config: DynamicShroudConfig,
    native_clearing_range: f32,
    updates: u32,
) -> f32 {
    replay_after_updates(config, native_clearing_range, updates).applied_range
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spy_satellite_config() -> DynamicShroudConfig {
        DynamicShroudConfig {
            shrink_delay: 300,
            shrink_time: 150,
            grow_delay: 0,
            grow_time: 30,
            final_vision: 0.0,
            change_interval: 3,
            grow_interval: 1,
        }
    }

    #[test]
    fn constructor_matches_cpp_deadline_arithmetic() {
        let runtime = DynamicShroudRuntime::new(spy_satellite_config(), 17, 300.0);
        assert_eq!(runtime.state, DynamicShroudState::NotStartedYet);
        assert_eq!(runtime.state_countdown, 450);
        assert_eq!(runtime.total_frames, 450);
        assert_eq!(runtime.grow_start_deadline, 450);
        assert_eq!(runtime.sustain_deadline, 420);
        assert_eq!(runtime.shrink_start_deadline, 150);
        assert_eq!(runtime.done_forever_frame, 467);
        assert_eq!(runtime.current_clearing_range, 0.0);
        assert_eq!(runtime.native_clearing_range, 300.0);
    }

    #[test]
    fn first_update_grows_before_countdown_and_applies_immediately() {
        let config = spy_satellite_config();
        let mut runtime = DynamicShroudRuntime::new(config, 0, 300.0);
        let effects = runtime.update(config, 0);
        assert!(effects.create_grid_decals);
        let grid = effects.animate_grid_decals.expect("growing animates");
        assert_eq!(grid.radius, 0.0);
        assert_eq!(grid.opacity, 1.0);
        assert_eq!(effects.apply_clearing_range, Some(10.0));
        assert_eq!(runtime.state_countdown, 449);
        assert_eq!(runtime.change_interval_countdown, 1);
    }

    #[test]
    fn grow_interval_cadence_holds_range_between_updates() {
        let config = spy_satellite_config();
        assert_eq!(applied_range_after_updates(config, 300.0, 0), 0.0);
        assert_eq!(applied_range_after_updates(config, 300.0, 1), 10.0);
        assert_eq!(applied_range_after_updates(config, 300.0, 2), 10.0);
        assert_eq!(applied_range_after_updates(config, 300.0, 3), 30.0);
        assert_eq!(applied_range_after_updates(config, 300.0, 30), 290.0);
        assert_eq!(applied_range_after_updates(config, 300.0, 31), 300.0);
    }

    #[test]
    fn radar_zero_grow_reaches_full_range_on_first_update_then_shrinks() {
        let config = DynamicShroudConfig {
            shrink_delay: 225,
            shrink_time: 75,
            grow_delay: 0,
            grow_time: 0,
            final_vision: 0.0,
            change_interval: 2,
            grow_interval: 0,
        };
        assert_eq!(applied_range_after_updates(config, 150.0, 1), 150.0);
        assert_eq!(applied_range_after_updates(config, 150.0, 225), 150.0);
        let shrink = applied_range_after_updates(config, 150.0, 226);
        assert!(shrink < 150.0 && shrink > 140.0, "shrink started: {shrink}");
        assert_eq!(applied_range_after_updates(config, 150.0, 301), 0.0);
    }

    #[test]
    fn grid_positions_snap_like_cpp_integer_remainder() {
        let (x, y) = grid_decal_planar_positions(100.0, 200.0, 0.0).next().unwrap();
        assert_eq!(x, 92.0);
        assert_eq!(y, 184.0);
        let (x2, y2) = grid_decal_planar_positions(100.0, 200.0, 10.0).next().unwrap();
        assert_eq!(x2, 92.0);
        assert_eq!(y2, 207.0);
    }

    #[test]
    fn sleeping_update_produces_no_effects() {
        let config = DynamicShroudConfig {
            shrink_delay: 0,
            shrink_time: 0,
            grow_delay: 0,
            grow_time: 0,
            final_vision: 7.0,
            change_interval: 0,
            grow_interval: 0,
        };
        let mut runtime = DynamicShroudRuntime::new(config, 0, 10.0);
        let first = runtime.update(config, 0);
        assert_eq!(first.apply_clearing_range, Some(7.0));
        assert_eq!(runtime.state, DynamicShroudState::Sleeping);
        assert_eq!(
            runtime.update(config, 1),
            DynamicShroudUpdateEffects::default()
        );
    }
}
