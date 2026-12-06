//! Plain-data state and deterministic clocks for ordinary `SlowDeathBehavior`.
//!
//! C++ `SlowDeathBehavior` mixes this small object-local state with world
//! effects: FX/OCL/weapon dispatch, physics mutation, object destruction,
//! selection, and AI callbacks. This module owns only the serde-able module
//! data, clock generation, phase latches, and local timer judgment. The owning
//! Main world remains responsible for every effect dispatch and object mutation.
//!
//! Behavioral references: `SlowDeathBehavior.cpp:36-59` (constants and module
//! defaults), `:133-148` (runtime construction), `:191-311` (begin clocks),
//! `:315-355` (phase selection), `:359-453` (update judgment), and `:523-549`
//! (xfer fields).
//!
//! The `Host*` type spellings are retained only as compatibility names for the
//! existing Main API and persistence call sites. Their authoritative owner is
//! this simulation crate; no implementation in this module depends on Main.

use serde::{Deserialize, Serialize};

/// Logic FPS residual.
pub const SLOW_DEATH_LOGIC_FPS: f32 = 30.0;

/// C++ SlowDeathBehavior.cpp:36 BEGIN_MIDPOINT_RATIO.
pub const BEGIN_MIDPOINT_RATIO: f32 = 0.35;
const END_MIDPOINT_RATIO: f32 = 0.65;

/// The normal-speed C++ SlowDeath deadlines, drawn in beginSlowDeath order.
///
/// This is a transient deterministic clock plan. The owning world supplies the
/// logic-frame random draws in the exact C++ consumption order and then splits
/// the midpoint into its native Die continuation while installing the sink and
/// destruction deadlines on the per-object timer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlowDeathDeadlines {
    pub sink: u32,
    pub midpoint: u32,
    pub destruction: u32,
    /// C++ `m_acceleratedTimeScale` captured by `beginSlowDeath`.
    pub accelerated_time_scale: f32,
}

impl SlowDeathDeadlines {
    /// A script-shortened hulk uses fixed offsets and consumes no clock draws.
    ///
    /// C++ `SlowDeathBehavior.cpp:228-235`: sink at +1, midpoint at half a
    /// second plus one, destruction at one second plus one.
    pub fn scripted_hulk(frame: u32) -> Self {
        use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
        Self {
            sink: frame.wrapping_add(1),
            midpoint: frame.wrapping_add(LOGICFRAMES_PER_SECOND / 2 + 1),
            destruction: frame.wrapping_add(LOGICFRAMES_PER_SECOND + 1),
            accelerated_time_scale: 1.0,
        }
    }

    /// Draw the ordinary deadlines in C++ `beginSlowDeath` order.
    ///
    /// `SlowDeathBehavior.cpp:238-241` draws sink variance, destruction
    /// variance, and then the midpoint. The first two delays are scaled before
    /// truncation back to integer frame offsets; the midpoint bounds use the
    /// already-scaled destruction offset.
    pub fn draw(
        frame: u32,
        ini: &HostSlowDeathIni,
        accelerated_time_scale: f32,
        mut random: impl FnMut(i32, i32) -> i32,
    ) -> Self {
        let sink_unscaled = msec_to_logic_frames(ini.sink_delay_ms).wrapping_add(
            random(0, msec_to_logic_frames(ini.sink_delay_variance_ms) as i32) as u32,
        );
        let destruction_unscaled = msec_to_logic_frames(ini.destruction_delay_ms).wrapping_add(
            random(
                0,
                msec_to_logic_frames(ini.destruction_delay_variance_ms) as i32,
            ) as u32,
        );
        // C++ scales the drawn delays before converting the Real result back
        // to an UnsignedInt frame offset. The midpoint bounds then use the
        // already-scaled destruction offset.
        let sink = (accelerated_time_scale * sink_unscaled as f32) as u32;
        let destruction = (accelerated_time_scale * destruction_unscaled as f32) as u32;
        let delay = destruction as f32;
        let midpoint = random(
            (BEGIN_MIDPOINT_RATIO * delay) as i32,
            (END_MIDPOINT_RATIO * delay) as i32,
        ) as u32;
        Self {
            sink: frame.wrapping_add(sink),
            midpoint: frame.wrapping_add(midpoint),
            destruction: frame.wrapping_add(destruction),
            accelerated_time_scale,
        }
    }
}

/// Retail infantry SinkDelay 3000 ms → frames.
pub const INFANTRY_SINK_DELAY_MS: u32 = 3_000;
/// Retail infantry SinkRate 0.5 dist/sec.
pub const INFANTRY_SINK_RATE_PER_SEC: f32 = 0.5;
/// Retail infantry DestructionDelay 8000 ms.
pub const INFANTRY_DESTRUCTION_DELAY_MS: u32 = 8_000;
/// Default vehicle destruction delay residual (instant-ish but one beat).
pub const VEHICLE_DESTRUCTION_DELAY_MS: u32 = 1_000;
/// Retail AmericaInfantry SlowDeathBehavior INITIAL/FINAL peel.
pub const INFANTRY_SLOW_DEATH_FX: &str = "FX_DieByGunGeneric";

/// Authored `SlowDeathBehavior` Object INI fields (msec / dist-per-sec as written).
///
/// C++ stores duration fields as frames after `INI::parseDurationUnsignedInt`
/// (`ceil(msec * 30 / 1000)`). Conversion happens at begin time here. This is
/// the scalar/mux portion used by the owning object timer. Main's native Die
/// declaration owns the complete ordered phase effect vectors separately.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostSlowDeathIni {
    pub sink_delay_ms: u32,
    pub sink_delay_variance_ms: u32,
    /// Object INI `SinkRate` (dist/sec). C++ `parseVelocityReal` → per frame.
    pub sink_rate_per_sec: f32,
    pub destruction_delay_ms: u32,
    pub destruction_delay_variance_ms: u32,
    /// C++ default `-10` (`SlowDeathBehavior.cpp:49`).
    pub destruction_altitude: f32,
    pub fling_force: f32,
    pub fling_force_variance: f32,
    /// INI `FlingPitch` degrees (C++ `parseAngleReal`).
    pub fling_pitch_deg: f32,
    /// C++ `FX = INITIAL ...` first non-empty FXList name.
    pub fx_initial: Option<String>,
    /// C++ `FX = MIDPOINT ...` first non-empty FXList name.
    pub fx_midpoint: Option<String>,
    /// C++ `FX = FINAL ...` first non-empty FXList name.
    pub fx_final: Option<String>,
    /// C++ `Weapon = FINAL ...` fired by the final slow-death phase.
    #[serde(default)]
    pub weapon_final: Option<String>,
    /// C++ DieMuxData `DeathTypes` mask (`1 << (dt - 1)` per DieModule.cpp).
    #[serde(default = "all_death_types")]
    pub death_types: u32,
    /// C++ SlowDeathBehaviorModuleData `ProbabilityModifier` (default 10, >= 1).
    #[serde(default = "default_probability_modifier")]
    pub probability_modifier: i32,
    /// C++ DieMuxData `VeterancyLevels` mask (default all).
    #[serde(default = "all_veterancy_levels")]
    pub veterancy_levels: u32,
    /// C++ DieMuxData `ExemptStatus` bits (any set on object → not applicable).
    #[serde(default)]
    pub exempt_status: u64,
    /// C++ DieMuxData `RequiredStatus` bits (all must be set on object).
    #[serde(default)]
    pub required_status: u64,
    /// C++ `ModifierBonusPerOverkillPercent` (`INI::parsePercentToReal`, default 0).
    #[serde(default)]
    pub modifier_bonus_per_overkill_percent: f32,
}

fn all_veterancy_levels() -> u32 {
    crate::object_death::OBJECT_DEATH_VETERANCY_LEVEL_FLAGS_ALL
}

fn all_death_types() -> u32 {
    crate::damage::DEATH_TYPE_FLAGS_ALL
}

fn default_probability_modifier() -> i32 {
    10
}

impl Default for HostSlowDeathIni {
    fn default() -> Self {
        Self {
            sink_delay_ms: 0,
            sink_delay_variance_ms: 0,
            sink_rate_per_sec: 0.0,
            destruction_delay_ms: 0,
            destruction_delay_variance_ms: 0,
            destruction_altitude: -10.0,
            fling_force: 0.0,
            fling_force_variance: 0.0,
            fling_pitch_deg: 0.0,
            fx_initial: None,
            fx_midpoint: None,
            fx_final: None,
            weapon_final: None,
            death_types: all_death_types(),
            probability_modifier: default_probability_modifier(),
            veterancy_levels: all_veterancy_levels(),
            exempt_status: 0,
            required_status: 0,
            modifier_bonus_per_overkill_percent: 0.0,
        }
    }
}

impl HostSlowDeathIni {
    /// C++ DieMuxData::isDieApplicable death-type gate (DieModule.cpp).
    pub fn death_type_applies(&self, death_type: crate::damage::DeathOutcome) -> bool {
        crate::object_death::object_death_type_flag(self.death_types, death_type.ordinal())
    }

    /// C++ DieMuxData::isDieApplicable (DieModule.cpp:47-67): death type,
    /// veterancy level, ExemptStatus (any), RequiredStatus (all).
    pub fn die_applies(
        &self,
        death_type: crate::damage::DeathOutcome,
        veterancy: crate::object::VeterancyLevel,
        status_bits: u64,
    ) -> bool {
        crate::object_death::ObjectDeathDieMux {
            death_types: self.death_types,
            veterancy_levels: self.veterancy_levels,
            exempt_status: self.exempt_status,
            required_status: self.required_status,
        }
        .allows(death_type.ordinal(), veterancy, status_bits)
    }

    /// C++ SlowDeathBehavior::getProbabilityModifier (SlowDeathBehavior.cpp:158-168):
    /// `max(ProbabilityModifier + Int(overkillFraction * bonus), 1)` where
    /// overkillFraction = (actualDealt - actualClipped) / maxHealth.
    pub fn probability_modifier_for(&self, overkill_fraction: f32) -> i32 {
        let overkill_modifier =
            (overkill_fraction * self.modifier_bonus_per_overkill_percent) as i32;
        self.probability_modifier
            .wrapping_add(overkill_modifier)
            .max(1)
    }

    /// Retail AmericaInfantry* SlowDeathBehavior peel (SinkDelay 3000 / SinkRate 0.5 / DestructionDelay 8000).
    pub fn infantry_retail() -> Self {
        Self {
            sink_delay_ms: INFANTRY_SINK_DELAY_MS,
            sink_rate_per_sec: INFANTRY_SINK_RATE_PER_SEC,
            destruction_delay_ms: INFANTRY_DESTRUCTION_DELAY_MS,
            destruction_altitude: -10.0,
            fx_initial: Some(INFANTRY_SLOW_DEATH_FX.into()),
            fx_final: Some(INFANTRY_SLOW_DEATH_FX.into()),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HostSlowDeathPhase {
    #[default]
    Inactive = 0,
    WaitingToSink = 1,
    Sinking = 2,
    WaitingToDestroy = 3,
    Done = 4,
}

/// Per-object ordinary SlowDeath runtime state.
///
/// Field order is persistence-significant. Main's `ObjectBehaviorRecords`
/// writes this value positionally through serde/bincode; do not reorder,
/// remove, or change the serde attributes without a versioned save migration.
/// In particular, `accelerated_time_scale` remains skipped for the legacy
/// positional wire even though it is live C++ module state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostSlowDeathData {
    pub phase: HostSlowDeathPhase,
    pub begin_frame: u32,
    pub sink_at_frame: u32,
    pub destroy_at_frame: u32,
    /// World units per logic frame (positive magnitude; applied as -Y).
    pub sink_rate_per_frame: f32,
    /// Accumulated sink offset (negative).
    pub sink_offset: f32,
    /// C++ destructionAltitude residual (stop sinking around this altitude).
    pub destruction_altitude: f32,
    /// C++ `m_acceleratedTimeScale`. This is live module state here; the
    /// positional save wire is deliberately unchanged by this slice, so a
    /// restored wreck starts at the C++ normal-speed latch until a wire-version
    /// lane can persist the accelerated value.
    #[serde(skip, default = "normal_accelerated_time_scale")]
    pub accelerated_time_scale: f32,
    /// C++ FlingForce residual (applied once on begin as horizontal kick).
    pub fling_vx: f32,
    pub fling_vz: f32,
    pub fling_vy: f32,
    pub fling_applied: bool,
    #[serde(default)]
    pub fx_initial: Option<String>,
    #[serde(default)]
    pub fx_midpoint: Option<String>,
    #[serde(default)]
    pub fx_final: Option<String>,
    #[serde(default)]
    pub weapon_final: Option<String>,
    /// Local phase-effect names already adjudicated for the legacy fallback
    /// timer but not yet drained. Main owns the drain point and every actual
    /// FX/OCL/weapon dispatch; this vector is only persisted continuation data.
    #[serde(default)]
    pub pending_phase_fx: Vec<String>,
    #[serde(default)]
    pub midpoint_played: bool,
    #[serde(default)]
    pub initial_played: bool,
    #[serde(default)]
    pub final_played: bool,
}

fn normal_accelerated_time_scale() -> f32 {
    1.0
}

impl Default for HostSlowDeathData {
    fn default() -> Self {
        Self {
            phase: HostSlowDeathPhase::Inactive,
            begin_frame: 0,
            sink_at_frame: 0,
            destroy_at_frame: 0,
            sink_rate_per_frame: 0.0,
            sink_offset: 0.0,
            destruction_altitude: -10.0,
            accelerated_time_scale: normal_accelerated_time_scale(),
            fling_vx: 0.0,
            fling_vz: 0.0,
            fling_vy: 0.0,
            fling_applied: false,
            fx_initial: None,
            fx_midpoint: None,
            fx_final: None,
            weapon_final: None,
            pending_phase_fx: Vec::new(),
            midpoint_played: false,
            initial_played: false,
            final_played: false,
        }
    }
}

impl HostSlowDeathData {
    pub fn is_active(&self) -> bool {
        !matches!(
            self.phase,
            HostSlowDeathPhase::Inactive | HostSlowDeathPhase::Done
        )
    }

    pub fn is_done(&self) -> bool {
        self.phase == HostSlowDeathPhase::Done
    }

    /// C++ `SlowDeathBehavior::beginSlowDeath` timing from authored module data.
    pub fn from_ini(current_frame: u32, ini: &HostSlowDeathIni) -> Self {
        Self::from_ini_with_deadlines(current_frame, ini, None)
    }

    /// Install the timer from an already drawn authoritative clock plan.
    ///
    /// When no plan is supplied this is the legacy fallback path: it uses the
    /// authored mean delays without variance or LOD scaling and retains the
    /// single-effect compatibility fields. The native authored path supplies
    /// `SlowDeathDeadlines` and keeps effect vectors in Main's Die declaration.
    pub fn from_ini_with_deadlines(
        current_frame: u32,
        ini: &HostSlowDeathIni,
        authored: Option<&SlowDeathDeadlines>,
    ) -> Self {
        let (sink_at_frame, destroy_at_frame) = authored.map_or_else(
            || {
                (
                    current_frame.saturating_add(msec_to_logic_frames(ini.sink_delay_ms)),
                    current_frame
                        .saturating_add(msec_to_logic_frames(ini.destruction_delay_ms)),
                )
            },
            |deadlines| (deadlines.sink, deadlines.destruction),
        );
        let legacy_effects = authored.is_none().then_some(ini);
        let sink_rate_per_frame =
            ini.sink_rate_per_sec * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL;
        let phase = if sink_rate_per_frame > 0.0 {
            HostSlowDeathPhase::WaitingToSink
        } else {
            HostSlowDeathPhase::WaitingToDestroy
        };
        let mut s = Self {
            phase,
            begin_frame: current_frame,
            sink_at_frame,
            destroy_at_frame,
            sink_rate_per_frame,
            sink_offset: 0.0,
            destruction_altitude: ini.destruction_altitude,
            accelerated_time_scale: authored
                .map(|deadlines| deadlines.accelerated_time_scale)
                .unwrap_or_else(normal_accelerated_time_scale),
            fling_vx: 0.0,
            fling_vz: 0.0,
            fling_vy: 0.0,
            fling_applied: false,
            fx_initial: legacy_effects.and_then(|ini| ini.fx_initial.clone()),
            fx_midpoint: legacy_effects.and_then(|ini| ini.fx_midpoint.clone()),
            fx_final: legacy_effects.and_then(|ini| ini.fx_final.clone()),
            weapon_final: legacy_effects.and_then(|ini| ini.weapon_final.clone()),
            pending_phase_fx: Vec::new(),
            midpoint_played: false,
            initial_played: false,
            final_played: false,
        };
        if let Some(ini) = legacy_effects.filter(|ini| ini.fling_force > 0.0) {
            // Deterministic angle residual (object id supplied by caller via apply_fling).
            s.fling_vx = ini.fling_force * 0.15;
            s.fling_vy =
                ini.fling_force * 0.08 * (ini.fling_pitch_deg.to_radians().sin().max(0.15));
        }
        // C++ SlowDeathBehavior.cpp:308 doPhaseStuff(SDPHASE_INITIAL).
        s.queue_phase_fx_initial();
        s
    }

    /// Apply object-id-derived fling direction after `from_ini`.
    pub fn apply_fling_angle(&mut self, angle: f32) {
        if self.fling_vx == 0.0 && self.fling_vz == 0.0 {
            return;
        }
        let mag = (self.fling_vx * self.fling_vx + self.fling_vz * self.fling_vz).sqrt();
        let mag = if mag > 0.0 { mag } else { self.fling_vx.abs() };
        self.fling_vx = angle.cos() * mag;
        self.fling_vz = angle.sin() * mag;
    }

    /// Midpoint frame (C++ `BEGIN_MIDPOINT_RATIO * m_destructionFrame` residual).
    pub fn midpoint_at_frame(&self) -> u32 {
        let span = self.destroy_at_frame.saturating_sub(self.begin_frame);
        self.begin_frame
            .saturating_add((span as f32 * BEGIN_MIDPOINT_RATIO) as u32)
    }

    pub fn infantry_residual(current_frame: u32) -> Self {
        Self::from_ini(current_frame, &HostSlowDeathIni::infantry_retail())
    }

    /// Infantry with FlingForce residual (e.g. exploded death type peel).
    pub fn infantry_fling_residual(current_frame: u32, force: f32, angle: f32) -> Self {
        let mut ini = HostSlowDeathIni::infantry_retail();
        ini.fling_force = force;
        ini.fling_pitch_deg = 30.0;
        let mut s = Self::from_ini(current_frame, &ini);
        s.apply_fling_angle(angle);
        s
    }

    pub fn vehicle_residual(current_frame: u32) -> Self {
        let mut ini = HostSlowDeathIni::default();
        ini.destruction_delay_ms = VEHICLE_DESTRUCTION_DELAY_MS;
        Self::from_ini(current_frame, &ini)
    }

    /// Consume one-shot fling impulse residual.
    pub fn take_fling_impulse(&mut self) -> Option<(f32, f32, f32)> {
        if self.fling_applied {
            return None;
        }
        if self.fling_vx == 0.0 && self.fling_vz == 0.0 && self.fling_vy == 0.0 {
            self.fling_applied = true;
            return None;
        }
        self.fling_applied = true;
        Some((self.fling_vx, self.fling_vy, self.fling_vz))
    }

    /// Begin slow death. Returns false if already active/done.
    pub fn begin_infantry(&mut self, current_frame: u32) -> bool {
        if self.is_active() || self.is_done() {
            return false;
        }
        *self = Self::infantry_residual(current_frame);
        true
    }

    pub fn begin_vehicle(&mut self, current_frame: u32) -> bool {
        if self.is_active() || self.is_done() {
            return false;
        }
        *self = Self::vehicle_residual(current_frame);
        true
    }

    pub fn begin_from_ini(&mut self, current_frame: u32, ini: &HostSlowDeathIni) -> bool {
        if self.is_active() || self.is_done() {
            return false;
        }
        *self = Self::from_ini(current_frame, ini);
        true
    }

    /// C++ `doPhaseStuff` — first authored FXList for a phase (random idx fail-closed to 0).
    fn queue_fx(&mut self, name: &Option<String>) {
        if let Some(fx) = name.as_ref().filter(|s| !s.is_empty()) {
            self.pending_phase_fx.push(fx.clone());
        }
    }

    fn queue_phase_fx_initial(&mut self) {
        if self.initial_played {
            return;
        }
        self.initial_played = true;
        self.queue_fx(&self.fx_initial.clone());
    }

    /// C++ `update` midpoint + FINAL even when a dual-peel owns sink motion.
    pub fn poll_phase_fx(&mut self, current_frame: u32) {
        if self.phase == HostSlowDeathPhase::Inactive {
            return;
        }
        if !self.midpoint_played && current_frame >= self.midpoint_at_frame() {
            self.midpoint_played = true;
            self.queue_fx(&self.fx_midpoint.clone());
        }
        if !self.final_played
            && (self.phase == HostSlowDeathPhase::Done || current_frame >= self.destroy_at_frame)
        {
            self.final_played = true;
            self.queue_fx(&self.fx_final.clone());
        }
    }

    pub fn take_pending_phase_fx(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_phase_fx)
    }

    pub fn has_authored_phase_fx(&self) -> bool {
        self.fx_initial.is_some() || self.fx_midpoint.is_some() || self.fx_final.is_some()
    }

    /// Tick one frame. Returns true when object should be destroyed now.
    ///
    /// The return value is only the deterministic destruction judgment. The
    /// owning world still performs final effect dispatch and `destroyObject`.
    pub fn tick(&mut self, current_frame: u32) -> bool {
        let done = self.tick_motion(current_frame);
        self.poll_phase_fx(current_frame);
        done
    }

    pub(crate) fn tick_motion(&mut self, current_frame: u32) -> bool {
        match self.phase {
            HostSlowDeathPhase::Inactive | HostSlowDeathPhase::Done => false,
            HostSlowDeathPhase::WaitingToSink => {
                if current_frame >= self.sink_at_frame {
                    self.phase = HostSlowDeathPhase::Sinking;
                }
                if current_frame >= self.destroy_at_frame {
                    self.phase = HostSlowDeathPhase::Done;
                    true
                } else {
                    false
                }
            }
            HostSlowDeathPhase::Sinking => {
                if self.sink_rate_per_frame > 0.0 {
                    self.sink_offset -= self.sink_rate_per_frame;
                    if self.sink_offset < self.destruction_altitude {
                        self.sink_offset = self.destruction_altitude;
                    }
                }
                if current_frame >= self.destroy_at_frame {
                    self.phase = HostSlowDeathPhase::Done;
                    true
                } else {
                    false
                }
            }
            HostSlowDeathPhase::WaitingToDestroy => {
                if current_frame >= self.destroy_at_frame {
                    self.phase = HostSlowDeathPhase::Done;
                    true
                } else {
                    false
                }
            }
        }
    }
}

/// C++ `INI::parseDurationUnsignedInt` / `ConvertDurationFromMsecsToFrames`:
/// `ceil(msec * LOGICFRAMES_PER_SECOND / 1000)`.
pub fn msec_to_logic_frames(msec: u32) -> u32 {
    ((msec as f32) * SLOW_DEATH_LOGIC_FPS / 1000.0).ceil() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_defaults_match_cpp_constructor_and_die_mux_defaults() {
        let ini = HostSlowDeathIni::default();
        assert_eq!(ini.sink_delay_ms, 0);
        assert_eq!(ini.sink_delay_variance_ms, 0);
        assert_eq!(ini.sink_rate_per_sec.to_bits(), 0.0f32.to_bits());
        assert_eq!(ini.destruction_delay_ms, 0);
        assert_eq!(ini.destruction_delay_variance_ms, 0);
        assert_eq!(ini.destruction_altitude.to_bits(), (-10.0f32).to_bits());
        assert_eq!(ini.fling_force.to_bits(), 0.0f32.to_bits());
        assert_eq!(ini.fling_force_variance.to_bits(), 0.0f32.to_bits());
        assert_eq!(ini.fling_pitch_deg.to_bits(), 0.0f32.to_bits());
        assert_eq!(ini.fx_initial, None);
        assert_eq!(ini.fx_midpoint, None);
        assert_eq!(ini.fx_final, None);
        assert_eq!(ini.weapon_final, None);
        assert_eq!(ini.death_types, crate::damage::DEATH_TYPE_FLAGS_ALL);
        assert_eq!(ini.probability_modifier, 10);
        assert_eq!(
            ini.veterancy_levels,
            crate::object_death::OBJECT_DEATH_VETERANCY_LEVEL_FLAGS_ALL
        );
        assert_eq!(ini.exempt_status, 0);
        assert_eq!(ini.required_status, 0);
        assert_eq!(
            ini.modifier_bonus_per_overkill_percent.to_bits(),
            0.0f32.to_bits()
        );
    }

    #[test]
    fn runtime_default_preserves_cpp_clock_sentinels_and_host_latches() {
        let data = HostSlowDeathData::default();
        assert_eq!(data.phase, HostSlowDeathPhase::Inactive);
        assert_eq!(data.begin_frame, 0);
        assert_eq!(data.sink_at_frame, 0);
        assert_eq!(data.destroy_at_frame, 0);
        assert_eq!(data.sink_rate_per_frame.to_bits(), 0.0f32.to_bits());
        assert_eq!(data.sink_offset.to_bits(), 0.0f32.to_bits());
        assert_eq!(data.destruction_altitude.to_bits(), (-10.0f32).to_bits());
        assert_eq!(data.accelerated_time_scale.to_bits(), 1.0f32.to_bits());
        assert!(!data.fling_applied);
        assert!(!data.midpoint_played);
        assert!(!data.initial_played);
        assert!(!data.final_played);
        assert!(!data.is_active());
        assert!(!data.is_done());
    }

    #[test]
    fn duration_conversion_is_cpp_ceiling_at_logic_rate() {
        assert_eq!(msec_to_logic_frames(0), 0);
        assert_eq!(msec_to_logic_frames(1), 1);
        assert_eq!(msec_to_logic_frames(33), 1);
        assert_eq!(msec_to_logic_frames(34), 2);
        assert_eq!(msec_to_logic_frames(1_000), 30);
        assert_eq!(BEGIN_MIDPOINT_RATIO.to_bits(), 0.35f32.to_bits());
    }

    #[test]
    fn deadline_draw_consumes_rng_in_cpp_begin_order_and_scales_before_truncation() {
        let ini = HostSlowDeathIni {
            sink_delay_ms: 1_000,
            sink_delay_variance_ms: 100,
            destruction_delay_ms: 2_000,
            destruction_delay_variance_ms: 200,
            ..HostSlowDeathIni::default()
        };
        let mut calls = Vec::new();
        let mut answers = [2, 4, 17].into_iter();
        let deadlines = SlowDeathDeadlines::draw(40, &ini, 0.5, |lo, hi| {
            calls.push((lo, hi));
            answers.next().expect("exactly three clock draws")
        });

        // 1000/100 ms and 2000/200 ms are first ceiled to 30+3 and 60+6
        // frames by the INI duration conversion. The random results are then
        // scaled by LOD before truncation.
        assert_eq!(calls, [(0, 3), (0, 6), (11, 20)]);
        assert_eq!(deadlines.sink, 56); // 40 + trunc(0.5 * (30 + 2))
        assert_eq!(deadlines.destruction, 72); // 40 + trunc(0.5 * (60 + 4))
        assert_eq!(deadlines.midpoint, 57);
        assert_eq!(deadlines.accelerated_time_scale.to_bits(), 0.5f32.to_bits());
    }

    #[test]
    fn scripted_hulk_clock_is_fixed_and_consumes_no_randomness() {
        let hulk = SlowDeathDeadlines::scripted_hulk(40);
        assert_eq!(hulk.sink, 41);
        assert_eq!(hulk.midpoint, 56);
        assert_eq!(hulk.destruction, 71);
        assert_eq!(hulk.accelerated_time_scale.to_bits(), 1.0f32.to_bits());
    }

    #[test]
    fn overkill_probability_matches_cpp_integer_truncation_and_floor() {
        let ini = HostSlowDeathIni {
            probability_modifier: 10,
            modifier_bonus_per_overkill_percent: 20.0,
            ..HostSlowDeathIni::default()
        };
        assert_eq!(ini.probability_modifier_for(0.0), 10);
        assert_eq!(ini.probability_modifier_for(0.5), 20);
        assert_eq!(ini.probability_modifier_for(0.04), 10);
        let negative = HostSlowDeathIni {
            probability_modifier: 5,
            modifier_bonus_per_overkill_percent: -50.0,
            ..HostSlowDeathIni::default()
        };
        assert_eq!(negative.probability_modifier_for(1.0), 1);
    }

    #[test]
    fn infantry_timer_queues_phase_effects_but_destruction_remains_a_caller_decision() {
        let mut death = HostSlowDeathData::infantry_residual(0);
        assert_eq!(death.phase, HostSlowDeathPhase::WaitingToSink);
        assert_eq!(death.take_pending_phase_fx(), vec![INFANTRY_SLOW_DEATH_FX]);
        assert!(!death.tick(50));
        assert_eq!(death.phase, HostSlowDeathPhase::WaitingToSink);
        assert!(!death.tick(90));
        assert_eq!(death.phase, HostSlowDeathPhase::Sinking);

        let mut destroy_frame = None;
        for frame in 91..300 {
            if death.tick(frame) {
                destroy_frame = Some(frame);
                break;
            }
        }
        assert_eq!(destroy_frame, Some(240));
        assert_eq!(death.phase, HostSlowDeathPhase::Done);
        assert!(death.sink_offset <= 0.0);
        assert_eq!(death.take_pending_phase_fx(), vec![INFANTRY_SLOW_DEATH_FX]);
    }

    #[test]
    fn module_data_bincode_round_trip_preserves_authored_scalars_and_mux() {
        let ini = HostSlowDeathIni {
            sink_delay_ms: 1_234,
            sink_delay_variance_ms: 45,
            sink_rate_per_sec: f32::from_bits(0x807f_0001),
            destruction_delay_ms: 6_789,
            destruction_delay_variance_ms: 12,
            destruction_altitude: -8.25,
            fling_force: 12.5,
            fling_force_variance: 0.25,
            fling_pitch_deg: 30.0,
            fx_initial: Some("FX_Initial".into()),
            fx_midpoint: Some("FX_Midpoint".into()),
            fx_final: Some("FX_Final".into()),
            weapon_final: Some("DeathWeapon".into()),
            death_types: 0x8000_0001,
            probability_modifier: 7,
            veterancy_levels: 0b1011,
            exempt_status: 1 << 17,
            required_status: (1 << 3) | (1 << 4),
            modifier_bonus_per_overkill_percent: 20.0,
        };
        let bytes = bincode_legacy::serialize(&ini).expect("serialize module data");
        let decoded: HostSlowDeathIni =
            bincode_legacy::deserialize(&bytes).expect("deserialize module data");
        assert_eq!(decoded, ini);
        assert_eq!(decoded.sink_rate_per_sec.to_bits(), 0x807f_0001);
        assert_eq!(decoded.destruction_altitude.to_bits(), (-8.25f32).to_bits());
    }

    #[test]
    fn bincode_round_trip_preserves_fields_and_legacy_accelerated_time_skip() {
        let mut data = HostSlowDeathData {
            phase: HostSlowDeathPhase::Sinking,
            begin_frame: 7,
            sink_at_frame: 11,
            destroy_at_frame: 91,
            sink_rate_per_frame: f32::from_bits(0x3d00_0001),
            sink_offset: -2.5,
            destruction_altitude: -8.0,
            accelerated_time_scale: 0.5,
            fling_vx: 1.0,
            fling_vz: -0.0,
            fling_vy: 2.0,
            fling_applied: true,
            fx_initial: Some("FX_Initial".into()),
            fx_midpoint: Some("FX_Midpoint".into()),
            fx_final: Some("FX_Final".into()),
            weapon_final: Some("DeathWeapon".into()),
            pending_phase_fx: vec!["FX_Queued".into()],
            midpoint_played: true,
            initial_played: true,
            final_played: false,
        };
        let bytes = bincode_legacy::serialize(&data).expect("serialize slow death");
        let decoded: HostSlowDeathData =
            bincode_legacy::deserialize(&bytes).expect("deserialize slow death");

        assert_eq!(decoded.phase, data.phase);
        assert_eq!(decoded.begin_frame, data.begin_frame);
        assert_eq!(decoded.sink_at_frame, data.sink_at_frame);
        assert_eq!(decoded.destroy_at_frame, data.destroy_at_frame);
        assert_eq!(
            decoded.sink_rate_per_frame.to_bits(),
            data.sink_rate_per_frame.to_bits()
        );
        assert_eq!(decoded.sink_offset.to_bits(), data.sink_offset.to_bits());
        assert_eq!(
            decoded.destruction_altitude.to_bits(),
            data.destruction_altitude.to_bits()
        );
        assert_eq!(decoded.accelerated_time_scale.to_bits(), 1.0f32.to_bits());
        assert_eq!(decoded.fling_vx.to_bits(), data.fling_vx.to_bits());
        assert_eq!(decoded.fling_vz.to_bits(), data.fling_vz.to_bits());
        assert_eq!(decoded.fling_vy.to_bits(), data.fling_vy.to_bits());
        assert_eq!(decoded.fling_applied, data.fling_applied);
        assert_eq!(decoded.fx_initial, data.fx_initial);
        assert_eq!(decoded.fx_midpoint, data.fx_midpoint);
        assert_eq!(decoded.fx_final, data.fx_final);
        assert_eq!(decoded.weapon_final, data.weapon_final);
        assert_eq!(decoded.pending_phase_fx, data.pending_phase_fx);
        assert_eq!(decoded.midpoint_played, data.midpoint_played);
        assert_eq!(decoded.initial_played, data.initial_played);
        assert_eq!(decoded.final_played, data.final_played);

        fn push_u32(out: &mut Vec<u8>, value: u32) {
            out.extend_from_slice(&value.to_le_bytes());
        }
        fn push_f32(out: &mut Vec<u8>, value: f32) {
            out.extend_from_slice(&value.to_le_bytes());
        }
        fn push_str(out: &mut Vec<u8>, value: &str) {
            out.extend_from_slice(&(value.len() as u64).to_le_bytes());
            out.extend_from_slice(value.as_bytes());
        }
        fn push_opt_str(out: &mut Vec<u8>, value: Option<&str>) {
            match value {
                Some(value) => {
                    out.push(1);
                    push_str(out, value);
                }
                None => out.push(0),
            }
        }

        // Pin the legacy positional row independently of the Rust type:
        // enum index, frames, motion scalars, fling vector/latch, phase
        // strings, pending vector, then the three phase latches. The live
        // accelerated-time scalar is intentionally absent between altitude and
        // fling_vx because the pre-migration production wire skips it.
        let mut expected = Vec::new();
        push_u32(&mut expected, 2); // HostSlowDeathPhase::Sinking serde index
        push_u32(&mut expected, 7);
        push_u32(&mut expected, 11);
        push_u32(&mut expected, 91);
        push_f32(&mut expected, f32::from_bits(0x3d00_0001));
        push_f32(&mut expected, -2.5);
        push_f32(&mut expected, -8.0);
        push_f32(&mut expected, 1.0);
        push_f32(&mut expected, -0.0);
        push_f32(&mut expected, 2.0);
        expected.push(1); // fling_applied
        push_opt_str(&mut expected, Some("FX_Initial"));
        push_opt_str(&mut expected, Some("FX_Midpoint"));
        push_opt_str(&mut expected, Some("FX_Final"));
        push_opt_str(&mut expected, Some("DeathWeapon"));
        expected.extend_from_slice(&1u64.to_le_bytes()); // pending_phase_fx len
        push_str(&mut expected, "FX_Queued");
        expected.extend_from_slice(&[1, 1, 0]); // midpoint/initial/final latches
        assert_eq!(bytes, expected, "legacy positional SlowDeath wire row changed");

        // A live accelerated clock and the normal-speed restored clock occupy
        // the same legacy wire row: the accelerated scalar is intentionally
        // absent from production persistence until a versioned lane is added.
        data.accelerated_time_scale = 1.0;
        assert_eq!(
            bincode_legacy::serialize(&data).expect("serialize normal-speed slow death"),
            bytes
        );
    }
}
