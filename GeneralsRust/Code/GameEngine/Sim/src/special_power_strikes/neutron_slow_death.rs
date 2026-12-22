//! Host NeutronMissileSlowDeathUpdate / NeutronMissileSlowDeathBehavior residual.
//!
//! C++ file: `NeutronMissileSlowDeathUpdate.cpp` (class NeutronMissileSlowDeathBehavior).
//! Extends SlowDeath; on activation plays FX_Nuke, then scheduled blasts:
//! topple/push rings (1–5), damage blast 6 (3500/300 falloff), scorch rings
//! set MODELCONDITION_BURNED, DestructionDelay 3501ms, OCL radiation midpoint.
//!
//! Residual playability slice:
//! - Retail blast schedule (ms → frames @ 30 FPS)
//! - Radial damage falloff for Blast6 uses **3D** `forceVector.length()`
//! - Scorch waves mark BURNED + scorch size residual
//! - Topple any object with ToppleUpdate that is able to be toppled
//!
//! Fail-closed: not full partition iterators, FlammableUpdate ignite, shrubbery
//! shadow disable, or SlowDeath base sink phases on the missile drawable.

use serde::{Deserialize, Serialize};

pub const NEUTRON_PEAK_DAMAGE: f32 = 3500.;
pub const NEUTRON_PEAK_PUSH: f32 = 4.;
pub const NEUTRON_LOGIC_FPS: f32 = 30.0;
pub const NEUTRON_SCORCH_MARK_SIZE: f32 = 320.0;
pub const NEUTRON_DESTRUCTION_DELAY_MS: u32 = 3501;
pub const NEUTRON_FX_LIST: &str = "FX_Nuke";
pub const NEUTRON_RADIATION_OCL: &str = "OCL_NukeRadiationField";
/// SlowDeath MIDPOINT residual for OCL radiation (half of DestructionDelay 3501ms).
pub const NEUTRON_RADIATION_OCL_DELAY_MS: u32 = 1750;
/// C++ MODELCONDITION_BURNED bit residual index.
pub const MC_BIT_BURNED: u32 = 63;
/// C++ MODELCONDITION_FRONTCRUSHED / BACKCRUSHED residual indices.
pub const MC_BIT_FRONTCRUSHED: u32 = 1;
pub const MC_BIT_BACKCRUSHED: u32 = 2;

#[inline]
pub fn ms_to_frames(ms: u32) -> u32 {
    ((ms as f32) * NEUTRON_LOGIC_FPS / 1000.0).round().max(0.0) as u32
}

/// C++ `INI::parseDurationReal`: milliseconds converted to fractional logic
/// frames (`msec * 30 / 1000`) without integral rounding.
#[inline]
pub fn ms_to_frames_real(ms: u32) -> f32 {
    (ms as f32) * NEUTRON_LOGIC_FPS / 1000.0
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct NeutronBlastInfo {
    pub enabled: bool,
    pub delay_frames: f32,
    pub scorch_delay_frames: f32,
    pub inner_radius: f32,
    pub outer_radius: f32,
    pub max_damage: f32,
    pub min_damage: f32,
    pub topple_speed: f32,
    pub push_force: f32,
}

impl NeutronBlastInfo {
    pub const fn empty() -> Self {
        Self {
            enabled: false,
            delay_frames: 0.0,
            scorch_delay_frames: 0.0,
            inner_radius: 0.0,
            outer_radius: 0.0,
            max_damage: 0.0,
            min_damage: 0.0,
            topple_speed: 0.0,
            push_force: 0.0,
        }
    }
}

/// Retail Superweapon NeutronMissile / NuclearMissile SlowDeath blast table.
pub fn retail_neutron_blasts() -> [NeutronBlastInfo; 9] {
    [
        NeutronBlastInfo {
            enabled: true,
            delay_frames: ms_to_frames_real(580),
            scorch_delay_frames: ms_to_frames_real(100),
            inner_radius: 60.0,
            outer_radius: 60.0,
            max_damage: 0.0,
            min_damage: 0.0,
            topple_speed: 0.5,
            push_force: 10.0,
        },
        NeutronBlastInfo {
            enabled: true,
            delay_frames: ms_to_frames_real(660),
            scorch_delay_frames: ms_to_frames_real(180),
            inner_radius: 90.0,
            outer_radius: 90.0,
            max_damage: 0.0,
            min_damage: 0.0,
            topple_speed: 0.45,
            push_force: 8.0,
        },
        NeutronBlastInfo {
            enabled: true,
            delay_frames: ms_to_frames_real(720),
            scorch_delay_frames: ms_to_frames_real(260),
            inner_radius: 120.0,
            outer_radius: 120.0,
            max_damage: 0.0,
            min_damage: 0.0,
            topple_speed: 0.42,
            push_force: 6.0,
        },
        NeutronBlastInfo {
            enabled: true,
            delay_frames: ms_to_frames_real(850),
            scorch_delay_frames: ms_to_frames_real(340),
            inner_radius: 150.0,
            outer_radius: 150.0,
            max_damage: 0.0,
            min_damage: 0.0,
            topple_speed: 0.40,
            push_force: 6.0,
        },
        NeutronBlastInfo {
            enabled: true,
            delay_frames: ms_to_frames_real(1000),
            scorch_delay_frames: ms_to_frames_real(420),
            inner_radius: 180.0,
            outer_radius: 180.0,
            max_damage: 0.0,
            min_damage: 0.0,
            topple_speed: 0.38,
            push_force: 6.0,
        },
        // Blast6: the real damage wave.
        NeutronBlastInfo {
            enabled: true,
            delay_frames: ms_to_frames_real(1180),
            scorch_delay_frames: ms_to_frames_real(500),
            inner_radius: 60.0,
            outer_radius: 210.0,
            max_damage: NEUTRON_PEAK_DAMAGE,
            min_damage: 300.0,
            topple_speed: 0.35,
            push_force: NEUTRON_PEAK_PUSH,
        },
        // Scorch-only rings (delay 999999 = skip damage wave).
        NeutronBlastInfo {
            enabled: true,
            delay_frames: ms_to_frames_real(999_999),
            scorch_delay_frames: ms_to_frames_real(620),
            inner_radius: 0.0,
            outer_radius: 210.0,
            max_damage: 0.0,
            min_damage: 0.0,
            topple_speed: 0.0,
            push_force: 0.0,
        },
        NeutronBlastInfo {
            enabled: true,
            delay_frames: ms_to_frames_real(999_999),
            scorch_delay_frames: ms_to_frames_real(700),
            inner_radius: 0.0,
            outer_radius: 210.0,
            max_damage: 0.0,
            min_damage: 0.0,
            topple_speed: 0.0,
            push_force: 0.0,
        },
        NeutronBlastInfo {
            enabled: true,
            delay_frames: ms_to_frames_real(999_999),
            scorch_delay_frames: ms_to_frames_real(800),
            inner_radius: 0.0,
            outer_radius: 210.0,
            max_damage: 0.0,
            min_damage: 0.0,
            topple_speed: 0.0,
            push_force: 0.0,
        },
    ]
}

/// Follow the actual topple and damage fronts. A fast leading flash precedes
/// the pressure wave, which loses definition as it passes the outer radius.
pub fn neutron_front(ticks: f32) -> (f32, f32) {
    let mut previous = (0., 0.);
    for wave in retail_neutron_blasts() {
        if !wave.enabled || wave.outer_radius <= previous.1 {
            continue;
        }
        if ticks <= wave.delay_frames {
            let t = (ticks - previous.0) / (wave.delay_frames - previous.0);
            return (previous.1 + (wave.outer_radius - previous.1) * t, 1.);
        }
        previous = (wave.delay_frames, wave.outer_radius);
    }
    let coast = (ticks - previous.0) / NEUTRON_LOGIC_FPS;
    let x = (coast / 0.8).clamp(0., 1.);
    (previous.1 + coast * 35., 1. - x * x * (3. - 2. * x))
}

/// C++ damage falloff for one target at **3D** distance.
///
/// `NeutronMissileSlowDeathBehavior::doBlast` selects candidates in 2D but
/// never rejects the damage calculation when the 3D distance exceeds the outer
/// radius. The negative linear interpolation is floored at `minDamage`, so a
/// high aircraft inside the 2D scan ring still receives Blast6MinDamage.
pub fn blast_damage_at_distance(info: &NeutronBlastInfo, dist: f32) -> f32 {
    if !info.enabled || info.outer_radius <= 0.0 {
        return 0.0;
    }
    if info.max_damage <= 0.0 && info.min_damage <= 0.0 {
        return 0.0;
    }
    if dist <= info.inner_radius {
        return info.max_damage;
    }
    let span = (info.outer_radius - info.inner_radius) + 0.01;
    let percent = 1.0 - ((dist - info.inner_radius) / span);
    let amount = info.max_damage * percent;
    amount.max(info.min_damage)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostNeutronMissileSlowDeathData {
    pub activation_frame: u32,
    /// False until `begin` is called (allows activation_frame == 0).
    pub activated: bool,
    pub completed_blasts: [bool; 9],
    pub completed_scorch: [bool; 9],
    pub scorch_placed: bool,
    pub fx_played: bool,
    /// OCL_NukeRadiationField spawned at SlowDeath midpoint residual.
    pub radiation_ocl_spawned: bool,
    pub done: bool,
    pub total_damage_applied: f32,
    pub damage_hits: u32,
    pub scorch_waves: u32,
    pub topple_requests: u32,
}

impl Default for HostNeutronMissileSlowDeathData {
    fn default() -> Self {
        Self {
            activation_frame: 0, // inactive until begin()
            activated: false,
            completed_blasts: [false; 9],
            completed_scorch: [false; 9],
            scorch_placed: false,
            fx_played: false,
            radiation_ocl_spawned: false,
            done: false,
            total_damage_applied: 0.0,
            damage_hits: 0,
            scorch_waves: 0,
            topple_requests: 0,
        }
    }
}

impl HostNeutronMissileSlowDeathData {
    pub fn begin(activation_frame: u32) -> Self {
        Self {
            activation_frame,
            activated: true,
            fx_played: true, // FX_Nuke at ground residual — caller emits presentation
            ..Self::default()
        }
    }

    pub fn is_active(&self) -> bool {
        self.activated && !self.done
    }

    pub fn destruction_frame(&self) -> u32 {
        self.activation_frame
            .saturating_add(ms_to_frames(NEUTRON_DESTRUCTION_DELAY_MS))
    }

    fn blast_due(&self, index: usize, wave: &NeutronBlastInfo, elapsed: f32) -> bool {
        !self.completed_blasts[index]
            && elapsed > wave.delay_frames
            && wave.delay_frames < ms_to_frames_real(900_000)
    }

    fn scorch_due(&self, index: usize, wave: &NeutronBlastInfo, elapsed: f32) -> bool {
        !self.completed_scorch[index] && elapsed > wave.scorch_delay_frames
    }

    /// Only blast and scorch steps read object positions. Radiation and
    /// retirement still run on their own frames, even with no targets.
    pub fn needs_targets(&self, current_frame: u32) -> bool {
        let elapsed = current_frame.saturating_sub(self.activation_frame) as f32;
        self.is_active() && retail_neutron_blasts().iter().enumerate().any(|(i, wave)| {
            wave.enabled && (self.blast_due(i, wave, elapsed) || self.scorch_due(i, wave, elapsed))
        })
    }

    /// C++ SlowDeath MIDPOINT OCL residual (OCL_NukeRadiationField).
    pub fn take_radiation_ocl_request(&mut self, current_frame: u32) -> bool {
        if !self.is_active() || self.radiation_ocl_spawned || self.done {
            return false;
        }
        let elapsed = current_frame.saturating_sub(self.activation_frame);
        if elapsed >= ms_to_frames(NEUTRON_RADIATION_OCL_DELAY_MS) {
            self.radiation_ocl_spawned = true;
            true
        } else {
            false
        }
    }
}

/// One damage application planned for this frame.
#[derive(Debug, Clone)]
pub struct NeutronDamageHit {
    pub target_index: usize,
    pub damage: f32,
    pub topple_dx: f32,
    pub topple_dz: f32,
    pub topple_speed: f32,
    pub push_force: f32,
    pub set_burned: bool,
}

/// C++ `Object::topple`: applies only if the victim has `ToppleUpdate` and
/// `isAbleToBeToppled()`. No name/kind filter in the blast.
#[inline]
pub fn neutron_blast_can_topple(has_topple_update: bool, is_able_to_be_toppled: bool) -> bool {
    has_topple_update && is_able_to_be_toppled
}

/// Plan residual effects for one logic frame.
///
/// Candidates are selected with C++ `FROM_CENTER_2D` (host XZ). Falloff uses
/// **3D** `forceVector.length()` so an aircraft 80 above the epicenter is
/// already outside Blast6 inner 60.
/// `epicenter` / `object_xyz` are (x, y, z) host Y-up.
pub fn plan_neutron_frame(
    state: &mut HostNeutronMissileSlowDeathData,
    current_frame: u32,
    epicenter: (f32, f32, f32),
    object_xyz: &[(f32, f32, f32)],
) -> (
    Vec<NeutronDamageHit>,
    bool, /*place_scorch*/
    bool, /*sequence_done*/
) {
    let mut hits = Vec::new();
    let mut place_scorch = false;
    if !state.is_active() {
        return (hits, false, true);
    }
    let elapsed = current_frame.saturating_sub(state.activation_frame);
    let blasts = retail_neutron_blasts();

    for (i, info) in blasts.iter().enumerate() {
        if !info.enabled {
            continue;
        }
        // Damage / topple wave
        if state.blast_due(i, info, elapsed as f32) {
            state.completed_blasts[i] = true;
            for (idx, &(ox, oy, oz)) in object_xyz.iter().enumerate() {
                let dx = ox - epicenter.0;
                let dy = oy - epicenter.1;
                let dz = oz - epicenter.2;
                let dist_2d = (dx * dx + dz * dz).sqrt();
                if info.outer_radius <= 0.0 || dist_2d >= info.outer_radius {
                    continue;
                }
                // C++ doBlast: falloff uses 3D forceVector.length().
                let dist_3d = (dx * dx + dy * dy + dz * dz).sqrt();
                let dmg = blast_damage_at_distance(info, dist_3d);
                let len = dist_2d.max(0.001);
                hits.push(NeutronDamageHit {
                    target_index: idx,
                    damage: dmg,
                    topple_dx: dx / len,
                    topple_dz: dz / len,
                    topple_speed: info.topple_speed,
                    push_force: info.push_force,
                    set_burned: false,
                });
                // C++ places the single ground scorch inside the first nonzero-
                // amount damage branch. Zero-damage shock rings and scorch-only
                // waves do not place it, and an empty scan never places it.
                if dmg != 0.0 && !state.scorch_placed {
                    state.scorch_placed = true;
                    place_scorch = true;
                }
                if dmg > 0.0 {
                    state.total_damage_applied += dmg;
                    state.damage_hits = state.damage_hits.saturating_add(1);
                }
                if info.topple_speed > 0.0 {
                    state.topple_requests = state.topple_requests.saturating_add(1);
                }
            }
        }
        // Scorch / burned wave
        if state.scorch_due(i, info, elapsed as f32) {
            state.completed_scorch[i] = true;
            state.scorch_waves = state.scorch_waves.saturating_add(1);
            for (idx, &(ox, _oy, oz)) in object_xyz.iter().enumerate() {
                let dx = ox - epicenter.0;
                let dz = oz - epicenter.2;
                let dist = (dx * dx + dz * dz).sqrt();
                if info.outer_radius > 0.0 && dist < info.outer_radius {
                    hits.push(NeutronDamageHit {
                        target_index: idx,
                        damage: 0.0,
                        topple_dx: 0.0,
                        topple_dz: 0.0,
                        topple_speed: 0.0,
                        push_force: 0.0,
                        set_burned: true,
                    });
                }
            }
        }
    }

    if current_frame >= state.destruction_frame() {
        state.done = true;
    }
    let done = state.done;
    (hits, place_scorch, done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_target_sampling_preserves_the_full_schedule() {
        let mut baseline = HostNeutronMissileSlowDeathData::begin(24);
        let mut sparse = baseline.clone();
        let at = (20., 3., 0.);
        let world = [at, (170., 5., 0.), (800., 20., 0.)];
        let mut reads = 0;
        for tick in 24..=baseline.destruction_frame() {
            let sample = if sparse.needs_targets(tick) {
                reads += 1;
                &world[..]
            } else {
                &[]
            };
            let (all, scorch, done) = plan_neutron_frame(&mut baseline, tick, at, &world);
            let (hits, mark, end) = plan_neutron_frame(&mut sparse, tick, at, sample);
            assert_eq!((all.len(), scorch, done), (hits.len(), mark, end));
            assert_eq!(baseline, sparse);
        }
        assert!((1..=15).contains(&reads));
    }

    #[test]
    fn radiation_ocl_midpoint_once() {
        let mut s = HostNeutronMissileSlowDeathData::begin(0);
        let mid = ms_to_frames(NEUTRON_RADIATION_OCL_DELAY_MS);
        assert!(!s.take_radiation_ocl_request(mid.saturating_sub(1)));
        assert!(s.take_radiation_ocl_request(mid));
        assert!(!s.take_radiation_ocl_request(mid + 10));
        assert_eq!(NEUTRON_RADIATION_OCL, "OCL_NukeRadiationField");
    }

    #[test]
    fn blast6_full_damage_inside_inner() {
        let b = retail_neutron_blasts()[5];
        assert!((blast_damage_at_distance(&b, 10.0) - 3500.0).abs() < 0.1);
        assert!(blast_damage_at_distance(&b, 200.0) >= 300.0);
        // No 3D outer-radius rejection: negative interpolation floors at minDamage.
        assert!((blast_damage_at_distance(&b, 300.0) - 300.0).abs() < 0.01);
    }

    #[test]
    fn blast6_falloff_uses_3d_distance() {
        let b = retail_neutron_blasts()[5];
        // Aircraft 80 above epicenter at 0 XY: 3D dist 80 is outside inner 60.
        let d3 = blast_damage_at_distance(&b, 80.0);
        assert!(d3 < 3500.0);
        assert!(d3 >= 300.0);
        let mut s = HostNeutronMissileSlowDeathData::begin(0);
        let t = ms_to_frames(1180) + 1;
        let (hits, _, _) = plan_neutron_frame(&mut s, t, (0.0, 0.0, 0.0), &[(0.0, 80.0, 0.0)]);
        let dmg = hits.iter().map(|h| h.damage).fold(0.0_f32, f32::max);
        assert!((dmg - d3).abs() < 0.1);
        assert!(dmg < 3500.0);
    }

    #[test]
    fn sequence_fires_damage_after_blast6_delay() {
        let mut s = HostNeutronMissileSlowDeathData::begin(0);
        let objs = [(0.0_f32, 0.0_f32, 0.0_f32)];
        // Before blast6
        let early = ms_to_frames(500);
        let (h0, _, _) = plan_neutron_frame(&mut s, early, (0.0, 0.0, 0.0), &objs);
        assert!(h0.iter().all(|h| h.damage == 0.0));
        // At the first integer frame strictly after Blast6's 35.4-frame delay.
        let t = ms_to_frames(1180) + 1;
        let (h1, _, _) = plan_neutron_frame(&mut s, t, (0.0, 0.0, 0.0), &objs);
        assert!(h1.iter().any(|h| h.damage >= 3500.0));
    }

    #[test]
    fn destruction_delay_completes() {
        let mut s = HostNeutronMissileSlowDeathData::begin(10);
        let end = s.destruction_frame();
        let (_, _, done) = plan_neutron_frame(&mut s, end, (0.0, 0.0, 0.0), &[]);
        assert!(done);
    }

    #[test]
    fn topple_is_any_topple_update_not_name_gated() {
        assert!(neutron_blast_can_topple(true, true));
        assert!(!neutron_blast_can_topple(true, false));
        assert!(!neutron_blast_can_topple(false, true));
        assert!(!neutron_blast_can_topple(false, false));
    }
}
