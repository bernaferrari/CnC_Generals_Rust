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
    /// A fragment in flight carries its vertical velocity until contact.
    Falling(Material, f32),
    Ember,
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
                    && !matches!(p.load, Load::Falling(_, vy) if !vy.is_finite())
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
                Load::Ember => 0x200,
                Load::Fragment(m) => 2 + m as u32,
                Load::Falling(m, _) => 0x100 + m as u32,
            });
            if let Load::Falling(_, vy) = p.load {
                put(vy.to_bits());
            }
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

    // Leave room for bulk collapses and waves even in a forest fire.
    pub fn shed(&mut self, at: Vec3, velocity: Vec2, material: Material, amount: f32) {
        if self.patches.len() >= LIMIT / 2
            || !at.is_finite()
            || !velocity.is_finite()
            || !(amount > 0.)
        {
            return;
        }
        self.put(Patch {
            at,
            velocity,
            load: Load::Falling(material, 0.),
            radius: 0.85,
            amount: amount.min(0.95),
            burning: false,
            age: 0.,
        });
    }

    /// Rocks and clods riding a slide. They roll on after it has stopped.
    pub fn tumble(&mut self, at: Vec3, velocity: Vec2, material: Material, size: f32) {
        if self.patches.len() < LIMIT * 3 / 4 && at.is_finite() && velocity.is_finite() {
            self.put(Patch {
                at,
                velocity: velocity.clamp_length_max(45.),
                load: Load::Fragment(material),
                radius: size.clamp(0.8, 4.),
                amount: 1.,
                burning: false,
                age: 0.,
            });
        }
    }

    pub fn shed_branches(&mut self, branches: Vec<(Vec3, Vec2, f32)>) {
        for (p, velocity, loss) in branches {
            self.shed(Vec3::new(p.x, p.z, p.y), velocity, Material::Foliage, loss);
        }
    }

    pub(super) fn loft(&mut self, at: Vec3, velocity: Vec2, amount: f32) -> bool {
        if self.patches.len() >= LIMIT / 2 || velocity.length_squared() < 4. {
            return false;
        }
        self.put(Patch {
            at,
            velocity: velocity.clamp_length_max(45.),
            load: Load::Ember,
            radius: 0.45,
            amount,
            burning: true,
            age: 0.,
        });
        true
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
        self.scatter(event, bed, None);
    }

    /// Partition the unsupported wall into descending loads. A vertical
    /// collapse has no horizontal launch impulse. Only the spill spreads radially.
    pub fn collapse(&mut self, event: Release, bed: Bed, speed: f32) {
        if speed.is_finite() && speed > 0. {
            self.scatter(event, bed, Some(speed.min(48.)));
        }
    }

    fn scatter(&mut self, event: Release, bed: Bed, fall: Option<f32>) {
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
            if let Some(speed) = fall {
                // The world already placed the leading edge at impact.
                // The rest of the facade falls behind it, with only a
                // small carry along the direction of structural failure.
                let layer = (i as f32 + 0.5) / 6.;
                let drop = (r * (0.08 + 0.26 * layer)).clamp(1., 10.);
                self.put(Patch {
                    at: at + Vec3::Y * drop,
                    // Opposing pieces carry equal lateral impulse. The total
                    // still follows the failed support, without a rigid stack.
                    velocity: bias * speed * (0.035 + 0.075 * layer)
                        + bias.perp() * (ray.x * speed * 0.092),
                    load: Load::Falling(event.material, -speed * (0.36 - 0.22 * layer)),
                    ..p
                });
            } else {
                self.put(p);
            }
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
                    Load::Ember => {
                        // Follow the wind aloft, including surface gusts. The
                        // initial updraft dies away and gravity wins.
                        p.amount *= (1. - 0.006 - 0.22 * rain).clamp(0., 1.);
                        if p.age > 5. || p.amount < 0.015 {
                            return false;
                        }
                        p.velocity = p
                            .velocity
                            .lerp(wind + sample.wind + sample.gust, 0.24)
                            .clamp_length_max(45.);
                        let next = xy + p.velocity * STEP;
                        let y = p.at.y + (9. - 8. * p.age).max(-7.) * STEP;
                        let floor = field.level(next, bed(next));
                        let end = Vec3::new(next.x, y.max(floor.height + 0.1), next.y);
                        if !clear(p.at, end) {
                            return false;
                        }
                        if y <= floor.height {
                            if !floor.water {
                                field.deposit(next, super::landscape::Deposit::Embers, p.amount);
                            }
                            return false;
                        }
                        p.at = end;
                        return true;
                    }
                    Load::Falling(m, vy) => {
                        // Wind carries the dust. The coarse load only
                        // deflects slightly in a strong passing gust.
                        let response = 0.006 / m.props().density.max(1.);
                        p.velocity = (p.velocity + sample.gust * response).clamp_length_max(8.);
                        let next = xy + p.velocity * STEP;
                        let mut end =
                            Vec3::new(next.x, p.at.y + (vy - 4.905 * STEP) * STEP, next.y);
                        let ground = bed(next);
                        let level = field.level(next, ground);
                        let landed = end.y <= level.height || p.age >= 5.;
                        end.y = end.y.max(level.height);
                        if !clear(p.at, end + Vec3::Y * 0.05) {
                            // Stop on the incident side of the wall. Drop
                            // vertically from there, never through the hull.
                            p.velocity = Vec2::ZERO;
                            end = p.at.with_y(end.y.min(p.at.y));
                            if end.y > here.height && p.age < 5. {
                                p.at = end;
                                p.load = Load::Falling(m, vy.min(0.) - 9.81 * STEP);
                                return true;
                            }
                        } else if !landed {
                            p.at = end;
                            p.load = Load::Falling(m, vy - 9.81 * STEP);
                            return true;
                        }
                        let hit = end.xz();
                        let floor = bed(hit);
                        let contact = field.level(hit, floor);
                        if contact.water {
                            let strength = p.radius
                                * p.amount
                                * m.props().density.sqrt()
                                * (vy.abs() + p.velocity.length())
                                * 0.018;
                            field.splash(hit, p.velocity * 0.28, strength);
                            p.at = end.with_y(contact.height);
                            p.load = Load::Fragment(m);
                            p.age = 0.;
                            return true;
                        }
                        field.land_debris(hit, floor, m, p.amount * p.radius * 0.55);
                        return false;
                    }
                    Load::Fragment(m) => {
                        if !here.water {
                            // It rolls as long as the ground falls away, and
                            // lies where the slope runs out.
                            let mut fall = |axis: Vec2| {
                                (bed(xy - axis * 4.).height - bed(xy + axis * 4.).height) / 8.
                            };
                            let grade = Vec2::new(fall(Vec2::X), fall(Vec2::Y)).clamp_length_max(1.5);
                            p.velocity = (p.velocity * 0.84 + grade * 6.).clamp_length_max(45.);
                            if grade.length_squared() < 0.03 && p.velocity.length_squared() < 64.
                                || p.age > 8.
                            {
                                field.land_debris(xy, bed(xy), m, p.amount * 0.42);
                                return false;
                            }
                        } else {
                            let density = m.props().density;
                            sink = (density - Material::Water.props().density).max(0.) * p.age * 5.;
                            if sink > 4. {
                                return false;
                            }
                            p.velocity = p.velocity.lerp(current, 0.18);
                            p.amount -= STEP * 0.09;
                        }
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
                let mut next = xy + STEP * p.velocity;
                let mut there = field.level(next, bed(next));
                // Fast crests can cross a narrow spit in one tick. Only
                // subdivide long strides and wet-to-dry interfaces.
                if p.load == Load::Crest && here.water {
                    let mut wet = xy;
                    if next.distance_squared(xy) > 9. || !there.water {
                        for _ in 0..2 {
                            let mid = wet.lerp(next, 0.5);
                            let level = field.level(mid, bed(mid));
                            if !level.water {
                                next = mid;
                                there = level;
                            } else if !there.water {
                                wet = mid;
                            } else {
                                break;
                            }
                        }
                    }
                }
                let end = Vec3::new(next.x, there.height, next.y);
                let open = clear(p.at.with_y(here.height + 1.), end + Vec3::Y);
                let blocked =
                    !open || (here.water && !there.water) || there.height > here.height + 0.65;
                if blocked {
                    if p.load == Load::Crest
                        && !there.water
                        && there.height - here.height < 5.
                        && open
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
    #[test]
    fn fast_crest_reflects_off_a_spit_between_two_wet_samples() {
        let mut t = Transport::default();
        let mut field = Ground::default();
        t.displace(Vec3::ZERO, 12., 2.);
        t.advance(
            STEP,
            &mut field,
            0.,
            Vec2::ZERO,
            |p| Bed {
                height: 0.,
                water: !(1.5..4.).contains(&p.x),
            },
            |_, _| true,
            |_| 0.,
        );
        let front = &t.patches()[0];
        assert!(front.at.x < 1.5 && front.velocity.x < 0.);
    }
    #[test]
    fn facade_descends_stops_at_walls_and_lands_on_the_actual_surface() {
        let mut field = Ground::default();
        let mut t = Transport::default();
        let land = |_: Vec2| Bed {
            height: 25.,
            water: false,
        };
        let mut event = release(Material::Metal);
        event.direction = Vec2::X;
        event.at.x = 111.;
        event.fuel = 0.;
        t.collapse(event, land(Vec2::ZERO), 32.);
        let step = |t: &mut Transport, field: &mut Ground| {
            t.advance(
                STEP,
                field,
                0.,
                Vec2::ZERO,
                land,
                |_, to| to.x < 112.,
                |_| 0.,
            );
        };
        let initial = t.patches().to_vec();
        assert!(initial.iter().any(|p| p.velocity.y.abs() > 0.1));
        assert!(initial.iter().map(|p| p.velocity.y).sum::<f32>().abs() < 0.001);
        step(&mut t, &mut field);
        assert!(field.is_empty() && t.valid());
        for (old, new) in initial.iter().zip(t.patches()) {
            assert!(old.at.y > new.at.y && new.at.x < 112.);
        }
        assert!(t.patches().iter().any(|p| p.at.x > event.at.x));
        for _ in 0..45 {
            step(&mut t, &mut field);
        }
        assert!(t.patches().is_empty());
        assert!(field.iter().any(|(p, c)| p.x == 104. && c.conductor > 0.));
        assert!(
            field
                .iter()
                .all(|(p, c)| p.x < 112. && c.height == 25. + c.rubble)
        );
    }
    #[test]
    fn falling_wood_becomes_flotsam_on_contact_and_metal_sinks() {
        let mut field = Ground::default();
        let mut t = Transport::default();
        for m in [Material::Metal, Material::Wood] {
            let mut event = release(m);
            event.direction = Vec2::X;
            event.fuel = 0.;
            t.collapse(
                event,
                Bed {
                    height: 4.,
                    water: false,
                },
                24.,
            );
        }
        for _ in 0..40 {
            t.advance(STEP, &mut field, 0., Vec2::ZERO, river, |_, _| true, |_| 0.);
        }
        assert_eq!(t.patches().len(), 6);
        assert!(
            t.patches()
                .iter()
                .all(|p| p.load == Load::Fragment(Material::Wood))
        );
        assert!(
            field
                .iter()
                .any(|(_, c)| c.impulse.length_squared() > 0. || c.current.length_squared() > 0.)
        );
        assert!(field.iter().all(|(_, c)| c.rubble == 0.));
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
        assert!(t.patches().iter().all(|p| p.burning == (p.load == Load::Fuel)));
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
