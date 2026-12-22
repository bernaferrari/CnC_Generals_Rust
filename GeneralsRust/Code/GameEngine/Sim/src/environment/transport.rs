//! Short lived surface transport. One contact probe supplies the terrain,
//! waterline and barriers for slicks, fragments and travelling wave crests.
//! Y up, seconds. Integrated by the world, including off-camera and headless steps.
use super::landscape::Ground;
use crate::material::Material;
use glam::{Vec2, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};

const LIMIT: usize = 384;
const STEP: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Load {
    Fuel,
    Fragment(Material),
    Crest,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub at: Vec3,
    pub radius: f32,
    pub material: Material,
    pub fuel: f32,
    pub direction: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bed {
    pub height: f32,
    pub water: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Patch {
    pub at: Vec3,
    pub velocity: Vec2,
    pub load: Load,
    pub radius: f32,
    pub amount: f32,
    pub burning: bool,
    pub age: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Transport {
    patches: Vec<Patch>,
    elapsed: f32,
}

impl Transport {
    pub(crate) fn valid(&self) -> bool {
        self.patches.len() <= LIMIT
            && (0. ..STEP).contains(&self.elapsed)
            && self.patches.iter().all(|p| {
                p.at.is_finite()
                    && p.velocity.is_finite()
                    && (0. ..=120.).contains(&p.radius)
                    && (0. ..=1.).contains(&p.amount)
                    && (0. ..=24.).contains(&p.age)
            })
    }

    pub(crate) fn fingerprint(&self, put: &mut impl FnMut(u32)) {
        put(self.elapsed.to_bits());
        put(self.patches.len() as u32);
        for p in &self.patches {
            put(match p.load {
                Load::Fuel => 0,
                Load::Crest => 1,
                Load::Fragment(m) => 2 + m as u32,
            });
            put(p.burning as u32);
            for n in
                p.at.to_array()
                    .into_iter()
                    .chain(p.velocity.to_array())
                    .chain([p.radius, p.amount, p.age])
            {
                put(n.to_bits());
            }
        }
    }

    pub fn patches(&self) -> &[Patch] {
        &self.patches
    }

    fn put(&mut self, p: Patch) {
        if self.patches.len() < LIMIT {
            self.patches.push(p);
        }
    }

    /// Split displaced water by angle. Each crest travels independently,
    /// so a headland only reflects the part of the wave it faces.
    pub fn displace(&mut self, at: Vec3, radius: f32, energy: f32) {
        if !at.is_finite()
            || !radius.is_finite()
            || !energy.is_finite()
            || radius <= 0.
            || energy <= 0.
        {
            return;
        }
        let count = ((radius / 3.).ceil() as usize).clamp(8, 24);
        for i in 0..count {
            let ray = Vec2::from_angle(std::f32::consts::TAU * i as f32 / count as f32);
            self.put(Patch {
                at,
                velocity: ray * (24. + 16. * energy.min(2.)),
                load: Load::Crest,
                radius: (radius * 0.38).clamp(5., 22.),
                amount: energy.min(1.),
                burning: false,
                age: 0.,
            });
        }
    }

    pub fn release(&mut self, event: Release, bed: Bed) {
        if !event.at.is_finite()
            || !event.radius.is_finite()
            || !bed.height.is_finite()
            || !event.direction.is_finite()
            || !event.fuel.is_finite()
        {
            return;
        }
        let at = event.at.with_y(bed.height);
        let r = event.radius.clamp(4., 48.);
        let bias = event.direction.clamp_length_max(1.);
        if bed.water {
            self.displace(at, r, r / 24.);
        }
        // Equal angular sectors keep the initial spill volume independent
        // of hull size. Porous banks absorb more of it during travel.
        let fuel = event.fuel.clamp(0., 1.);
        for i in 0..6 {
            let ray = Vec2::from_angle(i as f32 * std::f32::consts::TAU / 6.);
            let p = Patch {
                at,
                velocity: (ray + bias) * (6. + 0.4 * r),
                load: Load::Fragment(event.material),
                radius: (r * 0.14).clamp(1., 4.),
                amount: 1.,
                burning: false,
                age: 0.,
            };
            self.put(p);
            if fuel > 0. {
                self.put(Patch {
                    load: Load::Fuel,
                    amount: fuel / 6.,
                    radius: r * 0.39,
                    ..p
                });
            }
        }
    }

    /// Called on the completed-tick clock. No work in an empty world.
    pub fn advance(
        &mut self,
        dt: f32,
        field: &mut Ground,
        rain: f32,
        wind: Vec2,
        mut bed: impl FnMut(Vec2) -> Bed,
        mut clear: impl FnMut(Vec3, Vec3) -> bool,
        heat: impl Fn(Vec3) -> f32,
    ) {
        if self.patches.is_empty() {
            self.elapsed = 0.;
            return;
        }
        if !dt.is_finite() || dt <= 0. {
            return;
        }
        self.elapsed += dt.min(1.);
        while self.elapsed + 1.0e-6 >= STEP {
            self.elapsed = (self.elapsed - STEP).max(0.);
            self.patches.retain_mut(|p| {
                let xy = p.at.xz();
                let here = field.level(xy, bed(xy));
                let sample = field.sample(xy);
                p.age += STEP;
                let current = (sample.current + (wind + sample.wind) * 0.28).clamp_length_max(45.);
                let mut sink = 0.;
                match p.load {
                    Load::Crest => {
                        if !here.water {
                            return false;
                        }
                        p.amount *= 0.925;
                        p.radius += STEP * 3.;
                        field.wave(xy, p.velocity * (p.amount * 0.07));
                    }
                    Load::Fragment(m) => {
                        if !here.water {
                            field.deposit(xy, super::landscape::Deposit::Debris, p.amount * 0.42);
                            if m == Material::Metal {
                                field.conductor(xy);
                            }
                            return false;
                        }
                        let density = m.props().density;
                        sink = (density - Material::Water.props().density).max(0.) * p.age * 5.;
                        if sink > 4. {
                            return false;
                        }
                        p.velocity = p.velocity.lerp(current, 0.18);
                        p.amount -= STEP * 0.09;
                    }
                    Load::Fuel => {
                        let grade = if here.water {
                            Vec2::ZERO
                        } else {
                            let height = |q: Vec2, bed: &mut dyn FnMut(Vec2) -> Bed| {
                                field.level(q, bed(q)).height
                            };
                            let mut slope = |axis: Vec2| {
                                (height(xy - axis * 4., &mut bed)
                                    - height(xy + axis * 4., &mut bed))
                                    / 8.
                            };
                            Vec2::new(slope(Vec2::X), slope(Vec2::Y)).clamp_length_max(1.)
                        };
                        p.velocity = if here.water {
                            p.velocity.lerp(current, 0.12)
                        } else {
                            p.velocity * 0.84 + grade * 2.8
                        };
                        p.radius = (p.radius + STEP * 0.6).min(22.);
                        let soak = if here.water {
                            0.
                        } else {
                            sample.material.props().porosity
                        };
                        p.amount -= STEP * (0.003 + 0.012 * soak);
                        // The slick supplies the film that tires can pick up.
                        p.amount -=
                            field.spill(xy, p.amount * if here.water { 0.009 } else { 0.022 });
                        p.burning |= sample.heat.max(heat(p.at + Vec3::Y))
                            > 0.32 + 0.25 * sample.saturation();
                        if p.burning {
                            p.amount -= STEP * (0.022 + 0.02 * rain);
                            field.burn(xy, p.amount.min(0.03) * 2.);
                        }
                    }
                }
                if p.amount <= 0.002 || p.age >= 24. {
                    return false;
                }
                let next = xy + STEP * p.velocity;
                let there = field.level(next, bed(next));
                let end = Vec3::new(next.x, there.height, next.y);
                let blocked = !clear(p.at.with_y(here.height + 1.), end + Vec3::Y)
                    || (here.water && !there.water)
                    || there.height > here.height + 0.65;
                if blocked {
                    if p.load == Load::Crest
                        && !there.water
                        && there.height - here.height < 5.
                        && clear(p.at.with_y(here.height + 1.), end + Vec3::Y)
                    {
                        field.wet(next, p.amount * 0.16);
                    }
                    // Reflect the normal component. Skimming the bank retains
                    // tangential speed. A wall with no grade returns the pulse.
                    let edge = |v: Bed| {
                        if v.water != here.water {
                            1.
                        } else {
                            v.height - here.height
                        }
                    };
                    let normal = Vec2::new(
                        edge(bed(xy + Vec2::X * 5.)) - edge(bed(xy - Vec2::X * 5.)),
                        edge(bed(xy + Vec2::Y * 5.)) - edge(bed(xy - Vec2::Y * 5.)),
                    )
                    .try_normalize()
                    .unwrap_or_else(|| p.velocity.normalize_or_zero());
                    p.velocity -= 1.8 * normal.dot(p.velocity) * normal;
                    if p.load == Load::Crest {
                        p.amount *= 0.56;
                    } else {
                        p.velocity *= 0.4;
                    }
                    p.at.y = here.height - sink;
                } else {
                    p.at = end - Vec3::Y * sink;
                }
                true
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release(material: Material) -> Release {
        Release {
            at: Vec3::new(96., 0., 96.),
            radius: 20.,
            material,
            fuel: 1.,
            direction: Vec2::ZERO,
        }
    }
    fn river(_: Vec2) -> Bed {
        Bed {
            height: 0.,
            water: true,
        }
    }
    #[test]
    fn shores_reflect_crests_and_receive_spray_while_metal_sinks_and_wood_floats() {
        let mut field = Ground::default();
        let mut t = Transport::default();
        for m in [Material::Metal, Material::Wood] {
            t.release(release(m), river(Vec2::ZERO));
        }
        for _ in 0..6 {
            t.advance(
                STEP,
                &mut field,
                0.,
                Vec2::ZERO,
                |p| Bed {
                    height: 0.,
                    water: p.x < 112.,
                },
                |_, _| true,
                |_| 0.,
            );
        }
        assert!(
            t.patches()
                .iter()
                .any(|p| p.load == Load::Crest && p.at.x > 100. && p.velocity.x < 0.)
        );
        assert!(field.iter().any(|(q, c)| q.x >= 112. && c.water > 0.));
        assert!(
            t.patches()
                .iter()
                .any(|p| p.load == Load::Fragment(Material::Wood))
        );
        assert!(
            !t.patches()
                .iter()
                .any(|p| p.load == Load::Fragment(Material::Metal))
        );
        assert!(t.patches().iter().all(|p| p.at.x <= 112.));
    }
    #[test]
    fn fuel_runs_downhill_ignites_and_goes_to_sleep_inside_a_fixed_budget() {
        let mut t = Transport::default();
        let mut f = Ground::default();
        let slope = |p: Vec2| Bed {
            height: 64. - p.x * 0.5,
            water: false,
        };
        let e = release(Material::Metal);
        t.release(e, slope(e.at.xz()));
        t.advance(1., &mut f, 0., Vec2::ZERO, slope, |_, _| true, |_| 0.);
        assert!(t.patches().iter().all(|p| !p.burning && p.velocity.x > 0.));
        for p in t.patches() {
            f.burn(p.at.xz(), 2.);
        }
        t.advance(STEP, &mut f, 0., Vec2::ZERO, slope, |_, _| true, |_| 0.);
        assert!(t.patches().iter().all(|p| p.burning));
        for _ in 0..50 {
            t.displace(e.at, 30., 1.);
        }
        assert_eq!(t.patches().len(), LIMIT);
        for _ in 0..26 {
            t.advance(1., &mut f, 0., Vec2::ZERO, slope, |_, _| true, |_| 0.);
        }
        assert!(t.patches().is_empty());
    }
}
