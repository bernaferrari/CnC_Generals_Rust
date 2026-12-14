//! Presentation time never advances the simulation. Camera changes reproject
//! every moving piece, without redrawing the static island every frame.
use super::{
    assets::Models,
    island::{Match, Move},
    scene::{Camera, miniature_view},
};
use glam::{Vec2, Vec3};
use gpui_kit::{self as gpui, RenderImage, div, img, prelude::*, px, rgba};
use std::{
    collections::HashMap,
    f32::consts::{FRAC_PI_6, TAU},
    sync::Arc,
    time::Instant,
};

type Views = HashMap<(usize, i32), Option<(Arc<RenderImage>, Arc<RenderImage>)>>;
struct Order {
    start: Instant,
    action: Move,
    attacked: bool,
    owner: usize,
}
#[derive(Default)]
pub struct Motion {
    epoch: Option<Instant>,
    orders: Vec<Order>,
    views: Views,
    plumes: Option<[Arc<RenderImage>; 3]>,
}
struct Frame<'a> {
    board: gpui::Div,
    cam: Camera,
    models: &'a Models,
    views: &'a mut Views,
    plumes: &'a [Arc<RenderImage>; 3],
}
// Generate soft, irregular smoke and fire once. Layer and advect the
// sprites independently so overlapping impacts do not require GPU readback.
fn plume(kind: usize) -> Arc<RenderImage> {
    let noise = |p: Vec2| {
        let cell = p.floor().as_ivec2();
        let v = p - p.floor();
        let w = v * v * (3. - 2. * v);
        let sample = |x: i32, y: i32| {
            super::island::hash(((cell.x + x) * 257 + cell.y + y) as u32) as f32 / u32::MAX as f32
        };
        let row = |y| sample(0, y) * (1. - w.x) + sample(1, y) * w.x;
        row(0) * (1. - w.y) + row(1) * w.y
    };
    let pixels = image::RgbaImage::from_fn(96, 96, |x, y| {
        let p = (Vec2::new(x as f32, y as f32) - 47.5) / 48.;
        let n = noise(p * 3.) * 0.56 + noise(p * 7.) * 0.3 + noise(p * 19.) * 0.14;
        let density = ((1. - p.length()) * (0.58 + n) + (n - 0.5) * 0.42).clamp(0., 1.);
        let (c, a) = match kind {
            0 => (Vec3::splat(27. + 65. * n), density * 0.88),
            1 => (
                Vec3::new(255., 49. + 190. * density, 99. * density * density),
                density * 1.6,
            ),
            _ => (Vec3::new(255., 237., 161.), density * density * 1.8),
        };
        image::Rgba([
            c.z as u8,
            c.y as u8,
            c.x as u8,
            (255. * a * (1. - p.length()).clamp(0., 0.20) * 5.) as u8,
        ])
    });
    Arc::new(RenderImage::new([image::Frame::new(pixels)]))
}

impl Frame<'_> {
    fn dot(&mut self, point: Vec2, size: f32, color: u32, alpha: f32) {
        let d = div()
            .absolute()
            .left(px(point.x - size / 2.))
            .top(px(point.y - size / 2.))
            .size(px(size))
            .rounded_full()
            .bg(rgba(color))
            .opacity(alpha.clamp(0., 1.));
        self.board = std::mem::replace(&mut self.board, div()).child(d);
    }
    fn piece(&mut self, model: usize, pos: Vec3, dir: Vec2) {
        self.scaled_piece(model, pos, dir, 1.)
    }
    fn scaled_piece(&mut self, model: usize, pos: Vec3, dir: Vec2, factor: f32) {
        let cam = self.cam;
        let p = cam.project(pos).truncate();
        // Undo the framing margin in the cached 3D view. The same vehicle
        // has one length whether it is parked, driving or part of a raid.
        let size = factor * super::scene::unit_length(model) * cam.scale() * 9.6
            / super::scene::VIEW_SCALE;
        if p.x < -size || p.x > cam.w as f32 + size || p.y < -size || p.y > cam.h as f32 + size {
            return;
        }
        let heading = (((dir.to_angle() + cam.yaw) / FRAC_PI_6).round() as i32).rem_euclid(12);
        let view = self
            .views
            .entry((model, heading))
            .or_insert_with(|| {
                let angle = heading as f32 * FRAC_PI_6 - if model < 11 { 2.55 } else { 0. };
                miniature_view(self.models, model, angle, false)
            })
            .clone();
        if let Some((view, silhouette)) = view {
            let ground = cam.screen(pos.truncate());
            let shadow = img(silhouette)
                .absolute()
                .left(px(ground.x - size * 0.5))
                .top(px(ground.y - size * 0.5))
                .size(px(size));
            self.board = std::mem::replace(&mut self.board, div())
                .child(shadow)
                .child(
                    img(view)
                        .absolute()
                        .left(px(p.x - size / 2.))
                        .top(px(p.y - size / 2.))
                        .size(px(size)),
                );
        }
    }
    fn impact(&mut self, pos: Vec2, age: f32) {
        if !(0.0..1.65).contains(&age) {
            return;
        }
        let center = self.cam.screen(pos);
        let scale = self.cam.scale();
        let mut puff = |kind: usize, offset: Vec2, r: f32, opacity: f32| {
            if opacity <= 0. || r <= 0. {
                return;
            }
            let p = center + (offset - Vec2::splat(r)) * scale;
            self.board = std::mem::replace(&mut self.board, div()).child(
                img(self.plumes[kind].clone())
                    .absolute()
                    .left(px(p.x))
                    .top(px(p.y))
                    .size(px(2. * r * scale))
                    .opacity(opacity.min(1.)),
            );
        };
        for i in 0..11 {
            let v = Vec2::from_angle(2.4 * i as f32);
            let t = (age - 0.016 * (i % 4) as f32).max(0.);
            let offset = v * (0.14 + 0.045 * (i % 5) as f32) * (1. - (-6. * t).exp());
            puff(
                0,
                offset + Vec2::new(0.14, -0.35) * t,
                0.18 + t * 0.23,
                (1. - age / 1.65) * 0.9,
            );
            puff(
                1,
                offset - Vec2::Y * t * 0.21,
                0.13 + t * 0.29,
                1. - t / 0.60,
            );
        }
        puff(2, Vec2::ZERO, 0.34 + age * 0.29, 1. - age / 0.36);
        for i in 0..16 {
            let v = Vec2::from_angle(i as f32 * 2.4);
            let point =
                center + scale * (v * age * (0.75 + 0.3 * (i % 4) as f32) + Vec2::Y * age * age);
            if age < 0.45 {
                self.dot(point, scale * 0.026, 0xffbf51ff, 1. - age / 0.45);
            }
        }
    }
}
// Travel along actual hex edges, including the wrap from edge five to zero.
fn convoy(time: f32) -> (Vec2, Vec2) {
    let step = time * 0.61;
    let a = Vec2::from_angle((step.floor() + 0.5) * TAU / 6.);
    let b = Vec2::from_angle(TAU / 6.).rotate(a);
    (a.lerp(b, step.fract()), b - a)
}
impl Motion {
    pub fn clear(&mut self) {
        self.orders.clear()
    }
    pub fn order(&mut self, game: &Match, action: Move) {
        if game.legal(action) {
            self.orders.push(Order {
                start: Instant::now(),
                owner: game.turn,
                action,
                attacked: matches!(action, Move::March(_, b) if game.nodes[b].owner.is_some_and(|p| p != game.turn)),
            })
        }
    }
    pub fn paint(
        &mut self,
        board: gpui::Div,
        g: &Match,
        models: &Models,
        cam: Camera,
    ) -> gpui::Div {
        let now = Instant::now();
        let t = now
            .duration_since(*self.epoch.get_or_insert(now))
            .as_secs_f32();
        self.orders
            .retain(|o| now.duration_since(o.start).as_secs_f32() < 3.5);
        let mut f = Frame {
            board,
            cam,
            models,
            views: &mut self.views,
            plumes: self
                .plumes
                .get_or_insert_with(|| std::array::from_fn(plume)),
        };
        let scale = cam.scale();
        let radius = g.radius as f32;
        let (truck, course) = convoy(t);
        let raid = self
            .orders
            .iter()
            .find(|o| o.action == Move::Raid)
            .map(|o| now.duration_since(o.start).as_secs_f32());
        if !g.raided || raid.is_some_and(|age| age < 1.55) {
            f.piece(10, truck.extend(0.08), course);
        }
        for (i, n) in g.nodes.iter().enumerate() {
            let Some(owner) = n.owner else { continue };
            if n.squads == 0 {
                continue;
            }
            let dir = n.pos.normalize_or(Vec2::X);
            let station = n.pos + dir * if n.level > 0 { 0.29 } else { 0. };
            let mut location = station;
            let mut heading = -dir;
            for order in self.orders.iter().rev() {
                if let Move::March(a, b) = order.action
                    && b == i
                    && owner == order.owner
                {
                    let u = (now.duration_since(order.start).as_secs_f32() / 0.85).min(1.);
                    location = g.nodes[a].pos.lerp(station, u * u * (3. - 2. * u));
                    heading = (station - g.nodes[a].pos).normalize_or(Vec2::X);
                    break;
                }
            }
            for k in 0..n.squads.min(3) {
                f.piece(
                    23 + g.players[owner].seat.faction,
                    (location
                        + heading.perp() * (k as f32 - 0.5 * (n.squads.min(3) - 1) as f32) * 0.14)
                        .extend(0.12),
                    heading,
                )
            }
        }
        if let Some(age) = raid {
            let target = convoy(t - age + 1.55).0;
            let dir = Vec2::from_angle(-FRAC_PI_6);
            let jet = target + dir * ((age - 1.92) * 6.);
            let height = 1.2 + 0.4 * (age - 1.55).powi(2);
            f.piece(14 + g.active().seat.faction % 2, jet.extend(height), dir);
            for k in 0..3 {
                let u = (age - 1.05 - k as f32 * 0.08) / 0.5;
                if (0.0..1.).contains(&u) {
                    for j in 0..5 {
                        let q = (u - j as f32 * 0.015).max(0.);
                        let p = (target - dir * (5.2 - k as f32 * 0.48))
                            .extend(1.32)
                            .lerp(target.extend(0.14), q);
                        f.dot(
                            cam.project(p).truncate(),
                            scale * 0.074,
                            0xffcf68ff,
                            1. - 0.17 * j as f32,
                        );
                    }
                }
            }
            f.impact(target, age - 1.55);
        } else {
            let dir = Vec2::from_angle(-FRAC_PI_6);
            let span = radius * 3.8;
            let phase = (t * 2.2 + span * 0.56).rem_euclid(2. * span) - span;
            for i in 0..2 {
                let offset = if i == 0 {
                    Vec2::ZERO
                } else {
                    dir.perp() * 0.77 - dir * 1.14
                };
                f.piece(14, (dir * phase + offset).extend(1.55), dir);
            }
            let route = Vec2::from_angle(5. * FRAC_PI_6);
            let offset = (t * 1.08 + span * 1.2).rem_euclid(span * 2.) - span;
            f.piece(
                16,
                (route * offset + route.perp() * radius * 0.65).extend(1.35),
                route,
            );
        }
        for order in &self.orders {
            let age = now.duration_since(order.start).as_secs_f32();
            match order.action {
                Move::March(a, b) if order.attacked => {
                    let start = g.nodes[a].pos;
                    let end = g.nodes[b].pos;
                    for tick in 0..3 {
                        let u = (age - tick as f32 * 0.11) * 2.;
                        if (0. ..1.).contains(&u) {
                            f.dot(
                                cam.screen(start.lerp(end, u)),
                                scale * 0.048,
                                0xffce61ff,
                                1.,
                            )
                        }
                    }
                    f.impact(end, age - 0.5);
                }
                Move::Drop(_) | Move::Swap(..) => {
                    let home = g.nodes[g.active().home].pos;
                    let dir = Vec2::X;
                    f.piece(16, (home + dir * (age - 1.2) * 4.8).extend(1.8), dir);
                    if (1.2..2.6).contains(&age) {
                        let p = cam.project(home.extend(1.8 - (age - 1.2))).truncate();
                        f.dot(p, scale * 0.12, 0xf3bd52ff, 1.);
                    }
                }
                Move::Factory(i) | Move::Road(_, i) | Move::Camp(i) | Move::City(i)
                    if age < 1.25 =>
                {
                    for k in 0..8 {
                        let v = Vec2::from_angle(k as f32 * 2.4);
                        let p = g.nodes[i].pos + v * age * 0.33;
                        f.dot(
                            cam.project(p.extend(age * 0.42)).truncate(),
                            scale * 0.18,
                            0xf0d9aaff,
                            0.6 - age * 0.48,
                        );
                    }
                }
                _ => {}
            }
        }
        f.board
    }
}

impl Motion {
    pub fn mission(
        &mut self,
        board: gpui::Div,
        models: &Models,
        cam: Camera,
        run: &crate::convoy::Run,
        ambient: f32,
    ) -> gpui::Div {
        use crate::convoy::Side;
        let mut frame = Frame {
            board,
            cam,
            models,
            views: &mut self.views,
            plumes: self
                .plumes
                .get_or_insert_with(|| std::array::from_fn(plume)),
        };
        for u in &run.units {
            if u.hp <= 0 {
                continue;
            }
            let (id, scale) = match u.side {
                Side::Freight => (6, 1.49),
                Side::Raiders => (7, 1.16),
                Side::Escort if u.slot == 0 => (34, 1.54),
                Side::Escort => (23, 1.26),
            };
            frame.scaled_piece(id, u.pos.extend(0.075), u.facing, scale);
        }
        for effect in &run.effects {
            if let Some(p) = effect.from {
                let t = effect.age / 0.17;
                for j in 0..5 {
                    let v = (t - j as f32 * 0.047).max(0.);
                    frame.dot(
                        cam.screen(p.lerp(effect.pos, v)),
                        cam.scale() * 0.036,
                        0xffcf71ff,
                        1. - j as f32 * 0.17,
                    )
                }
            } else {
                frame.impact(effect.pos, effect.age)
            }
        }
        if let Some((target, age)) = run.strike {
            let dir = Vec2::new(0.89, -0.46);
            frame.scaled_piece(14, (target + dir * (age - 1.) * 8.).extend(1.), dir, 1.85);
        } else {
            let t = ambient.rem_euclid(19.);
            if t < 5. {
                let dir = Vec2::new(0.96, 0.28);
                for k in 0..2 {
                    let p = dir * (t * 3.45 - 6.3 - k as f32 * 0.76)
                        + Vec2::Y * (k as f32 * 0.68 - 0.45);
                    frame.scaled_piece(14, p.extend(1.6), dir, 1.35)
                }
            }
        }
        frame.board
    }
}
