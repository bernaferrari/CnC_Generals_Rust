//! What the local player can see of the shooting, copied with each published
//! tick: bullets, the energy behind every cloud, and hulls that smoke.
//! Presentation-only state owned by this engine instance.
#![cfg(feature = "game_client")]
use crate::game_logic::{GameLogic, KindOf};
use crate::game_logic::rocket::Rocket;
use crate::game_logic::gunnery::{self, Round, noise};
use crate::presentation_frame::PresentationFrame;
use game_client::effects::particle_renderer::{Charge, ChargeKind, GunRound, Motor, SCAR_SECONDS, FINISH_SECONDS, SkyBeam, SmokingHull, Wake, Worksite, Zone, ZONE_FADE, ZoneKind, Liquid, Spout};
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
    hoses: Vec<Spout>,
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

/// What smokes this tick, matched to what it gave off before.
struct Fires {
    known: Vec<SmokingHull>,
    lit: Vec<SmokingHull>,
    tick: u32,
}

impl Fires {
    fn burn(&mut self, at: glam::Vec3, loss: f32, size: f32, column: f32, seed: u32) {
        let mut fire = match self.known.iter().position(|f| f.seed == seed && f.column == column) {
            Some(i) => self.known.swap_remove(i),
            None => SmokingHull::new(size, column, seed),
        };
        fire.feed(at, loss, self.tick);
        self.lit.push(fire);
    }

    /// Whatever has gone out keeps its smoke until that has cleared.
    fn rest(mut self) -> Vec<SmokingHull> {
        for fire in &mut self.known { fire.rest(self.tick); }
        self.known.retain(|f| !f.spent(self.tick));
        self.lit.append(&mut self.known);
        self.lit
    }
}

impl GunfireTracker {
    /// Only these histories extend across ticks. observe() replaces the
    /// other lists from the current world, retaining their allocations.
    pub(super) fn seed_history_from(&mut self, previous: &Self) {
        self.hulls.clone_from(&previous.hulls);
        self.sites.clone_from(&previous.sites);
        self.beams.clone_from(&previous.beams);
        self.zones.clone_from(&previous.zones);
        self.hoses.clone_from(&previous.hoses);
    }

    fn watch_zones(&mut self, world: &GameLogic, seen: &impl Fn(glam::Vec3) -> bool) {
        for o in world.get_objects().registered_values() {
            let name = &o.identity.template_name;
            let reach = o.geometry_info().major_radius;
            let (kind, radius) = if let Some(reach) = o.pulse_reach() {
                (ZoneKind::Pulse, reach)
            } else if crate::game_logic::elements::whirls(o) {
                (ZoneKind::Whirl, crate::game_logic::elements::WHIRL)
            } else if o.effects.area_effect.inferno_fire_field || name.starts_with("FireField") {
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
                self.zones.push(Standing { id, born: world.timing.frame, last: world.timing.frame, zone: Zone {
                    kind, at: at.xzy(), radius, age: 0., left: 0., seed: id.wrapping_mul(0x9E37_79B9),
                } });
                self.zones.len() - 1
            });
            let standing = &mut self.zones[slot];
            standing.last = world.timing.frame;
            (standing.zone.at, standing.zone.radius) = (at.xzy(), radius);
        }
        let ticks = (ZONE_FADE / generals_sim::time::LOGIC_FRAME_TIMESTEP) as u32;
        self.zones.retain(|z| z.born <= world.timing.frame && world.timing.frame - z.last < ticks);
    }

    /// A sprayer fires dozens of small shots a second. Together they are one
    /// jet, which opens and shuts over a few ticks.
    fn watch_hoses(&mut self, world: &GameLogic, seen: &impl Fn(glam::Vec3) -> bool) {
        for hose in &mut self.hoses { hose.power -= 0.2; }
        for (id, name, points, _) in world.projectile_stream_snapshot() {
            let Some(shooter) = world.host_object(id).filter(|o| o.is_alive() && seen(o.get_position())) else { continue };
            let name = name.to_ascii_lowercase();
            let liquid = match (name.contains("flame"), name.contains("toxin")) {
                (true, _) => if name.contains("upgraded") { Liquid::BlackNapalm } else { Liquid::Fuel },
                (_, true) if name.starts_with("gc_chem") => Liquid::Gamma,
                (_, true) => if name.contains("upgraded") { Liquid::Anthrax } else { Liquid::Toxin },
                _ => Liquid::Water,
            };
            let home = shooter.get_position();
            let flat = |p: glam::Vec3| (p - home).xz().length();
            let shots = || points.iter().copied().filter(|p| *p != glam::Vec3::ZERO && p.is_finite());
            let (Some(near), Some(far)) = (shots().min_by(|a, b| flat(*a).total_cmp(&flat(*b))), shots().max_by(|a, b| flat(*a).total_cmp(&flat(*b)))) else { continue };
            let seed = id.0.wrapping_mul(0x9E37_79B9) ^ liquid as u32;
            let slot = self.hoses.iter().position(|h| h.seed == seed);
            // The nozzle sits at the front of the hull, in line with the shots.
            let reach = 0.8 * shooter.geometry_info().major_radius.min(16.);
            let ahead = (far - home).with_y(0.).normalize_or(glam::Vec3::X);
            let height = near.y.max(home.y + 0.45 * shooter.geometry_info().height.min(18.));
            let from = (home + ahead * reach).with_y(height).xzy();
            // A shot in mid air says little about where they land.
            let to = match slot.map(|i| self.hoses[i]) {
                Some(old) if old.power > 0. && (old.to - from).truncate().normalize_or_zero().dot(ahead.xz()) > 0.96
                    && far.xzy().distance(from) < old.to.distance(from) => old.to.lerp(far.xzy(), 0.06),
                _ => far.xzy(),
            };
            let power = slot.map_or(0.35, |i| (self.hoses[i].power + 0.45).min(1.));
            let hose = Spout { from, to, liquid, power, seed };
            match slot { Some(i) => self.hoses[i] = hose, None => self.hoses.push(hose) }
        }
        self.hoses.retain(|h| h.power > 0.);
    }

    pub(crate) fn hoses(&self) -> &[Spout] { &self.hoses }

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
                || frame.visibility.fow_grid.state_at_world_xy(p.x, p.z) == crate::fow_rendering::PresentationFowGrid::CELL_VISIBLE
        };
        // A ruin stays on show once found, and so does its smoke.
        let found = |p: glam::Vec3| {
            frame.fow_shell_bypass
                || frame.visibility.fow_grid.state_at_world_xy(p.x, p.z) != crate::fow_rendering::PresentationFowGrid::CELL_HIDDEN
        };
        self.rounds.clear();
        self.rounds.extend(world.weapons.gunnery.rounds.iter().filter(|r| r.pending_or_visible(world.timing.frame) && (seen(r.from) || seen(r.to))));
        self.charges.clear();
        self.charges.extend(world.weapons.gunnery.charges.iter().filter(|c| world.timing.frame.wrapping_sub(c.tick) < gunnery::CHARGE_TICKS).map(|c| Charge {
            kind: match c.kind {
                gunnery::ChargeKind::Gun => ChargeKind::Gun,
                gunnery::ChargeKind::Rocket => ChargeKind::Rocket,
                gunnery::ChargeKind::Blast => ChargeKind::Blast,
                gunnery::ChargeKind::Vapour => ChargeKind::Vapour,
            },
            at: c.at.xzy(), tick: c.tick, damage: c.damage, reach: c.reach,
        }));
        self.falls.clone_from(&world.weapons.gunnery.falls);
        self.knocks.clone_from(&world.weapons.gunnery.knocks);
        self.motors.clear();
        self.wakes.clear();
        let before = std::mem::take(&mut self.sites);
        if !world.rules.motion_rules.enhanced() { self.hulls.clear(); self.beams.clear(); self.zones.clear(); self.hoses.clear(); return; }
        self.watch_zones(world, &seen);
        self.watch_hoses(world, &seen);
        let now = world.timing.frame as f32 * generals_sim::time::LOGIC_FRAME_TIMESTEP;
        for (_, beam) in &mut self.beams {
            beam.power = 0.;
            beam.path.retain(|(_, when)| *when <= now && now - when < SCAR_SECONDS);
        }
        for field in world.special_power_strikes().beam_fields().iter().filter(|f| world.timing.frame < f.expires_frame && seen(f.drive.current_target_position)) {
            let at = field.drive.current_target_position.xzy();
            let uplink = world.host_object(field.source_object).filter(|o| seen(o.get_position()))
                .map(|o| (o.get_position() + glam::Vec3::Y * o.geometry_info().height).xzy());
            let slot = self.beams.iter().position(|(id, _)| *id == field.id).unwrap_or_else(|| {
                self.beams.push((field.id, SkyBeam { path: Vec::new(), power: 0., uplink: None, seed: field.id.wrapping_mul(0x9E37_79B9) }));
                self.beams.len() - 1
            });
            let beam = &mut self.beams[slot].1;
            (beam.power, beam.uplink) = (field.width_scalar_at(world.timing.frame).clamp(0., 1.), uplink);
            if beam.path.last().is_none_or(|(_, when)| *when < now) { beam.path.push((at, now)); }
        }
        self.beams.retain(|(_, beam)| !beam.path.is_empty());
        for row in frame.objects.iter().filter(|row| (row.construction.under_construction || row.construction.sold) && !row.destroyed && seen(row.position)) {
            let (seed, done) = (row.id.0.wrapping_mul(0x9E37_79B9), row.construction.construction_percent);
            let old = before.iter().find(|s| s.seed == seed);
            // An untouched site is silent.
            let busy = match old {
                // Taking down is work as well.
                Some(old) if done == old.done || done < old.done && !row.construction.sold => old.busy,
                Some(_) => world.timing.frame,
                None => 0,
            };
            self.sites.push(Worksite {
                at: row.position.xzy(), yaw: -row.orientation, radius: row.bounds.selection_radius,
                height: row.bounds.max_height_above_position, done, seed, busy, finished: None,
            });
        }
        // Whoever was almost there and is no longer a site has just been finished.
        for site in before {
            let age = match site.finished {
                Some(age) => age + generals_sim::time::LOGIC_FRAME_TIMESTEP,
                None if site.done > 0.9 && site.busy > 0 && !self.sites.iter().any(|s| s.seed == site.seed)
                    && frame.objects.iter().any(|o| o.id.0.wrapping_mul(0x9E37_79B9) == site.seed && !o.destroyed) => 0.,
                None => continue,
            };
            if age < FINISH_SECONDS { self.sites.push(Worksite { finished: Some(age), busy: world.timing.frame, done: 1., ..site }); }
        }
        self.motors.extend(world.weapons.combat_system.projectiles_snapshot().into_iter()
            .filter(|p| !p.exhaust_name.is_empty() && !p.exhaust_name.eq_ignore_ascii_case("none") && seen(p.position))
            .map(|p| Motor { at: p.position.lerp(gunnery::nozzle(&p.exhaust_name, p.position, p.velocity), 0.45).xzy(), velocity: p.velocity.xzy(), damage: p.damage, flame: Rocket::plume(Rocket::of(&p.projectile_object_name)).flame.into(), seed: p.id.0.wrapping_mul(0x9E37_79B9) }));
        // Missiles of an air strike fly outside the projectile system.
        let known: Vec<_> = self.motors.iter().map(|m| m.seed).collect();
        self.motors.extend(world.weapons.gunnery.wakes.iter().filter_map(|w| {
            let [.., (from, before), (at, tick)] = w.points[..] else { return None };
            let seed = w.id.wrapping_mul(0x9E37_79B9);
            (tick == world.timing.frame && before + 1 == tick && seen(at) && !known.contains(&seed)).then(|| Motor {
                at: at.xzy(), velocity: ((at - from) * generals_sim::time::LOGIC_FRAMES_PER_SECOND).xzy(), damage: 200., flame: Rocket::plume(w.kind).flame.into(), seed,
            })
        }));
        // A gunship runs in and out on its afterburners.
        for ship in world.get_objects().registered_values().filter(|o| o.is_alive() && seen(o.get_position())) {
            let Some(flight) = ship.abilities.powers.spectre_gunship_update.as_ref() else { continue };
            use crate::game_logic::host_spectre_gunship_update::HostGunshipStatus as Leg;
            if !matches!(flight.status, Leg::Inserting | Leg::Departing) { continue; }
            let (ahead, across) = (ship.get_transform_matrix().x_axis.truncate(), ship.get_transform_matrix().z_axis.truncate());
            let size = ship.geometry_info().major_radius;
            for side in [-1., 1.] {
                self.motors.push(Motor {
                    at: (ship.get_position() + ahead * (-0.62 * size) + across * (0.10 * size * side) + glam::Vec3::Y * 3.).xzy(),
                    velocity: (ahead * 320.).xzy(), damage: 420., flame: glam::Vec3::new(0.45, 0.8, 1.9), seed: ship.id.0 ^ side.to_bits(),
                });
            }
        }
        self.wakes.extend(world.weapons.gunnery.wakes.iter().filter_map(|w| {
            let points: Vec<_> = w.points.iter().filter(|(at, _)| seen(*at)).map(|(at, tick)| (at.xzy(), *tick as f32)).collect();
            let plume = Rocket::plume(w.kind);
            (points.len() > 1).then_some(Wake { points, size: w.size, smoke: plume.smoke.into(), thick: plume.thick, coil: plume.coil, seed: w.id.wrapping_mul(0x9E37_79B9) })
        }));
        let mut fires = Fires { known: std::mem::take(&mut self.hulls), lit: Vec::new(), tick: world.timing.frame };
        // Fires left in the rubble burn down slowly, each at its own pace.
        for fall in world.weapons.gunnery.falls.iter().rev().take(12).filter(|f| found(f.at)) {
            // Bullets set nothing alight. What they bring down only smokes a little.
            let gentle = fall.cause == crate::game_logic::hit_cause::Cause::Bullet;
            for spot in 0..if gentle { 1 } else { 3u32 } {
                let r = |lane| noise(fall.id.0 ^ (spot * 977), lane);
                let age = world.timing.frame.wrapping_sub(fall.tick) as f32 / gunnery::SMOULDER as f32;
                let loss = (1. - age / (0.35 + 0.65 * r(1))).clamp(0., 1.) * if gentle { 0.3 } else { 1. };
                if age < 0.02 || loss <= 0. { continue; }
                let away = glam::Vec3::new(r(2) - 0.5, 0., r(3) - 0.5) * (0.9 * fall.radius);
                fires.burn((fall.at + away + glam::Vec3::Y * 6.).xzy(), loss, 15. + 10. * r(4), 1., fall.id.0.wrapping_mul(0x9E37_79B9) ^ spot);
            }
        }
        for row in &frame.objects {
            if fires.lit.len() >= MOST_HULLS { break; }
            if row.destroyed || row.health_max <= 0. || row.health_current <= 0. || row.health_current >= HURT * row.health_max { continue; }
            let Some(o) = world.host_object(row.id) else { continue };
            if o.is_kind_of(KindOf::Structure) && !row.construction.under_construction && !row.construction.sold && seen(row.position) {
                // The worse it is off, the more places smoke. None starts at once.
                let hurt = 1. - row.health_current / (HURT * row.health_max);
                let shape = o.geometry_info();
                for spot in 0..3u32 {
                    let loss = (1.3 * hurt - 0.3 * spot as f32).clamp(0., 1.);
                    if loss <= 0. { break; }
                    let r = |lane| noise(row.id.0 ^ (spot * 641), lane);
                    let away = glam::Vec2::from_angle(r(6) * std::f32::consts::TAU) * (0.55 * r(7).sqrt() * shape.major_radius.min(60.));
                    let at = row.position + glam::Vec3::new(away.x, (0.45 + 0.3 * r(8)) * shape.height.min(60.), away.y);
                    fires.burn(at.xzy(), 0.8 * loss, 9. + 7. * r(9), 0.6, row.id.0.wrapping_mul(0x9E37_79B9) ^ spot);
                }
                continue;
            }
            if !(o.is_kind_of(KindOf::Vehicle) || o.is_kind_of(KindOf::Aircraft)) || o.transit.contained_by.is_some() || !seen(row.position) { continue; }
            let shape = o.geometry_info();
            let size = shape.major_radius.clamp(5., 24.);
            let back = o.get_transform_matrix().x_axis.truncate() * (-0.35 * size);
            let deck = (row.position + back + glam::Vec3::Y * (0.65 * shape.height.clamp(4., 20.))).xzy();
            fires.burn(deck, (1. - row.health_current / (HURT * row.health_max)).clamp(0.01, 1.), size, 0., row.id.0.wrapping_mul(0x9E37_79B9));
        }
        self.hulls = fires.rest();
    }

    pub(crate) fn active(&self) -> bool {
        // A great bomb has no sprites of its own: its charge is all there is.
        self.charges.iter().any(|c| c.kind == ChargeKind::Blast)
            || !self.rounds.is_empty() || !self.hulls.is_empty() || !self.motors.is_empty() || !self.wakes.is_empty() || !self.sites.is_empty() || !self.beams.is_empty() || !self.zones.is_empty() || !self.hoses.is_empty()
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
            age: (r.age_ticks(now) as f32 - 1. - lag.clamp(0., 1.) - 1.6 * noise(r.seed, 5))
                * generals_sim::time::LOGIC_FRAME_TIMESTEP,
            seed: r.seed,
            calibre: r.calibre,
            struck: r.struck,
        }).collect()
    }
}
