//! What the local player can see of the shooting, copied with each published
//! tick: bullets, the energy behind every cloud, and hulls that smoke.
//! Presentation-only state owned by this engine instance.
#![cfg(feature = "game_client")]
use crate::game_logic::{GameLogic, KindOf};
use crate::game_logic::rocket::Rocket;
use crate::game_logic::gunnery::{self, ROUND_TICKS, Round, noise};
use crate::presentation_frame::PresentationFrame;
use game_client::effects::particle_renderer::{Charge, ChargeKind, GunRound, Motor, SCAR_SECONDS, SkyBeam, SmokingHull, Wake, Worksite, Zone, ZoneKind};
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
    beams: Vec<(u32, SkyBeam)>,
    zones: Vec<Standing>,
    pub(crate) falls: Vec<gunnery::Fall>,
    pub(crate) knocks: Vec<gunnery::Knock>,
}

/// Something that stands on a spot, from its first tick until it has faded.
#[derive(Clone, Debug)]
struct Standing {
    id: u32,
    born: u32,
    last: u32,
    zone: Zone,
}

/// Radius of a grown fire whirl.
const WHIRL: f32 = 52.;
/// Seconds an ended zone takes to fade.
const ZONE_FADE: f32 = 1.4;

impl GunfireTracker {
    fn watch_zones(&mut self, world: &GameLogic, seen: &impl Fn(glam::Vec3) -> bool) {
        for o in world.get_objects().registered_values() {
            let name = &o.template_name;
            let reach = o.geometry_info().major_radius;
            let (kind, radius) = if let Some(reach) = o.pulse_reach() {
                (ZoneKind::Pulse, reach)
            } else if name.contains("Firestorm") && !name.contains("Test") {
                (ZoneKind::Whirl, WHIRL)
            } else if o.inferno_fire_field || name.starts_with("FireField") {
                (ZoneKind::Fire, 19.)
            } else if name.starts_with("FireWallSegment") {
                (ZoneKind::Fire, 11.)
            } else {
                continue;
            };
            let at = o.get_position();
            if !seen(at) { continue; }
            let id = o.id.0;
            let slot = self.zones.iter().position(|z| z.id == id).unwrap_or_else(|| {
                self.zones.push(Standing { id, born: world.frame, last: world.frame, zone: Zone {
                    kind, at: at.xzy(), radius, age: 0., left: 0., seed: id.wrapping_mul(0x9E37_79B9),
                } });
                self.zones.len() - 1
            });
            let standing = &mut self.zones[slot];
            standing.last = world.frame;
            (standing.zone.at, standing.zone.radius) = (at.xzy(), radius);
        }
        let ticks = (ZONE_FADE / generals_sim::time::LOGIC_FRAME_TIMESTEP) as u32;
        self.zones.retain(|z| z.born <= world.frame && world.frame - z.last < ticks);
    }

    pub(crate) fn zones(&self, now: u32, lag: f32) -> Vec<Zone> {
        let step = generals_sim::time::LOGIC_FRAME_TIMESTEP;
        self.zones.iter().map(|z| {
            let age = ((now as f32 - z.born as f32 - lag) * step).max(0.);
            // A whirl opens over three seconds, then the air runs out.
            let open = if z.zone.kind == ZoneKind::Whirl { 0.14 + 0.86 * (age / 3.2).min(1.).powf(1.4) } else { 1. };
            Zone { age, left: ZONE_FADE - (now as f32 - lag - z.last as f32).max(0.) * step, radius: z.zone.radius * open, ..z.zone }
        }).collect()
    }

    pub(crate) fn observe(&mut self, frame: &PresentationFrame, world: &GameLogic) {
        let seen = |p: glam::Vec3| {
            frame.fow_shell_bypass
                || frame.fow_grid.state_at_world_xy(p.x, p.z) == crate::fow_rendering::PresentationFowGrid::CELL_VISIBLE
        };
        // A ruin stays on show once found, and so does its smoke.
        let found = |p: glam::Vec3| {
            frame.fow_shell_bypass
                || frame.fow_grid.state_at_world_xy(p.x, p.z) != crate::fow_rendering::PresentationFowGrid::CELL_HIDDEN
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
        self.knocks.clone_from(&world.knocks);
        self.hulls.clear();
        self.motors.clear();
        self.wakes.clear();
        let before = std::mem::take(&mut self.sites);
        if !world.motion_rules.enhanced() { self.beams.clear(); self.zones.clear(); return; }
        self.watch_zones(world, &seen);
        let now = world.frame as f32 * generals_sim::time::LOGIC_FRAME_TIMESTEP;
        for (_, beam) in &mut self.beams {
            beam.power = 0.;
            beam.path.retain(|(_, when)| *when <= now && now - when < SCAR_SECONDS);
        }
        for field in world.special_power_strikes().beam_fields().iter().filter(|f| world.frame < f.expires_frame && seen(f.current_target_position)) {
            let at = field.current_target_position.xzy();
            let uplink = world.host_object(field.source_object).filter(|o| seen(o.get_position()))
                .map(|o| (o.get_position() + glam::Vec3::Y * o.geometry_info().height).xzy());
            let slot = self.beams.iter().position(|(id, _)| *id == field.id).unwrap_or_else(|| {
                self.beams.push((field.id, SkyBeam { path: Vec::new(), power: 0., uplink: None, seed: field.id.wrapping_mul(0x9E37_79B9) }));
                self.beams.len() - 1
            });
            let beam = &mut self.beams[slot].1;
            (beam.power, beam.uplink) = (field.width_scalar_at(world.frame).clamp(0., 1.), uplink);
            if beam.path.last().is_none_or(|(_, when)| *when < now) { beam.path.push((at, now)); }
        }
        self.beams.retain(|(_, beam)| !beam.path.is_empty());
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
            .map(|p| Motor { at: p.position.lerp(gunnery::nozzle(&p.exhaust_name, p.position, p.velocity), 0.45).xzy(), velocity: p.velocity.xzy(), damage: p.damage, flame: Rocket::plume(Rocket::of(&p.projectile_object_name)).flame.into(), seed: p.id.0.wrapping_mul(0x9E37_79B9) }));
        // Missiles of an air strike fly outside the projectile system.
        let known: Vec<_> = self.motors.iter().map(|m| m.seed).collect();
        self.motors.extend(world.wakes.iter().filter_map(|w| {
            let [.., (from, before), (at, tick)] = w.points[..] else { return None };
            let seed = w.id.wrapping_mul(0x9E37_79B9);
            (tick == world.frame && before + 1 == tick && seen(at) && !known.contains(&seed)).then(|| Motor {
                at: at.xzy(), velocity: ((at - from) * generals_sim::time::LOGIC_FRAMES_PER_SECOND as f32).xzy(), damage: 200., flame: Rocket::plume(w.kind).flame.into(), seed,
            })
        }));
        self.wakes.extend(world.wakes.iter().filter_map(|w| {
            let points: Vec<_> = w.points.iter().filter(|(at, _)| seen(*at)).map(|(at, tick)| (at.xzy(), *tick as f32)).collect();
            let plume = Rocket::plume(w.kind);
            (points.len() > 1).then_some(Wake { points, size: w.size, smoke: plume.smoke.into(), thick: plume.thick, coil: plume.coil, seed: w.id.wrapping_mul(0x9E37_79B9) })
        }));
        // Fires left in the rubble burn down slowly, each at its own pace.
        for fall in world.falls.iter().rev().take(12).filter(|f| found(f.at)) {
            for spot in 0..3u32 {
                let r = |lane| noise(fall.id.0 as u32 ^ (spot * 977), lane);
                let age = world.frame.saturating_sub(fall.tick) as f32 / gunnery::SMOULDER as f32;
                let loss = (1. - age / (0.35 + 0.65 * r(1))).clamp(0., 1.);
                if age < 0.02 || loss <= 0. { continue; }
                let away = glam::Vec3::new(r(2) - 0.5, 0., r(3) - 0.5) * (0.9 * fall.radius);
                self.hulls.push(SmokingHull {
                    at: (fall.at + away + glam::Vec3::Y * 6.).xzy(), velocity: glam::Vec3::ZERO, size: 15. + 10. * r(4), loss, column: 1.,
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
                at: deck, velocity: o.movement.velocity.xzy(), size, column: 0.,
                loss: (1. - row.health_current / (HURT * row.health_max)).clamp(0., 1.),
                seed: row.id.0.wrapping_mul(0x9E37_79B9),
            });
        }
    }

    pub(crate) fn active(&self) -> bool {
        !self.rounds.is_empty() || !self.hulls.is_empty() || !self.motors.is_empty() || !self.wakes.is_empty() || !self.sites.is_empty() || !self.beams.is_empty() || !self.zones.is_empty()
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

    /// Beams with their feet where they are shown, `lag` ticks behind.
    pub(crate) fn beams(&self, now: u32, lag: f32) -> Vec<SkyBeam> {
        let now = (now as f32 - lag.clamp(0., 1.)) * generals_sim::time::LOGIC_FRAME_TIMESTEP;
        self.beams.iter().map(|(_, beam)| {
            let mut beam = beam.clone();
            if let [.., before, last] = &mut beam.path[..] && last.1 > now && last.1 > before.1 {
                *last = (before.0.lerp(last.0, ((now - before.1) / (last.1 - before.1)).clamp(0., 1.)), now);
            }
            beam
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
