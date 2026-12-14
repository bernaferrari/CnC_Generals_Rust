use super::{convoy::*, *};
use glam::{Vec2, vec2};
use std::time::Instant;

const NIGHT: u32 = 0x101d20;
const MINT: u32 = 0x70eed1;
const ORANGE: u32 = 0xffb95e;
const PALE: u32 = 0xd6e1dd;
const RED: u32 = 0xff7966;

#[derive(Copy, Clone)]
enum Cmd {
    Go,
    Team,
    Follow,
    Call,
    Heal,
    Air,
    Restart,
}
pub struct Operation {
    models: Models,
    radio: radio::Radio,
    run: Run,
    motion: motion::Motion,
    cache: Option<(usize, usize, Arc<RenderImage>)>,
    last: Instant,
    epoch: Instant,
    owed: f32,
    air: bool,
    demo: bool,
    pointer: Vec2,
    focus: gpui::FocusHandle,
    view: View,
    drag: Option<(Vec2, Vec2, bool)>,
}

// Apply the same transform to the cached ground image, W3D units and picking.
struct View {
    zoom: f32,
    pan: Vec2,
}
impl Default for View {
    fn default() -> Self {
        Self {
            zoom: 1.,
            pan: Vec2::ZERO,
        }
    }
}
impl View {
    fn clamp(&mut self, extent: Vec2) {
        self.pan = self.pan.clamp(extent * (1. - self.zoom), Vec2::ZERO);
    }
    fn zoom_at(&mut self, p: Vec2, delta: f32, extent: Vec2) {
        let z = (self.zoom * delta.exp()).clamp(1., 2.45);
        self.pan = p - (p - self.pan) * (z / self.zoom);
        self.zoom = z;
        self.clamp(extent);
    }
    fn camera(&self, base: Camera) -> Camera {
        let center = vec2(base.w as f32 * 0.5, base.h as f32 * 0.51);
        Camera {
            zoom: self.zoom,
            focus: base.focus + base.offset((center - self.pan) / self.zoom - center),
            ..base
        }
    }
}
fn glass() -> gpui::Div {
    div()
        .rounded_lg()
        .bg(rgba(0x0a171bf5))
        .border_1()
        .border_color(rgba(0xccece12d))
        .shadow_lg()
}
fn point(p: gpui::Point<gpui::Pixels>) -> Vec2 {
    vec2(p.x.into(), p.y.into())
}
impl Operation {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let models = Models::load();
        let now = Instant::now();
        Self {
            models,
            radio: radio::Radio::open(),
            run: Run::new(),
            motion: motion::Motion::default(),
            cache: None,
            last: now,
            epoch: now,
            owed: 0.,
            air: false,
            demo: std::env::args().any(|arg| arg == "--demo"),
            pointer: Vec2::ZERO,
            focus,
            view: View::default(),
            drag: None,
        }
    }
    fn cmd(&mut self, c: Cmd) {
        self.radio.click();
        self.demo = false;
        let r = &mut self.run;
        if matches!(r.phase, Phase::Lost | Phase::Won) && !matches!(c, Cmd::Restart) {
            return;
        }
        if matches!(c, Cmd::Air) {
            self.air = !self.air && r.funds > 0 && r.strike.is_none();
            return;
        }
        self.air = false;
        match c {
            Cmd::Go => {
                r.toggle();
                self.last = Instant::now();
            }
            Cmd::Team => r.selection = None,
            Cmd::Follow => r.order(None),
            Cmd::Heal => r.repair(),
            Cmd::Call => r.recruit(),
            Cmd::Restart => {
                *r = Run::new();
                self.view = View::default();
                self.owed = 0.;
                self.epoch = Instant::now();
            }
            Cmd::Air => {}
        }
    }
    fn click(&mut self, cam: Camera, pt: Vec2, force: bool) {
        self.radio.click();
        self.demo = false;
        let r = &mut self.run;
        if matches!(r.phase, Phase::Lost | Phase::Won) {
            return;
        }
        let q = cam.offset(pt - vec2(cam.w as f32 * 0.5, cam.h as f32 * 0.51)) + cam.focus;
        if self.air {
            r.air(q);
            self.air = false;
            return;
        }
        if !force
            && let Some((i, _)) = r
                .units
                .iter()
                .enumerate()
                .filter(|(_, u)| u.side == Side::Escort && u.hp > 0)
                .map(|(i, u)| (i, cam.screen(u.pos).distance(pt)))
                .filter(|(_, d)| *d < 23. * cam.zoom)
                .min_by(|a, b| a.1.total_cmp(&b.1))
        {
            r.selection = if r.selection == Some(i) {
                None
            } else {
                Some(i)
            };
            return;
        }
        let goal = POSTS
            .into_iter()
            .find(|p| cam.screen(*p).distance(pt) < 46.)
            .unwrap_or(q);
        r.order(Some(goal));
    }
    fn button(
        id: &'static str,
        name: &str,
        hint: &str,
        c: Cmd,
        lit: bool,
        on: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .h(px(54.))
            .flex_1()
            .rounded_md()
            .flex()
            .flex_col()
            .justify_center()
            .px(px(13.))
            .gap(px(2.))
            .bg(rgb(if lit { ORANGE } else { 0x203035 }))
            .child(label(name, if lit { NIGHT } else { WHITE }, 14.))
            .child(label(hint, if lit { 0x594322 } else { 0xb6c8c8 }, 11.))
            .when(!on, |b| b.opacity(0.48))
            .when(on, |b| {
                b.cursor_pointer()
                    .hover(move |b| b.bg(rgb(if lit { 0xffd595 } else { 0x354e53 })))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.cmd(c);
                        cx.notify()
                    }))
            })
    }
}
impl Render for Operation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last).as_secs_f32().min(0.2);
        self.last = now;
        self.owed += elapsed;
        let before = (self.run.phase, self.run.time, self.run.funds);
        while self.owed >= STEP {
            self.run.tick();
            self.owed -= STEP;
        }
        if self.demo && now.duration_since(self.epoch).as_secs_f32() > 1. {
            if self.run.phase == Phase::Ready {
                self.run.selection = Some(1);
                self.run.order(Some(POSTS[0]));
                self.run.toggle();
            }
            if self.run.time > 1.15 {
                self.run.air(vec2(-1.95, -1.43));
                self.demo = false;
            }
        }
        let r = &self.run;
        self.radio.update(r, before.0, before.1, before.2);
        let done = matches!(r.phase, Phase::Won | Phase::Lost);
        if !done {
            window.request_animation_frame()
        }
        let size = window.viewport_size();
        let (w, h) = (
            f32::from(size.width) as usize,
            f32::from(size.height) as usize,
        );
        let extent = vec2(w as f32, h as f32);
        self.view.clamp(extent);
        let base = Camera {
            w,
            h,
            focus: vec2(0., 0.12),
            yaw: 0.,
            zoom: 1.,
            radius: 2,
        };
        if self
            .cache
            .as_ref()
            .is_none_or(|(a, b, _)| (*a, *b) != (w, h))
        {
            if let Some((_, _, old)) = self.cache.take() {
                let _ = window.drop_image(old);
            }
            self.cache = scene::valley(&self.models, base).map(|image| (w, h, image));
        }
        let cam = self.view.camera(base);
        let mut map = div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(0x425948));
        if let Some((_, _, image)) = &self.cache {
            map = map.child(
                img(image.clone())
                    .absolute()
                    .left(px(self.view.pan.x))
                    .top(px(self.view.pan.y))
                    .w(px(extent.x * cam.zoom))
                    .h(px(extent.y * cam.zoom)),
            )
        } else {
            return div().size_full().bg(rgb(NIGHT)).flex().items_center().justify_center().child(label("Breakwater requires a graphics adapter. Launch --board for software rendering.",WHITE,16.));
        }
        map = self.motion.mission(
            map,
            &self.models,
            cam,
            r,
            now.duration_since(self.epoch).as_secs_f32(),
        );
        for (i, u) in r.units.iter().enumerate() {
            if u.hp <= 0 {
                continue;
            }
            let p = cam.screen(u.pos);
            let color = match u.side {
                Side::Escort => MINT,
                Side::Freight => ORANGE,
                Side::Raiders => RED,
            };
            let selected = u.side == Side::Escort && r.selection.is_none_or(|id| id == i);
            if selected {
                map = map.child(
                    div()
                        .absolute()
                        .left(px(p.x - 26. * cam.zoom))
                        .top(px(p.y - 16. * cam.zoom))
                        .w(px(52. * cam.zoom))
                        .h(px(35. * cam.zoom))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(MINT)),
                );
            }
            if let Some(goal) = u.order
                && goal.distance(u.pos) > 0.08
            {
                let q = cam.screen(goal);
                map = map.child(
                    div()
                        .absolute()
                        .left(px(q.x - 7.))
                        .top(px(q.y - 7.))
                        .size(px(14.))
                        .border_2()
                        .border_color(rgb(MINT))
                        .rounded_full()
                        .bg(rgba(0x2ce3b444)),
                );
            }
            map = map.child(
                div()
                    .absolute()
                    .left(px(p.x - 15.))
                    .top(px(p.y - 26. * cam.zoom))
                    .w(px(30.))
                    .h(px(5.))
                    .p(px(1.))
                    .bg(rgb(NIGHT))
                    .rounded_sm()
                    .child(
                        div()
                            .h_full()
                            .w(px(28. * u.hp as f32 / 100.))
                            .bg(rgb(color)),
                    ),
            );
        }
        for (i, p) in POSTS.into_iter().enumerate() {
            if r.captured[i] {
                continue;
            }
            let q = cam.screen(p);
            map = map.child(
                div()
                    .absolute()
                    .left(px(q.x - 43.))
                    .top(px(q.y - 11.))
                    .w(px(86.))
                    .h(px(22.))
                    .rounded_sm()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgba(0x0c191ceb))
                    .child(label("+2 supplies", ORANGE, 12.)),
            );
        }
        let next = cam.screen(route(GATES[r.leg]));
        map = map.child(
            div()
                .absolute()
                .left(px(next.x - 14.))
                .top(px(next.y - 14.))
                .size(px(28.))
                .rounded_full()
                .border_2()
                .border_color(rgb(ORANGE))
                .bg(rgba(0x382817da))
                .flex()
                .justify_center()
                .items_center()
                .child(label("›", ORANGE, 23.)),
        );
        let marker = if self.air {
            Some(self.pointer)
        } else {
            r.strike
                .filter(|(_, age)| *age < 1.)
                .map(|(pos, _)| cam.project(pos.extend(0.)).truncate())
        };
        if let Some(p) = marker {
            let radius = cam.scale() * 0.94;
            map = map.child(
                div()
                    .absolute()
                    .left(px(p.x - radius))
                    .top(px(p.y - radius * 0.78))
                    .w(px(2. * radius))
                    .h(px(1.56 * radius))
                    .rounded_full()
                    .border_2()
                    .border_color(rgb(ORANGE))
                    .bg(rgba(0xffb95e28)),
            );
        }
        let field = div()
            .absolute()
            .inset_0()
            .cursor_crosshair()
            .on_scroll(cx.listener(move |this, event: &gpui::ScrollEvent, _, cx| {
                let delta = match event.delta {
                    gpui::ScrollDelta::Lines(p) => p.y * 0.12,
                    gpui::ScrollDelta::Pixels(p) => f32::from(p.y) * 0.003,
                };
                this.drag = None;
                this.view.zoom_at(point(event.position), delta, extent);
                cx.notify()
            }))
            .on_mouse_move(
                cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                    this.pointer = point(event.position);
                    if event.pressed_button != Some(gpui::MouseButton::Left) {
                        this.drag = None;
                    }
                    if let Some((start, initial, moved)) = &mut this.drag {
                        let d = this.pointer - *start;
                        *moved |= d.length() > 4.;
                        if *moved {
                            this.view.pan = *initial + d;
                            this.view.clamp(extent);
                            cx.notify()
                        }
                    }
                    if this.air {
                        cx.notify()
                    }
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, _| {
                    this.drag = Some((point(e.position), this.view.pan, false));
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseUpEvent, _, cx| {
                    if let Some((start, _, false)) = this.drag.take()
                        && start.distance(point(e.position)) <= 4.
                    {
                        this.click(cam, point(e.position), false);
                        cx.notify()
                    }
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.click(cam, point(e.position), true);
                    cx.notify()
                }),
            );
        map = map.child(field);
        let title = glass()
            .absolute()
            .left(px(20.))
            .top(px(20.))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(label(
                format!("BREAKWATER     /     LEG {} OF 3", r.leg + 1),
                ORANGE,
                11.,
            ))
            .child(label(
                ["Reach the pass", "Cross the bridge", "Reach the depot"][r.leg],
                WHITE,
                22.,
            ))
            .child(label("Get at least two trucks through.", PALE, 13.));
        let mut status = glass()
            .absolute()
            .right(px(20.))
            .top(px(20.))
            .px(px(16.))
            .py(px(12.))
            .flex()
            .gap(px(22.))
            .items_center();
        for (k, v, color) in [
            ("Trucks", format!("{} / 3", r.count(Side::Freight)), WHITE),
            ("Escort", r.count(Side::Escort).to_string(), MINT),
            ("Supplies", r.funds.to_string(), ORANGE),
        ] {
            status = status.child(
                col()
                    .gap(px(1.))
                    .child(label(k, PALE, 11.))
                    .child(label(v, color, 19.)),
            );
        }
        let run = r.phase == Phase::Moving;
        let count = r.count(Side::Escort);
        let hint = if r.strike.is_some_and(|(_, age)| age < 1.) && !run {
            "Air support queued   ·   Press Space to move out"
        } else if self.air {
            "Click a target for air support   ·   Esc to cancel"
        } else if let Some((s, _)) = r.notice {
            s
        } else if r.phase == Phase::Paused {
            "Paused   ·   Issue orders, then resume"
        } else if r.leg > 0 && r.phase == Phase::Ready {
            "Checkpoint secured   ·   +1 supply   ·   Regroup before moving on"
        } else if r.selection.is_some() {
            "Vehicle selected   ·   Click to move   ·   Esc selects the squad"
        } else if r.units.iter().any(|u| u.hp > 0 && u.order.is_some()) {
            "Holding orders   ·   Choose Follow to rejoin the convoy"
        } else {
            "Click a vehicle to select it, or click terrain to move the squad"
        };
        let hint = if cam.zoom > 1. && !self.air && r.notice.is_none() {
            "Drag to pan   ·   Press 0 to fit the valley"
        } else {
            hint
        };
        let dock = glass()
            .absolute()
            .bottom(px(18.))
            .left(px(20.))
            .right(px(20.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(12.))
            .child(row().px(px(3.)).child(label(hint, PALE, 13.)).child(label(
                if run { "IN TRANSIT" } else { "PLANNING" },
                MINT,
                11.,
            )))
            .child(
                row()
                    .child(Self::button(
                        "team",
                        "Squad",
                        "Select all",
                        Cmd::Team,
                        false,
                        count > 0,
                        cx,
                    ))
                    .child(Self::button(
                        "follow",
                        "Follow",
                        "Guard trucks",
                        Cmd::Follow,
                        false,
                        count > 0,
                        cx,
                    ))
                    .child(Self::button(
                        "heal",
                        "Repair",
                        "1 supply",
                        Cmd::Heal,
                        false,
                        r.damaged() && r.funds > 0,
                        cx,
                    ))
                    .child(Self::button(
                        "call",
                        "Reinforce",
                        "2 supplies",
                        Cmd::Call,
                        false,
                        r.funds >= 2 && count < 6,
                        cx,
                    ))
                    .child(Self::button(
                        "air",
                        "Air support",
                        "1 supply",
                        Cmd::Air,
                        self.air,
                        r.funds > 0 && r.strike.is_none(),
                        cx,
                    ))
                    .child(Self::button(
                        "go",
                        match r.phase {
                            Phase::Moving => "Pause",
                            Phase::Paused => "Resume",
                            _ => "Move out",
                        },
                        "Space",
                        Cmd::Go,
                        true,
                        true,
                        cx,
                    )),
            );
        map = map.child(title).child(status);
        if done {
            map = map.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x06121999))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        glass()
                            .w(px(360.))
                            .p(px(24.))
                            .flex()
                            .flex_col()
                            .gap(px(14.))
                            .child(label(
                                if r.phase == Phase::Won {
                                    "Convoy delivered"
                                } else {
                                    "Convoy lost"
                                },
                                WHITE,
                                26.,
                            ))
                            .child(label(
                                format!(
                                    "{} trucks survived   ·   {} supply posts secured",
                                    r.count(Side::Freight),
                                    r.captured.iter().filter(|&&v| v).count()
                                ),
                                PALE,
                                14.,
                            ))
                            .child(row().child(Self::button(
                                "retry",
                                "Play again",
                                "New convoy",
                                Cmd::Restart,
                                true,
                                true,
                                cx,
                            ))),
                    ),
            );
        } else {
            map = map.child(dock)
        }
        map.track_focus(&self.focus).on_key_down(cx.listener(
            |this, e: &gpui::KeyDownEvent, _, cx| {
                if e.is_held {
                    return;
                }
                match e.keystroke.key.as_str() {
                    "0" => this.view = View::default(),
                    "space" => this.cmd(Cmd::Go),
                    "escape" => this.cmd(Cmd::Team),
                    "f" => this.cmd(Cmd::Follow),
                    _ => return,
                }
                cx.notify()
            },
        ))
    }
}

#[test]
fn zoom_preserves_pick_and_matches_the_cached_ground() {
    let cam = Camera {
        w: 1160,
        h: 760,
        zoom: 1.,
        radius: 2,
        yaw: 0.,
        focus: vec2(0., 0.12),
    };
    let mut view = View::default();
    let at = cam.screen(POSTS[0]);
    view.zoom_at(at, 0.5, vec2(1160., 760.));
    assert!(view.camera(cam).screen(POSTS[0]).distance(at) < 0.001);
    assert!(
        view.camera(cam)
            .screen(POSTS[1])
            .distance(cam.screen(POSTS[1]) * view.zoom + view.pan)
            < 0.001
    );
}
