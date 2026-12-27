//! A building site as one thing. `building_life` says how far it is; this puts
//! up the fence and the scaffolding for it, sends the people about, and takes
//! everything away again. Nobody and nothing appears out of thin air: men come
//! out of the machine that brought them and take the stairs, the fence unfolds
//! panel by panel, the scaffolding goes up storey by storey.
//! Drawing only, on the clock that is shown.
use super::crane::{self, Plot, Stand};
use super::worksite::{self as parts, Style, BAY, DEPTH, MODEL, PANEL_HIGH, PANEL_LONG, STOREY, STYLE};
use crate::game_logic::gunnery::noise;
use crate::presentation_frame::building_life::{ease, Facts, Hands, Life, Look, Stage};
use glam::{Mat4, Quat, Vec2, Vec3, Vec3Swizzles};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
mod crew;
use crew::Man;

/// Air between the wall and the scaffolding.
const OFF: f32 = 2.5;
/// Room for people between the fence and what is inside it.
const LANE: f32 = 4.;
const GRAVITY: f32 = 74.;

pub(in crate::graphics::render_pipeline) type Ground<'a> = &'a dyn Fn(Vec3) -> Option<f32>;

/// One mesh to draw: which model, which part of it, where and how solid.
#[derive(Clone, Copy, Debug)]
pub(in crate::graphics::render_pipeline) struct Prop {
    pub model: &'static str,
    pub part: usize,
    pub at: Mat4,
    pub solid: f32,
}

/// What else is on the field near a site.
#[derive(Clone, Copy, Debug)]
pub(in crate::graphics::render_pipeline) struct Neighbour {
    pub plot: Plot,
    pub building: bool,
    /// A vehicle that brings builders.
    pub builder: bool,
}

/// Scaffolding along one side of one block.
struct Side {
    /// Left end of the run at the wall.
    foot: Vec3,
    turn: Quat,
    bays: usize,
    stretch: f32,
    storeys: usize,
    pattern: usize,
    /// Storeys that stand now.
    level: f32,
    late: f32,
    /// There is a way from its stairs to the lane along the fence.
    open: bool,
}

impl Side {
    /// `x` along the run in units of its mesh, `z` away from the wall.
    fn spot(&self, x: f32, deck: usize, z: f32) -> Vec3 {
        self.foot + self.turn * Vec3::new(x * self.stretch, STOREY * deck as f32, z)
    }

    fn long(&self) -> f32 { BAY * self.bays as f32 }
}

/// One panel of the fence, from post to post.
#[derive(Clone, Copy, Debug)]
struct Panel {
    a: Vec3,
    b: Vec3,
    /// A neighbour's wall closes this stretch.
    taken: bool,
    /// How far it stands open for someone passing.
    open: f32,
}

/// The fence, and the lane along the inside of it.
struct Ring {
    /// Towards +X, -X, +Z and -Z of the site.
    edge: [f32; 4],
    panels: Vec<Panel>,
    /// Where the builders come and go.
    gate: usize,
}

struct Lay {
    sides: Vec<Side>,
    ring: Ring,
    stand: Option<Stand>,
}

pub(in crate::graphics::render_pipeline) struct Site {
    pub life: Life,
    pub look: Look,
    plot: Plot,
    style: Style,
    seed: u32,
    /// The buildings on the pad, traced from the model.
    blocks: Option<Vec<Plot>>,
    lay: Option<Lay>,
    men: Vec<Man>,
    sent: u32,
    /// Where the men come from: a hull, or a hole in the ground.
    door: Option<Vec3>,
    /// Seconds of work, for whatever moves only while it goes on.
    clock: f32,
    near: Vec<Neighbour>,
}

fn blow(since: f32, delay: f32, seconds: f32) -> f32 {
    let t = ((since - delay) / seconds).clamp(0., 1.);
    t * t
}

impl Site {
    pub(in crate::graphics::render_pipeline) fn new(plot: Plot, style: Style, seed: u32, facts: Facts) -> Self {
        let life = Life::begin(facts);
        Self { look: life.look(), life, plot, style, seed, blocks: None, lay: None, men: Vec::new(), sent: 0, door: None, clock: 0., near: Vec::new() }
    }

    pub(in crate::graphics::render_pipeline) fn plot(&self) -> Plot { self.plot }

    pub(in crate::graphics::render_pipeline) fn traced(&self) -> bool { self.blocks.is_some() }

    pub(in crate::graphics::render_pipeline) fn trace(&mut self, blocks: Vec<Plot>) {
        // A small tower is all wall and no block. It is built from the same
        // scaffolding, just less of it.
        self.blocks = Some(if blocks.is_empty() {
            vec![Plot { half: (self.plot.half * 0.55).max(Vec2::splat(4.)).min(Vec2::splat(16.)), ..self.plot }]
        } else { blocks });
    }

    fn spin(&self) -> Quat { Quat::from_rotation_y(self.plot.yaw) }

    fn local(&self, p: Vec3) -> Vec2 { (self.spin().conjugate() * (p - self.plot.at)).xz() }

    fn world(&self, p: Vec2) -> Vec3 { self.plot.at + self.spin() * Vec3::new(p.x, 0., p.y) }

    fn sides(&self, blocks: &[Plot], ground: Ground) -> Vec<Side> {
        let mut sides = Vec::new();
        for (index, side) in (0..blocks.len()).flat_map(|b| (0..4).map(move |s| (b, s))) {
            let block = &blocks[index];
            let next_door = || self.near.iter().filter(|n| n.building).map(|n| &n.plot)
                .chain(blocks[..index].iter().chain(&blocks[index + 1..]));
            let (near, wide) = if side % 2 == 0 { (block.half.y, block.half.x + OFF + DEPTH) } else { (block.half.x, block.half.y + OFF) };
            // Side 0 looks along +Z, the next ones follow round the building.
            let turn = Quat::from_rotation_y(block.yaw + side as f32 * FRAC_PI_2);
            let foot = block.at + turn * Vec3::Z * (near + OFF);
            // No room next to a neighbour, and none on a slope.
            let mut low = f32::INFINITY;
            let fits = [-1., -0.5, 0., 0.5, 1.].iter().all(|t| {
                let p = foot + turn * Vec3::new(t * wide, 0., DEPTH + 3.);
                let Some(y) = ground(p) else { return false };
                low = low.min(y);
                (y - self.plot.at.y).abs() < 5. && next_door().all(|o| o.gap(p) > 0.8)
            });
            if !fits { continue; }
            let bays = (2. * wide / BAY).round().clamp(1., parts::LONGEST as f32);
            let foot = (foot + turn * Vec3::X * -wide).with_y(low);
            sides.push(Side {
                foot, turn, bays: bays as usize, stretch: 2. * wide / (bays * BAY),
                storeys: (block.height * 0.9 / STOREY).ceil().clamp(1., 6.) as usize,
                pattern: (self.seed >> 3) as usize + side + index, level: 0.,
                late: 0.05 * ((side + (noise(self.seed ^ index as u32, 32) * 4.) as usize) % 4) as f32,
                open: false,
            });
        }
        sides
    }

    /// The fence takes in the scaffolding, and gives way to the neighbours.
    fn ring(&self, blocks: &[Plot], sides: &[Side], ground: Ground) -> Ring {
        let half = self.plot.half;
        let mut most = [half.x, half.x, half.y, half.y];
        let mut least = most.map(|h| h * 0.6);
        let mut take = |edge: &mut [f32; 4], p: Vec2| {
            for (e, v) in edge.iter_mut().zip([p.x, -p.x, p.y, -p.y]) { *e = e.max(v); }
        };
        for b in blocks {
            for (x, z) in [(1., 1.), (1., -1.), (-1., 1.), (-1., -1.)] {
                let p = self.local(b.at + Quat::from_rotation_y(b.yaw) * Vec3::new(b.half.x * x, 0., b.half.y * z));
                take(&mut least, p);
                take(&mut most, p);
            }
        }
        for s in sides {
            for (x, z) in [(0., DEPTH + 3.), (s.long(), DEPTH + 3.)] { take(&mut most, self.local(s.spot(x, 0, z))); }
        }
        let walls: Vec<&Plot> = self.near.iter().filter(|n| n.building).map(|n| &n.plot).collect();
        let mut edge = most.map(|e| e + LANE);
        // Pull each side in until it clears what stands next door.
        for k in 0..4 {
            let full = edge[k];
            for step in 0..=5 {
                edge[k] = full + (least[k] + 1.5 - full) * step as f32 / 5.;
                let (from, to) = Self::side_of(&edge, k);
                let steps = (from.distance(to) / 4.).ceil();
                if (0..=steps as u32).all(|i| {
                    let p = self.world(from.lerp(to, i as f32 / steps));
                    walls.iter().all(|w| w.gap(p) > 0.6)
                }) { break; }
            }
        }
        let mut panels = Vec::new();
        for k in [0, 3, 1, 2] {
            let (from, to) = Self::side_of(&edge, k);
            let count = (from.distance(to) / PANEL_LONG).round().max(1.) as usize;
            let post = |i: usize| {
                let p = self.world(from.lerp(to, i as f32 / count as f32));
                p.with_y(ground(p).unwrap_or(self.plot.at.y))
            };
            panels.extend((0..count).map(|i| {
                let (a, b) = (post(i), post(i + 1));
                Panel { a, b, taken: walls.iter().any(|w| w.gap(a.lerp(b, 0.5)) < 0.4), open: 0. }
            }));
        }
        Ring { edge, panels, gate: 0 }
    }

    /// Both ends of one side of the ring, so that the four follow each other
    /// round it in the order +X, -Z, -X, +Z.
    fn side_of(edge: &[f32; 4], k: usize) -> (Vec2, Vec2) {
        let [px, nx, pz, nz] = *edge;
        match k {
            0 => (Vec2::new(px, pz), Vec2::new(px, -nz)),
            3 => (Vec2::new(px, -nz), Vec2::new(-nx, -nz)),
            1 => (Vec2::new(-nx, -nz), Vec2::new(-nx, pz)),
            _ => (Vec2::new(-nx, pz), Vec2::new(px, pz)),
        }
    }

    fn survey(&mut self, ground: Ground) {
        let Some(blocks) = self.blocks.as_ref() else { return };
        let mut sides = self.sides(blocks, ground);
        let mut ring = self.ring(blocks, &sides, ground);
        // Nobody walks through the next hut to get to his stairs.
        for s in &mut sides {
            let foot = s.spot(parts::STAIRS[0], 0, parts::STAIRS_OUT);
            let out = s.turn * Vec3::Z;
            let far = (0..60).map(|i| i as f32 * 2.).find(|d| {
                let p = self.local(foot + out * *d);
                let e = ring.edge;
                p.x > e[0] - LANE || -p.x > e[1] - LANE || p.y > e[2] - LANE || -p.y > e[3] - LANE
            }).unwrap_or(120.);
            s.open = (0..=(far / 2.) as u32).all(|i| {
                let p = foot + out * (i as f32 * 2.);
                blocks.iter().all(|b| b.gap(p) > 0.9)
            });
        }
        // The machine keeps clear of the fence, and the fence of the machine.
        let edge = Vec2::new(ring.edge[0].max(ring.edge[1]), ring.edge[2].max(ring.edge[3]));
        let near: Vec<Plot> = self.near.iter().map(|n| n.plot).collect();
        let stand = crane::stand(&self.plot, edge, self.seed, &near, ground);
        let door = self.door.unwrap_or_else(|| self.world(Vec2::new(ring.edge[0] + 20., 0.)));
        ring.gate = (0..ring.panels.len()).filter(|&i| !ring.panels[i].taken).min_by(|&a, &b| {
            let far = |i: usize| ring.panels[i].a.lerp(ring.panels[i].b, 0.5).distance_squared(door);
            far(a).total_cmp(&far(b))
        }).unwrap_or(0);
        self.lay = Some(Lay { sides, ring, stand });
    }

    /// Everything is taken away and everybody has gone home.
    pub(in crate::graphics::render_pipeline) fn over(&self) -> bool {
        self.life.stage == Stage::Quiet && (self.men.is_empty() || self.life.since > 40.)
    }

    /// Take in what the simulation says now, and what is around.
    pub(in crate::graphics::render_pipeline) fn hear(&mut self, facts: Facts, near: impl Iterator<Item = Neighbour>) {
        self.life.hear(facts);
        self.near.clear();
        self.near.extend(near);
    }

    /// Everything moves on by `dt` seconds.
    pub(in crate::graphics::render_pipeline) fn pass(&mut self, dt: f32, ground: Ground) {
        self.life.pass(dt);
        self.look = self.life.look();
        if self.life.busy() { self.clock += dt; }
        if self.blocks.is_none() || self.life.stage == Stage::Planned && self.look.fence <= 0. { return; }
        if self.door.is_none() && self.life.stage != Stage::Finishing {
            let edge = |n: &Neighbour| n.plot.gap(self.plot.at) - self.plot.half.length();
            self.door = self.near.iter().filter(|n| n.builder && edge(n) < 60.)
                .min_by(|a, b| edge(a).total_cmp(&edge(b))).map(|n| n.plot.at);
        }
        if self.lay.is_none() { self.survey(ground); }
        let Some(mut lay) = self.lay.take() else { return };
        // Someone has since built where the machine stands.
        if lay.stand.is_some_and(|s| self.near.iter().any(|n| n.building && s.on(&n.plot))) { lay.stand = None; }
        for side in &mut lay.sides {
            let most = side.storeys as f32;
            let goal = ((self.look.scaffold * (1. + side.late) - side.late).max(0.) * most).min(most);
            // Nobody takes away the deck that a man still stands on.
            side.level = goal;
        }
        for man in self.men.iter().filter(|m| !m.falls()) {
            if let Some((side, deck)) = man.needs() { let s = &mut lay.sides[side]; s.level = s.level.max(deck as f32); }
        }
        self.lay = Some(lay);
        self.lead(dt, ground);
        self.gates(dt);
    }

    fn gates(&mut self, dt: f32) {
        let Some(lay) = self.lay.as_mut() else { return };
        let k = 1. - (-dt * 7.).exp();
        for p in &mut lay.ring.panels {
            let mid = p.a.lerp(p.b, 0.5);
            let passing = self.near.iter().any(|n| !n.building && n.plot.at.distance_squared(mid) < 60. * 60. && n.plot.gap(mid) < 5.)
                || self.men.iter().any(|m| m.at.xz().distance_squared(mid.xz()) < 5.5 * 5.5);
            p.open += (f32::from(u8::from(passing)) - p.open) * k;
        }
    }

    pub(in crate::graphics::render_pipeline) fn props(&self, out: &mut Vec<Prop>) {
        let Some(lay) = &self.lay else { return };
        self.fence(&lay.ring, out);
        for (i, side) in lay.sides.iter().enumerate() { self.scaffold(i, side, out); }
        for man in &self.men { man.draw(self.style, out); }
        if self.style == Style::Timber && self.look.fence > 0. && let Some(at) = self.hatch() {
            out.push(self.prop(parts::HATCH, Mat4::from_translation(at - Vec3::Y * (2.5 * (1. - ease(0., 0.5, self.look.fence))))));
        }
        let big = self.plot.half.length() > 24.;
        if self.style == Style::Steel && big && (lay.stand.is_none() || noise(self.seed, 31) < 0.4) {
            self.drones(out);
        } else if self.style != Style::Timber && let Some(stand) = &lay.stand {
            let (machine, solid) = crane::pose(&self.plot, stand, self.life.done, self.look.crane, self.seed);
            let foot = stand.foot();
            // Struck down, it goes over away from the building.
            let tip = self.look.fall.map(|since| {
                let away = (foot - self.plot.at).with_y(0.).normalize_or(Vec3::X);
                let over = Quat::from_axis_angle(Vec3::Y.cross(away), 1.45 * blow(since, 0.25, 1.5));
                Mat4::from_translation(foot - Vec3::Y * (9. * ease(7., 9.6, since))) * Mat4::from_quat(over) * Mat4::from_translation(-foot)
            });
            out.extend(machine.into_iter().map(|(part, at)| Prop { model: crane::MODEL, part, at: tip.map_or(at, |t| t * at), solid }));
        }
    }

    fn prop(&self, part: usize, at: Mat4) -> Prop { Prop { model: MODEL, part: self.style as usize * STYLE + part, at, solid: 1. } }

    /// It unfolds both ways from the gate like a paper screen, every panel
    /// swinging out from behind the last, and folds up the same way.
    fn fence(&self, ring: &Ring, out: &mut Vec<Prop>) {
        const SPREAD: f32 = 2.4;
        let count = ring.panels.len();
        if self.look.fence <= 0. || count == 0 { return; }
        let longest = (count / 2) as f32;
        for (i, p) in ring.panels.iter().enumerate() {
            if p.taken { continue; }
            let ahead = (i + count - ring.gate) % count;
            let forward = ahead <= count / 2;
            let depth = if forward { ahead } else { count - ahead } as f32;
            let up = ease(0., 1., (self.look.fence * (longest + SPREAD) - depth) / SPREAD);
            if up <= 0. { continue; }
            // Hinged on the post nearer to the gate.
            let (a, b) = if forward { (p.a, p.b) } else { (p.b, p.a) };
            let along = b - a;
            let long = along.xz().length().max(0.1);
            let yaw = (-along.z).atan2(along.x);
            let fold = if ahead == 0 { 0. } else { PI * (1. - up) };
            // Out of the way of whoever comes through, whichever side is out.
            let swing = (fold + 1.75 * p.open * up) * if forward { 1. } else { -1. };
            // The first one is raised from the ground.
            let mut tilt = if ahead == 0 { -FRAC_PI_2 * (1. - up) } else { 0. };
            let mut at = a - Vec3::Y * if ahead == 0 { 0.6 * (1. - ease(0., 0.12, up)) } else { 0. };
            if let Some(since) = self.look.fall {
                let r = |lane| noise(self.seed ^ i as u32, lane);
                let mid = a.lerp(b, 0.5);
                let out = (mid - self.plot.at).with_y(0.);
                // The blast reaches them one after the other.
                let flat = blow(since, out.length() / 190. + 0.12 * r(71), 0.35 + 0.2 * r(72));
                tilt = (FRAC_PI_2 - 0.10 * r(73)) * flat * if forward { 1. } else { -1. };
                at += out.normalize_or_zero() * (5. * r(74) * flat);
                at.y -= 1.6 * ease(6. + 2. * r(75), 9.6, since);
            }
            // Panels on a slope are sheared, their posts stay upright.
            let shear = Mat4::from_cols(
                Vec3::new(long / PANEL_LONG, along.y / PANEL_LONG * up, 0.).extend(0.), Vec3::Y.extend(0.), Vec3::Z.extend(0.), glam::Vec4::W);
            let turn = Quat::from_rotation_y(yaw + swing) * Quat::from_rotation_x(tilt);
            let kind = (noise(self.seed ^ i as u32, 70) * parts::PANELS as f32) as usize % parts::PANELS;
            out.push(self.prop(parts::PANEL + kind, Mat4::from_rotation_translation(turn, at) * shear));
        }
    }

    fn scaffold(&self, index: usize, s: &Side, out: &mut Vec<Prop>) {
        if s.level <= 0.01 { return; }
        let place = |y: f32, slide: f32| Mat4::from_scale_rotation_translation(
            Vec3::new(s.stretch, 1., 1.), s.turn, s.foot + s.turn * Vec3::X * slide + Vec3::Y * y);
        for k in 0..s.level.ceil() as usize {
            let t = (s.level - k as f32).min(1.);
            let base = STOREY * k as f32;
            // The poles are pushed up out of the storey below, then the
            // planks go down bay by bay from the stairs.
            let poles = ease(0., 0.45, t);
            let laid = ((t - 0.40) / 0.60).clamp(0., 1.) * s.bays as f32;
            let pattern = (s.pattern + k) % parts::PATTERNS * 16;
            let from = out.len();
            out.push(self.prop(parts::FRAME + s.bays, place(base - STOREY * (1. - poles), 0.)));
            if poles > 0.6 { out.push(self.prop(parts::STAIR + k % 2, place(base - STOREY * (1. - ease(0.27, 0.45, t)), 0.))); }
            let (whole, rest) = (laid.floor() as usize, laid.fract());
            if whole > 0 { out.push(self.prop(parts::DECKS + pattern + whole, place(base, 0.))); }
            if rest > 0.02 && whole < s.bays {
                // Slid along what is already there.
                out.push(self.prop(parts::LAID + pattern + whole, place(base + 0.4 * (1. - rest), -BAY * s.stretch * (1. - rest) * f32::from(u8::from(whole > 0)))));
            }
            let Some(since) = self.look.fall else { continue };
            // Every storey comes down for itself and lies where it fell.
            let r = |lane| noise(self.seed ^ (index * 8 + k) as u32, lane);
            let t = (since - 0.12 * r(61) - 0.05 * (s.storeys - k) as f32).max(0.);
            let floor = 0.4 + 0.5 * k as f32;
            let y = (base - 0.5 * GRAVITY * t * t).max(floor.min(base));
            let over = (1.35 + 0.25 * r(62)) * blow(t, 0.05, 0.55 + 0.18 * k as f32);
            let pivot = s.foot + s.turn * Vec3::Z * DEPTH;
            let drift = s.turn * Vec3::new((r(63) - 0.5) * 7., 0., 1.6 * k as f32) * blow(t, 0., 0.7) - Vec3::Y * (13. * ease(6.5, 9.6, since));
            let moved = Mat4::from_translation(pivot + drift + Vec3::Y * y)
                * Mat4::from_quat(Quat::from_axis_angle(s.turn * Vec3::X, over) * Quat::from_rotation_y((r(64) - 0.5) * 0.4 * over))
                * Mat4::from_translation(-pivot - Vec3::Y * base);
            for prop in &mut out[from..] { prop.at = moved * prop.at; }
        }
    }

    fn drones(&self, out: &mut Vec<Prop>) {
        let spin = self.spin();
        let shown = ease(0.1, 0.5, self.look.crane) * f32::from(u8::from(self.look.fall.is_none()));
        for i in 0..if self.plot.half.length() > 60. { 3 } else { 2 } {
            let who = self.seed ^ (i as u32).wrapping_mul(0x9E37_79B1);
            let clock = self.clock / 6.5 + 0.37 * i as f32;
            let (turn, u) = (clock as u32, clock.fract());
            let r = |lane| noise(who ^ turn.wrapping_mul(0x9E37), lane);
            let goal = self.plot.at + spin * Vec3::new((r(1) - 0.5) * 1.3 * self.plot.half.x, 0., (r(2) - 0.5) * 1.3 * self.plot.half.y);
            let way = Quat::from_rotation_y(TAU * r(3)) * Vec3::X;
            let over = goal.with_y(self.plot.at.y + self.plot.height + 26. + 9. * i as f32);
            // Swoop in with a load, let it down, and climb away without it.
            let (come, go) = (ease(0., 0.34, u), ease(0.62, 1., u));
            let far = way * 170. + Vec3::Y * 60.;
            let onward = Quat::from_rotation_y(2.2 + 1.6 * r(4)) * way * 170. + Vec3::Y * 80.;
            let bob = Vec3::new((self.clock * 1.7 + i as f32).sin(), (self.clock * 2.3).sin(), (self.clock * 1.3).cos()) * 0.7;
            // When the work is done they climb away from wherever they are.
            let leaves = ease(0., 2., self.life.since) * f32::from(u8::from(self.life.stage == Stage::Finishing));
            let at = over + far * (1. - come) + onward * go + bob + (way * 90. + Vec3::Y * 110.) * leaves;
            let solid = ease(0., 0.1, u) * (1. - ease(0.9, 1., u)) * shown;
            if solid < 0.03 { continue; }
            // Lean into the way it speeds up.
            let push = (come * (1. - come) * if u < 0.17 { -1. } else { 1. }) * far.normalize() + go * (1. - go) * onward.normalize();
            let lean = Quat::from_rotation_arc(Vec3::Y, (Vec3::Y + push.with_y(0.) * 1.5).normalize());
            let turned = lean * Quat::from_rotation_y(TAU * r(5));
            let mut put = |model, part, at| out.push(Prop { model, part, at, solid });
            put(MODEL, parts::DRONE, Mat4::from_rotation_translation(turned, at));
            for (k, (x, z)) in [(-4.6, -4.6), (4.6, -4.6), (4.6, 4.6), (-4.6, 4.6)].into_iter().enumerate() {
                let blade = turned * Quat::from_rotation_y((self.clock + self.life.since) * 41. * if k % 2 == 0 { 1. } else { -1. });
                put(MODEL, parts::ROTOR, Mat4::from_rotation_translation(blade, at + turned * Vec3::new(x, 1.3, z)));
            }
            let work = self.plot.at.y + self.plot.height * self.life.done + 6.;
            let drop = ease(0.34, 0.54, u) * (1. - ease(0.56, 0.66, u));
            let hook = at.with_y(at.y - 7. - (at.y - 7. - work).max(0.) * drop) - push * 5.;
            crane::sling(at, hook, turned, if u < 0.55 { Some(turn) } else { None }, |part, at| put(crane::MODEL, part, at));
        }
    }
}

#[cfg(test)]
mod tests;
