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
        // A shell that strikes a hull also moves it, without a blast wave.
        let shell = matches!(self, Self::Direct) && kind == DamageType::ArmorPiercing;
        if !shell && !crate::game_logic::atmosphere::explosive(kind) {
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
        if body.blast_response_threshold().is_none() {
            return;
        }
        let damage = self.heat * NEUTRON_PEAK_DAMAGE;
        let speed = generals_sim::body::blast_speed(damage, body.physics_get_mass());
        // Opposing blasts cancel sideways and leave only the way up.
        let away = self.lateral / self.pressure.max(1e-3);
        if body.is_kind_of(KindOf::Infantry) {
            body.throw_death_shell(away, speed);
        } else if body.is_kind_of(KindOf::Vehicle) && body.life.slow_death.is_some() {
            let half = body.hull_box();
            let id = body.id.0;
            body.set_loose(half).blast_resultant(id, away, speed);
            body.publish_loose_velocity();
            body.shorten_death(damage);
        }
    }
}

impl Object {
    /// Only exposed soft bodies and ground chassis leave a thermal imprint.
    /// Aircraft still need their crash path. Occupants follow their container.
    pub(in crate::game_logic) fn blast_response_threshold(&self) -> Option<f32> {
        if self.transit.contained_by.is_some() || self.is_kind_of(KindOf::Aircraft) {
            None
        } else if self.is_kind_of(KindOf::Infantry) {
            Some(0.5)
        } else if self.is_kind_of(KindOf::Vehicle) && !self.status.airborne_target {
            // Parked civilian vehicles are light, crushable chassis. Armour
            // keeps its higher threshold even at low remaining health.
            Some(if self.motion.collision.crushable_level == 1 && self.active_body_ledger.health.maximum <= 200. { 0.34 } else { 0.70 })
        } else if self.is_kind_of(KindOf::DefensiveWall) && self.active_body_ledger.health.maximum <= 200. {
            // Some scenery (including barricades of junked cars) is a
            // destructible wall. Keep its blocking footprint until death.
            Some(0.48)
        } else {
            None
        }
    }

    /// Hulls, wrecks and people. Buildings are left to fall down.
    pub(in crate::game_logic) fn vaporises(&self) -> bool {
        self.transit.contained_by.is_none() && !self.display.appearance.drawable_hidden && !self.status.airborne_target
            && !self.is_kind_of(KindOf::Structure) && !self.is_kind_of(KindOf::Aircraft)
            && (self.is_kind_of(KindOf::Vehicle) || self.is_kind_of(KindOf::Infantry)
                || self.is_kind_of(KindOf::Hulk) || self.motion.loose.is_some())
    }

    /// A man the light turned to ash keeps the pose he had. Wind or a touch
    /// takes him apart, by the rule that takes an ash tree apart.
    pub(in crate::game_logic) fn stand_as_ash(&mut self, away: Vec3) {
        let direction = glam::Vec2::new(away.x, away.z).normalize_or(glam::Vec2::X);
        self.display.collapse.topple_data =
            Some(Box::new(crate::game_logic::host_topple::HostToppleData {
                ash: generals_sim::environment::landscape::ash_after(1.),
                dir_x: direction.x,
                dir_y: direction.y,
                ..Default::default()
            }));
        self.set_physical_velocity(Vec3::ZERO);
        self.motion.physics_motion.allow_to_fall = false;
        self.motion.shock.allow_bounce = false;
        self.set_status_no_collisions(true);
    }

    pub(crate) fn retired_blast_shell(&self) -> bool {
        self.display.appearance.drawable_hidden
            && self.status.no_collisions
            && self.active_body_ledger.health.current <= 0.
            && self.blast_response_threshold().is_some()
    }

    /// A hull hit far harder than it can stand does not wait to burn: ammo
    /// and fuel go with the blow. Weaker kills keep their authored fire.
    fn shorten_death(&mut self, damage: f32) {
        if damage < 0.55 * self.active_body_ledger.health.maximum {
            return;
        }
        let Some(timer) = self.life.slow_death.as_mut() else { return };
        let now = timer.begin_frame;
        timer.destroy_at_frame = timer.destroy_at_frame.min(now + 4);
        if let Some(native) = self.life.native_die_runtime.slow_death.as_mut() {
            native.midpoint_frame = native.midpoint_frame.min(now + 2);
        }
    }

    /// Redirect the authored death fling after SlowDeath draws its impulse.
    /// The ordinary gravity, sweep and landing code takes over here.
    fn throw_death_shell(&mut self, lateral: glam::Vec3, pressure: f32) {
        if self.life.slow_death.is_none() || self.display.appearance.drawable_hidden || pressure <= 0. {
            return;
        }
        let speed = self.motion.shock.resisted_force(lateral.with_y(1.) * pressure);
        if speed.y > 0. {
            // Units per second: a shell lifts him to his knees or his head, and
            // even a bomb no higher than two men.
            let least = |v: f32, most: f32| v / (1. + (v / most) * (v / most)).sqrt();
            let (up, side) = (speed.y * 0.85, speed.with_y(0.).length() * 0.55);
            let keep = if side > 0. { least(side, 46.) / side } else { 0. };
            self.set_physical_velocity((speed * 0.55 * keep).with_y(least(up, 42.)));
            self.motion.physics_motion.allow_to_fall = true;
            // A soft landing absorbs the impact. Do not inherit the generic
            // debris fling's negative friction or elastic rebound.
            self.set_extra_friction(0.);
            self.motion.shock.allow_bounce = false;
        }
    }
}
