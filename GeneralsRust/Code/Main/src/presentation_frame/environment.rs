//! Presentation owner of the shared environment memory.
//!
//! Each presented frame feeds the authoritative world facts it already froze
//! (burning bodies, low rotors, moving hulls, wading, fire and blast light)
//! into one `EnvironmentField`. Consumers then ask the same field instead of
//! keeping private state: a wet beach throws clumped soil rather than fine
//! sand, a scorched patch keeps a dark mark, a rotor over the surf wets the
//! shore it later dries. The simulation never reads this owner; see the
//! interface notes in `game_logic::ground_surface` for which store an
//! Enhanced system should read.
use super::{PresentationFrame, RenderableObject};
#[cfg(feature = "game_client")]
use crate::game_logic::KindOf;
use generals_sim::environment::EnvironmentField;
#[cfg(test)]
use generals_sim::environment::unified_field::FieldSample;
use generals_sim::environment::unified_field::{UnifiedWorldField, WorldImpulse};
#[cfg(feature = "game_client")]
use generals_sim::environment::{Receiver, SurfaceEffect, blast};

#[cfg(feature = "game_client")]
fn fx_receiver(world: &crate::game_logic::GameLogic, [x, z, y]: [f32; 3]) -> Receiver {
    super::surface_contact::SurfaceContact::at(world, glam::Vec3::new(x, y, z), 0.)
        .map_or(Receiver::Terrain, |c| Receiver::from_layer(c.layer))
}
use generals_sim::material::Material;
use glam::Vec2;

/// Seconds of simulated time observed per logic frame.
const FRAME_SECONDS: f32 = generals_sim::time::LOGIC_FRAME_TIMESTEP;
/// Ambient breeze scale: the script breeze is a lean in -1..1.
const BREEZE_SPEED: f32 = 12.;

/// Per-publication surface facts shared by terrain and particle draws.
/// No entity lookup, terrain lock or weather query is needed to replay them.
#[cfg(feature = "game_client")]
#[derive(Default)]
pub(crate) struct SurfaceDrawInputs {
    pub(crate) shelters: crate::game_logic::game_logic::VisibleShelterHulls,
    pub(crate) wings: Vec<generals_sim::airflow::WingWake>,
    pub(crate) decks: Vec<[glam::Vec3; 4]>,
    pub(crate) spray: Vec<game_client::effects::particle_renderer::SlideSpray>,
    pub(crate) rain: Option<f32>,
    /// Visible strategic impacts and the last frame of their legacy emitters.
    pub(crate) replaced_clouds: Vec<(glam::Vec3, u32)>,
}

#[cfg(feature = "game_client")]
impl SurfaceDrawInputs {
    fn observe_clouds(&mut self, tick: u32, bursts: &[game_client::effects::particle_renderer::NuclearBurst]) {
        // Retail NukeFlare emits for 50 ticks and lives another 700. A
        // finished 105-tick damage field must never uncover those sprites.
        self.replaced_clouds.retain(|&(_, end)| tick <= end);
        for b in bursts {
            let end = tick.saturating_sub(b.elapsed_ticks).saturating_add(750);
            if let Some((_, until)) = self.replaced_clouds.iter_mut().find(|(p, _)| *p == b.center) {
                *until = end;
            } else {
                self.replaced_clouds.push((b.center, end));
            }
        }
    }

    pub(crate) fn capture(
        &mut self,
        frame: &PresentationFrame,
        world: &crate::game_logic::GameLogic,
    ) {
        self.observe_clouds(frame.frame.0, &frame.nuclear_bursts);
        self.shelters = world.collect_visible_shelter_hulls(frame.visible_shelters());
        self.wings.clear();
        self.wings.extend(frame.wing_wakes());
        self.decks.clear();
        if let Ok(terrain) = world.world_services.terrain().read() {
            self.decks
                .extend(terrain.geometry().bridges.iter().filter_map(|bridge| {
                    let b = bridge.get_bridge_info();
                    (b.cur_damage_state != generals_sim::object::BodyDamageType::Rubble)
                        .then_some([b.from_left, b.from_right, b.to_right, b.to_left])
                }));
        }
        self.rain = world
            .motion_rules
            .enhanced()
            .then(|| world.weather_state().rain_intensity());
    }
}

#[derive(Default)]
pub(crate) struct WorldEnvironment {
    #[cfg(feature = "game_client")]
    pub(crate) surfaces: SurfaceDrawInputs,
    field: EnvironmentField,
    /// Enhanced presentation-only unified field; `None` until initialized in Enhanced mode.
    unified: Option<UnifiedWorldField>,
    /// Resolve the floor once per new impact. Reuse the allocation across batches.
    #[cfg(feature = "game_client")]
    impacts: Vec<(Receiver, blast::Pulse)>,
    #[cfg(feature = "game_client")]
    overlap: blast::Overlap,
    #[cfg(feature = "game_client")]
    travel: super::surface_contact::TravelHistory,
    last_frame: Option<u32>,
    /// Newest renderer scorch already folded in; `None` until the current
    /// field has adopted the marks that predate it.
    #[cfg(feature = "game_client")]
    seen_scorch: Option<(usize, Option<game_client::terrain::ScorchMark>)>,
}

/// Terrain impact classes that the renderer already resolves per position.
#[cfg(feature = "game_client")]
pub(crate) fn material_of(surface: game_client::terrain::scorch_mesh::ImpactSurface) -> Material {
    use game_client::terrain::scorch_mesh::ImpactSurface as S;
    match surface {
        S::Soil => Material::Soil,
        S::Turf => Material::Turf,
        S::Sand => Material::Sand,
        S::Snow => Material::Snow,
        S::Stone => Material::Stone,
        S::Concrete => Material::Concrete,
    }
}

#[cfg(feature = "game_client")]
fn exposed_ground(
    world: &crate::game_logic::GameLogic,
    from: glam::Vec3,
    p: Vec2,
    visible: impl Fn(crate::game_logic::ObjectId) -> bool,
) -> bool {
    let to = glam::Vec3::new(p.x, from.y, p.y);
    let Some(surface) = super::surface_contact::SurfaceContact::at(world, to, 0.) else {
        return false;
    };
    !surface.isolated_from_ground()
        && world.airflow_reaches_surface(from, to.with_y(surface.height()), visible)
}

/// Trace against the live finite surfaces and the same visible hulls as
/// airflow. A gap between walls admits heat and spray without a room graph.
/// The emitting body must never shade its own footprint.
#[cfg(feature = "game_client")]
pub(super) fn reaches_cell(
    world: &crate::game_logic::GameLogic,
    shelters: &std::collections::HashSet<crate::game_logic::ObjectId>,
    source: Option<u32>,
    from: glam::Vec3,
    floor: Receiver,
    point: Vec2,
) -> bool {
    reachable_surface(world, shelters, source, from, floor, point).is_some()
}

/// Reuse the exposed receiver for the ridge test. A second terrain query
/// would aim the ray at the riverbed or an unrelated deck.
#[cfg(feature = "game_client")]
fn reachable_surface(
    world: &crate::game_logic::GameLogic,
    shelters: &std::collections::HashSet<crate::game_logic::ObjectId>,
    source: Option<u32>,
    from: glam::Vec3,
    floor: Receiver,
    point: Vec2,
) -> Option<glam::Vec3> {
    let mut to = glam::Vec3::new(point.x, from.y, point.y);
    if let Some(support) = super::surface_contact::SurfaceContact::at(world, to, 0.) {
        if Receiver::from_layer(support.layer) != floor {
            return None;
        }
        to.y = support.height();
    }
    let lift = glam::Vec3::Y * 0.3;
    (!world.separated_by_floor(from, to)
        && (shelters.is_empty() || world.airflow_clear_with_candidates(from + lift, to + lift, Some(shelters), |id| {
            Some(id.0) != source && shelters.contains(&id)
        }))).then_some(to)
}

impl WorldEnvironment {
    pub(crate) fn ground(&self) -> &EnvironmentField {
        &self.field
    }

    #[cfg(test)]
    pub(crate) fn unified_field(&self) -> Option<&UnifiedWorldField> {
        self.unified.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn unified_sample(&self, pos: Vec2) -> FieldSample {
        self.unified
            .as_ref()
            .map_or_else(FieldSample::default, |field| field.sample(pos))
    }

    pub(crate) fn publish_unified_impulse(&mut self, impulse: WorldImpulse) {
        if let Some(unified) = &mut self.unified {
            unified.publish(impulse);
        }
    }

    #[cfg(feature = "game_client")]
    fn publish_unified_interaction(
        &mut self,
        interaction: generals_sim::surface_motion::Interaction,
        clearance: f32,
        dt: f32,
    ) {
        publish_interaction_to(&mut self.unified, interaction, clearance, dt);
    }
}

#[cfg(feature = "game_client")]
fn publish_interaction_to(
    unified: &mut Option<UnifiedWorldField>,
    interaction: generals_sim::surface_motion::Interaction,
    clearance: f32,
    dt: f32,
) {
    use generals_sim::surface_motion::Interaction;
    let Some(unified) = unified.as_mut() else {
        return;
    };
    if !dt.is_finite() || dt <= 0. {
        return;
    }
    match interaction {
        Interaction::Wash(patch, strength) if strength > 0. => {
            unified.publish(WorldImpulse::RotorDownwash {
                pos: glam::Vec3::new(patch.center.x, clearance.max(0.), patch.center.z),
                radius: patch.radius,
                thrust: strength * dt,
                yaw_swirl: 0.,
            });
        }
        Interaction::Wake(wake) => {
            let (direction, _length, width, lift) = wake.profile();
            let swirl = if direction.length_squared() > 0. {
                lift
            } else {
                0.
            };
            unified.publish(WorldImpulse::RotorDownwash {
                pos: glam::Vec3::new(wake.origin.x, clearance.max(0.), wake.origin.z),
                radius: width,
                thrust: lift * dt,
                yaw_swirl: swirl,
            });
        }
        Interaction::Travel {
            patch,
            pace,
            direction,
            wet,
            displacement,
        } => {
            let weight = if displacement.is_some() { 1. } else { 0.35 };
            unified.publish(WorldImpulse::VehicleTrack {
                pos: patch.center,
                forward: direction,
                width: patch.radius * 2.,
                weight: weight * (0.5 + pace) * dt * 4.,
                slip: if wet { 0.2 } else { pace * 0.5 },
            });
        }
        _ => {}
    }
}

impl WorldEnvironment {

    /// No terrain lock or geometry traversal on maps with only outdoor memory.
    #[cfg(feature = "game_client")]
    fn reconcile_floors(&mut self, world: &crate::game_logic::GameLogic) {
        if !self.field.has_floor_memory() {
            return;
        }
        let owner = world.world_services.terrain();
        let terrain = crate::read_or_recover(owner);
        let map = terrain.geometry();
        let live = map.height_map.has_height_map().then_some(map);
        self.field.reconcile_floors(|id| world.pathfinding_system.grid.floor_stamp(live, id));
    }

    /// Runs after each completed native step, including steps without a draw.
    #[cfg(feature = "game_client")]
    pub(crate) fn observe_travel_tick(&mut self, world: &crate::game_logic::GameLogic, player: u32) {
        if self.field.is_empty() || !world.motion_rules.enhanced() || self.last_frame == Some(world.frame) || self.travel.tick == Some(world.frame) {
            return;
        }
        self.reconcile_floors(world);
        let rain = world.ground_surface.as_ref().map(|s| s.moisture).unwrap_or_default();
        self.travel.advance(world, player, &mut self.field, &rain);
        let rain_intensity = world.weather_state().rain_intensity();
        self.publish_unified_impulse(WorldImpulse::Rainfall {
            intensity: rain_intensity,
        });
        if let Some(unified) = &mut self.unified {
            unified.step(FRAME_SECONDS);
        }
        self.feed_tick_sources(world);
        self.apply_hits(&world.surface_impacts, |p| fx_receiver(world, p), Some(world));
        // Bind newly occupied floors before a skipped draw can hide replacement.
        self.reconcile_floors(world);
    }

    /// Heat and air observed on the completed tick, deposited for exactly one
    /// logic frame. Presented frames then skip these sources, so the field is
    /// the same however often (or rarely) the display draws.
    #[cfg(feature = "game_client")]
    fn feed_tick_sources(&mut self, world: &crate::game_logic::GameLogic) {
        use super::surface_contact::TickSource;
        let dt = FRAME_SECONDS;
        let shelters = &self.travel.shelters;
        let exposed = |from, p| exposed_ground(world, from, p, |id| shelters.contains(&id));
        for &(id, source) in &self.travel.sources {
            match source {
                TickSource::Heat { contact, at, radius, burning, warmth } => {
                    let target = contact.map_or(Receiver::Terrain, |c| Receiver::from_layer(c.layer));
                    let from = glam::Vec3::new(at.x, contact.map_or(0., |c| c.height()), at.y);
                    let reaches = |p| reaches_cell(world, shelters, Some(id), from, target, p);
                    let (heat, char, spread) = if burning {
                        (1.2, 0.9, 1.5)
                    } else {
                        (0.35 * warmth, 0.5 * warmth, 1.)
                    };
                    self.field.deposit(target, at, radius * spread, SurfaceEffect::Heat(heat * dt), reaches);
                    self.field.deposit(target, at, radius * spread.min(1.2), SurfaceEffect::Char(char), reaches);
                    if let Some(unified) = &mut self.unified {
                        unified.publish(WorldImpulse::FirePlume {
                            pos: glam::Vec3::new(at.x, 0., at.y),
                            radius: radius * spread,
                            heat: heat * dt,
                            soot: char * dt,
                        });
                    }
                }
                TickSource::Furrow { contact, from, to, radius } => {
                    // Water takes the impulse but cannot retain a burn or a rut.
                    let wet = contact.water.is_some();
                    let slide = to - from;
                    let target = Receiver::from_layer(contact.layer);
                    let steps = ((from.distance(to) / (generals_sim::environment::CELL * 0.5)).ceil() as u32).clamp(1, 16);
                    for i in 1..=steps {
                        let at = from.lerp(to, i as f32 / steps as f32);
                        let reaches = |p| reaches_cell(world, shelters, Some(id),
                            glam::Vec3::new(at.x, contact.height(), at.y), target, p);
                        self.field.deposit(target, at, radius, SurfaceEffect::Disturb(0.9), reaches);
                        if !wet {
                            self.field.deposit(target, at, radius * 0.7, SurfaceEffect::Char(0.7), reaches);
                            if !contact.isolated_from_ground() {
                                let distance = slide.length() / steps as f32;
                                self.field.wear(at, slide, radius, (distance / radius).min(1.));
                            }
                        }
                        if let Some(unified) = &mut self.unified {
                            unified.publish(WorldImpulse::VehicleTrack {
                                pos: glam::Vec3::new(at.x, contact.height(), at.y),
                                forward: slide,
                                width: radius * 2.,
                                weight: (slide.length() / steps as f32 / radius).clamp(0., 1.),
                                slip: 1.,
                            });
                        }
                    }
                }
                TickSource::Air { coupling, motion, contact } => {
                    if let Some(motion) = contact.apply(motion, coupling)
                        && let Some(interaction) = motion.resolve(coupling)
                    {
                        let wet = contact.water.is_some();
                        let target = Receiver::from_layer(contact.layer);
                        interaction.deposit_on(&mut self.field, target, dt, |_| wet, |from, p| {
                            if matches!(interaction, generals_sim::surface_motion::Interaction::Collapse(_)) {
                                reaches_cell(world, shelters, Some(id), from.with_y(contact.height()), target, p)
                            } else {
                                exposed(from, p)
                            }
                        });
                        publish_interaction_to(&mut self.unified, interaction, motion.clearance, dt);
                    }
                }
            }
        }
    }

    /// Advance by the logic frames elapsed since the last observation and
    /// feed this frame's sources. `material_at` resolves a ground-plane
    /// point (x, z) to its surface material and is only called when the
    /// world extents change.
    #[cfg(feature = "game_client")]
    pub(crate) fn observe(
        &mut self,
        frame: &PresentationFrame,
        world: &crate::game_logic::GameLogic,
        mut material_at: impl FnMut(Vec2) -> Material,
    ) {
        let env = &frame.world_env;
        let origin = Vec2::new(env.world_min[0], env.world_min[2]);
        let size = Vec2::new(env.world_max[0], env.world_max[2]) - origin;
        if !(size.x > 0. && size.y > 0.) || !origin.is_finite() {
            return;
        }
        let now = frame.frame.0;
        if self.field.is_empty() || !self.field.covers(origin, size.x, size.y)
            || self.last_frame.is_some_and(|last| now < last)
        {
            *self = Self::default();
            self.field = EnvironmentField::new(origin, size.x, size.y);
            self.field.set_materials(&mut material_at);
        }
        if world.motion_rules.enhanced() && self.unified.is_none() {
            let mut unified = UnifiedWorldField::new(origin, size.x, size.y);
            unified.set_materials(|p| self.field.sample(p).material);
            self.unified = Some(unified);
        }
        let frames = match self.last_frame {
            // A paused or repeated frame changes nothing.
            Some(last) if now == last => return,
            Some(last) => (now - last).min(generals_sim::time::LOGIC_HZ),
            None => 1,
        };
        self.last_frame = Some(now);
        let dt = frames as f32 * FRAME_SECONDS;
        let wind = env.terrain_motion.wind() * BREEZE_SPEED * self.field.climate().breeze();
        self.field.set_weather(wind, 0.);
        if let Some(unified) = &mut self.unified {
            unified.set_ambient_wind(wind);
        }
        // Rain has already advanced on the world clock, including unseen ticks.
        let moisture = world.ground_surface.as_ref()
            .filter(|_| world.motion_rules.enhanced())
            .map(|surface| surface.moisture)
            .unwrap_or_default();
        // All four interactions, heat and collapse were already deposited.
        // Avoid a second roster traversal and surface resolution per draw.
        if self.travel.tick == Some(now) {
            return;
        }
        self.reconcile_floors(world);
        self.field.advance_on_ground(dt, &moisture);
        let rain_intensity = world.weather_state().rain_intensity();
        self.publish_unified_impulse(WorldImpulse::Rainfall {
            intensity: rain_intensity,
        });
        if let Some(unified) = &mut self.unified {
            unified.step(dt);
        }
        let shelters = std::cell::OnceCell::<std::collections::HashSet<_>>::new();
        let exposed = |from, p| exposed_ground(world, from, p, |id| {
            shelters.get_or_init(|| frame.visible_shelters().collect()).contains(&id)
        });
        for o in frame
            .objects
            .iter()
            .filter(|o| !o.destroyed && super::terrain_motion::surface_visible(o))
        {
            self.feed_object(frame, o, dt, &exposed, &|p| {
                o.surface_contact.map_or_else(|| world.is_underwater_at(p), |c| c.water.is_some())
            });
        }
        #[cfg(feature = "game_client")]
        for light in frame.dynamic_lights.iter().filter(|l| l.enabled) {
            // FX light is Z-up. Bright, short pulses are blasts; the
            // field only remembers the warmth they leave behind.
            let [x, y, _] = light.pos;
            let intensity = light.color.iter().copied().fold(0., f32::max).min(2.);
            let radius = (light.far_atten_end * 0.35).clamp(8., 80.);
            if intensity > 0.05 {
                let target = fx_receiver(world, light.pos);
                let y_height = if target == Receiver::Terrain {
                    0.
                } else {
                    light.pos[2].max(0.)
                };
                self.field
                    .heat_on(target, Vec2::new(x, y), radius, 0.8 * intensity * dt);
                self.publish_unified_impulse(WorldImpulse::FirePlume {
                    pos: glam::Vec3::new(x, y_height, y),
                    radius,
                    heat: 0.8 * intensity * dt,
                    soot: 0.,
                });
            }
            if intensity > 0.5 {
                // Explosion-class flashes push a brief shockfront through the
                // cells; overlapping detonations add up inside the field.
                self.field.impulse_pressure_on(
                    fx_receiver(world, light.pos), Vec2::new(x, y), radius,
                    1.5 * intensity * dt, |_| true,
                );
            }
        }
        self.reconcile_floors(world);
    }

    /// Scorch marks are the renderer's record of blasts (C++ `addScorch`).
    /// Marks added since the last frame heat, char and loosen the ground
    /// under them, so later dust, tracks and impacts read the crater. Marks
    /// that predate the current field (a load, a new view) only leave char:
    /// their heat is long gone.
    #[cfg(feature = "game_client")]
    pub(crate) fn observe_scorches(&mut self, marks: &[game_client::terrain::ScorchMark], world: &crate::game_logic::GameLogic) {
        // Enhanced native impacts are delivered before decal de-duplication.
        // The renderer only supplies the cold history on initial adoption.
        if world.motion_rules.enhanced() && self.seen_scorch.is_some() && self.travel.tick.is_some() {
            return;
        }
        let previous = self.seen_scorch;
        self.record_marks(marks, |position| fx_receiver(world, position));
        if previous != self.seen_scorch {
            self.reconcile_floors(world);
        }
    }

    #[cfg(feature = "game_client")]
    fn record_marks(&mut self, marks: &[game_client::terrain::ScorchMark], mut receiver: impl FnMut([f32; 3]) -> Receiver) {
        if self.field.is_empty() {
            return;
        }
        let cursor = (marks.len(), marks.last().copied());
        let Some((count, seen)) = self.seen_scorch.replace(cursor) else {
            for mark in marks.iter().filter(|m| valid_mark(m)) {
                let [x, y, _] = mark.location;
                let target = receiver(mark.location);
                let energy = blast_energy(mark.radius);
                self.field.scar_on(target, Vec2::new(x, y), mark.radius, energy);
                let height = if target == Receiver::Terrain {
                    0.
                } else {
                    mark.location[2].max(0.)
                };
                self.publish_unified_impulse(WorldImpulse::FirePlume {
                    pos: glam::Vec3::new(x, height, y),
                    radius: mark.radius,
                    heat: 0.,
                    soot: energy,
                });
                // The bowl outlives the char: an adopted crater keeps its shape.
                if target == Receiver::Terrain {
                    self.field.crater(Vec2::new(x, y), mark.radius, energy);
                }
            }
            return;
        };
        // Prefer the append boundary. A later shell can land exactly on the
        // last crater. Search for the old tail only after eviction or reset.
        let fresh = if count <= marks.len() && marks[..count].last().copied() == seen {
            &marks[count..]
        } else {
            seen.and_then(|last| marks.iter().rposition(|m| *m == last))
                .map_or(marks, |i| &marks[i + 1..])
        };
        self.apply_hits(fresh, receiver, None);
    }

    #[cfg(feature = "game_client")]
    fn apply_hits(
        &mut self, fresh: &[game_client::terrain::ScorchMark],
        mut receiver: impl FnMut([f32; 3]) -> Receiver,
        world: Option<&crate::game_logic::GameLogic>,
    ) {
        if fresh.is_empty() {
            return;
        }
        self.impacts.clear();
        self.impacts.extend(fresh.iter().filter(|m| valid_mark(m)).map(|mark| {
            let [x, y, _] = mark.location;
            let target = receiver(mark.location);
            (target, blast::Pulse::on_floor(Vec2::new(x, y), target))
        }));
        self.overlap.rebuild(self.impacts.iter().map(|&(_, pulse)| pulse));
        for (mark, &(target, pulse)) in fresh.iter().filter(|m| valid_mark(m)).zip(&self.impacts) {
            let [x, y, _] = mark.location;
            let at = Vec2::new(x, y);
            let energy = blast_energy(mark.radius) * blast::coverage(self.overlap.neighbors(pulse));
            let from = glam::Vec3::new(x, mark.location[2], y);
            let shelters = &self.travel.shelters;
            let reaches = |p: Vec2| world.is_none_or(|w| {
                reachable_surface(w, shelters, None, from, target, p).is_some_and(|to| {
                    mark.radius < 10. || w.terrain_transmission(from + glam::Vec3::Y, to + glam::Vec3::Y) >= 0.25
                })
            });
            self.field.deposit(target, at, mark.radius * 1.25, SurfaceEffect::Blast(energy), reaches);
            let height = if target == Receiver::Terrain {
                0.
            } else {
                mark.location[2].max(0.)
            };
            if let Some(unified) = &mut self.unified {
                unified.publish(WorldImpulse::BlastWave {
                    pos: glam::Vec3::new(x, height, y),
                    radius: mark.radius * 1.25,
                    peak_pressure: energy,
                    heat: energy,
                    ejecta: energy,
                });
            }
            // The shockfront itself: outward gust and transient overpressure
            // in the same cells, scaled by the same overlap coverage so
            // simultaneous impacts build one combined pressure wave.
            self.field.impulse_pressure_on(target, at, mark.radius * 1.5, energy, reaches);
            let ground = (target == Receiver::Terrain).then(|| self.field.sample(at).material);
            if target == Receiver::Terrain {
                self.field.crater(at, mark.radius, energy);
            }
            if matches!(ground, Some(Material::Turf | Material::Foliage)) {
                // Burning wadding and hot grit singe the grass past the crater.
                self.field.deposit(target, at, mark.radius * 2.2, SurfaceEffect::Char(1.2 * energy), reaches);
            }
        }
    }

    #[cfg(feature = "game_client")]
    fn feed_object(
        &mut self,
        frame: &PresentationFrame,
        o: &RenderableObject,
        dt: f32,
        exposed: &impl Fn(glam::Vec3, Vec2) -> bool,
        over_water: &impl Fn(glam::Vec3) -> bool,
    ) {
        use crate::game_logic::host_enum_table_residual::{aflame_model_bit, smoldering_model_bit};
        let ground = Vec2::new(o.position.x, o.position.z);
        let target = o.surface_contact.map_or(Receiver::Terrain, |c| Receiver::from_layer(c.layer));
        let radius = o.selection_radius.max(4.);
        let bit = |b: u32| o.model_condition_bits & (1u128 << b) != 0;
        if bit(aflame_model_bit()) {
            self.field.heat_on(target, ground, radius * 1.5, 1.2 * dt);
            // Whatever burns chars the ground beneath it; the char holds
            // after the fire is out and fades on the scorch clock.
            self.field.scar_on(target, ground, radius * 1.2, 0.9);
            self.publish_unified_impulse(WorldImpulse::FirePlume {
                pos: glam::Vec3::new(ground.x, 0., ground.y),
                radius: radius * 1.5,
                heat: 1.2 * dt,
                soot: 0.9 * dt,
            });
        } else if bit(smoldering_model_bit()) {
            self.field.heat_on(target, ground, radius, 0.35 * dt);
            self.field.scar_on(target, ground, radius, 0.5);
            self.publish_unified_impulse(WorldImpulse::FirePlume {
                pos: glam::Vec3::new(ground.x, 0., ground.y),
                radius,
                heat: 0.35 * dt,
                soot: 0.5 * dt,
            });
        }
        if let Some(interaction) = frame.interaction(o) {
            // Classic and initial frames already carry the contact. Only air
            // sources need the downward exposure query on this fallback path.
            use generals_sim::surface_motion::Interaction;
            let direct = matches!(interaction, Interaction::Travel { .. } | Interaction::Collapse(_));
            interaction.deposit_on(&mut self.field, target, dt, over_water, |from, p| {
                direct || exposed(from, p)
            });
            let clearance = o
                .surface_contact
                .map_or(o.position.y - o.ground_height, |c| o.position.y - c.height());
            self.publish_unified_interaction(interaction, clearance, dt);
        }
    }

    /// The impact class a fresh mark or plume should use here: wet fine
    /// grains clump like soil, and fresh scorch reads as bare soil.
    #[cfg(feature = "game_client")]
    pub(crate) fn impact_surface(
        &self,
        ground: Vec2,
        base: game_client::terrain::scorch_mesh::ImpactSurface,
    ) -> game_client::terrain::scorch_mesh::ImpactSurface {
        use game_client::terrain::scorch_mesh::ImpactSurface as S;
        let s = self.field.sample(ground);
        match base {
            S::Sand | S::Snow if s.wetness > 0.45 => S::Soil,
            S::Turf if s.scorch > 0.2 || s.disturbance > 0.7 => S::Soil,
            other => other,
        }
    }
}

#[cfg(feature = "game_client")]
fn valid_mark(m: &game_client::terrain::ScorchMark) -> bool {
    m.radius.is_finite() && m.radius > 0. && m.location.iter().all(|v| v.is_finite())
}

/// Bigger scorches come from bigger warheads; the field saturates at 2.
#[cfg(feature = "game_client")]
fn blast_energy(radius: f32) -> f32 {
    (radius / 20.).clamp(0.3, 1.5)
}

#[cfg(all(test, feature = "game_client"))]
mod tests {
    use super::*;
    use game_client::terrain::scorch_mesh::ImpactSurface as S;

    #[test]
    #[ignore = "requires retail Zero Hour content via GENERALS_RETAIL_CONTENT_ROOT"]
    fn retail_shell_rotors_lift_spray_from_water_above_the_bed() {
        use crate::game_logic::{GameLogic, GameMode};
        use crate::parallel_harness::RetailWorldDefinitions;
        let definitions = RetailWorldDefinitions::load_for_verification().unwrap();
        let mut world = definitions.boot_skirmish_world().unwrap();
        world.with_own_services_mut(|world| {
            world.start_new_game(GameMode::Shell).unwrap();
            assert!(world.load_map("Maps/ShellMapMD/ShellMapMD.map"));
        });
        for tick in 1..=1500 {
            world.with_own_services_mut(GameLogic::update);
            if tick % 30 != 0 {
                continue;
            }
            let mut frame = world.with_own_services_mut(|world| {
                PresentationFrame::try_build_from_logic(world, 0).unwrap()
            });
            // Isolate the visible rotors from ships and wading units.
            frame
                .objects
                .retain(|o| o.kind_of.contains(&KindOf::Aircraft));
            let mut env = WorldEnvironment::default();
            env.observe(&frame, &world, |_| Material::Sand);
            for o in &frame.objects {
                if !matches!(frame.interaction(o), Some(generals_sim::surface_motion::Interaction::Wash(..))) || !world.is_underwater_at(o.position) {
                    continue;
                }
                let point = Vec2::new(o.position.x, o.position.z);
                let ground = env.field.sample(point);
                if ground.wetness > 0. && ground.disturbance > 0. {
                    assert_eq!(ground.material, Material::Sand);
                    env.observe(&frame, &world, |_| unreachable!());
                    assert_eq!(env.field.sample(point).wetness, ground.wetness);
                    return;
                }
            }
        }
        panic!("no visible rotor wetted the seabed through the surface query");
    }

    #[test]
    fn fresh_view_inherits_rain_before_any_vehicle_passes() {
        use super::super::*;
        use crate::game_logic::ground_surface::GroundSurface;
        let mut world = GameLogic::new();
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        let mut map = GroundSurface::new(16, 0, vec![Material::Sand as u8; 256].into());
        for _ in 0..300 {
            map.moisture.advance_tick(1.);
        }
        let wetness = map.moisture.get(Material::Sand);
        world.ground_surface = Some(map);
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
        frame.world_env.world_min = [0.; 3];
        frame.world_env.world_max = [128.; 3];
        let mut env = WorldEnvironment::default();
        env.observe(&frame, &world, |_| Material::Sand);
        let sample = env.ground().sample(Vec2::splat(40.));
        assert!(wetness > 0.);
        assert_eq!(sample.wetness, wetness);
    }

    #[test]
    fn only_visible_motion_deposits_ground_memory_once_per_tick() {
        use super::super::*;
        use crate::game_logic::{Object, ThingTemplate};
        let mut world = GameLogic::new();
        world.add_object(Object::new(ThingTemplate::new("Walker"), ObjectId(77), Team::USA));
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
        frame.world_env.world_min = [0.; 3];
        frame.world_env.world_max = [128.; 3];
        let walker = &mut frame.objects[0];
        walker.kind_of = vec![KindOf::Infantry].into();
        walker.position = glam::Vec3::new(32., 0., 32.);
        walker.ground_height = 0.;
        walker.velocity = glam::Vec3::X * 20.;
        walker.fow_visibility = ObjectVisibility::FULLY_VISIBLE;
        walker.drawable_shroud.raw_status = PresentationObjectShroudStatus::PartialClear;
        walker.effectively_stealthed = true;
        let mut env = WorldEnvironment::default();
        let p = Vec2::splat(32.);
        frame.frame.0 = 1;
        env.observe(&frame, &world, |_| Material::Sand);
        assert_eq!(env.ground().sample(p).disturbance, 0.);
        frame.objects[0].effectively_stealthed = false;
        frame.frame.0 += 1;
        env.observe(&frame, &world, |_| unreachable!());
        let disturbed = env.ground().sample(p).disturbance;
        assert!(disturbed > 0.);
        env.observe(&frame, &world, |_| unreachable!());
        assert_eq!(env.ground().sample(p).disturbance, disturbed);
        frame.objects[0].velocity = glam::Vec3::ZERO;
        frame.frame.0 = 0;
        env.observe(&frame, &world, |_| Material::Sand);
        assert_eq!(env.ground().sample(p).disturbance, 0.);
    }

    #[test]
    fn a_gap_in_a_wall_transmits_heat_blast_and_spray_only_along_open_paths() {
        use crate::game_logic::{GameLogic, Team};
        use glam::Vec3;
        let mut world = GameLogic::new();
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.admit_object_ini_sources([("wall.ini".into(), r#"
Object Barrier
  KindOf = STRUCTURE IMMOBILE
  Geometry = BOX
  GeometryMajorRadius = 1
  GeometryMinorRadius = 6
  GeometryHeight = 10
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
End
"#.to_string())]).unwrap();
        let walls = [24., 56.].map(|z| {
            world.create_object("Barrier", Team::Neutral, Vec3::new(48., 0., z)).unwrap()
        }).into_iter().collect();
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        for effect in [SurfaceEffect::Heat(1.), SurfaceEffect::Blast(1.), SurfaceEffect::Spray(1.)] {
            for z in [24., 40., 56.] {
                let mut field = EnvironmentField::new(Vec2::ZERO, 128., 128.);
                let from = Vec3::new(40., 0., z);
                field.deposit(Receiver::Terrain, Vec2::new(40., z), 28., effect, |point| {
                    reaches_cell(&world, &walls, None, from, Receiver::Terrain, point)
                });
                let s = field.sample(Vec2::new(56., z));
                assert_eq!(s.heat + s.wetness > 0., z == 40., "{effect:?} at {z}");
            }
        }
    }

    /// One simulation clock: the same 3 seconds of a walker, a salvo, a burning hull
    /// and a hovering rotor leave the same ground memory whether the display
    /// draws at 20, 30, 60 or 144 frames per second.
    #[test]
    fn enhanced_ground_memory_is_identical_at_every_display_rate() {
        use super::super::*;
        use crate::game_logic::host_enum_table_residual::aflame_model_bit;
        use crate::game_logic::{LocomotorAppearance, Object, ThingTemplate};
        let run = |fps: u32| {
            let mut world = GameLogic::new();
            world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
            // A flat map so travel and rotor wash find their supporting ground.
            let mut map = game_engine::map_data::MapData::new();
            map.width = 32;
            map.height = 32;
            map.heightmap = vec![0; 1024];
            map.boundaries = vec![glam::IVec2::new(32, 32)];
            world.world_services.terrain().write().unwrap().try_load_map_geometry(map).unwrap();
            world.initialize_receiving_partition_grid().unwrap();
            let mut add = |id: u32, kind: KindOf, at: glam::Vec3| {
                let mut template = ThingTemplate::new("ClockProbe");
                template.add_kind_of(kind).set_health(100.);
                let mut o = Object::new(template, ObjectId(id), Team::USA);
                o.set_position(at);
                world.add_object(o);
            };
            add(1, KindOf::Infantry, glam::Vec3::new(20., 0., 40.));
            add(2, KindOf::Vehicle, glam::Vec3::new(64., 0., 64.));
            add(3, KindOf::Aircraft, glam::Vec3::new(96., 8., 96.));
            add(4, KindOf::Structure, glam::Vec3::new(40., 0., 100.));
            {
                let truck = world.objects.get_mut(&ObjectId(2)).unwrap();
                truck.model_condition_bits |= 1u128 << aflame_model_bit();
                let copter = world.objects.get_mut(&ObjectId(3)).unwrap();
                copter.loco_appearance = LocomotorAppearance::Hover;
            }
            let mut env = WorldEnvironment::default();
            let present = |env: &mut WorldEnvironment, world: &mut GameLogic| {
                let mut frame = PresentationFrame::try_build_from_logic(world, 0).unwrap();
                frame.world_env.world_min = [0.; 3];
                frame.world_env.world_max = [128.; 3];
                env.observe(&frame, world, |_| Material::Sand);
            };
            present(&mut env, &mut world);
            let mut shown = 0u32;
            for tick in 1..=90u32 {
                world.frame = tick;
                world.surface_impacts.clear();
                if (30..=32).contains(&tick) {
                    world.surface_impacts.resize(5, game_client::terrain::ScorchMark {
                        location: [120., 24., 0.], radius: 14., scorch_type: 0,
                    });
                }
                world.objects.get_mut(&ObjectId(1)).unwrap().movement.velocity = glam::Vec3::X * 24.;
                let to = glam::Vec3::new(20. + 0.8 * tick as f32, 0., 40.);
                // The structure sinks a little further every tick.
                let mut collapse = crate::game_logic::host_structure_collapse::HostStructureCollapseData::default();
                collapse.current_height = -0.05 * tick as f32;
                world.objects.get_mut(&ObjectId(4)).unwrap().structure_collapse_data = Some(collapse);
                let (walker, partition) = world.host_object_and_partition_mut(ObjectId(1)).unwrap();
                walker.set_position_with_partition_owner(to, tick, &mut Default::default(), partition);
                env.observe_travel_tick(&world, 0);
                // Draw every display frame whose time has been reached.
                while (shown + 1) * 30 <= tick * fps {
                    shown += 1;
                    present(&mut env, &mut world);
                }
            }
            assert!(env.ground().sample(Vec2::new(120., 24.)).scorch > 0.);
            let mut samples = Vec::new();
            for z in (4..128).step_by(8) {
                for x in (4..128).step_by(8) {
                    samples.push(env.ground().sample(Vec2::new(x as f32, z as f32)));
                }
            }
            samples
        };
        let reference = run(30);
        assert!(reference.iter().any(|s| s.heat > 0.), "the fire warmed the ground");
        assert!(reference.iter().any(|s| s.disturbance > 0.), "travel and wash churned it");
        for fps in [20, 60, 144] {
            assert_eq!(run(fps), reference, "{fps} fps diverged from 30 fps");
        }
    }

    /// Enhanced: a skidding wreck ploughs a churned, scorched furrow along
    /// its slide, deposited once per completed logic tick.
    #[test]
    fn a_skidding_wreck_ploughs_a_furrow_along_its_slide() {
        use super::super::*;
        use crate::game_logic::crash_skid::CrashSkid;
        use crate::game_logic::{LocomotorAppearance, Object, ThingTemplate};
        let mut world = GameLogic::new();
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        let mut map = game_engine::map_data::MapData::new();
        map.width = 32;
        map.height = 32;
        map.heightmap = vec![0; 1024];
        map.boundaries = vec![glam::IVec2::new(32, 32)];
        world.world_services.terrain().write().unwrap().try_load_map_geometry(map).unwrap();
        world.initialize_receiving_partition_grid().unwrap();
        let mut template = ThingTemplate::new("Wreck");
        template.add_kind_of(KindOf::Aircraft).set_health(100.);
        let mut o = Object::new(template, ObjectId(9), Team::USA);
        o.set_position(glam::Vec3::new(20., 0., 64.));
        o.loco_appearance = LocomotorAppearance::Hover;
        o.crash_skid = Some(CrashSkid { velocity: [3., 0.], impact_speed: 3., spin: 1., ..Default::default() });
        world.add_object(o);
        let mut env = WorldEnvironment::default();
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        frame.world_env.world_min = [0.; 3];
        frame.world_env.world_max = [128.; 3];
        env.observe(&frame, &world, |_| Material::Turf);
        for tick in 1..=20u32 {
            world.frame = tick;
            let to = glam::Vec3::new(20. + 3. * tick as f32, 0., 64.);
            let (wreck, partition) = world.host_object_and_partition_mut(ObjectId(9)).unwrap();
            wreck.set_position_with_partition_owner(to, tick, &mut Default::default(), partition);
            env.observe_travel_tick(&world, 0);
        }
        for x in [30., 50., 70.] {
            let s = env.ground().sample(Vec2::new(x, 64.));
            assert!(s.disturbance > 0.3 && s.scorch > 0.1, "furrow at {x}: {s:?}");
        }
        assert!(env.ground().relief().revision() > 0);
        let wreck = world.host_object(ObjectId(9)).unwrap();
        assert!(wreck.aircraft_coupling().is_none());
        assert!(env.ground().sample(Vec2::new(78., 64.)).heat > 0.);
        let beside = env.ground().sample(Vec2::new(50., 100.));
        assert_eq!((beside.disturbance, beside.scorch), (0., 0.));
    }

    #[test]
    fn a_burning_building_chars_the_ground_that_outlasts_its_fire() {
        use super::super::*;
        use crate::game_logic::host_enum_table_residual::aflame_model_bit;
        use crate::game_logic::{Object, ThingTemplate};
        let mut world = GameLogic::new();
        world.add_object(Object::new(ThingTemplate::new("Barracks"), ObjectId(5), Team::USA));
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
        frame.world_env.world_min = [0.; 3];
        frame.world_env.world_max = [128.; 3];
        let house = &mut frame.objects[0];
        house.kind_of = vec![KindOf::Structure].into();
        house.position = glam::Vec3::new(64., 0., 64.);
        house.selection_radius = 20.;
        house.fow_visibility = ObjectVisibility::FULLY_VISIBLE;
        house.drawable_shroud.raw_status = PresentationObjectShroudStatus::PartialClear;
        house.model_condition_bits |= 1u128 << aflame_model_bit();
        let mut env = WorldEnvironment::default();
        let p = Vec2::splat(64.);
        frame.frame.0 = 1;
        env.observe(&frame, &world, |_| Material::Turf);
        let burning = env.ground().sample(p);
        assert!(burning.scorch > 0.15 && burning.heat > 0., "{burning:?}");
        frame.objects[0].model_condition_bits = 0;
        frame.frame.0 += 30;
        env.observe(&frame, &world, |_| unreachable!());
        let after = env.ground().sample(p);
        assert!(after.scorch > 0.9 * burning.scorch, "char outlasts the flames");
        assert!(after.heat < burning.heat);
        assert_eq!(env.impact_surface(p, S::Turf), S::Soil);
    }

    #[test]
    fn wet_or_scorched_ground_changes_the_shared_impact_class() {
        let mut env = WorldEnvironment::default();
        env.field = EnvironmentField::new(Vec2::ZERO, 128., 128.);
        env.field.set_materials(|_| Material::Sand);
        let p = Vec2::new(64., 64.);
        assert_eq!(env.impact_surface(p, S::Sand), S::Sand);
        env.field.wet(p, 32., 1.);
        assert_eq!(env.impact_surface(p, S::Sand), S::Soil);
        assert_eq!(env.impact_surface(p, S::Stone), S::Stone);
        env.field.blast(p, 32., 1.);
        assert_eq!(env.impact_surface(p, S::Turf), S::Soil);
        for (surface, material) in [
            (S::Soil, Material::Soil),
            (S::Snow, Material::Snow),
            (S::Concrete, Material::Concrete),
        ] {
            assert_eq!(material_of(surface), material);
        }
    }

    #[test]
    fn new_scorch_marks_blast_once_and_old_ones_only_leave_char() {
        use game_client::terrain::ScorchMark;
        let mark = |x: f32| ScorchMark { location: [x, 64., 0.], radius: 20., scorch_type: 0 };
        let mut env = WorldEnvironment::default();
        env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        env.field.set_materials(|_| Material::Turf);
        let old = Vec2::new(40., 64.);
        let new = Vec2::new(200., 64.);
        env.record_marks(&[mark(40.)], |_| Receiver::Terrain);
        let adopted = env.field.sample(old);
        assert!(adopted.scorch > 0. && adopted.heat == 0. && adopted.disturbance == 0.);
        env.record_marks(&[mark(40.), mark(200.)], |_| Receiver::Terrain);
        let blasted = env.field.sample(new);
        assert!(blasted.heat > 0. && blasted.disturbance > 0. && blasted.scorch > 0.);
        assert_eq!(env.field.sample(old), adopted, "an old mark is not blasted again");
        env.record_marks(&[mark(40.), mark(200.)], |_| Receiver::Terrain);
        assert_eq!(env.field.sample(new), blasted, "a repeated frame adds nothing");
        // The buffer drops its oldest mark when full.
        env.record_marks(&[mark(200.)], |_| Receiver::Terrain);
        assert_eq!(env.field.sample(new), blasted);
        assert_eq!(env.impact_surface(new, S::Turf), S::Soil);
        let mut hits = 0;
        env.record_marks(&[mark(200.), mark(200.)], |_| {
            hits += 1;
            Receiver::Terrain
        });
        assert_eq!(hits, 1, "an identical follow-up shell still hits");
        env.record_marks(&[], |_| unreachable!());
        env.record_marks(&[mark(200.)], |_| {
            hits += 1;
            Receiver::Terrain
        });
        assert_eq!(hits, 2, "clearing the buffer resets its cursor");
    }

    #[test]
    fn fresh_marks_push_a_combined_shockfront_through_the_cells() {
        use game_client::terrain::ScorchMark;
        let mark = |x: f32| ScorchMark { location: [x, 64., 0.], radius: 20., scorch_type: 0 };
        let mut env = WorldEnvironment::default();
        env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        env.field.set_materials(|_| Material::Soil);
        env.record_marks(&[], |_| Receiver::Terrain);
        // A single fresh shell pressurizes its crater and blows outward.
        env.record_marks(&[mark(64.)], |_| Receiver::Terrain);
        let crater = Vec2::new(64., 64.);
        assert!(env.field.pressure_at(crater) > 0., "blast overpressure in the cells");
        let east = env.field.sample(crater + Vec2::X * 14.);
        assert!(east.wind_impulse.x > 0., "radial shockfront gust: {:?}", east.wind_impulse);
        // Two simultaneous overlapping shells combine into one stronger wave.
        let mut pair = WorldEnvironment::default();
        pair.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        pair.field.set_materials(|_| Material::Soil);
        pair.record_marks(&[], |_| Receiver::Terrain);
        pair.record_marks(&[mark(64.), mark(84.)], |_| Receiver::Terrain);
        let mid = Vec2::new(74., 64.);
        assert!(
            pair.field.pressure_at(mid) > env.field.pressure_at(mid) * 1.3,
            "overlapping salvos combine: {} vs {}",
            pair.field.pressure_at(mid),
            env.field.pressure_at(mid),
        );
        // An adopted old mark is cold history: no pressure, no gust.
        let mut loaded = WorldEnvironment::default();
        loaded.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        loaded.field.set_materials(|_| Material::Soil);
        loaded.record_marks(&[mark(64.)], |_| Receiver::Terrain);
        assert_eq!(loaded.field.pressure_at(crater), 0.);
        assert_eq!(loaded.field.sample(crater).wind_impulse, Vec2::ZERO);
    }

    #[test]
    fn terrain_blasts_dig_one_bowl_and_adopted_marks_keep_theirs() {
        use game_client::terrain::ScorchMark;
        let mark = |x: f32| ScorchMark { location: [x, 64., 0.], radius: 20., scorch_type: 0 };
        let mut env = WorldEnvironment::default();
        env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        env.field.set_materials(|_| Material::Soil);
        env.record_marks(&[mark(40.)], |_| Receiver::Terrain);
        let adopted = env.field.relief().height_at(Vec2::new(40., 64.));
        assert!(adopted < -0.5, "an adopted mark keeps its bowl: {adopted}");
        env.record_marks(&[mark(40.), mark(200.)], |_| Receiver::Terrain);
        let fresh = env.field.relief().height_at(Vec2::new(200., 64.));
        assert!(fresh < -0.5, "{fresh}");
        let revision = env.field.relief().revision();
        env.record_marks(&[mark(40.), mark(200.)], |_| Receiver::Terrain);
        assert_eq!(env.field.relief().revision(), revision, "a repeated frame digs nothing");
        // Decks and bridges never dent the terrain under them.
        let mut deck = WorldEnvironment::default();
        deck.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        deck.field.set_materials(|_| Material::Soil);
        deck.record_marks(&[], |_| Receiver::Terrain);
        deck.record_marks(&[mark(64.)], |_| Receiver::Layer(2));
        assert!(deck.field.relief().is_empty());
    }

    #[test]
    fn identical_map_coordinates_keep_upper_fire_out_of_water() {
        use game_client::terrain::ScorchMark;
        let mut env = WorldEnvironment::default();
        env.field = EnvironmentField::new(Vec2::ZERO, 128., 128.);
        env.field.set_materials(|_| Material::Water);
        let p = Vec2::splat(40.);
        let layer = Receiver::Layer(3);
        let mark = ScorchMark { location: [40., 40., 24.], radius: 24., scorch_type: 0 };
        env.record_marks(&[], |_| unreachable!());
        env.record_marks(&[mark], |pos| {
            assert_eq!(pos[2], 24.);
            layer
        });
        assert_eq!(env.field.sample(p).disturbance, 0.);
        assert!(env.field.thermal_on(layer, glam::Vec3::new(40., 28., 40.), || Some(24.)).is_some());
        assert!(env.field.thermal_at(glam::Vec3::new(40., 8., 40.), || Some(0.)).is_none());
    }

    #[test]
    fn a_salvo_marks_more_than_one_shell_but_less_than_their_sum() {
        use game_client::terrain::ScorchMark;
        let mark = |x: f32| ScorchMark { location: [x, 64., 0.], radius: 8., scorch_type: 0 };
        let blasted = |marks: &[ScorchMark]| {
            let mut env = WorldEnvironment::default();
            env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
            env.field.set_materials(|_| Material::Soil);
            env.record_marks(&[], |_| Receiver::Terrain);
            env.record_marks(marks, |_| Receiver::Terrain);
            env.field.sample(Vec2::new(64., 64.)).disturbance
        };
        let one = blasted(&[mark(64.)]);
        let salvo = blasted(&[mark(64.), mark(65.), mark(63.)]);
        assert!(one > 0.);
        assert!(salvo > one, "{salvo} <= {one}");
        assert!(salvo < 2. * one, "a salvo of three adds up: {salvo} vs {one}");
        // Distant shells do not share ground.
        assert_eq!(blasted(&[mark(64.), mark(200.)]), one);

        let mut env = WorldEnvironment::default();
        env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        env.field.set_materials(|_| Material::Soil);
        let mut above = mark(64.);
        above.location[2] = 30.;
        env.record_marks(&[], |_| unreachable!());
        env.record_marks(&[mark(64.), above], |p| {
            if p[2] > 0. { Receiver::Layer(2) } else { Receiver::Terrain }
        });
        assert_eq!(env.field.sample(Vec2::splat(64.)).disturbance, one);
    }

    #[test]
    fn blasts_on_grass_singe_beyond_the_crater_and_bare_soil_does_not() {
        use game_client::terrain::ScorchMark;
        let singed = |material| {
            let mut env = WorldEnvironment::default();
            env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
            env.field.set_materials(|_| material);
            env.record_marks(&[], |_| Receiver::Terrain);
            env.record_marks(&[ScorchMark { location: [64., 64., 0.], radius: 10., scorch_type: 0 }], |_| Receiver::Terrain);
            env.field.sample(Vec2::new(64. + 15., 64.)).scorch
        };
        let (grass, soil) = (singed(Material::Turf), singed(Material::Soil));
        assert!(grass > 3. * soil, "grass {grass}, soil {soil}");
    }

    #[test]
    fn a_blast_in_the_shallows_soaks_the_bank_instead_of_charring_it() {
        use game_client::terrain::ScorchMark;
        let mut env = WorldEnvironment::default();
        env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        env.field.set_materials(|p| if p.x < 128. { Material::Water } else { Material::Sand });
        env.record_marks(&[], |_| Receiver::Terrain);
        let mark = |x: f32| ScorchMark { location: [x, 64., 0.], radius: 16., scorch_type: 0 };
        let bank = Vec2::new(144., 64.);
        env.record_marks(&[mark(120.)], |_| Receiver::Terrain);
        assert!(env.field.sample(Vec2::new(120., 64.)).disturbance > 0.2,
            "the exposed water remembers the pressure wave");
        assert!(env.field.sample(bank).wetness > 0.45, "spray reaches the beach");
        assert_eq!(env.impact_surface(bank, S::Sand), S::Soil, "wet sand clumps");
        let mut dry = WorldEnvironment::default();
        dry.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        dry.field.set_materials(|_| Material::Sand);
        dry.record_marks(&[], |_| Receiver::Terrain);
        dry.record_marks(&[mark(120.)], |_| Receiver::Terrain);
        assert_eq!(dry.field.sample(bank).wetness, 0., "a dry-land blast never wets");
    }

    #[test]
    fn unified_field_initializes_and_resets_with_map_bounds() {
        use super::super::*;
        let mut world = GameLogic::new();
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
        frame.world_env.world_min = [0.; 3];
        frame.world_env.world_max = [128.; 3];
        frame.frame.0 = 1;
        let mut env = WorldEnvironment::default();
        assert!(env.unified_field().is_none());
        env.observe(&frame, &world, |_| Material::Sand);
        let unified = env
            .unified_field()
            .expect("enhanced observe allocates unified field");
        assert_eq!(unified.dimensions(), (8, 8));
        assert_eq!(unified.material_at(Vec2::splat(32.)), Some(Material::Sand));
        env.publish_unified_impulse(WorldImpulse::BlastWave {
            pos: glam::Vec3::new(32., 0., 32.),
            radius: 24.,
            peak_pressure: 1.2,
            heat: 0.8,
            ejecta: 0.5,
        });
        assert!(env.unified_sample(Vec2::splat(32.)).pressure > 0.);
        // Map dimension change clears state and reallocates for the new extent.
        frame.world_env.world_max = [256., 128., 128.];
        frame.frame.0 = 2;
        env.observe(&frame, &world, |_| Material::Snow);
        let resized = env
            .unified_field()
            .expect("unified field reinitializes after resize");
        assert_eq!(resized.dimensions(), (16, 8));
        assert_eq!(resized.material_at(Vec2::splat(32.)), Some(Material::Snow));
        assert_eq!(env.unified_sample(Vec2::splat(32.)).pressure, 0.);
        // Frame rewind resets state cleanly.
        env.publish_unified_impulse(WorldImpulse::BlastWave {
            pos: glam::Vec3::new(32., 0., 32.),
            radius: 24.,
            peak_pressure: 1.0,
            heat: 0.5,
            ejecta: 0.4,
        });
        assert!(env.unified_sample(Vec2::splat(32.)).pressure > 0.);
        frame.frame.0 = 0;
        env.observe(&frame, &world, |_| Material::Turf);
        assert_eq!(
            env.unified_field().unwrap().material_at(Vec2::splat(32.)),
            Some(Material::Turf)
        );
        assert_eq!(env.unified_sample(Vec2::splat(32.)).pressure, 0.);
    }

    #[test]
    fn overlapping_blasts_fire_rotor_and_rain_superpose_smoothly_and_order_independently() {
        use super::super::*;
        use crate::game_logic::host_enum_table_residual::aflame_model_bit;
        use crate::game_logic::{LocomotorAppearance, Object, ThingTemplate};
        use game_client::terrain::ScorchMark;

        let marks = [
            ScorchMark {
                location: [120., 124., 0.],
                radius: 24.,
                scorch_type: 0,
            },
            ScorchMark {
                location: [134., 126., 0.],
                radius: 28.,
                scorch_type: 0,
            },
            ScorchMark {
                location: [126., 136., 0.],
                radius: 22.,
                scorch_type: 0,
            },
        ];
        let probe = Vec2::new(126., 128.);
        let wind_probe = Vec2::new(140., 128.);

        let run = |selected: &[ScorchMark]| {
            let mut world = GameLogic::new();
            world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
            world.set_weather_state("rain", 0.8, 10., 10.);
            let mut map = game_engine::map_data::MapData::new();
            map.width = 32;
            map.height = 32;
            map.heightmap = vec![0; 1024];
            map.boundaries = vec![glam::IVec2::new(32, 32)];
            world
                .world_services
                .terrain()
                .write()
                .unwrap()
                .try_load_map_geometry(map)
                .unwrap();
            world.initialize_receiving_partition_grid().unwrap();

            let mut fire_template = ThingTemplate::new("BurningHull");
            fire_template.add_kind_of(KindOf::Vehicle).set_health(100.);
            let mut hull = Object::new(fire_template, ObjectId(1), Team::USA);
            hull.set_position(glam::Vec3::new(128., 0., 128.));
            hull.model_condition_bits |= 1u128 << aflame_model_bit();
            world.add_object(hull);

            let mut rotor_template = ThingTemplate::new("HoverRotor");
            rotor_template
                .add_kind_of(KindOf::Aircraft)
                .set_health(100.);
            let mut copter = Object::new(rotor_template, ObjectId(2), Team::USA);
            copter.set_position(glam::Vec3::new(128., 8., 128.));
            copter.loco_appearance = LocomotorAppearance::Hover;
            world.add_object(copter);

            let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
            frame.world_env.world_min = [0.; 3];
            frame.world_env.world_max = [256.; 3];
            frame.frame.0 = 1;
            for o in &mut frame.objects {
                o.selection_radius = 10.;
                o.fow_visibility = ObjectVisibility::FULLY_VISIBLE;
                o.drawable_shroud.raw_status = PresentationObjectShroudStatus::PartialClear;
            }
            let mut env = WorldEnvironment::default();
            env.observe(&frame, &world, |_| Material::Sand);
            let pre_blast = env.unified_sample(probe);
            assert!(
                pre_blast.heat > 0.,
                "fire heated unified field: {pre_blast:?}"
            );
            assert!(
                pre_blast.moisture > 0.,
                "rain wetted unified field: {pre_blast:?}"
            );
            assert!(
                env.unified_sample(wind_probe).wind.length() > 0.,
                "rotor pushed air in unified field"
            );

            env.observe_scorches(&[], &world);
            env.observe_scorches(selected, &world);
            env.unified_sample(probe)
        };

        let single = run(&[marks[0]]);
        let baseline = run(&marks);
        assert!(baseline.pressure > single.pressure && baseline.pressure < 4.);
        assert!(baseline.pressure < 3. * single.pressure);
        assert!(baseline.heat > single.heat && baseline.heat < 2.);
        assert!(baseline.disturbance > single.disturbance && baseline.disturbance < 1.);
        assert!(baseline.scorch > single.scorch && baseline.scorch < 1.);
        assert!(baseline.moisture > 0.);
        assert!(baseline.foliage_bend.is_finite());

        for perm in [[0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            let ordered = perm.map(|i| marks[i]);
            let sample = run(&ordered);
            assert!(
                sample.wind.abs_diff_eq(baseline.wind, 1.0e-5),
                "perm {perm:?}"
            );
            assert!(
                (sample.heat - baseline.heat).abs() < 1.0e-5,
                "perm {perm:?}"
            );
            assert!(
                (sample.moisture - baseline.moisture).abs() < 1.0e-5,
                "perm {perm:?}"
            );
            assert!(
                (sample.pressure - baseline.pressure).abs() < 1.0e-5,
                "perm {perm:?}"
            );
            assert!(
                (sample.disturbance - baseline.disturbance).abs() < 1.0e-5,
                "perm {perm:?}"
            );
            assert!(
                (sample.scorch - baseline.scorch).abs() < 1.0e-5,
                "perm {perm:?}"
            );
            assert!(
                (sample.snow_compression - baseline.snow_compression).abs() < 1.0e-5,
                "perm {perm:?}"
            );
            assert!(
                sample
                    .foliage_bend
                    .abs_diff_eq(baseline.foliage_bend, 1.0e-5),
                "perm {perm:?}"
            );
        }
    }

    #[test]
    fn repeated_draws_on_same_logic_frame_do_not_double_step_unified() {
        use super::super::*;
        let mut world = GameLogic::new();
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.set_weather_state("rain", 1., 10., 10.);
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
        frame.world_env.world_min = [0.; 3];
        frame.world_env.world_max = [128.; 3];
        frame.frame.0 = 1;
        let probe = Vec2::splat(64.);
        let mut env = WorldEnvironment::default();
        env.observe(&frame, &world, |_| Material::Sand);
        assert!(env.unified_sample(probe).moisture > 0.);
        env.publish_unified_impulse(WorldImpulse::BlastWave {
            pos: glam::Vec3::new(probe.x, 0., probe.y),
            radius: 32.,
            peak_pressure: 1.5,
            heat: 1.0,
            ejecta: 0.6,
        });
        let blasted = env.unified_sample(probe);
        assert!(blasted.pressure > 0.);
        env.observe(&frame, &world, |_| unreachable!());
        env.observe(&frame, &world, |_| unreachable!());
        assert_eq!(env.unified_sample(probe), blasted);

        // One native logic tick steps once; repeating the tick or presenting it never double-steps.
        world.frame = 2;
        env.observe_travel_tick(&world, 0);
        let after_tick = env.unified_sample(probe);
        assert!(after_tick.moisture > blasted.moisture);
        assert!(after_tick.pressure < blasted.pressure);
        env.observe_travel_tick(&world, 0);
        assert_eq!(env.unified_sample(probe), after_tick);
        frame.frame.0 = 2;
        env.observe(&frame, &world, |_| unreachable!());
        env.observe(&frame, &world, |_| unreachable!());
        assert_eq!(env.unified_sample(probe), after_tick);
    }

    #[test]
    fn classic_and_unobserved_world_leave_unified_inactive() {
        use super::super::*;
        use game_client::terrain::ScorchMark;
        let probe = Vec2::splat(64.);
        let mut unobserved = WorldEnvironment::default();
        assert!(unobserved.unified_field().is_none());
        assert_eq!(unobserved.unified_sample(probe), FieldSample::default());
        unobserved.publish_unified_impulse(WorldImpulse::BlastWave {
            pos: glam::Vec3::new(probe.x, 0., probe.y),
            radius: 24.,
            peak_pressure: 1.5,
            heat: 1.0,
            ejecta: 0.5,
        });
        assert_eq!(unobserved.unified_sample(probe), FieldSample::default());

        let mut classic = GameLogic::new();
        classic.motion_rules = generals_sim::world_rules::MotionRules::Classic;
        classic.set_weather_state("rain", 1., 10., 10.);
        let mut frame = PresentationFrame::try_build_from_logic(&mut classic, 1).unwrap();
        frame.world_env.world_min = [0.; 3];
        frame.world_env.world_max = [128.; 3];
        frame.frame.0 = 1;
        let mut env = WorldEnvironment::default();
        env.observe(&frame, &classic, |_| Material::Sand);
        env.observe_travel_tick(&classic, 0);
        env.observe_scorches(&[], &classic);
        env.observe_scorches(
            &[ScorchMark {
                location: [probe.x, probe.y, 0.],
                radius: 20.,
                scorch_type: 0,
            }],
            &classic,
        );
        assert!(env.unified_field().is_none());
        assert_eq!(env.unified_sample(probe), FieldSample::default());
        assert!(env.ground().sample(probe).heat > 0.);
        assert!(env.ground().sample(probe).disturbance > 0.);
    }
}

#[cfg(all(test, feature = "game_client"))]
#[test]
fn authored_clouds_stay_replaced_after_damage_ends_without_replaying_a_burst() {
    let mut inputs = SurfaceDrawInputs::default();
    let burst = game_client::effects::particle_renderer::NuclearBurst {
        id: 1, center: glam::Vec3::X, elapsed_ticks: 42, lifetime_ticks: 105,
    };
    inputs.observe_clouds(142, &[burst]);
    inputs.observe_clouds(142, &[burst]);
    inputs.observe_clouds(210, &[]);
    assert_eq!(inputs.replaced_clouds, vec![(burst.center, 850)]);
    inputs.observe_clouds(851, &[]);
    assert!(inputs.replaced_clouds.is_empty());
}
