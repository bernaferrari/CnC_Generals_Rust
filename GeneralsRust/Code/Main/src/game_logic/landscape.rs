//! Coupling between the per-match surface solver, authored objects and air.
//! Never sample render visibility or the local player's state here.
use super::{GameLogic, KindOf, ObjectId, ScriptPresentationEffects, Team, combat::DamageType};
use generals_sim::environment::{
    atmosphere::{Atmosphere, Parcel},
    landscape::{Claim, Contact, Deposit, FALLOUT_HARMS, IGNITION_HEAT, SINGE_HEAT, SPAN, Site, Spread},
    transport::{Bed, Release},
};
use generals_sim::material::Material;
use glam::{Vec2, Vec3, Vec3Swizzles};

pub(super) fn bed(terrain: &gamelogic::terrain::TerrainLogic, p: Vec2) -> Bed {
    let floor = terrain.get_ground_height(p.x, p.y, None);
    let water = terrain
        .regions()
        .water_height_at_location(p.x, p.y)
        .filter(|y| *y > floor);
    Bed {
        height: water.unwrap_or(floor),
        water: water.is_some(),
    }
}

/// Dust falls from the sky, so a deck keeps most of it off the ground below.
const UNDER_DECK: f32 = 0.3;

const SIDES: [Team; 4] = [Team::GLA, Team::USA, Team::China, Team::Neutral];

/// Whoever answers for what a taint does from here on.
pub(super) fn claim(owner: ObjectId, team: Team) -> Claim {
    Claim::new(owner.0, SIDES.iter().position(|&t| t == team).unwrap_or(3) as u8)
}

fn claimant(by: Claim) -> (Option<ObjectId>, Option<Team>) {
    by.get().map_or((None, None), |(id, side)| (Some(ObjectId(id)), SIDES.get(side as usize).copied()))
}

/// A building at least this tall comes down on something. A lower wall
/// crumbles where it stands.
pub(super) const FALLS_OVER: f32 = 12.;

impl GameLogic {
    /// Read the settled and transported doses between logic steps. Observers
    /// must still apply local visibility before publishing any of these cells.
    pub fn ground_contamination(
        &self,
    ) -> impl Iterator<Item = (Vec2, generals_sim::environment::landscape::Cell)> + '_ {
        self.battle.environment.landscape.ground.iter().filter(|(_, cell)| {
            cell.fallout > 0.001 || cell.gas > 0.001 || cell.dissolved > 0.001
        })
    }

    pub(super) fn claim_of(&self, owner: ObjectId) -> Claim {
        self.objects.get(&owner).map(|o| claim(owner, o.team)).unwrap_or_default()
    }

    /// Fallout and lingering poison act only through the dose in the ground.
    /// A toxin jet that hits its target directly still counts on its own.
    pub(super) fn harms_through_ground(&self, kind: DamageType, source: ObjectId) -> bool {
        self.rules.motion_rules.enhanced()
            && match kind {
                DamageType::Radiation => true,
                DamageType::Toxin | DamageType::Anthrax => self.objects.get(&source)
                    .is_some_and(|o| o.effects.area_effect.anthrax_toxin_field || o.is_kind_of(KindOf::CleanupHazard)),
                _ => false,
            }
    }

    /// Buildings that keep fallout off the ground they stand on: center,
    /// long axis and half size, with a pace of clean ground round the walls.
    fn roofs_near(&self, from: Vec3, r: f32) -> Vec<(Vec2, Vec2, Vec2)> {
        const APRON: f32 = 6.;
        self.objects.registered_values()
            .filter(|o| o.is_kind_of(KindOf::Structure) && o.is_alive() && !o.status.under_construction
                && !o.is_kind_of(KindOf::Bridge) && !o.is_kind_of(KindOf::LandmarkBridge))
            .filter_map(|o| {
                let shape = o.geometry_info();
                let half = Vec2::new(shape.major_radius,
                    if shape.geom_type == super::HostGeometryType::Box { shape.minor_radius } else { shape.major_radius });
                let at = o.get_position().xz();
                // Lamp posts and fences shelter nothing.
                (half.min_element() > 12. && at.distance(from.xz()) < r + half.length())
                    .then(|| (at, Vec2::from_angle(o.get_orientation()), half + APRON))
            })
            .collect()
    }

    /// Put a load on every surface around `from` that it can reach. `dose` is
    /// asked with the distance and with what already lies there.
    fn lay(&mut self, from: Vec3, r: f32, load: Deposit, by: Claim, dose: impl Fn(f32, f32) -> f32) {
        let taints = matches!(load, Deposit::Gas | Deposit::Fallout);
        let air_cache = self.build_structure_air_cache();
        let terrain = crate::read_or_recover(self.services.world_services.terrain());
        // An area pulse can reach a nearby wet contact even if its own
        // center is insulating. From the first contact, charge, wash and
        // contaminants all follow the ordinary edge laws.
        let extent = (r / SPAN).floor().min(if taints { 18. } else { 6. }) as i32;
        // Wide fields test shelter once for every four cells.
        let coarse = i32::from(extent > 6);
        let mut shelter = std::collections::HashMap::new();
        // Dust and poison settle on a deck as they do on the ground. Dust falls
        // from high above. Vapour only reaches what it can roll onto.
        let decks = (taints || matches!(load, Deposit::Wash))
            && self.pathfinding_system.grid.admitted_bridge_states_iter().any(|b| !b.2);
        let sky = from.y + if matches!(load, Deposit::Gas) { 6. } else { 400. };
        let roofs = if matches!(load, Deposit::Fallout) { self.roofs_near(from, r) } else { Vec::new() };
        let from = from + Vec3::Y;
        let ground = generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
        for z in -extent..=extent {
            for x in -extent..=extent {
                let offset = Vec2::new(x as f32, z as f32) * SPAN;
                let middle = x == 0 && z == 0;
                let d = offset.length();
                if !middle && d > r {
                    continue;
                }
                let p = from.xz() + offset;
                let lies = |gas: f32, fallout: f32| if matches!(load, Deposit::Gas) { gas } else { fallout };
                let cell = self.battle.environment.landscape.ground.sample(p);
                let mut ground_dose = dose(d, lies(cell.gas + cell.dissolved, cell.fallout));
                if ground_dose <= 0. && !decks {
                    continue;
                }
                let site = bed(&terrain, p);
                if decks {
                    let (top, _, _) = self.pathfinding_system.grid.air_contact(&terrain, Vec3::new(p.x, sky, p.y), None);
                    if top.layer != ground && top.height > site.height + 0.5 {
                        let film = self.battle.environment.landscape.decks.sample(top.layer, p);
                        let dose = dose(d, lies(film.gas, film.fallout));
                        let to = Vec3::new(p.x, top.height + 1., p.y);
                        if dose > 0. && (middle || matches!(load, Deposit::Fallout) || self.transmission_over_ground(terrain.geometry(), from, to, 0.) > 0.45) {
                            self.battle.environment.landscape.decks.deposit(top.layer, p, load, dose, by);
                        }
                        ground_dose *= if matches!(load, Deposit::Gas) { 0. } else { UNDER_DECK };
                    }
                }
                if ground_dose <= 0. {
                    continue;
                }
                let to = Vec3::new(p.x, site.height + 1., p.y);
                // Fallout rolls out with the blast and round what still stands.
                // It misses the floor of a building and a strip in its lee, so
                // the burnt ground ends at the walls instead of under them.
                // Close to the strike it comes from straight above.
                let back = -offset.normalize_or_zero() * SPAN;
                if d > 0.5 * r && roofs.iter().any(|(at, along, half)| (0..3).any(|k| {
                    let q = Vec2::new(along.x, -along.y).rotate(p + back * k as f32 - at).abs();
                    q.x < half.x && q.y < half.y
                })) {
                    continue;
                }
                let open = middle || matches!(load, Deposit::Fallout) || *shelter.entry((x >> coarse, z >> coarse)).or_insert_with(|| {
                    air_cache.airflow_clear(&self.partition_manager, from, to, |_| true)
                        && self.transmission_over_ground(terrain.geometry(), from, to, 0.) > 0.45
                });
                if open {
                    self.battle.environment.landscape.ground.deposit_at_surface(p, site, load, ground_dose);
                    if taints {
                        self.battle.environment.landscape.ground.claim(p, by);
                    }
                }
            }
        }
    }

    /// Carry every wide taint on to where its front has got to.
    fn advance_spreads(&mut self, now: u32) {
        self.battle.environment.landscape.spreads.retain(|s| !s.spent(now));
        let running: Vec<_> = self.battle.environment.landscape.spreads.iter().filter(|s| s.running(now)).copied().collect();
        for s in running {
            let load = if s.gas { Deposit::Gas } else { Deposit::Fallout };
            self.lay(s.at, s.radius, load, s.claim, |d, lies| s.floor(now, d) - lies);
        }
    }

    /// Single landing point for kinetic, thermal, chemical and electrical loads.
    pub(super) fn surface_impact(
        &mut self,
        at: Vec3,
        radius: f32,
        kind: DamageType,
        amount: f32,
        blast: bool,
        by: Claim,
    ) {
        if !self.rules.motion_rules.enhanced()
            || !at.is_finite()
            || !amount.is_finite()
            || !radius.is_finite()
            || (amount <= 0. && kind != DamageType::HazardCleanup)
        {
            return;
        }
        if blast && super::atmosphere::explosive(kind) {
            self.push_loose_bodies(at, radius, amount);
        }
        use DamageType::*;
        let load = match kind {
            Toxin | Anthrax => Some(Deposit::Gas),
            Radiation => Some(Deposit::Fallout),
            // Microwaves cook flesh. They leave no current in the ground, or
            // the tank that carries the oven would short out its own army.
            EMP | SubdualBuilding | SubdualVehicle | SubdualUnresistable => {
                Some(Deposit::Charge)
            }
            HazardCleanup => Some(Deposit::Wash),
            _ => None,
        };
        if !blast && load.is_none() {
            return;
        }
        let terrain = crate::read_or_recover(self.services.world_services.terrain());
        let here = bed(&terrain, at.xz());
        // What a field leaves in the ground is what hurts there, so its
        // contaminants must reach as far as the field itself does.
        let taints = matches!(load, Some(Deposit::Gas | Deposit::Fallout));
        let r = radius.clamp(4., if taints { 300. } else { 128. });
        let (support, _, exposed) = self.pathfinding_system.grid.air_contact(
            &terrain,
            at,
            here.water.then_some(here.height),
        );
        let strength = (amount / 80.).clamp(0.05, 2.);
        #[cfg(feature = "game_client")]
        let mut contact = {
            use generals_sim::environment::{Receiver, blast::SurfaceImpact};
            let floor = exposed.unwrap_or(support.height);
            let receiver = if exposed.is_some() { Receiver::Terrain } else { Receiver::from_layer(support.layer) };
            SurfaceImpact::new(at.with_y(floor), receiver, r, strength)
        };
        #[cfg(not(feature = "game_client"))]
        let _ = exposed;
        // Dust and poison settle on a deck as they do on the ground.
        let settles = taints || matches!(load, Some(Deposit::Wash));
        let decked = support.height > here.height + 0.5 && at.y <= support.height + r + 4.
            && support.layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
        let aloft = support.height > here.height + 0.5 || at.y > here.height + r + 4.;
        if aloft && !(settles && decked) {
            // A supported upper impact can disturb its deck but never excavates
            // the river below. An airborne detonation has no floor contact.
            #[cfg(feature = "game_client")]
            if blast && support.height > here.height + 0.5 && at.y <= support.height + r + 4.
                && matches!(contact.receiver, generals_sim::environment::Receiver::Layer(_))
            {
                self.work.frame_scratch.surface_impacts.push(contact);
            }
            return;
        }
        let terrain = if let Some(load) = load {
            let from = at.with_y(at.y.max(support.height).max(here.height));
            // Release the ground before writing to it.
            drop(terrain);
            // Heavy at the centre and thin, but never harmless, at the rim.
            let gas = matches!(load, Deposit::Gas);
            let (strength, rim) = if gas && r >= 7. { (strength.max(0.12), 0.3) } else { (strength, 0.05) };
            let now = self.timing.frame;
            let spread = (taints && r > Spread::LEAST).then(|| {
                let spreads = &mut self.battle.environment.landscape.spreads;
                if let Some(s) = spreads.iter_mut().find(|s| s.same(from, r, gas)) {
                    s.feed(now);
                    return Some(*s);
                }
                let s = Spread::new(from, r, gas, by, now);
                // It arrives in a flash of heat that lights what hangs there.
                // Poison that drifts over it later only takes up its glow.
                if !gas { self.battle.environment.landscape.ground.light_vapour(from.xz(), 0.6 * r); }
                (spreads.len() < Spread::LIMIT).then(|| spreads.push(s)).map(|_| s)
            }).flatten();
            self.lay(from, r, load, by, |d, _| {
                strength * (1. - d / r).max(rim) * spread.map_or(1., |s| s.arrived(now, d))
            });
            crate::read_or_recover(self.services.world_services.terrain())
        } else { terrain };
        if aloft {
            return;
        }
        if !blast {
            return;
        }
        let air_cache = self.build_structure_air_cache();
        let ground = self.battle.environment.ground_surface.as_ref();
        let mut state = std::mem::take(&mut self.battle.environment.landscape);
        let source = at.with_y(at.y.max(here.height) + 1.);
        state.ground.excavate(at.xz(), r, strength, |p| {
            let site = bed(&terrain, p);
            let to = Vec3::new(p.x, site.height + 1., p.y);
            if source.xz().distance_squared(p) > 144.
                && (!air_cache.airflow_clear(&self.partition_manager, source, to, |_| true)
                    || self.transmission_over_ground(terrain.geometry(), source, to, 0.) < 0.3)
            {
                #[cfg(feature = "game_client")]
                contact.shield(p);
                return None;
            }
            Some(if site.water {
                #[cfg(feature = "game_client")]
                contact.water(p);
                Material::Water
            } else {
                ground.and_then(|s| s.at(p.x, p.y)).unwrap_or_default()
            })
        });
        let level = state.ground.level(at.xz(), here);
        #[cfg(feature = "game_client")]
        {
            if exposed.is_some() || level.water {
                contact.water(at.xz());
            }
            self.work.frame_scratch.surface_impacts.push(contact);
        }
        if level.water {
            state
                .transport
                .displace(at.with_y(level.height), r, strength);
        }
        self.battle.environment.landscape = state;
        drop(terrain);
        // One material response per impact, never one per contacted body.
        // Reuse world audio for fog, attenuation and propagation delay.
        let cell = self.battle.environment.landscape.ground.sample(at.xz());
        let sound = if level.water || cell.water > 0.12 {
            Some("WaveRandomSplash")
        } else if cell.material == Material::Metal {
            Some("DebrisBigMetal")
        } else {
            None
        };
        if strength > 0.45
            && let Some(sound) = sound
            && !self
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == sound && !e.stop)
        {
            self.queue_audio_event(
                super::AudioEventRequest::new(sound).with_position(at.with_y(level.height)),
            );
        }
    }

    /// Immediate destruction and delayed collapse share one material release.
    /// Only the latter asks for a facade contact to drive authored crush hits.
    pub(super) fn release_surface(
        &mut self,
        id: ObjectId,
        fall: Option<Vec2>,
    ) -> Option<(Vec3, f32)> {
        let body = self.objects.get(&id)?;
        let mut event = body.surface_release()?;
        let structure = body.is_kind_of(KindOf::Structure)
            || body.is_kind_of(KindOf::Bridge)
            || body.is_kind_of(KindOf::LandmarkBridge);
        if structure {
            let dam = body.identity.template_name.to_ascii_lowercase().ends_with("dam");
            let height = Self::falling_height(body);
            event.direction = fall
                .or_else(|| self.collapse_fall_direction(id).map(Vec2::from))
                .unwrap_or(event.direction)
                .normalize_or_zero();
            return Some(self.release_structure(id, event, height, dam));
        }
        let terrain = crate::read_or_recover(self.services.world_services.terrain());
        let p = event.at.xz();
        let base = bed(&terrain, p);
        let (support, _, _) = self.pathfinding_system.grid.air_contact(
            &terrain,
            event.at,
            base.water.then_some(base.height),
        );
        if support.height <= base.height + 0.5 {
            self.battle.environment.landscape
                .transport
                .release(event, self.battle.environment.landscape.ground.level(p, base));
            if event.material == Material::Metal {
                self.battle.environment.landscape.ground.conductor(p);
            }
        }
        None
    }

    pub(super) fn release_structure(
        &mut self,
        id: ObjectId,
        mut event: Release,
        height: f32,
        dam: bool,
    ) -> (Vec3, f32) {
        let radius = event.radius.clamp(4., 60.);
        let speed = (height * 19.62).sqrt();
        let p = event.at.xz();
        // The vertical case deposits the whole mass in the footprint.
        let hit = if event.direction == Vec2::ZERO { p } else {
            self.heap_reaches(id, event.at, event.direction, radius, height)
        };
        let terrain = crate::read_or_recover(self.services.world_services.terrain());
        let base = bed(&terrain, p);
        let floor = bed(&terrain, hit);
        let ground = &mut self.battle.environment.landscape.ground;
        let impact = Vec3::new(hit.x, ground.level(hit, floor).height, hit.y);
        ground.land_debris(p, base, event.material, 0.4);
        ground.land_debris(hit, floor, event.material, 0.8);
        // The rest of it lies in a strip between. Taller walls leave more.
        if event.direction != Vec2::ZERO && height >= FALLS_OVER {
            let step = generals_sim::environment::landscape::SPAN;
            let deep = 2.6 + ((height - FALLS_OVER) / 30.).clamp(0., 1.) * 1.4;
            let (long, wide) = (hit - p, event.direction.perp());
            let rows = (long.length() / step).ceil().max(1.) as i32;
            let half = (radius * 0.6 / step).round() as i32;
            for i in 1..=rows {
                for j in -half..=half {
                    let q = p + long * (i as f32 / rows as f32) + wide * (j as f32 * step);
                    ground.land_debris(q, bed(&terrain, q), event.material, deep);
                }
            }
        }
        event.at = impact;
        let level = ground.level(hit, floor);
        self.battle.environment.landscape.transport.collapse(event, level, speed);
        if dam {
            ground.wet(p, (radius * 1.2).clamp(12., 58.));
        }
        drop(terrain);
        // Start above the pile so it doesn't shield its own outgoing gust.
        let source = impact.with_y(level.height + 1.);
        self.battle.environment.atmosphere.release_pressure(
            source,
            id.0,
            radius + height * 0.22,
            speed * (radius / 40.).clamp(0.32, 1.),
            false,
        );
        let sound = if level.water {
            "WaveRandomSplash"
        } else if event.material == Material::Metal {
            "BuildingFallingMetal"
        } else {
            "BuildingFallingStone"
        };
        self.queue_audio_event(super::AudioEventRequest::new(sound).with_position(impact));
        (impact, speed)
    }

    /// Sample at the stem and live crown. A fallen crown can pick up
    /// ground fire or water a trunk length from the original root.
    pub(super) fn foliage_exposure(&self, root: Vec3, crown: Vec3, rain: f32) -> (f32, f32, Vec2) {
        let ground = &self.battle.environment.landscape.ground;
        let soil = ground.sample(root.xz());
        let sample = |at| {
            Atmosphere::sample_exposed::<true>(self.battle.environment.atmosphere.parcels(), at, |from| {
                self.airflow_clear(from, at, |_| true)
            })
        };
        let (low, spray, stem_dir) = sample(root + Vec3::Y * 2.);
        let (high, mist, crown_dir) = sample(crown);
        let mut incident = high.max(low).max(soil.heat + soil.embers * 0.4);
        let mut wet = soil.saturation().max(spray).max(mist).max(rain);
        if crown.y - root.y < 6. {
            let litter = ground.sample(crown.xz());
            incident = incident.max(litter.heat + litter.embers * 0.4);
            wet = wet.max(litter.saturation());
        }
        let mut direction = if high >= low { crown_dir } else { stem_dir };
        if incident > high.max(low) && incident > SINGE_HEAT {
            let gradient = |axis: Vec2| {
                let d = axis * generals_sim::environment::landscape::SPAN;
                ground.sample(root.xz() + d).heat - ground.sample(root.xz() - d).heat
            };
            let toward = Vec2::new(gradient(Vec2::X), gradient(Vec2::Y));
            if toward.length_squared() > 0.01 {
                direction = toward.normalize();
            }
        }
        (incident, wet.clamp(0., 1.), direction)
    }

    pub(super) fn advance_landscape(&mut self, frame: u32, rain: f32) -> Option<super::atmosphere::AirScene> {
        if frame.is_multiple_of(30) {
            self.battle.environment.landscape.ground.regrow(rain);
        }
        if frame.is_multiple_of(3) && !self.battle.environment.landscape.spreads.is_empty() {
            self.advance_spreads(frame);
        }
        if frame.is_multiple_of(3) && !self.battle.environment.landscape.decks.is_empty() {
            self.battle.environment.landscape.decks.step(rain);
        }
        if !frame.is_multiple_of(3)
            || (self.battle.environment.landscape.transport.patches().is_empty()
                && !self.battle.environment.landscape.ground.needs_step(rain))
        {
            return None;
        }
        let wind = self.prevailing_wind(frame);
        let mut work = std::mem::take(&mut self.battle.environment.surface_work);
        let mut land = std::mem::take(&mut self.battle.environment.landscape);
        // Evaluate each wake once per occupied surface, never per fragment.
        // Do this before borrowing terrain: wake visibility also queries floors.
        let mut scene = self.sample_air_scene(true);
        if scene.has_wakes() || !self.battle.environment.atmosphere.fronts().is_empty() {
            // Ground is already canonical and unique. Sort and deduplicate
            // only the small set of floating patches absent from that list.
            let span = generals_sim::environment::landscape::SPAN;
            let mut floating = std::collections::BTreeMap::new();
            let airborne = |c: generals_sim::environment::landscape::Cell| {
                c.heat + c.smoke + c.gas + c.embers + c.fuel > 0.01
            };
            for patch in land.transport.patches() {
                let p = patch.at;
                if !airborne(land.ground.sample(p.xz())) {
                    floating.insert(
                        ((p.x / span).floor() as i32, (p.z / span).floor() as i32),
                        p,
                    );
                }
            }
            let ground_points = land
                .ground
                .iter()
                .filter(|(_, c)| airborne(*c))
                .map(|(p, c)| Vec3::new(p.x, c.height + 0.5, p.y));
            let points = ground_points.chain(floating.into_values());
            let samples = points.size_hint().1.unwrap_or(0);
            scene.index_wakes(samples);
            let waves = self.battle.environment.atmosphere.pressure_field(samples);
            let mut transfers = Vec::new();
            let mut aired = Vec::new();
            for at in points {
                let press = scene.downdraft(self, at);
                if press > 0. { aired.push((at.xz(), press)); }
                let gust = scene.wash(self, at) * super::atmosphere::SURFACE_WAKE_SPEED;
                // Beyond the excavated core the airborne front can still
                // push a slick or tear a gap in smoke. Keep the terrain
                // impulse inside the core single-owned by excavation.
                let pressure = waves.at(at, |front| {
                    if at.distance_squared(front.origin) <= front.core * front.core {
                        return 0.;
                    }
                    self.blast_exposure_at(
                        front.origin,
                        front.reach(),
                        at,
                        0.,
                        None,
                        ObjectId(front.owner),
                    )
                });
                let gust = (gust + pressure.xz() * 0.45).clamp_length_max(32.);
                if gust.length_squared() > 0.01 {
                    transfers.push((at.xz(), gust));
                }
            }
            for (at, press) in aired { land.ground.air_out(at, press); }
            for (at, gust) in transfers {
                let cell = land.ground.sample(at);
                if cell.water > 0.01 || cell.material == Material::Water {
                    land.ground.wave(at, gust * 0.18);
                }
                land.ground.gust(at, gust);
            }
        }
        let terrain = crate::read_or_recover(self.services.world_services.terrain());
        let map = terrain.geometry();
        let (lo, hi) = self.world_bounds();
        let air_cache = &scene.obstacles;
        let open = |a: Vec3, b: Vec3| {
            self.transmission_over_ground(map, a, b, 0.) > 0.45
                && air_cache.airflow_clear(&self.partition_manager, a, b, |_| true)
        };
        let site = |p: Vec2| {
            if p.x < lo.x || p.y < lo.z || p.x >= hi.x || p.y >= hi.z {
                return None;
            }
            let b = bed(&terrain, p);
            let (material, moisture) = self
                .battle.environment.ground_surface
                .as_ref()
                .and_then(|s| s.ground_at(p.x, p.y))
                .unwrap_or_default();
            Some(Site {
                bed: b,
                material: if b.water { Material::Water } else { material },
                moisture,
            })
        };
        let mut plumes = Vec::new();
        land.ground.step(
            &mut work,
            rain,
            wind,
            self.weather_state().is_snowy(),
            site,
            |a, h, b, y| open(Vec3::new(a.x, h + 1., a.y), Vec3::new(b.x, y + 1., b.y)),
            |p, height, heat, steam| {
                if !frame.is_multiple_of(9) || plumes.len() >= 48 {
                    return;
                }
                let pos = Vec3::new(p.x, height + 0.6, p.y);
                let (floor, _, _) = self
                    .pathfinding_system
                    .grid
                    .air_contact(&terrain, pos, None);
                if floor.ceiling.is_some_and(|h| h <= pos.y) {
                    return;
                }
                plumes.push(Parcel {
                    smoke: 0.,
                    center: pos,
                    velocity: Vec3::Y * 8.,
                    radius: 14.,
                    heat: heat * 0.08,
                    vapor: steam * 2.,
                    ceiling: floor.ceiling,
                });
            },
        );
        land.ground.loft_embers(&mut land.transport, frame, wind);
        land.transport.advance(
            0.1,
            &mut land.ground,
            rain,
            wind,
            |p| bed(&terrain, p),
            |a, b| {
                self.transmission_over_ground(map, a, b, 0.) > 0.45 && self.transport_clear(a, b)
            },
            |point| Atmosphere::sample(self.battle.environment.atmosphere.parcels(), point).0,
        );
        let mut air = std::mem::take(&mut self.battle.environment.atmosphere);
        for mut plume in plumes {
            let at = plume.center;
            plume.smoke = land.ground.loft_smoke(at.xz());
            let b = bed(&terrain, at.xz());
            if b.water && plume.heat > 0. {
                let depth = b.height - terrain.get_ground_height(at.x, at.z, None);
                let vapor = air.evaporate(at.with_y(b.height + 0.5), true, depth, plume.heat);
                plume.heat -= vapor;
                plume.vapor += vapor;
            }
            air.emit_connected(plume, |a, b| self.transport_clear(a, b));
        }
        self.battle.environment.atmosphere = air;
        self.battle.environment.surface_work = work;
        self.battle.environment.landscape = land;
        Some(scene)
    }

    /// A falling facade uses the same contact footprint and energy law as
    /// a crash. Only the first collapse transition owns the impact.
    pub(super) fn drop_structure(
        &mut self,
        id: ObjectId,
        dir: Vec2,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(building) = self.objects.get(&id) else {
            return Ok(());
        };
        let at = building.get_position();
        let Some((impact, speed)) = self.release_surface(id, Some(dir)) else {
            return Ok(());
        };
        if dir == Vec2::ZERO {
            return Ok(());
        }
        let hits = self.crash_strikes(id, impact, speed, |other| {
            self.objects.get(&other).is_some_and(|o| {
                let p = o.get_position();
                (p - at).xz().dot(dir) > 0.
                    && self.airflow_clear(at + Vec3::Y, p + Vec3::Y, |k| k != id && k != other)
            })
        });
        self.apply_crash_hits(id, hits, ui)
    }

    /// Collect first, then run ordinary damage callbacks in stable object
    /// order. A cascading death cannot invalidate the set being observed.
    pub(super) fn exchange_with_bodies(
        &mut self,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if !self.rules.motion_rules.enhanced() || !self.timing.frame.is_multiple_of(6) {
            return Ok(());
        }
        let mut sources = Vec::new();
        let mut hits = Vec::new();
        let mut conductors = Vec::new();
        let mut contacts = Vec::new();
        let mut bridge_weights = std::collections::BTreeMap::<u8, f32>::new();
        let terrain_owner = self.services.world_services.terrain().clone();
        let terrain = crate::read_or_recover(&terrain_owner);
        let mut charged = false;
        let mut warm = !self.battle.environment.atmosphere.parcels().is_empty();
        for (_, cell) in self.battle.environment.landscape.ground.iter() {
            charged |= cell.charge > 0.025;
            warm |= cell.heat > 0.03 || cell.embers > 0.05;
            if warm && charged {
                break;
            }
        }
        let rain = self.sky().rain;
        let ground = &self.battle.environment.landscape.ground;
        for o in self.objects.registered_values() {
            let hulk = o.is_kind_of(KindOf::Hulk) && !o.status.no_collisions && !o.status.destroyed;
            if (!o.is_alive() && !hulk && o.motion.loose.is_none()) || o.transit.contained_by.is_some() || o.status.disabled.held {
                continue;
            }
            let at = o.get_position();
            if !at.is_finite() {
                continue;
            }
            let p = at.xz();
            let hot = o.effects.area_effect.inferno_fire_field || o.condition.damage.fire_spread.as_ref().is_some_and(|f| f.is_aflame())
                || o.motion.loose.as_ref().is_some_and(|body| body.fuel > 0.);
            let source = if hot {
                Some(Deposit::Heat)
            } else if o.effects.area_effect.anthrax_toxin_field {
                Some(Deposit::Gas)
            } else if o.effects.area_effect.nuke_radiation_field {
                Some(Deposit::Fallout)
            } else {
                None
            };
            if let Some(source) = source
                && o.motion.pathfind_layer == generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
                && !o.status.airborne_target
            {
                let site = matches!(source, Deposit::Gas).then(|| bed(&terrain, p));
                sources.push((o.id, p, source, 0.24, site, claim(o.id, o.team)));
            }
            if o.is_kind_of(KindOf::Projectile)
                || !(hulk
                    || o.is_kind_of(KindOf::Vehicle)
                    || o.is_kind_of(KindOf::Structure)
                    || o.is_kind_of(KindOf::Infantry)
                    || o.is_kind_of(KindOf::Shrubbery)
                    || o.display.appearance.debris_draw.is_some()
                    || o.condition.damage.fire_spread.is_some())
            {
                continue;
            }
            if o.status.airborne_target {
                continue;
            }
            if o.motion.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8 {
                if o.is_kind_of(KindOf::Vehicle) && !o.is_kind_of(KindOf::Aircraft) {
                    *bridge_weights.entry(o.motion.pathfind_layer).or_default() +=
                        o.physics_get_mass().clamp(0., 500.);
                }
                let film = self.battle.environment.landscape.decks.sample(o.motion.pathfind_layer, p);
                if film.fallout > FALLOUT_HARMS || film.gas > 0.08 {
                    hits.push((o.id, false, 0., film.gas, 0., film.fallout, 0., 0., Vec2::ZERO, 0., film.claim));
                }
                continue;
            }
            let speed = o.movement.velocity.xz();
            let plant = o.is_kind_of(KindOf::Shrubbery)
                && !o.is_kind_of(KindOf::Structure)
                && !o.is_kind_of(KindOf::Vehicle);
            let plant_heat =
                if plant && warm {
                    let height = super::partition_geometry::max_height_above(o.geometry_info());
                    let (incident, wet, _) =
                        self.foliage_exposure(at, at + Vec3::Y * (height * 0.5), rain);
                    incident * (1. - wet)
                } else {
                    0.
                };
            if plant_heat <= SINGE_HEAT
                && ground.is_empty()
                && self.battle.environment.landscape.carried.is_empty()
                && !hot
                && !(o.road_chassis() && speed.length_squared() > 1.)
            {
                continue;
            }
            let cell = ground.sample(p);
            let fixed = o.is_kind_of(KindOf::Structure);
            let moving = speed.length_squared() > 1.;
            let coating = self
                .battle.environment.landscape
                .carried
                .get(&o.id.0)
                .copied()
                .unwrap_or_default();
            let active = cell.carries_material() || coating != Default::default();
            let rolling = moving && o.road_chassis();
            if !active && !hot && !rolling && plant_heat <= SINGE_HEAT && !(rain > 0.1 && charged) {
                continue;
            }
            let (substrate, moisture) = self
                .battle.environment.ground_surface
                .as_ref()
                .and_then(|s| s.ground_at(p.x, p.y))
                .unwrap_or_default();
            if active || hot || rolling {
                let base = bed(&terrain, p);
                if at.y <= base.height.max(cell.height) + 8.
                    && (active
                        || hot
                        || base.water
                        || substrate.props().porosity > 0.1
                        || moisture > 0.12)
                {
                    let radius = o.geometry_info().bounding_circle_radius().max(1.);
                    contacts.push((
                        o.id,
                        Contact {
                            at: p,
                            bed_height: base.height,
                            speed: speed.length(),
                            load: (o.physics_get_mass() / radius.powi(2))
                                .sqrt()
                                .clamp(0.3, 2.),
                            body: o.body_material(),
                            substrate,
                            moisture,
                            river: base.water,
                            burning: hot,
                            fixed,
                        },
                        (base.height, cell.ice, speed),
                    ));
                }
            }
            if rain > 0.1
                && o.road_chassis()
                && speed.length_squared() > 4.
                && !o.status.airborne_target
            {
                sources.push((o.id, p, Deposit::Water, rain * 0.025, None, Claim::default()));
            }
            if charged
                && !o.status.airborne_target
                && o.body_material() == Material::Metal
                && [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y, Vec2::ZERO]
                    .into_iter()
                    .any(|dir| {
                        ground
                            .sample(p + dir * generals_sim::environment::landscape::SPAN)
                            .charge
                            > 0.025
                    })
            {
                conductors.push(p);
            }
            // Hot air can reach a crown above a cold or untouched cell.
            if plant_heat <= SINGE_HEAT
                && (!active
                    || (coating == Default::default()
                        && (at.y > cell.height + 8. || at.y + 24. < cell.height - cell.water)))
            {
                continue;
            }
            let wet = cell.saturation().max((coating.water * 6.).min(1.));
            let charge = cell.charge.max(coating.charge);
            let electric = if charge > 0.
                && (o.is_kind_of(KindOf::Vehicle) || o.is_kind_of(KindOf::Structure))
                && !o.plays(crate::game_logic::Role::EmpHardened)
            {
                charge * o.body_material().conductance(wet)
            } else {
                0.
            };
            let chemical = cell.gas + cell.concentration() + coating.toxin;
            let carried_heat = if coating.burning() {
                coating.heat.max(0.85)
            } else {
                coating.heat
            };
            let heat = if plant {
                plant_heat.max(carried_heat)
            } else {
                cell.heat.max(carried_heat) * (1. - 0.55 * wet)
            };
            let fallout = cell.fallout + coating.fallout;
            let fatigue = if fixed {
                let support =
                    o.condition.damage.section_damage.iter().copied().fold(0., f32::max) / o.active_body_ledger.health.maximum.max(1.);
                ((support - 0.45).max(0.) * (coating.stress + cell.pressure) * 12.).min(8.)
            } else {
                0.
            };
            let flood = if o.is_kind_of(KindOf::Boat) || o.is_kind_of(KindOf::Aircraft) {
                0.
            } else {
                cell.water
            };
            let force = cell.impulse + cell.current * (wet * 0.5);
            if electric > 0.025
                || chemical > 0.08
                || plant_heat > SINGE_HEAT
                || heat > 0.47
                || fallout > FALLOUT_HARMS
                || fatigue > 0.05
                || flood > 2.
                || force.length_squared() > 1.
                || (cell.rubble > 3. && force.length_squared() > 0.01)
                || cell.slide > 0.2
            {
                hits.push((
                    o.id,
                    hot,
                    electric,
                    chemical,
                    heat,
                    fallout,
                    fatigue,
                    flood,
                    force,
                    (cell.rubble - 3.).max(0.) * force.length() * 0.12 + cell.slide * 5.,
                    if cell.claim == Claim::default() { coating.claim } else { cell.claim },
                ));
            }
        }
        // Exchange in stable order after freezing all exposure samples.
        contacts.sort_unstable_by_key(|(id, _, _)| id.0);
        let mut cue = None;
        for (id, hit, (height, ice, velocity)) in contacts {
            let wet = hit.river || self.battle.environment.landscape.ground.sample(hit.at).water > 0.12;
            let steam = self.battle.environment.landscape.contact(id.0, hit);
            // A wreck feeds its own fire until the tanks are empty. Water
            // and rain still put it out by the same rule as any other.
            if let Some(body) = self.objects.get_mut(&id).and_then(|o| o.motion.loose.as_mut())
                && body.fuel > 0. && !hit.river
                && let Some(skin) = self.battle.environment.landscape.carried.get_mut(&id.0)
            {
                skin.fuel = skin.fuel.max(0.12 * body.fuel.sqrt());
                body.fuel = (body.fuel - 0.011 * (1. + rain)).max(0.);
            }
            if wet
                && !hit.fixed
                && hit.speed > 2.
                && ice < 0.16
                && self.objects.get(&id).is_some_and(|o| o.road_chassis())
            {
                let wake = velocity.clamp_length_max(45.) * hit.load * 0.08;
                self.battle.environment.landscape
                    .ground
                    .splash(hit.at, wake, wake.length() * 0.13);
            }
            // Debris rolling down its own heap must not wear it away.
            if !hit.fixed && hit.speed > 1. && self.objects.get(&id).is_some_and(|o| o.is_alive() && o.road_chassis()) {
                self.battle.environment.landscape.ground.grind(hit.at, 0.012 * hit.speed.min(26.) * hit.load.clamp(0.3, 2.));
            }
            if ice >= 0.16 && self.battle.environment.landscape.ground.sample(hit.at).ice < 0.16 {
                cue = Some(("AvalancheCrack", Vec3::new(hit.at.x, height, hit.at.y)));
            }
            if steam > 0.009 {
                let pos = Vec3::new(hit.at.x, height + 0.7, hit.at.y);
                if steam > 0.08 && cue.is_none() && self.timing.frame.is_multiple_of(30) {
                    cue = Some(("WaveRandomSplash", pos));
                }
                let (floor, _, _) = self
                    .pathfinding_system
                    .grid
                    .air_contact(&terrain, pos, None);
                let mut air = std::mem::take(&mut self.battle.environment.atmosphere);
                air.emit_connected(Parcel {
                    smoke: 0.,
                    center: pos,
                    velocity: Vec3::Y * 7.,
                    radius: 10.,
                    heat: steam * 0.3,
                    vapor: steam * 4.,
                    ceiling: floor.ceiling,
                }, |a, b| self.transport_clear(a, b));
                self.battle.environment.atmosphere = air;
            }
        }
        drop(terrain);
        if let Some((sound, at)) = cue {
            self.queue_audio_event(super::AudioEventRequest::new(sound).with_position(at));
        }
        for p in conductors {
            self.battle.environment.landscape.ground.conductor(p);
        }
        sources.sort_by_key(|s| s.0.0);
        for (_, p, source, amount, site, by) in sources {
            if let Some(site) = site {
                self.battle.environment.landscape.ground.deposit_at_surface(p, site, source, amount);
            } else {
                self.battle.environment.landscape.ground.deposit(p, source, amount);
            }
            self.battle.environment.landscape.ground.claim(p, by);
        }
        // Only an already damaged span can yield under a concentrated load.
        for (layer, raw, dead, _) in self.pathfinding_system.grid.admitted_bridge_states_iter() {
            if dead || raw == 0 {
                continue;
            }
            let Some(weight) = bridge_weights.get(&layer) else {
                continue;
            };
            let Some(bridge) = self.objects.get(&ObjectId(raw)) else {
                continue;
            };
            let reserve = bridge.get_health_percentage();
            if reserve > 0. && reserve < 0.42 && *weight > 100. + reserve * 750. {
                hits.push((
                    ObjectId(raw),
                    false,
                    0.,
                    0.,
                    0.,
                    0.,
                    (*weight / 100.).min(8.),
                    0.,
                    Vec2::ZERO,
                    0.,
                    Claim::default(),
                ));
            }
        }
        hits.sort_by_key(|h| h.0.0);
        for (id, hot, electric, chemical, heat, fallout, fatigue, flood, force, crush, by) in hits {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            let structure = o.is_kind_of(KindOf::Structure);
            if !structure && !o.status.airborne_target && force.length_squared() > 1. {
                // A current applies sustained force, without rolling the attack
                // RNG or repeatedly arming the detonation stun timer.
                o.apply_physics_force(Vec3::new(force.x, 0., force.y) * 0.018, self.timing.frame);
            }
            if heat > SINGE_HEAT
                && o.is_kind_of(KindOf::Shrubbery)
                && !structure
                && !o.is_kind_of(KindOf::Vehicle)
            {
                o.model_condition_bits |=
                    1u128 << generals_sim::special_power_strikes::MC_BIT_BURNED;
            }
            if !hot && heat > IGNITION_HEAT && o.condition.damage.fire_spread.is_some() && o.presentation_ash() == 0. {
                self.ignite_object_fire_spread(id, ui);
            }
            use DamageType::*;
            for (kind, amount) in [
                (Flame, if hot { 0. } else { (heat - 0.47) * 1.8 }),
                (
                    if structure {
                        SubdualBuilding
                    } else {
                        SubdualVehicle
                    },
                    electric * 6.,
                ),
                (Toxin, (chemical - 0.08) * 1.4),
                (Radiation, (fallout - FALLOUT_HARMS) * 4.),
                (Water, (flood - 2.) * 0.65),
                (
                    Crush,
                    if structure || fatigue > 0. { fatigue } else { crush },
                ),
            ] {
                if amount <= 0.05 {
                    continue;
                }
                // Poison and fallout kill for whoever spread them.
                let (source, team) = if matches!(kind, Toxin | Radiation) { claimant(by) } else { (None, None) };
                let context = super::object::DamageHitContext::new(
                    source.and_then(|id| self.objects.get(&id)), None, kind);
                let result = self.apply_owned_damage_with_killer_team_with_effects(
                    id,
                    amount.min(9.),
                    source,
                    kind,
                    super::host_usa_pilot::HostDeathType::from_host_damage_type(kind),
                    None,
                    &context,
                    team,
                    ui,
                )?;
                if result.is_some_and(|r| r.destroyed) {
                    break;
                }
            }
        }
        Ok(())
    }
}
