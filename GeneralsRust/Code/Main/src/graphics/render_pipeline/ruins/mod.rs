//! What becomes of a building. The first serious hit turns its own model into
//! solid pieces that still stand on each other. Hits knock out the pieces they
//! land on, and whatever no longer rests on something that reaches the ground
//! comes down after them. Repairs put pieces back. When it dies the rest lose
//! their footing in a wave. While the rubble cools, blasts and vehicles
//! can still scatter it. Loose ruins then crumble away.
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
mod contact;
pub(in crate::graphics) mod shatter;
pub(super) mod remains;
use contact::{Block, Surface};
use shatter::{Piece, Shape};

const STEP: f32 = 1. / 60.;
const GRAVITY: f32 = 74.;
const GRID: usize = 20;
/// Heaps kept. Beyond that the oldest goes, out of sight if there is one.
const MOST: usize = 44;
/// A piece that reaches this far up from its middle stands rather than lies.
const TIPS: f32 = 4.6;

/// Stencil volumes see whole triangles, never the surface shader's discard.
/// Retire each silhouette as the high edges crumble. The cutoff is stable
/// per mesh so a pile's shadows recede in stages without flickering.
/// Check at submission because retained draws update the finish after sorting.
pub(super) fn casts_volume_shadow(item: &RenderItem) -> bool {
    if !item.casts_volume_shadow { return false; }
    let Some((amount, mode)) = item.construction_front else { return true };
    let erosion = match mode & 255 {
        2 => (mode >> 8) as f32 / 65535., // rubble, low byte selects the finish
        3 => (amount - 0.25) / 0.6,       // ash, as in surface_lighting.wgsl
        5 => amount,                       // weathered metal and bodies
        _ => return true,
    };
    erosion < 0.46 + 0.16 * noise(item.object_id.0, item.mesh_index as u32)
}

/// Energy released near a heap, Y up.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Blow {
    pub at: Vec3,
    pub tick: u32,
    pub damage: f32,
    pub reach: f32,
}

/// The shock of a nuclear warhead, where it has got to by now.
#[derive(Clone, Copy, Debug)]
pub(super) struct Wave {
    pub at: Vec3,
    pub id: u32,
    pub front: f32,
    pub launched: u32,
}

impl Wave {
    // Unlike a last-ID latch this remains stable when several fronts overlap.
    fn arrives(&self, at: Vec3, slack: f32, since: f64, seen: &mut Vec<u32>) -> bool {
        if seen.contains(&self.id) { return false; }
        let far = self.at.distance(at);
        if far >= self.front.min(WAVE_REACH) { return false; }
        // Mesh construction can finish after the entire rim has crossed
        // the building. Test the swept interval back to the last solve,
        // never back before the debris existed.
        if self.front - far >= slack {
            let age = (since - f64::from(self.launched)).max(0.) as f32;
            if generals_sim::special_power_strikes::neutron_front(age).0 - far >= slack {
                return false;
            }
        }
        seen.push(self.id);
        true
    }
}

/// Farthest that wave still moves what lies about.
const WAVE_REACH: f32 = 240.;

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

/// Air on the move: pressed down by a rotor, torn along behind a low jet, or
/// drawn into a fire whirl.
#[derive(Clone, Copy, Debug)]
pub(super) enum Rotor {
    Disc { at: Vec3, radius: f32 },
    Wing(generals_sim::airflow::WingWake),
    Whirl(Vec3),
}

impl Rotor {
    /// Speed of the air along the ground at `p`, and how hard it presses.
    fn at(&self, p: Vec3) -> (Vec3, f32) {
        let (out, press) = match self {
            Self::Disc { at, radius } => generals_sim::airflow::rotor((p - *at).xz() / *radius, (at.y - p.y).max(0.), *radius),
            Self::Whirl(eye) => {
                let arm = (p - *eye).with_y(0.);
                let far = arm.length().max(4.);
                let k = (1. - far / 80.).max(0.) * f32::from(p.y - eye.y < 90.);
                let inward = -arm / far;
                let v = (0.7 * inward + inward.cross(Vec3::Y)) * k;
                (Vec2::new(v.x, v.z), 1.2 * k)
            }
            Self::Wing(wake) => { let out = wake.sample(p); (1.4 * out, out.length()) }
        };
        (Vec3::new(out.x, 0., out.y), press)
    }

    fn reaches(&self, p: Vec3, wide: f32) -> bool {
        match self {
            Self::Disc { at, radius } => at.xz().distance(p.xz()) < radius + wide,
            Self::Whirl(eye) => eye.xz().distance(p.xz()) < 80. + wide,
            Self::Wing(wake) => wake.origin.xz().distance(p.xz()) < generals_sim::airflow::MAX_REACH + wide,
        }
    }
}

/// How a building looked while it stood.
#[derive(Clone)]
pub(super) struct Standing {
    /// Finished, and nothing on it that has to aim.
    pub breaks: bool,
    /// Tower, dish and doors are often models of their own.
    pub models: Vec<String>,
    pub world: Mat4,
    pub team: [f32; 4],
    pub seen: u32,
}

struct Body {
    // Last fixed-step pose for fractional display samples. Never integrate
    // from the interpolated result.
    previous: (Vec3, Quat),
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
    /// The top of what lies here, once anyone needs to stand on it.
    surface: Option<Surface>,
    awake: bool,
    /// Moved by a load since it was last drawn.
    pressed: bool,
    /// First displayed tick of a replacement building on the footprint.
    cleared_at: Option<f64>,
    /// The tick of the newest blast it has felt.
    felt: u32,
    /// Distinct fronts that have already transferred their momentum.
    swept: Vec<u32>,
    /// The simulation still keeps the dead building.
    pub kept: bool,
    seen: bool,
    /// Drawn in the last frame.
    pub(super) shows: bool,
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
            .filter(|b| tick.saturating_sub(b.tick) < 40 && b.at.distance(root) < b.reach + shape.radius * size)
            .max_by(|a, b| a.damage.total_cmp(&b.damage)).copied();
        let (from, force) = blow.map_or((root, 14.), |b| (b.at.with_y(b.at.y.min(root.y + 3.)), speed(b.damage)));
        let spread = blow.map_or(1., |b| b.reach.max(shape.radius * size * 0.7)).max(18.);
        // A large building does not go at once. The failure walks through it.
        let wide = shape.radius * size;
        let pace = 150. / (1. + ((wide - 28.) / 14.).clamp(0., 2.4));
        // Here and there a stretch of outer wall is left standing.
        let stump = |place: Vec3, half: Vec3| wide > 30. && {
            let out = (place - root).xz();
            let part = (out.to_angle() * 1.6 + 9.) as u32;
            out.length() > 0.55 * wide && place.y - half.y < root.y + 4. && noise(id.0 as u32 ^ part.wrapping_mul(0x51_7CC1), 31) < 0.42
        };
        let mut bodies: Vec<Body> = shape.pieces.iter().enumerate().map(|(i, Piece { at, half, solid, crumb, floor, room })| {
            let r = |lane| noise(id.0 as u32 ^ (i as u32).wrapping_mul(0x9E37_79B9), lane);
            let place = world.transform_point3(*at);
            let away = place - from;
            let near = (1. - away.length() / (spread * 1.5)).clamp(0., 1.);
            let light = (5. / half.max_element().max(1.)).powf(1.1).clamp(0.22, 1.7);
            // A support failure pulls material down. Only an actual hit can
            // eject it above the fracture, with most energy along the wall.
            let lift = if *crumb { 0.16 + 0.28 * r(1) } else { 0.05 + 0.16 * r(1) };
            let out = (away.with_y(0.).normalize_or_zero() + Vec3::Y * lift)
                * force * near * near * light * f32::from(blow.is_some());
            // Walls that lose their footing fall inward, some buckle outward.
            let slump = (place - root).with_y(0.).normalize_or_zero() * (9. * r(2) - 5.5);
            let jitter = Vec3::new(r(3) - 0.5, -0.35 * r(4), r(5) - 0.5) * 5.;
            let v = (out + slump + jitter) * (0.55 + 0.7 * r(6)) * if *floor { 0.12 } else { 1. };
            Body {
                previous: (place, turn), at: place, turn, v,
                spin: (Vec3::Y.cross(v) * 0.05 + Vec3::new(r(7) - 0.5, r(8) - 0.5, r(9) - 0.5) * 2.4) * light.min(1.3) * if *floor { 0.1 } else { 1. },
                half: *half * size, rest: *at,
                lets_go: if !floor && !crumb && !room && near < 0.4 && stump(place, *half * size) { f32::INFINITY }
                    else { 0.03 + away.xz().length() / pace } + 0.24 * r(10) * (1. - near) + 0.10 * (1. - (place.y - root.y) / 60.).clamp(0., 1.),
                still: 0., lies: None, solid: *solid, crumb: *crumb, floor: *floor, room: *room, mend: None,
            }
        }).collect();
        bodies[0].lets_go = f32::INFINITY;
        let mut ruin = Self {
            id, items, world, scale: size, reach, born: f64::from(tick), shown: f64::from(tick), owed: 0., bodies,
            joints: Vec::new(), built: Vec::new(), upright: false,
            heap: vec![0.; GRID * GRID], surface: None, pressed: false, awake: true, cleared_at: None, felt: tick, swept: Vec::new(), kept: false, seen: false, shows: true,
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

    /// The display clock advances even on retained draws, off screen and
    /// under rotor wash. Never wait for physics to sleep to start clearing.
    fn erosion(&self) -> f32 {
        if self.upright || self.kept { return 0.; }
        let lifetime = f64::from(crate::game_logic::gunnery::SMOULDER);
        let natural = 2. * (self.shown - self.born) / lifetime - 1.;
        let building = self.cleared_at.map_or(0., |start| {
            (self.shown - start) / f64::from(generals_sim::time::LOGIC_HZ)
        });
        natural.max(building).clamp(0., 1.) as f32
    }

    pub(super) fn heat(&self) -> f32 { if self.upright { 0. } else { (-self.age() / 3.).exp() } }

    fn cell(&self, x: f32, z: f32) -> usize {
        let step = 2. * self.reach / GRID as f32;
        let k = |v: f32, c: f32| (((v - c + self.reach) / step) as i32).clamp(0, GRID as i32 - 1) as usize;
        k(z, self.world.w_axis.z) * GRID + k(x, self.world.w_axis.x)
    }

    /// Lies flat enough to stand on. Anything else is an obstacle to push over.
    fn carries(b: &Body) -> bool { b.lies.is_some() && contact::rise(b.turn, b.half) < TIPS }

    /// Bring the surface up to date with the pieces.
    fn shape_up(&mut self) {
        if self.surface.is_some() || self.upright { return; }
        let root = self.world.w_axis.truncate();
        self.surface = Some(Surface::new(root, self.reach, self.bodies.iter().skip(1).filter(|b| Self::carries(b)).map(|b| (b.at, b.turn, b.half))));
    }

    /// Height of the heap at a point: the slabs themselves, or a walkable slope over them.
    fn high(&self, x: f32, z: f32, walk: bool) -> Option<(f32, f32)> {
        let root = self.world.w_axis;
        if (x - root.x).abs().max((z - root.z).abs()) >= self.reach { return None; }
        let s = self.surface.as_ref()?;
        let high = (if walk { s.walk(x, z) } else { s.top(x, z) }) * (1. - self.erosion());
        (high > 0.05).then_some((root.y, high))
    }

    /// A hull that drives over the heap presses down what it stands on, and
    /// shoves aside or topples what it cannot get over. People are far too
    /// light to move concrete, however many of them walk past.
    fn press(&mut self, c: &Climb, push: Vec3) {
        if c.half.x < 3. { return; }
        let root = self.world.w_axis.truncate();
        if c.at.xz().distance(root.xz()) > self.reach + c.half.length() + 8. { return; }
        let (ahead, side, up) = (c.turn * Vec3::X, c.turn * Vec3::Z, c.turn * Vec3::Y);
        let floor = |p: Vec3| c.at.y - (up.x * (p.x - c.at.x) + up.z * (p.z - c.at.z)) / up.y.max(0.4);
        let room = 5.5;
        let mut thrown = Vec::new();
        for i in 1..self.bodies.len() {
            let b = &mut self.bodies[i];
            let wide = b.half.length();
            let gap = (b.at - c.at).with_y(0.);
            if b.lies.is_none() && !b.lets_go.is_infinite() || gap.length() > wide + c.half.length() || b.at.y - wide > c.at.y + 12. { continue; }
            let look = |b: &Body| {
                let mut deep = 0_f32;
                let count = 4;
                for u in -count..=count {
                    for w in -count..=count {
                        let p = c.at + ahead * (c.half.x * u as f32 / count as f32) + side * (c.half.y * w as f32 / count as f32);
                        if let Some(h) = contact::over(b.at, b.turn, b.half, p.x, p.z) { deep = deep.max(h - floor(p)); }
                    }
                }
                for k in 0..8 {
                    let sign = Vec3::new([1., -1.][k & 1], [1., -1.][k >> 1 & 1], [1., -1.][k >> 2]);
                    let p = b.at + b.turn * (b.half * sign);
                    let d = p - c.at;
                    if d.dot(ahead).abs() < c.half.x && d.dot(side).abs() < c.half.y { deep = deep.max(p.y - floor(p)); }
                }
                deep
            };
            let deep = look(b);
            if deep <= 0.05 { continue; }
            if deep > room || b.lies.is_none() {
                thrown.push(i as u32);
                continue;
            }
            // Crushed flat first, then into what lies below.
            let flat = Vec3::AXES.map(|a| b.turn * a).into_iter().max_by(|a, b| a.y.abs().total_cmp(&b.y.abs())).unwrap_or(Vec3::Y);
            let goal = Quat::from_rotation_arc(flat * flat.y.signum(), up) * b.turn;
            b.turn = b.turn.slerp(goal, 0.3).normalize();
            b.at.y -= look(b).max(0.);
            self.surface = None;
        }
        if thrown.is_empty() { self.pressed |= self.surface.is_none(); return; }
        let hard = push.length().max(9.);
        for i in &thrown {
            // A stretch of wall that was left standing goes over now.
            let b = &mut self.bodies[*i as usize];
            if b.lets_go.is_infinite() { b.lets_go = 0.; }
        }
        self.kick(|i, at, _| thrown.contains(&i).then(|| {
            let away = (at - c.at).with_y(0.);
            let along = push.normalize_or_zero();
            (away.normalize_or(Vec3::X) * 0.7 + along * 0.6).normalize_or(Vec3::X) * (0.9 * hard) + Vec3::Y * noise(i, 77)
        }));
        self.pressed = true;
    }

    /// Downhill on the heap where it is steeper than rubble lies by itself.
    fn slope(&self, cell: usize) -> Vec3 {
        let step = 2. * self.reach / GRID as f32;
        let (x, z) = (cell % GRID, cell / GRID);
        let high = |x: usize, z: usize| self.heap[z.min(GRID - 1) * GRID + x.min(GRID - 1)];
        let fall = Vec3::new(high(x.saturating_sub(1), z) - high(x + 1, z), 0., high(x, z.saturating_sub(1)) - high(x, z + 1)) / (2. * step);
        fall * ((fall.length() - 0.45) * 8.).clamp(0., 1.) * 10.
    }

    /// Feel new blasts and moving air.
    fn stir(&mut self, blows: &[Blow], rotors: &[Rotor]) {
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
                (near > 0.08).then(|| (away.normalize_or(Vec3::Y) + Vec3::Y * (0.12 + 0.26 * noise(i, blow.tick))) * force * near * light)
            });
        }
        for r in rotors {
            if !r.reaches(root, self.reach) { continue; }
            // Gravel and light panels go with the wash. Slabs do not care.
            self.kick(|i, at, half| {
                let size = half.max_element();
                if size > 3.4 { return None; }
                let (out, press) = r.at(at);
                let light = (1.6 / size.max(0.5)).clamp(0.35, 1.6);
                (press * light > 0.10 && out.length_squared() > 0.01)
                    .then(|| out * (15. * light) * (0.6 + 0.8 * noise(i, 78)) + Vec3::Y * (7. * press * light * noise(i, 79)))
            });
        }
    }

    fn receive_waves(&mut self, waves: &[Wave]) {
        if self.upright { return; }
        for wave in waves {
            if wave.arrives(self.world.w_axis.truncate(), 110., self.shown, &mut self.swept) {
                self.sweep(wave);
            }
        }
    }

    /// Nothing that lies loose stays put under a nuclear shockwave.
    fn sweep(&mut self, w: &Wave) {
        self.kick(|i, at, half| {
            let away = at - w.at;
            let near = (1. - away.length() / WAVE_REACH).max(0.);
            let light = (5. / half.max_element().max(1.)).powf(0.45).clamp(0.5, 1.5);
            let r = |lane| noise(i ^ w.id, lane);
            // Heavy slabs keep more of their momentum along the ground.
            // Small chips can tumble high above the roof line.
            let lift = (0.30 + 0.43 * r(41)) * light.min(1.15);
            let outward = away.with_y(0.).normalize_or_zero();
            let speed = 235. * near.powf(1.5) * light * (0.55 + 0.7 * r(42));
            (near > 0.03).then(|| (outward + Vec3::Y * lift) * speed)
        });
    }

    fn kick(&mut self, force: impl Fn(u32, Vec3, Vec3) -> Option<Vec3>) {
        for i in 1..self.bodies.len() {
            let b = &mut self.bodies[i];
            // A standing wall answers to `knock`.
            if self.upright && b.lies.is_none() { continue; }
            let Some(v) = force(i as u32, b.at, b.half) else { continue };
            // What a steady push already carries along needs no more of it.
            if b.lies.is_none() && b.v.dot(v) > 0.6 * v.length_squared() { continue; }
            b.lets_go = 0.;
            // Four blasts at once still do not make a slab fly like a pebble.
            b.v = (b.v + v).clamp_length_max(130. * (4. / b.half.max_element().max(1.)).clamp(0.62, 1.));
            // Angular impulse follows the actual change of momentum.
            // The same push turns fragments faster than a whole wall.
            let size = b.half.max_element().max(1.);
            let lever = (0.30 / size).min(0.09);
            b.spin = (b.spin + Vec3::Y.cross(v) * lever).clamp_length_max((32. / size).clamp(3., 14.));
            b.still = 0.;
            if let Some((cell, high)) = b.lies.take() { self.heap[cell] -= high; }
            (self.awake, self.surface) = (true, None);
        }
    }

    fn advance(&mut self, tick: f64, ground: &dyn Fn(f32, f32) -> Option<f32>, blocks: &[Block]) {
        let dt = ((tick - self.shown) / f64::from(generals_sim::time::LOGIC_HZ)) as f32;
        if dt <= 0. { return; }
        self.shown = tick;
        if !self.awake {
            if std::mem::take(&mut self.pressed) { self.skin(); }
            return;
        }
        // Only what stands close enough to be hit.
        let root = self.world.w_axis.truncate();
        let far = if self.swept.is_empty() { 2. * self.reach + 40. } else { 320. };
        let blocks: Vec<Block> = blocks.iter().filter(|b| b.id != self.id && b.near(root, far)).copied().collect();
        self.surface = None;
        self.owed += dt.min(6.);
        while self.owed >= STEP && self.awake {
            self.owed -= STEP;
            self.step(ground, &blocks);
        }
        if !self.awake { self.owed = 0.; }
        self.skin();
    }

    fn step(&mut self, ground: &dyn Fn(f32, f32) -> Option<f32>, blocks: &[Block]) {
        let age = self.age() - self.owed;
        let base = self.world.w_axis.y;
        let cell_area = (2. * self.reach / GRID as f32).powi(2);
        let mut awake = false;
        for i in 1..self.bodies.len() {
            let b = &mut self.bodies[i];
            b.previous = (b.at, b.turn);
            let (at, half) = (b.at, b.half);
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
            // Thrown clear of the heap, it lies on the bare ground.
            let clear = (at.x - self.world.w_axis.x).abs().max((at.z - self.world.w_axis.z).abs()) > self.reach;
            let heap = if clear { 0. } else { self.heap[cell] };
            let floor = ground(at.x, at.z).unwrap_or(base) + heap;
            let fall = if clear { Vec3::ZERO } else { self.slope(cell) };
            let b = &mut self.bodies[i];
            b.v.y -= GRAVITY * STEP;
            b.v *= 1. - 0.25 * STEP;
            b.at += b.v * STEP;
            let mut held = false;
            for block in blocks { held |= block.stop(&mut b.at, &mut b.v, b.turn, half); }
            if held { b.still = 0.; }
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
            // A pile this steep does not hold. What lands on it slides off.
            if !b.floor { b.v += (fall * 2.4).with_y(0.).clamp_length_max(6.) * (1. - grip); }
            // Topple onto the widest face that is already nearly down.
            let (flat, _) = axes.iter().zip(half.to_array())
                .map(|(a, h)| (*a * a.y.signum(), a.y.abs() * (1. + 1.2 * (1. - h / half.max_element()))))
                .max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((Vec3::Y, 1.));
            // Rubble leans. The amount differs from piece to piece.
            let lean = if heap > 0. { 0.95 } else { 0.10 };
            let goal = Vec3::new((noise(i as u32, 5) - 0.5) * lean, 1., (noise(i as u32, 6) - 0.5) * lean).normalize();
            b.spin = b.spin * (-8. * STEP).exp() + flat.cross(goal) * (52. * STEP);
            if b.v.length_squared() < 6. && b.spin.length_squared() < 0.25 { b.still += STEP } else { b.still = 0. }
            if b.still > 0.25 || age > b.lets_go + 9. && b.v.length_squared() < 60. {
                let volume = 8. * half.x * half.y * half.z * if b.solid { 0.34 } else if b.crumb { 0.5 } else { 0.10 };
                let high = if clear { 0. } else { (volume / cell_area).min(tall * 0.8) };
                b.v = Vec3::ZERO;
                b.spin = Vec3::ZERO;
                b.lies = Some((cell, high));
                self.heap[cell] += high;
            }
        }
        self.awake = awake;
    }

    fn bind(&self, item: &mut RenderItem) {
        let palette = if item.mesh_index == usize::MAX { &self.inside } else { &self.palette };
        item.admitted_skin = Some(AdmittedSkin::Pose(palette.clone()));
        // The low byte selects the rubble material. Use the spare upper
        // bits for erosion so sleeping heaps keep their cached skin.
        let erosion = (self.erosion() * 65535.).round() as u32;
        item.construction_front = Some((self.heat(), 2 | (erosion << 8)));
    }

    fn skin(&mut self) {
        let back = self.world.inverse();
        let size = Vec3::splat(self.scale);
        let mut palette = Vec::with_capacity(self.bodies.len() + 1);
        palette.push(Mat4::IDENTITY);
        let age = self.age();
        let fraction = (self.owed / STEP).clamp(0., 1.);
        palette.extend(self.bodies[1..].iter().map(|b| {
            if b.crumb && age < b.lets_go { return back * Mat4::from_translation(b.at) * Mat4::from_scale(Vec3::splat(1e-6)); }
            let (at, turn) = if self.awake && b.lies.is_none() && !b.stands() {
                (b.previous.0.lerp(b.at, fraction), b.previous.1.slerp(b.turn, fraction))
            } else { (b.at, b.turn) };
            back * Mat4::from_scale_rotation_translation(size, turn, at) * Mat4::from_translation(-b.rest)
        }));
        // Gravel swells up under the slabs once most of them are down.
        let up = if self.upright { 0. } else if self.awake { ((age - 0.5) / 3.).clamp(0., 1.) } else { 1. };
        let up = (up * up * (3. - 2. * up)).max(1e-4);
        palette.push(back * Mat4::from_translation(-Vec3::Y * (1. - up)) * self.world * Mat4::from_scale(Vec3::new(0.7 + 0.3 * up, up, 0.7 + 0.3 * up)));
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
    blocks: Vec<Block>,
    movers: Vec<Mover>,
    rotors: Vec<Rotor>,
    sites: Vec<(Vec3, f32)>,
    /// Who is on top of a heap right now, and how high it carries them.
    climbers: FxHashMap<ObjectId, Climb>,
}

/// How far rubble lifts somebody on foot. Higher pieces he wades past.
const WADES: f32 = 5.;
/// How much of that he climbs in one tick.
const STRIDE: f32 = 0.35;

/// How a heap lifts and tilts whoever crosses it.
#[derive(Clone, Copy, Default)]
struct Climb {
    lift: f32, pitch: f32, roll: f32, tick: f64,
    /// Where the underside ended up, and how long and wide it is.
    at: Vec3, turn: Quat, half: Vec2,
}

impl Ruins {
    /// Ground level and height of the rubble at a point.
    fn lying(&self, x: f32, z: f32, walk: bool) -> Option<(f32, f32)> {
        self.heaps.iter().filter(|r| !r.upright).filter_map(|r| r.high(x, z, walk)).max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Height of the rubble at a point, none where the ground is bare.
    pub(super) fn thick(&self, x: f32, z: f32) -> f32 { self.lying(x, z, false).map_or(0., |r| r.1) }

    /// `extra` is the height of other things lying about, for whoever is on foot.
    fn climb(&mut self, id: ObjectId, matrix: Mat4, size: f32, tick: f64, extra: f32) -> Mat4 {
        let at = matrix.w_axis.truncate();
        for r in &mut self.heaps {
            let root = r.world.w_axis;
            if (at.x - root.x).abs().max((at.z - root.z).abs()) < r.reach + size { r.shape_up(); }
        }
        let ahead = matrix.x_axis.truncate().with_y(0.).normalize_or(Vec3::X);
        let side = ahead.cross(Vec3::Y);
        let half = if size == 0. { Vec2::splat(1.3) } else { Vec2::new(0.85, 0.54) * size };
        let was = self.climbers.get(&id).copied().unwrap_or(Climb { tick, ..Default::default() });
        let goal = if size == 0. {
            Climb { lift: self.lying(at.x, at.z, true).map_or(0., |r| r.1).max(extra).min(WADES), ..Default::default() }
        } else {
            // Tracks bridge the dips: each quarter of the hull bears on what is below it.
            let quarter = |u: f32, w: f32| {
                let mut sum = 0.;
                for a in [0.12, 0.5, 0.95] {
                    for b in [0.2, 0.9] {
                        let p = at + ahead * (a * u * half.x) + side * (b * w * half.y);
                        sum += self.thick(p.x, p.z);
                    }
                }
                sum / 6.
            };
            let [fl, fr, bl, br] = [quarter(1., -1.), quarter(1., 1.), quarter(-1., -1.), quarter(-1., 1.)];
            let pitch = ((fl + fr - bl - br) / (2. * half.x)).atan().clamp(-0.5, 0.5);
            let roll = ((fr + br - fl - bl) / (2. * half.y)).atan().clamp(-0.4, 0.4);
            // Leaning never puts an edge into the ground.
            let mean = (fl + fr + bl + br) / 4.;
            Climb { lift: mean.max(if mean > 0.02 { pitch.abs().tan() * half.x + roll.abs().tan() * half.y - 0.4 } else { 0. }), pitch, roll, ..Default::default() }
        };
        // It works its way up and settles down, it does not jump.
        let k = 1. - (-((tick - was.tick).clamp(0., 30.) as f32) / if size == 0. { 4. } else { 3. }).exp();
        let mix = |a: f32, b: f32| a + (b - a) * k;
        let mut now = Climb { lift: mix(was.lift, goal.lift), pitch: mix(was.pitch, goal.pitch), roll: mix(was.roll, goal.roll), tick, half, ..Default::default() };
        if size == 0. {
            // One foot after the other, never up the face of a slab in a blink.
            let stride = STRIDE * (tick - was.tick).clamp(0., 30.) as f32;
            now.lift = was.lift + (now.lift - was.lift).clamp(-1.5 * stride, stride);
        }
        let beside = self.heaps.iter().any(|r| !r.upright && (at - r.world.w_axis.truncate()).with_y(0.).length() < 1.5 * r.reach + size);
        if now.lift < 0.02 && goal.lift <= 0. && now.pitch.abs() + now.roll.abs() < 0.01 {
            // Nothing below it and nothing under way. It may still run into something.
            if beside { (now.at, now.turn) = (at, matrix.to_scale_rotation_translation().1); self.climbers.insert(id, now); }
            else { self.climbers.remove(&id); }
            return matrix;
        }
        let lean = Quat::from_axis_angle(side, now.pitch) * Quat::from_axis_angle(ahead, -now.roll);
        let mut out = Mat4::from_quat(lean) * Mat4 { w_axis: glam::Vec4::W, ..matrix };
        out.w_axis = (at + Vec3::Y * now.lift).extend(matrix.w_axis.w);
        (now.at, now.turn) = (out.w_axis.truncate(), out.to_scale_rotation_translation().1);
        self.climbers.insert(id, now);
        out
    }

    /// Deaths and blasts of the ticks since the last call.
    pub(super) fn hear(&mut self, falls: impl Iterator<Item = (ObjectId, u32)>, blows: impl Iterator<Item = Blow>, knocks: &[Knock], now: u32) {
        if self.newest.saturating_sub(now) > 30 { *self = Self::default(); }
        self.knocks.extend(knocks.iter().filter(|k| k.tick > self.heard).copied());
        self.heard = knocks.iter().map(|k| k.tick).fold(self.heard, u32::max);
        for fall in falls.filter(|f| now.wrapping_sub(f.1) < 60) {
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
            let old = |r: &Ruin| !r.kept && !r.upright;
            if let Some(oldest) = self.heaps.iter().position(|r| old(r) && !r.shows).or_else(|| self.heaps.iter().position(old)) { self.heaps.remove(oldest); }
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
        &mut self, tick: f64, loads: &[(Climb, Vec3)], blocks: &[Block], rotors: &[Rotor], waves: &[Wave], sites: &[(Vec3, f32)], health: impl Fn(ObjectId) -> Option<f32>, in_view: impl Fn(Vec3, f32) -> bool,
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
            if !r.kept && !r.upright && r.cleared_at.is_none() {
                let root = r.world.w_axis.truncate();
                if sites.iter().any(|(at, radius)| at.distance(root) < radius + 0.35 * r.reach) {
                    r.cleared_at = Some(tick);
                }
            }
            if r.erosion() == 0. {
                r.receive_waves(waves);
                r.stir(&blows, rotors);
                for (climb, push) in loads { r.press(climb, *push); }
            }
            r.advance(tick, ground, blocks);
            r.erosion() < 1.
        });
        for r in &mut self.heaps {
            let at = r.world.w_axis;
            let state = fog.map_or(PresentationFowGrid::CELL_VISIBLE, |f| f.state_at_world_xy(at.x, at.z));
            r.seen |= state == PresentationFowGrid::CELL_VISIBLE;
            // Pieces of it may lie a long way off.
            r.shows = in_view(at.truncate(), if r.swept.is_empty() { 90. } else { 260. });
            if !r.shows || !r.seen || state == PresentationFowGrid::CELL_HIDDEN { continue; }
            for item in &r.items {
                let mut item = item.clone();
                item.fow_visibility = if state == PresentationFowGrid::CELL_VISIBLE { ObjectVisibility::VISIBLE } else { ObjectVisibility::FOGGED };
                r.bind(&mut item);
                show(item);
            }
        }
        self.blows = blows;
    }
}

impl super::RenderPipeline {
    /// Top of the rubble at a point on the ground, where any lies.
    pub(crate) fn rubble_at(&self, x: f32, z: f32) -> Option<f32> {
        self.ruins.lying(x, z, false).map(|(base, high)| base + high)
    }

    /// Rubble carries what drives or walks over it. `matrix` is lifted onto the
    /// heap below it, and a hull leans the way the heap slopes.
    pub(super) fn climb(&mut self, u: &crate::presentation_frame::UnitRenderInput, matrix: Mat4) -> Mat4 {
        if self.ruins.heaps.is_empty() && self.ruins.climbers.is_empty() && self.remains.idle() { return matrix; }
        if !u.rests_on_ground || u.is_structure { self.ruins.climbers.remove(&u.id); return matrix; }
        let tick = self.interpolation.shown_tick(u.logic_frame);
        let size = if u.object_type == crate::presentation_frame::PresentationObjectType::Infantry { 0. } else { u.selection_radius.clamp(4., 26.) };
        // Men step over wrecks and scrap. Tracks shove them.
        let extra = if size == 0. && !u.destroyed { self.remains.slope(matrix.w_axis.truncate()) } else { 0. };
        self.ruins.climb(u.id, matrix, size, tick, extra)
    }

    /// Keep what the unit at `index` just drew as its remains.
    pub(super) fn take_remains(&mut self, (id, index, kind, from): (ObjectId, usize, remains::Kind, usize), units: &[crate::presentation_frame::UnitRenderInput]) {
        let u = &units[index];
        let mine = |i: &RenderItem| i.owner == crate::graphics::render_item::RenderItemOwner::Object(id);
        if from >= self.render_items.len() || !self.render_items[from..].iter().all(mine) { return; }
        let items = self.render_items.split_off(from);
        let hips = self.soldiers.contacts((id, 0)).map(|c| c[2]).filter(|_| kind == remains::Kind::Body);
        let middle = hips.map(|h| h.with_y(items[0].world_position.y));
        self.remains.take(u, kind, middle, items, u.logic_frame);
    }

    #[allow(clippy::too_many_arguments)]
    // Full and retained draws use the same pressure front as the cloud.
    fn displayed_waves(&self, frame: &crate::presentation_frame::PresentationFrame) -> Vec<Wave> {
        #[cfg(feature = "game_client")]
        {
            let base = frame.frame.0;
            let (tick, effects) = self.retained_step(base).map_or((base, None),
                |(tick, _)| (tick, self.retained_effects(base, tick)));
            let lag = (f64::from(tick) - self.interpolation.shown_tick(base)) as f32;
            let bursts = effects.as_deref().map_or(&frame.nuclear_bursts, |s| &s.bursts);
            bursts.iter().map(|b| Wave {
                at: b.center.xzy(), id: b.id, launched: tick.saturating_sub(b.elapsed_ticks),
                front: generals_sim::special_power_strikes::neutron_front((b.elapsed_ticks as f32 - lag).max(0.)).0,
            }).collect()
        }
        #[cfg(not(feature = "game_client"))]
        { let _ = frame; Vec::new() }
    }

    // Keep the collected meshes, materials and visibility. Advance only
    // loose pieces, even while the worker is building the next full scene.
    #[cfg(feature = "game_client")]
    pub(super) fn refresh_ruins(&mut self, relief: Option<&generals_sim::environment::relief::GroundRelief>) {
        let Some(frame) = self.presentation_frame.as_deref() else { return };
        if self.ruins.idle() && self.remains.idle() { return; }
        let tick = self.interpolation.shown_tick(frame.frame.0);
        let waves = self.displayed_waves(frame);
        let terrain = self.native_terrain.as_ref();
        let ground = |x, z| terrain.and_then(|t| t.rendered_ground_height(x, z, relief))
            .or_else(|| frame.world_env.sample_gameplay_terrain_height(x, z));
        if !self.remains.idle() {
            let forces = remains::Forces {
                waves: &waves, blows: &[], movers: &self.ruins.movers, blocks: &self.ruins.blocks,
                rotors: &self.ruins.rotors, sites: &self.ruins.sites,
            };
            let top = |x, z| ground(x, z).map(|h| h + self.ruins.thick(x, z));
            self.remains.advance(tick, tick.ceil() as u32, &forces, &top);
            self.remains.refresh(tick, &mut self.render_items);
        }
        let mut changed = false;
        for r in &mut self.ruins.heaps {
            if tick <= r.shown { continue; }
            if r.erosion() == 0. { r.receive_waves(&waves); }
            changed |= r.awake || r.pressed;
            r.advance(tick, &ground, &self.ruins.blocks);
            changed |= r.erosion() > 0. && r.shows;
        }
        if !changed { return; }
        for item in &mut self.render_items {
            if item.ruin.is_none() { continue; }
            if let Some(r) = self.ruins.heaps.iter().find(|r| r.id == item.object_id) {
                r.bind(item);
            }
        }
    }

    pub(super) fn collect_ruins(
        &mut self, graphics: &crate::graphics::graphics_system::GraphicsSystem,
        frame: Option<&crate::presentation_frame::PresentationFrame>,
        units: &[crate::presentation_frame::UnitRenderInput], frustum: &[super::CullingPlane; 6], camera: Vec3, bypass: bool,
        #[cfg(feature = "game_client")] relief: Option<&generals_sim::environment::relief::GroundRelief>,
    ) {
        let Some(frame) = frame.filter(|f| f.host_physics_visuals.enhanced) else { return };
        let now = frame.frame.0;
        let (mut movers, mut sites, mut loads, mut blocks) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let quiet = self.ruins.idle() && self.remains.idle();
        for u in units {
            if u.is_structure {
                if u.under_construction && !quiet { sites.push((u.position, u.selection_radius)); }
                if !quiet && !u.destroyed && !u.under_construction
                    && let Some(o) = frame.objects.by_id(u.id) && o.max_height_above_position > 3.
                {
                    let half = o.pick_box_half_extents.map_or(Vec2::splat(0.7 * u.selection_radius), Vec2::from);
                    let turn = u.world_matrix_with_drawable_instance(None).to_scale_rotation_translation().1;
                    blocks.push(Block { id: u.id, at: u.position, turn, half, tall: o.max_height_above_position, velocity: Vec3::ZERO });
                }
                if u.destroyed || self.ruins.holds(u.id) { continue; }
                let models = || u.draw_models.iter().map(|m| &m.model_key).filter(|m| !m.trim().is_empty());
                if models().next().is_none() { continue; }
                let breaks = !u.under_construction && frame.objects.by_id(u.id).is_some_and(|o| !o.has_weapon);
                match self.ruins.standing.get_mut(&u.id) {
                    Some(s) => {
                        s.breaks = breaks;
                        s.seen = now;
                        if !s.models.iter().eq(models()) { s.models = models().cloned().collect(); }
                        s.team = u.team_color;
                    }
                    None => {
                        let world = super::gameplay_to_render_transform(u.world_matrix_with_drawable_instance(None));
                        self.ruins.standing.insert(u.id, Standing { breaks, models: models().cloned().collect(), world, team: u.team_color, seen: now });
                    }
                }
            } else if !quiet {
                let vehicle = u.object_type == crate::presentation_frame::PresentationObjectType::Vehicle;
                let climb = self.ruins.climbers.get(&u.id).copied();
                if let Some(c) = climb.filter(|_| !u.destroyed && (vehicle || u.velocity.length_squared() > 4.)) { loads.push((c, u.velocity.with_y(0.))); }
                if !vehicle || u.destroyed || !u.rests_on_ground { continue; }
                let at = u.position + Vec3::Y * climb.map_or(0., |c| c.lift);
                let mut hull = Block::hull(u.id, &u.world_matrix_with_drawable_instance(None), u.selection_radius, u.velocity);
                hull.at = at;
                blocks.push(hull);
                if u.velocity.length_squared() > 36. { movers.push(Mover { at, velocity: u.velocity, radius: u.selection_radius }); }
            }
        }
        let mut work: Vec<_> = self.ruins.take_cracks().into_iter().map(|c| (c, false)).collect();
        work.extend(self.ruins.take_falls().into_iter().map(|f| (f, true)));
        for ((id, tick, was), dead) in work {
            if dead && self.ruins.fell(id, tick) { continue; }
            let models: Vec<_> = was.models.iter().filter_map(|m| graphics.get_model(m).cloned()).collect();
            let name = was.models.join("+");
            let parts: Vec<_> = models.iter().flat_map(|m| (0..m.meshes.len()).map(move |i| (m, i))).collect();
            let meshes: Vec<_> = parts.iter().map(|(m, i)| &m.meshes[*i]).collect();
            let shape = self.ruins.shape(&name, || {
                let axis = super::gameplay_to_render_axis_matrix();
                shatter::shatter(&name, &meshes, axis, |at| {
                    let (model, i) = parts[at];
                    if ["MUZZLEFX", "BARRELFX", "HEADLIGHT"].iter().any(|k| meshes[at].name.contains(k)) { return None; }
                    model.mesh_local_transform_for_animation(i, 0, 0.)
                })
            });
            let Some(shape) = shape else { continue };
            let at = was.world.w_axis.truncate();
            let mut items: Vec<RenderItem> = shape.skins.iter().map(|(i, _)| {
                let mesh = meshes[*i];
                let mut item = RenderItem::new(id, format!("{}{name}", shatter::MODEL), *i, at, was.world, &mesh.material,
                    Self::render_pass_for_material(&mesh.material));
                item.apply_frozen_presentation_visuals(ObjectVisibility::VISIBLE, 0., was.team, false, [0.; 4]);
                item.apply_house_color_livery(&mesh.name);
                item
            }).collect();
            if !shape.core.indices.is_empty() {
                items.push(RenderItem::new(id, format!("{}{name}", shatter::MODEL), usize::MAX, at, was.world,
                    &Default::default(), super::RenderPass::ForwardOpaque));
            }
            for item in &mut items { item.ruin = Some(shape.clone()); }
            if dead { self.ruins.raise(id, items, &shape, was.world, tick); }
            else { self.ruins.heaps.push(Ruin::cracked(id, items, &shape, was.world, tick.saturating_sub(1))); }
        }
        if self.ruins.idle() && self.remains.idle() {
            self.remains.prune(now, |id| frame.objects.by_id(id).is_some());
            self.ruins.climbers.clear();
            self.ruins.knocks.clear();
            self.ruins.standing.retain(|_, s| now.wrapping_sub(s.seen) <= 90);
            return;
        }
        #[cfg(feature = "game_client")]
        let rotors: Vec<Rotor> = frame.surface_motion.live.iter().filter(|(_, r)| r[3] > 0.)
            .map(|(_, [x, y, z, radius])| Rotor::Disc { at: Vec3::new(*x, *y, *z), radius: *radius })
            .chain(frame.surface_motion.wings.iter().map(|w| Rotor::Wing(*w)))
            .chain(frame.objects.iter().filter(|u| !u.destroyed && crate::game_logic::elements::is_whirl(&u.template_name)).map(|u| Rotor::Whirl(u.position))).collect();
        #[cfg(not(feature = "game_client"))]
        let rotors: Vec<Rotor> = Vec::new();
        #[cfg(feature = "game_client")]
        let terrain = self.native_terrain.as_ref();
        let ground = |x: f32, z: f32| -> Option<f32> {
            #[cfg(feature = "game_client")]
            if let Some(h) = terrain.and_then(|t| t.rendered_ground_height(x, z, relief)) { return Some(h); }
            frame.world_env.sample_gameplay_terrain_height(x, z)
        };
        let tick = self.interpolation.shown_tick(now);
        let fog = (!bypass).then_some(&frame.fow_grid);
        let in_view = |at: Vec3, wide: f32| !frustum.iter().any(|p| p.normal.dot(at) + p.distance < -wide);
        let waves = self.displayed_waves(frame);
        let items = &mut self.render_items;
        let forces = remains::Forces { waves: &waves, blows: &self.ruins.blows, movers: &movers, blocks: &blocks, rotors: &rotors, sites: &sites };
        // Bodies and hulls thrown onto a heap stay on top of it.
        let lying = &self.ruins;
        let top = |x: f32, z: f32| ground(x, z).map(|h| h + lying.thick(x, z));
        self.remains.draw(tick, now, &forces, |id| frame.objects.by_id(id).is_some(), fog, &top, &mut self.soldiers.scattered, |at| in_view(at, 40.), |mut item| {
            item.distance = item.world_position.distance(camera);
            items.push(item);
        });
        self.ruins.draw(
            tick, &loads, &blocks, &rotors, &waves, &sites, |id| frame.objects.by_id(id).map(|o| if o.health_max > 0. { o.health_current / o.health_max } else { 1. }), in_view,
            fog, &ground,
            |mut item| {
                item.distance = item.world_position.distance(camera);
                items.push(item);
            },
        );
        self.ruins.climbers.retain(|_, c| tick - c.tick < 60. && c.tick <= tick);
        // One that is coming apart is watched through its pieces instead.
        let heaps = &self.ruins.heaps;
        self.ruins.standing.retain(|id, s| now.wrapping_sub(s.seen) <= 90 || heaps.iter().any(|r| r.upright && r.id == *id));
        self.ruins.blocks = blocks;
        self.ruins.movers = movers;
        self.ruins.rotors = rotors;
        self.ruins.sites = sites;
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
            r.advance(tick, &|_, _| Some(0.), &[]);
        }
        tick
    }

    #[test]
    fn retained_debris_stops_casting_a_solid_shadow_as_it_crumbles() {
        let mut ruin = Ruin::new(ObjectId(7), vec![], &tower(), Mat4::IDENTITY, 0, &[]);
        let mut item = RenderItem::new(
            ruin.id, "rubble".into(), 1, Vec3::ZERO, Mat4::IDENTITY,
            &Default::default(), super::super::RenderPass::ForwardOpaque,
        );
        ruin.bind(&mut item);
        assert!(!casts_volume_shadow(&item), "respect the scene shadow setting");
        item.casts_volume_shadow = true;
        let mut retired = false;
        for tick in 0..crate::game_logic::gunnery::SMOULDER {
            ruin.shown = f64::from(tick);
            ruin.bind(&mut item);
            let casts = casts_volume_shadow(&item);
            assert!(!retired || !casts, "a retained shadow must never blink back");
            if ruin.erosion() < 0.4 { assert!(casts); }
            if ruin.erosion() > 0.7 { assert!(!casts); }
            retired |= !casts;
        }
        assert!(retired);
        for (finish, expected) in [
            ((0.2, 5), true), ((0.8, 5), false), // wreck
            ((0.2, 3), true), ((0.8, 3), false), // flash ash
            ((28., 1 | (250 << 8)), true),       // a rising building
        ] {
            item.construction_front = Some(finish);
            assert_eq!(casts_volume_shadow(&item), expected);
        }
    }

    #[test]
    fn fallen_buildings_clear_even_out_of_view_or_under_continuous_rotor_wash() {
        let mut field = Ruins::default();
        let mut shape = tower();
        shape.pieces[1].half = Vec3::ONE; // light enough to catch the rotor wash
        for id in 1..=3 {
            field.raise(ObjectId(id), vec![], &shape, Mat4::IDENTITY, 100);
        }
        field.heaps.push(Ruin::cracked(ObjectId(4), vec![], &shape, Mat4::IDENTITY, 100));
        let wash = [Rotor::Disc { at: Vec3::Y * 18., radius: 50. }];
        for tick in 100..=460 {
            field.draw(tick as f64, &[], &[], &wash, &[], &[], |id| match id.0 {
                3 => Some(0.), // Still owned by the world, such as a map ruin.
                4 => Some(0.7),
                _ => None,
            }, |_, _| false, None, &|_, _| Some(0.), |_| unreachable!());
            if tick == 190 {
                assert_eq!(field.heaps.len(), 4, "allow time to see the collapse");
            }
        }
        let remaining: Vec<_> = field.heaps.iter().map(|r| r.id.0).collect();
        assert_eq!(remaining, [3, 4], "only world-owned buildings stay");
    }

    #[test]
    fn rebuilding_accelerates_clearance_only_on_the_new_footprint() {
        let mut field = Ruins::default();
        let shape = tower();
        field.raise(ObjectId(1), vec![], &shape, Mat4::IDENTITY, 100);
        field.raise(ObjectId(2), vec![], &shape, Mat4::from_translation(Vec3::X * 150.), 100);
        for (tick, expected) in [
            (150., &[0., 0.][..]), (165., &[0.5, 0.][..]), (180., &[0.][..]),
            (220., &[0.][..]), (280., &[0.5][..]), (340., &[][..]),
        ] {
            field.draw(tick, &[], &[], &[], &[], &[(Vec3::ZERO, 28.)], |_| None,
                |_, _| true, None, &|_, _| Some(0.), |_| unreachable!());
            let actual: Vec<_> = field.heaps.iter().map(Ruin::erosion).collect();
            assert_eq!(actual, expected, "tick {tick}");
        }
    }

    #[test]
    fn late_collection_catches_a_passing_front_once_without_reviving_old_waves() {
        let house = |tick| Ruin::new(ObjectId(7), Vec::new(), &tower(), Mat4::IDENTITY, tick, &[]);
        let mut delayed = house(103);
        let mut fresh = house(130);
        let wave = Wave { at: -Vec3::X * 20., id: 3, launched: 100, front: 220. };
        delayed.receive_waves(&[wave]);
        let impulse = delayed.bodies[1].v;
        assert!(impulse.x > 10.);
        delayed.receive_waves(&[wave]);
        assert_eq!(delayed.bodies[1].v, impulse);
        fresh.receive_waves(&[wave]);
        assert!(fresh.swept.is_empty());
    }

    #[test]
    fn airborne_wall_samples_each_display_frame_without_double_stepping() {
        let mut r = Ruin::new(ObjectId(7), Vec::new(), &tower(), Mat4::IDENTITY, 100, &[]);
        let slab = r.bodies.len() - 1;
        r.bodies[slab].lets_go = 0.;
        r.bodies[slab].v = Vec3::X * 60.;
        r.bodies[slab].spin = Vec3::Y * 3.;
        let center = r.bodies[slab].rest;
        let mut last = center;
        for n in 2..=30 {
            let tick = 100. + n as f64 / 4.;
            r.advance(tick, &|_, _| Some(0.), &[]);
            let at = r.palette[slab].transform_point3(center);
            if n > 2 {
                assert!((0.44..0.51).contains(&(at.x - last.x)), "draw {n}: {last} -> {at}");
            }
            let palette = r.palette.clone();
            r.advance(tick, &|_, _| Some(0.), &[]);
            assert!(Arc::ptr_eq(&palette, &r.palette));
            last = at;
        }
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
        for _ in 0..4000 { tick += 1.; r.repair(1.); r.advance(tick, &|_, _| Some(0.), &[]); }
        assert!(r.lost() == 0. && !r.awake, "mended: {}", r.lost());
        r.fell(tick as u32, &shape, &[]);
        assert!(r.awake && !r.upright);
        settle(&mut r, tick);
        assert!(r.lost() > 0.99);
    }

    #[test]
    fn tracks_pitch_both_ways_across_a_known_slab() {
        // A level slab two units high and wider than the tracks isolates
        // suspension response from the random position of shattered walls.
        let mut heap = Ruin::cracked(ObjectId(7), Vec::new(), &tower(), Mat4::IDENTITY, 100);
        heap.upright = false;
        let slab = (Vec3::Y, Quat::IDENTITY, Vec3::new(18., 1., 12.));
        heap.surface = Some(Surface::new(Vec3::ZERO, heap.reach, std::iter::once(slab)));
        let mut all = Ruins { heaps: vec![heap], ..Default::default() };
        for i in 0..=100 {
            let x = i as f32 - 50.;
            let pose = all.climb(ObjectId(9), Mat4::from_translation(Vec3::X * x), 12., f64::from(i), 0.);
            assert!(pose.z_axis.y.abs() < 0.001, "roll on a level slab at {x}");
            match i {
                32 => assert!(pose.x_axis.y > 0.03, "front tracks climbing"),
                50 => assert!((pose.w_axis.y - 2.).abs() < 0.1, "both tracks on top"),
                68 => assert!(pose.x_axis.y < -0.03, "front tracks descending"),
                100 => assert_eq!(pose.w_axis.y, 0.),
                _ => {}
            }
        }
    }

    #[test]
    fn somebody_on_foot_climbs_rubble_step_by_step() {
        let mut heap = Ruin::cracked(ObjectId(7), Vec::new(), &tower(), Mat4::IDENTITY, 100);
        heap.upright = false;
        let slab = (Vec3::Y * 9., Quat::IDENTITY, Vec3::new(18., 9., 12.));
        heap.surface = Some(Surface::new(Vec3::ZERO, heap.reach, std::iter::once(slab)));
        let mut all = Ruins { heaps: vec![heap], ..Default::default() };
        let (mut last, mut most) = (0_f32, 0_f32);
        for i in 0..200 {
            let high = all.climb(ObjectId(9), Mat4::from_translation(Vec3::X * (i as f32 * 0.5 - 50.)), 0., f64::from(i), 0.).w_axis.y;
            assert!((high - last).abs() < 0.6, "jumps from {last} to {high}");
            (last, most) = (high, most.max(high));
        }
        assert!(most > 1. && most <= WADES && last < 0.05, "{most} {last}");
    }

    #[test]
    fn people_walking_over_a_heap_never_move_the_concrete() {
        let shape = tower();
        let mut r = Ruin::cracked(ObjectId(7), Vec::new(), &shape, Mat4::IDENTITY, 100);
        r.shown = 110.;
        r.fell(110, &shape, &[]);
        let tick = settle(&mut r, 110.);
        let rest: Vec<_> = r.bodies.iter().map(|b| (b.at, b.turn)).collect();
        for i in 0..400 {
            let at = Vec3::new((i % 40) as f32 * 1.5 - 30., 1., (i / 40) as f32 * 6. - 30.);
            r.press(&Climb { at, turn: Quat::IDENTITY, half: Vec2::splat(1.5), ..Default::default() }, Vec3::X * 20.);
            r.advance(tick + f64::from(i), &|_, _| Some(0.), &[]);
        }
        assert!(!r.awake && r.bodies.iter().zip(&rest).all(|(b, was)| (b.at, b.turn) == *was));
    }

    #[test]
    fn a_hull_climbs_over_a_heap_and_comes_down_again() {
        let shape = tower();
        let mut r = Ruin::cracked(ObjectId(7), Vec::new(), &shape, Mat4::IDENTITY, 100);
        r.shown = 110.;
        r.fell(110, &shape, &[]);
        // Settling and driving the entire course can outlast a temporary
        // wreck. Use a world-owned ruin to exercise the full crossing.
        r.kept = true;
        let tick = settle(&mut r, 110.);
        r.shape_up();
        let top = (0..60).flat_map(|i| (0..60).map(move |k| (i, k))).filter_map(|(i, k)| r.high(i as f32 - 30., k as f32 - 30., false)).map(|h| h.1).fold(0., f32::max);
        let mut all = Ruins { heaps: vec![r], ..Default::default() };
        let (mut most, mut nose, mut descent, mut last) = (0_f32, 0_f32, 0_f32, 0_f32);
        for i in 0..200 {
            let x = -100. + i as f32;
            let m = all.climb(ObjectId(9), Mat4::from_translation(Vec3::X * x), 12., f64::from(i), 0.);
            // What is below the hull is below it, whatever it was before.
            if let Some(c) = all.climbers.get(&ObjectId(9)).copied() {
                all.heaps[0].press(&c, Vec3::X * 20.);
                let up = c.turn * Vec3::Y;
                for b in all.heaps[0].bodies.iter().skip(1).filter(|b| Ruin::carries(b)) {
                    if let Some(h) = contact::over(b.at, b.turn, b.half, c.at.x, c.at.z) { assert!(h < c.at.y + 0.3, "cuts at {x}: {h} over {}", c.at.y); }
                }
                assert!(up.y > 0.6);
            }
            assert!((m.w_axis.y - last).abs() < 2., "jumps at {x}");
            all.heaps[0].advance(tick + f64::from(i), &|_, _| Some(0.), &[]);
            all.heaps[0].shape_up();
            // The location of the first slab depends on the fracture.
            // Check pitch against actual ascent and descent along the path.
            if m.w_axis.y > last { nose = nose.max(m.x_axis.y); }
            if m.w_axis.y < last { descent = descent.min(m.x_axis.y); }
            last = m.w_axis.y;
            most = most.max(last);
        }
        assert!(most > 0.8 && most <= top + 0.1, "{most} of {top}");
        assert!(nose > 0., "noses up on the way: {nose}");
        assert!(descent < 0., "noses down on the way off: {descent}");
        assert!(last < 0.05);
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
    fn a_nuclear_wave_sweeps_a_heap_away_and_leaves_the_far_one() {
        let sweep = |far: f32| {
            let mut r = Ruin::new(ObjectId(7), Vec::new(), &tower(), Mat4::IDENTITY, 100, &[]);
            let done = settle(&mut r, 100.);
            let before: Vec<Vec3> = r.bodies.iter().map(|b| b.at).collect();
            r.sweep(&Wave { at: Vec3::X * -far, id: 9, front: far, launched: 0 });
            if r.awake { settle(&mut r, done); }
            assert!(r.bodies[1..].iter().all(|b| b.at.y > 0.2 && b.at.y < 24.), "nothing hangs in the air");
            r.bodies.iter().zip(&before).skip(1).map(|(b, p)| b.at.x - p.x).sum::<f32>() / 64.
        };
        let (near, mid, far) = (sweep(80.), sweep(150.), sweep(400.));
        assert!(near > 40. && mid > 5. && near > mid && far == 0., "{near} {mid} {far}");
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
