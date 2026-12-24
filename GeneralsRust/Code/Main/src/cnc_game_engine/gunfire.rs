//! What the local player can see of the shooting, copied with each published
//! tick: bullets, the energy behind every cloud, and hulls that smoke.
//! Presentation-only state owned by this engine instance.
#![cfg(feature = "game_client")]
use crate::game_logic::{GameLogic, KindOf};
use crate::game_logic::gunnery::{self, ROUND_TICKS, Round, noise};
use crate::presentation_frame::PresentationFrame;
use game_client::effects::particle_renderer::{Charge, ChargeKind, GunRound, Motor, SmokingHull, Wake, Worksite};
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
    wakes: Vec<Wake>,
    sites: Vec<Worksite>,
    pub(crate) falls: Vec<gunnery::Fall>,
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
        self.falls.clone_from(&world.falls);
        self.hulls.clear();
        self.motors.clear();
        self.wakes.clear();
        let before = std::mem::take(&mut self.sites);
        if !world.motion_rules.enhanced() { return; }
        for row in frame.objects.iter().filter(|row| row.under_construction && !row.destroyed && seen(row.position)) {
            let (seed, done) = (row.id.0.wrapping_mul(0x9E37_79B9), row.construction_percent);
            let old = before.iter().find(|s| s.seed == seed);
            // An untouched site is silent.
            let busy = match old {
                Some(old) if done <= old.done => old.busy,
                Some(_) => world.frame,
                None => 0,
            };
            self.sites.push(Worksite {
                at: row.position.xzy(), yaw: -row.orientation, radius: row.selection_radius,
                height: row.max_height_above_position, done, seed, busy,
            });
        }
        self.motors.extend(world.combat_system.projectiles_snapshot().into_iter()
            .filter(|p| !p.exhaust_name.is_empty() && !p.exhaust_name.eq_ignore_ascii_case("none") && seen(p.position))
            .map(|p| Motor { at: p.position.lerp(gunnery::nozzle(&p.exhaust_name, p.position, p.velocity), 0.45).xzy(), velocity: p.velocity.xzy(), damage: p.damage, seed: p.id.0.wrapping_mul(0x9E37_79B9) }));
        self.wakes.extend(world.wakes.iter().filter_map(|w| {
            let points: Vec<_> = w.points.iter().filter(|(at, _)| seen(*at)).map(|(at, tick)| (at.xzy(), *tick as f32)).collect();
            (points.len() > 1).then_some(Wake { points, size: w.size, seed: w.id.wrapping_mul(0x9E37_79B9) })
        }));
        // Fires left in the rubble burn down slowly, each at its own pace.
        for fall in world.falls.iter().rev().take(12).filter(|f| seen(f.at)) {
            for spot in 0..3u32 {
                let r = |lane| noise(fall.id.0 as u32 ^ (spot * 977), lane);
                let age = world.frame.saturating_sub(fall.tick) as f32 / gunnery::SMOULDER as f32;
                let loss = (1. - age / (0.35 + 0.65 * r(1))).clamp(0., 1.);
                if age < 0.02 || loss <= 0. { continue; }
                let away = glam::Vec3::new(r(2) - 0.5, 0., r(3) - 0.5) * (1.1 * fall.radius);
                self.hulls.push(SmokingHull {
                    at: (fall.at + away + glam::Vec3::Y * 3.).xzy(), velocity: glam::Vec3::ZERO, size: 10. + 9. * r(4), loss,
                    seed: (fall.id.0 as u32).wrapping_mul(0x9E37_79B9) ^ spot,
                });
            }
        }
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
        !self.rounds.is_empty() || !self.hulls.is_empty() || !self.motors.is_empty() || !self.wakes.is_empty() || !self.sites.is_empty()
    }

    /// Trails up to where each missile is shown, `lag` ticks behind the world.
    pub(crate) fn wakes(&self, now: u32, lag: f32) -> Vec<Wake> {
        let now = now as f32 - lag.clamp(0., 1.);
        self.wakes.iter().map(|wake| {
            let mut wake = wake.clone();
            while let [.., before, last] = wake.points[..] && last.1 > now {
                wake.points.pop();
                if before.1 < now {
                    let t = (now - before.1) / (last.1 - before.1);
                    wake.points.push((before.0.lerp(last.0, t), now));
                    break;
                }
            }
            wake
        }).collect()
    }

    pub(crate) fn sites(&self, now: u32) -> Vec<Worksite> {
        self.sites.iter().filter(|s| s.busy > 0 && now < s.busy + 12).copied().collect()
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
