//! The sky above a match, as a pure function of its seed and clock.
//!
//! Fronts, lightning and the drift of daylight are computed, never stored:
//! every peer, replay and restored save looks up at the same sky, and the
//! simulation (rain on fire, mud, wind, sight) can never disagree with what
//! is on screen.

use generals_game_domain::math::PortableMath as _;
use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::time::LOGIC_HZ;

/// One chance for a front to pass.
const SPELL: u32 = 270 * LOGIC_HZ;
/// How long a front takes to build and to clear.
const TURN: f32 = 14.;
/// Noon to noon.
const DAY: u32 = 16 * 60 * LOGIC_HZ;
/// One chance for lightning.
const BOLT: u32 = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sky {
    /// 0 is the usual scattered cloud, 1 a closed lid.
    pub cover: f32,
    pub rain: f32,
    pub snow: f32,
    /// Sand carried by a dry front.
    pub dust: f32,
    /// Extra wind, 0..1.
    pub gust: f32,
    /// 0 at noon, 0.5 in the depth of dusk, back to 1.
    pub day: f32,
}

fn hash(seed: u32, a: u32, b: u32) -> f32 {
    let mut h = seed ^ a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
    for _ in 0..2 {
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        h = h.wrapping_mul(0x297A_2D39);
        h ^= h >> 15;
    }
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Brightness of a bolt some frames after it struck: two quick strokes, then
/// dark.
pub fn afterglow(age: u32) -> f32 {
    [1., 0.75, 0.35, 0.12, 0.05, 0.8, 0.6, 0.4, 0.25, 0.14, 0.06].get(age as usize).copied().unwrap_or(0.)
}

/// What the land under the sky is like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Land {
    /// 0 humid, 1 desert.
    pub aridity: f32,
    pub snowy: bool,
}

impl Sky {
    pub fn at(frame: u32, seed: u32, land: Land) -> Self {
        let mut sky = Self { day: (frame % DAY) as f32 / DAY as f32, ..Default::default() };
        let spell = frame / SPELL;
        let now = (frame % SPELL) as f32 / LOGIC_HZ as f32;
        // Openings stay clear: nobody should build a first base in a storm.
        let chance = if spell == 0 { 0.35 } else { 0.6 };
        if hash(seed, spell, 1) > chance { return sky; }
        let start = 70. + 50. * hash(seed, spell, 2);
        let length = 65. + 60. * hash(seed, spell, 3);
        let ramp = |t: f32| { let t = t.clamp(0., 1.); t * t * (3. - 2. * t) };
        let front = |lead: f32| ramp((now - start + lead) / TURN) * ramp((start + length + lead - now) / TURN);
        let strength = front(0.) * (0.55 + 0.45 * hash(seed, spell, 4));
        // Cloud and wind arrive before the weather they carry.
        sky.cover = front(16.);
        sky.gust = front(7.) * strength.max(0.4);
        if land.snowy {
            sky.snow = strength;
        } else if hash(seed, spell, 5) < (land.aridity - 0.35) * 1.4 {
            sky.dust = strength;
            sky.cover *= 0.3;
        } else {
            sky.rain = strength;
        }
        sky
    }

    /// Weather a map or script asks for by name. It wins over the forecast.
    pub fn authored(self, name: &str, intensity: f32) -> Self {
        let has = |words: &[&str]| words.iter().any(|w| {
            name.split(|c: char| !c.is_ascii_alphabetic()).any(|part| part.eq_ignore_ascii_case(w))
        });
        let v = intensity.clamp(0., 1.);
        if !(v > 0.) { return self; }
        let calm = Self { day: self.day, ..Default::default() };
        if has(&["rain", "rainy", "rainstorm", "drizzle", "downpour", "thunderstorm"]) {
            Self { cover: 1., rain: v, gust: 0.7 * v, ..calm }
        } else if has(&["sandstorm", "duststorm", "dust"]) {
            Self { cover: 0.3, dust: v, gust: v, ..calm }
        } else if has(&["snow", "snowy", "blizzard", "snowstorm"]) {
            Self { cover: 0.9, snow: v, gust: 0.5 * v, ..calm }
        } else if has(&["dusk", "evening"]) {
            Self { day: 0.25 + 0.25 * v, ..calm }
        } else {
            self
        }
    }

    /// Frame on which the current chance began, if lightning takes it. Dry
    /// fronts throw a few bolts too, and there nothing is wet enough to help.
    fn bolt_slot(&self, frame: u32, seed: u32) -> Option<u32> {
        let slot = frame / BOLT;
        let odds = 0.5 * (self.rain - 0.45).max(0.) + 0.12 * (self.dust - 0.6).max(0.) + 0.12 * (self.rain * 4. * (1. - self.rain)).min(1.) * self.cover;
        (hash(seed, slot, 9) < odds).then_some(slot * BOLT)
    }

    /// Where lightning lands on this very frame, as a fraction of the map.
    pub fn strike(&self, frame: u32, seed: u32) -> Option<Vec2> {
        (self.bolt_slot(frame, seed) == Some(frame))
            .then(|| Vec2::new(hash(seed, frame, 21), hash(seed, frame, 22)))
    }

    /// Multiplier on the prevailing wind.
    pub fn gale(&self) -> f32 {
        1. + 1.8 * self.gust
    }

    /// Optical depth per unit of open air near the ground.
    pub fn murk(&self) -> f32 {
        0.075 * self.dust + 0.03 * self.snow + 0.022 * self.rain
    }

    /// Colour of the light, relative to the map's own.
    pub fn daylight(&self) -> [f32; 3] {
        // 1 at noon, -1 in the depth of dusk. Long noons, short dusks.
        let height = (self.day * std::f32::consts::TAU).p_cos() + 0.45;
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| {
            let t = t.clamp(0., 1.);
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
        };
        let (noon, gold, dusk) = ([1., 1., 1.], [1.12, 0.92, 0.70], [0.50, 0.56, 0.80]);
        if height > 0.2 { mix(gold, noon, (height - 0.2) / 0.5) } else { mix(dusk, gold, (height + 0.4) / 0.6) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WET: Land = Land { aridity: 0.1, snowy: false };
    const DRY: Land = Land { aridity: 1., snowy: false };

    #[test]
    fn openings_are_clear_and_fronts_ramp_without_jumps() {
        for seed in 0..40 {
            assert_eq!(Sky::at(40 * LOGIC_HZ, seed, WET).rain, 0.);
            let mut last = Sky::at(0, seed, WET);
            for frame in 1..3 * SPELL {
                let sky = Sky::at(frame, seed, WET);
                assert!((sky.rain - last.rain).abs() < 0.01, "seed {seed} frame {frame}");
                assert!((sky.cover - last.cover).abs() < 0.01);
                last = sky;
                if frame % 7 == 0 { assert_eq!(sky, Sky::at(frame, seed, WET)); }
            }
        }
    }

    #[test]
    fn land_decides_what_a_front_carries() {
        let peak = |land: Land| (0..200u32).map(|seed| {
            (0..60).map(|i| Sky::at(SPELL + i * SPELL / 60, seed, land)).fold((0f32, 0f32, 0f32), |m, s| (m.0.max(s.rain), m.1.max(s.dust), m.2.max(s.snow)))
        }).fold((0, 0, 0), |n, m| (n.0 + u32::from(m.0 > 0.3), n.1 + u32::from(m.1 > 0.3), n.2 + u32::from(m.2 > 0.3)));
        let (wet, dry, cold) = (peak(WET), peak(DRY), peak(Land { aridity: 0.2, snowy: true }));
        assert!(wet.0 > 60 && wet.1 == 0 && wet.2 == 0, "{wet:?}");
        assert!(dry.1 > dry.0 && dry.0 > 0, "{dry:?}");
        assert!(cold.2 > 60 && cold.0 == 0, "{cold:?}");
    }

    #[test]
    fn storms_throw_bolts_and_each_lands_once() {
        let calm = Sky::default();
        let storm = calm.authored("rain", 1.);
        let hits: Vec<_> = (0..60 * LOGIC_HZ).filter_map(|f| storm.strike(f, 7)).collect();
        assert!((5..=20).contains(&hits.len()), "{}", hits.len());
        assert!((0..60 * LOGIC_HZ).all(|f| calm.strike(f, 7).is_none()));
        assert!(afterglow(0) == 1. && afterglow(30) == 0.);
    }

    #[test]
    fn the_match_opens_at_noon_and_dusk_is_dim_and_blue() {
        assert_eq!(Sky::at(0, 3, WET).daylight(), [1.; 3]);
        let [r, _, b] = Sky { day: 0.5, ..Default::default() }.daylight();
        assert!(r < 0.6 && b > r + 0.2);
        assert_eq!(Sky::default().authored("normal", 1.), Sky::default());
    }
}
