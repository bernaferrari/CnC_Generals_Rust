//! Enhanced buoyancy: floating hulls ride the swell the water shader draws.
//!
//! Classic keeps C++ FloatUpdate's authored sine sway. With Enhanced surface
//! detail the renderer replaces that instance rotation with the pitch, roll
//! and heave of a hull resting on the procedural swell, sampled at the bow,
//! stern, port and starboard, plus rocking from wakes and churned water.
//! Everything here is a pure function of the presentation clock and pose:
//! no simulation state, no RNG and nothing saved.

use glam::{Mat4, Vec2, Vec3};

/// Vertical reach of the long swell and the shorter crossing chop.
pub const LONG_SWELL_HEIGHT: f32 = 1.6;
pub const CHOP_HEIGHT: f32 = 0.9;
/// Largest pitch or roll a hull may take, in radians.
pub const MAX_TILT: f32 = 0.2;

/// Swell height at ground point `p` (world X, Z). Same phases as
/// `water_swell` in `water_swell.wgsl`, so crests line up with the
/// ripple bands the water shader bends.
pub fn swell_height(p: Vec2, time: f32) -> f32 {
    let phase = |kx: f32, kz: f32, w: f32| p.x * kx + p.y * kz + time * w;
    let long = (phase(0.013, 0.005, -0.21).sin(), phase(-0.007, 0.019, 0.28).sin());
    let chop = (
        (phase(0.041, 0.023, -0.47) + long.1 * 1.3).sin(),
        (phase(-0.029, 0.052, 0.58) + long.0 * 1.3).sin(),
    );
    LONG_SWELL_HEIGHT * 0.5 * (long.0 + long.1) + CHOP_HEIGHT * (0.6 * chop.0 + 0.4 * chop.1)
}

/// Hull extent used to sample the swell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HullSpan {
    pub half_length: f32,
    pub half_beam: f32,
}

impl HullSpan {
    /// Derive a hull from the object's selection radius.
    pub fn from_radius(radius: f32) -> Self {
        let r = if radius.is_finite() { radius } else { 0.0 };
        Self {
            half_length: (r * 0.85).clamp(4.0, 60.0),
            half_beam: (r * 0.4).clamp(2.0, 25.0),
        }
    }
}

/// Render-only float pose in the object's local frame (Y up, +X forward).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FloatPose {
    /// Nose-up rotation about the local side axis.
    pub pitch: f32,
    /// Starboard-down rotation about the local forward axis.
    pub roll: f32,
    /// Vertical offset from the authored waterline.
    pub heave: f32,
}

impl FloatPose {
    pub fn scaled(self, weight: f32) -> Self {
        Self {
            pitch: self.pitch * weight,
            roll: self.roll * weight,
            heave: self.heave * weight,
        }
    }

    /// Drawable instance matrix: keep the instance's own heading, lift by
    /// the heave, then pitch and roll about the hull centre.
    pub fn instance(self, kept_yaw: f32) -> Mat4 {
        Mat4::from_rotation_y(kept_yaw)
            * Mat4::from_translation(Vec3::Y * self.heave)
            * Mat4::from_rotation_z(self.pitch)
            * Mat4::from_rotation_x(self.roll)
    }
}

/// Pose of a hull centred at `center` (ground X, Z) with the object's
/// Y-up `heading`. `stir` (0..1) is wake and churn at the hull.
pub fn float_pose(center: Vec2, heading: f32, hull: HullSpan, time: f32, stir: f32) -> FloatPose {
    // Object matrices rotate local +X to (cos, -sin) and +Z to (sin, cos).
    let (s, c) = heading.sin_cos();
    let forward = Vec2::new(c, -s);
    let side = Vec2::new(s, c);
    let bow = swell_height(center + forward * hull.half_length, time);
    let stern = swell_height(center - forward * hull.half_length, time);
    let starboard = swell_height(center + side * hull.half_beam, time);
    let port = swell_height(center - side * hull.half_beam, time);
    let mut pitch = (bow - stern).atan2(2.0 * hull.half_length);
    let mut roll = -(starboard - port).atan2(2.0 * hull.half_beam);
    let mut heave = 0.25 * (bow + stern + starboard + port);
    // Wakes and churned water slap the hull faster than the swell. Larger
    // hulls answer less. The phase follows the ground so a fleet does not
    // rock in unison.
    let stir = if stir.is_finite() { stir.clamp(0.0, 1.0) } else { 0.0 };
    if stir > 0.0 {
        let seed = center.x * 0.051 + center.y * 0.073;
        let inertia = 8.0 / (8.0 + hull.half_length);
        roll += stir * inertia * 0.11 * (time * 2.9 + seed).sin();
        pitch += stir * inertia * 0.05 * (time * 2.3 + seed * 1.7).sin();
        heave += stir * 0.6 * (time * 3.4 + seed * 0.6).sin();
    }
    FloatPose {
        pitch: pitch.clamp(-MAX_TILT, MAX_TILT),
        roll: roll.clamp(-MAX_TILT, MAX_TILT),
        heave,
    }
}

/// Fade the pose in with the water under the hull so a grounded wreck
/// settles flat on the bed instead of rocking on dry land.
pub fn afloat_weight(column: f32) -> f32 {
    if !column.is_finite() {
        return 0.0;
    }
    let t = ((column - 0.3) / 2.7).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The Y-up rotation the authored FloatUpdate instance keeps (C++ keeps the
/// prior instance's Z rotation in its Z-up frame).
pub fn kept_instance_yaw(instance: Option<Mat4>) -> f32 {
    instance.map_or(0.0, |m| (-m.x_axis.z).atan2(m.x_axis.x))
}

/// Logic frames a fresh wreck rides the swell before it takes on water.
pub const SINK_BOB_FRAMES: u32 = 90;
/// Logic frames from first flooding to resting below the surface.
pub const SINK_FLOOD_FRAMES: u32 = 360;
/// Logic frames the last trapped air keeps surfacing after the settle.
pub const SINK_TAIL_FRAMES: u32 = 120;
/// Steepest list toward bow or stern while flooding, in radians.
pub const SINK_MAX_LIST: f32 = 0.42;

/// Where a sinking hull is on its timeline. Everything is counted in logic
/// frames from the first frame the renderer saw it doomed, so the result
/// does not depend on the display rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SinkPhase {
    /// 0 while bobbing, rising to 1 once settled below the surface.
    pub fraction: f32,
    /// Strength of the air escaping at the surface (0..1).
    pub release: f32,
    /// Seconds since flooding began (negative while still bobbing).
    pub flood_seconds: f32,
}

/// `remaining` is the logic frames the authored lifetime still allows from
/// the first sighting; a shorter life compresses the bob and the flood so
/// the hull has settled before removal.
pub fn sink_phase(elapsed: u32, remaining: Option<u32>) -> SinkPhase {
    let natural = SINK_BOB_FRAMES + SINK_FLOOD_FRAMES;
    let (bob, flood) = match remaining {
        Some(life) if life < natural + natural / 8 => {
            // Settle by 85 % of the remaining life: a fifth bobbing.
            let life = life.max(4) as f32;
            ((life * 0.2) as u32, ((life * 0.65) as u32).max(2))
        }
        _ => (SINK_BOB_FRAMES, SINK_FLOOD_FRAMES),
    };
    let since_flood = elapsed as i64 - bob as i64;
    let fraction = (since_flood.max(0) as f32 / flood as f32).clamp(0.0, 1.0);
    let release = if since_flood < 0 {
        0.0
    } else if fraction < 1.0 {
        // Air pours out as the hull goes under, strongest mid-flood.
        (std::f32::consts::PI * (0.15 + 0.85 * fraction)).sin().max(0.0).sqrt().max(0.35)
    } else {
        let after = (since_flood as u32 - flood) as f32 / SINK_TAIL_FRAMES as f32;
        0.35 * (1.0 - after).max(0.0)
    };
    SinkPhase {
        fraction,
        release,
        flood_seconds: since_flood as f32 / 30.0,
    }
}

/// Pose of a flooding hull: the swell pose fades as it loses buoyancy, the
/// hull lists toward bow or stern and goes down until it rests below the
/// surface, never deeper than the water `column` under it.
pub fn sinking_pose(swell: FloatPose, hull: HullSpan, fraction: f32, column: f32, bow_first: bool) -> FloatPose {
    let s = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 };
    let column = if column.is_finite() { column.max(0.0) } else { 0.0 };
    // The flooded end grows heavy first; the list eases a little as the
    // hull settles. In shallow water the bed limits how far an end can dip.
    let room = column.atan2(hull.half_length).min(SINK_MAX_LIST);
    let list_ease = { let t = (s / 0.6).min(1.0); t * t * (3.0 - 2.0 * t) };
    let list = room * list_ease * (1.0 - 0.35 * ((s - 0.6).max(0.0) / 0.4));
    let pitch = if bow_first { -list } else { list };
    let roll = 0.3 * list * if bow_first { 1.0 } else { -1.0 };
    // Buoyancy is lost slowly at first, then the hull slips under.
    let depth = (hull.half_beam * 1.6 + 3.0).min((column - 0.4).max(0.0));
    let heave = -depth * s * s * (3.0 - 2.0 * s);
    let keep = 1.0 - s;
    FloatPose {
        pitch: swell.pitch * keep + pitch,
        roll: swell.roll * keep + roll,
        heave: swell.heave * keep + heave,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrecks_bob_then_flood_and_settle_before_the_authored_lifetime_ends() {
        let start = sink_phase(0, None);
        assert_eq!((start.fraction, start.release), (0.0, 0.0));
        assert_eq!(sink_phase(SINK_BOB_FRAMES - 1, None).fraction, 0.0);
        let mid = sink_phase(SINK_BOB_FRAMES + SINK_FLOOD_FRAMES / 2, None);
        assert!((mid.fraction - 0.5).abs() < 1e-3 && mid.release > 0.9);
        let done = sink_phase(SINK_BOB_FRAMES + SINK_FLOOD_FRAMES, None);
        assert_eq!(done.fraction, 1.0);
        assert!(done.release > 0.0, "a tail of bubbles after the settle");
        assert_eq!(sink_phase(SINK_BOB_FRAMES + SINK_FLOOD_FRAMES + SINK_TAIL_FRAMES, None).release, 0.0);
        // Monotonic in logic frames.
        let mut last = 0.0;
        for f in 0..600 {
            let p = sink_phase(f, Some(900));
            assert!(p.fraction >= last);
            last = p.fraction;
        }
        // A short life compresses the timeline and settles before removal.
        for life in [20u32, 150, 300, 500] {
            assert_eq!(sink_phase(life * 86 / 100, Some(life)).fraction, 1.0, "{life}");
            assert_eq!(sink_phase(0, Some(life)).fraction, 0.0);
        }
    }

    #[test]
    fn flooding_lists_toward_one_end_and_rests_below_the_waterline() {
        let swell = FloatPose { pitch: 0.1, roll: -0.05, heave: 0.8 };
        let span = hull();
        assert_eq!(sinking_pose(swell, span, 0.0, 30.0, true), swell);
        let bow = sinking_pose(swell, span, 0.6, 30.0, true);
        let stern = sinking_pose(swell, span, 0.6, 30.0, false);
        assert!(bow.pitch < -0.3 && stern.pitch > 0.3, "{bow:?} {stern:?}");
        // The bow really points down in world space.
        let tip = bow.instance(0.0).transform_point3(Vec3::X * span.half_length);
        assert!(tip.y < bow.heave);
        let settled = sinking_pose(swell, span, 1.0, 30.0, true);
        assert!(settled.heave <= -(span.half_beam * 1.6 + 3.0) + 1e-4);
        // Shallow water: rests on the bed, ends can't dig into it.
        let shallow = sinking_pose(swell, span, 1.0, 4.0, true);
        assert!((shallow.heave + 3.6).abs() < 1e-4, "{shallow:?}");
        assert!(shallow.pitch.abs() * span.half_length <= 4.0 + 1e-3);
        assert!(sinking_pose(swell, span, f32::NAN, f32::NAN, true).heave.is_finite());
    }

    fn hull() -> HullSpan {
        HullSpan { half_length: 20.0, half_beam: 8.0 }
    }

    #[test]
    fn swell_matches_the_shader_phases() {
        let shader = include_str!("shaders/water_swell.wgsl");
        for constant in [
            "p.x * vec4f(0.013, -0.007, 0.041, -0.029)",
            "p.y * vec4f(0.005, 0.019, 0.023, 0.052)",
            "time * vec4f(-0.21, 0.28, -0.47, 0.58)",
            "sin(phase.zw + long_wave.yx * 1.3)",
        ] {
            assert!(shader.contains(constant), "{constant}");
        }
        let bound = LONG_SWELL_HEIGHT + CHOP_HEIGHT;
        for i in 0..200 {
            let p = Vec2::new(i as f32 * 37.0, i as f32 * -11.0);
            let h = swell_height(p, i as f32 * 0.37);
            assert!(h.abs() <= bound + 1e-4 && h.is_finite());
        }
        // Travelling waves: a fixed point rises and falls over time.
        let p = Vec2::new(120.0, 45.0);
        let samples: Vec<f32> = (0..90).map(|f| swell_height(p, f as f32 / 30.0 * 4.0)).collect();
        let (lo, hi) = samples.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
        assert!(hi - lo > 0.5, "{lo}..{hi}");
    }

    #[test]
    fn pose_is_a_pure_function_of_clock_and_pose() {
        let a = float_pose(Vec2::new(300.0, 410.0), 0.7, hull(), 12.5, 0.3);
        let b = float_pose(Vec2::new(300.0, 410.0), 0.7, hull(), 12.5, 0.3);
        assert_eq!(a, b);
        assert!(a.pitch.abs() <= MAX_TILT && a.roll.abs() <= MAX_TILT);
    }

    #[test]
    fn bow_higher_than_stern_pitches_the_nose_up() {
        // Search the clock for a moment the bow sits on a crest.
        let center = Vec2::new(200.0, 150.0);
        for heading in [0.0f32, 1.1, -2.4] {
            let (s, c) = heading.sin_cos();
            let fwd = Vec2::new(c, -s);
            let side = Vec2::new(s, c);
            let mut checked = 0;
            for f in 0..300 {
                let t = f as f32 * 0.1;
                let rise = swell_height(center + fwd * 20.0, t) - swell_height(center - fwd * 20.0, t);
                let list = swell_height(center + side * 8.0, t) - swell_height(center - side * 8.0, t);
                let pose = float_pose(center, heading, hull(), t, 0.0);
                if rise.abs() > 0.2 {
                    assert_eq!(pose.pitch > 0.0, rise > 0.0);
                    // The model's bow (local +X) really goes up in world space.
                    let nose = Mat4::from_rotation_y(heading) * pose.instance(0.0);
                    let tip = nose.transform_point3(Vec3::X * 20.0);
                    assert_eq!(tip.y > pose.heave, rise > 0.0);
                    checked += 1;
                }
                if list.abs() > 0.2 {
                    // The higher side of the hull (local +Z) rides up.
                    let hullm = Mat4::from_rotation_y(heading) * pose.instance(0.0);
                    let rail = hullm.transform_point3(Vec3::Z * 8.0);
                    assert_eq!(rail.y > pose.heave, list > 0.0);
                    checked += 1;
                }
            }
            assert!(checked > 20, "heading {heading}: {checked}");
        }
    }

    #[test]
    fn long_hulls_ride_out_short_chop_and_wakes_add_rocking() {
        let center = Vec2::new(512.0, 640.0);
        let max_tilt = |span: HullSpan, stir: f32| {
            (0..600)
                .map(|f| {
                    let p = float_pose(center, 0.4, span, f as f32 / 30.0, stir);
                    p.pitch.abs().max(p.roll.abs())
                })
                .fold(0.0f32, f32::max)
        };
        let dinghy = HullSpan { half_length: 5.0, half_beam: 2.0 };
        let carrier = HullSpan { half_length: 60.0, half_beam: 25.0 };
        assert!(max_tilt(dinghy, 0.0) > max_tilt(carrier, 0.0));
        assert!(max_tilt(dinghy, 1.0) > max_tilt(dinghy, 0.0) + 0.02);
        assert_eq!(float_pose(center, 0.4, dinghy, 3.0, f32::NAN), float_pose(center, 0.4, dinghy, 3.0, 0.0));
    }

    #[test]
    fn grounded_hulls_settle_and_kept_heading_round_trips() {
        assert_eq!(afloat_weight(0.0), 0.0);
        assert_eq!(afloat_weight(f32::NAN), 0.0);
        assert_eq!(afloat_weight(3.0), 1.0);
        assert!(afloat_weight(1.5) > 0.0 && afloat_weight(1.5) < 1.0);
        let pose = FloatPose { pitch: 0.1, roll: -0.05, heave: 0.7 };
        assert_eq!(pose.scaled(0.0), FloatPose::default());
        assert_eq!(FloatPose::default().instance(0.0), Mat4::IDENTITY);
        let yaw = 0.83;
        let kept = kept_instance_yaw(Some(Mat4::from_rotation_y(yaw)));
        assert!((kept - yaw).abs() < 1e-5, "{kept}");
        assert_eq!(kept_instance_yaw(None), 0.0);
        assert!(HullSpan::from_radius(f32::NAN).half_length >= 4.0);
    }
}
