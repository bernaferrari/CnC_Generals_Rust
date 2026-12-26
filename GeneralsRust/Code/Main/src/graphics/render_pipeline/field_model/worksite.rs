//! Everything around a building that goes up: scaffolding that stands until
//! the work is done, the people on it, and drones that bring in loads. Each
//! faction builds its own way. The scaffolding follows the progress of the
//! building; people and drones run on a clock that stops with the builder.
//! Y up, X along the wall, Z away from it, one unit is one world unit.
use super::crane::{self, Plot, Stand, bar, block, ease, quad};
use super::{W3DMesh, W3DVertex};
use crate::game_logic::gunnery::noise;
use glam::{Mat4, Quat, Vec3};
use std::f32::consts::{PI, TAU};

pub(in crate::graphics::render_pipeline) const MODEL: &str = "@worksite";
const BAY: f32 = 12.;
const STOREY: f32 = 11.;
const DEPTH: f32 = 5.;
/// Air between the wall and the scaffolding.
const OFF: f32 = 2.5;

const BODY: usize = 0;
const LEG: usize = 1;
const ARM: usize = 2;
const DRONE: usize = 3;
const ROTOR: usize = 4;
/// Scaffolding runs follow, `bays * 8 + storeys`, in two patterns.
const RUNS: usize = 128;
const STYLE: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::graphics::render_pipeline) enum Style { Steel, Bamboo, Timber }

impl Style {
    pub(in crate::graphics::render_pipeline) fn of(template: &str) -> Self {
        if template.contains("China") { Self::Bamboo } else if template.contains("GLA") { Self::Timber } else { Self::Steel }
    }
}

const TUBE: usize = 0;
const DECK: usize = 1;
const CLOTH: usize = 2;
const SECOND: usize = 3;
const VEST: usize = 4;
const TROUSERS: usize = 5;
const SKIN: usize = 6;
const HAT: usize = 7;
const WORN: usize = 8;
const BARE: usize = 9;
const PALETTE: [[[u8; 4]; 10]; 3] = [
    [[150, 160, 168, 255], [142, 116, 80, 255], [230, 104, 30, 255], [236, 190, 48, 255],
     [240, 116, 34, 255], [52, 66, 92, 255], [198, 150, 118, 255], [240, 240, 236, 255], [112, 92, 66, 255], [168, 142, 102, 255]],
    [[190, 150, 82, 255], [150, 116, 66, 255], [62, 122, 74, 255], [86, 142, 88, 255],
     [60, 92, 140, 255], [54, 62, 74, 255], [206, 160, 124, 255], [238, 188, 40, 255], [118, 92, 52, 255], [172, 136, 82, 255]],
    [[118, 86, 54, 255], [138, 106, 70, 255], [58, 96, 136, 255], [170, 108, 58, 255],
     [142, 122, 92, 255], [96, 84, 66, 255], [150, 106, 76, 255], [206, 194, 168, 255], [104, 80, 52, 255], [156, 124, 82, 255]],
];

fn run(m: &mut W3DMesh, style: usize, bays: usize, storeys: usize, pattern: u32) {
    let v = Vec3::new;
    let left = -0.5 * BAY * bays as f32;
    let top = STOREY * storeys as f32;
    let thick = [0.26, 0.36, 0.42][style];
    // Hand-cut poles are never quite straight, and stick out at the top.
    let crook = |k: usize, lane: u32| if style == 0 { 0. } else { (noise(k as u32 ^ pattern << 8, lane) - 0.5) * 1.1 };
    for i in 0..=bays {
        let x = left + BAY * i as f32;
        for (z, lane) in [(0., 1), (DEPTH, 2)] {
            bar(m, v(x, -3., z), v(x + crook(i, lane), top + 1.2 + crook(i, lane + 4).abs() * 3., z), thick, TUBE);
        }
        for s in 1..=storeys { bar(m, v(x, STOREY * s as f32 - 0.5, -0.6), v(x, STOREY * s as f32 - 0.5, DEPTH + 0.6), thick * 0.8, TUBE); }
    }
    for s in 1..=storeys {
        let y = STOREY * s as f32;
        for i in 0..bays {
            // Loose planks, no two bays laid alike.
            for lane in 0..3usize {
                let r = |k: u32| noise((i * 31 + s * 7 + lane * 3) as u32 ^ pattern << 6, 60 + k);
                if lane == 1 && r(0) < 0.12 { continue; }
                let (x, z) = (left + BAY * i as f32 + (r(1) - 0.5) * 1.2, 0.45 + 1.42 * lane as f32);
                let paint = if r(2) < 0.35 { WORN } else if r(2) > 0.75 { BARE } else { DECK };
                block(m, v(x - 0.2, y - 0.35 + 0.12 * r(3), z), v(x + BAY + 0.2, y + 0.12 * r(3), z + 1.2), paint);
            }
        }
        for (z, up) in [(0., -0.6), (DEPTH, -0.6), (DEPTH, 3.2), (DEPTH, 5.6)] {
            if up > 0. && s == storeys && style != 0 && up > 5. { continue; }
            bar(m, v(left, y - STOREY + up + if up < 0. { STOREY } else { 0. }, z), v(-left, y - STOREY + up + if up < 0. { STOREY } else { 0. }, z), thick * 0.75, TUBE);
        }
        for i in 0..bays {
            let (a, b) = (left + BAY * i as f32, left + BAY * (i + 1) as f32);
            let r = |lane| noise((i * 31 + s * 7) as u32 ^ pattern << 6, lane);
            if (i + s) % 2 == 0 { bar(m, v(a, y - STOREY, DEPTH), v(b, y, DEPTH), thick * 0.7, TUBE); }
            if r(3) < [0.34, 0.40, 0.36][style] {
                // Netting and tarpaulins, sagging between their ties.
                let paint = if r(4) < 0.6 { CLOTH } else { SECOND };
                let (low, high) = if style == 0 { (y - STOREY + 0.4, y - STOREY + 3.2) } else { (y - STOREY * (0.55 + 0.45 * r(5)), y - 0.4) };
                let z = DEPTH + 0.35;
                let sag = if style == 0 { 0.1 } else { 0.9 };
                let rows = [(low, 0.), ((low + high) * 0.5, sag), (high, 0.)];
                for pair in rows.windows(2) {
                    let c = [v(a, pair[0].0, z + pair[0].1), v(b, pair[0].0, z + pair[0].1), v(b, pair[1].0, z + pair[1].1), v(a, pair[1].0, z + pair[1].1)];
                    quad(m, c, paint);
                    quad(m, [c[3], c[2], c[1], c[0]], paint);
                }
            }
        }
    }
}

pub(in crate::graphics::render_pipeline) fn build(index: usize) -> (W3DMesh, Vec<u8>) {
    let (style, part) = ((index / STYLE).min(2), index % STYLE);
    let mut mesh = W3DMesh::new(format!("WORKSITE{index}"));
    mesh.vertices_in_render_space = true;
    let m = &mut mesh;
    let v = Vec3::new;
    match part {
        BODY => {
            block(m, v(-0.7, 3.9, -1.15), v(0.7, 7., 1.15), VEST);
            block(m, v(-0.76, 5.2, -1.2), v(0.76, 5.6, 1.2), if style == 2 { DECK } else { HAT });
            block(m, v(-0.55, 7.1, -0.55), v(0.55, 8.4, 0.55), SKIN);
            block(m, v(-0.75, 8.1, -0.75), v(0.75, 8.9, 0.75), HAT);
            if style != 2 { block(m, v(0.7, 8.1, -0.7), v(1.2, 8.25, 0.7), HAT); }
            bar(m, v(0., 6.6, -1.45), v(0.5, 4., -1.55), 0.36, VEST);
        }
        LEG => {
            bar(m, v(0., 0., 0.), v(0., -3.6, 0.), 0.48, TROUSERS);
            block(m, v(-0.5, -4.1, -0.48), v(0.95, -3.5, 0.48), TROUSERS);
        }
        ARM => {
            bar(m, v(0., 0.2, 0.), v(0., -2.7, 0.), 0.36, VEST);
            bar(m, v(-0.2, -2.6, 0.), v(1.9, -2.6, 0.), 0.14, DECK);
            block(m, v(1.6, -3.2, -0.3), v(2.2, -2., 0.3), TUBE);
        }
        DRONE => {
            block(m, v(-2.2, -0.7, -1.3), v(2.2, 0.7, 1.3), HAT);
            block(m, v(1.2, -1.2, -0.5), v(2.4, -0.4, 0.5), TROUSERS);
            for (x, z) in [(-4.6, -4.6), (4.6, -4.6), (4.6, 4.6), (-4.6, 4.6)] {
                bar(m, v(x * 0.2, 0., z * 0.2), v(x, 0.5, z), 0.28, TUBE);
                block(m, v(x - 0.5, 0.2, z - 0.5), v(x + 0.5, 1.1, z + 0.5), CLOTH);
                bar(m, v(x * 0.45, -0.4, z * 0.45), v(x * 0.5, -2.4, z * 0.5), 0.14, TUBE);
            }
        }
        ROTOR => for turn in 0..2 {
            let arm = Quat::from_rotation_y(turn as f32 * PI * 0.5) * Vec3::X * 3.4;
            bar(m, -arm, arm, 0.16, TROUSERS);
        },
        _ => {
            let k = part - RUNS;
            run(m, style, k % RUNS / 8, k % 8, (k / RUNS) as u32);
        }
    }
    // The builders below lay colours out for a palette of eight.
    for v in &mut mesh.vertices { v.uv[0] *= 8. / PALETTE[style].len() as f32; }
    (mesh, PALETTE[style].concat())
}

/// The buildings that stand on a site, traced from its model: a barracks is
/// three huts, not one lot. Yards, fences and poles are none of them.
pub(in crate::graphics::render_pipeline) fn trace<'a>(site: &Plot, meshes: impl Iterator<Item = (&'a W3DMesh, Mat4)>) -> Vec<Plot> {
    const CELL: f32 = 3.;
    // Above the yard walls.
    let floor = (site.height * 0.35).max(8.);
    let wide = ((site.half.max_element() * 1.3 / CELL).ceil() as i32).clamp(1, 80);
    let side = 2 * wide + 1;
    let mut tops = vec![0f32; (side * side) as usize];
    let back = Mat4::from_rotation_translation(Quat::from_rotation_y(site.yaw), site.at).inverse();
    for (mesh, place) in meshes {
        let place = back * place;
        let at = |i: u32| mesh.vertices.get(i as usize).map(|v| place.transform_point3(v.position.into()));
        for t in mesh.indices.chunks_exact(3) {
            let (Some(a), Some(b), Some(c)) = (at(t[0]), at(t[1]), at(t[2])) else { continue };
            if a.y.max(b.y).max(c.y) < floor { continue; }
            let steps = ((a.distance(b).max(b.distance(c)).max(c.distance(a)) / 2.).ceil() as i32).clamp(1, 120);
            for i in 0..=steps {
                for j in 0..=steps - i {
                    let p = a + (b - a) * (i as f32 / steps as f32) + (c - a) * (j as f32 / steps as f32);
                    let (x, z) = ((p.x / CELL).round() as i32, (p.z / CELL).round() as i32);
                    if p.y > floor && x.abs() <= wide && z.abs() <= wide {
                        let top = &mut tops[((z + wide) * side + x + wide) as usize];
                        *top = top.max(p.y);
                    }
                }
            }
        }
    }
    let mut blocks = Vec::new();
    for start in 0..tops.len() {
        if tops[start] == 0. { continue; }
        let mut heights = vec![std::mem::take(&mut tops[start])];
        let mut open = vec![(start as i32 % side, start as i32 / side)];
        let (mut low, mut high) = (glam::IVec2::from(open[0]), glam::IVec2::from(open[0]));
        while let Some((x, z)) = open.pop() {
            (low, high) = (low.min((x, z).into()), high.max((x, z).into()));
            for (x, z) in (-1..=1).flat_map(|i| (-1..=1).map(move |j| (x + i, z + j))) {
                if !(0..side).contains(&x) || !(0..side).contains(&z) { continue; }
                let top = std::mem::take(&mut tops[(z * side + x) as usize]);
                if top > 0. { heights.push(top); open.push((x, z)); }
            }
        }
        let half = (high - low).as_vec2() * 0.5 * CELL;
        if half.min_element() < 5. { continue; }
        // The roof, not the chimney.
        heights.sort_by(f32::total_cmp);
        let mid = ((low + high).as_vec2() * 0.5 - wide as f32) * CELL;
        blocks.push(Plot {
            at: site.at + Quat::from_rotation_y(site.yaw) * Vec3::new(mid.x, 0., mid.y),
            yaw: site.yaw, half, height: heights[heights.len() * 3 / 4],
        });
    }
    blocks
}

/// One mesh to draw: which model, which part of it, where and how solid.
pub(in crate::graphics::render_pipeline) struct Prop {
    pub model: &'static str,
    pub part: usize,
    pub at: Mat4,
    pub solid: f32,
}

/// What a building site remembers from one frame to the next.
#[derive(Default)]
pub(in crate::graphics::render_pipeline) struct Crew {
    pub spot: Option<Option<Stand>>,
    pub blocks: Option<Vec<Plot>>,
    done: f32,
    grew: f64,
    seen: f64,
    clock: f32,
}

impl Crew {
    /// Time goes on only while the building grows.
    pub(in crate::graphics::render_pipeline) fn work(&mut self, done: f32, tick: f64) {
        if self.seen == 0. { self.seen = tick; }
        if done > self.done { self.grew = tick; }
        self.done = done;
        if tick - self.grew < 12. {
            self.clock += ((tick - self.seen) / 30.).clamp(0., 0.2) as f32;
        }
        self.seen = tick;
    }

    pub(in crate::graphics::render_pipeline) fn props(
        &self, site: &Plot, style: Style, seed: u32, others: &[Plot], ground: impl Fn(Vec3) -> Option<f32>,
    ) -> Vec<Prop> {
        let mut props = Vec::new();
        self.scaffold(site, style, seed, others, &ground, &mut props);
        let stand = self.spot.flatten();
        let big = site.half.length() > 24.;
        if style == Style::Steel && big && (stand.is_none() || noise(seed, 31) < 0.4) {
            self.drones(site, seed, &mut props);
        } else if style != Style::Timber && let Some(stand) = stand {
            let (parts, solid) = crane::pose(site, &stand, self.done, seed);
            props.extend(parts.into_iter().map(|(part, at)| Prop { model: crane::MODEL, part, at, solid }));
        }
        props
    }

    fn scaffold(
        &self, site: &Plot, style: Style, seed: u32, others: &[Plot], ground: &impl Fn(Vec3) -> Option<f32>, props: &mut Vec<Prop>,
    ) {
        let Some(blocks) = &self.blocks else { return };
        let base = style as usize * STYLE;
        let people = match style { Style::Timber => 6., _ => 3. } + site.half.element_sum() / 22.;
        let mut sides = Vec::new();
        for (index, side) in (0..blocks.len()).flat_map(|b| (0..4).map(move |s| (b, s))) {
            let site = &blocks[index];
            let spin = Quat::from_rotation_y(site.yaw);
            let storeys = (site.height * 0.9 / STOREY).ceil().clamp(1., 6.);
            let next_door = || others.iter().chain(blocks[..index].iter().chain(&blocks[index + 1..]));
            let (near, wide) = if side % 2 == 0 { (site.half.y, site.half.x + OFF + DEPTH) } else { (site.half.x, site.half.y + OFF) };
            // Side 0 looks along +Z, the next ones follow round the building.
            let turn = spin * Quat::from_rotation_y(side as f32 * PI * 0.5);
            let foot = site.at + turn * Vec3::Z * (near + OFF);
            // No room next to a neighbour, and none on a slope.
            let mut low = f32::INFINITY;
            let fits = [-1., -0.5, 0., 0.5, 1.].iter().all(|t| {
                let p = foot + turn * Vec3::new(t * wide, 0., DEPTH);
                let Some(y) = ground(p) else { return false };
                low = low.min(y);
                (y - site.at.y).abs() < 4. && next_door().all(|o| o.gap(p) > 1.)
            });
            if !fits { continue; }
            let late = 0.02 * ((side + (noise(seed ^ index as u32, 32) * 4.) as usize) % 4) as f32;
            // Up before the walls are, down once they are painted.
            let level = storeys * (ease(0., 0.11, self.done - late) * (1. - ease(0.90 + late * 0.3, 0.985, self.done)));
            let foot = foot.with_y(low);
            let bays = (2. * wide / BAY).round().clamp(1., 14.);
            let stretch = Vec3::new(2. * wide / (bays * BAY), 1., 1.);
            let pattern = ((seed >> 3) as usize + side) % 2;
            let part = |n: usize| base + RUNS + pattern * RUNS + bays as usize * 8 + n;
            let (whole, rest) = (level.floor(), level.fract());
            let place = |y: f32| Mat4::from_scale_rotation_translation(stretch, turn, foot + Vec3::Y * y);
            if whole >= 1. { props.push(Prop { model: MODEL, part: part(whole as usize), at: place(0.), solid: 1. }); }
            if rest > 0.02 {
                props.push(Prop { model: MODEL, part: part(1), at: place(whole * STOREY + 9. * (1. - rest).powi(2)), solid: (rest * 1.6).min(1.) });
            }
            if whole >= 1. || self.done < 0.1 { sides.push((foot, turn, wide - 3., whole as usize)); }
        }
        if sides.is_empty() { return; }
        for i in 0..people as u32 {
            let who = seed ^ i.wrapping_mul(0x51ED_270B);
            let (foot, turn, wide, decks) = sides[(noise(who, 40) * sides.len() as f32) as usize % sides.len()];
            let deck = (noise(who, 41) * (decks as f32 + 1.)) as usize;
            worker(who, self.clock, wide, base, foot + Vec3::Y * (deck as f32 * STOREY), turn, props);
        }
    }

    fn drones(&self, site: &Plot, seed: u32, props: &mut Vec<Prop>) {
        let base = Style::Steel as usize * STYLE;
        let spin = Quat::from_rotation_y(site.yaw);
        for i in 0..if site.half.length() > 60. { 3 } else { 2 } {
            let who = seed ^ (i as u32).wrapping_mul(0x9E37_79B1);
            let clock = self.clock / 6.5 + 0.37 * i as f32;
            let (turn, u) = (clock as u32, clock.fract());
            let r = |lane| noise(who ^ turn.wrapping_mul(0x9E37), lane);
            let goal = site.at + spin * Vec3::new((r(1) - 0.5) * 1.3 * site.half.x, 0., (r(2) - 0.5) * 1.3 * site.half.y);
            let out = Quat::from_rotation_y(TAU * r(3)) * Vec3::X;
            let over = goal.with_y(site.at.y + site.height + 26. + 9. * i as f32);
            // Swoop in with a load, let it down, and climb away without it.
            let (come, go) = (ease(0., 0.34, u), ease(0.62, 1., u));
            let far = out * 170. + Vec3::Y * 60.;
            let onward = Quat::from_rotation_y(2.2 + 1.6 * r(4)) * out * 170. + Vec3::Y * 80.;
            let bob = Vec3::new((self.clock * 1.7 + i as f32).sin(), (self.clock * 2.3).sin(), (self.clock * 1.3).cos()) * 0.7;
            let at = over + far * (1. - come) + onward * go + bob;
            let solid = ease(0., 0.1, u) * (1. - ease(0.9, 1., u)) * ease(0.1, 0.16, self.done) * (1. - ease(0.86, 0.92, self.done));
            if solid < 0.03 { continue; }
            // Lean into the way it speeds up.
            let push = (come * (1. - come) * if u < 0.17 { -1. } else { 1. }) * far.normalize() + go * (1. - go) * onward.normalize();
            let lean = Quat::from_rotation_arc(Vec3::Y, (Vec3::Y + push.with_y(0.) * 1.5).normalize());
            let turned = lean * Quat::from_rotation_y(TAU * r(5));
            let mut put = |model, part, at| props.push(Prop { model, part, at, solid });
            put(MODEL, base + DRONE, Mat4::from_rotation_translation(turned, at));
            for (k, (x, z)) in [(-4.6, -4.6), (4.6, -4.6), (4.6, 4.6), (-4.6, 4.6)].into_iter().enumerate() {
                let blade = turned * Quat::from_rotation_y(self.clock * 41. * if k % 2 == 0 { 1. } else { -1. });
                put(MODEL, base + ROTOR, Mat4::from_rotation_translation(blade, at + turned * Vec3::new(x, 1.3, z)));
            }
            let work = site.at.y + site.height * self.done + 6.;
            let drop = ease(0.34, 0.54, u) * (1. - ease(0.56, 0.66, u));
            let hook = at.with_y(at.y - 7. - (at.y - 7. - work).max(0.) * drop) - push * 5.;
            crane::sling(at, hook, turned, if u < 0.55 { Some(turn) } else { None }, |part, at| put(crane::MODEL, part, at));
        }
    }
}

/// Walk a stretch, hammer for a while, walk on.
fn worker(who: u32, clock: f32, wide: f32, base: usize, foot: Vec3, wall: Quat, props: &mut Vec<Prop>) {
    let clock = clock / 5.5 + noise(who, 50);
    let (turn, u) = (clock as u32, clock.fract());
    let stop = |k: u32| {
        // Never further than legs carry in half a turn.
        let mut x = (noise(who, 51) - 0.5) * 2. * wide;
        for lane in 0..2 { x += (noise(who ^ k.wrapping_mul(0x2F0B), 52 + lane) - 0.5) * 16.; }
        x.clamp(-wide, wide)
    };
    let (a, b) = (stop(turn), stop(turn + 1));
    let walk = (u / ((b - a).abs() / 55.).clamp(0.05, 0.6)).min(1.);
    let going = walk < 1.;
    let x = a + (b - a) * walk;
    let facing = if going { if b > a { 0. } else { PI } } else { PI * 0.5 };
    let body = Mat4::from_rotation_translation(wall * Quat::from_rotation_y(facing), foot + wall * Vec3::new(x, 0., DEPTH * 0.5));
    let step = if going { (x * 0.75).sin() * 0.6 } else { 0. };
    let swing = if going { -step } else { 1.5 + 0.7 * (clock * 5.5 * 9.).sin() };
    let joint = |at: Vec3, bend: f32| body * Mat4::from_rotation_translation(Quat::from_rotation_z(bend), at);
    for (part, at) in [
        (BODY, body),
        (LEG, joint(Vec3::new(0., 4.1, 0.55), step)),
        (LEG, joint(Vec3::new(0., 4.1, -0.55), -step)),
        (ARM, joint(Vec3::new(0., 6.6, 1.45), swing)),
    ] {
        props.push(Prop { model: MODEL, part: base + part, at, solid: 1. });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    const SITE: Plot = Plot { at: Vec3::ZERO, yaw: 0.4, half: Vec2::new(36., 28.), height: 30. };

    fn at(done: f32, others: &[Plot]) -> Vec<Prop> {
        let crew = Crew { done, clock: 3., blocks: Some(vec![SITE]), ..Default::default() };
        crew.props(&SITE, Style::Bamboo, 7, others, |_| Some(0.))
    }

    #[test]
    fn scaffolding_stands_through_the_work_and_is_gone_at_the_end() {
        let runs = |props: Vec<Prop>| props.iter().filter(|p| p.part % STYLE >= RUNS).count();
        assert_eq!(runs(at(0., &[])), 0);
        for done in [0.2, 0.5, 0.88] { assert_eq!(runs(at(done, &[])), 4); }
        assert_eq!(runs(at(0.99, &[])), 0);
        let wall = Plot { at: Quat::from_rotation_y(0.4) * Vec3::Z * 62., ..SITE };
        assert_eq!(runs(at(0.5, &[wall])), 3);
    }

    #[test]
    fn every_mesh_fits_its_index_buffer() {
        for style in 0..3 {
            for part in [BODY, LEG, ARM, DRONE, ROTOR, RUNS + 8 * 14 + 6, 2 * RUNS + 9] {
                let (mesh, pixels) = build(style * STYLE + part);
                assert!(!mesh.indices.is_empty() && mesh.vertices.len() < 65_000 && pixels.len() == 40);
            }
        }
    }
}
