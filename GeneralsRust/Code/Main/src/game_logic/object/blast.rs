//! Post-damage blast response. Direct, radial and combined hits share
//! one energy scale, resistance, launch and landing path. No RNG or timers.
use super::{KindOf, Object, Vec3};
use crate::game_logic::combat::DamageType;
use generals_sim::special_power_strikes::{NEUTRON_PEAK_DAMAGE, NEUTRON_PEAK_PUSH};

#[derive(Clone, Copy, Default)]
pub(in crate::game_logic) enum BlastContact {
    #[default]
    Direct,
    Radial {
        offset: Vec3,
        radius: f32,
    },
    /// The field resolves all contributors after the final damage callback.
    Combined(Vec3),
}

impl BlastContact {
    pub(in crate::game_logic) fn origin(
        self,
        at: Vec3,
        source: impl FnOnce() -> Option<Vec3>,
    ) -> Option<Vec3> {
        match self {
            Self::Direct => source(),
            Self::Radial { offset, .. } => Some(at - offset),
            Self::Combined(origin) => Some(origin),
        }
    }

    pub(in crate::game_logic) fn load(
        self,
        kind: DamageType,
        damage: f32,
        shock: Option<Vec3>,
        incoming: impl FnOnce() -> Vec3,
    ) -> Option<BlastLoad> {
        use DamageType::*;
        if !matches!(
            kind,
            Explosive | InfantryMissile | JetMissiles | StealthJetMissiles | AuroraBomb | LandMine
        ) {
            return None;
        }
        let (radial, weight) = match self {
            Self::Combined(_) => return None,
            Self::Direct => (Vec3::ZERO, 1.),
            Self::Radial { offset, radius } => {
                // Health bands can be flat. Couple less momentum near the rim.
                let fraction = (offset.length() / radius.max(1.)).min(1.);
                (offset, 1. - 0.75 * fraction * fraction)
            }
        };
        let dir = shock
            .unwrap_or(radial)
            .with_y(0.)
            .try_normalize()
            .or_else(|| radial.with_y(0.).try_normalize())
            .unwrap_or_else(|| incoming().with_y(0.).normalize_or_zero());
        let mut load = BlastLoad::default();
        load.add(dir, NEUTRON_PEAK_PUSH, damage * weight);
        Some(load)
    }
}

/// A single response per casualty. Heat adds, while opposing horizontal
/// impulses cancel and redirect part of the pressure upward.
#[derive(Default, Clone, Copy)]
pub(in crate::game_logic) struct BlastLoad {
    heat: f32,
    lateral: Vec3,
    pressure: f32,
}

impl BlastLoad {
    pub(in crate::game_logic) fn add(&mut self, outward: Vec3, force: f32, damage: f32) {
        if !damage.is_finite() || damage <= 0. {
            return;
        }
        let exposure = damage / NEUTRON_PEAK_DAMAGE;
        let speed = force * exposure.sqrt();
        self.heat += exposure;
        self.lateral += outward * speed;
        self.pressure += speed;
    }

    pub(in crate::game_logic) fn has_heat(self) -> bool {
        self.heat > 0.
    }

    pub(in crate::game_logic) fn consume_shell(self, body: &mut Object) -> bool {
        if !body.is_alive() && body.blast_response_threshold().is_some_and(|limit| self.heat >= limit) {
            body.retire_death_shell();
            return true;
        }
        false
    }

    pub(in crate::game_logic) fn resolve(self, body: &mut Object) {
        if !self.has_heat() || body.is_alive() || self.consume_shell(body) {
            return;
        }
        if body.is_kind_of(KindOf::Infantry) && body.blast_response_threshold().is_some() {
            let compression = (self.pressure - self.lateral.length()).max(0.);
            body.throw_death_shell(
                self.lateral.clamp_length_max(3.),
                (self.pressure + 0.5 * compression).min(4.),
            );
        }
    }
}

impl Object {
    /// Only exposed soft bodies and ground chassis leave a thermal imprint.
    /// Aircraft still need their crash path. Occupants follow their container.
    pub(in crate::game_logic) fn blast_response_threshold(&self) -> Option<f32> {
        if self.contained_by.is_some() || self.is_kind_of(KindOf::Aircraft) {
            None
        } else if self.is_kind_of(KindOf::Infantry) {
            Some(0.5)
        } else if self.is_kind_of(KindOf::Vehicle) && !self.status.airborne_target {
            // Parked civilian vehicles are light, crushable chassis. Armour
            // keeps its higher threshold even at low remaining health.
            Some(if self.crushable_level == 1 && self.health.maximum <= 200. { 0.34 } else { 0.70 })
        } else if self.is_kind_of(KindOf::DefensiveWall) && self.health.maximum <= 200. {
            // Some scenery (including barricades of junked cars) is a
            // destructible wall. Keep its blocking footprint until death.
            Some(0.48)
        } else {
            None
        }
    }

    pub(crate) fn retired_blast_shell(&self) -> bool {
        self.drawable_hidden
            && self.status.no_collisions
            && self.health.current <= 0.
            && self.blast_response_threshold().is_some()
    }

    /// Redirect the authored death fling once. SlowDeath has already converted
    /// marching speeds to distances per tick and consumed its random draws.
    /// The ordinary gravity, sweep and landing code takes over here.
    fn throw_death_shell(&mut self, lateral: glam::Vec3, pressure: f32) {
        if self.slow_death.is_none() || self.drawable_hidden || pressure <= 0. {
            return;
        }
        let speed = self.shock.resisted_force(lateral.with_y(pressure));
        let lift = (2. * self.physics_gravity().abs() * speed.y * 7.).sqrt();
        if lift > 0. {
            self.movement.velocity = (speed * 0.72).with_y(lift);
            self.invalidate_velocity_magnitude();
            self.physics_motion.allow_to_fall = true;
            // A soft landing absorbs the impact. Do not inherit the generic
            // debris fling's negative friction or elastic rebound.
            self.set_extra_friction(0.);
            self.shock.allow_bounce = false;
        }
    }
}
