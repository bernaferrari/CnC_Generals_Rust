//! Host StructureCollapseUpdate (buildings sink/collapse on death).
//!
//! C++: `StructureCollapseUpdate::onDie` → delay shudder → sink with gravity
//! damping → POST_COLLAPSE / done.
//!
//! - States: Standing → WaitingForStart → Collapsing → Done
//! - Authored/logic-stream collapse delay frames
//! - Vertical sink offset for presentation (`collapse_height_offset`)
//! - Shudder residual (horizontal noise magnitude, presentation only)
//! - Completion does not manufacture destruction; death modules own the corpse
//! - INITIAL / DELAY / BURST / FINAL FX and OCL via `doPhaseStuff`
//! - GameLogic-stream collapse delay, phase-list selection, burst selection,
//!   and burst delay draws

use generals_game_domain::math::PortableMath as _;
use game_engine::common::random_value::SessionRandom;

use serde::{Deserialize, Serialize};

/// Default collapse damping (0 = full gravity).
pub const STRUCTURE_COLLAPSE_DAMPING_DEFAULT: f32 = 0.0;
/// Default max shudder (client visual).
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
    pub fx: CollapsePhaseNames,
    pub ocl: CollapsePhaseNames,
}

impl HostStructureCollapseIni {
    pub fn has_authored_phase_fx(&self) -> bool {
        !self.fx.is_empty()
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
    /// Ordered candidates are part of the collapse continuation. Even an
    /// unresolved authored name counts toward the random selection range.
    pub fx: CollapsePhaseNames,
    pub ocl: CollapsePhaseNames,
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
            fx: CollapsePhaseNames::default(),
            ocl: CollapsePhaseNames::default(),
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

    /// Render-only tilt. The caller supplies a direction from either the
    /// physical slump or the failed supports, without changing navigation.
    pub fn lean_radians(&self) -> f32 {
        if self.state == HostStructureCollapseState::Done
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
        self.fx.clone_from(&ini.fx);
        self.ocl.clone_from(&ini.ocl);
    }

    /// Draw FX before OCL on the same world stream. Dispatch remains deferred
    /// until the world releases the mutable object borrow.
    fn do_phase_stuff(&mut self, phase: CollapsePhase, rng: &SessionRandom) {
        if let Some(name) = self.fx.draw(phase, rng) {
            self.pending_phase_fx.push(name);
        }
        if let Some(name) = self.ocl.draw(phase, rng) {
            self.pending_phase_ocl.push(name);
        }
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
        // Cheap deterministic oscillation.
        let t = frame as f32 * 0.37;
        self.shudder_x = (t.p_sin()) * self.max_shudder;
        self.shudder_z = ((t * 1.3).p_cos()) * self.max_shudder;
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
        !self.fx.is_empty()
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

/// One candidate list per collapse phase, in authored order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CollapsePhaseNames {
    pub initial: Vec<String>,
    pub delay: Vec<String>,
    pub burst: Vec<String>,
    pub final_phase: Vec<String>,
}

impl CollapsePhaseNames {
    fn is_empty(&self) -> bool {
        self.initial.is_empty() && self.delay.is_empty()
            && self.burst.is_empty() && self.final_phase.is_empty()
    }

    /// The count is always one. Even a singleton advances the RNG, while an
    /// empty phase consumes nothing. Only the selected name needs a copy.
    fn draw(&self, phase: CollapsePhase, rng: &SessionRandom) -> Option<String> {
        let names = match phase {
            CollapsePhase::Initial => &self.initial,
            CollapsePhase::Delay => &self.delay,
            CollapsePhase::Burst => &self.burst,
            CollapsePhase::Final => &self.final_phase,
        };
        let last = names.len().checked_sub(1)?;
        let index = rng.next_int(0, i32::try_from(last).unwrap_or(i32::MAX)) as usize;
        let name = names.get(index)?.trim();
        (!name.is_empty() && !name.eq_ignore_ascii_case("None")).then(|| name.to_owned())
    }

    /// Raw ObjectDefinition lists retain unresolved names. Prefer each
    /// authored phase independently, keeping typed module data for absent phases.
    fn overlay(&mut self, authored: Self) {
        for (current, names) in [
            (&mut self.initial, authored.initial),
            (&mut self.delay, authored.delay),
            (&mut self.burst, authored.burst),
            (&mut self.final_phase, authored.final_phase),
        ] {
            if !names.is_empty() {
                *current = names;
            }
        }
    }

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
        fx: parse_collapse_phase_names(attrs, "FXList"),
        ocl: parse_collapse_phase_names(attrs, "OCL"),
    }
}

fn named_fx_slots(list: &[Option<String>]) -> Vec<String> {
    list.iter()
        .filter_map(|slot| {
            let name = slot.as_deref()?.trim();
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
        if let Some(data) = guard.downcast_ref::<generals_sim::object::structure_collapse_update::StructureCollapseUpdateModuleData>()
        {
            return Some(HostStructureCollapseIni {
                min_collapse_delay: data.min_collapse_delay,
                max_collapse_delay: data.max_collapse_delay,
                min_burst_delay: data.min_burst_delay,
                max_burst_delay: data.max_burst_delay,
                collapse_damping: Some(data.collapse_damping),
                big_burst_frequency: data.big_burst_frequency,
                max_shudder: Some(data.max_shudder),
                fx: CollapsePhaseNames {
                    initial: named_fx_slots(&data.fxs[0]),
                    delay: named_fx_slots(&data.fxs[1]),
                    burst: named_fx_slots(&data.fxs[2]),
                    final_phase: named_fx_slots(&data.fxs[3]),
                },
                // Resolved ObjectCreationList values lack names. The receiving
                // ObjectDefinition supplies them during the phase merge.
                ocl: CollapsePhaseNames::default(),
            });
        }
        let body = guard
            .downcast_ref::<game_engine::common::thing::module::CapturedModuleData>()
            .map(|c| c.raw_body())
            .filter(|body| !body.is_empty());
        let mut attrs: Vec<(&str, &str)> = vec![
            ("FXList", body.or_else(|| guard.get_ini_field("FXList")).unwrap_or("")),
            ("OCL", body.or_else(|| guard.get_ini_field("OCL")).unwrap_or("")),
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

fn merge_collapse_ini(
    leftover: Option<HostStructureCollapseIni>,
    assets: Option<HostStructureCollapseIni>,
) -> Option<HostStructureCollapseIni> {
    match (leftover, assets) {
        (Some(mut ini), Some(am)) => {
            ini.fx.overlay(am.fx);
            ini.ocl.overlay(am.ocl);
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
        use game_engine::common::thing::thing_template::ModuleInfo;
        use generals_sim::object::structure_collapse_update::StructureCollapseUpdateModuleData;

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
    fn captured_phase_fields_keep_fx_and_creation_lists_distinct() {
        use game_engine::common::thing::module::{CapturedModuleData, ModuleDataHandle};
        use game_engine::common::thing::thing_template::ModuleInfo;

        let data = CapturedModuleData::new(
            "Collapse",
            String::new(),
            [
                ("FXList".into(), "INITIAL FX_Dust".into()),
                ("OCL".into(), "BURST OCL_Debris".into()),
            ]
            .into(),
        );
        let mut modules = ModuleInfo::new();
        modules.add_module_info(
            "StructureCollapseUpdate".into(),
            "Collapse".into(),
            ModuleDataHandle::new(data),
            0,
            false,
            false,
        );
        let ini = collapse_ini_from_modules(&modules).unwrap();
        assert_eq!(ini.fx.initial, ["FX_Dust"]);
        assert!(ini.fx.burst.is_empty());
        assert!(ini.ocl.initial.is_empty());
        assert_eq!(ini.ocl.burst, ["OCL_Debris"]);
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
        assert_eq!(ini.fx.initial, ["FX_StructureMediumCollapse"]);
        assert_eq!(ini.fx.delay, ["FX_StructureCollapseDelay"]);
        assert_eq!(ini.fx.burst, ["FX_StructureCollapseBurst"]);
        assert_eq!(ini.fx.final_phase, ["FX_StructureCollapseFinal"]);
        assert_eq!(
            ini.min_burst_delay,
            crate::game_logic::host_slow_death::msec_to_logic_frames(250)
        );
    }

    #[test]
    fn receiving_definition_phase_names_override_lossy_resolved_slots() {
        let leftover = collapse_ini_from_behavior_attrs(&[
            ("FXList", "INITIAL FX_Known\nBURST FX_TypedBurst"),
            ("OCL", "DELAY OCL_TypedDelay"),
        ]);
        let definition = collapse_ini_from_behavior_attrs(&[
            ("FXList", "INITIAL FX_UnresolvedButAuthored FX_Known"),
            ("OCL", "INITIAL OCL_UnresolvedButAuthored"),
        ]);
        let merged = merge_collapse_ini(Some(leftover), Some(definition)).unwrap();
        assert_eq!(merged.fx.burst, ["FX_TypedBurst"]);
        assert_eq!(merged.ocl.delay, ["OCL_TypedDelay"]);
        assert_eq!(
            merged.fx.initial,
            vec![
                "FX_UnresolvedButAuthored".to_string(),
                "FX_Known".to_string()
            ]
        );
        assert_eq!(
            merged.ocl.initial,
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
            ini.fx.initial,
            vec!["FX_InitialA".to_string(), "FX_InitialB".to_string()]
        );
        assert_eq!(
            ini.ocl.initial,
            vec!["OCL_InitialA".to_string(), "OCL_InitialB".to_string()]
        );
        assert_eq!(ini.fx.burst, vec!["FX_Burst".to_string()]);
        assert_eq!(ini.ocl.final_phase, vec!["OCL_Final".to_string()]);

        let rng = SessionRandom::default();
        // C++ doPhaseStuff performs the FX list draw before the OCL list draw,
        // even when each phase count is its fixed default of one.
        rng.script_int(0, 1, 1);
        rng.script_int(0, 1, 0);
        let mut data = HostStructureCollapseData::default();
        data.bind_ini(&ini);
        data.begin(0, 0, &rng);
        assert_eq!(data.take_pending_phase_fx(), vec!["FX_InitialB"]);
        assert_eq!(data.take_pending_phase_ocl(), vec!["OCL_InitialA"]);
        assert_eq!(rng.script_remaining(), 0);
    }

    #[test]
    fn saved_phase_lists_and_queued_effects_resume_without_redrawing() {
        let ini = collapse_ini_from_behavior_attrs(&[
            ("FXList", "INITIAL FX_A FX_B\nBURST FX_Only"),
            ("OCL", "INITIAL OCL_Only\nBURST OCL_A OCL_B"),
        ]);
        let rng = SessionRandom::default();
        rng.script_int(0, 1, 1);
        rng.script_int(0, 0, 0);
        rng.script_int(0, 0, 0);
        rng.script_int(0, 1, 1);
        rng.script_int(0, 1, 0);
        let mut data = HostStructureCollapseData::default();
        data.bind_ini(&ini);
        data.begin(0, 1, &rng);
        assert_eq!(rng.script_remaining(), 3);
        let bytes = generals_save::codec::encode(&data).unwrap();
        let mut resumed: HostStructureCollapseData =
            generals_save::codec::decode_exact(&bytes).unwrap();
        assert_eq!(resumed.fx, ini.fx);
        assert_eq!(resumed.ocl, ini.ocl);
        resumed.queue_phase_initial(&rng);
        resumed.do_phase_stuff(CollapsePhase::Delay, &rng);
        assert_eq!(rng.script_remaining(), 3, "played and empty phases consume no draws");
        resumed.do_phase_stuff(CollapsePhase::Burst, &rng);
        assert_eq!(resumed.take_pending_phase_fx(), ["FX_B", "FX_Only"]);
        assert_eq!(resumed.take_pending_phase_ocl(), ["OCL_Only", "OCL_B"]);
        assert_eq!(rng.script_remaining(), 1);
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
