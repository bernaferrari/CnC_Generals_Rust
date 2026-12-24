//! What the local player can see of the shooting, copied with each published
//! tick: bullets, the energy behind every cloud, and hulls that smoke.
//! Presentation-only state owned by this engine instance.
#![cfg(feature = "game_client")]
use crate::game_logic::{GameLogic, KindOf};
use crate::game_logic::gunnery::{self, ROUND_TICKS, Round, noise};
use crate::presentation_frame::PresentationFrame;
use game_client::effects::particle_renderer::{Charge, ChargeKind, GunRound, Motor, SmokingHull};
use glam::Vec3Swizzles;

/// Share of health at which the first wisp shows.
const HURT: f32 = 0.66;
const MOST_HULLS: usize = 48;

#[derive(Clone, Default)]
pub(crate) struct GunfireTracker {
    rounds: Vec<Round>,
    pub(crate) charges: Vec<Charge>,
    pub(crate) hulls: Vec<SmokingHull>,
    motors: Vec<Motor>,
}

impl GunfireTracker {
    pub(crate) fn observe(&mut self, frame: &PresentationFrame, world: &GameLogic) {
        let seen = |p: glam::Vec3| {
            frame.fow_shell_bypass
                || frame.fow_grid.state_at_world_xy(p.x, p.z) == crate::fow_rendering::PresentationFowGrid::CELL_VISIBLE
        };
        self.rounds.clear();
        self.rounds.extend(world.rounds.iter().filter(|r| world.frame < r.tick + ROUND_TICKS && (seen(r.from) || seen(r.to))));
        self.charges.clear();
        self.charges.extend(world.charges.iter().filter(|c| world.frame < c.tick + gunnery::CHARGE_TICKS).map(|c| Charge {
            kind: match c.kind {
                gunnery::ChargeKind::Gun => ChargeKind::Gun,
                gunnery::ChargeKind::Rocket => ChargeKind::Rocket,
                gunnery::ChargeKind::Blast => ChargeKind::Blast,
            },
            at: c.at.xzy(), tick: c.tick, damage: c.damage, reach: c.reach,
        }));
        self.hulls.clear();
        self.motors.clear();
        if !world.motion_rules.enhanced() { return; }
        self.motors.extend(world.combat_system.projectiles_snapshot().into_iter()
            .filter(|p| !p.exhaust_name.is_empty() && !p.exhaust_name.eq_ignore_ascii_case("none") && seen(p.position))
            .map(|p| Motor { at: p.position.xzy(), velocity: p.velocity.xzy(), damage: p.damage, seed: p.id.0.wrapping_mul(0x9E37_79B9) }));
        for row in &frame.objects {
            if self.hulls.len() >= MOST_HULLS { break; }
            if row.destroyed || row.health_max <= 0. || row.health_current <= 0. || row.health_current >= HURT * row.health_max { continue; }
            let Some(o) = world.host_object(row.id) else { continue };
            if !(o.is_kind_of(KindOf::Vehicle) || o.is_kind_of(KindOf::Aircraft)) || o.contained_by.is_some() || !seen(row.position) { continue; }
            let shape = o.geometry_info();
            let size = shape.major_radius.clamp(5., 24.);
            let back = o.get_transform_matrix().x_axis.truncate() * (-0.35 * size);
            let deck = (row.position + back + glam::Vec3::Y * (0.65 * shape.height.clamp(4., 20.))).xzy();
            self.hulls.push(SmokingHull {
                at: deck, velocity: o.movement.velocity.xzy(), size,
                loss: (1. - row.health_current / (HURT * row.health_max)).clamp(0., 1.),
                seed: row.id.0.wrapping_mul(0x9E37_79B9),
            });
        }
    }

    pub(crate) fn active(&self) -> bool {
        !self.rounds.is_empty() || !self.hulls.is_empty() || !self.motors.is_empty()
    }

    pub(crate) fn motors(&self, lag: f32) -> Vec<Motor> {
        let back = lag.clamp(0., 1.) * generals_sim::time::LOGIC_FRAME_TIMESTEP;
        self.motors.iter().map(|m| Motor { at: m.at - m.velocity * back, ..*m }).collect()
    }

    /// `lag` is how many ticks the shown pose trails the completed one.
    pub(crate) fn sources(&self, now: u32, lag: f32) -> Vec<GunRound> {
        self.rounds.iter().map(|r| GunRound {
            from: r.from.xzy(),
            to: r.to.xzy(),
            // A tick's work is published under the next number. Weapons act on
            // whole ticks, so spread the shots of one tick over the next two.
            age: (now as f32 - 1. - r.tick as f32 - lag.clamp(0., 1.) - 1.6 * noise(r.seed, 5))
                * generals_sim::time::LOGIC_FRAME_TIMESTEP,
            seed: r.seed,
            calibre: r.calibre,
            struck: r.struck,
        }).collect()
    }
}
