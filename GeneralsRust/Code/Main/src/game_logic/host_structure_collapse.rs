//! Host StructureCollapseUpdate residual (buildings sink/collapse on death).
//!
//! C++: `StructureCollapseUpdate::onDie` → delay shudder → sink with gravity
//! damping → POST_COLLAPSE / done.
//!
//! Residual playability slice:
//! - States: Standing → WaitingForStart → Collapsing → Done
//! - Authored/logic-stream collapse delay frames
//! - Vertical sink offset for presentation (`collapse_height_offset`)
//! - Shudder residual (horizontal noise magnitude, presentation only)
//! - Completion does not manufacture destruction; death modules own the corpse
//! - INITIAL / DELAY / BURST / FINAL FX and OCL via `doPhaseStuff`
//! - GameLogic-stream collapse delay, phase-list selection, burst selection,
//!   and burst delay draws
//!
//! Fail-closed:
//! - Not full bone debris or full drawable instance-matrix client shudder
//! - Not full DieMux death-type filters

use game_engine::common::random_value::SessionRandom;

use serde::{Deserialize, Serialize};

/// Default collapse damping residual (0 = full gravity).
pub const STRUCTURE_COLLAPSE_DAMPING_DEFAULT: f32 = 0.0;
/// Default max shudder residual (client visual).
pub const STRUCTURE_COLLAPSE_MAX_SHUDDER: f32 = 0.6;
/// Default geometry height residual when unknown.
pub const STRUCTURE_COLLAPSE_DEFAULT_HEIGHT: f32 = 35.0;
/// C++ default `m_minBurstDelay` when the INI field is omitted.
pub const STRUCTURE_COLLAPSE_MIN_BURST_DELAY_DEFAULT: u32 = 9999;

/// Authored `StructureCollapseUpdate` Object INI peel: frame fields plus the
/// complete INITIAL/DELAY/BURST/FINAL FX and OCL candidate lists.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HostStructureCollapseIni {
    /// C++ `m_minCollapseDelay` / `m_maxCollapseDelay` (logic frames).
    pub min_collapse_delay: u32,
    pub max_collapse_delay: u32,
    pub min_burst_delay: u32,
    pub max_burst_delay: u32,
    pub big_burst_frequency: i32,
    pub collapse_damping: Option<f32>,
    pub max_shudder: Option<f32>,
    /// C++ `FXList = INITIAL ...` first non-empty FXList name.
    pub fx_initial: Option<String>,
    /// C++ `FXList = DELAY ...` first non-empty FXList name.
    pub fx_delay: Option<String>,
    /// C++ `FXList = BURST ...` first non-empty FXList name.
    pub fx_burst: Option<String>,
    /// C++ `FXList = FINAL ...` first non-empty FXList name.
    pub fx_final: Option<String>,
    /// C++ `m_fxs[SC_PHASE_COUNT]`: every authored candidate for each phase.
    pub fx_initial_names: Vec<String>,
    pub fx_delay_names: Vec<String>,
    pub fx_burst_names: Vec<String>,
    pub fx_final_names: Vec<String>,
    /// C++ `m_ocls[SC_PHASE_COUNT]`: synchronized object-creation lists.
    pub ocl_initial_names: Vec<String>,
    pub ocl_delay_names: Vec<String>,
    pub ocl_burst_names: Vec<String>,
    pub ocl_final_names: Vec<String>,
}

impl HostStructureCollapseIni {
    pub fn has_authored_phase_fx(&self) -> bool {
        self.fx_initial.is_some()
            || self.fx_delay.is_some()
            || self.fx_burst.is_some()
            || self.fx_final.is_some()
            || !self.fx_initial_names.is_empty()
            || !self.fx_delay_names.is_empty()
            || !self.fx_burst_names.is_empty()
            || !self.fx_final_names.is_empty()
    }

    pub fn has_authored_phase_ocl(&self) -> bool {
        !self.ocl_initial_names.is_empty()
            || !self.ocl_delay_names.is_empty()
            || !self.ocl_burst_names.is_empty()
            || !self.ocl_final_names.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HostStructureCollapseState {
    #[default]
    Standing = 0,
    WaitingForStart = 1,
    Collapsing = 2,
    Done = 3,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostStructureCollapseData {
    pub state: HostStructureCollapseState,
    pub collapse_start_frame: u32,
    pub collapse_velocity: f32,
    /// C++ m_currentHeight (negative as building sinks into ground).
    pub current_height: f32,
    pub collapse_damping: f32,
    pub max_shudder: f32,
    pub building_height: f32,
    /// Presentation lean unused; use height offset + shudder.
    pub shudder_x: f32,
    pub shudder_z: f32,
    /// C++ `m_burstFrame`.
    #[serde(default)]
    pub burst_frame: u32,
    /// C++ `m_minCollapseDelay` / `m_maxCollapseDelay` (logic frames).
    #[serde(default)]
    pub min_collapse_delay: u32,
    #[serde(default)]
    pub max_collapse_delay: u32,
    /// C++ `m_minBurstDelay` (logic frames).
    #[serde(default = "default_min_burst_delay")]
    pub min_burst_delay: u32,
    /// C++ `m_maxBurstDelay` (logic frames).
    #[serde(default)]
    pub max_burst_delay: u32,
    /// C++ `m_bigBurstFrequency`.
    #[serde(default)]
    pub big_burst_frequency: i32,
    #[serde(default)]
    pub fx_initial: Option<String>,
    #[serde(default)]
    pub fx_delay: Option<String>,
    #[serde(default)]
    pub fx_burst: Option<String>,
    #[serde(default)]
    pub fx_final: Option<String>,
    /// Full authored phase candidates. If a decoded representation omits
    /// them, the legacy first-entry slots above are the effective one-entry
    /// lists.
    #[serde(default)]
    pub fx_initial_names: Vec<String>,
    #[serde(default)]
    pub fx_delay_names: Vec<String>,
    #[serde(default)]
    pub fx_burst_names: Vec<String>,
    #[serde(default)]
    pub fx_final_names: Vec<String>,
    #[serde(default)]
    pub ocl_initial_names: Vec<String>,
    #[serde(default)]
    pub ocl_delay_names: Vec<String>,
    #[serde(default)]
    pub ocl_burst_names: Vec<String>,
    #[serde(default)]
    pub ocl_final_names: Vec<String>,
    #[serde(default)]
    pub pending_phase_fx: Vec<String>,
    /// OCL names queued by the same C++ `doPhaseStuff` call. They are drained
    /// by the owning world after the object/module loan ends so creation can
    /// reenter normal object, physics, pathing, and presentation ownership.
    #[serde(default)]
    pub pending_phase_ocl: Vec<String>,
    #[serde(default)]
    pub initial_played: bool,
    #[serde(default)]
    pub start_burst_played: bool,
    #[serde(default)]
    pub final_played: bool,
    /// Enhanced: the footprint already left the pathfinding grid as rubble
    /// when the collapse began. Saved so a restore never releases it twice.
    #[serde(default)]
    pub nav_released: bool,
    /// Enhanced: unit ground direction the building slumps toward (away from
    /// the blow that brought it down). `None` keeps the original vertical sink.
    #[serde(default)]
    pub fall_dir: Option<[f32; 2]>,
}

fn default_min_burst_delay() -> u32 {
    STRUCTURE_COLLAPSE_MIN_BURST_DELAY_DEFAULT
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CollapsePhase {
    Initial,
    Delay,
    Burst,
    Final,
}

impl Default for HostStructureCollapseData {
    fn default() -> Self {
        Self {
            state: HostStructureCollapseState::Standing,
            collapse_start_frame: 0,
            collapse_velocity: 0.0,
            current_height: 0.0,
            collapse_damping: STRUCTURE_COLLAPSE_DAMPING_DEFAULT,
            max_shudder: STRUCTURE_COLLAPSE_MAX_SHUDDER,
            building_height: STRUCTURE_COLLAPSE_DEFAULT_HEIGHT,
            shudder_x: 0.0,
            shudder_z: 0.0,
            burst_frame: 0,
            min_collapse_delay: 0,
            max_collapse_delay: 0,
            min_burst_delay: STRUCTURE_COLLAPSE_MIN_BURST_DELAY_DEFAULT,
            max_burst_delay: 0,
            big_burst_frequency: 0,
            fx_initial: None,
            fx_delay: None,
            fx_burst: None,
            fx_final: None,
            fx_initial_names: Vec::new(),
            fx_delay_names: Vec::new(),
            fx_burst_names: Vec::new(),
            fx_final_names: Vec::new(),
            ocl_initial_names: Vec::new(),
            ocl_delay_names: Vec::new(),
            ocl_burst_names: Vec::new(),
            ocl_final_names: Vec::new(),
            pending_phase_fx: Vec::new(),
            pending_phase_ocl: Vec::new(),
            initial_played: false,
            start_burst_played: false,
            final_played: false,
            nav_released: false,
            fall_dir: None,
        }
    }
}

impl HostStructureCollapseData {
    pub fn is_standing(&self) -> bool {
        self.state == HostStructureCollapseState::Standing
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self.state,
            HostStructureCollapseState::WaitingForStart | HostStructureCollapseState::Collapsing
        )
    }

    /// Enhanced presentation slump: the sinking mass drifts toward the side
    /// it was struck away from, up to a fifth of its height, then the
    /// flattened rubble returns to the footprint like the vertical sink.
    pub fn slump_offset(&self) -> (f32, f32) {
        let Some([x, z]) = self.fall_dir else { return (0.0, 0.0) };
        if self.state == HostStructureCollapseState::Done || self.building_height <= 0.0 {
            return (0.0, 0.0);
        }
        let sunk = (-self.current_height / self.building_height).clamp(0.0, 1.0);
        let reach = 0.2 * self.building_height * sunk;
        (x * reach, z * reach)
    }

    /// Enhanced render-only tilt (radians) toward `fall_dir`, growing to
    /// ten degrees as the building sinks. It never sets TOPPLED.
    pub fn lean_radians(&self) -> f32 {
        if self.fall_dir.is_none()
            || self.state == HostStructureCollapseState::Done
            || self.building_height <= 0.0
        {
            return 0.0;
        }
        0.18 * (-self.current_height / self.building_height).clamp(0.0, 1.0)
    }

    /// Presentation vertical offset (negative sinks mesh).
    pub fn collapse_height_offset(&self) -> f32 {
        self.current_height
    }

    pub fn bind_ini(&mut self, ini: &HostStructureCollapseIni) {
        self.min_collapse_delay = ini.min_collapse_delay;
        self.max_collapse_delay = ini.max_collapse_delay;
        self.min_burst_delay = ini.min_burst_delay;
        self.max_burst_delay = ini.max_burst_delay;
        self.big_burst_frequency = ini.big_burst_frequency;
        if let Some(d) = ini.collapse_damping {
            self.collapse_damping = d;
        }
        if let Some(s) = ini.max_shudder {
            self.max_shudder = s;
        }
        self.fx_initial = ini.fx_initial.clone();
        self.fx_delay = ini.fx_delay.clone();
        self.fx_burst = ini.fx_burst.clone();
        self.fx_final = ini.fx_final.clone();
        self.fx_initial_names = ini.fx_initial_names.clone();
        self.fx_delay_names = ini.fx_delay_names.clone();
        self.fx_burst_names = ini.fx_burst_names.clone();
        self.fx_final_names = ini.fx_final_names.clone();
        self.ocl_initial_names = ini.ocl_initial_names.clone();
        self.ocl_delay_names = ini.ocl_delay_names.clone();
        self.ocl_burst_names = ini.ocl_burst_names.clone();
        self.ocl_final_names = ini.ocl_final_names.clone();
    }

    /// C++ `buildNonDupRandomIndexList` draws from the GameLogic stream even
    /// when the phase has exactly one candidate. The runtime data carries the
    /// full authored vector; old saves fall back to their serialized first FX.
    fn select_phase_names(
        names: &[String],
        legacy_first: &Option<String>,
        rng: &SessionRandom,
    ) -> Vec<String> {
        let legacy_valid = legacy_first
            .as_deref()
            .is_some_and(|name| !name.trim().is_empty() && !name.eq_ignore_ascii_case("None"));
        let len = if names.is_empty() {
            usize::from(legacy_valid)
        } else {
            names.len()
        };
        if len == 0 {
            return Vec::new();
        }
        // The C++ count fields are initialized to one and have no INI parse
        // entry, so each StructureCollapse phase chooses exactly one entry.
        let count = 1usize.min(len);
        let mut chosen = Vec::with_capacity(count);
        while chosen.len() < count {
            let index = rng.next_int(0, i32::try_from(len - 1).unwrap_or(i32::MAX));
            if index < 0 {
                continue;
            }
            let index = usize::try_from(index).unwrap_or_default();
            if chosen.contains(&index) {
                continue;
            }
            chosen.push(index);
        }
        chosen
            .into_iter()
            .filter_map(|index| {
                let name = if names.is_empty() {
                    legacy_first.as_deref()
                } else {
                    names.get(index).map(String::as_str)
                }?;
                let name = name.trim();
                (!name.is_empty() && !name.eq_ignore_ascii_case("None")).then(|| name.to_owned())
            })
            .collect()
    }

    fn fx_candidates(&self, phase: CollapsePhase) -> (&[String], &Option<String>) {
        match phase {
            CollapsePhase::Initial => (&self.fx_initial_names, &self.fx_initial),
            CollapsePhase::Delay => (&self.fx_delay_names, &self.fx_delay),
            CollapsePhase::Burst => (&self.fx_burst_names, &self.fx_burst),
            CollapsePhase::Final => (&self.fx_final_names, &self.fx_final),
        }
    }

    fn ocl_candidates(&self, phase: CollapsePhase) -> &[String] {
        match phase {
            CollapsePhase::Initial => &self.ocl_initial_names,
            CollapsePhase::Delay => &self.ocl_delay_names,
            CollapsePhase::Burst => &self.ocl_burst_names,
            CollapsePhase::Final => &self.ocl_final_names,
        }
    }

    /// C++ `doPhaseStuff`: consume the full FX selection draws first, then the
    /// OCL selection draws. The world executes OCLs after the object loan ends.
    fn do_phase_stuff(&mut self, phase: CollapsePhase, rng: &SessionRandom) {
        let fx_names = {
            let (names, legacy_first) = self.fx_candidates(phase);
            Self::select_phase_names(names, legacy_first, rng)
        };
        self.pending_phase_fx.extend(fx_names);
        let ocl_names = {
            let names = self.ocl_candidates(phase);
            Self::select_phase_names(names, &None, rng)
        };
        self.pending_phase_ocl.extend(ocl_names);
    }

    fn queue_phase_initial(&mut self, rng: &SessionRandom) {
        if self.initial_played {
            return;
        }
        self.initial_played = true;
        self.do_phase_stuff(CollapsePhase::Initial, rng);
    }

    /// C++ burst start: `doPhaseStuff(SCPHASE_BURST)` precedes exactly one
    /// GameLogicRandomValue draw for the next burst delay.
    fn queue_phase_start_burst(&mut self, current_frame: u32, rng: &SessionRandom) {
        if self.start_burst_played {
            return;
        }
        self.start_burst_played = true;
        self.do_phase_stuff(CollapsePhase::Burst, rng);
        self.burst_frame = current_frame.wrapping_add(self.draw_burst_delay_frames(rng));
    }

    fn queue_phase_final(&mut self, rng: &SessionRandom) {
        if self.final_played {
            return;
        }
        self.final_played = true;
        self.do_phase_stuff(CollapsePhase::Final, rng);
    }

    /// C++ `GameLogicRandomValue(1, m_bigBurstFrequency) == 1` → BURST else DELAY.
    /// The selection draw is consumed even when the authored frequency is 0/1.
    fn queue_mid_collapse_phase(&mut self, rng: &SessionRandom) {
        if rng.next_int(1, self.big_burst_frequency) == 1 {
            self.do_phase_stuff(CollapsePhase::Burst, rng);
        } else {
            self.do_phase_stuff(CollapsePhase::Delay, rng);
        }
    }

    /// Exact inclusive C++ integer draw, including its wrapped-range behavior.
    fn draw_logic_frames(rng: &SessionRandom, min: u32, max: u32) -> u32 {
        rng.next_int(min as i32, max as i32) as u32
    }

    fn draw_burst_delay_frames(&self, rng: &SessionRandom) -> u32 {
        Self::draw_logic_frames(rng, self.min_burst_delay, self.max_burst_delay)
    }

    /// C++ draw order for one due burst: selection first, phase effect, then
    /// the next delay draw. Only one burst is processed per update.
    fn fire_burst_timer(&mut self, current_frame: u32, rng: &SessionRandom) {
        if self.burst_frame == 0 || current_frame < self.burst_frame {
            return;
        }
        self.queue_mid_collapse_phase(rng);
        self.burst_frame = self
            .burst_frame
            .wrapping_add(self.draw_burst_delay_frames(rng));
    }

    /// C++ beginStructureCollapse residual + `doPhaseStuff(SCPHASE_INITIAL)`.
    pub fn begin(&mut self, current_frame: u32, delay_frames: u32, rng: &SessionRandom) {
        if !self.is_standing() {
            return;
        }
        self.collapse_start_frame = current_frame.wrapping_add(delay_frames);
        self.collapse_velocity = 0.0;
        self.current_height = 0.0;
        self.shudder_x = 0.0;
        self.shudder_z = 0.0;
        self.burst_frame = 0;
        self.initial_played = false;
        self.start_burst_played = false;
        self.final_played = false;
        self.pending_phase_fx.clear();
        self.pending_phase_ocl.clear();
        self.state = HostStructureCollapseState::WaitingForStart;
        self.queue_phase_initial(rng);
    }

    /// Deterministic shudder peel (logic-synced residual, not client RNG).
    fn update_shudder(&mut self, frame: u32) {
        if self.max_shudder <= 0.0 {
            self.shudder_x = 0.0;
            self.shudder_z = 0.0;
            return;
        }
        // Cheap deterministic oscillation residual.
        let t = frame as f32 * 0.37;
        self.shudder_x = (t.sin()) * self.max_shudder;
        self.shudder_z = ((t * 1.3).cos()) * self.max_shudder;
    }

    /// C++ `update` INITIAL already played; BURST at sink start, DELAY/BURST on
    /// timer, FINAL when fully sunk — even when a dual-peel owns sink motion.
    pub fn poll_phase_fx(&mut self, current_frame: u32, rng: &SessionRandom) {
        if self.state == HostStructureCollapseState::Standing {
            return;
        }
        self.queue_phase_initial(rng);
        if current_frame >= self.collapse_start_frame {
            self.queue_phase_start_burst(current_frame, rng);
        }
        if self.start_burst_played && self.state != HostStructureCollapseState::Done {
            self.fire_burst_timer(current_frame, rng);
        }
        if self.state == HostStructureCollapseState::Done {
            self.queue_phase_final(rng);
        }
    }

    pub fn take_pending_phase_fx(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_phase_fx)
    }

    pub fn take_pending_phase_ocl(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_phase_ocl)
    }

    pub fn has_authored_phase_fx(&self) -> bool {
        self.fx_initial.is_some()
            || self.fx_delay.is_some()
            || self.fx_burst.is_some()
            || self.fx_final.is_some()
            || !self.fx_initial_names.is_empty()
            || !self.fx_delay_names.is_empty()
            || !self.fx_burst_names.is_empty()
            || !self.fx_final_names.is_empty()
    }

    pub fn has_authored_phase_ocl(&self) -> bool {
        !self.ocl_initial_names.is_empty()
            || !self.ocl_delay_names.is_empty()
            || !self.ocl_burst_names.is_empty()
            || !self.ocl_final_names.is_empty()
    }

    /// One logic frame. Returns true when collapse completes. `gravity` is
    /// the receiving world's already-converted GlobalData acceleration.
    pub fn tick(&mut self, current_frame: u32, rng: &SessionRandom, gravity: f32) -> bool {
        let done = match self.state {
            HostStructureCollapseState::Standing | HostStructureCollapseState::Done => false,
            HostStructureCollapseState::WaitingForStart => {
                self.update_shudder(current_frame);
                if current_frame >= self.collapse_start_frame {
                    self.state = HostStructureCollapseState::Collapsing;
                    self.collapse_velocity = 0.0;
                    self.queue_phase_start_burst(current_frame, rng);
                }
                false
            }
            HostStructureCollapseState::Collapsing => {
                // C++: m_currentHeight -= m_collapseVelocity;
                // m_collapseVelocity -= gravity * (1 - damping);
                // Note gravity is negative → velocity becomes more negative → height decreases.
                self.current_height -= self.collapse_velocity;
                self.collapse_velocity -= gravity * (1.0 - self.collapse_damping);
                self.update_shudder(current_frame);
                self.fire_burst_timer(current_frame, rng);
                // Done when fully below ground: height + buildingHeight <= 0.
                if self.current_height + self.building_height <= 0.0 {
                    self.current_height = -self.building_height;
                    self.shudder_x = 0.0;
                    self.shudder_z = 0.0;
                    self.state = HostStructureCollapseState::Done;
                    self.queue_phase_final(rng);
                    true
                } else {
                    false
                }
            }
        };
        done
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
struct CollapsePhaseNames {
    initial: Vec<String>,
    delay: Vec<String>,
    burst: Vec<String>,
    final_phase: Vec<String>,
}

impl CollapsePhaseNames {
    fn push(&mut self, phase: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("None") {
            return;
        }
        let target = match phase.to_ascii_uppercase().as_str() {
            "INITIAL" => &mut self.initial,
            "DELAY" => &mut self.delay,
            "BURST" => &mut self.burst,
            "FINAL" => &mut self.final_phase,
            _ => return,
        };
        target.push(name.to_owned());
    }
}

/// Parse `FXList = INITIAL Name ...` or `OCL = INITIAL Name ...` lines.
/// Receiving object definitions may already strip the key, while captured
/// module bodies still contain it; accept both forms and preserve every
/// candidate in authored order.
fn parse_collapse_phase_names(attrs: &[(&str, &str)], field: &str) -> CollapsePhaseNames {
    let mut parsed = CollapsePhaseNames::default();
    for (key, value) in attrs {
        if !key.eq_ignore_ascii_case(field) {
            continue;
        }
        for line in value.split('\n') {
            let mut tokens = line
                .split_whitespace()
                .filter(|token| *token != "=")
                .peekable();
            if tokens
                .peek()
                .is_some_and(|token| token.eq_ignore_ascii_case(field))
            {
                let _ = tokens.next();
            }
            let Some(phase) = tokens.next() else {
                continue;
            };
            for name in tokens {
                parsed.push(phase, name);
            }
        }
    }
    parsed
}

fn first_name(names: &[String]) -> Option<String> {
    names.first().cloned()
}

fn parse_msec_or_frames(raw: &str) -> Option<u32> {
    let token = raw.split_whitespace().next()?;
    let n: u32 = token.parse().ok()?;
    Some(crate::game_logic::host_slow_death::msec_to_logic_frames(n))
}

fn parse_i32_token(raw: &str) -> Option<i32> {
    raw.split_whitespace().next()?.parse().ok()
}

fn parse_real_token(raw: &str) -> Option<f32> {
    raw.split_whitespace().next()?.parse().ok()
}

/// Build authored collapse INI from `Behavior = StructureCollapseUpdate` tokens.
pub fn collapse_ini_from_behavior_attrs(attrs: &[(&str, &str)]) -> HostStructureCollapseIni {
    let get = |key: &str| {
        attrs
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(key))
            .map(|(_, v)| *v)
    };
    let fx = parse_collapse_phase_names(attrs, "FXList");
    let ocl = parse_collapse_phase_names(attrs, "OCL");
    let fx_initial = first_name(&fx.initial);
    let fx_delay = first_name(&fx.delay);
    let fx_burst = first_name(&fx.burst);
    let fx_final = first_name(&fx.final_phase);
    HostStructureCollapseIni {
        min_collapse_delay: get("MinCollapseDelay")
            .and_then(parse_msec_or_frames)
            .unwrap_or(0),
        max_collapse_delay: get("MaxCollapseDelay")
            .and_then(parse_msec_or_frames)
            .unwrap_or(0),
        min_burst_delay: get("MinBurstDelay")
            .and_then(parse_msec_or_frames)
            .unwrap_or(STRUCTURE_COLLAPSE_MIN_BURST_DELAY_DEFAULT),
        max_burst_delay: get("MaxBurstDelay")
            .and_then(parse_msec_or_frames)
            .unwrap_or(0),
        big_burst_frequency: get("BigBurstFrequency")
            .and_then(parse_i32_token)
            .unwrap_or(0),
        collapse_damping: get("CollapseDamping").and_then(parse_real_token),
        max_shudder: get("MaxShudder").and_then(parse_real_token),
        fx_initial,
        fx_delay,
        fx_burst,
        fx_final,
        fx_initial_names: fx.initial,
        fx_delay_names: fx.delay,
        fx_burst_names: fx.burst,
        fx_final_names: fx.final_phase,
        ocl_initial_names: ocl.initial,
        ocl_delay_names: ocl.delay,
        ocl_burst_names: ocl.burst,
        ocl_final_names: ocl.final_phase,
    }
}

fn named_fx_slots(list: &[Option<gamelogic::effects::FXList>]) -> Vec<String> {
    list.iter()
        .filter_map(|slot| {
            let fx = slot.as_ref()?;
            let name = fx.name().trim();
            (!name.is_empty() && !name.eq_ignore_ascii_case("None")).then(|| name.to_owned())
        })
        .collect()
}

fn collapse_ini_from_modules(
    modules: &game_engine::common::thing::thing_template::ModuleInfo,
) -> Option<HostStructureCollapseIni> {
    for entry in modules.iter() {
        if !entry
            .name
            .as_str()
            .eq_ignore_ascii_case("StructureCollapseUpdate")
        {
            continue;
        }
        let guard = entry.data.read();
        if let Some(data) = guard.downcast_ref::<gamelogic::object::behavior::StructureCollapseUpdateModuleData>()
        {
            let fx_initial_names = named_fx_slots(&data.fxs[0]);
            let fx_delay_names = named_fx_slots(&data.fxs[1]);
            let fx_burst_names = named_fx_slots(&data.fxs[2]);
            let fx_final_names = named_fx_slots(&data.fxs[3]);
            return Some(HostStructureCollapseIni {
                min_collapse_delay: data.min_collapse_delay,
                max_collapse_delay: data.max_collapse_delay,
                min_burst_delay: data.min_burst_delay,
                max_burst_delay: data.max_burst_delay,
                collapse_damping: Some(data.collapse_damping),
                big_burst_frequency: data.big_burst_frequency,
                max_shudder: Some(data.max_shudder),
                fx_initial: first_name(&fx_initial_names),
                fx_delay: first_name(&fx_delay_names),
                fx_burst: first_name(&fx_burst_names),
                fx_final: first_name(&fx_final_names),
                fx_initial_names,
                fx_delay_names,
                fx_burst_names,
                fx_final_names,
                // Resolved legacy ObjectCreationList values do not retain their
                // authored names. The receiving ObjectDefinition merge below
                // supplies those names from the admitted INI text.
                ocl_initial_names: Vec::new(),
                ocl_delay_names: Vec::new(),
                ocl_burst_names: Vec::new(),
                ocl_final_names: Vec::new(),
            });
        }
        let fxlist = guard.get_ini_field("FXList").unwrap_or("");
        let body = guard
            .downcast_ref::<game_engine::common::thing::module::CapturedModuleData>()
            .map(|c| c.raw_body())
            .unwrap_or("");
        let combined = if body.is_empty() {
            fxlist.to_string()
        } else {
            body.to_string()
        };
        let mut attrs: Vec<(&str, &str)> = vec![
            ("FXList", combined.as_str()),
            ("OCL", combined.as_str()),
        ];
        let min_c = guard.get_ini_field("MinCollapseDelay").unwrap_or("");
        let max_c = guard.get_ini_field("MaxCollapseDelay").unwrap_or("");
        if !min_c.is_empty() {
            attrs.push(("MinCollapseDelay", min_c));
        }
        if !max_c.is_empty() {
            attrs.push(("MaxCollapseDelay", max_c));
        }
        let min_b = guard.get_ini_field("MinBurstDelay").unwrap_or("");
        let max_b = guard.get_ini_field("MaxBurstDelay").unwrap_or("");
        let freq = guard.get_ini_field("BigBurstFrequency").unwrap_or("");
        let damp = guard.get_ini_field("CollapseDamping").unwrap_or("");
        let shud = guard.get_ini_field("MaxShudder").unwrap_or("");
        if !min_b.is_empty() {
            attrs.push(("MinBurstDelay", min_b));
        }
        if !max_b.is_empty() {
            attrs.push(("MaxBurstDelay", max_b));
        }
        if !freq.is_empty() {
            attrs.push(("BigBurstFrequency", freq));
        }
        if !damp.is_empty() {
            attrs.push(("CollapseDamping", damp));
        }
        if !shud.is_empty() {
            attrs.push(("MaxShudder", shud));
        }
        return Some(collapse_ini_from_behavior_attrs(&attrs));
    }
    None
}

pub(crate) fn collapse_ini_from_definition(
    definition: &crate::assets::ObjectDefinition,
) -> Option<HostStructureCollapseIni> {
    for module in &definition.behavior_modules {
        if !module
            .class_name
            .eq_ignore_ascii_case("StructureCollapseUpdate")
        {
            continue;
        }
        let attrs: Vec<(&str, &str)> = module
            .attributes
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        return Some(collapse_ini_from_behavior_attrs(&attrs));
    }
    None
}

fn merge_phase_fx(
    target_names: &mut Vec<String>,
    target_first: &mut Option<String>,
    source_names: &[String],
    source_first: &Option<String>,
) {
    // The receiving ObjectDefinition preserves authored names even when the
    // legacy resolved store cannot resolve one. C++ keeps that null entry in
    // the candidate vector, so the raw definition is authoritative whenever
    // it has a phase list; resolved typed data remains the fallback for
    // module entries constructed outside receiving INI admission.
    if !source_names.is_empty() {
        *target_names = source_names.to_vec();
        *target_first = source_first.clone();
    } else if target_first.is_none() {
        *target_first = first_name(target_names);
    }
}

fn merge_phase_ocl(target_names: &mut Vec<String>, source_names: &[String]) {
    if !source_names.is_empty() {
        *target_names = source_names.to_vec();
    }
}

fn merge_collapse_ini(
    leftover: Option<HostStructureCollapseIni>,
    assets: Option<HostStructureCollapseIni>,
) -> Option<HostStructureCollapseIni> {
    match (leftover, assets) {
        (Some(mut ini), Some(am)) => {
            merge_phase_fx(
                &mut ini.fx_initial_names,
                &mut ini.fx_initial,
                &am.fx_initial_names,
                &am.fx_initial,
            );
            merge_phase_fx(
                &mut ini.fx_delay_names,
                &mut ini.fx_delay,
                &am.fx_delay_names,
                &am.fx_delay,
            );
            merge_phase_fx(
                &mut ini.fx_burst_names,
                &mut ini.fx_burst,
                &am.fx_burst_names,
                &am.fx_burst,
            );
            merge_phase_fx(
                &mut ini.fx_final_names,
                &mut ini.fx_final,
                &am.fx_final_names,
                &am.fx_final,
            );
            merge_phase_ocl(&mut ini.ocl_initial_names, &am.ocl_initial_names);
            merge_phase_ocl(&mut ini.ocl_delay_names, &am.ocl_delay_names);
            merge_phase_ocl(&mut ini.ocl_burst_names, &am.ocl_burst_names);
            merge_phase_ocl(&mut ini.ocl_final_names, &am.ocl_final_names);
            Some(ini)
        }
        (Some(ini), None) => Some(ini),
        (None, Some(am)) => Some(am),
        (None, None) => None,
    }
}

/// Resolve only definitions admitted by the object's receiving session.
pub(crate) fn receiving_collapse_ini(
    template: &crate::game_logic::thing::ReceivingClientTemplate,
    definition: Option<&crate::assets::ObjectDefinition>,
) -> Option<HostStructureCollapseIni> {
    merge_collapse_ini(
        collapse_ini_from_modules(template.behavior_modules()),
        definition.and_then(collapse_ini_from_definition),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapse_module_data_is_read_from_its_own_template() {
        use game_engine::common::ascii_string::AsciiString;
        use game_engine::common::thing::thing_template::ModuleInfo;
        use gamelogic::object::behavior::StructureCollapseUpdateModuleData;

        let modules = |delay| {
            let data = StructureCollapseUpdateModuleData {
                min_burst_delay: delay,
                ..Default::default()
            };
            let mut modules = ModuleInfo::new();
            modules.add_module_info(
                "StructureCollapseUpdate".to_string(),
                "Collapse".to_string(),
                game_engine::common::thing::module::ModuleDataHandle::new(data),
                0,
                false,
                false,
            );
            modules
        };
        let first = modules(7);
        let second = modules(19);
        assert_eq!(
            collapse_ini_from_modules(&first).unwrap().min_burst_delay,
            7
        );
        assert_eq!(
            collapse_ini_from_modules(&second).unwrap().min_burst_delay,
            19
        );
        assert_eq!(
            collapse_ini_from_modules(&first).unwrap().min_burst_delay,
            7
        );
    }

    #[test]
    fn structure_collapse_sinks_and_completes() {
        let mut c = HostStructureCollapseData::default();
        c.building_height = 20.0;
        c.begin(0, 0, &SessionRandom::default());
        assert_eq!(c.state, HostStructureCollapseState::WaitingForStart);
        let rng = SessionRandom::default();
        let mut done = false;
        for f in 0..600 {
            if c.tick(f, &rng, -1.0) {
                done = true;
                break;
            }
        }
        assert!(done);
        assert_eq!(c.state, HostStructureCollapseState::Done);
        assert!(c.collapse_height_offset() <= -20.0 + 1e-3);
    }

    #[test]
    fn parse_phase_fx_initial_delay_burst_final() {
        let ini = collapse_ini_from_behavior_attrs(&[
            ("MinBurstDelay", "250"),
            ("MaxBurstDelay", "800"),
            ("BigBurstFrequency", "4"),
            (
                "FXList",
                "INITIAL FX_StructureMediumCollapse\nDELAY FX_StructureCollapseDelay\nBURST FX_StructureCollapseBurst\nFINAL FX_StructureCollapseFinal",
            ),
        ]);
        assert_eq!(
            ini.fx_initial.as_deref(),
            Some("FX_StructureMediumCollapse")
        );
        assert_eq!(ini.fx_delay.as_deref(), Some("FX_StructureCollapseDelay"));
        assert_eq!(ini.fx_burst.as_deref(), Some("FX_StructureCollapseBurst"));
        assert_eq!(ini.fx_final.as_deref(), Some("FX_StructureCollapseFinal"));
        assert_eq!(
            ini.min_burst_delay,
            crate::game_logic::host_slow_death::msec_to_logic_frames(250)
        );
    }

    #[test]
    fn receiving_definition_phase_names_override_lossy_resolved_slots() {
        let leftover = HostStructureCollapseIni {
            fx_initial_names: vec!["FX_Known".to_string()],
            fx_initial: Some("FX_Known".to_string()),
            ..HostStructureCollapseIni::default()
        };
        let definition = HostStructureCollapseIni {
            fx_initial_names: vec![
                "FX_UnresolvedButAuthored".to_string(),
                "FX_Known".to_string(),
            ],
            fx_initial: Some("FX_UnresolvedButAuthored".to_string()),
            ocl_initial_names: vec!["OCL_UnresolvedButAuthored".to_string()],
            ..HostStructureCollapseIni::default()
        };
        let merged = merge_collapse_ini(Some(leftover), Some(definition)).unwrap();
        assert_eq!(
            merged.fx_initial_names,
            vec![
                "FX_UnresolvedButAuthored".to_string(),
                "FX_Known".to_string()
            ]
        );
        assert_eq!(
            merged.ocl_initial_names,
            vec!["OCL_UnresolvedButAuthored".to_string()]
        );
    }

    #[test]
    fn phase_effect_lists_retain_every_candidate_and_draw_one_game_logic_index() {
        let ini = collapse_ini_from_behavior_attrs(&[
            (
                "FXList",
                "INITIAL FX_InitialA FX_InitialB\nBURST FX_Burst",
            ),
            (
                "OCL",
                "INITIAL OCL_InitialA OCL_InitialB\nFINAL OCL_Final",
            ),
        ]);
        assert_eq!(
            ini.fx_initial_names,
            vec!["FX_InitialA".to_string(), "FX_InitialB".to_string()]
        );
        assert_eq!(
            ini.ocl_initial_names,
            vec!["OCL_InitialA".to_string(), "OCL_InitialB".to_string()]
        );
        assert_eq!(ini.fx_burst_names, vec!["FX_Burst".to_string()]);
        assert_eq!(ini.ocl_final_names, vec!["OCL_Final".to_string()]);

        let rng = SessionRandom::default();
        // C++ doPhaseStuff performs the FX list draw before the OCL list draw,
        // even when each phase count is its fixed default of one.
        rng.script_int(0, 1, 1);
        rng.script_int(0, 1, 1);
        let mut data = HostStructureCollapseData::default();
        data.bind_ini(&ini);
        data.begin(0, 0, &rng);
        assert_eq!(data.take_pending_phase_fx(), vec!["FX_InitialB"]);
        assert_eq!(data.take_pending_phase_ocl(), vec!["OCL_InitialB"]);
        assert_eq!(rng.script_remaining(), 0);
    }

    #[test]
    fn phase_fx_initial_burst_delay_final() {
        let ini = collapse_ini_from_behavior_attrs(&[
            ("MinBurstDelay", "66"),
            ("MaxBurstDelay", "66"),
            ("BigBurstFrequency", "4"),
            (
                "FXList",
                "INITIAL FX_DieInitial\nDELAY FX_DieDelay\nBURST FX_DieBurst\nFINAL FX_DieFinal",
            ),
        ]);
        let mut d = HostStructureCollapseData::default();
        d.building_height = 4.0;
        d.bind_ini(&ini);
        let rng = SessionRandom::default();
        d.begin(0, 0, &rng);
        rng.fix_int(1, 4, 2);
        assert_eq!(d.take_pending_phase_fx(), vec!["FX_DieInitial"]);
        // Frame 0 still WaitingForStart until tick sees start frame.
        assert!(!d.tick(0, &rng, -1.0));
        assert_eq!(d.state, HostStructureCollapseState::Collapsing);
        assert_eq!(d.take_pending_phase_fx(), vec!["FX_DieBurst"]);
        // 66ms → 2 frames; midpoint delay is 2.
        let burst_at = d.burst_frame;
        assert!(burst_at >= 2);
        assert!(!d.tick(burst_at, &rng, -1.0));
        assert_eq!(d.take_pending_phase_fx(), vec!["FX_DieDelay"]);
        let mut done = false;
        let mut intermediate_fx = Vec::new();
        for f in burst_at + 1..200 {
            if d.tick(f, &rng, -1.0) {
                done = true;
                break;
            }
            // C++ timer effects happen before FINAL. Consume each earlier
            // delivery instead of leaving it queued for the final assertion.
            intermediate_fx.extend(d.take_pending_phase_fx());
        }
        assert_eq!(intermediate_fx, vec!["FX_DieDelay"]);
        assert!(done);
        assert_eq!(d.take_pending_phase_fx(), vec!["FX_DieFinal"]);
    }

    #[test]
    fn poll_phase_fx_does_not_double_fire_after_tick() {
        let ini = collapse_ini_from_behavior_attrs(&[(
            "FXList",
            "INITIAL FX_DieInitial\nBURST FX_DieBurst\nFINAL FX_DieFinal",
        )]);
        let mut d = HostStructureCollapseData::default();
        d.bind_ini(&ini);
        let rng = SessionRandom::default();
        d.begin(0, 5, &rng);
        assert_eq!(d.take_pending_phase_fx(), vec!["FX_DieInitial"]);
        d.poll_phase_fx(0, &rng);
        assert!(d.take_pending_phase_fx().is_empty());
        assert!(!d.tick(5, &rng, -1.0));
        assert_eq!(d.take_pending_phase_fx(), vec!["FX_DieBurst"]);
        d.poll_phase_fx(5, &rng);
        assert!(d.take_pending_phase_fx().is_empty());
    }
}
