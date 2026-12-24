//! What radiation looks like: the air over poisoned ground is a cloud chamber.
//!
//! Every decay leaves a track. Heavy ones are short, straight and bright;
//! light ones are thin, long and curl away. There are as many as there is
//! dose, so the crackle is the reading of a Geiger counter: a roar at the
//! crater, a stray tick at the edge, nothing on safe ground. Fine ash keeps
//! falling through it. All of it is a function of the dose and the clock.
use super::*;
use super::gunfire::streak;
use generals_sim::environment::landscape::{Cell, FALLOUT_HARMS, SPAN};
use generals_sim::material::Material;
use glam::Vec2;
use std::f32::consts::TAU;

const SLOTS: u32 = 3;
/// Seconds a track hangs in the air.
const HANGS: f32 = 0.75;
/// Never more pieces than this, however many bombs fall.
const MOST: usize = 1400;

pub(super) fn dangerous(c: &Cell) -> bool {
    c.fallout > FALLOUT_HARMS && c.material != Material::Water && c.water < 0.12
}

fn dice(p: Vec2, slot: u32, turn: i32, lane: u32) -> f32 {
    let mut h = (p.x as i32 as u32).wrapping_mul(0x9e37_79b9) ^ (p.y as i32 as u32).wrapping_mul(0x85eb_ca6b)
        ^ slot.wrapping_mul(0xc2b2_ae35) ^ (turn as u32).wrapping_mul(0x27d4_eb2f) ^ lane.wrapping_mul(0x1656_67b1);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

fn tracks(p: Vec2, c: &Cell, time: f32, out: &mut Vec<ParticleVertex>) {
    // Wet ash holds its rays; dry ash throws them.
    let rate = (1. - (-0.75 * c.fallout).exp()) * (1. - 0.6 * c.saturation());
    for slot in 0..SLOTS {
        let period = 1.1 + 1.3 * dice(p, slot, 0, 0);
        let clock = time / period + dice(p, slot, 0, 1);
        let (turn, age) = (clock.floor() as i32, clock.rem_euclid(1.) * period);
        let r = |lane| dice(p, slot, turn, lane);
        if age > HANGS || r(2) > rate { continue; }
        let heavy = r(3) < 0.4;
        let from = (p + SPAN * (Vec2::new(r(4), r(5)) - 0.5)).extend(c.height + 0.6);
        let mut turn_to = TAU * r(6);
        let climb = if heavy { 0.25 + 0.7 * r(7) } else { 0.6 + 0.7 * r(7) };
        let (length, width, joints) = if heavy { (12. + 12. * r(8), 3.0, 1) } else { (26. + 30. * r(8), 1.7, 4) };
        // It is there at once and then only fades.
        let shot = (age / 0.06).min(1.);
        let left = (-4.5 * (age - 0.09).max(0.)).exp();
        let hot = Vec3::new(3.4, 3.0, 1.7).lerp(Vec3::new(1.5, 0.80, 0.12), (4. * age).min(1.));
        let mut a = from;
        for k in 0..joints {
            let step = length * shot / joints as f32;
            let level = climb * (1. - 0.18 * k as f32);
            let b = a + (Vec2::from_angle(turn_to) * level.cos()).extend(level.sin()) * step;
            let thin = 1. - 0.6 * (k + 1) as f32 / (joints + 1) as f32;
            out.push(streak(a, b, width * thin * (1. + 1.4 * age), hot, hot * 0.8, left * thin));
            turn_to += 1.7 * (r(10 + k) - 0.5);
            a = b;
        }
    }
}

/// One flake of ash on its way down.
pub(super) fn ash(p: Vec2, c: &Cell, time: f32) -> Option<(Vec3, f32, f32)> {
    let fall = 7. + 4. * dice(p, 9, 0, 0);
    let clock = time / fall + dice(p, 9, 0, 1);
    let (turn, u) = (clock.floor() as i32, clock.rem_euclid(1.));
    let r = |lane| dice(p, 9, turn, lane);
    if r(2) > (0.45 * c.fallout).sqrt().min(0.9) { return None; }
    let sway = Vec2::new((time * 0.9 + TAU * r(3)).sin(), (time * 0.7 + TAU * r(4)).cos()) * 2.5;
    let at = p + SPAN * (Vec2::new(r(5), r(6)) - 0.5) + sway + c.wind.clamp_length_max(8.) * (u - 1.) * 1.5;
    let show = (6. * u).min(1.) * (12. * (1. - u)).min(1.);
    Some((at.extend(c.height + 0.4 + (34. + 26. * r(7)) * (1. - u)), 1.1 + 1.3 * r(8), show))
}

impl ParticleRenderFrame {
    pub(super) fn add_rays(&mut self, mirror: Option<&mut Self>, cells: &[(Vec2, Cell)], visible: &impl Fn(Vec3) -> bool) {
        let mut out = Vec::new();
        for (p, c) in cells.iter().filter(|(p, c)| dangerous(c) && visible(Vec3::new(p.x, c.height, p.y))) {
            tracks(*p, c, self.uniforms.time, &mut out);
            if out.len() > MOST { break; }
        }
        if let Some(mirror) = mirror.filter(|m| m.uniforms.source_z_up != 0) { mirror.push_streaks(out.clone()); }
        self.push_streaks(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(fallout: f32) -> usize {
        let mut out = Vec::new();
        for i in 0..400 {
            let c = Cell { fallout, height: 5., ..Default::default() };
            if dangerous(&c) { tracks(Vec2::new((i % 20) as f32, (i / 20) as f32) * SPAN, &c, 3., &mut out); }
        }
        assert!(out.iter().all(|v| v.position[2] >= 5.));
        out.len()
    }

    #[test]
    fn the_crackle_reads_the_dose() {
        assert_eq!(count(0.09), 0);
        assert!(0 < count(0.2) && 3 * count(0.2) < count(1.) && count(1.) < count(4.) && count(4.) < MOST);
    }
}
