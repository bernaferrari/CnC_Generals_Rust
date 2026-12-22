//! Coupling between the per-match surface solver, authored objects and air.
//! Never sample render visibility or the local player's state here.
use super::{GameLogic, KindOf, ObjectId, ScriptPresentationEffects, combat::DamageType};
use generals_sim::environment::{
    atmosphere::{Atmosphere, Parcel},
    landscape::{Deposit, Site},
    transport::{Bed, Release},
};
use generals_sim::material::Material;
use glam::{Vec2, Vec3, Vec3Swizzles};

fn bed(terrain: &gamelogic::terrain::TerrainLogic, p: Vec2) -> Bed {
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

impl GameLogic {
    /// Single landing point for kinetic, thermal, chemical and electrical loads.
    pub(super) fn surface_impact(
        &mut self,
        at: Vec3,
        radius: f32,
        kind: DamageType,
        amount: f32,
        blast: bool,
    ) {
        if !self.motion_rules.enhanced()
            || !at.is_finite()
            || !amount.is_finite()
            || !radius.is_finite()
            || (amount <= 0. && kind != DamageType::HazardCleanup)
        {
            return;
        }
        use DamageType::*;
        let load = match kind {
            Toxin | Anthrax => Some(Deposit::Gas),
            Radiation => Some(Deposit::Fallout),
            EMP | Microwave | SubdualBuilding | SubdualVehicle | SubdualUnresistable => {
                Some(Deposit::Charge)
            }
            HazardCleanup => Some(Deposit::Wash),
            Laser | ParticleBeam | MolotovCocktail | Fire => Some(Deposit::Heat),
            _ => None,
        };
        if !blast && load.is_none() {
            return;
        }
        let terrain = crate::read_or_recover(self.world_services.terrain());
        let here = bed(&terrain, at.xz());
        let r = radius.clamp(4., 128.);
        let (support, _, _) = self.pathfinding_system.grid.air_contact(
            &terrain,
            at,
            here.water.then_some(here.height),
        );
        if support.height > here.height + 0.5 || at.y > here.height + r + 4. {
            return;
        }
        let strength = (amount / 80.).clamp(0.05, 2.);
        let air_cache = self.build_structure_air_cache();
        if let Some(load) = load {
            // An area pulse can reach a nearby wet contact even if its own
            // center is insulating. From the first contact, charge, wash and
            // contaminants all follow the ordinary edge laws.
            let span = generals_sim::environment::landscape::SPAN;
            let extent = (r / span).floor().min(6.) as i32;
            self.landscape.ground.deposit(at.xz(), load, strength);
            for z in -extent..=extent {
                for x in -extent..=extent {
                    if x == 0 && z == 0 {
                        continue;
                    }
                    let offset = Vec2::new(x as f32, z as f32) * span;
                    if offset.length_squared() > r * r {
                        continue;
                    }
                    let p = at.xz() + offset;
                    let to = Vec3::new(p.x, bed(&terrain, p).height + 1., p.y);
                    let from = at.with_y(at.y.max(here.height) + 1.);
                    if air_cache.airflow_clear(&self.partition_manager, from, to, |_| true)
                        && self.transmission_over_ground(terrain.geometry(), from, to, 0.) > 0.45
                    {
                        self.landscape.ground.deposit(
                            p,
                            load,
                            strength * (1. - offset.length() / r).max(0.05),
                        );
                    }
                }
            }
        }
        if !blast {
            return;
        }
        let ground = self.ground_surface.as_ref();
        let mut state = std::mem::take(&mut self.landscape);
        let source = at.with_y(at.y.max(here.height) + 1.);
        state.ground.excavate(at.xz(), r, strength, |p| {
            let site = bed(&terrain, p);
            let to = Vec3::new(p.x, site.height + 1., p.y);
            if source.xz().distance_squared(p) > 144.
                && (!air_cache.airflow_clear(&self.partition_manager, source, to, |_| true)
                    || self.transmission_over_ground(terrain.geometry(), source, to, 0.) < 0.3)
            {
                return None;
            }
            Some(if site.water {
                Material::Water
            } else {
                ground.and_then(|s| s.at(p.x, p.y)).unwrap_or_default()
            })
        });
        let level = state.ground.level(at.xz(), here);
        if level.water {
            state
                .transport
                .displace(at.with_y(level.height), r, strength);
        }
        self.landscape = state;
    }

    /// Destruction releases material exactly once, on the lethal transition.
    pub(super) fn release_surface(&mut self, event: Release, structure: bool, dam: bool) {
        let terrain = crate::read_or_recover(self.world_services.terrain());
        let p = event.at.xz();
        let base = bed(&terrain, p);
        let (support, _, _) = self.pathfinding_system.grid.air_contact(
            &terrain,
            event.at,
            base.water.then_some(base.height),
        );
        if support.height > base.height + 0.5 && !structure {
            return;
        }
        let level = self.landscape.ground.level(p, base);
        self.landscape.transport.release(event, level);
        let ground = &mut self.landscape.ground;
        if event.material == Material::Metal {
            ground.conductor(p);
        }
        if structure {
            let mass = (event.radius * 0.22).clamp(1.5, 9.);
            ground.deposit(p, Deposit::Debris, mass);
            if event.direction != Vec2::ZERO {
                ground.deposit(
                    p + event.direction * event.radius.max(16.),
                    Deposit::Debris,
                    mass * 0.58,
                );
            }
            if dam {
                // A finite reservoir spills over the lowest pass. Authored
                // map water remains the boundary level at the river mouth.
                ground.wet(p, (event.radius * 1.2).clamp(12., 58.));
            }
        }
    }

    pub(super) fn advance_landscape(&mut self, frame: u32, rain: f32) {
        if !frame.is_multiple_of(3) || self.landscape.is_empty() {
            return;
        }
        let wind = self.prevailing_wind(frame);
        let mut land = std::mem::take(&mut self.landscape);
        let terrain = crate::read_or_recover(self.world_services.terrain());
        let map = terrain.geometry();
        let (lo, hi) = self.world_bounds();
        let air_cache = self.build_structure_air_cache();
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
                .ground_surface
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
        land.ground.advance(
            rain,
            wind,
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
                    center: pos,
                    velocity: Vec3::Y * 8.,
                    radius: 14.,
                    heat: heat * 0.08,
                    vapor: steam * 2.,
                    ceiling: floor.ceiling,
                });
            },
        );
        if !land.transport.patches().is_empty() {
            for wake in self
                .objects
                .registered_values()
                .filter_map(super::atmosphere::Wake::of)
            {
                for patch in land.transport.patches() {
                    let gust = wake.sample(self, patch.at);
                    if gust != Vec2::ZERO {
                        land.ground.wave(patch.at.xz(), gust * 0.025);
                    }
                }
            }
        }
        land.transport.advance(
            0.1,
            &mut land.ground,
            rain,
            wind,
            |p| bed(&terrain, p),
            open,
            |point| Atmosphere::sample(self.atmosphere.parcels(), point).0,
        );
        for mut plume in plumes {
            let at = plume.center;
            let b = bed(&terrain, at.xz());
            if b.water && plume.heat > 0. {
                let depth = b.height - terrain.get_ground_height(at.x, at.z, None);
                let vapor =
                    self.atmosphere
                        .evaporate(at.with_y(b.height + 0.5), true, depth, plume.heat);
                plume.heat -= vapor;
                plume.vapor += vapor;
            }
            self.atmosphere.emit(plume);
        }
        self.landscape = land;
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
        let radius = building
            .selection_radius
            .max(building.geometry_info().bounding_circle_radius())
            .clamp(4., 60.);
        let height =
            super::partition_geometry::max_height_above(building.geometry_info()).clamp(3., 96.);
        let impact = at + Vec3::new(dir.x, 0., dir.y) * (radius + height * 0.32);
        self.landscape
            .ground
            .deposit(impact.xz(), Deposit::Debris, (height * 0.1).clamp(1., 8.));
        let hits = self.crash_strikes(id, impact, (height * 19.62).sqrt(), |other| {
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
        if !self.motion_rules.enhanced() || !self.frame.is_multiple_of(6) {
            return Ok(());
        }
        let mut sources = Vec::new();
        let mut hits = Vec::new();
        let mut conductors = Vec::new();
        let charged = self
            .landscape
            .ground
            .iter()
            .any(|(_, cell)| cell.charge > 0.025);
        let rain = self.weather_state().rain_intensity();
        let ground = &self.landscape.ground;
        for o in self.objects.registered_values() {
            if !o.is_alive() || o.contained_by.is_some() || o.status.disabled_held {
                continue;
            }
            let at = o.get_position();
            if !at.is_finite() {
                continue;
            }
            let p = at.xz();
            let hot = o.inferno_fire_field || o.fire_spread.as_ref().is_some_and(|f| f.is_aflame());
            let source = if hot {
                Some(Deposit::Heat)
            } else if o.anthrax_toxin_field {
                Some(Deposit::Gas)
            } else if o.nuke_radiation_field {
                Some(Deposit::Fallout)
            } else {
                None
            };
            if let Some(source) = source
                && o.pathfind_layer == generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
                && !o.status.airborne_target
            {
                sources.push((o.id, p, source, 0.24));
            }
            if o.is_kind_of(KindOf::Projectile)
                || !(o.is_kind_of(KindOf::Vehicle)
                    || o.is_kind_of(KindOf::Structure)
                    || o.is_kind_of(KindOf::Infantry)
                    || o.is_kind_of(KindOf::Shrubbery)
                    || o.fire_spread.is_some())
            {
                continue;
            }
            if o.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8 {
                continue;
            }
            let speed = o.movement.velocity.xz();
            if rain > 0.1
                && o.road_chassis()
                && speed.length_squared() > 4.
                && !o.status.airborne_target
            {
                sources.push((o.id, p, Deposit::Water, rain * 0.025));
            }
            if ground.is_empty() {
                continue;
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
            let cell = ground.sample(p);
            if at.y > cell.height + 8. || at.y + 24. < cell.height - cell.water {
                continue;
            }
            let wet = cell.saturation();
            let electric = if cell.charge > 0.
                && (o.is_kind_of(KindOf::Vehicle) || o.is_kind_of(KindOf::Structure))
                && !super::host_emp_pulse::is_emp_hardened_name(&o.template_name)
            {
                cell.charge * o.body_material().conductance(wet)
            } else {
                0.
            };
            let chemical = cell.gas + cell.concentration();
            let heat = cell.heat * (1. - 0.55 * wet);
            let flood = if o.is_kind_of(KindOf::Boat) || o.is_kind_of(KindOf::Aircraft) {
                0.
            } else {
                cell.water
            };
            let force = cell.impulse + cell.current * (wet * 0.5);
            if electric > 0.025
                || chemical > 0.08
                || heat > 0.47
                || cell.fallout > 0.1
                || flood > 2.
                || force.length_squared() > 1.
                || (cell.rubble > 3. && force.length_squared() > 0.01)
            {
                hits.push((
                    o.id,
                    hot,
                    electric,
                    chemical,
                    heat,
                    cell.fallout,
                    flood,
                    force,
                    cell.rubble,
                ));
            }
        }
        for p in conductors {
            self.landscape.ground.conductor(p);
        }
        sources.sort_by_key(|s| s.0.0);
        for (_, p, source, amount) in sources {
            self.landscape.ground.deposit(p, source, amount);
        }
        hits.sort_by_key(|h| h.0.0);
        for (id, hot, electric, chemical, heat, fallout, flood, force, rubble) in hits {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            let structure = o.is_kind_of(KindOf::Structure);
            if !structure && !o.status.airborne_target && force.length_squared() > 1. {
                // A current applies sustained force, without rolling the attack
                // RNG or repeatedly arming the detonation stun timer.
                o.apply_physics_force(Vec3::new(force.x, 0., force.y) * 0.018, self.frame);
            }
            if !hot && heat > 0.65 && o.fire_spread.is_some() {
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
                (Radiation, (fallout - 0.1) * 1.4),
                (Water, (flood - 2.) * 0.65),
                (
                    Crush,
                    if structure {
                        0.
                    } else {
                        (rubble - 3.) * force.length() * 0.12
                    },
                ),
            ] {
                if amount <= 0.05 {
                    continue;
                }
                let context = super::object::DamageHitContext::new(None, None, kind);
                let result = self.apply_owned_damage_with_effects(
                    id,
                    amount.min(9.),
                    None,
                    kind,
                    super::host_usa_pilot::HostDeathType::from_host_damage_type(kind),
                    None,
                    &context,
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
