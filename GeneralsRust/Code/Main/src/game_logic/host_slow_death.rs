//! Main-owned INI admission and compatibility facade for ordinary
//! `SlowDeathBehavior`.
//!
//! The serde-able module state, deterministic sink/destruction/midpoint clock
//! arithmetic, and local timer judgment are owned by
//! `generals_sim::object::slow_death`. This Main module intentionally keeps
//! only host input parsing (`Behavior = SlowDeathBehavior` attribute rows) and
//! definition/module selection. The owning world still draws clock randomness,
//! dispatches FX/OCL/weapons, mutates physics/positions/model state, and
//! destroys objects.

pub use generals_sim::object::slow_death::{
    msec_to_logic_frames, HostSlowDeathData, HostSlowDeathIni, HostSlowDeathPhase,
    BEGIN_MIDPOINT_RATIO, INFANTRY_DESTRUCTION_DELAY_MS, INFANTRY_SINK_DELAY_MS,
    INFANTRY_SINK_RATE_PER_SEC, INFANTRY_SLOW_DEATH_FX, SLOW_DEATH_LOGIC_FPS,
    VEHICLE_DESTRUCTION_DELAY_MS,
};
pub(crate) use generals_sim::object::slow_death::SlowDeathDeadlines;

#[cfg(test)]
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
///
/// Parsing remains Main-owned because it consumes host asset-definition rows.
/// The returned value is the sim-owned immutable module data.
pub fn slow_death_ini_from_behavior_attrs(attrs: &[(&str, &str)]) -> HostSlowDeathIni {
    let get = |key: &str| {
        attrs
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(key))
            .map(|(_, v)| *v)
    };
    let defaults = HostSlowDeathIni::default();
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
            .unwrap_or(defaults.death_types),
        probability_modifier: get("ProbabilityModifier")
            .and_then(|raw| {
                raw.split(';')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .parse::<i32>()
                    .ok()
            })
            .unwrap_or(defaults.probability_modifier)
            .max(1),
        veterancy_levels: get("VeterancyLevels")
            .and_then(|raw| {
                let tokens = flag_tokens(raw);
                generals_sim::damage::flag_parsing::parse_veterancy_level_flags_tokens(&tokens).ok()
            })
            .unwrap_or(defaults.veterancy_levels),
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
    generals_sim::damage::flag_parsing::parse_die_status_bits(&tokens).ok()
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
