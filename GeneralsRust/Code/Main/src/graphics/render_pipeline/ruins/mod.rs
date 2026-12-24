//! What becomes of a building. The first serious hit turns its own model into
//! solid pieces that still stand on each other. Hits knock out the pieces they
//! land on, and whatever no longer rests on something that reaches the ground
//! comes down after them. Repairs put pieces back. When it dies the rest lose
//! their footing in a wave and the heap stays on the field. Later blasts throw
//! it about again and vehicles plough through it.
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

/// A hit on a building that still stands: where, and the health it left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Knock {
    pub id: ObjectId,
    pub at: Vec3,
    pub tick: u32,
    pub left: f32,
}

/// Something heavy on the move.
#[derive(Clone, Copy, Debug)]
pub(super) struct Mover {
    pub at: Vec3,
    pub velocity: Vec3,
    pub radius: f32,
}

/// How a building looked while it stood.
#[derive(Clone)]
pub(super) struct Standing {
    /// Plain walls all the way: no turret, no second model on top.
    pub breaks: bool,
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
    floor: bool,
    /// Storey behind the walls. In sight as soon as the building is made of pieces.
    room: bool,
    /// On its way back into the wall: from where, and how far along.
    mend: Option<(Vec3, Quat, f32)>,
}

impl Body {
    fn stands(&self) -> bool { self.lets_go.is_infinite() && self.mend.is_none() }
}

/// Health at which a building starts to come apart, and the share of its
/// pieces that are gone when it is about to die.
const CRACKS: f32 = 0.97;
const HOLLOW: f32 = 0.5;
/// How much farther than it was built to a piece can reach for support.
const SLACK: f32 = 5.;
const MENDS: f32 = 0.8;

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
    /// Pieces that touch, while the building still stands.
    joints: Vec<(u16, u16)>,
    /// How far each piece leaned while the building was whole, and on how many it lay.
    built: Vec<(f32, u16)>,
    pub(super) upright: bool,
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
    /// The same for bare insides, which stay out of sight behind a sound wall.
    inside: Arc<Vec<Mat4>>,
}

/// Share of a building that is off its walls with `left` of its health. The
/// first hits already take a bite; the last ones find little to knock loose.
fn worn(left: f32) -> f32 { ((CRACKS - left) / CRACKS).clamp(0., 1.).powf(0.6) * HOLLOW }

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
        let mut bodies: Vec<Body> = shape.pieces.iter().enumerate().map(|(i, Piece { at, half, solid, crumb, floor, room })| {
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
                still: 0., lies: None, solid: *solid, crumb: *crumb, floor: *floor, room: *room, mend: None,
            }
        }).collect();
        bodies[0].lets_go = f32::INFINITY;
        let mut ruin = Self {
            id, items, world, scale: size, reach, born: f64::from(tick), shown: f64::from(tick), owed: 0., bodies,
            joints: Vec::new(), built: Vec::new(), upright: false,
            heap: vec![0.; GRID * GRID], awake: true, gone: 0., felt: tick, kept: false, seen: false,
            palette: Arc::default(), inside: Arc::default(),
        };
        ruin.skin();
        ruin
    }

    /// Still in one piece, but made of pieces.
    fn cracked(id: ObjectId, items: Vec<RenderItem>, shape: &Shape, world: Mat4, tick: u32) -> Self {
        let mut ruin = Self::new(id, items, shape, world, tick, &[]);
        ruin.upright = true;
        for b in &mut ruin.bodies { (b.lets_go, b.v, b.spin) = (f32::INFINITY, Vec3::ZERO, Vec3::ZERO); }
        let near = 1.2 * ruin.scale;
        let solid: Vec<usize> = (1..ruin.bodies.len()).filter(|&i| !ruin.bodies[i].crumb && !ruin.bodies[i].floor).collect();
        for (k, &i) in solid.iter().enumerate() {
            for &j in &solid[k + 1..] {
                let (a, b) = (&ruin.bodies[i], &ruin.bodies[j]);
                let gap = (a.at - b.at).abs() - a.half - b.half;
                if gap.max_element() < near { ruin.joints.push((i as u16, j as u16)); }
            }
        }
        ruin.built = ruin.leans().into_iter().zip(ruin.rests()).collect();
        ruin.awake = false;
        ruin.skin();
        ruin
    }

    /// Share of the walls that has come down.
    fn lost(&self) -> f32 {
        let (mut all, mut gone) = (0., 0.);
        for b in self.bodies[1..].iter().filter(|b| !b.crumb && !b.floor && !b.room) {
            let size = b.half.x * b.half.y + b.half.y * b.half.z + b.half.x * b.half.z;
            all += size;
            if !b.stands() && b.mend.is_none() { gone += size; }
        }
        if all > 0. { gone / all } else { 0. }
    }

    fn drop_piece(&mut self, i: usize, delay: f32, v: Vec3) {
        let age = self.age() - self.owed;
        let b = &mut self.bodies[i];
        let r = |lane| noise(i as u32 ^ self.felt, lane) - 0.5;
        (b.lets_go, b.mend, b.lies, b.still) = (age + delay, None, None, 0.);
        b.v = v + Vec3::new(r(3), 0.3 * r(4), r(5)) * 5.;
        b.spin = Vec3::Y.cross(v) * 0.06 + Vec3::new(r(6), r(7), r(8)) * 2.;
        let (at, reach) = (b.at, b.half.max_element() * 1.3);
        // Some of the filling spills out with its wall.
        for (k, c) in self.bodies.iter_mut().enumerate().filter(|(_, c)| c.crumb && c.lets_go.is_infinite()) {
            if c.at.distance_squared(at) < reach * reach {
                c.lets_go = age + delay + 0.1 * noise(k as u32, 9);
                c.v = v * (0.7 + noise(k as u32, 10)) + Vec3::Y * 4. * noise(k as u32, 11);
            }
        }
        self.awake = true;
    }

    /// A hit on the standing building. Takes out what it lands on until the
    /// damage shows, then whatever that was holding up.
    fn knock(&mut self, knock: &Knock) {
        self.felt = knock.tick;
        let goal = worn(knock.left);
        let root = self.world.w_axis.truncate();
        let inward = (root - knock.at).with_y(0.).normalize_or_zero();
        let mut near: Vec<(f32, usize)> = self.bodies.iter().enumerate().skip(1)
            .filter(|(_, b)| b.stands() && !b.crumb && !b.floor)
            .map(|(i, b)| (b.at.distance(knock.at) * (0.75 + 0.5 * noise(i as u32, 21)) * if b.room { 1.7 } else { 1. }, i)).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (far, i) in near {
            if self.lost() >= goal { break; }
            let out = (self.bodies[i].at - knock.at).normalize_or(Vec3::Y) * 0.35 - inward * (0.4 + 0.5 * noise(i as u32, 22));
            self.drop_piece(i, 0.004 * far, (out + Vec3::Y * 0.3) * (22. - 0.4 * far).max(5.));
            self.undermine();
        }
    }

    /// How far each standing piece leans sideways, over the pieces next to it,
    /// before it finds something that takes its weight to the ground.
    fn leans(&self) -> Vec<f32> {
        let mut lean = vec![f32::INFINITY; self.bodies.len()];
        let base = self.world.w_axis.y;
        let mut beside = vec![Vec::new(); self.bodies.len()];
        for &(a, b) in &self.joints {
            if self.bodies[a as usize].stands() && self.bodies[b as usize].stands() {
                beside[a as usize].push(b as usize);
                beside[b as usize].push(a as usize);
            }
        }
        let mut open = std::collections::VecDeque::new();
        for (i, b) in self.bodies.iter().enumerate().skip(1) {
            // A lone tall shard has nothing to keep it from tipping over.
            let shard = beside[i].is_empty() && b.half.y > 1.2 * b.half.x.max(b.half.z);
            if b.stands() && !b.crumb && !b.floor && !shard && b.at.y - b.half.y < base + 5. * self.scale {
                lean[i] = 0.;
                open.push_back(i);
            }
        }
        while let Some(i) = open.pop_front() {
            for &j in &beside[i] {
                let (a, b) = (&self.bodies[i], &self.bodies[j]);
                let aside = (a.at - b.at).xz().length();
                // Resting on top costs next to nothing, hanging from above a lot.
                let load = lean[i] + if b.at.y - b.half.y > a.at.y { 0.15 * aside }
                    else if b.at.y + b.half.y < a.at.y { 2. * aside + a.at.y - b.at.y } else { aside };
                if load + 0.01 < lean[j] {
                    lean[j] = load;
                    open.push_back(j);
                }
            }
        }
        lean
    }

    /// How many standing pieces each one rests on.
    fn rests(&self) -> Vec<u16> {
        let mut rests = vec![0; self.bodies.len()];
        for &(a, b) in &self.joints {
            for (i, j) in [(a as usize, b as usize), (b as usize, a as usize)] {
                let (on, under) = (&self.bodies[i], &self.bodies[j]);
                if under.stands() && !under.room && under.at.y < on.at.y - on.half.y { rests[i] += 1; }
            }
        }
        rests
    }

    /// Whatever has lost the support it was built on comes down, and then what
    /// that was holding up, until all that is left is really held.
    fn undermine(&mut self) {
        for round in 0..24 {
            let (lean, rests) = (self.leans(), self.rests());
            let loose: Vec<usize> = (1..self.bodies.len()).filter(|&i| {
                let b = &self.bodies[i];
                b.stands() && !b.crumb && !b.floor && (lean[i] > (self.built[i].0 * 1.2).max(self.built[i].0 + SLACK * self.scale)
                    || self.built[i].1 > 0 && lean[i] > 0. && rests[i] * 2 <= self.built[i].1)
            }).collect();
            if loose.is_empty() { break; }
            for i in loose { self.drop_piece(i, 0.1 + 0.14 * round as f32 + 0.22 * noise(i as u32, 23), Vec3::ZERO); }
        }
    }

    /// Builders put back what the health says should be there.
    fn repair(&mut self, left: f32) {
        let goal = worn(left);
        if self.bodies.iter().filter(|b| b.mend.is_some()).count() > 2 || self.lost() <= if goal > 0. { goal + 0.03 } else { 0. } { return; }
        // From the ground up.
        let next = (1..self.bodies.len()).filter(|&i| {
            let b = &self.bodies[i];
            !b.crumb && !b.floor && !b.stands() && b.lies.is_some()
        }).min_by(|&a, &b| self.bodies[a].rest.y.total_cmp(&self.bodies[b].rest.y));
        if let Some(i) = next { self.lift(i); }
    }

    fn lift(&mut self, i: usize) {
        let b = &mut self.bodies[i];
        if let Some((cell, high)) = b.lies.take() { self.heap[cell] = (self.heap[cell] - high).max(0.); }
        b.mend = Some((b.at, b.turn, 0.));
        b.lets_go = f32::INFINITY;
        self.awake = true;
        // Its crumbs are swept away with it.
        let (home, reach) = (self.world.transform_point3(self.bodies[i].rest), self.bodies[i].half.max_element() * 1.3);
        for c in self.bodies.iter_mut().filter(|c| c.crumb && c.lets_go.is_finite()) {
            if self.world.transform_point3(c.rest).distance_squared(home) < reach * reach {
                if let Some((cell, high)) = c.lies.take() { self.heap[cell] = (self.heap[cell] - high).max(0.); }
                (c.lets_go, c.v, c.spin, c.still) = (f32::INFINITY, Vec3::ZERO, Vec3::ZERO, 0.);
                c.at = self.world.transform_point3(c.rest);
            }
        }
    }

    /// The end: everything that still stood lets go.
    fn fell(&mut self, tick: u32, shape: &Shape, blows: &[Blow]) {
        let end = Self::new(self.id, Vec::new(), shape, self.world, tick, blows);
        let age = self.age() - self.owed;
        for (b, e) in self.bodies.iter_mut().zip(end.bodies).skip(1) {
            if b.mend.is_none() && !b.lets_go.is_infinite() { continue; }
            (b.mend, b.v, b.spin, b.still) = (None, e.v, e.spin, 0.);
            b.lets_go = age + e.lets_go;
        }
        (self.upright, self.awake, self.felt) = (false, true, tick);
        // The clock of the heap starts now. Loosened pieces keep their place in it.
        let shift = age.max(0.);
        self.born += f64::from(shift) * f64::from(generals_sim::time::LOGIC_HZ);
        for b in &mut self.bodies[1..] { b.lets_go -= shift; }
    }

    fn age(&self) -> f32 { ((self.shown - self.born) / f64::from(generals_sim::time::LOGIC_HZ)) as f32 }

    pub(super) fn heat(&self) -> f32 { if self.upright { 0. } else { (-self.age() / 9.).exp() } }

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
            // A standing wall answers to `knock`.
            if self.upright && b.lies.is_none() { continue; }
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
            if self.bodies[i].lies.is_some() || self.bodies[i].stands() { continue; }
            if let Some((from, turn, t)) = self.bodies[i].mend {
                let home = self.world.transform_point3(self.bodies[i].rest);
                let straight = self.world.to_scale_rotation_translation().1;
                let b = &mut self.bodies[i];
                let t = (t + STEP / MENDS).min(1.);
                let k = t * t * (3. - 2. * t);
                b.at = from.lerp(home, k) + Vec3::Y * (4. * k * (1. - k) * 7.);
                b.turn = turn.slerp(straight, k);
                b.mend = (t < 1.).then_some((from, turn, t));
                (b.v, b.spin) = (Vec3::ZERO, Vec3::ZERO);
                awake = true;
                continue;
            }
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
        self.inside = if self.bodies[1..].iter().any(Body::stands) {
            let mut inside = Vec::clone(&self.palette);
            for (m, b) in inside.iter_mut().zip(&self.bodies).skip(1) {
                if b.stands() && !(b.room && self.upright) { *m = back * Mat4::from_translation(b.at) * Mat4::from_scale(Vec3::splat(1e-6)); }
            }
            Arc::new(inside)
        } else { self.palette.clone() };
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
    knocks: Vec<Knock>,
    heard: u32,
    shapes: FxHashMap<String, Option<Arc<Shape>>>,
    heaps: Vec<Ruin>,
}

impl Ruins {
    /// Deaths and blasts of the ticks since the last call.
    pub(super) fn hear(&mut self, falls: impl Iterator<Item = (ObjectId, u32)>, blows: impl Iterator<Item = Blow>, knocks: &[Knock], now: u32) {
        if now + 30 < self.newest { *self = Self::default(); }
        self.knocks.extend(knocks.iter().filter(|k| k.tick > self.heard).copied());
        self.heard = knocks.iter().map(|k| k.tick).fold(self.heard, u32::max);
        for fall in falls.filter(|f| f.1 + 60 > now) {
            if !self.falls.contains(&fall) && !self.heaps.iter().any(|r| r.id == fall.0 && !r.upright) { self.falls.push(fall); }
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

    /// Buildings hit hard enough to start coming apart.
    fn take_cracks(&mut self) -> Vec<(ObjectId, u32, Standing)> {
        let mut out: Vec<(ObjectId, u32, Standing)> = Vec::new();
        for k in &self.knocks {
            if k.left >= CRACKS || k.left <= 0. || self.heaps.len() + out.len() >= MOST || out.iter().any(|o| o.0 == k.id)
                || self.heaps.iter().any(|r| r.id == k.id) { continue; }
            if let Some(s) = self.standing.get(&k.id).filter(|s| s.breaks) { out.push((k.id, k.tick, s.clone())); }
        }
        out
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

    /// Finish off a building that was already coming apart.
    fn fell(&mut self, id: ObjectId, tick: u32) -> bool {
        let Some(at) = self.heaps.iter().position(|r| r.id == id && r.upright) else { return false };
        let Some(shape) = self.heaps[at].items.iter().find_map(|i| i.ruin.clone()) else { return false };
        self.heaps[at].fell(tick, &shape, &self.blows);
        true
    }

    /// Move everything on to `tick` and hand out what the player may see.
    pub(super) fn draw(
        &mut self, tick: f64, movers: &[Mover], sites: &[(Vec3, f32)], health: impl Fn(ObjectId) -> Option<f32>,
        fog: Option<&PresentationFowGrid>, ground: &dyn Fn(f32, f32) -> Option<f32>, mut show: impl FnMut(RenderItem),
    ) {
        let blows = std::mem::take(&mut self.blows);
        let knocks = std::mem::take(&mut self.knocks);
        self.heaps.retain_mut(|r| {
            let left = health(r.id);
            r.kept = left.is_some();
            if r.upright {
                let id = r.id;
                for k in knocks.iter().filter(|k| k.id == id) { r.knock(k); }
                // Sold, or whole again.
                let Some(left) = left else { return false };
                r.repair(left);
                if left > 0.97 && !r.awake && r.lost() <= 0. { return false; }
            }
            r.stir(&blows, movers);
            let before = r.shown;
            r.advance(tick, ground);
            // The ground takes old rubble, and builders clear what is in the way.
            let root = r.world.w_axis.truncate();
            let cleared = sites.iter().any(|(at, radius)| at.distance(root) < radius + 0.35 * r.reach);
            if !r.kept && !r.upright && (r.age() > LASTS || cleared || r.gone > 0.) && !r.awake {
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
                item.admitted_skin = Some(AdmittedSkin::Pose(if item.mesh_index == usize::MAX { r.inside.clone() } else { r.palette.clone() }));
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
                let breaks = !u.under_construction && u.draw_models.iter().filter(|m| !m.model_key.trim().is_empty()).count() == 1
                    && frame.objects.by_id(u.id).is_some_and(|o| !o.has_weapon);
                match self.ruins.standing.get_mut(&u.id) {
                    Some(s) => {
                        s.breaks = breaks;
                        s.seen = now;
                        if s.model != model.model_key { s.model.clone_from(&model.model_key); }
                        s.team = u.team_color;
                    }
                    None => {
                        let world = super::gameplay_to_render_transform(u.world_matrix_with_drawable_instance(None));
                        self.ruins.standing.insert(u.id, Standing { breaks, model: model.model_key.clone(), world, team: u.team_color, seen: now });
                    }
                }
            } else if !quiet && u.object_type == crate::presentation_frame::PresentationObjectType::Vehicle
                && u.velocity.length_squared() > 36. {
                movers.push(Mover { at: u.position, velocity: u.velocity, radius: u.selection_radius });
            }
        }
        let mut work: Vec<_> = self.ruins.take_cracks().into_iter().map(|c| (c, false)).collect();
        work.extend(self.ruins.take_falls().into_iter().map(|f| (f, true)));
        for ((id, tick, was), dead) in work {
            if dead && self.ruins.fell(id, tick) { continue; }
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
            if dead { self.ruins.raise(id, items, &shape, was.world, tick); }
            else { self.ruins.heaps.push(Ruin::cracked(id, items, &shape, was.world, tick.saturating_sub(1))); }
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
            self.interpolation.shown_tick(now), &movers, &sites, |id| frame.objects.by_id(id).map(|o| if o.health_max > 0. { o.health_current / o.health_max } else { 1. }),
            (!bypass).then_some(&frame.fow_grid), &ground,
            |mut item| {
                let at = item.world_position;
                if frustum.iter().any(|p| p.normal.dot(at) + p.distance < -90.) { return; }
                item.distance = at.distance(camera);
                items.push(item);
            },
        );
        // One that is coming apart is watched through its pieces instead.
        let heaps = &self.ruins.heaps;
        self.ruins.standing.retain(|id, s| now <= s.seen + 90 || heaps.iter().any(|r| r.upright && r.id == *id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tower() -> Shape {
        let mut pieces = vec![Piece { at: Vec3::ZERO, half: Vec3::ONE, solid: false, crumb: false, floor: false, room: false }];
        for i in 0..64 {
            let p = Vec3::new((i % 4) as f32, (i / 16) as f32 + 0.5, (i / 4 % 4) as f32);
            pieces.push(Piece { at: (p - Vec3::new(1.5, 0., 1.5)) * 10., half: Vec3::new(5., 5., 1.5), solid: true, crumb: false, floor: false, room: false });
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
    fn hits_knock_out_the_foot_of_a_wall_and_what_stood_on_it_follows() {
        let shape = tower();
        let mut r = Ruin::cracked(ObjectId(7), Vec::new(), &shape, Mat4::IDENTITY, 100);
        assert!(r.lost() == 0. && !r.awake && r.joints.len() > 100);
        r.shown = 110.;
        r.knock(&Knock { id: ObjectId(7), at: Vec3::new(-20., 4., 0.), tick: 110, left: 0.55 });
        let lost = r.lost();
        assert!((0.15..0.75).contains(&lost), "{lost}");
        // Nothing hangs in the air over the hole.
        let lean = r.leans();
        for (i, b) in r.bodies.iter().enumerate().skip(1).filter(|(_, b)| b.stands()) {
            assert!(lean[i] <= (r.built[i].0 * 1.2).max(r.built[i].0 + SLACK), "{i} at {} leans {}", b.at, lean[i]);
        }
        let mut tick = settle(&mut r, 110.);
        for _ in 0..4000 { tick += 1.; r.repair(1.); r.advance(tick, &|_, _| Some(0.)); }
        assert!(r.lost() == 0. && !r.awake, "mended: {}", r.lost());
        r.fell(tick as u32, &shape, &[]);
        assert!(r.awake && !r.upright);
        settle(&mut r, tick);
        assert!(r.lost() > 0.99);
    }

    /// Four walls and a wide roof of tiles: whole, the middle holds; with a wall
    /// gone, the roof along it comes down and the far side stays.
    #[test]
    fn a_roof_comes_down_where_its_wall_is_gone() {
        let mut shape = tower();
        shape.pieces.truncate(1);
        let mut add = |at: Vec3, half: Vec3| shape.pieces.push(Piece { at, half, solid: true, crumb: false, floor: false, room: false });
        for i in 0..6 {
            let along = i as f32 * 10. - 25.;
            for side in [-30., 30.] {
                add(Vec3::new(side, 6., along), Vec3::new(1., 6., 5.));
                add(Vec3::new(along, 6., side), Vec3::new(5., 6., 1.));
            }
            for k in 0..6 { add(Vec3::new(along, 12.5, k as f32 * 10. - 25.), Vec3::new(5., 0.5, 5.)); }
        }
        let mut r = Ruin::cracked(ObjectId(7), Vec::new(), &shape, Mat4::IDENTITY, 100);
        r.undermine();
        assert!(r.lost() == 0., "a whole house stands");
        for i in 1..r.bodies.len() { if r.bodies[i].at.x < -29. { r.drop_piece(i, 0., Vec3::ZERO); } }
        r.undermine();
        let roof = |x: f32| r.bodies.iter().skip(1).filter(|b| b.at.y > 12. && (b.at.x - x).abs() < 1. && b.stands()).count();
        assert!(roof(-25.) <= 2, "{} tiles hang over the gap", roof(-25.));
        assert_eq!(roof(25.), 6);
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
