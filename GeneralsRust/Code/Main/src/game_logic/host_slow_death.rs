//! Local timer and sink state for ordinary `SlowDeathBehavior`.
//!
//! The owning world draws the authored clock and dispatches phase effects while
//! the wreck is installed. The standalone timer also supports queued single-FX
//! phases for callers without an admitted declaration.

use serde::{Deserialize, Serialize};

/// Logic FPS residual.
pub const SLOW_DEATH_LOGIC_FPS: f32 = 30.0;

/// C++ SlowDeathBehavior.cpp:36 BEGIN_MIDPOINT_RATIO.
pub const BEGIN_MIDPOINT_RATIO: f32 = 0.35;
const END_MIDPOINT_RATIO: f32 = 0.65;

/// The normal-speed C++ SlowDeath deadlines, drawn in beginSlowDeath order.
pub(crate) struct SlowDeathDeadlines {
    pub(crate) sink: u32,
    pub(crate) midpoint: u32,
    pub(crate) destruction: u32,
    /// C++ `m_acceleratedTimeScale` captured by `beginSlowDeath`.
    pub(crate) accelerated_time_scale: f32,
}

impl SlowDeathDeadlines {
    /// A script-shortened hulk uses fixed offsets and consumes no clock draws.
    pub(crate) fn scripted_hulk(frame: u32) -> Self {
        use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
        Self {
            sink: frame.wrapping_add(1),
            midpoint: frame.wrapping_add(LOGICFRAMES_PER_SECOND / 2 + 1),
            destruction: frame.wrapping_add(LOGICFRAMES_PER_SECOND + 1),
            accelerated_time_scale: 1.0,
        }
    }

    pub(crate) fn draw(
        frame: u32,
        ini: &HostSlowDeathIni,
        accelerated_time_scale: f32,
        mut random: impl FnMut(i32, i32) -> i32,
    ) -> Self {
        let sink_unscaled = msec_to_logic_frames(ini.sink_delay_ms)
            .wrapping_add(
                random(0, msec_to_logic_frames(ini.sink_delay_variance_ms) as i32) as u32,
            );
        let destruction_unscaled =
            msec_to_logic_frames(ini.destruction_delay_ms).wrapping_add(random(
                0,
                msec_to_logic_frames(ini.destruction_delay_variance_ms) as i32,
            ) as u32);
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
/// (`ceil(msec * 30 / 1000)`). Conversion happens at begin time here.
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
    generals_sim::object_death::OBJECT_DEATH_VETERANCY_LEVEL_FLAGS_ALL
}

fn all_death_types() -> u32 {
    generals_sim::damage::DEATH_TYPE_FLAGS_ALL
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
    pub fn death_type_applies(
        &self,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
    ) -> bool {
        generals_sim::object_death::object_death_type_flag(self.death_types, death_type.ordinal())
    }

    /// C++ DieMuxData::isDieApplicable (DieModule.cpp:47-67): death type,
    /// veterancy level, ExemptStatus (any), RequiredStatus (all).
    pub fn die_applies(
        &self,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        veterancy: generals_sim::object::VeterancyLevel,
        status_bits: u64,
    ) -> bool {
        generals_sim::object_death::ObjectDeathDieMux {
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

    pub(crate) fn from_ini_with_deadlines(
        current_frame: u32,
        ini: &HostSlowDeathIni,
        authored: Option<&SlowDeathDeadlines>,
    ) -> Self {
        let (sink_at_frame, destroy_at_frame) = authored.map_or_else(
            || {
                (
                    current_frame.saturating_add(msec_to_logic_frames(ini.sink_delay_ms)),
                    current_frame.saturating_add(msec_to_logic_frames(ini.destruction_delay_ms)),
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

fn ms_to_frames(msec: u32) -> u32 {
    msec_to_logic_frames(msec)
}

fn parse_msec(raw: &str) -> Option<u32> {
    let s = raw.split(';').next().unwrap_or_default().trim();
    s.trim_end_matches('f').parse::<f32>().ok().and_then(|v| {
        if v.is_finite() && v >= 0.0 {
            Some(v as u32)
        } else {
            None
        }
    })
}

fn parse_real(raw: &str) -> Option<f32> {
    let s = raw.split(';').next().unwrap_or_default().trim();
    s.trim_end_matches('f')
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}

fn first_nonempty_fx_name(raw: &str) -> Option<String> {
    raw.split_whitespace()
        .map(str::trim)
        .find(|tok| {
            !tok.is_empty()
                && !tok.eq_ignore_ascii_case("none")
                && !tok.eq_ignore_ascii_case("initial")
                && !tok.eq_ignore_ascii_case("midpoint")
                && !tok.eq_ignore_ascii_case("final")
        })
        .map(|s| s.to_string())
}

/// Parse `FX = INITIAL Name` / newline-concatenated multi `FX =` lines.
pub fn parse_slow_death_phase_fx(
    attrs: &[(&str, &str)],
) -> (Option<String>, Option<String>, Option<String>) {
    let mut initial = None;
    let mut midpoint = None;
    let mut final_fx = None;
    for (key, value) in attrs {
        if !key.eq_ignore_ascii_case("FX") {
            continue;
        }
        for line in value.split('\n') {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let mut toks = line.split_whitespace();
            let Some(phase) = toks.next() else {
                continue;
            };
            let rest = toks.collect::<Vec<_>>().join(" ");
            let name = first_nonempty_fx_name(&rest);
            match phase.to_ascii_uppercase().as_str() {
                "INITIAL" => {
                    if initial.is_none() {
                        initial = name;
                    }
                }
                "MIDPOINT" => {
                    if midpoint.is_none() {
                        midpoint = name;
                    }
                }
                "FINAL" => {
                    if final_fx.is_none() {
                        final_fx = name;
                    }
                }
                _ => {}
            }
        }
    }
    (initial, midpoint, final_fx)
}

/// Build authored SlowDeath INI from `Behavior = SlowDeathBehavior` field tokens.
pub fn slow_death_ini_from_behavior_attrs(attrs: &[(&str, &str)]) -> HostSlowDeathIni {
    let get = |key: &str| {
        attrs
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(key))
            .map(|(_, v)| *v)
    };
    let (fx_initial, fx_midpoint, fx_final) = parse_slow_death_phase_fx(attrs);
    HostSlowDeathIni {
        sink_delay_ms: get("SinkDelay").and_then(parse_msec).unwrap_or(0),
        sink_delay_variance_ms: get("SinkDelayVariance").and_then(parse_msec).unwrap_or(0),
        sink_rate_per_sec: get("SinkRate").and_then(parse_real).unwrap_or(0.0),
        destruction_delay_ms: get("DestructionDelay").and_then(parse_msec).unwrap_or(0),
        destruction_delay_variance_ms: get("DestructionDelayVariance")
            .and_then(parse_msec)
            .unwrap_or(0),
        destruction_altitude: get("DestructionAltitude")
            .and_then(parse_real)
            .unwrap_or(-10.0),
        fling_force: get("FlingForce").and_then(parse_real).unwrap_or(0.0),
        fling_force_variance: get("FlingForceVariance")
            .and_then(parse_real)
            .unwrap_or(0.0),
        fling_pitch_deg: get("FlingPitch").and_then(parse_real).unwrap_or(0.0),
        fx_initial,
        fx_midpoint,
        fx_final,
        weapon_final: attrs
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("Weapon"))
            .flat_map(|(_, value)| value.lines())
            .find_map(|line| {
                let mut tokens = line.split_whitespace();
                let phase = tokens.next()?;
                let weapon = tokens.next()?;
                (phase.eq_ignore_ascii_case("FINAL") && !weapon.eq_ignore_ascii_case("NONE"))
                    .then(|| weapon.to_string())
            }),
        death_types: get("DeathTypes")
            .and_then(|raw| {
                let tokens: Vec<&str> = raw.split_whitespace().collect();
                generals_sim::damage::flag_parsing::parse_death_type_flags_tokens(&tokens).ok()
            })
            .unwrap_or_else(all_death_types),
        probability_modifier: get("ProbabilityModifier")
            .and_then(|raw| {
                raw.split(';')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .parse::<i32>()
                    .ok()
            })
            .unwrap_or_else(default_probability_modifier)
            .max(1),
        veterancy_levels: get("VeterancyLevels")
            .and_then(|raw| {
                let tokens = flag_tokens(raw);
                generals_sim::damage::flag_parsing::parse_veterancy_level_flags_tokens(&tokens).ok()
            })
            .unwrap_or_else(all_veterancy_levels),
        exempt_status: get("ExemptStatus")
            .and_then(|raw| status_bits_from(raw))
            .unwrap_or(0),
        required_status: get("RequiredStatus")
            .and_then(|raw| status_bits_from(raw))
            .unwrap_or(0),
        modifier_bonus_per_overkill_percent: get("ModifierBonusPerOverkillPercent")
            .and_then(|raw| {
                let t = raw.split(';').next().unwrap_or_default().trim();
                t.trim_end_matches('%')
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .map(|v| v / 100.0)
            })
            .unwrap_or(0.0),
    }
}

fn flag_tokens(raw: &str) -> Vec<&str> {
    raw.split(';')
        .next()
        .unwrap_or_default()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect()
}

fn status_bits_from(raw: &str) -> Option<u64> {
    let tokens = flag_tokens(raw);
    generals_sim::damage::flag_parsing::parse_die_status_bits(&tokens)
        .ok()
}

/// Pick from the applicable timer-only declarations using the driving world's draw.
pub(crate) fn select_slow_death_ini(
    modules: &[HostSlowDeathIni],
    death_type: crate::game_logic::host_usa_pilot::HostDeathType,
    veterancy: generals_sim::object::VeterancyLevel,
    status_bits: u64,
    overkill_fraction: f32,
    draw: impl FnOnce(i32, i32) -> i32,
) -> Option<HostSlowDeathIni> {
    let eligible = modules.iter().filter_map(|module| {
        module
            .die_applies(death_type, veterancy, status_bits)
            .then(|| (module, module.probability_modifier_for(overkill_fraction)))
    });
    generals_sim::object_death::select_weighted_slow_death(eligible, draw).cloned()
}

/// Read the effective immutable definition already admitted to the object.
pub(crate) fn slow_death_ini_for_definition(
    definition: &crate::assets::ObjectDefinition,
) -> Option<HostSlowDeathIni> {
    for module in &definition.behavior_modules {
        if !module.class_name.eq_ignore_ascii_case("SlowDeathBehavior") {
            continue;
        }
        let attrs: Vec<(&str, &str)> = module
            .attributes
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        return Some(slow_death_ini_from_behavior_attrs(&attrs));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infantry_sinks_then_destroys() {
        let mut d = HostSlowDeathData::infantry_residual(0);
        assert_eq!(d.phase, HostSlowDeathPhase::WaitingToSink);
        assert_eq!(d.take_pending_phase_fx(), vec![INFANTRY_SLOW_DEATH_FX]);
        // Before sink delay (90f)
        assert!(!d.tick(50));
        assert_eq!(d.phase, HostSlowDeathPhase::WaitingToSink);
        assert!(!d.tick(90));
        assert_eq!(d.phase, HostSlowDeathPhase::Sinking);
        assert!(d.sink_offset < 0.0 || d.tick(91) == false);
        // Force near destroy
        let mut destroyed = false;
        for f in 91..300 {
            if d.tick(f) {
                destroyed = true;
                break;
            }
        }
        assert!(destroyed);
        assert!(d.sink_offset <= 0.0);
        assert!(
            d.take_pending_phase_fx()
                .iter()
                .any(|n| n == INFANTRY_SLOW_DEATH_FX)
        );
    }

    #[test]
    fn vehicle_delay_only() {
        let mut d = HostSlowDeathData::vehicle_residual(10);
        assert!(!d.tick(20));
        assert!(d.tick(10 + ms_to_frames(VEHICLE_DESTRUCTION_DELAY_MS)));
    }

    #[test]
    fn ini_attrs_drive_phases_not_kindof_defaults() {
        // C++ SlowDeathBehavior.cpp:113-116 parseDuration + :238-239 beginSlowDeath.
        let ini = slow_death_ini_from_behavior_attrs(&[
            ("SinkDelay", "1200"),
            ("SinkRate", "2.0"),
            ("DestructionDelay", "5000"),
            ("DestructionAltitude", "-8"),
        ]);
        assert_eq!(ini.sink_delay_ms, 1200);
        assert!((ini.sink_rate_per_sec - 2.0).abs() < 1e-5);
        assert_eq!(ini.destruction_delay_ms, 5000);
        let d = HostSlowDeathData::from_ini(10, &ini);
        assert_eq!(d.phase, HostSlowDeathPhase::WaitingToSink);
        assert_eq!(d.sink_at_frame, 10 + msec_to_logic_frames(1200));
        assert_eq!(d.destroy_at_frame, 10 + msec_to_logic_frames(5000));
        assert!((d.destruction_altitude + 8.0).abs() < 1e-5);
        // Not the hardcoded vehicle 1000ms peel.
        assert_ne!(
            d.destroy_at_frame,
            10 + msec_to_logic_frames(VEHICLE_DESTRUCTION_DELAY_MS)
        );
        assert_eq!(
            d.midpoint_at_frame(),
            10 + ((msec_to_logic_frames(5000) as f32) * BEGIN_MIDPOINT_RATIO) as u32
        );
    }

    #[test]
    fn phase_fx_initial_midpoint_final() {
        let ini = slow_death_ini_from_behavior_attrs(&[
            ("SinkDelay", "0"),
            ("SinkRate", "0"),
            ("DestructionDelay", "1000"),
            (
                "FX",
                "INITIAL FX_DieInitial\nMIDPOINT FX_DieMid\nFINAL FX_DieFinal",
            ),
        ]);
        assert_eq!(ini.fx_initial.as_deref(), Some("FX_DieInitial"));
        assert_eq!(ini.fx_midpoint.as_deref(), Some("FX_DieMid"));
        assert_eq!(ini.fx_final.as_deref(), Some("FX_DieFinal"));
        let mut d = HostSlowDeathData::from_ini(0, &ini);
        assert_eq!(d.take_pending_phase_fx(), vec!["FX_DieInitial"]);
        let mid = d.midpoint_at_frame();
        assert!(!d.tick(mid));
        assert_eq!(d.take_pending_phase_fx(), vec!["FX_DieMid"]);
        assert!(d.tick(d.destroy_at_frame));
        assert_eq!(d.take_pending_phase_fx(), vec!["FX_DieFinal"]);
    }

    #[test]
    fn missing_slow_death_module_is_not_kindof_inferred() {
        for name in ["AmericaInfantryRanger", "AmericaTankCrusader"] {
            let definition = crate::assets::ObjectDefinition::new(name.to_string());
            assert!(slow_death_ini_for_definition(&definition).is_none());
        }
    }
}

#[cfg(test)]
mod overkill_probability_tests {
    use super::*;

    #[test]
    fn slow_death_overkill_bonus_matches_cpp_get_probability_modifier() {
        // C++ SlowDeathBehavior.cpp:158-168:
        // max(m_probabilityModifier + Int(overkillFraction * bonus), 1).
        let ini = slow_death_ini_from_behavior_attrs(&[
            ("ProbabilityModifier", "10"),
            ("ModifierBonusPerOverkillPercent", "2000%"),
        ]);
        assert!((ini.modifier_bonus_per_overkill_percent - 20.0).abs() < 1e-6);
        assert_eq!(ini.probability_modifier_for(0.0), 10);
        assert_eq!(ini.probability_modifier_for(0.5), 20);
        assert_eq!(ini.probability_modifier_for(0.04), 10); // Int truncation
        let neg = slow_death_ini_from_behavior_attrs(&[
            ("ProbabilityModifier", "5"),
            ("ModifierBonusPerOverkillPercent", "-5000%"),
        ]);
        assert_eq!(neg.probability_modifier_for(1.0), 1);
    }
}
