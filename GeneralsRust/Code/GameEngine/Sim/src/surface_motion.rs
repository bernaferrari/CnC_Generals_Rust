//! Motion-to-environment coupling. Y-up, world units per second.
//! A contact is a value, never an emitter with a second clock.
use crate::airflow::{self, WingWake};
use crate::environment::{CELL, EnvironmentField, Receiver, SurfaceEffect};
use glam::{Vec2, Vec3, Vec3Swizzles};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coupling {
    Foot,
    Hull,
    Rotor,
    Wing,
    Collapsing,
}

/// Frozen kinematics. Clearance is relative to the current support.
/// The caller resolves water contact independently of seabed height.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub position: Vec3,
    pub velocity: Vec3,
    pub radius: f32,
    pub clearance: f32,
    pub in_water: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Footprint {
    pub center: Vec3,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug)]
pub enum Interaction {
    Wash(Footprint, f32),
    Wake(WingWake),
    Travel {
        patch: Footprint,
        pace: f32,
        direction: Vec2,
        wet: bool,
        displacement: Option<Footprint>,
    },
    Collapse(Footprint),
}

#[derive(Clone, Copy, Debug)]
pub enum Pressure {
    Rotor(Footprint),
    Hull(Footprint),
}

/// Instantaneous pressure follows the body. Only a supported wake persists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Live,
    Residual,
}

impl Motion {
    pub fn resolve(self, coupling: Coupling) -> Option<Interaction> {
        if !self.position.is_finite()
            || !self.velocity.is_finite()
            || !self.radius.is_finite()
            || !self.clearance.is_finite()
        {
            return None;
        }
        let patch = |radius| Footprint {
            center: self.position,
            radius,
        };
        let radius = self.radius.max(4.);
        match coupling {
            Coupling::Rotor if self.clearance > 2. => {
                let disc = airflow::rotor_radius(radius);
                Some(Interaction::Wash(
                    patch(disc),
                    airflow::rotor_clearance(self.clearance, disc),
                ))
            }
            Coupling::Wing if self.clearance > 2. => {
                WingWake::new(self.position, self.velocity, radius).map(Interaction::Wake)
            }
            Coupling::Collapsing if self.clearance < -0.5 => {
                Some(Interaction::Collapse(patch(radius * 1.3)))
            }
            Coupling::Foot | Coupling::Hull if self.clearance <= 2. || self.in_water => {
                let speed = self.velocity.xz().length();
                if speed <= 1. || !speed.is_finite() {
                    return None;
                }
                let hull = coupling == Coupling::Hull;
                let displacement = (hull && speed > 2.).then(|| {
                    let beam = radius.clamp(12., 36.);
                    patch(beam * ((speed - 2.) / beam).min(1.).sqrt())
                });
                Some(Interaction::Travel {
                    patch: patch(if hull { radius } else { 3. }),
                    pace: (speed / 40.).min(1.),
                    direction: self.velocity.xz() / speed,
                    wet: self.in_water,
                    displacement,
                })
            }
            _ => None,
        }
    }
}

impl Interaction {
    /// Live pressure is centred. Water remembers the trailing edge, even
    /// when a hull drifts sideways or reverses. Dry travel leaves no wake.
    pub fn pressure(self, phase: Phase) -> Option<Pressure> {
        match self {
            Self::Wash(disc, _) => Some(Pressure::Rotor(disc)),
            Self::Travel {
                displacement: Some(mut patch),
                wet,
                direction,
                ..
            } => {
                if phase == Phase::Residual {
                    if !wet {
                        return None;
                    }
                    patch.center -= Vec3::new(direction.x, 0., direction.y) * (0.75 * patch.radius);
                }
                Some(Pressure::Hull(patch))
            }
            _ => None,
        }
    }

    /// The same admitted contact drives instantaneous motion and lasting ground changes.
    pub fn deposit(
        self,
        field: &mut EnvironmentField,
        dt: f32,
        water_at: impl Fn(Vec3) -> bool,
        exposed: impl Fn(Vec3, Vec2) -> bool,
    ) {
        self.deposit_on(field, Receiver::Terrain, dt, water_at, exposed);
    }

    pub fn deposit_on(
        self,
        field: &mut EnvironmentField,
        receiver: Receiver,
        dt: f32,
        water_at: impl Fn(Vec3) -> bool,
        exposed: impl Fn(Vec3, Vec2) -> bool,
    ) {
        if !dt.is_finite() || dt <= 0. {
            return;
        }
        match self {
            Self::Travel {
                patch, pace, wet, direction, displacement,
            } => {
                let p = patch.center.xz();
                let reaches = |q| exposed(patch.center, q);
                // The bilinear splat preserves unit weight even for tiny
                // contacts. Scale dry traffic by the area it actually covers.
                // A wash or a full-width hull still churns the whole surface.
                let load = 3. * pace * dt;
                let width = 2. * patch.radius / CELL;
                let effect = if !wet && width < 1. {
                    SurfaceEffect::Press { amount: load * width * 0.25, width }
                } else {
                    SurfaceEffect::Disturb(load)
                };
                field.deposit(receiver, p, patch.radius, effect, reaches);
                // Rolling hulls wear ruts into open ground; feet and wading do not.
                if displacement.is_some() && !wet && receiver == Receiver::Terrain {
                    field.wear(p, direction, patch.radius, (0.5 + pace) * dt);
                }
                if wet && receiver == Receiver::Terrain {
                    field.deposit(receiver, p, patch.radius * 1.5, SurfaceEffect::Spray((0.4 + pace) * dt), reaches);
                }
            }
            Self::Collapse(patch) => field.deposit(
                receiver, patch.center.xz(), patch.radius, SurfaceEffect::Disturb(2.5 * dt),
                |q| exposed(patch.center, q),
            ),
            Self::Wash(patch, strength) if strength > 0. => {
                let p = patch.center.xz();
                let spray = water_at(patch.center) && exposed(patch.center, p);
                field.rotor_wash(p, patch.radius, strength * dt, spray, |q| {
                    exposed(patch.center, q)
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::Material;
    fn moving() -> Motion {
        Motion {
            position: Vec3::new(40., 0., 40.),
            velocity: Vec3::X * 20.,
            radius: 16.,
            clearance: 0.,
            in_water: false,
        }
    }

    #[test]
    fn marching_ranks_press_grass_gradually_without_erasing_heavier_tracks() {
        let mut ground = EnvironmentField::new(Vec2::ZERO, 96., 96.);
        ground.set_materials(|_| Material::Turf);
        let m = moving();
        let p = m.position.xz();
        let step = m.resolve(Coupling::Foot).unwrap();
        let dt = 1. / 30.;
        let mut previous = 0.;
        for _ in 0..60 {
            ground.advance(dt);
            // Sixteen overlapping passes over the same coarse sample.
            for _ in 0..16 {
                step.deposit(&mut ground, dt, |_| false, |_, _| true);
            }
            let pressed = ground.sample(p).disturbance;
            assert!(pressed > 0. && pressed - previous < 0.04, "{previous} -> {pressed}");
            previous = pressed;
        }
        assert!((0.1..0.4).contains(&previous));
        ground.disturb(p, 12., 1.);
        let churned = ground.sample(p).disturbance;
        assert!(churned > previous);
        step.deposit(&mut ground, dt, |_| false, |_, _| true);
        assert_eq!(ground.sample(p).disturbance, churned);
        ground.advance(5.);
        assert!(ground.sample(p).disturbance < churned);
    }

    #[test]
    fn contact_is_shared_by_air_and_soil() {
        let mut m = moving();
        let mut ground = EnvironmentField::new(Vec2::ZERO, 96., 96.);
        ground.set_materials(|_| Material::Sand);
        for coupling in [Coupling::Foot, Coupling::Hull] {
            m.clearance = 5.;
            assert!(m.resolve(coupling).is_none());
            m.clearance = 0.;
            let hit = m.resolve(coupling).unwrap();
            let Interaction::Travel { displacement, .. } = hit else {
                panic!()
            };
            assert_eq!(displacement.is_some(), coupling == Coupling::Hull);
            let before = ground.sample(m.position.xz()).disturbance;
            hit.deposit(
                &mut ground,
                1. / 30.,
                |_| unreachable!(),
                |from, _| from == m.position,
            );
            assert!(ground.sample(m.position.xz()).disturbance > before);
        }
        m.velocity = Vec3::Y * 50.;
        assert!(m.resolve(Coupling::Hull).is_none());
    }

    #[test]
    fn collapse_disturbs_its_own_floor_only() {
        let p = Vec2::splat(40.);
        let mut field = EnvironmentField::new(Vec2::ZERO, 128., 128.);
        let floor = Receiver::Layer(2);
        Interaction::Collapse(Footprint { center: Vec3::new(40., 12., 40.), radius: 16. })
            .deposit_on(&mut field, floor, 0.1, |_| false, |_, _| true);
        assert!(field.sample_on(floor, p).disturbance > 0.);
        assert_eq!(field.sample(p).disturbance, 0.);
    }

    #[test]
    fn wet_travel_leaves_pressure_and_moisture_from_the_same_contact() {
        let mut m = moving();
        let dry = m.resolve(Coupling::Hull).unwrap();
        assert!(dry.pressure(Phase::Residual).is_none());
        m.in_water = true;
        m.clearance = 20.; // water is above its bed
        let wet = m.resolve(Coupling::Hull).unwrap();
        let Some(Pressure::Hull(live)) = wet.pressure(Phase::Live) else {
            panic!()
        };
        let Some(Pressure::Hull(wake)) = wet.pressure(Phase::Residual) else {
            panic!()
        };
        assert_eq!(live.center, m.position);
        assert!(wake.center.x < live.center.x);
        let mut ground = EnvironmentField::new(Vec2::ZERO, 96., 96.);
        ground.set_materials(|_| Material::Sand);
        wet.deposit(&mut ground, 0.2, |_| unreachable!(), |_, _| false);
        assert_eq!(ground.sample(m.position.xz()).wetness, 0.);
        assert_eq!(ground.sample(m.position.xz()).disturbance, 0.);
        wet.deposit(&mut ground, 0.2, |_| unreachable!(), |_, _| true);
        assert!(ground.sample(m.position.xz()).wetness > 0.);
        assert!(
            m.resolve(Coupling::Foot)
                .unwrap()
                .pressure(Phase::Live)
                .is_none()
        );
    }

    #[test]
    fn sheltered_rotor_does_not_wet_ground_and_wings_leave_no_disc() {
        let mut m = moving();
        m.clearance = 12.;
        m.position.y = 12.;
        let mut ground = EnvironmentField::new(Vec2::ZERO, 96., 96.);
        ground.set_materials(|_| Material::Sand);
        for kind in [Coupling::Wing, Coupling::Rotor] {
            m.resolve(kind)
                .unwrap()
                .deposit(&mut ground, 0.2, |_| true, |_, _| false);
            assert_eq!(ground.sample(m.position.xz()).wetness, 0.);
        }
        m.resolve(Coupling::Rotor)
            .unwrap()
            .deposit(&mut ground, 0.2, |_| true, |_, _| true);
        assert!(ground.sample(m.position.xz()).wetness > 0.);
    }
}
