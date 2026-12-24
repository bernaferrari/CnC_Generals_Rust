//! What is left of a building. When one dies its own model breaks into solid
//! pieces: the blow throws the nearest, the rest lose their footing in a wave
//! and come down on each other, and the heap stays on the field. Later blasts
//! throw it about again and vehicles plough through it.
//!
//! Drawing only. The simulation has already opened the ground to traffic, so
//! nothing here is saved or read back. A heap at rest costs one draw per
//! material and no physics.
use crate::fow_rendering::{ObjectVisibility, PresentationFowGrid};
use crate::game_logic::gunnery::noise;
use crate::game_logic::ObjectId;
use crate::graphics::render_item::{AdmittedSkin, RenderItem};
use game_engine::common::fast_hash::FxHashMap;
use glam::{Mat4, Quat, Vec2, Vec3, Vec3Swizzles};
use std::sync::Arc;
pub(in crate::graphics) mod shatter;
use shatter::{Piece, Shape};

const STEP: f32 = 1. / 60.;
const GRAVITY: f32 = 74.;
const GRID: usize = 20;
/// Heaps kept, and how long one lies before the ground takes it.
const MOST: usize = 24;
const LASTS: f32 = 240.;
const SINKS: f32 = 14.;

/// Energy released near a heap, Y up.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Blow {
    pub at: Vec3,
    pub tick: u32,
    pub damage: f32,
    pub reach: f32,
}

/// Something heavy on the move.
#[derive(Clone, Copy, Debug)]
pub(super) struct Mover {
    pub at: Vec3,
    pub velocity: Vec3,
    pub radius: f32,
}

/// How a building looked while it stood.
pub(super) struct Standing {
    pub model: String,
    pub world: Mat4,
    pub team: [f32; 4],
    pub seen: u32,
}

struct Body {
    at: Vec3,
    turn: Quat,
    v: Vec3,
    spin: Vec3,
    half: Vec3,
    rest: Vec3,
    /// Seconds after the death at which it loses its footing.
    lets_go: f32,
    still: f32,
    /// Height it added to the heap when it came to rest, and where.
    lies: Option<(usize, f32)>,
    solid: bool,
    crumb: bool,
}

pub(super) struct Ruin {
    pub id: ObjectId,
    pub items: Vec<RenderItem>,
    /// Standing pose. Pieces are drawn relative to it.
    pub world: Mat4,
    scale: f32,
    reach: f32,
    born: f64,
    shown: f64,
    owed: f32,
    bodies: Vec<Body>,
    heap: Vec<f32>,
    awake: bool,
    /// Seconds spent sinking.
    gone: f32,
    /// The tick of the newest blast it has felt.
    felt: u32,
    /// The simulation still keeps the dead building.
    pub kept: bool,
    seen: bool,
    palette: Arc<Vec<Mat4>>,
}

impl Ruin {
    fn new(id: ObjectId, items: Vec<RenderItem>, shape: &Shape, world: Mat4, tick: u32, blows: &[Blow]) -> Self {
        let (scale, turn, root) = world.to_scale_rotation_translation();
        let size = scale.x.abs().max(0.01);
        let reach = shape.radius * size * 2.2;
        // The strongest blast of the last second is the one that felled it.
        let blow = blows.iter()
            .filter(|b| tick < b.tick + 40 && b.at.distance(root) < b.reach + shape.radius * size)
            .max_by(|a, b| a.damage.total_cmp(&b.damage)).copied();
        let (from, force) = blow.map_or((root, 14.), |b| (b.at.with_y(b.at.y.min(root.y + 3.)), speed(b.damage)));
        let spread = blow.map_or(1., |b| b.reach.max(shape.radius * size * 0.7)).max(18.);
        let mut bodies: Vec<Body> = shape.pieces.iter().enumerate().map(|(i, Piece { at, half, solid, crumb, floor })| {
            let r = |lane| noise(id.0 as u32 ^ (i as u32).wrapping_mul(0x9E37_79B9), lane);
            let place = world.transform_point3(*at);
            let away = place - from;
            let near = (1. - away.length() / (spread * 1.5)).clamp(0., 1.);
            let light = (5. / half.max_element().max(1.)).powf(1.1).clamp(0.22, 1.7);
            let out = (away.with_y(0.).normalize_or_zero() + Vec3::Y * (0.35 + 0.8 * r(1))) * force * near * near * light;
            // Walls that lose their footing fall inward, some buckle outward.
            let slump = (place - root).with_y(0.).normalize_or_zero() * (9. * r(2) - 5.5);
            let jitter = Vec3::new(r(3) - 0.5, 0.4 * r(4), r(5) - 0.5) * 9.;
            let v = (out + slump + jitter) * (0.55 + 0.7 * r(6)) * if *floor { 0.12 } else { 1. };
            Body {
                at: place, turn, v,
                spin: (Vec3::Y.cross(v) * 0.05 + Vec3::new(r(7) - 0.5, r(8) - 0.5, r(9) - 0.5) * 2.4) * light.min(1.3) * if *floor { 0.1 } else { 1. },
                half: *half * size, rest: *at,
                lets_go: 0.03 + away.xz().length() / 150. + 0.24 * r(10) * (1. - near) + 0.10 * (1. - (place.y - root.y) / 60.).clamp(0., 1.),
                still: 0., lies: None, solid: *solid, crumb: *crumb,
            }
        }).collect();
        bodies[0].lets_go = f32::INFINITY;
        let mut ruin = Self {
            id, items, world, scale: size, reach, born: f64::from(tick), shown: f64::from(tick), owed: 0., bodies,
            heap: vec![0.; GRID * GRID], awake: true, gone: 0., felt: tick, kept: false, seen: false,
            palette: Arc::default(),
        };
        ruin.skin();
        ruin
    }

    fn age(&self) -> f32 { ((self.shown - self.born) / f64::from(generals_sim::time::LOGIC_HZ)) as f32 }

    pub(super) fn heat(&self) -> f32 { (-self.age() / 9.).exp() }

    fn cell(&self, x: f32, z: f32) -> usize {
        let step = 2. * self.reach / GRID as f32;
        let k = |v: f32, c: f32| (((v - c + self.reach) / step) as i32).clamp(0, GRID as i32 - 1) as usize;
        k(z, self.world.w_axis.z) * GRID + k(x, self.world.w_axis.x)
    }

    /// Feel new blasts and passing vehicles.
    fn stir(&mut self, blows: &[Blow], movers: &[Mover]) {
        let root = self.world.w_axis.truncate();
        let felt = self.felt;
        for blow in blows.iter().filter(|b| b.tick > felt) {
            self.felt = self.felt.max(blow.tick);
            let reach = blow.reach.max(10.) * 1.3;
            if blow.at.distance(root) > reach + self.reach { continue; }
            let force = speed(blow.damage);
            self.kick(|i, at, half| {
                let away = at - blow.at.with_y(blow.at.y.min(at.y) - 2.);
                let near = 1. - away.length() / reach;
                let light = (5. / half.max_element().max(1.)).powf(0.8).clamp(0.3, 2.2);
                (near > 0.08).then(|| (away.normalize_or(Vec3::Y) + Vec3::Y * (0.5 + 0.7 * noise(i, blow.tick))) * force * near * light)
            });
        }
        for m in movers {
            if m.at.distance(root) > m.radius + self.reach { continue; }
            let push = m.velocity.with_y(0.);
            self.kick(|i, at, half| {
                let away = (at - m.at).with_y(0.);
                let inside = away.length() < m.radius * 0.8 + 0.4 * half.max_element();
                // Only what stands in the way, and only when it is not moving off already.
                (inside && away.dot(push) > 0. && at.y - m.at.y < 14.)
                    .then(|| (push * 0.5 + away.normalize_or_zero() * push.length() * 0.35) + Vec3::Y * (3. + 5. * noise(i, 77)))
            });
        }
    }

    fn kick(&mut self, force: impl Fn(u32, Vec3, Vec3) -> Option<Vec3>) {
        for i in 1..self.bodies.len() {
            let b = &mut self.bodies[i];
            let Some(v) = force(i as u32, b.at, b.half) else { continue };
            b.lets_go = 0.;
            b.v = (b.v + v).clamp_length_max(120.);
            b.spin = (b.spin + Vec3::Y.cross(v) * 0.09).clamp_length_max(14.);
            b.still = 0.;
            if let Some((cell, high)) = b.lies.take() { self.heap[cell] -= high; }
            self.awake = true;
        }
    }

    fn advance(&mut self, tick: f64, ground: &dyn Fn(f32, f32) -> Option<f32>) {
        let dt = ((tick - self.shown) / f64::from(generals_sim::time::LOGIC_HZ)) as f32;
        if dt <= 0. { return; }
        self.shown = tick;
        if !self.awake { return; }
        self.owed += dt.min(6.);
        while self.owed >= STEP && self.awake {
            self.owed -= STEP;
            self.step(ground);
        }
        if !self.awake { self.owed = 0.; }
        self.skin();
    }

    fn step(&mut self, ground: &dyn Fn(f32, f32) -> Option<f32>) {
        let age = self.age() - self.owed;
        let base = self.world.w_axis.y;
        let cell_area = (2. * self.reach / GRID as f32).powi(2);
        let mut awake = false;
        for i in 1..self.bodies.len() {
            let (at, half) = (self.bodies[i].at, self.bodies[i].half);
            if self.bodies[i].lies.is_some() { continue; }
            awake = true;
            if age < self.bodies[i].lets_go { continue; }
            let cell = self.cell(at.x, at.z);
            let heap = self.heap[cell];
            let floor = ground(at.x, at.z).unwrap_or(base) + heap;
            let b = &mut self.bodies[i];
            b.v.y -= GRAVITY * STEP;
            b.v *= 1. - 0.25 * STEP;
            b.at += b.v * STEP;
            b.turn = (Quat::from_scaled_axis(b.spin * STEP) * b.turn).normalize();
            // Height of the box above its centre, whichever way it lies.
            let axes = Vec3::AXES.map(|a| b.turn * a);
            let tall: f32 = axes.iter().zip(half.to_array()).map(|(a, h)| a.y.abs() * h).sum();
            // Broken pieces interlock, so they sink a little into each other.
            let deep = floor + tall * if heap > 0. { 0.72 } else { 0.94 } - b.at.y;
            if deep <= 0. { continue; }
            b.at.y += deep.min(1.2);
            let hit = -b.v.y;
            if hit > 0. { b.v.y = if hit > 16. { hit * 0.2 } else { 0. }; }
            let grip = (-10. * STEP).exp();
            b.v.x *= grip;
            b.v.z *= grip;
            // Topple onto the widest face that is already nearly down.
            let (flat, _) = axes.iter().zip(half.to_array())
                .map(|(a, h)| (*a * a.y.signum(), a.y.abs() * (1. + 1.2 * (1. - h / half.max_element()))))
                .max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((Vec3::Y, 1.));
            // Rubble leans. The amount differs from piece to piece.
            let lean = if heap > 0. { 0.55 } else { 0.10 };
            let goal = Vec3::new((noise(i as u32, 5) - 0.5) * lean, 1., (noise(i as u32, 6) - 0.5) * lean).normalize();
            b.spin = b.spin * (-8. * STEP).exp() + flat.cross(goal) * (52. * STEP);
            if b.v.length_squared() < 6. && b.spin.length_squared() < 0.25 { b.still += STEP } else { b.still = 0. }
            if b.still > 0.25 || age > b.lets_go + 9. && b.v.length_squared() < 60. {
                let volume = 8. * half.x * half.y * half.z * if b.solid { 0.34 } else if b.crumb { 0.5 } else { 0.10 };
                let high = (volume / cell_area).min(tall * 0.8);
                b.v = Vec3::ZERO;
                b.spin = Vec3::ZERO;
                b.lies = Some((cell, high));
                self.heap[cell] += high;
            }
        }
        self.awake = awake;
    }

    fn skin(&mut self) {
        let back = self.world.inverse();
        let size = Vec3::splat(self.scale);
        let sunk = Vec3::Y * (-0.9 * self.gone);
        let mut palette = Vec::with_capacity(self.bodies.len() + 1);
        palette.push(back * Mat4::from_translation(sunk) * self.world);
        let age = self.age();
        palette.extend(self.bodies[1..].iter().map(|b| {
            if b.crumb && age < b.lets_go { return back * Mat4::from_translation(b.at) * Mat4::from_scale(Vec3::splat(1e-6)); }
            back * Mat4::from_scale_rotation_translation(size, b.turn, b.at + sunk) * Mat4::from_translation(-b.rest)
        }));
        self.palette = Arc::new(palette);
    }
}

fn speed(damage: f32) -> f32 { (3.4 * damage.max(1.).powf(0.34)).clamp(8., 64.) }

#[derive(Default)]
pub(super) struct Ruins {
    pub standing: FxHashMap<ObjectId, Standing>,
    /// Buildings that died, waiting to be broken up.
    falls: Vec<(ObjectId, u32)>,
    newest: u32,
    blows: Vec<Blow>,
    shapes: FxHashMap<String, Option<Arc<Shape>>>,
    heaps: Vec<Ruin>,
}

impl Ruins {
    /// Deaths and blasts of the ticks since the last call.
    pub(super) fn hear(&mut self, falls: impl Iterator<Item = (ObjectId, u32)>, blows: impl Iterator<Item = Blow>, now: u32) {
        if now + 30 < self.newest { *self = Self::default(); }
        for fall in falls.filter(|f| f.1 + 60 > now) {
            if !self.falls.contains(&fall) && !self.heaps.iter().any(|r| r.id == fall.0) { self.falls.push(fall); }
        }
        self.newest = now;
        self.blows.clear();
        self.blows.extend(blows);
    }

    pub(super) fn holds(&self, id: ObjectId) -> bool { self.heaps.iter().any(|r| r.id == id) }

    pub(super) fn idle(&self) -> bool { self.heaps.is_empty() }

    /// Buildings whose model has to be broken up now.
    pub(super) fn take_falls(&mut self) -> Vec<(ObjectId, u32, Standing)> {
        std::mem::take(&mut self.falls).into_iter()
            .filter_map(|(id, tick)| self.standing.remove(&id).map(|s| (id, tick, s))).collect()
    }

    pub(super) fn shape(&mut self, name: &str, build: impl FnOnce() -> Option<Shape>) -> Option<Arc<Shape>> {
        if let Some(shape) = self.shapes.get(name) { return shape.clone(); }
        let shape = build().map(Arc::new);
        self.shapes.insert(name.to_owned(), shape.clone());
        shape
    }

    pub(super) fn known(&self, name: &str) -> Option<Arc<Shape>> { self.shapes.get(name).cloned().flatten() }

    pub(super) fn raise(&mut self, id: ObjectId, items: Vec<RenderItem>, shape: &Shape, world: Mat4, tick: u32) {
        if self.heaps.len() >= MOST {
            if let Some(oldest) = self.heaps.iter().position(|r| !r.kept) { self.heaps.remove(oldest); }
        }
        self.heaps.push(Ruin::new(id, items, shape, world, tick, &self.blows));
    }

    /// Move everything on to `tick` and hand out what the player may see.
    pub(super) fn draw(
        &mut self, tick: f64, movers: &[Mover], sites: &[(Vec3, f32)], kept: impl Fn(ObjectId) -> bool,
        fog: Option<&PresentationFowGrid>, ground: &dyn Fn(f32, f32) -> Option<f32>, mut show: impl FnMut(RenderItem),
    ) {
        let blows = std::mem::take(&mut self.blows);
        self.heaps.retain_mut(|r| {
            r.kept = kept(r.id);
            r.stir(&blows, movers);
            let before = r.shown;
            r.advance(tick, ground);
            // The ground takes old rubble, and builders clear what is in the way.
            let root = r.world.w_axis.truncate();
            let cleared = sites.iter().any(|(at, radius)| at.distance(root) < radius + 0.35 * r.reach);
            if !r.kept && (r.age() > LASTS || cleared || r.gone > 0.) && !r.awake {
                r.gone += ((r.shown - before) / f64::from(generals_sim::time::LOGIC_HZ)) as f32 * if cleared { 5. } else { 1. };
                r.skin();
            }
            r.gone < SINKS
        });
        for r in &mut self.heaps {
            let at = r.world.w_axis;
            let state = fog.map_or(PresentationFowGrid::CELL_VISIBLE, |f| f.state_at_world_xy(at.x, at.z));
            r.seen |= state == PresentationFowGrid::CELL_VISIBLE;
            if !r.seen || state == PresentationFowGrid::CELL_HIDDEN { continue; }
            for item in &r.items {
                let mut item = item.clone();
                item.fow_visibility = if state == PresentationFowGrid::CELL_VISIBLE { ObjectVisibility::VISIBLE } else { ObjectVisibility::FOGGED };
                item.admitted_skin = Some(AdmittedSkin::Pose(r.palette.clone()));
                item.construction_front = Some((r.heat(), 2));
                show(item);
            }
        }
        self.blows = blows;
    }
}

impl super::RenderPipeline {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn collect_ruins(
        &mut self, graphics: &crate::graphics::graphics_system::GraphicsSystem,
        frame: Option<&crate::presentation_frame::PresentationFrame>,
        units: &[crate::presentation_frame::UnitRenderInput], frustum: &[super::CullingPlane; 6], camera: Vec3, bypass: bool,
        #[cfg(feature = "game_client")] relief: Option<&generals_sim::environment::relief::GroundRelief>,
    ) {
        let Some(frame) = frame.filter(|f| f.host_physics_visuals.enhanced) else { return };
        let now = frame.frame.0;
        let (mut movers, mut sites) = (Vec::new(), Vec::new());
        let quiet = self.ruins.idle();
        for u in units {
            if u.is_structure {
                if u.under_construction && !quiet { sites.push((u.position, u.selection_radius)); }
                if u.destroyed || self.ruins.holds(u.id) { continue; }
                let Some(model) = u.draw_models.iter().find(|m| !m.model_key.trim().is_empty()) else { continue };
                match self.ruins.standing.get_mut(&u.id) {
                    Some(s) => {
                        s.seen = now;
                        if s.model != model.model_key { s.model.clone_from(&model.model_key); }
                        s.team = u.team_color;
                    }
                    None => {
                        let world = super::gameplay_to_render_transform(u.world_matrix_with_drawable_instance(None));
                        self.ruins.standing.insert(u.id, Standing { model: model.model_key.clone(), world, team: u.team_color, seen: now });
                    }
                }
            } else if !quiet && u.object_type == crate::presentation_frame::PresentationObjectType::Vehicle
                && u.velocity.length_squared() > 36. {
                movers.push(Mover { at: u.position, velocity: u.velocity, radius: u.selection_radius });
            }
        }
        for (id, tick, was) in self.ruins.take_falls() {
            let Some(model) = graphics.get_model(&was.model).cloned() else { continue };
            let shape = self.ruins.shape(&was.model, || {
                let axis = super::gameplay_to_render_axis_matrix();
                shatter::shatter(&model, axis, |i| {
                    let name = &model.meshes[i].name;
                    if ["MUZZLEFX", "BARRELFX", "HEADLIGHT"].iter().any(|k| name.contains(k)) { return None; }
                    model.mesh_local_transform_for_animation(i, 0, 0.)
                })
            });
            let Some(shape) = shape else { continue };
            let at = was.world.w_axis.truncate();
            let mut items: Vec<RenderItem> = shape.skins.iter().map(|(i, _)| {
                let mesh = &model.meshes[*i];
                let mut item = RenderItem::new(id, format!("{}{}", shatter::MODEL, was.model), *i, at, was.world, &mesh.material,
                    Self::render_pass_for_material(&mesh.material));
                item.apply_frozen_presentation_visuals(ObjectVisibility::VISIBLE, 0., was.team, false, [0.; 4]);
                item.apply_house_color_livery(&mesh.name);
                item
            }).collect();
            if !shape.core.indices.is_empty() {
                items.push(RenderItem::new(id, format!("{}{}", shatter::MODEL, was.model), usize::MAX, at, was.world,
                    &Default::default(), super::RenderPass::ForwardOpaque));
            }
            for item in &mut items { item.ruin = Some(shape.clone()); }
            self.ruins.raise(id, items, &shape, was.world, tick);
        }
        if self.ruins.idle() { return; }
        #[cfg(feature = "game_client")]
        let terrain = self.native_terrain.as_ref();
        let ground = |x: f32, z: f32| -> Option<f32> {
            #[cfg(feature = "game_client")]
            if let Some(h) = terrain.and_then(|t| t.rendered_ground_height(x, z, relief)) { return Some(h); }
            frame.world_env.sample_gameplay_terrain_height(x, z)
        };
        let items = &mut self.render_items;
        self.ruins.draw(
            self.interpolation.shown_tick(now), &movers, &sites, |id| frame.objects.by_id(id).is_some(),
            (!bypass).then_some(&frame.fow_grid), &ground,
            |mut item| {
                let at = item.world_position;
                if frustum.iter().any(|p| p.normal.dot(at) + p.distance < -90.) { return; }
                item.distance = at.distance(camera);
                items.push(item);
            },
        );
        self.ruins.standing.retain(|_, s| now <= s.seen + 90);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tower() -> Shape {
        let mut pieces = vec![Piece { at: Vec3::ZERO, half: Vec3::ONE, solid: false, crumb: false, floor: false }];
        for i in 0..64 {
            let p = Vec3::new((i % 4) as f32, (i / 16) as f32 + 0.5, (i / 4 % 4) as f32);
            pieces.push(Piece { at: (p - Vec3::new(1.5, 0., 1.5)) * 10., half: Vec3::new(5., 5., 1.5), solid: true, crumb: false, floor: false });
        }
        Shape { skins: Vec::new(), core: crate::assets::models::W3DMesh::new("t".into()), pieces, radius: 20. }
    }

    fn settle(r: &mut Ruin, from: f64) -> f64 {
        let mut tick = from;
        while r.awake {
            tick += 1.;
            assert!(tick < from + 600., "never came to rest");
            r.advance(tick, &|_, _| Some(0.));
        }
        tick
    }

    #[test]
    fn a_building_falls_into_a_low_heap_that_the_next_blast_scatters() {
        let blow = Blow { at: Vec3::new(-18., 0., 0.), tick: 100, damage: 900., reach: 40. };
        let mut r = Ruin::new(ObjectId(7), Vec::new(), &tower(), Mat4::IDENTITY, 100, &[blow]);
        assert!((r.palette[5].w_axis.truncate()).length() < 1e-3, "nothing has moved yet");
        let done = settle(&mut r, 100.);
        assert!(r.bodies[1..].iter().all(|b| b.at.is_finite() && b.at.y > 0.2 && b.at.y < 24.));
        let high = r.bodies[1..].iter().map(|b| b.at.y).sum::<f32>() / 64.;
        assert!((1.5..12.).contains(&high), "heap {high}");
        let drift = r.bodies[1..].iter().map(|b| b.at.x).sum::<f32>() / 64.;
        assert!(drift > 1., "it falls away from the blast: {drift}");
        let before: Vec<Vec3> = r.bodies.iter().map(|b| b.at).collect();
        r.stir(&[Blow { at: Vec3::ZERO, tick: done as u32 + 5, damage: 600., reach: 30. }], &[]);
        assert!(r.awake);
        settle(&mut r, done);
        assert!(r.bodies.iter().zip(&before).filter(|(b, p)| b.at.distance(**p) > 3.).count() > 20);
        assert!(r.heap.iter().all(|h| *h > -0.01));
    }
}
