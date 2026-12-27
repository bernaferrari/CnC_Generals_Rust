//! What a building site is made of: fence, scaffolding, stairs, people and
//! drones. Each faction builds its own way. `site` puts it all in place.
//! Y up, X along the wall, Z away from it, one unit is one world unit.
use super::crane::{Plot, bar, block, quad};
use super::W3DMesh;
use crate::game_logic::gunnery::noise;
use glam::{Mat4, Quat, Vec3};
use std::f32::consts::PI;

pub(in crate::graphics::render_pipeline) const MODEL: &str = "@worksite";
pub(super) const BAY: f32 = 12.;
pub(super) const STOREY: f32 = 11.;
pub(super) const DEPTH: f32 = 5.;
/// Most bays of one run.
pub(super) const LONGEST: usize = 14;
/// Both ends of a flight of stairs along the first bay, and how far out it is.
pub(super) const STAIRS: [f32; 2] = [1.6, 10.4];
pub(super) const STAIRS_OUT: f32 = DEPTH + 1.7;
/// One panel of the fence.
pub(super) const PANEL_LONG: f32 = 10.;
pub(super) const PANEL_HIGH: f32 = 6.6;

pub(super) const BODY: usize = 0;
pub(super) const LEG: usize = 1;
pub(super) const ARM: usize = 2;
pub(super) const DRONE: usize = 3;
pub(super) const ROTOR: usize = 4;
pub(super) const PLANK: usize = 5;
pub(super) const HATCH: usize = 6;
pub(super) const PANEL: usize = 8;
pub(super) const PANELS: usize = 4;
/// Two flights, there and back.
pub(super) const STAIR: usize = 16;
/// Poles of one storey, by the number of bays.
pub(super) const FRAME: usize = 32;
/// The planks laid on it from the first bay on, `16 * pattern + bays`, and
/// every bay of them alone.
pub(super) const DECKS: usize = 64;
pub(super) const LAID: usize = 128;
pub(super) const PATTERNS: usize = 4;
pub(super) const STYLE: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::graphics::render_pipeline) enum Style { Steel, Bamboo, Timber }

impl Style {
    pub(in crate::graphics::render_pipeline) fn of(template: &str) -> Self {
        if template.contains("China") { Self::Bamboo } else if template.contains("GLA") { Self::Timber } else { Self::Steel }
    }
}

const TUBE: usize = 0;
const WOOD: usize = 1;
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

const THICK: [f32; 3] = [0.26, 0.36, 0.42];

fn frame(m: &mut W3DMesh, style: usize, bays: usize) {
    let v = Vec3::new;
    let thick = THICK[style];
    // Hand-cut poles are never quite straight, and stick out at the top.
    let crook = |k: usize, lane: u32| if style == 0 { 0. } else { (noise(k as u32, lane) - 0.5) * 0.9 };
    let long = BAY * bays as f32;
    for i in 0..=bays {
        let x = BAY * i as f32;
        for (z, lane) in [(0., 1), (DEPTH, 2)] {
            bar(m, v(x, -2.5, z), v(x + crook(i, lane), STOREY + 1.1 + crook(i, lane + 4).abs() * 2.5, z), thick, TUBE);
        }
        bar(m, v(x, STOREY - 0.5, -0.6), v(x, STOREY - 0.5, DEPTH + 0.6), thick * 0.8, TUBE);
        if i < bays && i % 2 == 1 { bar(m, v(x, 0., DEPTH), v(x + BAY, STOREY, DEPTH), thick * 0.7, TUBE); }
    }
    for z in [0., DEPTH] { bar(m, v(0., STOREY - 0.6, z), v(long, STOREY - 0.6, z), thick * 0.75, TUBE); }
}

/// Planks, rails and netting of one bay. Nobody lays two of them alike.
fn deck(m: &mut W3DMesh, style: usize, i: usize, pattern: u32) {
    let v = Vec3::new;
    let r = |lane: u32| noise((i * 31) as u32 ^ pattern << 6, lane);
    let (a, b, y) = (BAY * i as f32, BAY * (i + 1) as f32, STOREY);
    for lane in 0..3usize {
        let r = |k: u32| noise((i * 31 + lane * 3) as u32 ^ pattern << 6, 60 + k);
        let (x, z) = (a + (r(1) - 0.5) * 1.2, 0.45 + 1.42 * lane as f32);
        let paint = if r(2) < 0.35 { WORN } else if r(2) > 0.75 { BARE } else { WOOD };
        block(m, v(x - 0.2, y - 0.35 + 0.08 * r(3), z), v(x + BAY + 0.2, y + 0.08 * r(3), z + 1.2), paint);
    }
    // The stairs come up along the first bay.
    if i == 0 { return; }
    for up in [3.2, 5.6] { bar(m, v(a, y + up, DEPTH), v(b, y + up, DEPTH), THICK[style] * 0.7, TUBE); }
    for x in [a, b] { bar(m, v(x, y, DEPTH), v(x, y + 5.8, DEPTH), THICK[style] * 0.8, TUBE); }
    if r(3) < [0.40, 0.46, 0.42][style] {
        // Netting and tarpaulins, sagging between their ties.
        let paint = if r(4) < 0.6 { CLOTH } else { SECOND };
        let (low, high) = if style == 0 { (y + 0.4, y + 3.2) } else { (y - STOREY * (0.55 + 0.35 * r(5)), y - 0.4) };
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

fn stairs(m: &mut W3DMesh, style: usize, back: bool) {
    let v = Vec3::new;
    let [from, to] = if back { [STAIRS[1], STAIRS[0]] } else { STAIRS };
    let (near, far) = (DEPTH + 0.5, DEPTH + 2.9);
    let thick = THICK[style];
    for z in [near, far] { bar(m, v(from, 0., z), v(to, STOREY, z), thick * 0.8, WOOD); }
    let steps = 9;
    for i in 1..steps {
        let t = i as f32 / steps as f32;
        let (x, y) = (from + (to - from) * t, STOREY * t);
        block(m, v(x - 0.55, y - 0.12, near), v(x + 0.55, y + 0.1, far), if style == 0 { TUBE } else if i % 3 == 0 { BARE } else { WOOD });
    }
    bar(m, v(from, 3.4, far), v(to, STOREY + 3.4, far), thick * 0.6, if style == 0 { SECOND } else { TUBE });
    for t in [0.02, 0.5, 0.98] {
        let (x, y) = (from + (to - from) * t, STOREY * t);
        bar(m, v(x, y, far), v(x, y + 3.4, far), thick * 0.6, TUBE);
    }
    // The landing, and what it stands on.
    let (a, b) = (to.min(to + (to - from).signum() * 2.4), to.max(to + (to - from).signum() * 2.4));
    block(m, v(a - 0.2, STOREY - 0.3, DEPTH - 0.4), v(b + 0.2, STOREY + 0.04, far + 0.2), WOOD);
    for x in [a, b] { bar(m, v(x, -2.5, far), v(x, STOREY + 3.4, far), thick * 0.8, TUBE); }
}

/// One panel of the fence, from its post along X. The outside looks along +Z.
fn panel(m: &mut W3DMesh, style: usize, kind: u32) {
    let v = Vec3::new;
    let long = PANEL_LONG;
    let r = |lane: u32| noise(kind * 97 + style as u32 * 7, lane);
    match style {
        // Sheet steel in frames on concrete feet, with a stripe that shows
        // from afar.
        0 => {
            for x in [0.25, long - 0.25] { bar(m, v(x, -1.5, 0.), v(x, PANEL_HIGH, 0.), 0.2, TUBE); }
            for y in [0.5, PANEL_HIGH - 0.1] { bar(m, v(0.2, y, 0.), v(long - 0.2, y, 0.), 0.16, TUBE); }
            block(m, v(-0.5, -0.5, -1.), v(0.9, 0.55, 1.), WORN);
            block(m, v(0.4, 0.7, -0.07), v(long - 0.4, 4.5, 0.07), HAT);
            for i in 0..5 {
                let x = 0.4 + (long - 0.8) * i as f32 / 5.;
                block(m, v(x, 4.5, -0.07), v(x + (long - 0.8) / 5., PANEL_HIGH - 0.3, 0.07), if i % 2 == 0 { CLOTH } else { HAT });
            }
            if kind == 1 { block(m, v(3.4, 1.7, -0.16), v(6.6, 3.9, 0.16), SECOND); }
            if kind == 2 { block(m, v(1.6, 2., -0.14), v(8.4, 2.9, 0.14), TROUSERS); }
        }
        // Blue corrugated sheet between bamboo posts.
        1 => {
            for x in [0.2, long - 0.2] { bar(m, v(x, -1.5, -0.25), v(x, PANEL_HIGH + 0.9 * r(1), -0.25), 0.3, TUBE); }
            for y in [1.2, 5.2] { bar(m, v(0., y, -0.3), v(long, y, -0.3), 0.18, TUBE); }
            let ribs = 13;
            for i in 0..ribs {
                let (x, wide) = (long * i as f32 / ribs as f32, long / ribs as f32);
                let z = if i % 2 == 0 { 0.16 } else { 0. };
                block(m, v(x, 0.1, z), v(x + wide, PANEL_HIGH - 0.4, z + 0.12), VEST);
            }
            block(m, v(0., PANEL_HIGH - 0.45, -0.05), v(long, PANEL_HIGH - 0.05, 0.34), HAT);
            if kind == 1 { block(m, v(2., 2.2, 0.2), v(8., 4.2, 0.4), CLOTH); }
        }
        // Whatever was found lying about.
        _ => {
            for y in [1.3, 4.6] { bar(m, v(-0.2, y, -0.25), v(long + 0.2, y + r(2) - 0.5, -0.25), 0.24, TUBE); }
            bar(m, v(0.2, -1.5, -0.3), v(0.4, PANEL_HIGH + 0.8, -0.3), 0.36, TUBE);
            let mut x = 0.;
            let mut i = 0;
            while x < long - 0.3 {
                let r = |lane: u32| noise(kind * 97 + i * 13, lane);
                let sheet = r(3) < 0.22;
                let wide = (if sheet { 2.6 } else { 0.9 + 0.7 * r(4) }).min(long - x);
                let paint = if sheet { if r(5) < 0.5 { SECOND } else { CLOTH } } else { [WOOD, WORN, BARE, WOOD][(r(6) * 3.99) as usize] };
                block(m, v(x + 0.05, -0.4, -0.05), v(x + wide - 0.06, PANEL_HIGH - 2.2 * r(7).powi(2) - 0.2, 0.18), paint);
                x += wide;
                i += 1;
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
            block(m, v(-0.76, 5.2, -1.2), v(0.76, 5.6, 1.2), if style == 2 { WOOD } else { HAT });
            block(m, v(-0.55, 7.1, -0.55), v(0.55, 8.4, 0.55), SKIN);
            block(m, v(-0.75, 8.1, -0.75), v(0.75, 8.9, 0.75), HAT);
            if style != 2 { block(m, v(0.7, 8.1, -0.7), v(1.2, 8.25, 0.7), HAT); }
        }
        LEG => {
            bar(m, v(0., 0., 0.), v(0., -3.6, 0.), 0.48, TROUSERS);
            block(m, v(-0.5, -4.1, -0.48), v(0.95, -3.5, 0.48), TROUSERS);
        }
        ARM => {
            bar(m, v(0., 0.2, 0.), v(0., -2.7, 0.), 0.36, VEST);
            bar(m, v(-0.2, -2.6, 0.), v(1.9, -2.6, 0.), 0.14, WOOD);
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
        PLANK => {
            block(m, v(-4.2, 7.1, 1.), v(4.6, 7.4, 1.9), WOOD);
            block(m, v(-3.8, 7.42, 1.1), v(5., 7.7, 1.8), BARE);
        }
        // Sandbags around the mouth of a tunnel.
        HATCH => {
            for i in 0..9 {
                let turn = Quat::from_rotation_y(i as f32 / 9. * std::f32::consts::TAU);
                let (a, b) = (turn * v(3., 0.5, -1.2), turn * v(3., 0.5, 1.2));
                bar(m, a, b, 0.62, if i % 2 == 0 { WORN } else { BARE });
            }
            block(m, v(-2.7, -0.4, -2.7), v(2.7, 0.12, 2.7), TROUSERS);
        }
        PANEL..STAIR => panel(m, style, (part - PANEL) as u32),
        STAIR..FRAME => stairs(m, style, part > STAIR),
        FRAME..DECKS => frame(m, style, part - FRAME),
        DECKS..LAID => for i in 0..(part - DECKS) % 16 { deck(m, style, i, ((part - DECKS) / 16) as u32); },
        _ => deck(m, style, (part - LAID) % 16, ((part - LAID) / 16) as u32),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mesh_fits_its_index_buffer_and_nothing_is_missing() {
        for style in 0..3 {
            for part in [BODY, LEG, ARM, DRONE, ROTOR, PLANK, HATCH, PANEL, PANEL + 3, STAIR, STAIR + 1, FRAME + 1, FRAME + LONGEST, DECKS + 1, DECKS + 48 + LONGEST, LAID, LAID + 48 + 13] {
                let (mesh, pixels) = build(style * STYLE + part);
                assert!(!mesh.indices.is_empty() && mesh.vertices.len() < 65_000 && pixels.len() == 40, "{style} {part}");
            }
            // A deck is what its bays are together.
            let count = |part| build(style * STYLE + part).0.vertices.len();
            assert_eq!(count(DECKS + 16 + 5), (0..5).map(|i| count(LAID + 16 + i)).sum::<usize>());
        }
    }

    #[test]
    fn a_flight_ends_where_the_next_one_starts() {
        for style in 0..3 {
            let low = |part| {
                let mesh = build(style * STYLE + part).0;
                let (mut at, mut most) = (0., f32::INFINITY);
                for v in &mesh.vertices { if v.position[1] < most && v.position[1] > -0.5 && v.position[0] > 0.2 && v.position[0] < 11.8 { (most, at) = (v.position[1], v.position[0]); } }
                at
            };
            assert!(low(STAIR) < 4. && low(STAIR + 1) > 8.);
        }
    }
}
