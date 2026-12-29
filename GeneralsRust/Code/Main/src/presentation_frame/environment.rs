//! Presentation owner of the shared environment memory.
//!
//! Each presented frame feeds the authoritative world facts it already froze
//! (burning bodies, low rotors, moving hulls, wading, fire and impacts)
//! into one `EnvironmentField`. Consumers then ask the same field instead of
//! keeping private state: a wet beach throws clumped soil rather than fine
//! sand, a scorched patch keeps a dark mark, a rotor over the surf wets the
//! shore it later dries. The simulation never reads this owner; see the
//! interface notes in `game_logic::ground_surface` for which store an
//! Enhanced system should read.
use super::PresentationFrame;
#[cfg(feature = "game_client")]
use crate::game_logic::KindOf;
use generals_sim::environment::EnvironmentField;
#[cfg(feature = "game_client")]
use generals_sim::environment::{Receiver, SurfaceEffect, blast};

use generals_sim::material::Material;
use glam::Vec2;

/// Seconds of simulated time observed per logic frame.
const FRAME_SECONDS: f32 = generals_sim::time::LOGIC_FRAME_TIMESTEP;
use generals_sim::environment::atmosphere::BREEZE_SPEED;

/// Per-publication surface facts shared by terrain and particle draws.
/// No entity lookup, terrain lock or weather query is needed to replay them.
#[cfg(feature = "game_client")]
#[derive(Default)]
pub(crate) struct SurfaceDrawInputs {
    pub(crate) shelters: crate::game_logic::game_logic::VisibleShelterHulls,
    pub(crate) decks: Vec<[glam::Vec3; 4]>,
    pub(crate) spray: Vec<game_client::effects::particle_renderer::SlideSpray>,
    pub(crate) rain: Option<f32>,
    /// Visible strategic impacts and the last frame of their legacy emitters.
    pub(crate) replaced_clouds: Vec<(glam::Vec3, u32)>,
}

#[cfg(feature = "game_client")]
impl SurfaceDrawInputs {
    pub(crate) fn observe_clouds(&mut self, tick: u32, bursts: &[game_client::effects::particle_renderer::NuclearBurst]) {
        // Retail NukeFlare emits for 50 ticks and lives another 700. A
        // finished 105-tick damage field must never uncover those sprites.
        self.replaced_clouds.retain(|&(_, end)| tick <= end);
        for b in bursts {
            let end = tick.saturating_sub(b.elapsed_ticks).saturating_add(game_client::effects::particle_renderer::CLOUD_TICKS);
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
        self.observe_clouds(frame.frame.0, &frame.effects.nuclear_bursts);
        self.shelters = world.collect_visible_shelter_hulls(frame.visible_shelters());
        self.decks.clear();
        if let Ok(terrain) = world.services.world_services.terrain().read() {
            self.decks
                .extend(terrain.geometry().bridges.iter().filter_map(|bridge| {
                    let b = bridge.get_bridge_info();
                    (b.cur_damage_state != generals_sim::object::BodyDamageType::Rubble)
                        .then_some([b.from_left, b.from_right, b.to_right, b.to_left])
                }));
        }
        self.rain = world
            .rules.motion_rules
            .enhanced()
            .then(|| world.sky().rain);
    }
}

#[derive(Default)]
pub(crate) struct SurfaceEffects {
    #[cfg(feature = "game_client")]
    pub(crate) patches: Vec<generals_sim::environment::transport::Patch>,
    pub(crate) attached_fires: Vec<generals_sim::environment::landscape::AttachedFire>,
    #[cfg(feature = "game_client")]
    pub(crate) ground_effects: Vec<(Vec2, generals_sim::environment::landscape::Cell)>,
}

#[cfg(feature = "game_client")]
impl SurfaceEffects {
    fn capture(&mut self, world: &crate::game_logic::GameLogic,
        mut remember: impl FnMut(Vec2, &generals_sim::environment::landscape::Cell)) {
        self.patches.clear();
        self.patches
            .extend_from_slice(world.battle.environment.landscape.transport.patches());
        self.attached_fires.clear();
        self.attached_fires.extend(world.burning_crowns());
        use generals_sim::environment::landscape::AttachedFire;
        for (&id, skin) in &world.battle.environment.landscape.carried {
            if !skin.burning() {
                continue;
            }
            let Some(o) = world.objects.get(&crate::game_logic::ObjectId(id)) else {
                continue;
            };
            if o.transit.contained_by.is_some()
                || o.drawable_is_effectively_hidden()
                || o.is_effectively_stealthed()
            {
                continue;
            }
            // A hull burns along its length, whichever way up it lies.
            let (lift, axis) = o.motion.loose.as_deref().map_or((glam::Vec3::Y * 1.5, glam::Vec3::ZERO), |body| {
                let turn = glam::Quat::from_mat4(&o.get_transform_matrix());
                (turn * glam::Vec3::Y * body.half.y + glam::Vec3::Y, turn * glam::Vec3::X * (0.45 * body.half.x))
            });
            self.attached_fires.push(AttachedFire {
                at: o.get_position() + lift,
                axis,
                radius: o.motion.loose.as_deref().map_or(o.display.selection_radius.clamp(2., 6.), |b| (1.35 * b.half.z).clamp(4., 13.)),
                intensity: skin.fuel.max(0.06),
            });
        }
        self.ground_effects.clear();
        self.ground_effects.extend(world.battle.environment.landscape.ground.iter().filter(|(p, c)| {
            remember(*p, c);
            c.water > 0.12 || c.smoke > 0.10 || c.gas > 0.08 || c.charge > 0.08
                || c.fallout > 0.10 || c.dissolved > 0.08 || c.rubble > 1.
                || c.ice > 0.04 || c.fuel > 0.02 || c.sediment > 0.015
                || c.pressure > 0.16 || c.embers > 0.08 || c.blaze > 0.
        }));
    }
}

#[cfg(feature = "game_client")]
pub(super) fn visible_air(
    logic: &crate::game_logic::GameLogic, fow_grid: &crate::fow_rendering::PresentationFowGrid,
) -> Option<generals_sim::environment::atmosphere::Atmosphere> {
    logic.rules.motion_rules.enhanced().then(|| {
        logic.battle.environment.atmosphere.visible_air(|p| {
            fow_grid.state_at_world_xy(p.x, p.z)
                == crate::fow_rendering::PresentationFowGrid::CELL_VISIBLE
        })
    })
}

#[cfg(feature = "game_client")]
pub(super) fn visible_bursts(
    logic: &crate::game_logic::GameLogic, fow_grid: &crate::fow_rendering::PresentationFowGrid,
) -> Vec<game_client::effects::particle_renderer::NuclearBurst> {
    logic.special_ops.special_power_strikes.neutron_slow_death_fields().iter()
        .zip(logic.special_ops.special_power_strikes.neutron_slow_death_meta())
        .filter_map(|(state, meta)| {
            let p = meta.position;
            let age = logic.get_frame().checked_sub(state.activation_frame)?;
            if !state.is_active() { return None; }
            if fow_grid.state_at_world_xy(p.x, p.z) != crate::fow_rendering::PresentationFowGrid::CELL_VISIBLE {
                return None;
            }
            Some(game_client::effects::particle_renderer::NuclearBurst {
                center: glam::Vec3::new(p.x, p.z, p.y),
                id: meta.id,
                elapsed_ticks: age,
                lifetime_ticks: state.destruction_frame().saturating_sub(state.activation_frame),
            })
        }).collect()
}

/// Absolute visual state for a completed worker step. No event is consumed
/// here. One-shot emissions and ground deposits still commit exactly once.
#[cfg(feature = "game_client")]
#[derive(Default)]
pub(crate) struct StepEffects {
    pub(crate) hidden: game_engine::common::fast_hash::FxHashSet<super::render_worker::InterpKey>,
    pub(crate) surface: SurfaceEffects,
    pub(crate) airborne: Option<generals_sim::environment::atmosphere::Atmosphere>,
    pub(crate) bursts: Vec<game_client::effects::particle_renderer::NuclearBurst>,
    pub(crate) motion: super::PresentationTerrainMotion,
}

#[cfg(feature = "game_client")]
impl StepEffects {
    pub(super) fn capture(world: &crate::game_logic::GameLogic, base: &PresentationFrame) -> Self {
        let mut surface = SurfaceEffects::default();
        if world.rules.motion_rules.enhanced() {
            surface.capture(world, |_, _| {});
        }
        Self {
            surface,
            hidden: Default::default(),
            airborne: visible_air(world, &base.visibility.fow_grid),
            bursts: visible_bursts(world, &base.visibility.fow_grid),
            motion: super::PresentationTerrainMotion::from_logic(world),
        }
    }
}

#[derive(Default)]
pub(crate) struct WorldEnvironment {
    #[cfg(feature = "game_client")]
    pub(crate) surfaces: SurfaceDrawInputs,
    field: EnvironmentField,
    /// Visible explosions whose thrown ground is still in the air.
    #[cfg(feature = "game_client")]
    pub(crate) blasts: Vec<game_client::effects::particle_renderer::GroundBlast>,
    pub(crate) surface_fx: SurfaceEffects,
    /// Ordered contacts from completed ticks, independent of visual snapshot replacement.
    #[cfg(feature = "game_client")]
    impacts: Vec<blast::SurfaceImpact>,
    #[cfg(feature = "game_client")]
    overlap: blast::Overlap,
    #[cfg(feature = "game_client")]
    travel: super::surface_contact::TravelHistory,
    last_frame: Option<u32>,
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

    /// No terrain lock or geometry traversal on maps with only outdoor memory.
    #[cfg(feature = "game_client")]
    fn reconcile_floors(&mut self, world: &crate::game_logic::GameLogic) {
        if !self.field.has_floor_memory() {
            return;
        }
        let owner = world.services.world_services.terrain();
        let terrain = crate::read_or_recover(owner);
        let map = terrain.geometry();
        let live = map.height_map.has_height_map().then_some(map);
        self.field.reconcile_floors(|id| world.pathfinding_system.grid.floor_stamp(live, id));
    }

    /// Runs after each completed native step, including steps without a draw.
    #[cfg(feature = "game_client")]
    pub(crate) fn observe_travel_tick(&mut self, world: &crate::game_logic::GameLogic, player: u32) {
        if !world.rules.motion_rules.enhanced() || self.last_frame == Some(world.timing.frame) || self.travel.tick == Some(world.timing.frame) {
            return;
        }
        if self.field.is_empty() {
            Self::collect_impacts(world, player, &mut self.impacts);
            return;
        }
        self.reconcile_floors(world);
        let rain = world.battle.environment.ground_surface.as_ref().map(|s| s.moisture).unwrap_or_default();
        // A worker can hand control back at the command boundary after
        // finishing earlier ticks. Drain those before advancing this tick.
        if !self.impacts.is_empty() {
            let previous = world.timing.frame.saturating_sub(1);
            let steps = previous.saturating_sub(self.last_frame.unwrap_or(previous));
            self.advance_impacts(previous, steps, &rain);
        }
        Self::collect_impacts(world, player, &mut self.impacts);
        self.travel.advance(world, player, &mut self.field, &rain);
        self.feed_tick_sources(world);
        self.advance_impacts(world.timing.frame, 0, &rain);
        self.exchange(world, player);
        // Bind newly occupied floors before a skipped draw can hide replacement.
        self.reconcile_floors(world);
    }

    /// Draw-time fog is applied to each projected contact in the native frame.
    #[cfg(feature = "game_client")]
    fn project_landscape(
        &mut self,
        world: &crate::game_logic::GameLogic,
        player: u32,
        refresh: bool,
    ) {
        self.surface_fx.capture(world, |p, c| {
            if refresh && (c.spent + c.rubble + c.relief.abs() + c.compaction + c.water + c.damp
                + c.pressure + c.sediment + c.fallout + c.dissolved + c.blaze > 0.02 || c.current.length_squared() > 0.01)
                && (world.isInShellGame() || world.receiving_audio_cell_shroud_clear(
                    player as i32, glam::Vec3::new(p.x, c.height, p.y)))
            {
                self.field.remember_ground(p, c);
            }
        });
        if refresh {
            for (layer, p, film) in world.battle.environment.landscape.decks.iter() {
                if world.isInShellGame() || world.receiving_audio_cell_shroud_clear(
                    player as i32, glam::Vec3::new(p.x, 0., p.y))
                {
                    self.field.remember_deck(layer, p, &film);
                }
            }
        }
    }

    /// Consume each completed tick once even when the GPU skips a frame.
    /// Read map geometry under a single guard, and reject hidden events
    /// before they can leave a visible stain or disturb the shore.
    #[cfg(feature = "game_client")]
    fn exchange(&mut self, world: &crate::game_logic::GameLogic, player: u32) {
        use generals_sim::environment::transport::Bed;
        use glam::Vec3Swizzles;
        self.project_landscape(world, player, world.timing.frame.is_multiple_of(3));
        if world.battle.environment.atmosphere.parcels().is_empty() {
            return;
        }
        let terrain = crate::read_or_recover(world.services.world_services.terrain());
        let bed = |p: Vec2| {
            let ground = terrain.get_ground_height(p.x, p.y, None);
            let level = terrain
                .regions()
                .water_height_at_location(p.x, p.y)
                .filter(|h| h.is_finite() && *h > ground);
            Bed {
                height: level.unwrap_or(ground),
                water: level.is_some(),
            }
        };
        let visible =
            |p| world.isInShellGame() || world.receiving_audio_cell_shroud_clear(player as i32, p);
        let clear = |from, to| {
            world.transmission_over_ground(terrain.geometry(), from, to, 0.) > 0.5
                && world.airflow_clear(from, to, |id| self.travel.shelters.contains(&id))
        };
        let air = world.battle.environment.atmosphere.parcels();
        // Water carried onto shore cools the ground even after the mist has
        // moved on. Sample at 10 Hz and only admit droplets near their floor.
        if world.timing.frame.is_multiple_of(3) {
            for p in air.iter().filter(|p| p.vapor >= 0.04 && p.heat < p.vapor * 0.1) {
                if (p.center.y - bed(p.center.xz()).height).abs() > p.radius || !visible(p.center) {
                    continue;
                }
                self.field.deposit(
                    Receiver::Terrain,
                    p.center.xz(),
                    p.radius,
                    SurfaceEffect::Spray(p.vapor.min(1.) * 0.15),
                    |q| clear(p.center, glam::Vec3::new(q.x, bed(q).height + 0.5, q.y)),
                );
            }
        }
    }

    /// Heat and air observed on the completed tick, deposited for exactly one
    /// logic frame. Presented frames then skip these sources, so the field is
    /// the same however often (or rarely) the display draws.
    #[cfg(feature = "game_client")]
    fn feed_tick_sources(&mut self, world: &crate::game_logic::GameLogic) {
        for &(id, source) in &self.travel.sources {
            Self::deposit_source(&mut self.field, world, &self.travel.shelters, id, source, FRAME_SECONDS);
        }
    }

    /// Restores and completed ticks use the same footprint and shelter test.
    #[cfg(feature = "game_client")]
    fn deposit_source(
        field: &mut EnvironmentField,
        world: &crate::game_logic::GameLogic,
        shelters: &std::collections::HashSet<crate::game_logic::ObjectId>,
        id: u32,
        source: super::surface_contact::TickSource,
        dt: f32,
    ) {
        use super::surface_contact::TickSource;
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
                field.deposit(target, at, radius * spread, SurfaceEffect::Heat(heat * dt), reaches);
                field.deposit(target, at, radius * spread.min(1.2), SurfaceEffect::Char(char), reaches);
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
                    field.deposit(target, at, radius, SurfaceEffect::Disturb(0.9), reaches);
                    if !wet {
                        field.deposit(target, at, radius * 0.7, SurfaceEffect::Char(0.7), reaches);
                        if !contact.isolated_from_ground() {
                            let distance = slide.length() / steps as f32;
                            field.wear(at, slide, radius, (distance / radius).min(1.));
                        }
                    }
                }
            }
            TickSource::Air { coupling, motion, contact } => {
                if let Some(motion) = contact.apply(motion, coupling)
                    && let Some(interaction) = motion.resolve(coupling)
                {
                    let wet = contact.water.is_some();
                    let target = Receiver::from_layer(contact.layer);
                    interaction.deposit_on(field, target, dt, |_| wet, |from, p| {
                        if matches!(interaction, generals_sim::surface_motion::Interaction::Collapse(_)) {
                            reaches_cell(world, shelters, Some(id), from.with_y(contact.height()), target, p)
                        } else {
                            exposed_ground(world, from, p, |id| shelters.contains(&id))
                        }
                    });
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
            // The worker can publish several ticks before the first camera.
            // Only a new map or rewind invalidates an existing field's receipts.
            if !self.field.is_empty() {
                *self = Self::default();
            }
            self.field = EnvironmentField::new(origin, size.x, size.y);
            self.field.set_materials(&mut material_at);
            if self.impacts.is_empty() {
                self.field.restore_relief(world.battle.environment.landscape.ground.iter().filter_map(|(at, cell)| {
                    (cell.relief != 0. && (world.isInShellGame() || world.receiving_audio_cell_shroud_clear(
                        frame.local.player_id as i32, glam::Vec3::new(at.x, cell.height, at.y)
                    ))).then_some((at, cell.relief))
                }));
            }
        }
        let frames = match self.last_frame {
            // A paused or repeated frame changes nothing.
            Some(last) if now == last => return,
            Some(last) => (now - last).min(generals_sim::time::LOGIC_HZ),
            None => self.impacts.first().map_or(1, |first| {
                now.saturating_sub(first.tick).saturating_add(1).min(generals_sim::time::LOGIC_HZ)
            }),
        };
        self.last_frame = Some(now);
        let dt = frames as f32 * FRAME_SECONDS;
        let wind = env.terrain_motion.wind() * BREEZE_SPEED * self.field.climate().breeze();
        self.field.set_weather(wind, 0.);
        // Rain has already advanced on the world clock, including unseen ticks.
        let moisture = world.battle.environment.ground_surface.as_ref()
            .filter(|_| world.rules.motion_rules.enhanced())
            .map(|surface| surface.moisture)
            .unwrap_or_default();
        // All four interactions, heat and collapse were already deposited.
        // Avoid a second roster traversal and surface resolution per draw.
        if self.travel.tick == Some(now) {
            return;
        }
        self.reconcile_floors(world);
        // The first publication after a restore has no preceding observed tick.
        self.project_landscape(world, frame.local.player_id, true);
        self.advance_impacts(now, frames, &moisture);
        let shelters = std::cell::OnceCell::<std::collections::HashSet<_>>::new();
        let visible = || shelters.get_or_init(|| frame.visible_shelters().collect());
        for o in frame
            .objects
            .iter()
            .filter(|o| !o.destroyed && super::terrain_motion::surface_visible(o))
        {
            use super::surface_contact::TickSource;
            use crate::game_logic::host_enum_table_residual::{aflame_model_bit, smoldering_model_bit};
            use generals_sim::surface_motion::Interaction;
            let bit = |b: u32| o.visual.model_condition_bits & (1u128 << b) != 0;
            let burning = bit(aflame_model_bit());
            if burning || bit(smoldering_model_bit()) {
                let heat = TickSource::Heat {
                    contact: o.terrain.surface_contact,
                    at: Vec2::new(o.position.x, o.position.z),
                    radius: o.bounds.selection_radius.max(5.),
                    burning,
                    warmth: 1.,
                };
                Self::deposit_source(&mut self.field, world, visible(), o.id.0, heat, dt);
            }
            if let Some(interaction) = frame.interaction(o) {
                let target = o.terrain.surface_contact.map_or(Receiver::Terrain, |c| Receiver::from_layer(c.layer));
                let direct = matches!(interaction, Interaction::Travel { .. } | Interaction::Collapse(_));
                interaction.deposit_on(&mut self.field, target, dt,
                    |p| o.terrain.surface_contact.map_or_else(|| world.is_underwater_at(p), |c| c.water.is_some()),
                    |from, p| direct || exposed_ground(world, from, p, |id| visible().contains(&id)),
                );
            }
        }
        self.reconcile_floors(world);
    }

    /// Freeze visibility at the completed tick. A later camera or shroud
    /// change cannot expose a hidden explosion through a terrain stain.
    #[cfg(feature = "game_client")]
    pub(crate) fn collect_impacts(
        world: &crate::game_logic::GameLogic,
        player: u32,
        out: &mut Vec<blast::SurfaceImpact>,
    ) {
        for contact in &world.work.frame_scratch.surface_impacts {
            if world.isInShellGame() || world.receiving_audio_cell_shroud_clear(player as i32, contact.position) {
                let mut hit = contact.clone();
                hit.tick = world.timing.frame;
                out.push(hit);
            }
        }
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn enqueue_impacts(&mut self, mut contacts: Vec<blast::SurfaceImpact>) {
        if self.impacts.is_empty() && self.impacts.capacity() < contacts.len() {
            self.impacts = contacts;
        } else {
            self.impacts.append(&mut contacts);
        }
    }

    /// Tick separation matters. Two consecutive shells must not get the
    /// simultaneous-salvo correction just because an image was skipped.
    #[cfg(feature = "game_client")]
    fn advance_impacts(&mut self, now: u32, steps: u32, rain: &generals_sim::environment::SurfaceMoisture) {
        let mut remaining = steps;
        for batch in self.impacts.chunk_by(|a, b| a.tick == b.tick) {
            let age = now.saturating_sub(batch[0].tick).min(remaining);
            self.field.advance_on_ground((remaining - age) as f32 * FRAME_SECONDS, rain);
            self.field.apply_impacts(batch, &mut self.overlap);
            for hit in batch {
                use glam::Vec3Swizzles;
                game_client::effects::particle_renderer::GroundBlast {
                    center: hit.position.xzy(), radius: hit.radius(), energy: hit.energy, tick: hit.tick,
                }.remember(&mut self.blasts);
            }
            remaining = age;
        }
        self.impacts.clear();
        game_client::effects::particle_renderer::GroundBlast::forget_old(&mut self.blasts, now);
        self.field.advance_on_ground(remaining as f32 * FRAME_SECONDS, rain);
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
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        let mut map = GroundSurface::new(16, 0, vec![Material::Sand as u8; 256].into());
        for _ in 0..300 {
            map.moisture.advance_tick(1.);
        }
        let wetness = map.moisture.get(Material::Sand);
        world.battle.environment.ground_surface = Some(map);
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
        walker.terrain.ground_height = 0.;
        walker.motion.velocity = glam::Vec3::X * 20.;
        walker.vision.fow_visibility = ObjectVisibility::FULLY_VISIBLE;
        walker.vision.drawable_shroud.raw_status = PresentationObjectShroudStatus::PartialClear;
        walker.stealth.effectively_stealthed = true;
        let mut env = WorldEnvironment::default();
        let p = Vec2::splat(32.);
        frame.frame.0 = 1;
        env.observe(&frame, &world, |_| Material::Sand);
        assert_eq!(env.ground().sample(p).disturbance, 0.);
        frame.objects[0].stealth.effectively_stealthed = false;
        frame.frame.0 += 1;
        env.observe(&frame, &world, |_| unreachable!());
        let disturbed = env.ground().sample(p).disturbance;
        assert!(disturbed > 0.);
        env.observe(&frame, &world, |_| unreachable!());
        assert_eq!(env.ground().sample(p).disturbance, disturbed);
        frame.objects[0].motion.velocity = glam::Vec3::ZERO;
        frame.frame.0 = 0;
        env.observe(&frame, &world, |_| Material::Sand);
        assert_eq!(env.ground().sample(p).disturbance, 0.);
    }

    #[test]
    fn a_gap_in_a_wall_transmits_heat_blast_and_spray_only_along_open_paths() {
        use crate::game_logic::{GameLogic, Team};
        use glam::Vec3;
        let mut world = GameLogic::new();
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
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
            world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
            world.prepare_native_command_mode(crate::game_logic::GameMode::Shell);
            // A flat map so travel and rotor wash find their supporting ground.
            let mut map = game_engine::map_data::MapData::new();
            map.width = 32;
            map.height = 32;
            map.heightmap = vec![0; 1024];
            map.boundaries = vec![glam::IVec2::new(32, 32)];
            world.services.world_services.terrain().write().unwrap().try_load_map_geometry(map).unwrap();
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
                copter.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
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
                world.timing.frame = tick;
                world.work.frame_scratch.surface_impacts.clear();
                if (30..=32).contains(&tick) {
                    world.work.frame_scratch.surface_impacts.resize(5, blast::SurfaceImpact::new(
                        glam::Vec3::new(120., 0., 24.), Receiver::Terrain, 14., 0.7,
                    ));
                }
                world.objects.get_mut(&ObjectId(1)).unwrap().movement.velocity = glam::Vec3::X * 24.;
                let to = glam::Vec3::new(20. + 0.8 * tick as f32, 0., 40.);
                // The structure sinks a little further every tick.
                let mut collapse = crate::game_logic::host_structure_collapse::HostStructureCollapseData::default();
                collapse.current_height = -0.05 * tick as f32;
                world.objects.get_mut(&ObjectId(4)).unwrap().display.collapse.structure_collapse_data = Some(Box::new(collapse));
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
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        let mut map = game_engine::map_data::MapData::new();
        map.width = 32;
        map.height = 32;
        map.heightmap = vec![0; 1024];
        map.boundaries = vec![glam::IVec2::new(32, 32)];
        world.services.world_services.terrain().write().unwrap().try_load_map_geometry(map).unwrap();
        world.initialize_receiving_partition_grid().unwrap();
        let mut template = ThingTemplate::new("Wreck");
        template.add_kind_of(KindOf::Aircraft).set_health(100.);
        let mut o = Object::new(template, ObjectId(9), Team::USA);
        o.set_position(glam::Vec3::new(20., 0., 64.));
        o.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
        o.motion.physics.crash_skid = Some(Box::new(CrashSkid { velocity: [90., 0.], impact_speed: 90., spin: 1., ..Default::default() }));
        world.add_object(o);
        let mut env = WorldEnvironment::default();
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        frame.world_env.world_min = [0.; 3];
        frame.world_env.world_max = [128.; 3];
        env.observe(&frame, &world, |_| Material::Turf);
        for tick in 1..=20u32 {
            world.timing.frame = tick;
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
    fn a_display_flash_cannot_create_heat_or_pressure_on_first_publication() {
        use super::super::*;
        use game_client::fx_list::*;
        let mut world = GameLogic::new();
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
        frame.world_env.world_min = [0.; 3];
        frame.world_env.world_max = [128.; 3];
        let mut lights = DisplayLightScene::default();
        assert!(create_display_light_pulse(&mut lights, DisplayLightPulse {
            pos: [64., 64., 1.],
            color: [1.; 3],
            inner_radius: 20.,
            outer_radius: 100.,
            increase_frames: 0,
            decay_frames: 5,
        }));
        frame.dynamic_lights = scene_dynamic_lights(&lights);
        assert!(frame.dynamic_lights.iter().any(|l| l.enabled && l.color[0] > 0.5));
        let mut env = WorldEnvironment::default();
        env.observe(&frame, &world, |_| Material::Turf);
        let center = Vec2::splat(64.);
        assert_eq!(env.ground().sample(center).heat, 0.);
        assert_eq!(env.ground().pressure_at(center), 0.);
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
        house.bounds.selection_radius = 20.;
        house.vision.fow_visibility = ObjectVisibility::FULLY_VISIBLE;
        house.vision.drawable_shroud.raw_status = PresentationObjectShroudStatus::PartialClear;
        house.visual.model_condition_bits |= 1u128 << aflame_model_bit();
        let mut env = WorldEnvironment::default();
        let p = Vec2::splat(64.);
        frame.frame.0 = 1;
        env.observe(&frame, &world, |_| Material::Turf);
        let burning = env.ground().sample(p);
        assert!(burning.scorch > 0.15 && burning.heat > 0., "{burning:?}");
        frame.objects[0].visual.model_condition_bits = 0;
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

    fn hit(x: f32, radius: f32, energy: f32) -> blast::SurfaceImpact {
        blast::SurfaceImpact::new(glam::Vec3::new(x, 0., 64.), Receiver::Terrain, radius, energy)
    }

    #[test]
    fn deferred_hits_keep_their_ticks_and_do_not_replay() {
        let rain = Default::default();
        let run = |defer: bool| {
            let mut env = WorldEnvironment::default();
            env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
            env.field.set_materials(|_| Material::Turf);
            for tick in 1..=3 {
                let mut impact = hit(64., 18., 0.18);
                impact.tick = tick;
                env.enqueue_impacts(vec![impact]);
                if !defer {
                    env.advance_impacts(tick, 1, &rain);
                }
            }
            if defer {
                env.advance_impacts(3, 3, &rain);
            }
            let at = Vec2::splat(64.);
            let sample = env.field.sample(at);
            assert!(sample.heat > 0. && sample.disturbance > 0.);
            let revision = env.field.relief().revision();
            env.advance_impacts(3, 0, &rain);
            assert_eq!(sample, env.field.sample(at));
            assert_eq!(revision, env.field.relief().revision());
            (sample, env.field.pressure_at(at), env.field.relief().height_at(at))
        };
        assert_eq!(run(true), run(false));
    }

    #[test]
    fn first_publication_uses_completed_contacts_without_needing_a_decal() {
        use super::super::*;
        let mut world = GameLogic::new();
        world.prepare_native_command_mode(crate::game_logic::GameMode::Shell);
        world.timing.frame = 1;
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        frame.world_env.world_min = [0.; 3];
        frame.world_env.world_max = [128.; 3];
        let mut env = WorldEnvironment::default();
        world.work.frame_scratch.surface_impacts.push(hit(64., 20., 0.25));
        let mut batch = Vec::new();
        WorldEnvironment::collect_impacts(&world, 0, &mut batch);
        assert_eq!(batch[0].tick, world.timing.frame);
        env.enqueue_impacts(batch);
        env.observe(&frame, &world, |_| Material::Soil);
        let at = Vec2::splat(64.);
        assert!(env.field.pressure_at(at) > 0.);
        let sample = env.field.sample(at);
        assert!(sample.heat > 0. && sample.scorch > 0.);
        env.observe(&frame, &world, |_| unreachable!());
        assert_eq!(sample, env.field.sample(at));
    }

    #[test]
    fn simultaneous_impacts_push_a_combined_shockfront_through_the_cells() {
        let impact = |x| hit(x, 20., 1.0);
        let mut env = WorldEnvironment::default();
        env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        env.field.set_materials(|_| Material::Soil);

        // A single fresh shell pressurizes its crater and blows outward.
        env.field.apply_impacts(&[impact(64.)], &mut env.overlap);
        let crater = Vec2::new(64., 64.);
        assert!(env.field.pressure_at(crater) > 0., "blast overpressure in the cells");
        let east = env.field.sample(crater + Vec2::X * 14.);
        assert!(east.wind_impulse.x > 0., "radial shockfront gust: {:?}", east.wind_impulse);
        // Two simultaneous overlapping shells combine into one stronger wave.
        let mut pair = WorldEnvironment::default();
        pair.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        pair.field.set_materials(|_| Material::Soil);

        pair.field.apply_impacts(&[impact(64.), impact(84.)], &mut pair.overlap);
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
        loaded.field.restore_relief([(crater, -1.)].into_iter());
        assert_eq!(loaded.field.pressure_at(crater), 0.);
        assert_eq!(loaded.field.sample(crater).wind_impulse, Vec2::ZERO);
    }

    #[test]
    fn terrain_blasts_dig_one_bowl_and_saved_relief_stays_cold() {
        let impact = |x| hit(x, 20., 1.0);
        let mut env = WorldEnvironment::default();
        env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        env.field.set_materials(|_| Material::Soil);
        env.field.restore_relief([(Vec2::new(40., 64.), -1.)].into_iter());
        let adopted = env.field.relief().height_at(Vec2::new(40., 64.));
        assert!(adopted < -0.5, "an adopted mark keeps its bowl: {adopted}");
        env.field.apply_impacts(&[impact(200.)], &mut env.overlap);
        let fresh = env.field.relief().height_at(Vec2::new(200., 64.));
        assert!(fresh < -0.5, "{fresh}");
        let revision = env.field.relief().revision();
        env.advance_impacts(1, 0, &Default::default());
        assert_eq!(env.field.relief().revision(), revision, "a repeated frame digs nothing");
        // Decks and bridges never dent the terrain under them.
        let mut deck = WorldEnvironment::default();
        deck.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        deck.field.set_materials(|_| Material::Soil);

        let mut deck_hit = impact(64.);
        deck_hit.receiver = Receiver::Layer(2);
        deck.field.apply_impacts(&[deck_hit], &mut deck.overlap);
        assert!(deck.field.relief().is_empty());
    }

    #[test]
    fn identical_map_coordinates_keep_upper_fire_out_of_water() {
        let mut env = WorldEnvironment::default();
        env.field = EnvironmentField::new(Vec2::ZERO, 128., 128.);
        env.field.set_materials(|_| Material::Water);
        let p = Vec2::splat(40.);
        let layer = Receiver::Layer(3);
        let contact = blast::SurfaceImpact::new(glam::Vec3::new(40., 24., 40.), layer, 24., 1.2);
        env.field.apply_impacts(&[contact], &mut env.overlap);
        assert_eq!(env.field.sample(p).disturbance, 0.);
        assert!(env.field.thermal_on(layer, glam::Vec3::new(40., 28., 40.), || Some(24.)).is_some());
        assert!(env.field.thermal_at(glam::Vec3::new(40., 8., 40.), || Some(0.)).is_none());
    }

    #[test]
    fn a_salvo_marks_more_than_one_shell_but_less_than_their_sum() {
        let impact = |x| hit(x, 8., 0.4);
        let blasted = |hits: &[blast::SurfaceImpact]| {
            let mut env = WorldEnvironment::default();
            env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
            env.field.set_materials(|_| Material::Soil);

            env.field.apply_impacts(hits, &mut env.overlap);
            env.field.sample(Vec2::new(64., 64.)).disturbance
        };
        let one = blasted(&[impact(64.)]);
        let salvo = blasted(&[impact(64.), impact(65.), impact(63.)]);
        assert!(one > 0.);
        assert!(salvo > one, "{salvo} <= {one}");
        assert!(salvo < 2. * one, "a salvo of three adds up: {salvo} vs {one}");
        // Distant shells do not share ground.
        assert_eq!(blasted(&[impact(64.), impact(200.)]), one);

        let mut env = WorldEnvironment::default();
        env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        env.field.set_materials(|_| Material::Soil);
        let mut above = impact(64.);
        above.position.y = 30.;
        above.receiver = Receiver::Layer(2);
        env.field.apply_impacts(&[impact(64.), above], &mut env.overlap);
        assert_eq!(env.field.sample(Vec2::splat(64.)).disturbance, one);
    }

    #[test]
    fn blasts_on_grass_singe_beyond_the_crater_and_bare_soil_does_not() {
        let singed = |material| {
            let mut env = WorldEnvironment::default();
            env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
            env.field.set_materials(|_| material);

            env.field.apply_impacts(&[hit(64., 10., 0.5)], &mut env.overlap);
            env.field.sample(Vec2::new(64. + 15., 64.)).scorch
        };
        let (grass, soil) = (singed(Material::Turf), singed(Material::Soil));
        assert!(grass > 3. * soil, "grass {grass}, soil {soil}");
    }

    #[test]
    fn a_blast_in_the_shallows_soaks_the_bank_instead_of_charring_it() {
        let mut env = WorldEnvironment::default();
        env.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        env.field.set_materials(|p| if p.x < 128. { Material::Water } else { Material::Sand });

        let impact = |x| hit(x, 16., 0.8);
        let bank = Vec2::new(144., 64.);
        env.field.apply_impacts(&[impact(120.)], &mut env.overlap);
        assert!(env.field.sample(Vec2::new(120., 64.)).disturbance > 0.2,
            "the exposed water remembers the pressure wave");
        assert!(env.field.sample(bank).wetness > 0.45, "spray reaches the beach");
        assert_eq!(env.impact_surface(bank, S::Sand), S::Soil, "wet sand clumps");
        let mut dry = WorldEnvironment::default();
        dry.field = EnvironmentField::new(Vec2::ZERO, 256., 128.);
        dry.field.set_materials(|_| Material::Sand);

        dry.field.apply_impacts(&[impact(120.)], &mut dry.overlap);
        assert_eq!(dry.field.sample(bank).wetness, 0., "a dry-land blast never wets");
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
