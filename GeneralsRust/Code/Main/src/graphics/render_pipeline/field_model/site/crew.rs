//! The people on a site. Each has a place he stands on and a way to the next,
//! along decks, down stairs and round the inside of the fence, and he takes it
//! step by step. No clock ever puts him somewhere else.
use super::*;
use parts::{ARM, BODY, LEG, PLANK, STAIRS, STAIRS_OUT};
use std::collections::VecDeque;

const WALK: f32 = 15.;
const HURRY: f32 = 30.;
/// How deep the tunnel is that the men of the GLA come out of.
const DEEP: f32 = 10.;
const WALKWAY: f32 = 0.5 * DEPTH;

#[derive(Clone, Copy, Debug)]
struct Step {
    to: Vec3,
    /// Keep to the ground as it is there.
    ground: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing { Works, Leaves, Flees, Falls(Vec3) }

#[derive(Debug)]
pub(super) struct Man {
    who: u32,
    pub(super) at: Vec3,
    yaw: f32,
    path: VecDeque<Step>,
    side: usize,
    deck: usize,
    /// The highest deck that he needs until he is where he goes.
    high: usize,
    doing: Doing,
    /// Seconds until he looks for something else to do.
    task: f32,
    turn: u32,
    stride: f32,
    swing: f32,
    carries: bool,
    busy: bool,
    /// Seconds since he set out, and until he is out of sight.
    age: f32,
    fades: Option<f32>,
}

impl Man {
    pub(super) fn needs(&self) -> Option<(usize, usize)> { (self.high > 0).then_some((self.side, self.high)) }

    #[cfg(test)]
    pub(super) fn who(&self) -> u32 { self.who }

    pub(super) fn falls(&self) -> bool { matches!(self.doing, Doing::Falls(_)) }

    fn r(&self, lane: u32) -> f32 { noise(self.who ^ self.turn.wrapping_mul(0x9E37_79B9), lane) }

    /// Down the stairs from the deck he is on, or up to one.
    fn climb(&mut self, s: &Side, to: usize) {
        let step = |x: f32, deck: usize, z: f32| Step { to: s.spot(x, deck, z), ground: false };
        // A flight ends right above where the next one starts.
        let end = |deck: usize| STAIRS[deck % 2];
        self.high = self.high.max(self.deck).max(to);
        if self.deck > 0 { self.path.push_back(step(end(self.deck), self.deck, WALKWAY)); }
        self.path.push_back(step(end(self.deck), self.deck, STAIRS_OUT));
        while self.deck != to {
            if self.deck < to { self.deck += 1; } else { self.deck -= 1; }
            self.path.push_back(step(end(self.deck), self.deck, STAIRS_OUT));
        }
        if to > 0 { self.path.push_back(step(end(to), to, WALKWAY)); }
    }

    fn walk(&mut self, dt: f32, ground: Ground) {
        let hurry = self.doing != Doing::Works || self.age < 9. && self.path.len() > 2;
        let mut left = dt * if self.doing == Doing::Flees { 1.4 * HURRY } else if hurry { HURRY } else { WALK } * (0.88 + 0.24 * noise(self.who, 1));
        while left > 0. && let Some(step) = self.path.front().copied() {
            let to = if step.ground { step.to.with_y(ground(step.to).unwrap_or(step.to.y)) } else { step.to };
            let way = to - self.at;
            let far = way.length();
            if way.xz().length_squared() > 0.01 {
                let goal = (-way.z).atan2(way.x);
                let turn = (goal - self.yaw + PI).rem_euclid(TAU) - PI;
                self.yaw += turn * (1. - (-dt * 14.).exp());
            }
            let go = left.min(far);
            self.stride += go;
            left -= go;
            if far <= go + 1e-3 {
                self.at = to;
                self.path.pop_front();
            } else {
                self.at += way * (go / far);
                if step.ground && let Some(y) = ground(self.at) {
                    // Over the lie of the land, no faster than legs go up it.
                    self.at.y += (y - self.at.y).clamp(-go, go);
                }
            }
        }
    }

    pub(super) fn draw(&self, style: Style, out: &mut Vec<Prop>) {
        let solid = self.fades.map_or(1., |t| (t / 0.5).clamp(0., 1.));
        let going = !self.path.is_empty();
        let mut body = Mat4::from_rotation_translation(Quat::from_rotation_y(self.yaw), self.at);
        if self.falls() { body *= Mat4::from_rotation_x(self.age * 3.) * Mat4::from_translation(Vec3::Y * -4.); }
        let step = if going { (self.stride * 0.62).sin() * 0.75 } else { 0. };
        // He bobs a little with every step, and bends to his work.
        if going { body *= Mat4::from_translation(Vec3::Y * (0.22 * (self.stride * 1.24).cos())); }
        let bend = if !going && self.busy && noise(self.who, 3) < 0.4 { -0.28 } else if self.doing == Doing::Flees { -0.2 } else { 0. };
        let trunk = body * Mat4::from_translation(Vec3::Y * 3.9) * Mat4::from_rotation_z(bend) * Mat4::from_translation(Vec3::Y * -3.9);
        let near = if self.falls() { 2.6 } else if self.carries && going { 2.5 } else if going { -step * 1.1 } else if self.busy { 1.5 + 0.7 * (self.swing * 9.).sin() } else { 0.1 };
        let off = if self.falls() { 2.6 } else if self.carries && going { 2.7 } else if going { step * 1.1 } else if self.busy { 0.9 } else { 0. };
        let base = style as usize * STYLE;
        let mut put = |part: usize, at: Mat4| out.push(Prop { model: MODEL, part: base + part, at, solid });
        let joint = |from: Mat4, at: Vec3, bend: f32| from * Mat4::from_rotation_translation(Quat::from_rotation_z(bend), at);
        put(BODY, trunk);
        put(LEG, joint(body, Vec3::new(0., 4.1, 0.55), step));
        put(LEG, joint(body, Vec3::new(0., 4.1, -0.55), -step));
        put(ARM, joint(trunk, Vec3::new(0., 6.6, 1.45), near));
        put(ARM, joint(trunk, Vec3::new(0., 6.6, -1.45), off));
        if self.carries && going { put(PLANK, trunk); }
    }
}

impl Site {
    pub(super) fn hatch(&self) -> Option<Vec3> {
        let ring = &self.lay.as_ref()?.ring;
        let p = ring.panels.get(ring.gate)?;
        let mid = p.a.lerp(p.b, 0.5);
        Some(mid + (self.plot.at - mid).with_y(0.).normalize_or_zero() * 2.6 - Vec3::Y * 0.1)
    }

    /// Along the inside of the fence, the shorter way round.
    fn around(&self, from: Vec3, to: Vec3, path: &mut VecDeque<Step>) {
        let Some(lay) = &self.lay else { return };
        let e = lay.ring.edge.map(|e| e - 0.55 * LANE);
        let [px, nx, pz, nz] = e;
        let corners = [Vec2::new(px, pz), Vec2::new(px, -nz), Vec2::new(-nx, -nz), Vec2::new(-nx, pz)];
        // Onto the lane by the nearest side: which one, and how far along it.
        let onto = |p: Vec3| {
            let p = self.local(p);
            let gaps = [px - p.x, nz + p.y, nx + p.x, pz - p.y];
            let k = (0..4).min_by(|&a, &b| gaps[a].total_cmp(&gaps[b])).unwrap_or(0);
            let q = Vec2::new(p.x.clamp(-nx, px), p.y.clamp(-nz, pz));
            (k, match k { 0 => q.with_x(px), 1 => q.with_y(-nz), 2 => q.with_x(-nx), _ => q.with_y(pz) })
        };
        let ((a, start), (b, end)) = (onto(from), onto(to));
        let trip = |forward: bool| {
            let mut points = vec![start];
            let mut k = a;
            // Side k runs from corner k to the next one.
            while k != b {
                points.push(corners[if forward { (k + 1) % 4 } else { k }]);
                k = if forward { (k + 1) % 4 } else { (k + 3) % 4 };
            }
            points.push(end);
            let long: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
            (long, points)
        };
        let (one, other) = (trip(true), trip(false));
        for p in if one.0 <= other.0 { one.1 } else { other.1 } { path.push_back(Step { to: self.world(p), ground: true }); }
    }

    /// Where to look for the machine that takes them home.
    fn home(&self) -> Option<Vec3> {
        self.near.iter().filter(|n| n.builder && n.plot.gap(self.plot.at) < self.plot.half.length() + 90.)
            .min_by(|a, b| a.plot.gap(self.plot.at).total_cmp(&b.plot.gap(self.plot.at))).map(|n| n.plot.at)
    }

    /// Send out whoever is due, and move everybody on.
    pub(super) fn lead(&mut self, dt: f32, ground: Ground) {
        let mut men = std::mem::take(&mut self.men);
        let hands = self.look.hands;
        let Some(lay) = &self.lay else { return };
        let gate = lay.ring.panels.get(lay.ring.gate).map(|p| p.a.lerp(p.b, 0.5)).unwrap_or(self.plot.at);
        let open: Vec<usize> = (0..lay.sides.len()).filter(|&i| lay.sides[i].open).collect();
        let most = match self.style { Style::Timber => 5., _ => 3. } + self.plot.half.element_sum() / 26.;
        let hidden = self.style == Style::Timber;
        if hands == Hands::Working && !open.is_empty() && self.life.done < 0.7 {
            // One after the other. Loaded in the middle, they are all there.
            let midway = self.sent == 0 && self.life.stage == Stage::Building && self.life.worked > 30.;
            let since = if self.life.stage == Stage::Selling { self.life.since } else { self.life.worked };
            while (self.sent as f32) < most.min(9.) && (midway || since > 0.25 + 0.32 * self.sent as f32) {
                let who = self.seed ^ self.sent.wrapping_mul(0x51ED_270B);
                self.sent += 1;
                let side = open[(noise(who, 40) * open.len() as f32) as usize % open.len()];
                let from = if hidden { self.hatch().unwrap_or(gate) - Vec3::Y * DEEP } else {
                    self.door.unwrap_or(gate + (gate - self.plot.at).with_y(0.).normalize_or(Vec3::X) * 26.)
                };
                let mut man = Man {
                    who, at: from, yaw: 0., path: VecDeque::new(), side, deck: 0, high: 0, doing: Doing::Works, task: 0., turn: 0,
                    stride: 0., swing: 0., carries: noise(who, 2) < 0.4, busy: false, age: 0., fades: None,
                };
                if hidden { man.path.push_back(Step { to: from + Vec3::Y * DEEP, ground: false }); }
                else { man.at.y = ground(from).unwrap_or(from.y); }
                let stairs = lay.sides[side].spot(STAIRS[0], 0, STAIRS_OUT);
                man.path.push_back(Step { to: gate, ground: true });
                self.around(gate, stairs, &mut man.path);
                man.path.push_back(Step { to: stairs, ground: false });
                if midway { man.at = stairs; man.path.clear(); man.carries = false; man.age = 20.; }
                men.push(man);
            }
        }
        for man in &mut men {
            man.age += dt;
            man.busy = self.life.busy();
            if let Some(t) = &mut man.fades { *t -= dt; }
            let side = &lay.sides[man.side];
            if hands == Hands::Fleeing && !matches!(man.doing, Doing::Flees | Doing::Falls(_)) {
                let out = (man.at - self.plot.at).with_y(0.).normalize_or(Vec3::X);
                man.path.clear();
                man.age = 0.;
                if man.at.y > ground(man.at).unwrap_or(self.plot.at.y) + 3. {
                    man.doing = Doing::Falls(out * (9. + 8. * man.r(5)) + Vec3::Y * 10.);
                } else {
                    man.doing = Doing::Flees;
                    man.high = 0;
                    man.path.push_back(Step { to: man.at + out * 110., ground: true });
                }
            }
            if let Doing::Falls(v) = &mut man.doing {
                v.y -= GRAVITY * dt;
                man.at += *v * dt;
                let floor = ground(man.at).unwrap_or(self.plot.at.y) + 1.2;
                if man.at.y < floor { (man.at.y, *v) = (floor, Vec3::ZERO); man.fades.get_or_insert(1.4); }
                continue;
            }
            if man.doing == Doing::Flees && man.age > 1.9 { man.fades.get_or_insert(0.5); }
            if hands == Hands::Leaving && man.doing == Doing::Works {
                // Finish the step under way, never turn in mid-stair.
                let keep = if man.high > 0 { man.path.len() } else { man.path.len().min(1) };
                man.path.truncate(keep);
                man.doing = Doing::Leaves;
                man.carries = false;
                if man.deck > 0 { man.climb(side, 0); }
                let from = man.path.back().map_or(man.at, |s| s.to);
                self.around(from, gate, &mut man.path);
                man.path.push_back(Step { to: gate, ground: true });
                if hidden && let Some(hatch) = self.hatch() {
                    man.path.push_back(Step { to: hatch, ground: false });
                    man.path.push_back(Step { to: hatch - Vec3::Y * DEEP, ground: false });
                }
            }
            if !man.path.is_empty() {
                man.walk(dt, ground);
                if man.path.is_empty() { (man.high, man.task) = (man.deck, 0.8 + 2.4 * man.r(6)); }
                // On the last stretch he makes for the machine wherever it is.
                continue;
            }
            match man.doing {
                Doing::Leaves => {
                    if hidden { man.fades = Some(0.); continue; }
                    if man.fades.is_some() { continue; }
                    match self.home() {
                        Some(hull) if man.at.xz().distance(hull.xz()) > 5. && man.age < 90. => {
                            let way = (hull - man.at).with_y(0.);
                            man.path.push_back(Step { to: man.at + way.clamp_length_max(5.), ground: true });
                        }
                        Some(_) => man.fades = Some(0.),
                        // Nobody waits for him. He walks off.
                        None => {
                            let out = (man.at - self.plot.at).with_y(0.).normalize_or(Vec3::X);
                            man.path.push_back(Step { to: man.at + out * 45., ground: true });
                            man.fades = Some(1.4);
                        }
                    }
                }
                Doing::Works => {
                    // Everything rests when the builder does.
                    if !man.busy { continue; }
                    man.swing += dt;
                    man.task -= dt;
                    man.yaw += ((side.turn.to_euler(glam::EulerRot::YXZ).0 + FRAC_PI_2 - man.yaw + PI).rem_euclid(TAU) - PI) * (1. - (-dt * 9.).exp());
                    if man.task > 0. { continue; }
                    man.turn += 1;
                    man.carries = false;
                    let top = side.level.floor() as usize;
                    let goal = match man.r(7) {
                        _ if top == 0 => 0,
                        _ if man.deck == 0 => 1 + (man.r(8) * top as f32) as usize % top,
                        r if r < 0.30 && man.deck < top => man.deck + 1,
                        r if r > 0.86 => man.deck - 1,
                        _ => man.deck,
                    }.min(top);
                    if goal != man.deck { man.climb(side, goal); }
                    // Never far, and never into the stairs.
                    let here = side.turn.conjugate() * (man.path.back().map_or(man.at, |s| s.to) - side.foot) / side.stretch;
                    let reach = if goal == 0 { 9. } else { 26. };
                    let x = (here.x + (man.r(9) - 0.5) * 2. * reach).clamp(2., side.long() - 2.);
                    let z = if goal == 0 { STAIRS_OUT + 1.2 } else { WALKWAY };
                    man.path.push_back(Step { to: side.spot(x, goal, z), ground: goal == 0 });
                }
                _ => {}
            }
        }
        men.retain(|m| m.fades.is_none_or(|t| t > 0.));
        self.men = men;
    }
}
