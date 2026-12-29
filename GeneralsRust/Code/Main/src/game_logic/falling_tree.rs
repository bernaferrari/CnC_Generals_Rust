//! Enhanced trunk contacts. Both tree representations emit the angular interval
//! swept this tick. A collision can start another fall, never a recursive tick.
use generals_game_domain::math::PortableMath as _;
use super::host_topple::{HostToppleState, TOPPLE_ANGULAR_LIMIT};
use super::{GameLogic, KindOf, Object, ObjectId, ScriptPresentationEffects};
use generals_sim::material::PhysicalProfile;
use glam::Vec3;

#[cfg(feature = "game_client")]
pub(super) fn terrain_profile(crown: f32) -> PhysicalProfile {
    use generals_sim::material::{Material, Mobility, SizeClass, Support, scenery_mass};
    let radius = (0.3 * crown).max(0.5);
    let size = SizeClass::from_radius(radius);
    let material = Material::Foliage;
    PhysicalProfile {
        material,
        size,
        mobility: Mobility::Fixed,
        support: Support::Terrain,
        mass: scenery_mass(material, size),
        radius,
        height: 2. * crown,
        heat: 0.,
        velocity: [0.; 3],
        moisture: 0.,
        integrity: 1.,
    }
}

#[cfg(feature = "game_client")]
fn swap(p: Vec3) -> Vec3 {
    Vec3::new(p.x, p.z, p.y)
}

use generals_sim::environment::landscape::hinge_speed;

pub(super) struct Sweep {
    source: Option<ObjectId>,
    body: PhysicalProfile,
    root: Vec3,
    direction: Vec3,
    angle: f32,
    step: f32,
    end: f32,
}

const LANDED: u32 = 1 << 31;
const BRACED: u32 = 1 << 30;

impl Sweep {
    pub(super) fn from_object(
        tree: &Object,
        surface: Option<&super::ground_surface::GroundSurface>,
        frame: u32,
    ) -> Option<Self> {
        let td = tree.display.collapse.topple_data.as_ref()?;
        let resting = td.options & BRACED != 0;
        if resting {
            // Stagger sleeping supports. A demolished house releases its trees.
            if (frame ^ tree.id.0) & 7 != 0 {
                return None;
            }
        } else if td.state != HostToppleState::Falling
            || td.options & LANDED != 0
            || td.angular_velocity <= 0.
        {
            return None;
        }
        let angle = td.angular_accumulation;
        let step = if resting {
            td.angular_acceleration.max(0.002)
        } else {
            td.angular_velocity
        };
        let direction = Vec3::new(td.dir_x, 0., td.dir_y);
        Some(Self {
            source: Some(tree.id),
            body: tree.physical_profile(surface, frame),
            root: tree.get_position(),
            direction,
            angle,
            step,
            end: angle + step,
        })
    }

    /// Restrict both damage and pose to the reachable part of this tick.
    /// Keep incoming angular speed for impact energy even on a short final arc.
    fn advance(mut self, world: &GameLogic, falls: &mut Vec<Self>) -> Option<f32> {
        let end = (self.angle + self.step).min(TOPPLE_ANGULAR_LIMIT);
        let stop = world.trunk_support(
            self.root,
            self.direction,
            self.body.height,
            self.trunk_radius(),
            end,
        );
        self.end = stop.unwrap_or(end);
        if self.end > self.angle + 1e-6 {
            falls.push(self);
        }
        stop
    }

    fn trunk_radius(&self) -> f32 {
        (self.body.radius * 0.25).clamp(0.08, 1.)
    }

    pub(super) fn advance_object(self, world: &mut GameLogic, falls: &mut Vec<Self>) {
        let Some(id) = self.source else { return };
        let end = self.angle + self.step;
        let speed = self.step;
        let stop = self.advance(world, falls);
        let Some(td) = world
            .objects
            .get_mut(&id)
            .and_then(|o| o.display.collapse.topple_data.as_mut())
        else {
            return;
        };
        if let Some(angle) = stop {
            td.angular_accumulation = angle;
            td.lean_radians = angle;
            td.angular_velocity = 0.;
            td.options |= BRACED;
            td.state = HostToppleState::Down;
        } else {
            td.options &= !BRACED;
            td.state = HostToppleState::Falling;
            td.angular_velocity = speed;
            if end >= TOPPLE_ANGULAR_LIMIT - 1e-6 {
                td.options |= LANDED;
            }
        }
    }

    /// Intersect the falling line with a vertical body. First contact requires
    /// both enough horizontal reach and descent below the body's top.
    fn contact(&self, at: Vec3, target: &PhysicalProfile) -> Option<(Vec3, f32)> {
        let delta = at - self.root;
        let along = delta.dot(self.direction);
        let length = self.body.height;
        if along <= 0. || along > length || length <= 0. {
            return None;
        }
        let width = target.contact_radius() + self.trunk_radius();
        let lateral = delta.cross(self.direction).y.abs();
        if lateral >= width {
            return None;
        }
        let top = delta.y + target.height;
        if top <= 0. {
            return None;
        }
        let height = (length * length - along * along).max(0.).sqrt().min(top);
        if height < delta.y {
            return None;
        }
        let entry = along.p_atan2(height).min(TOPPLE_ANGULAR_LIMIT);
        if entry <= self.angle || entry > self.end + 1e-6 {
            return None;
        }
        let arm = along.p_hypot(height);
        let speed = arm * self.step * generals_sim::time::LOGIC_HZ as f32;
        let centered = (1. - (lateral / width).powi(2)).sqrt();
        Some((
            self.root + self.direction * along + Vec3::Y * height,
            speed * centered,
        ))
    }

    fn impact(
        &self,
        world: &GameLogic,
        at: Vec3,
        target: &PhysicalProfile,
        id: Option<ObjectId>,
    ) -> Option<f32> {
        let (point, speed) = self.contact(at, target)?;
        if world.separated_by_floor(self.root, at)
            || !world.airflow_clear(self.root + Vec3::Y * 0.1, point, |other| {
                Some(other) != self.source && Some(other) != id
            })
        {
            return None;
        }
        let hit = self.body.strike(target, speed);
        if target.material == generals_sim::material::Material::Foliage {
            // The secondary fall loses energy at the hinge. A sapling
            // cannot knock over a mature tree simply by touching it.
            return hit.breaks.then(|| (speed * 0.012).clamp(0.16, 0.75));
        }
        Some(hit.struck_damage)
    }
}

/// Light that boils a hull: a little under half the core of the flash.
const VAPOUR_DOSE: f32 = 2.2;

impl GameLogic {
    /// The wave carries velocity. Compare its kinetic energy per unit
    /// of moving air against the same root strength as a direct hit.
    fn wind_load(wind: Vec3, body: &PhysicalProfile) -> f32 {
        // A taller canopy applies its force higher up the trunk. The
        // material profile already accounts for the increase in bulk.
        let leverage = (body.height / 10.).clamp(0.6, 4.);
        wind.length_squared() * leverage / (4. * body.resistance())
    }

    fn load_canopies(
        &mut self,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut ids = Vec::new();
        let mut flashed = Vec::new();
        let mut consumed = Vec::new();
        let mut dread = Vec::new();
        // Each crown sees the same building hulls during this pass. Walking
        // and sorting the whole partition per ray stalls a dense blast.
        let mut obstacles = self.build_structure_air_cache();
        let fronts = self.battle.environment.atmosphere.fronts();
        for (index, front) in fronts.iter().enumerate() {
            // Light arrives before the wave has gone anywhere. A hill or a
            // building between keeps a tree green until the wind gets there.
            if front.nuclear && front.age == 1 {
                self.flash_canopies(front, &obstacles, &mut flashed, &mut consumed, effects);
                dread.push((front.origin, front.reach()));
            }
            let radius = front.radius.min(front.reach());
            if radius <= 0. {
                continue;
            }
            #[cfg(feature = "game_client")]
            if let Some(terrain) = effects
                .terrain
                .as_deref_mut()
                .and_then(|t| t.simulation_trees())
            {
                use game_client::terrain::tree_buffer::CrownLoad;
                let branches = terrain.apply_crown_load(
                    swap(front.origin),
                    radius,
                    |location, crown, rigid| {
                        let at = swap(location) + Vec3::Y * crown;
                        // Overlapping buckets can visit a tree more than once.
                        // Only its first shell samples the combined field.
                        if !front.contains_distance_squared(at.distance_squared(front.origin))
                            || fronts[..index]
                                .iter()
                                .any(|f| f.contains_distance_squared(at.distance_squared(f.origin)))
                        {
                            return None;
                        }
                        let wind = self.pressure_at(at, None, Some(&obstacles)).with_y(0.);
                        if wind.length_squared() < 1. {
                            return None;
                        }
                        let direction = swap(wind).normalize();
                        // Flexible stems shed load as they bend. It takes twice
                        // the wind speed to flatten them at the same crown size.
                        let load = Self::wind_load(wind, &terrain_profile(crown))
                            * if rigid { 1. } else { 0.25 };
                        CrownLoad::from_pressure(direction, load)
                    },
                );
                self.battle.environment.landscape.transport.shed_branches(branches);
            }
            let pad = Vec3::splat(radius);
            self.partition_manager.visit_distinct_sweep_candidates(
                front.origin - pad,
                front.origin + pad,
                |raw| {
                    if self
                        .objects
                        .get(&ObjectId(raw))
                        .is_some_and(|o| o.is_kind_of(KindOf::Shrubbery) || o.presentation_ash() > 0.)
                    {
                        ids.push(ObjectId(raw));
                    }
                },
            );
        }
        for (id, dose, origin) in flashed {
            self.flash_tree(id, dose, origin, effects);
        }
        let consumed_objects = !consumed.is_empty();
        for (id, source, origin, whole) in consumed {
            self.vaporise(id, source, origin, whole, effects)?;
        }
        for (origin, reach) in dread {
            self.dread(origin, reach);
        }
        if consumed_objects && !ids.is_empty() {
            obstacles = self.build_structure_air_cache();
        }
        ids.sort_unstable_by_key(|id| id.0);
        ids.dedup();
        for id in ids {
            let Some(tree) = self.objects.get(&id) else {
                continue;
            };
            if tree.presentation_ash() > 0. && !tree.is_kind_of(KindOf::Shrubbery) {
                let wind = self.pressure_at(tree.get_position() + Vec3::Y * 5., Some(id), Some(&obstacles)).with_y(0.);
                if wind.length_squared() > 16. && let Some(ash) = self.objects.get_mut(&id).and_then(|o| o.display.collapse.topple_data.as_mut()) {
                    ash.apply_toppling_force(wind.x, wind.z, 1., 0);
                }
                continue;
            }
            if !tree.is_alive()
                || tree.status.destroyed
                || tree.transit.contained_by.is_some()
                || tree.is_kind_of(KindOf::Structure)
                || tree.is_kind_of(KindOf::Vehicle)
                || tree
                    .display.collapse.topple_data
                    .as_ref()
                    .is_some_and(|t| !t.is_able_to_be_toppled())
            {
                continue;
            }
            let root = tree.get_position();
            let body = tree.physical_profile(self.battle.environment.ground_surface.as_ref(), self.timing.frame);
            let at = root + Vec3::Y * (body.height * 0.5);
            let wind = self.pressure_at(at, Some(id), Some(&obstacles)).with_y(0.);
            if let Some(speed) = hinge_speed(Self::wind_load(wind, &body)) {
                self.topple_away_from_with_effects(id, root - wind, speed, effects)?;
            }
        }
        Ok(())
    }

    fn flash_canopies(
        &self,
        front: &generals_sim::environment::atmosphere::PressureFront,
        obstacles: &super::StructureAirCache,
        objects: &mut Vec<(ObjectId, f32, Vec3)>,
        consumed: &mut Vec<(ObjectId, ObjectId, Vec3, bool)>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        use generals_sim::environment::landscape::{SINGE_HEAT, thermal_dose};
        use glam::Vec3Swizzles;
        let reach = front.core * 0.62 / SINGE_HEAT.sqrt();
        // The fireball stands well clear of the ground it rises from.
        let source = front.origin + Vec3::Y * 30.;
        let rain = self.sky().rain;
        let terrain = crate::read_or_recover(self.services.world_services.terrain());
        let lit = |at: Vec3, own: Option<ObjectId>| {
            let dose = thermal_dose(front.core, at.distance(source));
            if dose < SINGE_HEAT
                || !obstacles.airflow_clear(&self.partition_manager, source, at, |id| Some(id) != own && id.0 != front.owner)
                || self.transmission_over_ground(terrain.geometry(), source, at, 0.) < 0.45
            {
                return (0., 0.);
            }
            (dose, rain.max(self.battle.environment.landscape.ground.sample(at.xz()).saturation()))
        };
        #[cfg(feature = "game_client")]
        if let Some(trees) = effects.terrain.as_deref_mut().and_then(|t| t.simulation_trees()) {
            trees.flash_foliage(swap(front.origin), reach, |crown| lit(swap(crown), None));
        }
        #[cfg(not(feature = "game_client"))]
        let _ = effects;
        let pad = Vec3::splat(reach);
        self.partition_manager.visit_distinct_sweep_candidates(front.origin - pad, front.origin + pad, |raw| {
            let id = ObjectId(raw);
            // Steel boils where the light is strong enough. Whatever stood
            // behind a hill or a building is left for the wave.
            if let Some(body) = self.objects.get(&id).filter(|o| o.vaporises()) {
                let dose = lit(body.get_position() + Vec3::Y * 3., Some(id)).0;
                let whole = dose >= VAPOUR_DOSE;
                // Flesh needs less than steel. Further out it is ash before
                // the man has moved, and stands until the wave arrives.
                if whole || dose >= 1. && body.is_alive() && body.is_kind_of(KindOf::Infantry) {
                    consumed.push((id, ObjectId(front.owner), front.origin, whole));
                    return;
                }
            }
            let Some(tree) = self.objects.get(&id).filter(|o| {
                o.is_kind_of(KindOf::Shrubbery) && o.is_alive() && !o.is_kind_of(KindOf::Structure)
            }) else { return };
            let height = tree.physical_profile(self.battle.environment.ground_surface.as_ref(), self.timing.frame).height;
            let (dose, wet) = lit(tree.get_position() + Vec3::Y * (0.5 * height), Some(id));
            if dose > 0. {
                objects.push((id, dose * (1. - 0.6 * wet), front.origin));
            }
        });
    }

    /// Nothing inside the fireball leaves a wreck. It goes while the flash
    /// still hides it; only glowing slag stays where it stood.
    fn vaporise(
        &mut self, id: ObjectId, source: ObjectId, origin: Vec3, whole: bool, effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use generals_sim::environment::landscape::Deposit;
        use glam::Vec3Swizzles;
        let Some(body) = self.objects.get(&id) else { return Ok(()) };
        let (at, alive, life, metal) = (body.get_position(), body.is_alive(), body.active_body_ledger.health.maximum,
            !body.is_kind_of(KindOf::Infantry));
        if alive {
            let team = self.objects.get(&source).map(|o| o.team);
            let destroyed = self.apply_owned_damage_with_effects(
                id, life * 40., Some(source), super::combat::DamageType::Explosive,
                if whole { super::host_usa_pilot::HostDeathType::Exploded } else { super::host_usa_pilot::HostDeathType::Burned }, None,
                &super::object::DamageHitContext::combined_blast(origin), effects,
            )?.is_some_and(|r| r.destroyed);
            if !destroyed { return Ok(()); }
            self.mark_object_for_destruction_with_effects(id, team, effects)?;
        }
        if let Some(body) = self.objects.get_mut(&id) {
            body.motion.loose = None;
            if !whole {
                body.stand_as_ash(at - origin);
                return Ok(());
            }
            body.retire_death_shell();
        }
        if metal {
            self.battle.environment.landscape.ground.conductor(at.xz());
            self.battle.environment.landscape.ground.deposit(at.xz(), Deposit::Heat, 1.6);
            self.battle.environment.landscape.ground.deposit(at.xz(), Deposit::Embers, 1.2);
        }
        Ok(())
    }

    fn flash_tree(
        &mut self, id: ObjectId, dose: f32, origin: Vec3, effects: &mut ScriptPresentationEffects<'_>,
    ) {
        use generals_sim::environment::landscape::{IGNITION_HEAT, ash_after};
        let Some(tree) = self.objects.get_mut(&id) else { return };
        tree.ensure_topple_data();
        if dose >= 1. {
            let away = tree.get_position() - origin;
            if let Some(td) = tree.display.collapse.topple_data.as_mut().filter(|t| t.is_able_to_be_toppled() && t.ash == 0.) {
                td.ash = ash_after(dose);
                (td.dir_x, td.dir_y) = glam::Vec2::new(away.x, away.z).normalize_or(glam::Vec2::X).into();
                return;
            }
        }
        if dose > 0.45 {
            tree.model_condition_bits |= 1u128 << generals_sim::special_power_strikes::MC_BIT_BURNED;
        }
        if 2.2 * dose > IGNITION_HEAT && tree.condition.damage.fire_spread.is_some() {
            self.ignite_object_fire_spread(id, effects);
        }
    }

    pub(crate) fn burning_crowns(&self) -> impl ExactSizeIterator<Item = generals_sim::environment::landscape::AttachedFire> + '_ {
        self.battle.environment.surface_work.burning_crowns.iter().map(|&(_, fire)| fire)
    }

    /// Heat is exchanged every third tick. The hinge moves every tick.
    /// Follow only the trees that actually released fuel on the last exchange.
    #[cfg(feature = "game_client")]
    fn follow_burning_crowns(&mut self, trees: &game_client::terrain::TreeStand) {
        self.battle.environment.surface_work.burning_crowns.retain_mut(|(index, fire)| {
            let Some((center, axis)) = trees.crown_fire_pose(*index) else { return false; };
            fire.at = swap(center);
            fire.axis = swap(axis);
            true
        });
    }

    #[cfg(feature = "game_client")]
    fn heat_canopies(&mut self, trees: &mut game_client::terrain::TreeStand) {
        use generals_sim::environment::landscape::{AttachedFire, Deposit, SPAN, heat_foliage};
        use glam::Vec3Swizzles;
        let mut fires = std::mem::take(&mut self.battle.environment.surface_work.burning_crowns);
        fires.clear();
        let rain = self.sky().rain;
        let ground = &self.battle.environment.landscape.ground;
        let air = self.battle.environment.atmosphere.parcels();
        let sources = ground
            .iter()
            .filter(|(_, c)| c.heat > 0.03 || c.embers > 0.05)
            .map(|(p, _)| (p, SPAN * 0.71))
            .chain(
                air.iter()
                    .filter(|p| p.heat > 0.03)
                    .map(|p| (p.center.xz(), p.radius)),
            );
        trees.exchange_foliage_heat(sources, |index, root, crown, radius, foliage| {
            let root = swap(root);
            let crown = swap(crown);
            let (incident, wet, incoming) = self.foliage_exposure(root, crown, rain);
            let before = foliage.charred;
            let consumed = heat_foliage(foliage, incident, wet);
            if foliage.charred > before {
                // Opposing sources cancel. Old scorch stays put as the plume moves.
                foliage.scorch_from = incoming.lerp(foliage.scorch_from, before / foliage.charred);
            }
            if consumed > 0. {
                let size = (radius * 0.55).clamp(2., 13.);
                fires.push((index, AttachedFire {
                    at: crown,
                    axis: crown - root,
                    radius: size,
                    intensity: consumed * 7.,
                }));
            }
        });
        // Publish after sampling so map order cannot start a second fire
        // in the same step. The surface solver transports heat and embers.
        for (index, fire) in &mut fires {
            if let Some((center, axis)) = trees.crown_fire_pose(*index) {
                fire.at = swap(center);
                fire.axis = swap(axis);
            }
            let amount = fire.intensity * (fire.radius / 9.).min(1.4);
            self.battle.environment.landscape.ground.burn(fire.at.xz(), amount);
            self.battle.environment.landscape
                .ground
                .deposit(fire.at.xz(), Deposit::Embers, amount * 0.48);
            // The heat transfer above already includes the fuel consumed.
            // Only the visible flame footprint contracts with the leaves.
            let damage = trees.trees()[*index].foliage.charred;
            fire.radius *= 1. - 0.56 * generals_sim::environment::landscape::foliage_loss(damage);
        }
        self.battle.environment.surface_work.burning_crowns = fires;
    }

    pub(super) fn resolve_tree_falls(
        &mut self,
        mut falls: Vec<Sweep>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if !self.battle.environment.atmosphere.fronts().is_empty() {
            self.load_canopies(effects)?;
        }
        #[cfg(feature = "game_client")]
        if let Some(terrain) = effects
            .terrain
            .as_deref_mut()
            .and_then(|t| t.simulation_trees())
        {
            if self.timing.frame.is_multiple_of(3) {
                self.heat_canopies(terrain);
            }
            terrain.step_motion(self.timing.frame, |tree| {
                    Sweep {
                        source: None,
                        root: swap(tree.location),
                        body: terrain_profile(tree.bounds.radius),
                        direction: swap(tree.topple_direction).with_y(0.).normalize_or_zero(),
                        angle: tree.angular_accumulation,
                        step: tree.angular_velocity,
                        end: tree.angular_accumulation + tree.angular_velocity,
                    }
                    .advance(self, &mut falls)
                });
            self.follow_burning_crowns(terrain);
            // What was a tree hangs in the air for a moment as fine dust.
            for (at, away, crown) in terrain.scattered.drain(..) {
                self.battle.environment.atmosphere.emit(generals_sim::environment::atmosphere::Parcel {
                    center: swap(at),
                    velocity: Vec3::new(away.x, 0.15, away.y) * 26.,
                    radius: (crown * 0.8).clamp(3., 11.),
                    heat: 0.,
                    vapor: 0.,
                    smoke: 0.34,
                    ceiling: None,
                });
            }
        }
        let mut ids = Vec::new();
        for fall in falls {
            // The descending outer crown meets the waterline once. A braced
            // tree above a bridge cannot disturb the water underneath.
            let arm = fall.body.height * 0.8;
            let crown = fall.root + fall.direction * (arm * fall.end.p_sin());
            let above = crown + Vec3::Y * (arm * fall.angle.p_cos());
            let below = crown.y + arm * fall.end.p_cos() - fall.trunk_radius();
            let terrain = crate::read_or_recover(self.services.world_services.terrain());
            let wet = terrain.regions().water_height_at_location(crown.x, crown.z);
            let xy = glam::Vec2::new(crown.x, crown.z);
            let pool = self.battle.environment.landscape.ground.sample(xy);
            let level = if pool.water > 0.2 {
                Some(pool.height)
            } else {
                wet
            };
            if let Some(y) = level
                && above.y - fall.trunk_radius() > y
                && below <= y
                && fall.step > 0.01
            {
                let speed = arm * fall.step * generals_sim::time::LOGIC_HZ as f32;
                let energy = (speed * fall.trunk_radius() * 0.016).clamp(0., 1.);
                let radius = fall.body.radius.max(2.);
                let at = crown.with_y(y);
                if let Some(spray) = self.water_pickup(
                    &terrain,
                    above,
                    super::atmosphere::Pickup::Impact {
                        radius: radius.max(above.y - y),
                        energy,
                    },
                ) {
                    spray.release(&mut self.battle.environment.atmosphere, &mut self.battle.environment.landscape.ground);
                    self.battle.environment.landscape.transport.displace(at, radius, energy);
                }
            }
            drop(terrain);
            let tip = fall.root + fall.direction * (fall.body.height * fall.end.p_sin());
            let pad = Vec3::splat(self.partition_manager.sweep_cell_margin().max(7.));
            ids.clear();
            self.partition_manager.visit_sweep_candidates(
                fall.root.min(tip) - pad,
                fall.root.max(tip) + pad,
                |raw| ids.push(ObjectId(raw)),
            );
            ids.sort_unstable_by_key(|id| id.0);
            ids.dedup();
            for &id in &ids {
                let Some(target) = self.objects.get(&id) else {
                    continue;
                };
                if Some(id) == fall.source
                    || !target.is_alive()
                    || target.status.destroyed
                    || target.transit.contained_by.is_some()
                    || target.is_physics_held()
                {
                    continue;
                }
                let tree = target.is_kind_of(KindOf::Shrubbery);
                if tree {
                    if target
                        .display.collapse.topple_data
                        .as_ref()
                        .is_some_and(|t| !t.is_able_to_be_toppled())
                    {
                        continue;
                    }
                } else if !target.is_kind_of(KindOf::Infantry)
                    && !target.is_kind_of(KindOf::Vehicle)
                {
                    continue;
                }
                let body = target.physical_profile(self.battle.environment.ground_surface.as_ref(), self.timing.frame);
                let Some(force) = fall.impact(self, target.get_position(), &body, Some(id)) else {
                    continue;
                };
                if tree {
                    self.topple_away_from_with_effects(id, fall.root, force, effects)?;
                } else {
                    let damage = force * target.active_body_ledger.max_health.max(target.active_body_ledger.health.maximum);
                    if damage > 0. {
                        self.apply_crushing_impact(fall.source, id, damage, effects)?;
                    }
                }
            }
            #[cfg(feature = "game_client")]
            if let Some(terrain) = effects
                .terrain
                .as_deref_mut()
                .and_then(|t| t.simulation_trees())
            {
                let branches = terrain.apply_radial_load(
                    swap(fall.root),
                    fall.body.height * fall.end.p_sin() + 1.,
                    |location, crown| {
                        fall.impact(self, swap(location), &terrain_profile(crown), None)
                    },
                );
                self.battle.environment.landscape.transport.shed_branches(branches);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::physical_consequences::tests::{CENTER, health, spawn, world};
    use generals_sim::world_rules::MotionRules;

    #[test]
    #[cfg(feature = "game_client")]
    fn a_falling_crown_transfers_momentum_only_as_it_enters_the_river() {
        let mut w = world(MotionRules::Enhanced);
        crate::game_logic::atmosphere::river(&mut w);
        let sweep = |angle: f32, end: f32| Sweep {
            source: None,
            root: Vec3::new(100., 20., 100.),
            body: terrain_profile(8.),
            direction: Vec3::X,
            angle,
            step: end - angle,
            end,
        };
        for (from, to, wet) in [(1.1, 1.4, false), (1.4, 1.56, true)] {
            w.resolve_tree_falls(vec![sweep(from, to)], &mut Default::default()).unwrap();
            assert_eq!(w.battle.environment.atmosphere.parcels().iter().any(|p| p.visible_vapor()), wet);
            assert_eq!(w.battle.environment.landscape.transport.patches().iter().any(|p| {
                p.load == generals_sim::environment::transport::Load::Crest
            }), wet);
        }
    }

    #[test]
    fn falling_trunk_hits_in_its_arc_and_passes_momentum_to_the_next_tree() {
        for rules in [MotionRules::Enhanced, MotionRules::Classic] {
            let mut w = world(rules);
            let first = spawn(&mut w, "Tree", Vec3::ZERO);
            let second = spawn(&mut w, "Tree", Vec3::X * 8.);
            let hit = spawn(&mut w, "Rifleman", Vec3::X * 6.);
            let beyond = spawn(&mut w, "Rifleman", Vec3::X * 15.);
            let missed = spawn(&mut w, "Rifleman", Vec3::new(6., 0., 4.));
            let behind = spawn(&mut w, "Rifleman", Vec3::NEG_X * 5.);
            w.update_owned_partition_with_effects(&mut Default::default())
                .unwrap();
            w.topple_away_from_with_effects(first, CENTER - Vec3::X, 0.8, &mut Default::default())
                .unwrap();
            let mut second_started = false;
            for _ in 0..60 {
                w.timing.frame += 1;
                w.update_ai(&[first, second], 1. / 30.).unwrap();
                if !second_started
                    && let Some(td) = w.objects.get(&second).and_then(|o| o.display.collapse.topple_data.as_ref())
                    && td.state == HostToppleState::Falling
                {
                    assert_eq!(td.angular_accumulation, 0.);
                    assert_eq!(health(&w, beyond), 100.);
                    second_started = true;
                }
            }
            assert_eq!(second_started, rules.enhanced());
            assert_eq!(health(&w, hit) < 100., rules.enhanced());
            assert_eq!(health(&w, beyond) < 100., rules.enhanced());
            assert_eq!(health(&w, missed), 100.);
            assert_eq!(health(&w, behind), 100.);
        }
    }

    #[test]
    fn solid_cover_blocks_the_trunk_and_a_bounce_cannot_repeat_damage() {
        let mut w = world(MotionRules::Enhanced);
        let first = spawn(&mut w, "Tree", Vec3::ZERO);
        let tank = spawn(&mut w, "Tank", Vec3::X * 4.);
        let house = spawn(&mut w, "Shelter", Vec3::X * 6.);
        let hidden = spawn(&mut w, "Rifleman", Vec3::X * 9.);
        w.update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        w.topple_away_from_with_effects(first, CENTER - Vec3::X, 1., &mut Default::default())
            .unwrap();
        let mut hits = 0;
        for _ in 0..90 {
            let before = health(&w, tank);
            w.timing.frame += 1;
            w.update_ai(&[first], 1. / 30.).unwrap();
            hits += usize::from(health(&w, tank) < before);
        }
        assert_eq!(health(&w, hidden), 100.);
        assert_eq!(hits, 0, "trunk caught above the tank");
        let lean = w.objects[&first].presentation_topple_lean_radians();
        assert!((0.35..0.65).contains(&lean), "lean = {lean}");
        w.objects.get_mut(&house).unwrap().status.destroyed = true;
        for _ in 0..90 {
            let before = health(&w, tank);
            w.timing.frame += 1;
            w.update_ai(&[first], 1. / 30.).unwrap();
            hits += usize::from(health(&w, tank) < before);
        }
        assert!(w.objects[&first].presentation_topple_lean_radians() > 1.4);
        assert!(health(&w, hidden) < 100.);
        assert_eq!(hits, 1);
    }

    #[test]
    fn a_hot_plume_also_reaches_authored_shrubbery_without_a_ground_hit() {
        use generals_sim::environment::atmosphere::Parcel;
        let mut w = GameLogic::new();
        w.rules.motion_rules = MotionRules::Enhanced;
        let ini = crate::game_logic::host_fire_spread::fire_fixture_ini(&["Birch"], &[])
            .replace("Object Birch", "Object Birch\n KindOf = IMMOBILE SHRUBBERY");
        w.admit_object_ini_sources([("birch.ini".into(), ini)]).unwrap();
        let close = spawn(&mut w, "Birch", Vec3::X * 2.);
        let edge = spawn(&mut w, "Birch", Vec3::X * 16.);
        w.battle.environment.atmosphere.emit(Parcel {
            smoke: 0.,
            center: CENTER + Vec3::Y * 2.,
            heat: 2.,
            vapor: 0.,
            velocity: Vec3::ZERO,
            radius: 21.,
            ceiling: None,
        });
        w.timing.frame = 6;
        w.exchange_with_bodies(&mut Default::default()).unwrap();
        assert!(w.objects[&close].condition.damage.fire_spread.as_ref().unwrap().is_aflame());
        let singed = &w.objects[&edge];
        assert!(!singed.condition.damage.fire_spread.as_ref().unwrap().is_aflame());
        assert_ne!(
            singed.model_condition_bits & (1u128 << generals_sim::special_power_strikes::MC_BIT_BURNED),
            0
        );
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn foliage_samples_heat_after_cover_and_follows_the_fallen_crown() {
        use game_client::terrain::{TreeModuleData, TreeRegion2D, TreeSphere, W3DTreeBuffer};
        use generals_sim::environment::atmosphere::Parcel;
        use glam::Vec3Swizzles;
        let mut w = world(MotionRules::Enhanced);
        spawn(&mut w, "Shelter", -Vec3::X * 5.);
        w.update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        let mut trees = W3DTreeBuffer::new();
        trees.set_bounds(TreeRegion2D::new(glam::Vec2::ZERO, glam::Vec2::splat(500.)));
        for (index, x) in [2., 16., -10., 32.].into_iter().enumerate() {
            trees
                .add_tree(
                    100 + index as u32,
                    swap(CENTER + Vec3::X * x),
                    1.,
                    0.,
                    0.,
                    TreeModuleData {
                        model_name: "Fir".into(),
                        texture_name: "FirT".into(),
                        do_topple: true,
                        ..Default::default()
                    },
                    TreeSphere {
                        center: Vec3::ZERO,
                        radius: 8.,
                    },
                )
                .unwrap();
        }
        w.battle.environment.atmosphere.emit(Parcel {
            smoke: 0.,
            center: CENTER + Vec3::Y * 2.,
            heat: 2.,
            vapor: 0.,
            velocity: Vec3::ZERO,
            radius: 21.,
            ceiling: None,
        });
        w.timing.frame = 3;
        w.heat_canopies(&mut trees.stand);
        let exposed = trees.trees()[0].foliage;
        assert!(exposed.burning && exposed.charred > 0.);
        assert!(exposed.scorch_from.x < -0.95);
        assert!(w.burning_crowns().next().unwrap().at.x < CENTER.x + 2.);
        let singed = trees.trees()[1].foliage;
        assert!(!singed.burning && singed.charred > 0. && singed.charred < exposed.charred);
        assert_eq!(trees.trees()[2].foliage, Default::default(), "shelter");
        assert_eq!(trees.trees()[3].foliage, Default::default(), "beyond plume");
        assert_eq!(w.burning_crowns().len(), 1);
        let start = w.burning_crowns().next().unwrap().at;
        assert!(w.battle.environment.landscape.ground.sample(start.xz()).embers > 0.);
        assert!(trees.stand.apply_toppling_force(100, Vec3::X, 1., 0));
        let initial = w.burning_crowns().next().unwrap();
        for tick in 4..=35 {
            trees.stand.step_motion(tick, |_| None);
            w.follow_burning_crowns(&trees.stand);
            let fire = w.burning_crowns().next().unwrap();
            assert_eq!(fire.radius, initial.radius, "motion alone cannot consume leaves");
            assert_eq!(fire.intensity, initial.intensity);
            if tick == 4 {
                assert!(fire.at.x > start.x, "follow the hinge between heat exchanges");
            }
            assert!((fire.at - fire.axis).distance(initial.at - initial.axis) < 0.001);
        }
        w.battle.environment.atmosphere = Default::default();
        w.heat_canopies(&mut trees.stand);
        let landed = w.burning_crowns().next().unwrap().at;
        assert!(landed.x > start.x + 6. && landed.y < start.y - 5.);
        let records = trees.save_records();
        trees.load_records(&records);
        assert_eq!(trees.trees()[0].foliage, records[0].foliage);
        w.battle.environment.landscape.ground.wet(landed.xz(), 2.);
        w.heat_canopies(&mut trees.stand);
        assert!(!trees.trees()[0].foliage.burning);
        assert_eq!(trees.trees()[0].foliage.charred, records[0].foliage.charred);
        assert_eq!(w.burning_crowns().len(), 0);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn travelling_pressure_loads_both_kinds_of_tree_at_the_crown() {
        use game_client::terrain::{TreeModuleData, TreeRegion2D, TreeSphere, W3DToppleState};
        let mut w = world(MotionRules::Enhanced);
        let open = spawn(&mut w, "Tree", Vec3::Z * 32.);
        spawn(&mut w, "Shelter", -Vec3::X * 16.);
        w.update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        let mut visual = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
        let trees = visual.tree_buffer_mut();
        trees.set_bounds(TreeRegion2D::new(glam::Vec2::ZERO, glam::Vec2::splat(500.)));
        for (i, x) in [32., -32., 120.].into_iter().enumerate() {
            trees
                .add_tree(
                    i as u32 + 100,
                    swap(CENTER) + Vec3::X * x,
                    1.,
                    0.,
                    0.,
                    TreeModuleData {
                        model_name: "Pine".into(),
                        texture_name: "PineT".into(),
                        do_topple: true,
                        ..Default::default()
                    },
                    TreeSphere {
                        center: Vec3::ZERO,
                        radius: 5.,
                    },
                )
                .unwrap();
        }
        w.battle.environment.atmosphere.release_pressure(CENTER, 0, 28., 32., false);
        let mut peak_bend = 0.0_f32;
        let mut saw_outward_motion = false;
        for tick in 1..=7 {
            w.timing.frame = tick;
            w.advance_atmosphere(tick, 0.);
            w.resolve_tree_falls(
                vec![],
                &mut ScriptPresentationEffects {
                    terrain: Some(&mut visual),
                    ..Default::default()
                },
            )
            .unwrap();
            let trees = visual.tree_buffer_mut().trees();
            if tick < 3 {
                assert_eq!(trees[0].topple_state, W3DToppleState::Upright);
            }
            // No draws occur here. The sheltered pine bends away from the
            // front and starts to recover while the exposed one keeps falling.
            saw_outward_motion |= trees[1].bend.x < 0.;
            peak_bend = peak_bend.max(trees[1].bend.length());
            assert_eq!(trees[1].topple_state, W3DToppleState::Upright);
            assert_eq!(trees[2].topple_state, W3DToppleState::Upright);
        }
        let trees = visual.tree_buffer_mut().trees();
        assert_eq!(trees[0].topple_state, W3DToppleState::Falling);
        assert!(trees[0].topple_direction.x > 0.99);
        assert!(saw_outward_motion && peak_bend > 0.);
        assert!(trees[1].bend_rate.x > 0. || trees[1].bend.length() < 0.36, "it stays rooted");
        assert_eq!(trees[2].bend, glam::Vec2::ZERO);
        assert!(
            w.objects[&open]
                .display.collapse.topple_data
                .as_ref()
                .is_some_and(|t| t.dir_y > 0.99)
        );
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn a_nuclear_flash_ashes_what_it_sees_and_the_wave_carries_it_off() {
        use game_client::terrain::{TreeModuleData, TreeRegion2D, TreeSphere, W3DToppleState};
        let mut w = world(MotionRules::Enhanced);
        spawn(&mut w, "Shelter", -Vec3::X * 50.);
        let object = spawn(&mut w, "Tree", Vec3::Z * 90.);
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        let mut visual = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
        let trees = visual.tree_buffer_mut();
        trees.set_bounds(TreeRegion2D::new(glam::Vec2::ZERO, glam::Vec2::splat(500.)));
        for (i, x) in [90., -56., 170.].into_iter().enumerate() {
            trees.add_tree(
                i as u32 + 300, swap(CENTER + Vec3::X * x), 1., 0., 0.,
                TreeModuleData {
                    model_name: "Pine".into(), texture_name: "PineT".into(), do_topple: true, ..Default::default()
                },
                TreeSphere { center: Vec3::ZERO, radius: 1.5 },
            ).unwrap();
        }
        w.battle.environment.atmosphere.release_pressure(CENTER, 0, 210., 55., true);
        let mut gone = 0;
        for tick in 1..=90 {
            w.timing.frame = tick;
            w.advance_atmosphere(tick, 0.);
            w.update_ai(&[object], 1. / 30.).unwrap();
            w.resolve_tree_falls(
                vec![],
                &mut ScriptPresentationEffects { terrain: Some(&mut visual), ..Default::default() },
            ).unwrap();
            let trees = visual.tree_buffer_mut().trees();
            if tick == 1 {
                assert!(trees[0].foliage.ash > 0. && trees[0].foliage.charred == 1., "at once");
                assert_eq!(trees[1].foliage, Default::default(), "in the shadow of a wall");
                assert!(trees[2].foliage.burning && trees[2].foliage.ash == 0., "out of reach");
                assert!(w.objects[&object].presentation_ash() > 0.);
            }
            if gone == 0 && trees[0].foliage.ash >= 1. {
                gone = tick;
                assert!(trees[0].foliage.scorch_from.x < -0.9, "it blows away from the blast");
            }
        }
        assert!((15..60).contains(&gone), "blown apart at {gone}");
        assert_eq!(visual.tree_buffer_mut().trees()[0].topple_state, W3DToppleState::Upright);
        assert_eq!(w.objects[&object].presentation_ash(), 1.);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn low_brush_recovers_from_wind_but_is_ash_under_the_neutron_front() {
        use game_client::terrain::{TreeModuleData, TreeRegion2D, TreeSphere, W3DToppleState};
        let mut w = world(MotionRules::Enhanced);
        let mut visual = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
        let trees = visual.tree_buffer_mut();
        trees.set_bounds(TreeRegion2D::new(glam::Vec2::ZERO, glam::Vec2::splat(500.)));
        trees
            .add_tree(
                200,
                swap(CENTER + Vec3::X * 32.),
                1.,
                0.,
                0.,
                TreeModuleData {
                    model_name: "Brush".into(),
                    texture_name: "BrushT".into(),
                    do_topple: false,
                    ..Default::default()
                },
                TreeSphere {
                    center: Vec3::ZERO,
                    radius: 3.,
                },
            )
            .unwrap();
        w.battle.environment.atmosphere.release_pressure(CENTER, 0, 28., 12., false);
        let mut bent = false;
        for tick in 1..=200 {
            w.timing.frame = tick;
            if tick == 140 {
                let brush = &visual.tree_buffer_mut().trees()[0];
                assert!(bent);
                assert_eq!(brush.topple_state, W3DToppleState::Upright);
                assert_eq!(brush.bend, glam::Vec2::ZERO);
                w.battle.environment.atmosphere.release_pressure(CENTER, 0, 210., 55., true);
            }
            w.advance_atmosphere(tick, 0.);
            w.resolve_tree_falls(
                vec![],
                &mut ScriptPresentationEffects {
                    terrain: Some(&mut visual),
                    ..Default::default()
                },
            )
            .unwrap();
            bent |= visual.tree_buffer_mut().trees()[0].bend != glam::Vec2::ZERO;
        }
        let brush = &visual.tree_buffer_mut().trees()[0];
        assert_eq!(brush.topple_state, W3DToppleState::Upright);
        assert!(brush.foliage.ash >= 1. && brush.foliage.scorch_from.x < -0.99);
    }

    #[test]
    fn simultaneous_fronts_cancel_before_the_trunk_yields() {
        let mut w = world(MotionRules::Enhanced);
        let id = spawn(&mut w, "Tree", Vec3::ZERO);
        w.update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        for x in [-32., 32.] {
            w.battle.environment.atmosphere
                .release_pressure(CENTER + Vec3::X * x, 0, 28., 55., false);
        }
        for tick in 1..=7 {
            w.timing.frame = tick;
            w.advance_atmosphere(tick, 0.);
            w.resolve_tree_falls(vec![], &mut Default::default())
                .unwrap();
            assert!(
                w.objects[&id]
                    .display.collapse.topple_data
                    .as_ref()
                    .is_none_or(|t| t.is_able_to_be_toppled())
            );
        }
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn optimized_fall_hits_gameplay_and_terrain_without_rendering() {
        use game_client::terrain::{TreeModuleData, TreeRegion2D, TreeSphere, W3DToppleState};
        let mut w = world(MotionRules::Enhanced);
        let target = spawn(&mut w, "Rifleman", Vec3::Z * 7.);
        let house = spawn(&mut w, "Shelter", Vec3::Z * 10.);
        w.update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        let expected = w
            .trunk_support(CENTER, Vec3::Z, 10., 0.375, TOPPLE_ANGULAR_LIMIT)
            .unwrap_or_else(|| panic!("unreachable shelter {:?}", w.air_obstacle(house)));
        assert!((expected - (3.625_f32 / 10.).p_asin()).abs() < 1e-5);
        let mut visual = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
        let trees = visual.tree_buffer_mut();
        trees.set_bounds(TreeRegion2D::new(glam::Vec2::ZERO, glam::Vec2::splat(500.)));
        for (id, offset) in [(1, 0.), (2, 8.)] {
            trees
                .add_tree(
                    id,
                    swap(CENTER) + Vec3::Y * offset,
                    1.,
                    0.,
                    0.,
                    TreeModuleData {
                        model_name: "Pine".into(),
                        texture_name: "PineT".into(),
                        do_topple: true,
                        ..Default::default()
                    },
                    TreeSphere {
                        center: Vec3::ZERO,
                        radius: 5.,
                    },
                )
                .unwrap();
        }
        assert!(trees.stand.apply_toppling_force(1, Vec3::Y, 0.8, 0));
        for tick in 0..100 {
            if tick == 30 {
                let pine = &visual.tree_buffer_mut().trees()[0];
                assert!(
                    (pine.angular_accumulation - expected).abs() < 1e-5,
                    "sweep expected {expected}, got {} at {:?}",
                    pine.angular_accumulation,
                    pine.location
                );
                assert_eq!(pine.angular_velocity, 0.);
                assert!((pine.matrix.z_axis.y - pine.angular_accumulation.p_sin()).abs() < 1e-5);
                assert_eq!(health(&w, target), 100.);
                w.objects.get_mut(&house).unwrap().status.destroyed = true;
            }
            w.timing.frame += 1;
            w.update_ai_with_effects(
                &[],
                1. / 30.,
                &mut ScriptPresentationEffects {
                    terrain: Some(&mut visual),
                    ..Default::default()
                },
            )
            .unwrap();
        }
        assert!(health(&w, target) < 100.);
        assert_eq!(
            visual.tree_buffer_mut().trees()[1].topple_state,
            W3DToppleState::Down
        );
    }
}
