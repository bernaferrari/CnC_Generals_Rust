//! Living bodies for infantry. Retail clips move three rigid pieces per leg at
//! a fixed rate, so every copy of a man glides in step. Here the body is
//! solved from what he is doing: feet follow the ground he covers, the rifle
//! points where he shoots, hits push him, and death lets go of the joints.
//! Presentation only. It never feeds back into the simulation.
//!
//! Units and axes are the game's own (Z up, X forward, Y left, 13 units tall).
use super::{Mat4, ObjectID, Vec3};
use crate::game_logic::gunnery::{kneels, noise};
use game_engine::common::fast_hash::FxHashMap;
use glam::{Mat3, Quat, Vec2, Vec3A};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

pub(in crate::graphics) mod kit;
mod fall;
mod follow;
use fall::Fall;
use kit::{Hold, Outfit, Stance, JOINTS};

const THIGH: f32 = 3.5;
const SHIN: f32 = 3.42;
const UPPER: f32 = 1.95;
const FOREARM: f32 = 1.9;
const HIP: f32 = 0.72;
const SHOULDER: f32 = 1.5;
const ANKLE: f32 = 0.71;
const CONTACT_JOINTS: [usize; 4] = [11, 14, 0, 2];
/// Shoulders above the chest joint, the chest above the hips, head above chest.
const YOKE: f32 = 1.26;
const SPINE: f32 = 2.37;
const NECK: f32 = 2.12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Act {
    #[default]
    None,
    /// Planting, capturing, repairing: hands busy, low.
    Work,
    Parachute,
    Surrender,
}

/// Everything the solver reads, in world space with Z up.
#[derive(Clone, Copy)]
pub(super) struct Motion {
    pub generation: u64,
    /// Simulation tick on screen (30 per second), with its fraction.
    pub tick: f64,
    pub root: Vec3,
    pub yaw: f32,
    pub scale: f32,
    pub velocity: Vec3,
    /// Has a hostile in his sights.
    pub engaged: bool,
    pub target: Option<Vec3>,
    /// Sequence of the latest discharge. A change is a shot.
    pub fired: u64,
    pub health: f32,
    /// Attitude the logic gave the last impact, toward local (x, y).
    pub shove: [f32; 2],
    pub dead: bool,
    /// Burnt to ash where he stood. How much of him has blown away, and where to.
    pub ash: f32,
    pub scatter: Vec2,
    pub airborne: bool,
    pub prone: bool,
    pub panic: bool,
    pub loaded: bool,
    pub act: Act,
}

pub(super) struct Drive<'a> {
    motion: Motion,
    pub ground: &'a dyn Fn(f32, f32) -> Option<f32>,
}

impl std::ops::Deref for Drive<'_> {
    type Target = Motion;
    fn deref(&self) -> &Motion { &self.motion }
}

#[cfg(test)]
impl std::ops::DerefMut for Drive<'_> {
    fn deref_mut(&mut self) -> &mut Motion { &mut self.motion }
}

#[derive(Clone, Copy)]
struct RetainedSoldier {
    key: (ObjectID, u32),
    outfit: Outfit,
    motion: Motion,
    deck: Option<f32>,
}

#[derive(Clone, Copy, Default)]
struct Spring {
    x: f32,
    v: f32,
}

impl Spring {
    fn step(&mut self, target: f32, stiffness: f32, damping: f32, dt: f32) {
        // Semi-implicit, stable for the frame steps the caller allows.
        self.v += ((target - self.x) * stiffness - self.v * damping) * dt;
        self.x += self.v * dt;
    }
}

/// World frame of each joint, before the outfit's extra slots.
type Frames = [(Vec3, Mat3); JOINTS];

struct Body {
    generation: u64,
    tick: f64,
    root: Vec3,
    yaw: f32,
    clock: f32,
    dt: f32,
    phase: f32,
    travel: Vec3,
    speed: f32,
    turn: f32,
    walk: f32,
    aim: f32,
    crouch: f32,
    prone: f32,
    act: f32,
    acting: Act,
    settled: f32,
    aim_yaw: f32,
    aim_pitch: f32,
    recoil: Spring,
    pitch: Spring,
    roll: Spring,
    sway: Spring,
    health: f32,
    fired: u64,
    feet: [f32; 2],
    frames: Frames,
    // A retained render item may still own the last submitted pose. Only
    // recycle a buffer once all of its readers have released it.
    palettes: [Option<Arc<Vec<Mat4>>>; 2],
    displayed_palette: usize,
    fall: Option<Box<Fall>>,
    ash: f32,
    /// Draws since he was last on screen.
    unseen: u32,
}

#[derive(Default)]
pub(super) struct Soldiers {
    retained: Vec<RetainedSoldier>,
    bodies: FxHashMap<(ObjectID, u32), Body>,
    solves: usize,
    allocations: usize,
    /// Ash men the wind just took: feet, direction, height.
    pub(super) scattered: Vec<(Vec3, Vec2, f32)>,
}

fn ease(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// X along `x`, Y as near to `y` as the right angle allows.
fn aligned(x: Vec3, y: Vec3) -> Mat3 {
    let x = x.normalize_or(Vec3::X);
    let y = (y - x * x.dot(y)).try_normalize().unwrap_or_else(|| x.any_orthonormal_vector());
    Mat3::from_cols(x, y, x.cross(y))
}

/// Torso axes (X forward, Y left, Z up) to a spine joint (X up, Y forward, Z left).
fn upright(q: Quat) -> Mat3 {
    Mat3::from_cols(q * Vec3::Z, q * Vec3::X, q * Vec3::Y)
}

/// Bend a two bone limb toward `pole`. Returns the middle joint and the end it reached.
fn bend(from: Vec3, to: Vec3, a: f32, b: f32, pole: Vec3) -> (Vec3, Vec3) {
    let d = to - from;
    let long = d.length();
    let x = d.try_normalize().unwrap_or(Vec3::NEG_Z);
    let reach = long.clamp((a - b).abs() + 0.05, (a + b) * 0.998);
    let along = (a * a - b * b + reach * reach) / (2. * reach);
    let out = (a * a - along * along).max(0.).sqrt();
    let side = (pole - x * x.dot(pole)).try_normalize().unwrap_or_else(|| x.any_orthonormal_vector());
    (from + x * along + side * out, from + x * reach)
}

fn turn_to(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

impl Soldiers {
    /// Forget men that left the screen. The fallen are remembered for a while,
    /// or they would collapse again whenever the camera came back.
    pub(super) fn begin_draw(&mut self) {
        self.retained.clear();
        self.solves = 0;
        self.allocations = 0;
        self.bodies.retain(|_, body| {
            body.unseen += 1;
            if body.unseen > 1 {
                body.palettes = [None, None];
            }
            body.unseen <= if body.fall.is_some() { 4000 } else { 1 }
        });
    }

    /// Solve one man. The palette is relative to `world` (render space), so the
    /// item's own interpolation and culling keep working.
    pub(super) fn pose(&mut self, key: (ObjectID, u32), outfit: &Outfit, drive: &Drive<'_>, world: Mat4) -> Option<Arc<Vec<Mat4>>> {
        if !drive.root.is_finite() || !drive.yaw.is_finite() || !(drive.scale > 0.01) {
            return None;
        }
        let id = key.0 .0;
        let drive = &Drive { motion: Motion { scale: drive.scale * outfit.figure.tall, ..drive.motion }, ground: drive.ground };
        let fresh = |b: &Body| b.generation != drive.generation || b.root.distance_squared(drive.root) > 3600.;
        let stranger = self.bodies.get(&key).is_none_or(fresh);
        if stranger {
            self.bodies.insert(key, Body::new(id, drive));
        }
        let body = self.bodies.get_mut(&key)?;
        body.unseen = 0;
        body.advance(id, outfit, drive, stranger);
        let stands = generals_sim::environment::landscape::ASH_STANDS;
        if drive.ash >= stands && std::mem::replace(&mut body.ash, drive.ash) < stands && !stranger {
            self.scattered.push((drive.root, drive.scatter, 11. * drive.scale));
        }
        // Render space swaps Y and Z on both sides of every matrix.
        let swap = Mat4::from_cols_array(&[1., 0., 0., 0., 0., 0., 1., 0., 0., 1., 0., 0., 0., 0., 0., 1.]);
        let back = world.inverse() * swap;
        if !back.is_finite() {
            return None;
        }
        // Small differences in build keep a squad from looking stamped.
        let build = drive.scale * (1.06 + 0.08 * noise(id, 1));
        let girth = drive.scale * (1.08 + 0.1 * noise(id, 2)) * outfit.figure.wide;
        let matrix = |i: usize, size: Vec3| {
            let (p, r) = body.frames[i];
            let basis = r * Mat3::from_diagonal(size);
            back * Mat4::from_mat3_translation(basis, p) * swap
        };
        self.solves += 1;
        let slot = body.palettes.iter_mut().position(|slot| {
            slot.as_mut().is_some_and(|p| Arc::get_mut(p).is_some())
        }).or_else(|| body.palettes.iter().position(Option::is_none)).unwrap_or(0);
        let storage = &mut body.palettes[slot];
        if storage.as_mut().and_then(Arc::get_mut).is_none() {
            self.allocations += 1;
            *storage = Some(Arc::new(Vec::with_capacity(outfit.slots())));
        }
        let owned = storage.as_mut()?;
        let palette = Arc::get_mut(owned)?;
        palette.clear();
        let gun = if matches!(outfit.hold, Hold::Shoulder | Hold::Heavy) { 0.88 } else { 0.85 } * outfit.figure.gun;
        for i in 0..JOINTS {
            let size = match i {
                15 => Vec3::splat(gun * drive.scale),
                2 => Vec3::splat(build * 1.12 * outfit.figure.head),
                0 => Vec3::new(girth, girth, build),
                _ => Vec3::new(build, girth, girth),
            };
            palette.push(matrix(i, size));
        }
        let hidden = |m: Mat4| Mat4::from_translation(m.w_axis.truncate()) * Mat4::from_scale(Vec3::splat(1e-6));
        let head = palette[2];
        let pick = (noise(id, 3) * outfit.heads.len() as f32) as usize;
        for i in 0..outfit.heads.len() {
            palette.push(if i == pick.min(outfit.heads.len() - 1) { head } else { hidden(head) });
        }
        if outfit.load.is_some() {
            let chest = palette[1];
            palette.push(if drive.loaded && !drive.dead { chest } else { hidden(chest) });
            if drive.loaded || (outfit.hold == Hold::Tool && body.act < 0.3 && body.aim < 0.3) {
                palette[15] = hidden(palette[15]);
            }
        }
        body.displayed_palette = slot;
        Some(Arc::clone(owned))
    }

    /// He has fallen and nothing about him moves any more.
    pub(super) fn at_rest(&self, id: ObjectID) -> bool {
        self.bodies.iter().find(|(key, _)| key.0 == id).is_none_or(|(_, b)| b.fall.as_ref().is_some_and(|f| f.still >= 0.5))
    }

    /// Feet, hips and head at the last solve, in render space.
    pub(super) fn contacts(&self, key: (ObjectID, u32)) -> Option<[Vec3; 4]> {
        let body = self.bodies.get(&key)?;
        Some(CONTACT_JOINTS.map(|i| {
            let p = body.frames[i].0;
            Vec3::new(p.x, p.z, p.y)
        }))
    }

    /// A distant walker's joints can hold while the displayed root moves.
    /// Use the same local joint origins and transform as the skinned mesh.
    pub(super) fn displayed_contacts(&self, key: (ObjectID, u32), world: Mat4) -> Option<[Vec3; 4]> {
        let body = self.bodies.get(&key)?;
        if body.unseen != 0 { return None; }
        let palette = body.palettes[body.displayed_palette].as_ref()?;
        Some(CONTACT_JOINTS.map(|i| (world * palette[i].w_axis).truncate()))
    }
}

impl Body {
    fn new(id: u32, drive: &Drive<'_>) -> Self {
        Self {
            generation: drive.generation,
            tick: drive.tick,
            root: drive.root,
            yaw: drive.yaw,
            clock: noise(id, 4) * 60.,
            dt: 1.,
            phase: noise(id, 5),
            travel: Vec3::X,
            speed: 0.,
            turn: 0.,
            walk: 0.,
            aim: 0.,
            crouch: 0.,
            prone: 0.,
            act: 0.,
            acting: Act::None,
            settled: 0.,
            aim_yaw: 0.,
            aim_pitch: 0.,
            recoil: Spring::default(),
            pitch: Spring::default(),
            roll: Spring::default(),
            sway: Spring::default(),
            health: drive.health,
            fired: drive.fired,
            feet: [0.; 2],
            frames: [(drive.root, Mat3::IDENTITY); JOINTS],
            palettes: [None, None],
            displayed_palette: 0,
            fall: None,
            ash: 0.,
            unseen: 0,
        }
    }

    fn advance(&mut self, id: u32, outfit: &Outfit, drive: &Drive<'_>, stranger: bool) {
        let hold = outfit.hold;
        let dt = ((drive.tick - self.tick) / 30.).clamp(0., 0.4) as f32;
        self.tick = drive.tick;
        if drive.ash > 0. {
            // Ash does not fall. It holds the last thing he did.
            if stranger { self.stand(id, outfit, drive); }
            return;
        }
        if drive.dead {
            if self.fall.is_none() {
                // Someone first seen dead still needs a body to fall with.
                self.stand(id, outfit, drive);
                let shove = Quat::from_rotation_z(self.yaw) * Vec3::new(-drive.shove[0], -drive.shove[1], 0.);
                self.fall = Some(Box::new(Fall::new(&self.frames, drive, self.travel * self.speed, shove, id, hold)));
            }
            let moved = drive.root - self.root;
            self.root = drive.root;
            if let Some(fall) = &mut self.fall {
                // A corpse already lying there when it comes into view.
                let dt = if stranger { 4. } else { dt };
                fall.advance(dt, moved, drive, &mut self.frames);
            }
            return;
        }
        self.fall = None;
        self.sense(id, dt, hold, drive);
        self.stand(id, outfit, drive);
    }

    /// Turn what the game reports into smooth intentions.
    fn sense(&mut self, id: u32, dt: f32, hold: Hold, drive: &Drive<'_>) {
        if dt <= 0. {
            self.dt = 0.;
            return;
        }
        self.clock += dt;
        let near = |rate: f32| 1. - (-rate * dt).exp();
        self.dt = dt;
        let moved = (drive.root - self.root) / drive.scale;
        let turned = turn_to(self.yaw, drive.yaw);
        self.root = drive.root;
        self.yaw = drive.yaw;
        let step = Vec3::new(moved.x, moved.y, 0.);
        let speed = (step.length() / dt).min(60.);
        let before = self.speed;
        self.speed += (speed - self.speed) * near(14.);
        self.turn += (turned / dt - self.turn) * near(9.);
        if speed > 1. {
            let local = Quat::from_rotation_z(-drive.yaw) * step.normalize_or(Vec3::X);
            let blended = self.travel.lerp(local, near(10.));
            self.travel = blended.try_normalize().unwrap_or(local);
        }
        let stride = stride(self.speed);
        // Feet travel the displayed distance. Smoothing the distance as
        // well as the stride made a new order glide, then walk in place.
        self.phase = (self.phase + step.length().min(60. * dt) / stride).fract();
        self.walk += (ease((self.speed - 0.6) / 4.) - self.walk) * near(11.);

        let shot = drive.fired > self.fired;
        self.fired = self.fired.max(drive.fired);
        let fighting = drive.engaged || shot;
        if fighting {
            self.settled = 0.;
        } else {
            self.settled += dt;
        }
        // Keep the weapon up briefly between targets.
        let ready = fighting || self.settled < 0.7 + noise(id, 6);
        let armed = !matches!(hold, Hold::Empty | Hold::Tool) || fighting;
        let aim = if ready && armed && self.act < 0.5 { 1. } else { 0. };
        self.aim += (aim - self.aim) * near(if aim > self.aim { 11. } else { 4. });
        let kneels = kneels(id) && matches!(hold, Hold::Rifle | Hold::Shoulder);
        let low = if self.speed > 2. || drive.panic { 0. }
            else if ready && kneels { 1. }
            else if drive.act == Act::Work { 0.9 }
            else { 0. };
        self.crouch += (low - self.crouch) * near(if low > self.crouch { 5.5 } else { 7. });
        self.prone += (f32::from(drive.prone && self.speed < 14.) - self.prone) * near(6.);
        if drive.act != Act::None {
            self.acting = drive.act;
        }
        self.act += (f32::from(drive.act != Act::None) - self.act) * near(7.);

        let (yaw, pitch) = drive.target.map_or((0., 0.), |target| {
            let d = target - drive.root - Vec3::Z * 9. * drive.scale;
            let flat = d.truncate().length();
            if flat < 1. { return (0., 0.); }
            (turn_to(drive.yaw, d.y.atan2(d.x)).clamp(-1.3, 1.3), (d.z / flat).atan().clamp(-0.7, 1.1))
        });
        self.aim_yaw += (yaw - self.aim_yaw) * near(12.);
        self.aim_pitch += (pitch - self.aim_pitch) * near(12.);

        if shot {
            let kick = match hold { Hold::Shoulder => 15., Hold::Heavy => 3.5, _ => 7.5 };
            self.recoil.v += kick;
            self.pitch.v -= kick * 0.05;
        }
        // A wound shoves the shoulders and is gone in a third of a second.
        // The rifle stays up: being hit is no reason to stop fighting.
        let wound = (self.health - drive.health).max(0.);
        self.health = drive.health;
        if wound > 0.001 {
            let force = 1.4 + (wound * 14.).min(5.5);
            let side = noise(id, self.clock.to_bits()) - 0.5;
            let [x, y] = drive.shove;
            let away = glam::Vec2::new(x, y).try_normalize().unwrap_or(glam::Vec2::X);
            self.pitch.v -= force * away.x.max(-0.6);
            self.roll.v += force * (away.y + side * 0.9);
        }
        let mut left = dt;
        while left > 0. {
            let h = left.min(1. / 90.);
            self.recoil.step(0., 420., 30., h);
            self.pitch.step(0., 170., 15., h);
            self.roll.step(0., 170., 14., h);
            // Weight carries on when the man starts, stops or turns.
            self.sway.step(((self.speed - before) / dt * 0.0045).clamp(-0.3, 0.3), 90., 14., h);
            left -= h;
        }
    }

    /// Compose the pose from the current intentions.
    fn stand(&mut self, id: u32, outfit: &Outfit, drive: &Drive<'_>) {
        let (hold, stance) = (outfit.hold, outfit.stance);
        let t = self.clock;
        let w = self.walk;
        let run = ease((self.speed - 7.) / 9.);
        let (low, flat) = (self.crouch * (1. - w), self.prone);
        let aim = self.aim * (1. - if hold == Hold::Empty { 0.5 } else { 0. });
        let act = self.act;
        let weary = ease((0.45 - drive.health) / 0.35);
        let slow = |rate: f32, salt: u32| (t * rate + noise(id, salt) * TAU).sin();
        let falling = self.acting == Act::Parachute && act > 0.5;

        // ---- hips and torso
        let beat = (TAU * self.phase).cos();
        let duty = mix(0.62, 0.4, run);
        let bounce = (2. * TAU * (self.phase - duty * 0.5)).cos() * mix(0.16, -0.3, run) * w;
        let weight = slow(0.37, 8) * (1. - w) * (1. - low) * (1. - aim);
        let mut hips = Vec3::new(0., weight * 0.28, mix(7.36, mix(7.2, 6.9, run), w) - aim * 0.18 * (1. - w) + bounce);
        // His own way of standing gives way to any real work.
        let calm = (1. - aim) * (1. - act) * (1. - low) * (1. - flat) * f32::from(!drive.panic && !drive.loaded);
        let (dip, stoop) = match stance {
            Stance::Stalk => (1.5, 0.42),
            Stance::Hunch => (0.45, 0.34),
            Stance::Type => (0.1, 0.16),
            Stance::Swagger | Stance::Attention => (0., -0.07),
            Stance::Easy => (0., 0.),
        };
        hips.z -= dip * calm;
        hips = hips.lerp(Vec3::new(-0.75, -0.05, 3.3), low);
        hips = hips.lerp(Vec3::new(-2.6, 0., 1.15), flat);
        // Stand side on behind a rifle. A tube or a minigun faces forward.
        let blade = match hold { Hold::Rifle => 0.62, Hold::Pistol => 0.15, _ => 0.32 } * aim;
        let twist = self.aim_yaw * aim;
        let hip_yaw = -0.17 * beat * w + mix(1., 0.35, w) * (twist * 0.35 - blade * 0.55);
        let lean = mix(0.02 + 0.05 * weary, mix(0.07, 0.24, run) + 0.05 * weary, w) + aim * 0.09 + low * 0.16 + self.sway.x + stoop * calm;
        let bank = (self.turn * self.speed * 0.0035).clamp(-0.22, 0.22) + weight * 0.035;
        let mut pelvis = Quat::from_rotation_z(hip_yaw) * Quat::from_rotation_y(lean * 0.45) * Quat::from_rotation_x(bank * 0.6 + 0.05 * beat * w);
        let breath = (t * mix(1.5, 3.2, w)).sin();
        let mut torso = Quat::from_rotation_z(twist - blade + 0.2 * beat * w * (1. - 0.7 * aim))
            * Quat::from_rotation_y(lean + breath * 0.012 + self.pitch.x + act * f32::from(self.acting == Act::Work) * 0.45)
            * Quat::from_rotation_x(bank + self.roll.x);
        if flat > 0.01 {
            let down = Quat::from_rotation_y(1.42);
            pelvis = pelvis.slerp(Quat::from_rotation_z(twist * 0.5) * down, flat);
            torso = torso.slerp(Quat::from_rotation_z(twist) * Quat::from_rotation_y(1.18), flat);
        }
        let spine = (pelvis * Vec3::Z).lerp(torso * Vec3::Z, 0.55).normalize_or(Vec3::Z);
        let chest = hips + spine * SPINE;
        let yoke = chest + torso * Vec3::Z * YOKE;

        // ---- head: eyes on the target, or idly on the horizon
        let glance = slow(0.23, 9) + 0.6 * slow(0.61, 10);
        let look = mix(glance.clamp(-1., 1.).powi(3) * 0.9 * (1. - w), self.aim_yaw, aim);
        let nod = mix(0.06 + 0.05 * slow(0.5, 11), -self.aim_pitch, aim) + self.pitch.x * 0.4 + act * 0.3;
        let mut head = Quat::from_rotation_z(look) * Quat::from_rotation_y(nod) * Quat::from_rotation_x(self.roll.x * 0.4 + if hold == Hold::Rifle { 0.2 * aim } else { 0. });
        if flat > 0.01 { head = head.slerp(Quat::from_rotation_z(self.aim_yaw) * Quat::from_rotation_y(-0.05), flat); }
        let neck = chest + torso * Vec3::Z * NECK;

        // ---- weapon
        let line = Quat::from_rotation_z(self.aim_yaw) * Quat::from_rotation_y(-self.aim_pitch);
        let kick = self.recoil.x.clamp(0., 0.9);
        let bob = Vec3::new(0., 0.12 * beat, 0.16 * (2. * TAU * self.phase).sin()) * w;
        // Muzzle direction at rest: across the chest running, low standing.
        let rest = Vec3::new(0.62, mix(0.62, 0.95, run * w), mix(-0.52, 0.28, run * w));
        let (rest_at, rest_dir, aim_at) = match hold {
            Hold::Shoulder => (Vec3::new(1.3, -1.35, 0.1), Vec3::new(1., 0.08, 0.2 - 0.1 * w), Vec3::new(1.3, -1.35, 0.12)),
            Hold::Heavy => (Vec3::new(1.35, -0.9, -2.7), Vec3::new(0.85, 0.5, -0.2), Vec3::new(1.2, -1.15, -2.5)),
            Hold::Pistol => (Vec3::new(1.1, -1.5, -3.2), Vec3::new(0.7, 0.1, -0.75), Vec3::new(3.25, -0.35, 0.3)),
            Hold::Tool | Hold::Empty => (Vec3::new(1., -1.8, -3.3), Vec3::new(0.4, 0., -1.), Vec3::new(2.2, -1.2, 0.6)),
            Hold::Rifle => (Vec3::new(1.35, -0.85, -2.05), rest, Vec3::new(2.45, -0.92, 0.18)),
        };
        let parade = calm * (1. - w);
        let (rest_at, rest_dir) = match (stance, hold) {
            (Stance::Swagger, Hold::Rifle) => (rest_at.lerp(Vec3::new(1.15, -1.45, -1.1), parade), rest_dir.lerp(Vec3::new(-0.62, 0.05, 0.8), parade)),
            // Holstered.
            (Stance::Attention | Stance::Swagger | Stance::Stalk, Hold::Pistol) => (Vec3::new(0.1, -1.6, -3.1), Vec3::new(0.15, 0., -1.)),
            _ => (rest_at, rest_dir),
        };
        // The stock follows the aim itself, so the barrel never leaves the target.
        let square = Quat::from_rotation_z(self.aim_yaw + if hold == Hold::Rifle { -0.1 } else { 0. }) * Quat::from_rotation_y(-self.aim_pitch);
        let held = yoke + torso * (rest_at + bob);
        let raised = yoke + square * aim_at;
        let muzzle = (torso * rest_dir).normalize_or(Vec3::X).lerp(line * Vec3::X, aim).normalize_or(Vec3::X);
        let muzzle = Quat::from_axis_angle(torso * Vec3::Y, -kick * 0.09) * muzzle;
        let gun_at = held.lerp(raised, aim) - muzzle * kick * 0.55;
        let gun = aligned(muzzle, -(torso * Vec3::Z).lerp(Vec3::Z, aim));

        // ---- hands
        let two = !matches!(hold, Hold::Empty | Hold::Tool);
        let swing = beat * mix(1.1, 2., run) * w;
        let hang = |side: f32| yoke + torso * Vec3::new(0.35 - side * -swing, side * (1.95 - 0.35 * run * w), -3.45 + run * w * 1.35);
        let (grip, fore) = match hold {
            Hold::Shoulder => (0.2, 1.7), Hold::Heavy => (-0.2, 1.2), Hold::Pistol => (0.05, 0.25), _ => (-0.2, 1.65),
        };
        let mut hands = if two {
            [gun_at + gun * Vec3::new(fore, 0.42, 0.06), gun_at + gun * Vec3::new(grip, 0.5, 0.)]
        } else {
            [hang(1.), hang(-1.)]
        };
        if hold == Hold::Pistol {
            hands[0] = hang(1.).lerp(hands[0], aim);
            if stance != Stance::Easy { hands[1] = hang(-1.).lerp(hands[1], aim); }
        }
        let at = |x: f32, y: f32, z: f32| yoke + torso * Vec3::new(x, y, z);
        match stance {
            Stance::Attention => for (hand, s) in hands.iter_mut().zip([1., -1.]) { *hand = hand.lerp(at(-1.25, s * 0.3, -3.1), parade); },
            Stance::Type => for (i, s) in [1., -1.].into_iter().enumerate() {
                hands[i] = hands[i].lerp(at(2.1, s * 0.6, -1.75 + 0.12 * (t * 13. + s * 2.).sin()), calm);
            },
            Stance::Swagger => hands[0] = hands[0].lerp(at(0.15, 2.0, -3.0), parade),
            Stance::Hunch if !two => for (hand, s) in hands.iter_mut().zip([1., -1.]) { *hand = hand.lerp(at(1.5, s * 0.9, -1.9), 0.7 * parade); },
            _ => {}
        }
        if !two && aim > 0.01 {
            // Rocks, charges and bare fists: wind up and throw from the shoulder.
            hands[1] = hands[1].lerp(yoke + square * Vec3::new(1.4 - kick * 3., -1.6, 1.6 - kick), aim);
            hands[0] = hands[0].lerp(yoke + square * Vec3::new(2.6, 0.8, -0.6), aim);
        }
        if act > 0.01 {
            let hit = (t * 7.).sin();
            let goal = match self.acting {
                Act::Parachute | Act::Surrender => [Vec3::new(0.4, 1.5, 3.3), Vec3::new(0.4, -1.5, 3.3)],
                _ => [Vec3::new(2.9, 0.7, -1.6 + hit * 0.25), Vec3::new(2.8, -0.6, -0.9 - hit * 0.9)],
            };
            if self.acting != Act::Work || !two {
                for (hand, goal) in hands.iter_mut().zip(goal) { *hand = hand.lerp(yoke + torso * goal, act); }
            }
        }
        if drive.loaded {
            hands = [1., -1.].map(|s| chest + torso * Vec3::new(2.4, s * 1.55, -0.9));
        }
        if drive.panic {
            hands = [1., -1.].map(|s| yoke + torso * Vec3::new(0.5 + 0.5 * (t * 9. + s).sin(), s * 1.5, 2.6 + 0.6 * (t * 11. + s * 2.).sin()));
        }

        // ---- feet
        let place = Quat::from_rotation_z(self.yaw);
        let stride = stride(self.speed);
        let reach = stride * duty * 0.5;
        let mut feet = [Vec3::ZERO; 2];
        let mut soles = [(0f32, 0f32); 2];
        for (i, s) in [1f32, -1.].into_iter().enumerate() {
            let p = (self.phase + if s > 0. { 0. } else { 0.5 }).fract();
            let (offset, lift, pitch) = if p < duty {
                // On the ground the foot travels back exactly as fast as he moves.
                let k = p / duty;
                let heel = ease((k - 0.62) / 0.38);
                (reach * (1. - 2. * k), heel * mix(0.7, 1.1, run), 0.3 * (1. - ease(k / 0.16)) - heel * 0.95)
            } else {
                let k = (p - duty) / (1. - duty);
                let off = (1. - ease(k / 0.35)) * mix(0.7, 1.1, run);
                (reach * (2. * ease(k) - 1.), off + (PI * k).sin().powf(0.8) * mix(0.9, 2.7, run),
                    mix(-0.95 - 0.5 * run * (PI * k).sin(), 0.3, ease(k)))
            };
            let gait = Vec3::new(0., s * mix(0.62, 0.42, run), ANKLE + lift) + self.travel * offset;
            // Standing: relaxed, braced to shoot, kneeling, prone.
            let shift = 0.35 * noise(id, 12 + i as u32);
            let easy = Vec3::new(s * 0.32 + shift, s * (0.95 + 0.2 * noise(id, 14)), ANKLE);
            let braced = Vec3::new(s * 1.35, s * 0.85, ANKLE);
            let kneel = if s > 0. { Vec3::new(2.25, 0.85, ANKLE) } else { Vec3::new(-3.35, -0.95, 1.05) };
            let lying = Vec3::new(-9., s * 1.4, 0.65);
            let still = easy.lerp(braced, aim).lerp(kneel, low);
            // Shuffle into place instead of sliding.
            let hop = (PI * w).sin() * 0.45 + (PI * self.crouch).sin() * 0.25 * f32::from(s > 0.);
            let mut foot = still.lerp(gait, w).lerp(lying, flat) + Vec3::Z * hop * f32::from(self.speed < 4.);
            let mut toe = mix(mix(0., -1.15, low * f32::from(s < 0.)), pitch, w) * (1. - flat) - 1.3 * flat;
            if falling {
                foot = Vec3::new(-0.4 + 0.5 * slow(1.7, 15 + i as u32), s * 0.8, hips.z - 6.2);
                toe = -0.6;
            }
            if !drive.airborne {
                let at = drive.root + place * foot * drive.scale;
                let rise = (drive.ground)(at.x, at.y).map_or(0., |h| ((h - drive.root.z) / drive.scale).clamp(-1.8, 1.8));
                self.feet[i] += (rise - self.feet[i]) * (1. - (-30. * self.dt).exp());
            } else {
                self.feet[i] = 0.;
            }
            foot.z += self.feet[i];
            feet[i] = foot;
            soles[i] = (toe, s * mix(0.2, 0.04, w) + hip_yaw * mix(0.7, 0.2, w));
        }
        // On a slope the hips follow the lower foot, or that leg would dangle.
        let drop = self.feet[0].min(self.feet[1]).min(0.) * 0.9 + self.feet[0].max(self.feet[1]).max(0.) * 0.15;
        let sink = Vec3::Z * drop;

        // ---- solve
        let mut local: Frames = [(Vec3::ZERO, Mat3::IDENTITY); JOINTS];
        local[0] = (hips + sink, Mat3::from_quat(pelvis));
        local[1] = (chest + sink, upright(torso));
        local[2] = (neck + sink, upright(head));
        for (i, s) in [1f32, -1.].into_iter().enumerate() {
            let arm = 3 + i * 3;
            let shrug = if act > 0.5 && self.acting != Act::Work { 0.35 } else { 0. };
            let shoulder = yoke + sink + torso * Vec3::new(0.05, s * SHOULDER, shrug - 0.05);
            // Elbows drop, the trigger elbow flares out.
            let pole = torso * Vec3::new(-0.35, s * mix(0.55, if s < 0. { 0.95 } else { 0.25 }, aim), -1.);
            let (elbow, wrist) = bend(shoulder, hands[i] + sink, UPPER, FOREARM, pole);
            let upper = aligned(elbow - shoulder, torso * Vec3::NEG_X);
            let fore = aligned(wrist - elbow, torso * Vec3::NEG_X);
            local[arm] = (shoulder, upper);
            local[arm + 1] = (elbow, fore);
            // Palms close on the grip: beneath the barrel, beside the trigger.
            let palm = if !two || drive.loaded || drive.panic { torso * Vec3::Y * s }
                else if i == 0 { gun.y_axis } else { -gun.z_axis };
            let along = if two { (wrist - elbow).normalize_or(Vec3::X).lerp(gun.x_axis, 0.6) } else { wrist - elbow };
            local[arm + 2] = (wrist - along.normalize_or(Vec3::X) * 0.1, aligned(along, palm));

            let leg = 9 + i * 3;
            let hip = hips + sink + pelvis * Vec3::new(0., s * HIP, 0.);
            let (toe, out) = soles[i];
            let heading = Quat::from_rotation_z(out);
            let knee_out = heading * Vec3::new(1., s * 0.1, if low > 0.3 && s < 0. { -0.9 } else { 0.25 });
            let knee_out = knee_out.lerp(Vec3::new(0., s * 0.3, 0.5), flat);
            let (knee, ankle) = bend(hip, feet[i], THIGH, SHIN, knee_out);
            local[leg] = (hip, aligned(knee - hip, knee_out));
            local[leg + 1] = (knee, aligned(ankle - knee, knee_out));
            let sole = heading * Quat::from_rotation_y(-toe);
            local[leg + 2] = (ankle, Mat3::from_cols(sole * Vec3::NEG_Z, sole * Vec3::X, sole * Vec3::NEG_Y));
        }
        local[15] = (gun_at + sink, gun);
        let turn = Mat3::from_quat(place);
        for (frame, (p, r)) in self.frames.iter_mut().zip(local) {
            *frame = (drive.root + turn * p * drive.scale, turn * r);
        }
    }
}

/// Ground covered by a full cycle of both legs.
fn stride(speed: f32) -> f32 {
    (3.4 + 0.6 * speed).clamp(4., 17.)
}

#[cfg(test)]
mod tests;
