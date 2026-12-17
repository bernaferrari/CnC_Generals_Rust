//! A local overlap field for simultaneous impacts. Air uses all three
//! coordinates. A surface projects its pulses onto its own horizontal sheet.
use super::Receiver;
use glam::{IVec3, Vec2, Vec3};
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub struct Pulse {
    layer: Option<Receiver>,
    point: Vec3,
    strength: f32,
}

impl Pulse {
    pub fn airborne(point: Vec3, strength: f32) -> Self {
        Self {
            layer: None,
            point,
            strength,
        }
    }

    pub fn on_floor(point: Vec2, layer: Receiver) -> Self {
        Self {
            layer: Some(layer),
            point: point.extend(0.),
            strength: 1.,
        }
    }

    // The normalized trilinear weights have unit self-overlap between
    // nodes as well as on them. Floor pulses use only four nodes.
    fn footprint(self) -> impl Iterator<Item = ((Option<Receiver>, IVec3), f32)> {
        let p = self.point / 18.;
        let base = p.floor();
        let high = p - base;
        let low = Vec3::ONE - high;
        let norm = (low * low + high * high).element_product().sqrt();
        let count = if self.layer.is_some() { 4 } else { 8 };
        (0..count).map(move |i| {
            let d = IVec3::new(i & 1, (i >> 1) & 1, i >> 2);
            let w = Vec3::select(d.cmpeq(IVec3::ZERO), low, high);
            (
                (self.layer, base.as_ivec3() + d),
                w.element_product() / norm,
            )
        })
    }
}

#[derive(Default)]
pub struct Overlap(HashMap<(Option<Receiver>, IVec3), f32>);

impl Overlap {
    /// One pass over sources, one query per impact. A lone pulse needs no grid.
    pub fn rebuild(&mut self, mut pulses: impl Iterator<Item = Pulse>) {
        self.0.clear();
        let (Some(a), Some(b)) = (pulses.next(), pulses.next()) else {
            return;
        };
        for pulse in [a, b].into_iter().chain(pulses) {
            for (node, weight) in pulse.footprint() {
                *self.0.entry(node).or_default() += weight * pulse.strength;
            }
        }
    }

    pub fn neighbors(&self, pulse: Pulse) -> f32 {
        if self.0.is_empty() {
            return 0.;
        }
        let total = pulse
            .footprint()
            .map(|(node, w)| w * self.0.get(&node).copied().unwrap_or_default())
            .sum::<f32>();
        let extra = total - pulse.strength;
        if extra < 0.00001 {
            0.
        } else {
            extra * pulse.strength
        }
    }
}

pub fn coverage(neighbors: f32) -> f32 {
    1. / (1. + 0.63 * neighbors)
}

#[test]
fn density_is_local_to_each_floor_and_clears_between_batches() {
    let mut field = Overlap::default();
    let p = Vec2::new(43.25, 72.5);
    let a = Pulse::on_floor(p, Receiver::Terrain);
    let b = Pulse::on_floor(p, Receiver::Layer(2));
    let air = Pulse::airborne(p.extend(0.), 1.);
    let far = Pulse::on_floor(p + Vec2::X * 80., Receiver::Terrain);
    field.rebuild([a, b, air, far, a].into_iter());
    assert!((field.neighbors(a) - 1.).abs() < 1e-5);
    for other in [b, air, far] {
        assert_eq!(field.neighbors(other), 0.);
    }
    field.rebuild(std::iter::repeat_n(a, 512));
    assert!(field.0.len() <= 4);
    assert!((field.neighbors(a) - 511.).abs() < 0.01);
    field.rebuild(std::iter::once(a));
    assert_eq!(field.neighbors(a), 0.);
}
