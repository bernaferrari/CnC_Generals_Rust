//! World-owned CountermeasuresBehavior state and volley scheduling.
//!
//! C++ `CountermeasuresBehavior::reportMissileForCountermeasures` rolls
//! `GameLogicRandomValueReal(0,1) < m_evasionRate`, then sets projectile
//! `framesTillDecoyed` (MissileDecoyDelay 200 ms → 6f). Volleys launch later
//! from `update` while airborne. Diverted missiles seek the closest flare of
//! the newest volley and deal no detonation damage.
//!
//! Retail pack:
//! - EvasionRate **30%**
//! - VolleySize **4** × NumberOfVolleys **5** = **20** (Raptor ModuleTag_11).
//!   Comanche / Aurora use **3** volleys (12 flares).
//! - ReloadTime **0** → airfield-only reload (MustReloadAtAirfield).
//! - DelayBetweenVolleys **1000** ms → 30f; ReactionLaunchLatency **0**.
//! - VolleyArcAngle **90°**, VolleyVelocityFactor **2.0**.

use generals_game_domain::ObjectId;
use game_engine::common::random_value::SessionRandom;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const UPGRADE_AMERICA_COUNTERMEASURES: &str = "Upgrade_AmericaCountermeasures";

/// Retail FlareTemplateName residual.
pub const FLARE_TEMPLATE_NAME: &str = "CountermeasureFlare";
/// Retail FlareBoneBaseName residual.
pub const FLARE_BONE_BASE_NAME: &str = "Flare";
/// Retail CountermeasureFlare LifetimeUpdate Min/MaxLifetime = 3000 ms → 90f @ 30 FPS.
pub const FLARE_LIFETIME_MS: u32 = 3_000;
pub const FLARE_LIFETIME_FRAMES: u32 = (FLARE_LIFETIME_MS * 30).div_ceil(1000);
/// Retail CountermeasureFlare body residual.
pub const FLARE_MAX_HEALTH: f32 = 1.0;

/// Retail VolleySize residual (Raptor ModuleTag_11).
pub const VOLLEY_SIZE: u32 = 4;
/// Retail NumberOfVolleys residual (Raptor = 5; Comanche/Aurora often 3).
pub const NUMBER_OF_VOLLEYS: u32 = 5;
/// Available countermeasures at full load: volley_size * number_of_volleys.
pub const FULL_LOAD_COUNTERMEASURES: u32 = VOLLEY_SIZE * NUMBER_OF_VOLLEYS; // 20

/// Retail EvasionRate residual (30%).
pub const EVASION_RATE: f32 = 0.30;
/// Retail EvasionRate percent string residual.
pub const EVASION_RATE_STR: &str = "30%";

/// Retail DelayBetweenVolleys residual msec.
pub const DELAY_BETWEEN_VOLLEYS_MS: u32 = 1_000;
/// DelayBetweenVolleys frames residual (1000 ms → 30).
pub const DELAY_BETWEEN_VOLLEYS_FRAMES: u32 = 30;

/// Retail MissileDecoyDelay residual msec.
pub const MISSILE_DECOY_DELAY_MS: u32 = 200;
/// MissileDecoyDelay frames residual (200 ms → 6).
pub const MISSILE_DECOY_DELAY_FRAMES: u32 = 6;

/// Retail ReactionLaunchLatency residual msec (0 → immediate first volley residual).
pub const REACTION_LAUNCH_LATENCY_MS: u32 = 0;

/// Retail ReloadTime residual msec (0 → airfield-only reload residual).
pub const RELOAD_TIME_MS: u32 = 0;
/// Retail MustReloadAtAirfield residual (America air CountermeasuresBehavior).
pub const MUST_RELOAD_AT_AIRFIELD: bool = true;

/// Retail VolleyArcAngle residual degrees.
pub const VOLLEY_ARC_ANGLE_DEG: f32 = 90.0;
/// Retail VolleyVelocityFactor residual.
pub const VOLLEY_VELOCITY_FACTOR: f32 = 2.0;

/// Per-aircraft countermeasures residual state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AircraftCountermeasures {
    pub available: u32,
    pub active: u32,
    pub incoming_missiles: u32,
    pub diverted_missiles: u32,
    pub volleys_fired: u32,
    /// C++ `m_reactionFrame`. Meaningful when `reaction_armed`.
    #[serde(default)]
    pub reaction_frame: u32,
    /// Distinguishes an armed reaction at frame 0 from C++'s 0=unset.
    #[serde(default)]
    pub reaction_armed: bool,
    /// C++ `m_nextVolleyFrame`. 0 = no continuation volley scheduled.
    #[serde(default)]
    pub next_volley_frame: u32,
    /// Per-airframe `NumberOfVolleys` (Raptor 5, Comanche/Aurora 3).
    #[serde(default = "default_number_of_volleys")]
    pub number_of_volleys: u32,
    /// C++ `m_counterMeasures` (newest at the back).
    #[serde(default)]
    pub flare_ids: Vec<ObjectId>,
}

fn default_number_of_volleys() -> u32 {
    NUMBER_OF_VOLLEYS
}

impl Default for AircraftCountermeasures {
    fn default() -> Self {
        Self::full_load_with_volleys(NUMBER_OF_VOLLEYS)
    }
}

impl AircraftCountermeasures {
    pub fn full_load() -> Self {
        Self::full_load_with_volleys(NUMBER_OF_VOLLEYS)
    }

    pub fn full_load_with_volleys(number_of_volleys: u32) -> Self {
        let n = number_of_volleys.max(1);
        Self {
            available: VOLLEY_SIZE.saturating_mul(n),
            active: 0,
            incoming_missiles: 0,
            diverted_missiles: 0,
            volleys_fired: 0,
            reaction_frame: 0,
            reaction_armed: false,
            next_volley_frame: 0,
            number_of_volleys: n,
            flare_ids: Vec::new(),
        }
    }

    pub fn full_load_count(&self) -> u32 {
        VOLLEY_SIZE.saturating_mul(self.number_of_volleys.max(1))
    }

    /// C++ `reloadCountermeasures` (CountermeasuresBehavior.cpp:265-270).
    /// It replenishes only the unlaunched inventory and clears the reload timer;
    /// already-launched flares remain valid diversion objects until their own
    /// objects expire. Host `volleys_fired` is diagnostic bookkeeping, not a
    /// launch authorization counter, so it is intentionally not reset here.
    pub fn reload_at_airfield(&mut self) {
        self.available = self.full_load_count();
    }

    /// True when any flares remain (available or currently active residual).
    pub fn has_flares(&self) -> bool {
        self.available.saturating_add(self.active) > 0
    }
}

/// Retail `NumberOfVolleys` for an airframe template.
/// Raptor ModuleTag_11 = 5; Comanche / Aurora = 3.
pub fn number_of_volleys_for_template(template_name: &str) -> u32 {
    let n = template_name.to_ascii_lowercase();
    if n.contains("comanche") || n.contains("aurora") {
        3
    } else {
        NUMBER_OF_VOLLEYS
    }
}

/// C++ `LOCOMOTORSET_SUPERSONIC` gate (Weapon.cpp:1148-1149).
pub fn victim_locomotor_is_supersonic(locomotor_set: Option<&str>) -> bool {
    // Weapon.cpp compares the current locomotor set enum to
    // LOCOMOTORSET_SUPERSONIC; the host token is that exact enum residual.
    locomotor_set == Some("SET_SUPERSONIC")
}

/// A flare queued for creation by the receiving world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingCountermeasureFlareSpawn {
    pub aircraft_id: ObjectId,
    pub frame: u32,
    pub volley_index: u32,
}

/// Aircraft and pending flares for one simulation world.
#[derive(Debug, Default)]
pub struct CountermeasuresRegistry {
    states: BTreeMap<ObjectId, AircraftCountermeasures>,
    total_reports: u32,
    total_diverts: u32,
    total_reloads: u32,
    pub flares_spawned: u32,
    pending_flare_spawns: Vec<PendingCountermeasureFlareSpawn>,
}

impl CountermeasuresRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.states.clear();
        self.total_reports = 0;
        self.total_diverts = 0;
        self.total_reloads = 0;
        self.flares_spawned = 0;
        self.pending_flare_spawns.clear();
    }

    /// Drain pending CountermeasureFlare spawn residuals.
    pub fn take_pending_flare_spawns(&mut self) -> Vec<PendingCountermeasureFlareSpawn> {
        std::mem::take(&mut self.pending_flare_spawns)
    }

    pub fn record_flare_spawned(&mut self, n: u32) {
        self.flares_spawned = self.flares_spawned.saturating_add(n);
    }

    /// The behavior leaves with its aircraft. Spawned flares still have
    /// their own lifetime (CountermeasuresBehavior.cpp:81).
    pub fn retire_aircraft(&mut self, aircraft_id: ObjectId) {
        self.states.remove(&aircraft_id);
        self.pending_flare_spawns.retain(|flare| flare.aircraft_id != aircraft_id);
    }

    /// An old flare may outlive its aircraft. Retire only the matching flare
    /// from this aircraft's current volley history.
    pub fn retire_flare(&mut self, aircraft_id: ObjectId, flare_id: ObjectId) {
        if let Some(state) = self.states.get_mut(&aircraft_id) {
            let before = state.flare_ids.len();
            state.flare_ids.retain(|id| *id != flare_id);
            if state.flare_ids.len() != before {
                state.active = state.active.saturating_sub(1);
            }
        }
    }

    /// C++ update-time `m_counterMeasures` validation
    /// (CountermeasuresBehavior.cpp:199-212). Missing objects are erased and
    /// each removal decrements active flare bookkeeping; objects that still
    /// exist are not screened by health or death state.
    pub fn validate_countermeasure_objects(
        &mut self,
        aircraft_id: ObjectId,
        mut object_exists: impl FnMut(ObjectId) -> bool,
    ) {
        let Some(st) = self.states.get_mut(&aircraft_id) else {
            return;
        };
        let mut missing = 0u32;
        st.flare_ids.retain(|flare_id| {
            if object_exists(*flare_id) {
                true
            } else {
                missing = missing.saturating_add(1);
                false
            }
        });
        st.active = st.active.saturating_sub(missing);
    }

    /// Record a spawned flare id (C++ `m_counterMeasures.push_back`).
    pub fn record_flare_id(&mut self, aircraft_id: ObjectId, flare_id: ObjectId) {
        self.ensure(aircraft_id).flare_ids.push(flare_id);
    }

    pub fn aircraft_ids(&self) -> Vec<ObjectId> {
        // Keep the same stable object order when allocating new flares.
        self.states.keys().copied().collect()
    }

    /// Snapshot remaining same-frame flare spawns (host queues; C++ creates inline).
    pub fn pending_flare_spawns(&self) -> &[PendingCountermeasureFlareSpawn] {
        &self.pending_flare_spawns
    }

    /// Replace the flare registry entry without `ensure()` rebuilding a full load.
    pub fn restore_state(&mut self, aircraft_id: ObjectId, state: AircraftCountermeasures) {
        self.states.insert(aircraft_id, state);
    }

    pub fn restore_pending_flare_spawns(&mut self, pending: Vec<PendingCountermeasureFlareSpawn>) {
        self.pending_flare_spawns = pending;
    }

    pub fn ensure(&mut self, aircraft_id: ObjectId) -> &mut AircraftCountermeasures {
        self.states
            .entry(aircraft_id)
            .or_insert_with(AircraftCountermeasures::full_load)
    }

    pub fn ensure_for_template(
        &mut self,
        aircraft_id: ObjectId,
        template_name: &str,
    ) -> &mut AircraftCountermeasures {
        let n = number_of_volleys_for_template(template_name);
        self.states
            .entry(aircraft_id)
            .or_insert_with(|| AircraftCountermeasures::full_load_with_volleys(n))
    }

    pub fn get(&self, aircraft_id: ObjectId) -> Option<&AircraftCountermeasures> {
        self.states.get(&aircraft_id)
    }

    pub fn reload_at_airfield(&mut self, aircraft_id: ObjectId) {
        self.ensure(aircraft_id).reload_at_airfield();
        self.total_reloads = self.total_reloads.saturating_add(1);
    }

    pub fn total_reports(&self) -> u32 {
        self.total_reports
    }

    pub fn total_diverts(&self) -> u32 {
        self.total_diverts
    }

    pub fn total_reloads(&self) -> u32 {
        self.total_reloads
    }
}

/// True when aircraft has Countermeasures upgrade residual tag.
#[inline]
pub fn aircraft_has_countermeasures_upgrade(
    applied_upgrades: &std::collections::HashSet<String>,
) -> bool {
    // CountermeasuresBehavior is upgrade-muxed by the authored TriggeredBy
    // upgrade identity. A substring match would incorrectly activate the module
    // for unrelated or non-retail upgrade names.
    applied_upgrades
        .iter()
        .any(|u| u == UPGRADE_AMERICA_COUNTERMEASURES)
}

/// C++ `reportMissileForCountermeasures`: increment incoming, roll evasion,
/// arm reaction. Does **not** consume flares or spawn a volley.
///
/// Returns `true` when the missile is marked for delayed diversion
/// (`setFramesTillCountermeasureDiversionOccurs`).
pub fn report_missile_for_countermeasures(
    reg: &mut CountermeasuresRegistry,
    aircraft_id: ObjectId,
    projectile_id: ObjectId,
    frame: u32,
    has_upgrade: bool,
    random: &SessionRandom,
) -> bool {
    report_missile_for_countermeasures_named(
        reg,
        aircraft_id,
        projectile_id,
        frame,
        has_upgrade,
        None,
        random,
    )
}

pub fn report_missile_for_countermeasures_named(
    reg: &mut CountermeasuresRegistry,
    aircraft_id: ObjectId,
    projectile_id: ObjectId,
    frame: u32,
    has_upgrade: bool,
    template_name: Option<&str>,
    random: &SessionRandom,
) -> bool {
    if !has_upgrade {
        return false;
    }
    reg.total_reports = reg.total_reports.saturating_add(1);
    let st = match template_name {
        Some(name) => reg.ensure_for_template(aircraft_id, name),
        None => reg.ensure(aircraft_id),
    };
    st.incoming_missiles = st.incoming_missiles.saturating_add(1);
    if !st.has_flares() {
        return false;
    }
    // CountermeasuresBehavior.cpp:102 consumes exactly one logic-stream real
    // for every admitted missile while any flare remains, whether the roll
    // diverts or not. The draw must come from the firing match's session
    // stream in Weapon.cpp launch order; object/frame reseeding is not replay
    // compatible and does not perturb later logic draws.
    let roll = random.next_real(0.0, 1.0);
    if roll >= EVASION_RATE {
        return false;
    }
    st.diverted_missiles = st.diverted_missiles.saturating_add(1);
    if st.active == 0 && !st.reaction_armed {
        st.reaction_frame = frame.saturating_add(REACTION_LAUNCH_LATENCY_MS);
        st.reaction_armed = true;
    }
    reg.total_diverts = reg.total_diverts.saturating_add(1);
    let _ = projectile_id;
    true
}

/// Back-compat name for C++ report (no flare consume).
pub fn try_divert_missile(
    reg: &mut CountermeasuresRegistry,
    aircraft_id: ObjectId,
    projectile_id: ObjectId,
    frame: u32,
    has_upgrade: bool,
    random: &SessionRandom,
) -> bool {
    report_missile_for_countermeasures(
        reg,
        aircraft_id,
        projectile_id,
        frame,
        has_upgrade,
        random,
    )
}

/// C++ `CountermeasuresBehavior::launchVolley` — queue `VolleySize` flare spawns.
fn launch_volley(reg: &mut CountermeasuresRegistry, aircraft_id: ObjectId, frame: u32) {
    let st = reg.ensure(aircraft_id);
    let flares = st.available.min(VOLLEY_SIZE);
    if flares == 0 {
        return;
    }
    st.available = st.available.saturating_sub(flares);
    st.active = st.active.saturating_add(flares);
    st.volleys_fired = st.volleys_fired.saturating_add(1);
    for vi in 0..flares {
        reg.pending_flare_spawns
            .push(PendingCountermeasureFlareSpawn {
                aircraft_id,
                frame,
                volley_index: vi,
            });
    }
}

/// C++ `CountermeasuresBehavior::update` volley timers (airborne only).
pub fn update_countermeasures(
    reg: &mut CountermeasuresRegistry,
    aircraft_id: ObjectId,
    now: u32,
    airborne: bool,
) {
    let (available, reaction, reaction_armed, next) = {
        let Some(st) = reg.states.get(&aircraft_id) else {
            return;
        };
        (
            st.available,
            st.reaction_frame,
            st.reaction_armed,
            st.next_volley_frame,
        )
    };
    if !airborne || available == 0 {
        return;
    }
    if reaction_armed && reaction == now {
        launch_volley(reg, aircraft_id, now);
        if let Some(st) = reg.states.get_mut(&aircraft_id) {
            st.next_volley_frame = now.saturating_add(DELAY_BETWEEN_VOLLEYS_FRAMES);
            st.reaction_frame = 0;
            st.reaction_armed = false;
        }
    }
    let next = reg
        .states
        .get(&aircraft_id)
        .map(|s| s.next_volley_frame)
        .unwrap_or(next);
    if next != 0 && next == now {
        launch_volley(reg, aircraft_id, now);
        if let Some(st) = reg.states.get_mut(&aircraft_id) {
            st.next_volley_frame = now.saturating_add(DELAY_BETWEEN_VOLLEYS_FRAMES);
        }
    }
}

/// C++ `launchVolley` facing-rotated motive (host XZ = C++ XY).
/// `ratio = i/(size-1)*2-1`, `angle = ratio * 90°`, scale by
/// `(vel < 1 ? -10 : vel) * VolleyVelocityFactor`.
pub fn flare_volley_motive_force(
    facing_xz: (f32, f32),
    volley_index: u32,
    volley_size: u32,
    speed: f32,
) -> (f32, f32, f32) {
    let size = volley_size.max(1);
    let ratio = if size > 1 {
        (volley_index as f32) / ((size - 1) as f32) * 2.0 - 1.0
    } else {
        0.0
    };
    let angle = ratio * VOLLEY_ARC_ANGLE_DEG.to_radians();
    let (sin_a, cos_a) = angle.sin_cos();
    let (dx, dz) = facing_xz;
    let len = (dx * dx + dz * dz).sqrt();
    let (dx, dz) = if len > 1.0e-6 {
        (dx / len, dz / len)
    } else {
        (1.0, 0.0)
    };
    let rx = dx * cos_a - dz * sin_a;
    let rz = dx * sin_a + dz * cos_a;
    let velocity = if speed < 1.0 { -10.0 } else { speed };
    let scale = velocity * VOLLEY_VELOCITY_FACTOR;
    (rx * scale, 0.0, rz * scale)
}

/// C++ `calculateCountermeasureToDivertTo` newest-volley diversion selection.
/// The selection rule is owned by generals-sim; this adapter supplies the
/// receiving registry's recorded flare IDs and caller-resolved object facts.
pub fn calculate_countermeasure_to_divert_to(
    reg: &CountermeasuresRegistry,
    aircraft_id: ObjectId,
    aircraft_xz: (f32, f32),
    flare_xz: &[(ObjectId, f32, f32)],
) -> Option<ObjectId> {
    let st = reg.get(aircraft_id)?;
    super::countermeasure_diversion::select_newest_volley_countermeasure(
        &st.flare_ids,
        VOLLEY_SIZE,
        aircraft_xz,
        flare_xz,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn retiring_an_aircraft_releases_its_state_without_affecting_a_reused_id() {
        let mut world = CountermeasuresRegistry::new();
        let mut peer = CountermeasuresRegistry::new();
        let aircraft = ObjectId(7);
        let retired_flare = ObjectId(70);
        let new_flare = ObjectId(71);
        launch_volley(&mut world, aircraft, 3);
        launch_volley(&mut peer, aircraft, 3);
        world.record_flare_id(aircraft, retired_flare);

        world.retire_aircraft(aircraft);
        assert!(world.get(aircraft).is_none());
        assert!(world.pending_flare_spawns().is_empty());
        assert_eq!(peer.get(aircraft).unwrap().active, VOLLEY_SIZE);
        assert_eq!(peer.pending_flare_spawns().len(), VOLLEY_SIZE as usize);

        launch_volley(&mut world, aircraft, 4);
        world.record_flare_id(aircraft, new_flare);
        world.retire_flare(aircraft, retired_flare);
        assert_eq!(world.get(aircraft).unwrap().active, VOLLEY_SIZE);
        assert_eq!(world.get(aircraft).unwrap().flare_ids, [new_flare]);
        world.retire_flare(aircraft, new_flare);
        world.retire_flare(aircraft, new_flare);
        assert_eq!(world.get(aircraft).unwrap().active, VOLLEY_SIZE - 1);
    }


    #[test]
    fn countermeasures_constant_matrix() {
        assert_eq!(FLARE_TEMPLATE_NAME, "CountermeasureFlare");
        assert_eq!(FLARE_BONE_BASE_NAME, "Flare");
        assert_eq!(FLARE_LIFETIME_FRAMES, 90);
        assert_eq!(VOLLEY_SIZE, 4);
        assert_eq!(NUMBER_OF_VOLLEYS, 5);
        assert_eq!(FULL_LOAD_COUNTERMEASURES, 20);
        assert!((EVASION_RATE - 0.30).abs() < 1e-6);
        assert_eq!(EVASION_RATE_STR, "30%");
        assert_eq!(DELAY_BETWEEN_VOLLEYS_MS, 1_000);
        assert_eq!(DELAY_BETWEEN_VOLLEYS_FRAMES, 30);
        assert_eq!(MISSILE_DECOY_DELAY_MS, 200);
        assert_eq!(MISSILE_DECOY_DELAY_FRAMES, 6);
        assert_eq!(REACTION_LAUNCH_LATENCY_MS, 0);
        assert_eq!(RELOAD_TIME_MS, 0);
        assert!(MUST_RELOAD_AT_AIRFIELD);
        assert!((VOLLEY_ARC_ANGLE_DEG - 90.0).abs() < 1e-3);
        assert!((VOLLEY_VELOCITY_FACTOR - 2.0).abs() < 1e-3);
        assert_eq!(
            UPGRADE_AMERICA_COUNTERMEASURES,
            "Upgrade_AmericaCountermeasures"
        );
    }

    #[test]
    fn diversion_requires_upgrade_and_flares() {
        let random = SessionRandom::default();
        let mut reg = CountermeasuresRegistry::new();
        let air = ObjectId(1);
        let proj = ObjectId(99);
        assert!(!try_divert_missile(&mut reg, air, proj, 1, false, &random));
        // With upgrade: some frames divert (30%). Exhaust flares.
        let mut any = false;
        for f in 0..200u32 {
            if try_divert_missile(&mut reg, air, ObjectId(100 + f), f, true, &random) {
                any = true;
            }
        }
        assert!(any, "expected some diversions at 30% over 200 rolls");
        assert!(reg.total_reports() > 0);
        assert!(reg.total_diverts() > 0);
        // Exhaust remaining by force-zero available.
        if let Some(st) = reg.states.get_mut(&ObjectId(1)) {
            st.available = 0;
            st.active = 0;
        }
        assert!(!try_divert_missile(
            &mut reg,
            air,
            ObjectId(9999),
            999,
            true,
            &random,
        ));
    }

    #[test]
    fn countermeasures_residual_missing_flare_cleanup_erases_id_and_decrements_active() {
        let mut reg = CountermeasuresRegistry::new();
        let air = ObjectId(21);
        {
            let st = reg.ensure(air);
            st.active = 2;
            st.flare_ids = vec![ObjectId(91), ObjectId(92), ObjectId(93)];
        }
        reg.validate_countermeasure_objects(air, |id| id != ObjectId(92));
        let st = reg.get(air).unwrap();
        assert_eq!(st.flare_ids, vec![ObjectId(91), ObjectId(93)]);
        assert_eq!(st.active, 1);
    }

    #[test]
    fn countermeasures_residual_aircraft_update_ids_are_deterministic_object_order() {
        let mut reg = CountermeasuresRegistry::new();
        reg.ensure(ObjectId(30));
        reg.ensure(ObjectId(10));
        reg.ensure(ObjectId(20));
        assert_eq!(
            reg.aircraft_ids(),
            vec![ObjectId(10), ObjectId(20), ObjectId(30)]
        );
    }

    #[test]
    fn countermeasures_residual_evasion_roll_consumes_session_logic_stream_in_launch_order() {
        let random = SessionRandom::default();
        let mut reg = CountermeasuresRegistry::new();
        let air = ObjectId(11);

        for projectile in [ObjectId(50), ObjectId(51)] {
            let mut expected_stream = random.snapshot();
            let expected_roll = expected_stream.next_real(0.0, 1.0);
            let diverted = report_missile_for_countermeasures(
                &mut reg,
                air,
                projectile,
                70,
                true,
                &random,
            );
            assert_eq!(diverted, expected_roll < EVASION_RATE);
            assert_eq!(random.seed_words(), expected_stream.seed_words());
        }
    }

    #[test]
    fn countermeasures_residual_evasion_roll_exact_probability_boundary_uses_less_than() {
        let random = SessionRandom::default();
        // For retail EvasionRate=30% in the C++ ADC/f32 pipeline, raw draw
        // 0x4cccccbf maps just below 0.3 while 0x4cccccc0 maps exactly to the
        // same f32 as INI parsePercentToReal(30%). C++ uses `<`, not `<=`.
        random.script_raw([0x4ccc_ccbf, 0x4ccc_ccc0]);
        let mut reg = CountermeasuresRegistry::new();
        let air = ObjectId(12);
        assert!(report_missile_for_countermeasures(
            &mut reg,
            air,
            ObjectId(60),
            70,
            true,
            &random,
        ));
        assert!(!report_missile_for_countermeasures(
            &mut reg,
            air,
            ObjectId(61),
            70,
            true,
            &random,
        ));
    }

    #[test]
    fn countermeasures_residual_evasion_roll_is_not_consumed_without_upgrade_or_flares() {
        let random = SessionRandom::default();
        let mut reg = CountermeasuresRegistry::new();
        let air = ObjectId(13);
        let before = random.seed_words();
        assert!(!report_missile_for_countermeasures(
            &mut reg,
            air,
            ObjectId(70),
            70,
            false,
            &random,
        ));
        assert_eq!(random.seed_words(), before);

        let mut expected_after_one = random.snapshot();
        let _ = expected_after_one.next_real(0.0, 1.0);
        let _ = report_missile_for_countermeasures(
            &mut reg,
            air,
            ObjectId(71),
            70,
            true,
            &random,
        );
        let after_first = random.seed_words();
        assert_eq!(after_first, expected_after_one.seed_words());
        reg.states.get_mut(&air).unwrap().available = 0;
        reg.states.get_mut(&air).unwrap().active = 0;
        assert!(!report_missile_for_countermeasures(
            &mut reg,
            air,
            ObjectId(72),
            71,
            true,
            &random,
        ));
        assert_eq!(random.seed_words(), after_first);
    }

    #[test]
    fn airfield_reload_restores_full_load() {
        let mut reg = CountermeasuresRegistry::new();
        let air = ObjectId(7);
        {
            let st = reg.ensure(air);
            st.available = 0;
            st.volleys_fired = 5;
        }
        assert_eq!(reg.get(air).map(|s| s.available), Some(0));
        reg.states.get_mut(&air).unwrap().active = 2;
        reg.states.get_mut(&air).unwrap().flare_ids = vec![ObjectId(80), ObjectId(81)];
        reg.reload_at_airfield(air);
        assert_eq!(
            reg.get(air).map(|s| s.available),
            Some(FULL_LOAD_COUNTERMEASURES)
        );
        assert_eq!(reg.get(air).map(|s| s.active), Some(2));
        assert_eq!(
            reg.get(air).map(|s| s.flare_ids.as_slice()),
            Some(&[ObjectId(80), ObjectId(81)][..]),
            "reloadCountermeasures must not invalidate live flare objects"
        );
        assert_eq!(reg.total_reloads(), 1);
    }

    #[test]
    fn upgrade_tag_detects_countermeasures() {
        let mut s = HashSet::new();
        assert!(!aircraft_has_countermeasures_upgrade(&s));
        s.insert("Upgrade_NotCountermeasuresButSimilar".to_string());
        assert!(!aircraft_has_countermeasures_upgrade(&s));
        s.clear();
        s.insert(UPGRADE_AMERICA_COUNTERMEASURES.to_string());
        assert!(aircraft_has_countermeasures_upgrade(&s));
    }

    #[test]
    fn report_does_not_consume_flares() {
        let random = SessionRandom::default();
        let mut reg = CountermeasuresRegistry::new();
        let air = ObjectId(1);
        let mut diverted = 0u32;
        for f in 0..80u32 {
            if report_missile_for_countermeasures(
                &mut reg,
                air,
                ObjectId(200 + f),
                f,
                true,
                &random,
            ) {
                diverted += 1;
            }
        }
        assert!(diverted > 0);
        let st = reg.get(air).unwrap();
        assert_eq!(st.available, FULL_LOAD_COUNTERMEASURES);
        assert_eq!(st.active, 0);
        assert_eq!(st.volleys_fired, 0);
        assert!(st.reaction_armed);
        assert!(reg.take_pending_flare_spawns().is_empty());
    }

    #[test]
    fn airborne_update_launches_timed_volleys() {
        let random = SessionRandom::default();
        let mut reg = CountermeasuresRegistry::new();
        let air = ObjectId(3);
        // Force a diverted report at frame 10.
        let mut frame = 10u32;
        let mut ok = false;
        for i in 0..64u32 {
            if report_missile_for_countermeasures(
                &mut reg,
                air,
                ObjectId(300 + i),
                frame,
                true,
                &random,
            ) {
                ok = true;
                break;
            }
            frame += 1;
        }
        assert!(ok);
        let reaction = reg.get(air).unwrap().reaction_frame;
        assert_eq!(reaction, frame);
        // Extra evaded missiles must not dump extra volleys.
        let _ = report_missile_for_countermeasures(
            &mut reg,
            air,
            ObjectId(400),
            frame,
            true,
            &random,
        );
        update_countermeasures(&mut reg, air, reaction, false);
        assert!(reg.take_pending_flare_spawns().is_empty());
        update_countermeasures(&mut reg, air, reaction, true);
        let first = reg.take_pending_flare_spawns();
        assert_eq!(first.len(), VOLLEY_SIZE as usize);
        let st = reg.get(air).unwrap();
        assert_eq!(st.available, FULL_LOAD_COUNTERMEASURES - VOLLEY_SIZE);
        assert_eq!(st.volleys_fired, 1);
        assert_eq!(st.reaction_frame, 0);
        assert_eq!(
            st.next_volley_frame,
            reaction + DELAY_BETWEEN_VOLLEYS_FRAMES
        );
        let next_volley_frame = st.next_volley_frame;
        update_countermeasures(&mut reg, air, next_volley_frame, true);
        let second = reg.take_pending_flare_spawns();
        assert_eq!(second.len(), VOLLEY_SIZE as usize);
        assert_eq!(
            reg.get(air).unwrap().available,
            FULL_LOAD_COUNTERMEASURES - 2 * VOLLEY_SIZE
        );
    }

    #[test]
    fn comanche_and_aurora_use_three_volleys() {
        assert_eq!(number_of_volleys_for_template("AmericaJetRaptor"), 5);
        assert_eq!(number_of_volleys_for_template("AmericaVehicleComanche"), 3);
        assert_eq!(number_of_volleys_for_template("AmericaJetAurora"), 3);
        let mut reg = CountermeasuresRegistry::new();
        let air = ObjectId(8);
        let st = reg.ensure_for_template(air, "AmericaVehicleComanche");
        assert_eq!(st.available, 12);
        assert_eq!(st.number_of_volleys, 3);
    }

    #[test]
    fn flare_motive_is_ninety_degree_fan() {
        let (x0, y0, z0) = flare_volley_motive_force((1.0, 0.0), 0, 4, 20.0);
        let (x1, _, z1) = flare_volley_motive_force((1.0, 0.0), 1, 4, 20.0);
        let (x3, _, z3) = flare_volley_motive_force((1.0, 0.0), 3, 4, 20.0);
        assert!((y0).abs() < 1e-5);
        // i=0 → -90° from +X → -Z at 40.
        assert!((x0).abs() < 1e-4);
        assert!((z0 + 40.0).abs() < 1e-3);
        // i=3 → +90° from +X → +Z at 40.
        assert!((x3).abs() < 1e-4);
        assert!((z3 - 40.0).abs() < 1e-3);
        // Hover uses -10 * 2 = -20 along facing (straight back).
        let (hx, _, hz) = flare_volley_motive_force((1.0, 0.0), 0, 1, 0.2);
        assert!((hx + 20.0).abs() < 1e-3);
        assert!(hz.abs() < 1e-4);
        let _ = (x1, z1);
    }

    #[test]
    fn divert_uses_newest_resolvable_volley_flare_before_distance() {
        let mut reg = CountermeasuresRegistry::new();
        let air = ObjectId(1);
        {
            let st = reg.ensure(air);
            st.flare_ids = vec![
                ObjectId(10),
                ObjectId(11),
                ObjectId(12),
                ObjectId(13),
                ObjectId(20),
                ObjectId(21),
                ObjectId(22),
                ObjectId(23),
            ];
        }
        let flares = [
            (ObjectId(10), 0.0, 0.0),
            (ObjectId(20), 100.0, 0.0),
            (ObjectId(21), 1.0, 0.0),
            (ObjectId(22), 50.0, 0.0),
            (ObjectId(23), 8.0, 0.0),
        ];
        let id = calculate_countermeasure_to_divert_to(&reg, air, (0.0, 0.0), &flares);
        // CountermeasuresBehavior.cpp:143-165 walks the newest volley in
        // reverse, but the shipped loop does not decrement its iterator after
        // a successful object lookup. The newest resolvable flare therefore
        // wins even though the older ObjectId(21) is closer.
        assert_eq!(id, Some(ObjectId(23)));
    }

    #[test]
    fn supersonic_gate_matches_set_token() {
        assert!(victim_locomotor_is_supersonic(Some("SET_SUPERSONIC")));
        assert!(!victim_locomotor_is_supersonic(Some("SET_NORMAL")));
        assert!(!victim_locomotor_is_supersonic(Some("SET_NOT_SUPERSONIC")));
        assert!(!victim_locomotor_is_supersonic(None));
    }
}
