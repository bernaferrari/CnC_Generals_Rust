//! Transfer at the weapon/terrain boundary. Water and fire are queried even
//! on an empty patch with no damage recipients or active presentation.
use super::{GameLogic, Object, ObjectId};
use generals_sim::airflow::{self, WingWake};
use generals_sim::environment::atmosphere::{AirFootprints, Atmosphere, BREEZE_SPEED, Parcel, prevailing};
use generals_sim::surface_motion::{Coupling, Interaction, Motion, Phase, Pressure};
use glam::{Vec2, Vec3, Vec3Swizzles};

/// World units per second imparted by a full-strength wake near the ground.
pub(super) const SURFACE_WAKE_SPEED: f32 = 22.;

/// Freeze only the aircraft that can transfer momentum this step.
pub(super) enum Wake {
    Rotor(Vec3, f32),
    Wing(WingWake),
}

impl Wake {
    pub(super) fn of(o: &Object) -> Option<Self> {
        let coupling = o.aircraft_coupling()?;
        let pos = o.get_position();
        if pos.y <= o.motion.surface.ground_height + 2. {
            return None;
        }
        match coupling {
            Coupling::Rotor => Some(Self::Rotor(pos, airflow::rotor_radius(o.display.selection_radius))),
            Coupling::Wing => {
                WingWake::new(pos, o.physical_velocity(), o.display.selection_radius).map(Self::Wing)
            }
            _ => None,
        }
    }
    pub(super) fn sample(&self, world: &GameLogic, point: Vec3) -> Vec2 {
        let (pos, delta) = match *self {
            Self::Rotor(pos, radius) => (
                pos,
                airflow::rotor((point - pos).xz() / radius, pos.y - point.y, radius).0,
            ),
            Self::Wing(wake) => (wake.origin, wake.sample(point)),
        };
        if delta != Vec2::ZERO
            && pos.y > point.y
            && world.airflow_reaches_surface(pos, point, |_| true)
        {
            delta
        } else {
            Vec2::ZERO
        }
    }
}

/// Terrain transport and atmospheric exchange run consecutively with no
/// object callbacks in between. Their shared geometry expires at this boundary.
pub(super) struct AirScene {
    pub(super) obstacles: super::StructureAirCache,
    wakes: Vec<Wake>,
    wake_index: Option<AirFootprints>,
}

impl AirScene {
    pub(super) fn has_wakes(&self) -> bool {
        !self.wakes.is_empty()
    }

    /// Surface and parcel passes observe the same poses. Build at most once
    /// and retain the direct walk for a small number of queries.
    pub(super) fn index_wakes(&mut self, samples: usize) {
        if self.wake_index.is_none() {
            self.wake_index = AirFootprints::index(&self.wakes, samples, |wake| match wake {
                Wake::Rotor(pos, radius) => (pos.xz(), *radius),
                Wake::Wing(wing) => wing.bounds(),
            });
        }
    }

    /// How hard rotors press fresh air down here, from 0 to 1.
    pub(super) fn downdraft(&self, world: &GameLogic, at: Vec3) -> f32 {
        AirFootprints::nearby(self.wake_index.as_ref(), &self.wakes, at)
            .map(|w| match *w {
                Wake::Rotor(pos, radius) if pos.y > at.y => {
                    let press = airflow::rotor((at - pos).xz() / radius, pos.y - at.y, radius).1;
                    if press > 0. && world.airflow_reaches_surface(pos, at, |_| true) { press } else { 0. }
                }
                _ => 0.,
            })
            .fold(0., f32::max)
    }

    pub(super) fn wash(&self, world: &GameLogic, at: Vec3) -> Vec2 {
        AirFootprints::nearby(self.wake_index.as_ref(), &self.wakes, at)
            .map(|w| w.sample(world, at))
            .sum::<Vec2>()
            .clamp_length_max(1.)
    }
}

/// A sheltered map breeze plus the local surface draft. The fresh aircraft
/// wake is added separately, never again via a previous surface gust.
struct Wind {
    velocity: Vec2,
    fetch: Vec3,
}

impl Wind {
    fn new(velocity: Vec2) -> Self {
        let fetch = velocity.normalize_or_zero() * 24.;
        Self { velocity, fetch: Vec3::new(fetch.x, 0., fetch.y) }
    }

    fn at(&self, world: &GameLogic, at: Vec3, clear: impl FnOnce(Vec3, Vec3) -> bool) -> Vec2 {
        let upwind = at - self.fetch;
        let exposure = if self.fetch == Vec3::ZERO {
            1.
        } else if clear(upwind, at) {
            world.terrain_transmission(upwind, at)
        } else {
            0.12
        };
        let cell = world.battle.environment.landscape.ground.sample(at.xz());
        let draft = cell.wind / (1. + (at.y - cell.height).abs() * 0.04);
        self.velocity * exposure + draft
    }
}

impl GameLogic {
    pub(super) fn sample_air_scene(&self, include_aircraft: bool) -> AirScene {
        let mut wakes = Vec::new();
        let obstacles = self.collect_air_geometry(include_aircraft, |obj| {
            if let Some(wake) = Wake::of(obj) {
                wakes.push(wake);
            }
        });
        AirScene { obstacles, wakes, wake_index: None }
    }

    pub(super) fn ember_wind(&self, source: ObjectId, at: Vec3) -> Vec2 {
        let wind = Wind::new(self.prevailing_wind(self.timing.frame));
        wind.at(self, at, |from, to| self.airflow_clear(from, to, |other| other != source))
    }
}

/// A contact is frozen during the existing physics pass. Both arms of a
/// wake spend one withdrawal from the water under the hull.
pub(super) struct Spray {
    source: Vec3,
    depth: f32,
    flood: bool,
    parcel: Parcel,
    other: Option<Parcel>,
}

impl Spray {
    pub(super) fn release(
        self,
        air: &mut Atmosphere,
        ground: &mut generals_sim::environment::landscape::Ground,
    ) {
        let mut p = self.parcel;
        p.vapor = if self.flood {
            ground.evaporate(self.source.xz(), p.vapor / 0.65)
        } else {
            air.draw_water(self.source, true, self.depth, p.vapor)
        };
        if p.vapor <= 0. {
            return;
        }
        if let Some(mut other) = self.other {
            p.vapor *= 0.5;
            other.vapor = p.vapor;
            air.emit(other);
        }
        air.emit(p);
    }
}

pub(super) enum Pickup {
    Impact {
        radius: f32,
        energy: f32,
    },
    Rotor {
        radius: f32,
    },
    Hull {
        radius: f32,
        velocity: Vec3,
        ride: f32,
    },
}

impl Pickup {
    pub(super) fn of(o: &Object) -> Option<Self> {
        if o.is_kind_of(super::KindOf::Aircraft) {
            return match Wake::of(o)? {
                Wake::Rotor(_, radius) => Some(Self::Rotor { radius }),
                Wake::Wing(_) => None,
            };
        }
        let (Coupling::Hull, velocity) = o.moving_contact()? else { return None };
        Some(Self::Hull {
            radius: o.display.selection_radius,
            velocity,
            ride: o.surface_ride_height(),
        })
    }
}

/// The same payload must transfer momentum to bodies and to the air.
pub(super) fn explosive(kind: super::combat::DamageType) -> bool {
    use super::combat::DamageType::*;
    matches!(
        kind,
        Explosive | LandMine | AuroraBomb | InfantryMissile | JetMissiles | StealthJetMissiles
    )
}

pub(super) fn thermal(kind: super::combat::DamageType) -> bool {
    use super::combat::DamageType::*;
    matches!(kind, Flame | Fire | Laser | ParticleBeam | MolotovCocktail)
}

impl GameLogic {
    pub(super) fn prevailing_wind(&self, frame: u32) -> Vec2 {
        self.script_interpreter().map_or(Vec2::ZERO, |i| {
            let f = i.frame();
            let b = &f.breeze_info;
            prevailing(
                frame,
                b.direction_vec.into(),
                b.lean,
                b.intensity,
                b.breeze_period.max(1) as u32,
            ) * BREEZE_SPEED * self.sky_at(frame).gale()
        })
    }

    /// Lightning takes the tallest thing near where it was heading. It heats
    /// what it hits and charges the ground, and both spread by the usual laws:
    /// a dry tree burns, a puddle stuns the tank standing in it.
    pub(in crate::game_logic) fn strike_lightning(&mut self, frame: u32, sky: &generals_sim::sky::Sky) {
        let Some(spot) = sky.strike(frame, self.timing.logic_base_seed) else { return };
        let (min, max) = self.world_bounds();
        self.strike_lightning_near(frame, min.xz() + (max - min).xz() * (Vec2::splat(0.04) + spot * 0.92));
    }

    pub(crate) fn strike_lightning_near(&mut self, frame: u32, aim: Vec2) {
        const REACH: f32 = 170.;
        let mut best: Option<(f32, u32, Vec3)> = None;
        for o in self.objects.registered_values() {
            if !o.is_alive() || o.transit.contained_by.is_some()
                || !(o.is_kind_of(super::KindOf::Structure) || o.is_kind_of(super::KindOf::Vehicle) || o.is_kind_of(super::KindOf::Shrubbery)) { continue; }
            let at = o.get_position();
            let away = at.xz().distance(aim);
            if away > REACH { continue; }
            let top = at.y + super::partition_geometry::max_height_above(o.geometry_info());
            let pull = top - away * 0.35;
            if best.is_none_or(|(p, id, _)| pull > p || (pull == p && o.id.0 < id)) { best = Some((pull, o.id.0, at.with_y(top))); }
        }
        let ground = |p: Vec2| self.terrain_ground_height_at(Vec3::new(p.x, 0., p.y)).unwrap_or_default();
        let tip = best.map_or_else(|| Vec3::new(aim.x, ground(aim), aim.y), |(_, _, tip)| tip);
        let foot = tip.with_y(ground(tip.xz()));
        self.battle.environment.last_bolt = Some((frame, tip));
        self.surface_impact(foot, 22., super::combat::DamageType::EMP, 70., false, Default::default());
        self.battle.environment.landscape.ground.deposit(foot.xz(), generals_sim::environment::landscape::Deposit::Heat, 2.6);
        self.battle.environment.landscape.ground.deposit(foot.xz(), generals_sim::environment::landscape::Deposit::Embers, 1.2);
    }

    #[cfg(test)]
    pub(super) fn advance_atmosphere(&mut self, frame: u32, rain: f32) {
        self.exchange_atmosphere(frame, rain, None);
    }

    pub(in crate::game_logic) fn exchange_atmosphere(
        &mut self, frame: u32, rain: f32, surface_scene: Option<AirScene>,
    ) {
        if self.battle.environment.atmosphere.is_empty() {
            return;
        }
        let wind = Wind::new(self.prevailing_wind(frame));
        let mut air = std::mem::take(&mut self.battle.environment.atmosphere);
        // Small wisps use the existing local lookup. Large clouds and the
        // surface solver share one registration-ordered set of aircraft.
        let use_wakes = air.parcels().len() > 8;
        let mut scene = surface_scene.unwrap_or_else(|| self.sample_air_scene(use_wakes));
        if use_wakes {
            scene.index_wakes(air.parcels().len());
        }
        let air_cache = &scene.obstacles;
        air.advance_pressure(|wave, at| {
            self.blast_exposure_at_with_cache(
                wave.origin,
                wave.reach(),
                at,
                0.,
                None,
                ObjectId(wave.owner),
                Some(air_cache),
            )
        });
        let mut droplets = Vec::new();
        air.exchange(
            rain,
            |at| {
                let wake = if use_wakes {
                    scene.wash(self, at)
                } else {
                    self.aircraft_airflow(at)
                };
                let velocity = wind.at(self, at, |from, to| {
                    air_cache.airflow_clear(&self.partition_manager, from, to, |_| true)
                });
                (velocity, wake)
            },
            |a, b| self.transport_clear(a, b),
            |at, water| droplets.push((at, water)),
        );
        // Collect first: condensate may only affect the next air step.
        if !droplets.is_empty() {
            let (min, max) = self.world_bounds();
            let terrain = crate::read_or_recover(self.services.world_services.terrain());
            for (at, water) in droplets {
                if at.x < min.x || at.z < min.z || at.x >= max.x || at.z >= max.z {
                    continue;
                }
                let (floor, ground, river) = self.pathfinding_system.grid.air_contact(
                    &terrain,
                    at,
                    terrain.regions().water_height_at_location(at.x, at.z),
                );
                if river.is_some()
                    || floor.layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
                    || at.y < ground - 0.1
                    || at.y > ground + 70.
                {
                    continue;
                }
                self.battle.environment.landscape.ground.settle(at.xz(), ground, water);
            }
        }
        self.battle.environment.atmosphere = air;
    }

    /// A sighting uses each body's height. High lookouts can see over a
    /// low bank of mist without exempting any unit by template name.
    pub(super) fn screened(&self, source: &Object, target: &Object) -> bool {
        if !self.rules.motion_rules.enhanced()
        {
            return false;
        }
        // Heavy weather lies thickest near the ground: a lookout on a hill
        // still sees over most of a sandstorm.
        let murk = self.sky().murk();
        if murk == 0. && self.battle.environment.atmosphere.parcels().is_empty() && self.battle.environment.landscape.ground.is_empty() {
            return false;
        }
        let eye = |o: &Object| {
            o.get_position()
                + Vec3::Y
                    * (super::partition_geometry::max_height_above(o.geometry_info()) * 0.65)
                        .clamp(2., 28.)
        };
        let (a, b) = (eye(source), eye(target));
        if self.battle.environment.atmosphere.screens(a, b) {
            return true;
        }
        let distance = a.distance(b);
        if murk * distance / (1. + (a.y - b.y).abs() * 0.03) > 15. {
            return true;
        }
        if self.battle.environment.landscape.ground.is_empty() || distance < 18. {
            return false;
        }
        let steps = (distance / 10.).ceil().min(64.) as usize;
        let mut optical_depth = 0.;
        for i in 0..steps {
            let at = a.lerp(b, (i as f32 + 0.5) / steps as f32);
            let cell = self.battle.environment.landscape.ground.sample(at.xz());
            if (at.y - cell.height).abs() < 12. {
                optical_depth += (cell.smoke + cell.gas * 0.45) * distance / steps as f32;
                if optical_depth > 15. {
                    return true;
                }
            }
        }
        false
    }

    /// Resolve the actual support before admitting pressure. In particular,
    /// the bed below a bridge and the deck above it are separate contacts.
    pub(super) fn water_pickup(
        &self,
        terrain: &gamelogic::terrain::TerrainLogic,
        at: Vec3,
        source: Pickup,
    ) -> Option<Spray> {
        if !self.rules.motion_rules.enhanced() || !at.is_finite() {
            return None;
        }
        let cell = self.battle.environment.landscape.ground.sample(at.xz());
        let level = if cell.water > 0.2 {
            cell.height
        } else {
            terrain.regions().water_height_at_location(at.x, at.z)?
        };
        let (surface, ground, water) =
            self.pathfinding_system
                .grid
                .air_contact(terrain, at, Some(level));
        let level = water?;
        let gap = at.y - level;
        let top = surface.ceiling.unwrap_or(f32::INFINITY) - 0.01;
        let center = at.with_y((level + 2.).min(top));
        if center.y < level + 0.5 {
            return None;
        }
        let mut parcel = Parcel {
            smoke: 0.,
            center,
            velocity: Vec3::ZERO,
            radius: 0.,
            heat: 0.,
            vapor: 0.,
            ceiling: surface.ceiling,
        };
        let mut other = None;
        match source {
            Pickup::Rotor { radius } => {
                if gap <= 2. {
                    return None;
                }
                parcel.vapor = 0.30 * airflow::rotor_clearance(gap, radius);
                parcel.radius = radius * 0.72;
                parcel.velocity = Vec3::Y;
            }
            Pickup::Impact { radius, energy } => {
                if gap > radius + 2. {
                    return None;
                }
                parcel.vapor = energy * (1. - gap.max(0.) / (radius + 2.));
                parcel.radius = (radius * 1.6).clamp(12., 38.);
                parcel.velocity = Vec3::Y * (14. * parcel.vapor);
            }
            Pickup::Hull {
                radius,
                velocity,
                ride,
            } => {
                let clearance = gap - ride;
                let contact = Motion {
                    position: at,
                    velocity,
                    radius,
                    clearance,
                    in_water: clearance <= 2.,
                }
                .resolve(Coupling::Hull)?;
                let Interaction::Travel {
                    pace, direction, ..
                } = contact
                else {
                    return None;
                };
                let Pressure::Hull(trail) = contact.pressure(Phase::Residual)? else {
                    return None;
                };
                // Velocity sets the stern even during a skid. Slow drift displaces
                // less water, and an oversized hull cannot draw an entire lake.
                let beam = trail.radius;
                parcel.vapor = pace * (beam / 18.).min(1.2);
                if parcel.vapor < 0.06 {
                    return None;
                }
                parcel.radius = (beam * 0.88 + 4.).min(36.);
                let side = Vec3::new(-direction.y, 0., direction.x);
                let speed = velocity.xz().length().min(60.);
                let carry = Vec3::new(direction.x, 0., direction.y) * (speed * 0.17);
                let arm = |sign: f32| {
                    let point = trail.center.with_y(center.y) + side * (sign * beam * 0.56);
                    // Don't seed a wake through a quay or on the far side of
                    // a wall. Both branches start on the source's water layer.
                    let (support, _, water) = self.pathfinding_system.grid.air_contact(
                        terrain,
                        point,
                        terrain.regions().water_height_at_location(point.x, point.z),
                    );
                    if water.is_none_or(|h| (h - level).abs() > 2.)
                        || support.ceiling.is_some_and(|h| h <= point.y)
                        || self.transmission_over_ground(terrain.geometry(), center, point, 0.)
                            < 0.5
                        || !self.airflow_clear(center, point, |_| true)
                    {
                        return Parcel {
                            velocity: carry,
                            ..parcel
                        };
                    }
                    Parcel {
                        center: point,
                        velocity: carry + side * (sign * speed * 0.43) + Vec3::Y * (speed * 0.12),
                        ceiling: support.ceiling,
                        ..parcel
                    }
                };
                other = Some(arm(-1.));
                parcel = arm(1.);
            }
        }
        (parcel.vapor >= 0.06).then_some(Spray {
            source: at.with_y(level),
            depth: level - ground,
            flood: cell.water > 0.2,
            parcel,
            other,
        })
    }

    fn fire_air_clear(&self, from: Vec3, point: Vec3, receiver: ObjectId) -> bool {
        !self.separated_by_floor(from, point)
            && self.airflow_clear(from, point, |id| id != receiver)
            && self.terrain_transmission(from, point) > 0.5
    }

    pub(super) fn spray_reaches_fire(&self, point: Vec3, receiver: ObjectId) -> bool {
        self.rules.motion_rules.enhanced()
            && self.battle.environment.atmosphere.wets(point, |from| self.fire_air_clear(from, point, receiver))
    }

    pub(super) fn ignition_air(&self, point: Vec3, receiver: ObjectId) -> Option<(f32, f32)> {
        self.battle.environment.atmosphere
            .ignition_air(point, |from| self.fire_air_clear(from, point, receiver))
    }

    /// Both projectile and immediate area hits enter here before victim
    /// filtering. Trees and airborne material use the same pressure radius.
    #[cfg(test)]
    pub(super) fn apply_air_impact(
        &mut self,
        origin: Vec3,
        reach: f32,
        kind: super::combat::DamageType,
        damage: f32,
        shock: f32,
        owner: ObjectId,
    ) -> Option<f32> {
        self.deliver_air_impact(origin, reach, kind, damage, shock, reach, owner)
    }

    pub(super) fn deliver_air_impact(
        &mut self,
        origin: Vec3,
        reach: f32,
        kind: super::combat::DamageType,
        damage: f32,
        shock: f32,
        shock_radius: f32,
        owner: ObjectId,
    ) -> Option<f32> {
        use super::combat::DamageType::*;
        if !self.rules.motion_rules.enhanced() {
            return None;
        }
        let explosive = explosive(kind);
        let pressure = (reach > 0. && (explosive || shock > 0.)).then_some(reach);
        self.surface_impact(origin, reach, kind, damage.max(shock), pressure.is_some(), self.claim_of(owner));
        // A field that sickens whoever stands in it sets nothing off.
        if damage >= 40. || !matches!(kind, Toxin | Radiation) {
            self.note_charge(super::gunnery::ChargeKind::Blast, origin, damage, reach);
        }
        let core = if shock > 0. {
            reach.max(shock_radius)
        } else {
            reach
        };
        if core > 0. && (explosive || shock > 0.) {
            self.battle.environment.atmosphere
                .release_pressure(origin, owner.0, core, damage.max(shock) * 0.5, false);
        }
        // A kinetic round displaces water without gaining a blast radius
        // against trees or pushing other objects as high explosives do.
        if (explosive || kind == ArmorPiercing) && reach > 0. {
            let terrain = crate::read_or_recover(self.services.world_services.terrain());
            let source = Pickup::Impact {
                radius: reach,
                energy: (damage.max(shock) / 80.).clamp(0., 1.4),
            };
            if let Some(spray) = self.water_pickup(&terrain, origin, source) {
                spray.release(&mut self.battle.environment.atmosphere, &mut self.battle.environment.landscape.ground);
            }
        }
        if thermal(kind) {
            self.heat_surface(origin, reach, damage, owner);
        }
        pressure
    }

    pub(super) fn pressure_at(
        &self, p: Vec3, receiver: Option<ObjectId>, obstacles: Option<&super::StructureAirCache>,
    ) -> Vec3 {
        self.battle.environment.atmosphere.pressure_at(p, |front| {
            self.blast_exposure_at_with_cache(
                front.origin,
                front.reach(),
                p,
                0.,
                receiver,
                ObjectId(front.owner),
                obstacles,
            )
        })
    }

    /// Pressure crosses cover with attenuation. Mist and hot gas need an open
    /// route, both for the force at the aircraft and for the pilot's lookahead.
    /// The flight controller recovers normally without stun or order changes.
    pub(super) fn aircraft_air_acceleration(&self, o: &Object, floor: f32) -> Vec3 {
        let p = o.get_position();
        let clearance = ((p.y - floor - 4.) / 12.).clamp(0., 1.);
        if clearance <= 0. {
            return Vec3::ZERO;
        }
        let canopy = o.under_canopy();
        let coupling = match o.aircraft_coupling() {
            _ if canopy => 1.6,
            Some(Coupling::Rotor) => 1.,
            Some(Coupling::Wing) => 0.78,
            _ => return Vec3::ZERO,
        };
        let mut drift = Vec3::ZERO;
        if canopy {
            // A canopy goes where the wind goes, against its pilot's wishes.
            let wind = self.prevailing_wind(self.timing.frame);
            let slip = wind - o.physical_velocity().xz();
            if wind != Vec2::ZERO {
                drift = Vec3::new(slip.x, 0., slip.y) * (0.05 * clearance);
            }
        }
        let mut force = Vec3::ZERO;
        if !self.battle.environment.atmosphere.fronts().is_empty() {
            let inertia = o.physics_get_mass().max(1.).sqrt().clamp(1., 4.);
            force = self.pressure_at(p, Some(o.id), None) * (0.006 * clearance * coupling / inertia);
        }
        let air = &self.battle.environment.atmosphere;
        if !air.parcels().is_empty() {
            force += air.gust(p, self.timing.frame, |from| self.transport_clear(from, p)) * (0.15 * clearance);
        }
        // The engine holds its course against lateral gusts. A canopy has
        // no engine. Both receive the full vertical kick, tuned per frame.
        let hz = generals_sim::time::LOGIC_FRAMES_PER_SECOND;
        force *= if canopy { Vec3::splat(hz) } else { Vec3::new(1., hz, 1.) };
        force += drift;
        if air.parcels().is_empty() {
            return force;
        }
        if p.y > floor + 10.
            && o.owner_player_id.and_then(|id| self.get_player(id)).is_some_and(|player| !player.is_human)
        {
            let v = o.physical_velocity().with_y(0.);
            let forward = v.normalize_or_zero();
            let side = Vec3::new(-forward.z, 0., forward.x);
            let ahead = p + forward * v.length().min(42.);
            let load = |at| {
                let (hot, mist, _) = Atmosphere::sample_exposed::<false>(air.parcels(), at, |from| {
                    self.transport_clear(from, at)
                });
                hot + mist
            };
            let center = load(ahead);
            if center > 0.18 {
                let left = load(ahead - side * 16.);
                let right = load(ahead + side * 16.);
                let bank = if left <= right {
                    -(center - left).max(0.)
                } else {
                    (center - right).max(0.)
                };
                force += side * bank.clamp(-1., 1.) * 0.08;
            }
        }
        force
    }

    /// Distribute a thermal footprint over the actual exposed supports.
    /// Water spends part of the deposit on vaporization. Dry material
    /// contributes only sensible heat. Samples outside the footprint never
    /// acquire heat, even when an explosion straddles a narrow river.
    pub(super) fn heat_surface(&mut self, source: Vec3, radius: f32, amount: f32, owner: ObjectId) {
        self.heat_band(source, radius, amount, owner, 0.0..f32::INFINITY)
    }

    /// All rings of a travelling wave use one lattice. Each cell is visited
    /// once, including on the tick when two adjacent rings share its edge.
    pub(super) fn heat_band(
        &mut self,
        source: Vec3,
        radius: f32,
        amount: f32,
        owner: ObjectId,
        band: std::ops::Range<f32>,
    ) {
        if !self.rules.motion_rules.enhanced()
            || !source.is_finite()
            || !amount.is_finite()
            || !radius.is_finite()
            || amount <= 0.
        {
            return;
        }
        let r = radius.clamp(6., 256.);
        let spacing = (r / 5.).max(18.);
        let n = (r.min(band.end) / spacing).floor() as i32;
        let range = band.start.powi(2)..band.end.powi(2);
        let terrain = crate::read_or_recover(self.services.world_services.terrain());
        let geometry = terrain.geometry();
        let grid = &self.pathfinding_system.grid;
        let mut air = std::mem::take(&mut self.battle.environment.atmosphere);
        for z in -n..=n {
            for x in -n..=n {
                let offset = Vec3::new(x as f32, 0., z as f32) * spacing;
                let falloff = 1. - offset.length_squared() / (r * r);
                if falloff <= 0. || !range.contains(&offset.length_squared()) {
                    continue;
                }
                let probe = source + offset;
                let (support, ground, water) = grid.air_contact(
                    &terrain,
                    probe,
                    terrain.regions().water_height_at_location(probe.x, probe.z),
                );
                let y = water.unwrap_or(support.height.max(ground));
                // A shot aimed at the riverbed still contacts the waterline.
                if probe.y - y > r + 8. || (water.is_none() && y - probe.y > r) {
                    continue;
                }
                let at = probe.with_y(y + 0.5);
                if support.ceiling.is_some_and(|h| at.y >= h) {
                    continue;
                }
                let from = source + Vec3::Y * 0.5;
                let reach = if x == 0 && z == 0 {
                    1.
                } else {
                    self.work.tick_work.heat_rays += 1;
                    self.transmission_over_ground(geometry, from, at, 0.)
                        * Self::wall_transmission(
                            r,
                            self.blast_barriers(from, at, |id| id != owner),
                        )
                };
                let energy = (amount / 18.).clamp(0., 2.) * falloff * reach;
                if energy < 0.03 {
                    continue;
                }
                let available = if let Some(level) = water {
                    level - ground
                } else if support.layer
                    == generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
                {
                    self.battle.environment.ground_surface
                        .as_ref()
                        .and_then(|g| g.ground_at(at.x, at.z))
                        .map_or(0., |(_, wet)| wet * 0.45)
                } else {
                    0.
                };
                let mut vapor = 0.;
                if support.layer == generals_sim::pathfinding::PathfindLayerEnum::Ground as u8 {
                    vapor = self.battle.environment.landscape.ground.evaporate(at.xz(), energy);
                    self.battle.environment.landscape.ground.deposit(
                        at.xz(),
                        generals_sim::environment::landscape::Deposit::Heat,
                        (energy - vapor) * 0.6,
                    );
                }
                vapor += air.evaporate(
                    at,
                    water.is_some(),
                    available,
                    (energy - vapor / 0.65).max(0.),
                );
                let drift = offset.normalize_or_zero() * energy * 6.;
                let previous = air.parcels().len();
                air.emit_connected(Parcel {
                    smoke: 0.,
                    center: at,
                    velocity: drift + Vec3::Y * (12. + energy * 16.),
                    radius: (spacing * 0.85).clamp(12., 40.),
                    heat: energy - vapor,
                    vapor,
                    ceiling: support.ceiling,
                }, |a, b| self.transport_clear(a, b));
                self.work.tick_work.air_merges += usize::from(air.parcels().len() == previous);
            }
        }
        self.battle.environment.atmosphere = air;
    }
}

#[cfg(test)]
pub(super) fn river(world: &mut GameLogic) {
    let mut map = game_engine::map_data::MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = (0..32 * 32)
        .map(|i| if i % 32 < 5 { 36 } else { 8 })
        .collect();
    let mut water = generals_sim::terrain::WaterGridState::default();
    water.enabled = true;
    water.set_resolution(32., 32., 10.);
    water.set_height(20.);
    let mut terrain = world.services.world_services.terrain().write().unwrap();
    assert!(terrain.map_state_mut().admit_geometry(map).unwrap().is_empty());
    terrain.regions_mut().restore_water_grid_state(water);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::world_rules::MotionRules;

    #[test]
    fn surface_and_parcel_wash_match_a_full_mixed_aircraft_pass() {
        let world = GameLogic::new();
        let mut scene = world.sample_air_scene(false);
        for i in 0..96 {
            let origin = Vec3::new((i % 12) as f32 * 115., 12., (i / 12) as f32 * 85.);
            scene.wakes.push(Wake::Rotor(origin, 42.));
            let wing = WingWake::new(origin, Vec3::X * 110., 18.).unwrap();
            scene.wakes.push(Wake::Wing(wing));
        }
        let probes: Vec<_> = (0..96)
            .map(|i| Vec3::new((i % 12) as f32 * 115. - 18., 1., (i / 12) as f32 * 85.))
            .collect();
        let expected: Vec<_> = probes.iter().map(|&at| scene.wash(&world, at)).collect();
        assert!(expected.iter().any(|v| *v != Vec2::ZERO));
        scene.index_wakes(probes.len());
        let mut candidates = 0;
        for (&at, full) in probes.iter().zip(expected) {
            candidates += AirFootprints::nearby(scene.wake_index.as_ref(), &scene.wakes, at).count();
            assert_eq!(scene.wash(&world, at), full);
        }
        assert!(candidates < scene.wakes.len() * probes.len() / 8);
    }

    #[test]
    fn default_world_applies_shock_and_spray_and_restores_live_air() {
        use crate::game_logic::combat::DamageType;
        let mut game = GameLogic::new();
        let mut loaded = GameLogic::new();
        river(&mut game);
        river(&mut loaded);
        assert!(game.rules.motion_rules.enhanced());
        let before = game.logic_crc();
        let at = Vec3::new(105., 20., 105.);
        assert_eq!(
            game.apply_air_impact(at, 10., DamageType::Explosive, 80., 10., ObjectId(11)),
            Some(10.)
        );
        assert!(!game.battle.environment.atmosphere.parcels().is_empty());
        assert!(game.spray_reaches_fire(at + Vec3::Y, ObjectId(7)));
        game.heat_surface(at, 10., 36., ObjectId(12));
        assert!(
            game.battle.environment.atmosphere
                .parcels()
                .iter()
                .any(|p| p.heat > 0. && p.vapor > 0.)
        );
        assert_ne!(game.logic_crc(), before);
        let builder = crate::save_load::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&game).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        builder
            .restore_from_snapshot(&decoded, &mut loaded)
            .unwrap();
        assert!(loaded.rules.motion_rules.enhanced());
        assert_eq!(loaded.battle.environment.atmosphere, game.battle.environment.atmosphere);
        assert!(!game.battle.environment.landscape.is_empty());
        assert_eq!(loaded.battle.environment.landscape, game.battle.environment.landscape);
        for i in 1..=6 {
            loaded.advance_landscape(i * 3, 0.);
            game.advance_landscape(i * 3, 0.);
            assert_eq!(loaded.battle.environment.landscape, game.battle.environment.landscape);
            assert_eq!(loaded.battle.environment.atmosphere, game.battle.environment.atmosphere);
        }
    }

    #[test]
    fn cold_mist_washes_smoke_onto_land_without_creating_water_on_a_river() {
        let mut game = GameLogic::new();
        river(&mut game);
        let land = Vec3::new(22., 30., 95.);
        let wet = Vec3::new(105., 30., 95.);
        game.battle.environment.landscape.ground.deposit(
            land.xz(),
            generals_sim::environment::landscape::Deposit::Smoke,
            1.,
        );
        for center in [land, wet] {
            game.battle.environment.atmosphere.emit(Parcel {
                smoke: 0.,
                center,
                velocity: Vec3::ZERO,
                radius: 8.,
                heat: 0.,
                vapor: 1.,
                ceiling: None,
            });
        }
        game.advance_atmosphere(1, 0.);
        let patch = game.battle.environment.landscape.ground.sample(land.xz());
        assert!(patch.water > 0. && patch.water <= 0.019 && patch.smoke < 1.);
        assert_eq!(game.battle.environment.landscape.ground.sample(wet.xz()).water, 0.);
    }

    #[test]
    fn beam_and_flame_share_one_thermal_footprint_without_heating_through_air() {
        use crate::game_logic::combat::DamageType::*;
        let at = Vec3::new(105., 20., 105.);
        let sample = |kind| {
            let mut w = GameLogic::new();
            river(&mut w);
            w.apply_air_impact(at + Vec3::Y * 80., 5., kind, 80., 0., ObjectId(3));
            assert!(w.battle.environment.atmosphere.is_empty());
            w.apply_air_impact(at, 5., kind, 80., 0., ObjectId(3));
            assert!(w.battle.environment.atmosphere.parcels().iter().any(|p| p.vapor > 0.));
            (w.battle.environment.landscape.clone(), w.battle.environment.atmosphere.clone())
        };
        assert_eq!(sample(Laser), sample(Flame));
        assert_eq!(sample(ParticleBeam), sample(Flame));
    }

    #[test]
    fn kinetic_splash_makes_cover_then_heat_opens_the_lane_from_below() {
        use crate::game_logic::combat::DamageType;
        let mut game = GameLogic::new();
        river(&mut game);
        let water = Vec3::new(105., 20., 105.);
        let a = water + Vec3::Y * 2. - Vec3::X * 50.;
        let b = a + Vec3::X * 100.;
        // Same damage and radius as the stock BattleMaster. Neither shot
        // should gain an explosive shock wave against solid targets.
        for point in [water.with_x(12.), water] {
            assert_eq!(
                game.apply_air_impact(point, 5., DamageType::ArmorPiercing, 60., 0., ObjectId(11)),
                None
            );
            assert_eq!(game.battle.environment.atmosphere.screens(a, b), point == water);
        }
        assert_eq!(game.battle.environment.atmosphere.parcels().len(), 1);
        assert!(game.spray_reaches_fire(water + Vec3::Y * 2., ObjectId(7)));
        game.heat_surface(water, 10., 36., ObjectId(12));
        assert_eq!(game.battle.environment.atmosphere.parcels().len(), 1);
        assert!(!game.spray_reaches_fire(water + Vec3::Y * 2., ObjectId(7)));
        for tick in 1..=35 {
            game.advance_atmosphere(tick, 0.);
        }
        assert!(!game.battle.environment.atmosphere.screens(a, b));
        assert!(
            game.battle.environment.atmosphere
                .screens(a + Vec3::Y * 40., b + Vec3::Y * 40.)
        );
    }

    #[test]
    fn hull_wake_conserves_water_and_follows_slide_and_reverse() {
        let mut game = GameLogic::new();
        river(&mut game);
        let terrain = crate::read_or_recover(game.services.world_services.terrain());
        let at = Vec3::new(144., 20., 144.);
        let pickup = |point, velocity, radius, ride| {
            game.water_pickup(
                &terrain,
                point,
                Pickup::Hull {
                    radius,
                    velocity,
                    ride,
                },
            )
        };
        for v in [Vec3::ZERO, Vec3::Y * 50., Vec3::X * 2.] {
            assert!(pickup(at, v, 20., 0.).is_none());
        }
        let fast = Vec3::X * 40.;
        assert!(pickup(at.with_x(12.), fast, 20., 0.).is_none());
        assert!(pickup(at + Vec3::Y * 10., fast, 20., 0.).is_none());
        assert!(pickup(at + Vec3::Y * 10., fast, 20., 10.).is_some());
        let slow = pickup(at, fast * 0.4, 20., 0.).unwrap().parcel;
        let small = pickup(at, fast, 8., 0.).unwrap().parcel;
        for velocity in [fast, -fast, Vec3::Z * 40., Vec3::new(24., 0., -32.)] {
            let wake = pickup(at, velocity, 20., 0.).unwrap();
            let p = wake.parcel;
            assert!(p.vapor > slow.vapor && p.vapor > small.vapor);
            let other = wake.other.unwrap();
            let direction = velocity.normalize();
            let side = Vec3::new(-direction.z, 0., direction.x);
            for arm in [p, other] {
                assert!((arm.center - at).dot(direction) < 0.);
                assert!(arm.velocity.dot(direction) > 0.);
                assert!(arm.velocity.dot(side) * (arm.center - at).dot(side) > 0.);
            }
            assert!((p.velocity + other.velocity).dot(side).abs() < 1e-5);
            let mut air = Atmosphere::default();
            wake.release(&mut air, &mut Default::default());
            assert_eq!(air.parcels().len(), 2);
            assert_eq!(air.losses().len(), 1);
            assert_eq!(
                air.losses()[0].missing,
                air.parcels().iter().map(|p| p.vapor).sum::<f32>()
            );
            let mid = (p.center + other.center) * 0.5;
            assert!(air.screens(mid - side * 60., mid + side * 60.));
            assert!(!air.screens(
                at + direction * 40. - side * 60.,
                at + direction * 40. + side * 60.
            ));
        }
    }

    #[test]
    fn a_bridge_prevents_rotor_and_hull_pickup_until_the_deck_breaks() {
        use generals_sim::{
            object::BodyDamageType, pathfinding::PathfindLayerEnum, terrain::BridgeInfo,
        };
        for broken in [false, true] {
            let mut game = GameLogic::new();
            river(&mut game);
            // A loaded height map owns its flight planes in terrain coordinates.
            let mut bridge = BridgeInfo::new();
            bridge.bridge_object_id = 77;
            bridge.from_left = Vec3::new(80., 80., 28.);
            bridge.from_right = Vec3::new(80., 130., 28.);
            bridge.to_left = Vec3::new(130., 80., 28.);
            bridge.to_right = Vec3::new(130., 130., 28.);
            if broken {
                bridge.cur_damage_state = BodyDamageType::Rubble;
            }
            game.services.world_services
                .terrain()
                .write()
                .unwrap()
                .prepend_bridge_on_layer(bridge, "RiverBridge".into(), PathfindLayerEnum::Bridge1);
            let terrain = crate::read_or_recover(game.services.world_services.terrain());
            for (height, pickup) in [
                (42., Pickup::Rotor { radius: 42. }),
                (
                    if broken { 20. } else { 28. },
                    Pickup::Hull {
                        radius: 14.,
                        velocity: Vec3::X * 40.,
                        ride: 0.,
                    },
                ),
            ] {
                assert_eq!(
                    game.water_pickup(&terrain, Vec3::new(105., height, 105.), pickup)
                        .is_some(),
                    broken
                );
            }
        }
    }

    #[test]
    fn dragon_firewall_heats_empty_water_once_per_damage_tick_and_classic_stays_dry() {
        for rule in [MotionRules::Classic, MotionRules::Enhanced] {
            let mut world = GameLogic::new();
            world.rules.motion_rules = rule;
            river(&mut world);
            let mut tank = ThingTemplate::new("ChinaTankDragon");
            tank.add_kind_of(KindOf::Vehicle)
                .add_kind_of(KindOf::Attackable)
                .set_health(400.);
            world.definitions.templates.insert("ChinaTankDragon".into(), tank);
            let source = world
                .create_object("ChinaTankDragon", Team::China, Vec3::new(20., 20., 100.))
                .unwrap();
            world
                .activate_firewall(source, Vec3::new(120., 20., 100.))
                .unwrap();
            world.update_firewalls().unwrap();
            let first = world.battle.environment.atmosphere.clone();
            world.update_firewalls().unwrap();
            assert_eq!(first, world.battle.environment.atmosphere);
            assert_eq!(
                first.parcels().iter().any(|p| p.vapor > 0.),
                rule.enhanced()
            );
            assert!(
                first
                    .parcels()
                    .iter()
                    .all(|p| p.vapor == 0. || p.center.x >= 40.)
            );
            world.reset();
            assert!(world.battle.environment.atmosphere.parcels().is_empty());
        }
    }

    #[test]
    fn simultaneous_waves_heat_the_river_as_they_pass_and_share_one_volume() {
        let mut world = GameLogic::new();
        river(&mut world);
        let center = Vec3::new(145., 20., 145.);
        for id in 1..=3 {
            world.special_ops.special_power_strikes.spawn_neutron_slow_death_field(
                ObjectId(id),
                Team::China,
                center,
                world.timing.frame,
                id,
            );
        }
        for tick in 1..=40 {
            world.timing.frame += 1;
            world.update_neutron_slow_death_fields().unwrap();
            let radius = generals_sim::special_power_strikes::neutron_front(tick as f32).0;
            let air = world.battle.environment.atmosphere.parcels();
            assert!(
                air.iter()
                    .all(|p| p.center.xz().distance(center.xz()) < radius)
            );
            if tick == 1 {
                assert_eq!(air.len(), 1);
                assert_eq!(air[0].vapor, 3.);
            }
        }
        assert_eq!(world.battle.environment.atmosphere.fronts().len(), 3);
        assert!(world.battle.environment.atmosphere.fronts().iter().all(|f| f.nuclear));
        let mut reference = GameLogic::new();
        river(&mut reference);
        for id in 1..=3 {
            reference.heat_surface(center, GameLogic::neutron_reach(), 3500., ObjectId(id));
        }
        assert_eq!(world.battle.environment.atmosphere.losses(), reference.battle.environment.atmosphere.losses());
        let air = world.battle.environment.atmosphere.parcels();
        assert_eq!(air.len(), reference.battle.environment.atmosphere.parcels().len());
        for (p, q) in air.iter().zip(reference.battle.environment.atmosphere.parcels()) {
            assert_eq!((p.center, p.vapor, p.heat), (q.center, q.vapor, q.heat));
        }
    }

    #[test]
    fn every_tick_restore_replays_a_river_barrage() {
        use crate::game_logic::combat::DamageType;

        let mut live = GameLogic::new();
        river(&mut live);
        let builder = crate::save_load::SnapshotBuilder::new();
        let advance = |world: &mut GameLogic, tick: u32| {
            world.timing.frame = tick;
            let at = Vec3::new(110. + tick as f32, 20., 105.);
            if matches!(tick, 1 | 3 | 7) {
                world.apply_air_impact(at, 18., DamageType::Explosive, 90., 10., ObjectId(tick));
                world.heat_surface(at, 48., 65., ObjectId(tick));
            }
            world.advance_landscape(tick, 0.);
            world.advance_atmosphere(tick, 0.);
        };
        for tick in 1..=12 {
            let snapshot = builder.create_world_snapshot(&live).unwrap();
            let bytes = generals_save::codec::encode(&snapshot).unwrap();
            let decoded =
                crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
            let mut resumed = GameLogic::new();
            river(&mut resumed);
            builder
                .restore_from_snapshot(&decoded, &mut resumed)
                .unwrap();
            advance(&mut live, tick);
            advance(&mut resumed, tick);
            assert_eq!(
                live.timing.logic_random.seed_words(),
                resumed.timing.logic_random.seed_words(),
                "RNG tick {tick}"
            );
            assert_eq!(
                live.battle.environment.atmosphere.fronts(),
                resumed.battle.environment.atmosphere.fronts(),
                "pressure tick {tick}"
            );
            assert_eq!(
                live.battle.environment.atmosphere.parcels(),
                resumed.battle.environment.atmosphere.parcels(),
                "air tick {tick}"
            );
            assert_eq!(
                live.battle.environment.atmosphere.losses(),
                resumed.battle.environment.atmosphere.losses(),
                "water tick {tick}"
            );
            assert_eq!(live.battle.environment.landscape, resumed.battle.environment.landscape, "ground tick {tick}");
            assert_eq!(
                live.continuation_crc(),
                resumed.continuation_crc(),
                "world tick {tick}"
            );
        }
        assert!(!live.battle.environment.atmosphere.parcels().is_empty());
    }

    #[test]
    fn mixed_shore_uses_wet_receivers_and_saved_air_continues_without_rendering() {
        let mut world = GameLogic::new();
        let mut other = GameLogic::new();
        river(&mut world);
        river(&mut other);
        let dry = Vec3::new(20., 23., 100.);
        let before = world.logic_crc();
        world.heat_surface(dry, 8., 20., ObjectId(9));
        assert!(world.battle.environment.atmosphere.parcels().iter().all(|p| p.vapor == 0.));
        world.heat_surface(dry, 90., 60., ObjectId(9));
        assert!(world.battle.environment.atmosphere.parcels().iter().any(|p| p.vapor > 0.));
        assert_ne!(before, world.logic_crc());
        assert!(other.battle.environment.atmosphere.parcels().is_empty());
        let builder = crate::save_load::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&world).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        builder.restore_from_snapshot(&decoded, &mut other).unwrap();
        assert_eq!(world.battle.environment.atmosphere, other.battle.environment.atmosphere);
        for frame in 1..=300 {
            world.advance_atmosphere(frame, 0.);
            other.advance_atmosphere(frame, 0.);
            assert_eq!(world.battle.environment.atmosphere, other.battle.environment.atmosphere);
        }
        assert!(world.battle.environment.atmosphere.parcels().is_empty());
    }
}
