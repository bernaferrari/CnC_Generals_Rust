//! The air over dead ground: fine ash still coming down, and sparks that the
//! smouldering edge throws into the wind. Every piece travels. All of it is a
//! function of the dose, the wind and the clock.
use super::*;
use super::gunfire::streak;
use generals_sim::environment::landscape::{Cell, FALLOUT_HARMS, SPAN};
use generals_sim::material::Material;
use glam::Vec2;
use std::collections::HashSet;
use std::f32::consts::TAU;

const SLOTS: u32 = 3;
/// Never more sparks than this, however many bombs fall.
const MOST: usize = 600;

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

/// Where a spark that left `from` is after `age` seconds: thrown up by the
/// heat, slowed by the air and carried off by the wind.
fn flight(from: Vec3, wind: Vec2, rise: f32, turn: f32, age: f32) -> Vec3 {
    let gone = 1. - (-1.6 * age).exp();
    let curl = Vec2::from_angle(turn + 3.1 * age) * (1.6 + 2.2 * age);
    from + (wind * (age - 0.6 * gone) + curl - Vec2::from_angle(turn) * 1.6).extend(rise * gone)
}

fn sparks(p: Vec2, c: &Cell, time: f32, out: &mut Vec<ParticleVertex>) {
    for slot in 0..SLOTS {
        let life = 0.9 + 0.9 * dice(p, slot, 0, 0);
        let clock = time / (life * 1.7) + dice(p, slot, 0, 1);
        let (turn, age) = (clock.floor() as i32, clock.rem_euclid(1.) * life * 1.7);
        let r = |lane| dice(p, slot, turn, lane);
        if age > life || r(2) > 0.6 * (1. - c.saturation()) { continue; }
        let from = (p + SPAN * (Vec2::new(r(4), r(5)) - 0.5)).extend(c.height + 0.5);
        let wind = (c.wind + c.gust).clamp_length_max(14.);
        let at = |t: f32| flight(from, wind, 10. + 16. * r(6), TAU * r(7), t.max(0.));
        let cold = age / life;
        let hot = Vec3::new(2.8, 1.5, 0.45).lerp(Vec3::new(0.9, 0.16, 0.03), cold);
        out.push(streak(at(age - 0.07), at(age), 0.9 + 0.7 * r(8), hot, hot * 0.5, (1. - cold * cold) * (14. * age).min(1.)));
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

fn tile(p: Vec2) -> (i32, i32) { let k = (p / SPAN).floor(); (k.x as i32, k.y as i32) }

/// Dead cells with living ground next to them.
fn edge(cells: &[(Vec2, Cell)]) -> impl Iterator<Item = &(Vec2, Cell)> {
    let dead: HashSet<_> = cells.iter().filter(|(_, c)| dangerous(c)).map(|(p, _)| tile(*p)).collect();
    cells.iter().filter(move |(p, c)| {
        let (x, y) = tile(*p);
        dangerous(c) && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(i, k)| !dead.contains(&(x + i, y + k)))
    })
}

impl ParticleRenderFrame {
    pub(super) fn add_edge_sparks(&mut self, mirror: Option<&mut Self>, cells: &[(Vec2, Cell)], visible: &impl Fn(Vec3) -> bool) {
        let mut out = Vec::new();
        for (p, c) in edge(cells).filter(|(p, c)| visible(Vec3::new(p.x, c.height, p.y))) {
            sparks(*p, c, self.uniforms.time, &mut out);
            if out.len() > MOST { break; }
        }
        if let Some(mirror) = mirror.filter(|m| m.uniforms.source_z_up != 0) { mirror.push_streaks(out.clone()); }
        self.push_streaks(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(fallout: f32) -> Vec<(Vec2, Cell)> {
        (0..400).map(|i| (Vec2::new((i % 20) as f32 + 0.5, (i / 20) as f32 + 0.5) * SPAN,
            Cell { fallout, height: 5., ..Default::default() })).collect()
    }

    #[test]
    fn only_the_edge_of_dead_ground_throws_sparks() {
        assert_eq!(edge(&field(0.09)).count(), 0);
        assert_eq!(edge(&field(1.)).count(), 76);
    }

    #[test]
    fn no_spark_hangs_in_the_air() {
        let cell = Cell { fallout: 1., height: 5., ..Default::default() };
        let mut seen = 0;
        for i in 0..200 {
            let mut out = Vec::new();
            sparks(Vec2::new(8., 8.), &cell, i as f32 * 0.21, &mut out);
            seen += out.len();
            assert!(out.iter().all(|v| v.position[2] >= 5.));
        }
        assert!(seen > 20);
        for age in [0.1, 0.5, 1., 1.6] {
            let at = |t| flight(Vec3::ZERO, Vec2::X * 6., 15., 1., t);
            assert!(at(age + 0.1).distance(at(age)) > 0.35, "{age}");
        }
    }
}
