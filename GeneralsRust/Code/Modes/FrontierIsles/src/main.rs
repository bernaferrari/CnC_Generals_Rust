#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
mod assets;
mod convoy;
mod gpu;
mod island;
mod motion;
mod operation;
mod radio;
mod relief;
mod scene;
use assets::Models;
use gpui_kit::{
    self as gpui, App, Bounds, Context, FontWeight, RenderImage, Window, WindowBounds,
    WindowOptions, div, img, prelude::*, px, rgb, rgba, size,
};
use island::*;
use scene::{Camera, THEMES};
use std::sync::Arc;

const GOLD: u32 = 0xffcf82;
const WHITE: u32 = 0xf2f6f6;
const SUB: u32 = 0x9cb6c7;
const INK: u32 = 0x0b1d2b;
const GOODS_COLOR: [u32; 4] = [0x9be3a1, 0xc1d4e9, 0xf2ab75, 0xffd96d];
const PANEL: f32 = 300.;

fn main() {
    gpui::application()
        .with_assets(gpui::assets::AllAssets)
        .run(|app: &mut App| {
            gpui::init(app);
            let bounds = Bounds::centered(None, size(px(1160.), px(760.)), app);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(940.), px(710.))),
                ..Default::default()
            };
            let board = std::env::args().any(|a| a == "--board");
            let opened = if board {
                app.open_window(options, |_, cx| cx.new(|_| Table::new()))
                    .map(|_| ())
            } else {
                app.open_window(options, |window, cx| {
                    cx.new(|cx| operation::Operation::new(window, cx))
                })
                .map(|_| ())
            };
            if let Err(e) = opened {
                eprintln!("Cannot open Frontier Isles. {e}");
                app.quit();
                return;
            }
            app.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            app.activate(true);
        });
}
#[derive(Clone, Copy)]
enum Action {
    Open,
    Close,
    Start,
    Raid,
    Home,
    Count(usize),
    Faction(usize),
    Human(usize),
    Climate,
    Shuffle,
    Forces(bool),
    Muster,
    Station(usize),
    Depot,
    Deliver,
    Choose(usize),
    Build,
    Offer(usize),
    Collect(usize),
    Port,
    Partner(usize),
    Accept,
    Decline,
    Undo,
    End,
    Ready,
    Rotate(f32),
    Focus(usize),
    Zoom(f32),
    Reset,
}
struct Table {
    game: Match,
    undo: Vec<Match>,
    depot: bool,
    column: Option<usize>,
    selected: Option<usize>,
    offer: Option<usize>,
    request: Option<(usize, usize)>,
    partner: Option<usize>,
    setup: bool,
    privacy: bool,
    seats: [Seat; 6],
    raid_camera: Option<(std::time::Instant, glam::Vec2, f32)>,
    demo: Option<std::time::Instant>,
    motion: motion::Motion,

    count: usize,
    theme: usize,
    seed: u32,
    portraits: [Option<Arc<RenderImage>>; 6],
    models: Models,
    cache: Option<(usize, usize, Arc<RenderImage>)>,
    dirty: bool,
    drag: Option<glam::Vec2>,
    focus: glam::Vec2,
    yaw: f32,
    zoom: f32,
}
fn label(t: impl Into<String>, color: u32, s: f32) -> gpui::Div {
    div()
        .text_color(rgb(color))
        .text_size(px(s))
        .line_height(px(s + 5.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(t.into())
}
fn row() -> gpui::Div {
    div().flex().items_center().justify_between().gap(px(6.))
}
fn col() -> gpui::Div {
    div().flex().flex_col().gap(px(7.))
}
fn divider() -> gpui::Div {
    div().w_full().h(px(1.)).bg(rgb(0x254051))
}
fn cost(m: Move) -> String {
    m.cost()
        .into_iter()
        .enumerate()
        .filter(|(_, n)| *n > 0)
        .map(|(i, n)| format!("{n} {}", GOODS[i]))
        .collect::<Vec<_>>()
        .join("  ·  ")
}
impl Table {
    fn new() -> Self {
        let seats = roster();
        let arg =
            |key: &str| std::env::args().find_map(|s| s.strip_prefix(key)?.parse::<usize>().ok());
        let count = arg("--players=").unwrap_or(4).clamp(2, 6);
        let theme = arg("--theme=").unwrap_or(0) % THEMES.len();
        let seed = arg("--seed=").unwrap_or(7).min(9999) as u32;

        let mut game = Match::new(&seats[..count], seed);
        // Optional quick start uses the same legal actions as a CPU seat.
        for _ in 1..arg("--round=").unwrap_or(1).clamp(1, ROUNDS) {
            for _ in 0..ACTIONS {
                game.play(game.suggestion());
            }
            game.end_turn();
        }
        let models = if cfg!(test) {
            Models {
                meshes: std::array::from_fn(|_| vec![]),
                gpu: None,
            }
        } else {
            Models::load()
        };
        let mut table = Self {
            raid_camera: None,
            demo: std::env::args()
                .any(|s| s == "--demo-raid")
                .then(std::time::Instant::now),
            motion: motion::Motion::default(),

            portraits: std::array::from_fn(|i| scene::portrait(&models, i)),
            models,
            seats,
            count,
            seed,
            theme,
            game,
            setup: std::env::args().any(|a| a == "--setup"),
            request: None,
            partner: None,
            privacy: false,
            undo: vec![],
            depot: false,
            column: None,
            selected: None,
            offer: None,
            dirty: true,
            cache: None,
            drag: None,
            focus: glam::Vec2::ZERO,
            yaw: 0.,
            zoom: 1.,
        };
        if !table.setup {
            table.home_view();
        }
        if let Some(i) = arg("--focus=").filter(|i| (1..=count).contains(i)) {
            table.act(Action::Focus(i - 1));
        }
        if !table.setup && std::env::args().any(|a| a == "--depot") {
            table.act(Action::Depot)
        }
        table
    }
    fn home_view(&mut self) {
        self.raid_camera = None;
        let home = self.game.nodes[self.game.active().home].pos;
        self.focus = home - home.normalize_or_zero() * 1.47;
        self.zoom = (self.game.radius as f32 + 0.5) * 0.57;
        self.yaw = 0.;
        self.dirty = true;
    }
    fn planned(&self) -> Option<Move> {
        let to = self.selected?;
        if let Some(from) = self.column {
            return Some(Move::March(from, to));
        }
        self.game.action(to)
    }
    fn do_move(&mut self, m: Move) {
        if self.game.legal(m) {
            self.undo.push(self.game.clone());
            self.motion.order(&self.game, m);
            self.game.play(m);
            self.selected = None;
            self.offer = None;
            self.dirty |= !matches!(m, Move::Drop(_) | Move::Raid | Move::Swap(..));
            if let Move::March(_, to) = m {
                self.column = Some(if self.game.nodes[to].owner == Some(self.game.turn) {
                    to
                } else {
                    self.game.active().home
                });
                if self.zoom > 1. {
                    self.focus = self.game.nodes[to].pos;
                    self.dirty = true;
                }
            }
        }
    }
    fn leave_raid(&mut self) {
        if let Some((_, focus, zoom)) = self.raid_camera.take() {
            self.focus = focus;
            self.zoom = zoom;
            self.dirty = true
        }
    }
    fn act(&mut self, a: Action) {
        self.demo = None;
        if matches!(
            a,
            Action::Forces(_)
                | Action::End
                | Action::Open
                | Action::Home
                | Action::Focus(_)
                | Action::Choose(_)
                | Action::Undo
        ) {
            self.depot = false;
        }
        match a {
            Action::End | Action::Undo | Action::Open => self.leave_raid(),
            Action::Reset | Action::Focus(_) | Action::Zoom(_) | Action::Rotate(_) => {
                self.raid_camera = None
            }
            _ => {}
        }
        if self.request.is_some()
            && !matches!(
                a,
                Action::Port
                    | Action::Partner(_)
                    | Action::Accept
                    | Action::Decline
                    | Action::Reset
                    | Action::Rotate(_)
                    | Action::Zoom(_)
                    | Action::Climate
            )
        {
            return;
        }
        if matches!(
            a,
            Action::Open | Action::Close | Action::Count(_) | Action::Shuffle | Action::Faction(_)
        ) {
            self.dirty = true;
        }
        match a {
            Action::Home => self.home_view(),
            Action::Raid => {
                if self.game.legal(Move::Raid) {
                    self.raid_camera = Some((std::time::Instant::now(), self.focus, self.zoom));
                    self.focus = glam::Vec2::ZERO;
                    self.zoom = (self.game.radius as f32 + 0.5) * 0.64;
                    self.dirty = true;
                    self.do_move(Move::Raid)
                }
            }
            Action::Open => {
                self.setup = true;
                self.act(Action::Reset);
                self.count = self.game.players.len();
                self.seed = self.game.seed;
                for (s, p) in self.seats.iter_mut().zip(&self.game.players) {
                    *s = p.seat;
                }
            }
            Action::Close => {
                self.setup = false;
                self.home_view()
            }
            Action::Start => {
                self.column = None;
                self.motion.clear();
                self.game = Match::new(&self.seats[..self.count], self.seed);
                self.undo.clear();
                self.setup = false;
                self.privacy = false;
                self.selected = None;
                self.offer = None;
                self.home_view();
            }
            Action::Count(n) => self.count = n,
            Action::Faction(i) => {
                self.seats[i].faction = (self.seats[i].faction + 1) % FACTIONS.len()
            }
            Action::Human(i) => self.seats[i].human = !self.seats[i].human,
            Action::Climate => {
                self.theme = (self.theme + 1) % THEMES.len();
                self.dirty = true;
            }
            Action::Shuffle => self.seed = (self.seed + 1) % 10000,
            Action::Deliver => self.do_move(Move::Deliver(self.game.demand())),
            Action::Depot => {
                self.depot = true;
                self.column = None;
                self.selected = None;
                self.offer = None;
                self.leave_raid();
                self.focus = glam::Vec2::ZERO;
                self.zoom = 2.;
                self.dirty = true;
            }
            Action::Forces(on) => {
                self.selected = None;
                self.offer = None;
                self.column = on.then_some(self.game.active().home);
                if on {
                    self.home_view()
                }
            }
            Action::Station(i) => {
                self.column = Some(i);
                self.selected = None;
            }
            Action::Muster => {
                if let Some(i) = self.column {
                    self.do_move(if self.game.nodes[i].factory {
                        Move::Train(i)
                    } else {
                        Move::Factory(i)
                    })
                }
            }
            Action::Choose(i) => {
                if let Some(from) = self.column
                    && !self.game.march_target(from, i)
                {
                    self.column = Some(i);
                    self.selected = None;
                    self.offer = None;
                    return;
                }
                self.selected = (self.selected != Some(i)).then_some(i);
                self.offer = None;
            }
            Action::Build => {
                if let Some(m) = self.planned() {
                    self.do_move(m)
                }
            }
            Action::Offer(i) => self.offer = if self.offer == Some(i) { None } else { Some(i) },
            Action::Collect(i) => {
                if let Some(k) = self.offer {
                    self.request = Some((k, i));
                    self.selected = None;
                } else {
                    self.do_move(Move::Drop(i));
                }
            }
            Action::Port => {
                if let Some((a, b)) = self.request.take() {
                    self.do_move(Move::Swap(a, b));
                }
            }
            Action::Partner(i) => {
                self.partner = Some(i);
                if !self.game.players[i].seat.human {
                    self.act(Action::Accept);
                }
            }
            Action::Accept => {
                if let (Some(i), Some((a, b))) = (self.partner.take(), self.request.take())
                    && self.game.exchange(i, a, b)
                {
                    self.offer = None;
                    self.undo.clear();
                }
            }
            Action::Decline => {
                self.partner = None;
                self.request = None;
                self.offer = None;
            }
            Action::Undo => {
                self.column = None;
                if let Some(g) = self.undo.pop() {
                    self.motion.clear();
                    self.game = g;
                    self.selected = None;
                    self.offer = None;
                    self.dirty = true;
                }
            }
            Action::End => {
                self.column = None;
                let old = self.game.turn;
                self.motion.clear();
                self.game.end_turn_with(|game, m| {
                    if matches!(m, Move::March(..)) {
                        self.motion.order(game, m)
                    }
                });
                if self.game.finished {
                    self.act(Action::Reset)
                } else if old != self.game.turn {
                    self.home_view()
                }
                self.privacy = old != self.game.turn && !self.game.finished;
                self.undo.clear();
                self.selected = None;
                self.offer = None;
                self.dirty = true;
            }
            Action::Ready => self.privacy = false,
            Action::Rotate(x) => {
                self.yaw = (self.yaw + x).rem_euclid(std::f32::consts::TAU);
                self.dirty = true;
            }
            Action::Zoom(x) => {
                self.zoom = (self.zoom * x).clamp(0.75, 4.);
                self.dirty = true;
            }
            Action::Focus(i) => {
                if self.zoom > 1. && self.focus == self.game.nodes[self.game.players[i].home].pos {
                    self.act(Action::Reset);
                    return;
                }
                self.focus = self.game.nodes[self.game.players[i].home].pos;
                self.zoom = (self.game.radius as f32 + 0.5) * 0.90;
                self.dirty = true;
            }
            Action::Reset => {
                self.focus = glam::Vec2::ZERO;
                self.yaw = 0.;
                self.zoom = 1.;
                self.dirty = true;
            }
        }
    }
    fn button(
        &self,
        id: usize,
        text: impl Into<String>,
        action: Action,
        lit: bool,
        on: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(("btn", id))
            .h(px(34.))
            .flex_1()
            .min_w_0()
            .rounded_md()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(if lit { GOLD } else { 0x203c4e }))
            .child(label(text, if lit { INK } else { WHITE }, 13.))
            .when(!on, |d| d.opacity(0.44))
            .when(on, |d| {
                d.cursor_pointer()
                    .hover(move |d| d.bg(rgb(if lit { 0xffdfa8 } else { 0x32556a })))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.act(action);
                        cx.notify()
                    }))
            })
    }
    fn options(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut counts = row();
        for n in 2..=6 {
            counts = counts.child(self.button(
                n,
                n.to_string(),
                Action::Count(n),
                self.count == n,
                true,
                cx,
            ));
        }
        let mut opts = col()
            .gap(px(13.))
            .child(label("New expedition", GOLD, 22.))
            .child(label("Players", SUB, 13.))
            .child(counts);
        for (i, s) in self.seats.iter().take(self.count).enumerate() {
            opts = opts.child(
                row()
                    .child(label(format!("P{}", i + 1), COLORS[i], 15.))
                    .child(self.button(10 + i, s.name(), Action::Faction(i), false, true, cx))
                    .child(self.button(
                        20 + i,
                        if s.human { "Human" } else { "AI" },
                        Action::Human(i),
                        false,
                        i != 0,
                        cx,
                    )),
            );
        }
        opts.child(label(
            "Click a faction to change it. You can use the same faction more than once.",
            SUB,
            12.,
        ))
        .child(divider())
        .child(row().child(self.button(30, THEMES[self.theme], Action::Climate, false, true, cx)))
        .child(row().child(self.button(
            31,
            format!("Shuffle island  ·  {}", self.seed),
            Action::Shuffle,
            false,
            true,
            cx,
        )))
        .child(
            row()
                .child(self.button(32, "Back", Action::Close, false, true, cx))
                .child(self.button(33, "Start", Action::Start, true, true, cx)),
        )
    }
    fn hud(&self, cx: &mut Context<Self>) -> gpui::Div {
        if self.setup {
            return self.options(cx);
        }
        let g = &self.game;
        let mut panel = col()
            .gap(px(if g.players.len() > 4 { 7. } else { 10. }))
            .size_full()
            .child(row().child(label("FRONTIER ISLES", GOLD, 19.)).child(label(
                format!("Round {} / {}", g.round, ROUNDS),
                SUB,
                13.,
            )));
        let high = (0..g.players.len()).map(|p| g.score(p)).max().unwrap_or(0);
        for (pair, players) in g.players.chunks(2).enumerate() {
            let mut line = row();
            for (j, p) in players.iter().enumerate() {
                let i = pair * 2 + j;
                let active = if g.finished {
                    g.score(i) == high
                } else {
                    g.turn == i
                };
                let id = p.seat.faction + if g.nodes[p.home].level == 2 { 3 } else { 0 };
                let name = format!("P{}  {}", i + 1, p.seat.name());
                line = line.child(
                    row()
                        .id(("commander", i))
                        .cursor_pointer()
                        .flex_1()
                        .min_w_0()
                        .h(px(40.))
                        .px(px(6.))
                        .rounded_md()
                        .bg(rgb(if active { 0x1f3c4c } else { 0x102738 }))
                        .hover(|d| d.bg(rgb(0x294454)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.act(Action::Focus(i));
                            cx.notify()
                        }))
                        .when_some(self.portraits[id].as_ref(), |r, photo| {
                            r.child(img(photo.clone()).w(px(32.)).h(px(23.)))
                        })
                        .child(
                            col()
                                .gap_0()
                                .flex_1()
                                .child(label(name, COLORS[i], 12.))
                                .child(label(
                                    if active && g.finished {
                                        "Winner"
                                    } else if active {
                                        "Your turn"
                                    } else if p.seat.human {
                                        "Human"
                                    } else {
                                        "CPU"
                                    },
                                    SUB,
                                    10.,
                                )),
                        )
                        .child(label(
                            g.score(i).to_string(),
                            if active { GOLD } else { WHITE },
                            15.,
                        )),
                );
            }
            if players.len() == 1 {
                line = line.child(div().flex_1());
            }
            panel = panel.child(line);
        }
        if g.finished {
            return panel
                .child(divider())
                .child(label("Expedition complete", WHITE, 20.))
                .child(row().child(self.button(
                    1,
                    "New expedition",
                    Action::Open,
                    true,
                    true,
                    cx,
                )));
        }
        if self.privacy {
            return panel
                .child(divider())
                .child(label(format!("Pass to P{}", g.turn + 1), WHITE, 21.))
                .child(row().child(self.button(2, "Begin turn", Action::Ready, true, true, cx)));
        }
        if let Some((give, get)) = self.request {
            if let Some(p) = self.partner {
                return panel
                    .child(divider())
                    .child(label(format!("P{} · Trade offer", p + 1), COLORS[p], 19.))
                    .child(label(
                        format!(
                            "P{} offers 1 {} for 1 {}.",
                            g.turn + 1,
                            GOODS[give],
                            GOODS[get]
                        ),
                        WHITE,
                        14.,
                    ))
                    .child(label("Accepting makes earlier moves final.", SUB, 12.))
                    .child(
                        row()
                            .child(self.button(95, "Decline", Action::Decline, false, true, cx))
                            .child(self.button(96, "Accept", Action::Accept, true, true, cx)),
                    );
            }
            panel = panel
                .child(divider())
                .child(label(
                    format!("{} for {}", GOODS[give], GOODS[get]),
                    GOLD,
                    17.,
                ))
                .child(row().child(self.button(
                    90,
                    "Port · 2 for 2 · 1 action",
                    Action::Port,
                    false,
                    g.legal(Move::Swap(give, get)),
                    cx,
                )));
            if !g.traded {
                panel = panel.child(label("Once per turn · 1 for 1 · no action", SUB, 12.));
                for (i, p) in g.players.iter().enumerate() {
                    if i == g.turn {
                        continue;
                    }
                    let ok = g.can_exchange(i, give, get);
                    let status = if !ok {
                        "Unavailable"
                    } else if p.seat.human {
                        "Ask"
                    } else {
                        "Trade"
                    };
                    panel = panel.child(row().child(self.button(
                        100 + i,
                        format!("{status}   ·   P{}   {}", i + 1, p.seat.name()),
                        Action::Partner(i),
                        false,
                        ok,
                        cx,
                    )));
                }
            }
            return panel.child(row().child(self.button(
                97,
                "Back",
                Action::Decline,
                false,
                true,
                cx,
            )));
        }
        let [a, b] = g.harvest();
        panel = panel
            .child(divider())
            .child(
                row()
                    .child(label(
                        if g.round == ROUNDS {
                            "Final round"
                        } else {
                            "Next harvest"
                        },
                        SUB,
                        12.,
                    ))
                    .child(label(
                        if g.round == ROUNDS {
                            "Highest score wins".into()
                        } else {
                            format!("{} + {}", GOODS[a], GOODS[b])
                        },
                        GOLD,
                        13.,
                    )),
            )
            .child(row().child(label("Supplies", WHITE, 16.)).child(label(
                match g.remaining {
                    0 => "End your turn".into(),
                    1 => "1 action left".into(),
                    n => format!("{n} actions left"),
                },
                SUB,
                12.,
            )));
        let mut goods = row();
        let mut take = row();
        for (i, &amount) in g.active().stock.iter().enumerate() {
            let lit = self.offer == Some(i);
            goods = goods.child(
                div()
                    .id(("cargo", i))
                    .flex_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(if lit { GOLD } else { 0x284254 }))
                    .h(px(53.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .bg(rgb(if lit { 0x314852 } else { 0x112a3a }))
                    .child(label(amount.to_string(), GOODS_COLOR[i], 19.))
                    .child(label(GOODS[i], SUB, 11.))
                    .when(amount > 0, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.border_color(rgb(SUB)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.act(Action::Offer(i));
                                cx.notify()
                            }))
                    }),
            );
            take = take.child(self.button(
                40 + i,
                if self.offer.is_some() { "Get" } else { "+1" },
                Action::Collect(i),
                false,
                (g.remaining > 0 || (self.offer.is_some() && !g.traded)) && !lit,
                cx,
            ));
        }
        panel = panel
            .child(col().gap(px(4.)).child(goods).child(take))
            .child(label(
                self.offer.map_or_else(
                    || "Trade a resource or spend 1 action for +1.".to_owned(),
                    |i| format!("Offering {}. Choose what to receive.", GOODS[i]),
                ),
                SUB,
                12.,
            ))
            .child(divider());
        if g.remaining > 0 && self.raid_camera.is_none() {
            panel = panel.child(
                row()
                    .child(self.button(
                        84,
                        "Build",
                        Action::Forces(false),
                        self.column.is_none() && !self.depot,
                        true,
                        cx,
                    ))
                    .child(self.button(
                        85,
                        "Forces",
                        Action::Forces(true),
                        self.column.is_some(),
                        true,
                        cx,
                    ))
                    .child(self.button(88, "Depot", Action::Depot, self.depot, true, cx)),
            );
        }
        if self.raid_camera.is_some() {
            panel = panel.child(label("Convoy raid", GOLD, 16.)).child(label(
                format!("+3 {} secured", GOODS[g.cargo()]),
                WHITE,
                14.,
            ));
        } else if self.depot && g.remaining > 0 {
            let k = g.demand();
            let done = g.active().delivered == g.next_checkpoint();
            let m = Move::Deliver(k);
            let held = g.control(g.turn);
            let help = if done {
                "Contract complete".to_owned()
            } else if held == 0 {
                "Claim a corner to unlock delivery".to_owned()
            } else {
                format!("You hold {held} of 6 corners")
            };
            panel = panel
                .child(label(help, WHITE, 14.))
                .child(row().child(self.button(
                    91,
                    format!("Deliver 2 {}   ·   +1 pt", GOODS[k]),
                    Action::Deliver,
                    false,
                    g.legal(m),
                    cx,
                )))
                .child(label(
                    format!(
                        "Most corners at the end of round {} earns 2 points. Ties earn nothing.",
                        g.next_checkpoint()
                    ),
                    SUB,
                    12.,
                ));
        } else if let Some(i) = self.column
            && g.remaining > 0
        {
            let n = &g.nodes[i];
            if let Some(m @ Move::March(_, to)) = self.planned() {
                let target = &g.nodes[to];
                let defense = g.defense(to);
                let (title, detail) = if target.owner == Some(g.turn) {
                    (
                        "Reinforce",
                        format!("{} squads after joining", n.squads + target.squads),
                    )
                } else if let Some(owner) = target.owner {
                    (
                        "Attack",
                        format!(
                            "P{} · {} vs {} · {}",
                            owner + 1,
                            n.squads,
                            defense,
                            if n.squads > defense {
                                "Capture"
                            } else {
                                "Defenders hold"
                            }
                        ),
                    )
                } else {
                    (
                        "Claim junction",
                        format!("Move {} · Establish road", n.squads),
                    )
                };
                panel = panel.child(label(detail, WHITE, 13.)).child(
                    row()
                        .child(self.button(86, "Back", Action::Choose(to), false, true, cx))
                        .when(target.owner == Some(g.turn), |bar| {
                            bar.child(self.button(
                                89,
                                "Select",
                                Action::Station(to),
                                false,
                                true,
                                cx,
                            ))
                        })
                        .child(self.button(
                            51,
                            format!("{title} · 1 Fuel"),
                            Action::Build,
                            true,
                            g.legal(m),
                            cx,
                        )),
                );
            } else {
                let m = if n.factory {
                    Move::Train(i)
                } else {
                    Move::Factory(i)
                };
                let hint = if n.squads > 0 {
                    "Choose a neighboring junction to move."
                } else if n.factory {
                    "Produce a squad to start moving."
                } else {
                    "Build here or select another outpost."
                };
                panel = panel.child(
                    row()
                        .child(label(
                            if n.squads == 1 {
                                "1 squad".into()
                            } else {
                                format!("{} squads", n.squads)
                            },
                            WHITE,
                            14.,
                        ))
                        .child(label(hint, SUB, 11.).flex_1()),
                );
                if n.level > 0 {
                    panel = panel.child(row().child(self.button(
                        87,
                        format!("{} · {}", m.title(), cost(m)),
                        Action::Muster,
                        false,
                        g.legal(m),
                        cx,
                    )));
                }
            }
        } else if let Some(m) = self.planned() {
            let shortage = m
                .cost()
                .into_iter()
                .zip(g.active().stock)
                .enumerate()
                .find(|(_, (cost, stock))| cost > stock);
            let help = if let Some((i, (cost, stock))) = shortage {
                format!("Need {} more {}", cost - stock, GOODS[i])
            } else {
                cost(m)
            };
            panel = panel
                .child(label(help, GOLD, 13.))
                .child(row().child(self.button(
                    51,
                    m.title(),
                    Action::Build,
                    true,
                    g.legal(m),
                    cx,
                )));
        } else {
            panel = panel
                .child(label(
                    if g.remaining == 0 {
                        "Turn complete"
                    } else {
                        "Build & expand"
                    },
                    WHITE,
                    16.,
                ))
                .child(label(
                    if g.remaining == 0 {
                        "Undo a move or finish your turn."
                    } else {
                        "Choose + for a road, ⌂ for an outpost or ↑ to upgrade."
                    },
                    SUB,
                    13.,
                ));
        }
        if !self.depot
            && self.column.is_none()
            && !g.raided
            && self.selected.is_none()
            && g.remaining > 0
            && self.offer.is_none()
        {
            panel = panel.child(row().child(self.button(
                83,
                format!("Raid convoy  ·  1 Fuel → 3 {}", GOODS[g.cargo()]),
                Action::Raid,
                false,
                g.legal(Move::Raid),
                cx,
            )));
        }
        if self.raid_camera.is_none() {
            let leader = g.leader().map_or_else(
                || {
                    if (0..g.players.len()).any(|p| g.control(p) > 0) {
                        "Tied".to_owned()
                    } else {
                        "Open".to_owned()
                    }
                },
                |p| format!("P{} leads", p + 1),
            );
            panel = panel.child(divider()).child(
                row()
                    .child(label(
                        format!("{} depot", GOODS[g.tiles[g.tiles.len() / 2].kind]),
                        SUB,
                        12.,
                    ))
                    .child(label(
                        format!("{leader}  ·  +2 pts R{}", g.next_checkpoint()),
                        GOLD,
                        12.,
                    )),
            );
        }
        let mut log = col().gap(px(3.)).flex_1().min_h_0().overflow_hidden();
        if g.events.is_empty() {
            log = log.child(label(
                "Hold the most depot corners to score. Ties earn nothing.",
                SUB,
                12.,
            ));
            if self.models.meshes[5..11].iter().any(Vec::is_empty) {
                log = log.child(label(
                    "Some unit models are missing. Check the Generals installation.",
                    GOLD,
                    12.,
                ));
            }
        }
        if !g.events.is_empty() {
            log = log.child(divider()).child(label("Recent orders", SUB, 12.));
        }
        for group in g.events.chunk_by(|a, b| a == b).take(3) {
            let entry = if group.len() > 1 {
                format!("{}  ×{}", group[0], group.len())
            } else {
                group[0].clone()
            };
            log = log.child(label(entry, SUB, 12.));
        }
        panel.child(log).child(
            row()
                .child(self.button(60, "Undo", Action::Undo, false, !self.undo.is_empty(), cx))
                .child(self.button(61, "End turn", Action::End, true, true, cx)),
        )
    }
}
impl Render for Table {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.demo.is_some_and(|t| t.elapsed().as_secs_f32() > 2.) && !self.setup {
            self.act(Action::Raid)
        }
        if self
            .raid_camera
            .is_some_and(|(t, _, _)| t.elapsed().as_secs_f32() > 3.25)
        {
            self.leave_raid();
        }
        let w = (f32::from(window.viewport_size().width) - PANEL).max(100.) as usize;
        let h = f32::from(window.viewport_size().height).max(100.) as usize;
        // Setup previews are disposable. Back preserves the current match and undo history.
        let preview = self
            .setup
            .then(|| Match::new(&self.seats[..self.count], self.seed));
        let board_game = preview.as_ref().unwrap_or(&self.game);
        let cam = Camera {
            w,
            h,
            focus: self.focus,
            yaw: self.yaw,
            zoom: self.zoom,
            radius: board_game.radius,
        };
        if self.dirty
            || self
                .cache
                .as_ref()
                .is_none_or(|(x, y, _)| (*x, *y) != (w, h))
        {
            let asset = scene::render(board_game, &self.models, cam, self.theme);
            if let Some((_, _, old)) = self.cache.replace((w, h, asset)) {
                let _ = window.drop_image(old);
            }
            self.dirty = false;
        }
        let mut board = div()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, _| {
                    this.drag = Some(glam::Vec2::new(e.position.x.into(), e.position.y.into()));
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, _| this.drag = None),
            )
            .on_mouse_move(cx.listener(move |this, e: &gpui::MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(gpui::MouseButton::Left) {
                    this.drag = None;
                    return;
                }
                if let Some(last) = this.drag {
                    let point = glam::Vec2::new(e.position.x.into(), e.position.y.into());
                    this.raid_camera = None;
                    this.focus = (this.focus - cam.offset(point - last))
                        .clamp_length_max(cam.radius as f32 * 1.75 + 1.);
                    this.drag = Some(point);
                    this.dirty = true;
                    cx.notify()
                }
            }))
            .on_scroll(cx.listener(move |this, event: &gpui::ScrollEvent, _, cx| {
                let delta = match event.delta {
                    gpui::ScrollDelta::Lines(p) => p.y * 0.09,
                    gpui::ScrollDelta::Pixels(p) => f32::from(p.y) * 0.003,
                };
                let zoom = this.zoom;
                this.act(Action::Zoom(delta.clamp(-0.22, 0.22).exp()));
                if this.zoom != zoom {
                    let cursor = glam::Vec2::new(event.position.x.into(), event.position.y.into());
                    let delta = cursor - glam::Vec2::new(w as f32 * 0.5, h as f32 * 0.51);
                    this.focus = (this.focus + cam.offset(delta) * (1. - zoom / this.zoom))
                        .clamp_length_max(cam.radius as f32 * 1.75 + 1.);
                    cx.notify();
                }
            }))
            .relative()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .when_some(self.cache.as_ref(), |d, (_, _, asset)| {
                d.child(img(asset.clone()).absolute().inset_0().size_full())
            });
        if !self.setup && !self.privacy && !self.game.finished {
            window.request_animation_frame();
            board = self.motion.paint(board, board_game, &self.models, cam);
        }
        for (seat, player) in board_game.players.iter().enumerate() {
            let pt = cam.screen(board_game.nodes[player.home].pos);
            if cam.scale() < 60.
                && seat == board_game.turn
                && board_game.remaining > 0
                && !self.setup
                && !self.privacy
                && !board_game.finished
                && self.request.is_none()
            {
                continue;
            }
            board = board.child(
                div()
                    .absolute()
                    .left(px(pt.x - 14.))
                    .top(px(pt.y + 0.17 * cam.scale()))
                    .w(px(28.))
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .bg(rgba(0x071825f5))
                    .child(label(format!("P{}", seat + 1), COLORS[seat], 11.)),
            );
        }
        if self.raid_camera.is_none()
            && self.game.remaining > 0
            && !self.setup
            && !self.privacy
            && self.request.is_none()
            && !self.game.finished
        {
            for (i, n) in self.game.nodes.iter().enumerate() {
                if self.depot {
                    if board_game.at_depot(i) {
                        let pt = cam.screen(n.pos);
                        let text = n.owner.map_or("•".into(), |p| format!("P{}", p + 1));
                        let tint = n.owner.map_or(SUB, |p| COLORS[p]);
                        board = board.child(
                            div()
                                .absolute()
                                .left(px(pt.x - 16.))
                                .top(px(pt.y - 16.))
                                .size(px(32.))
                                .rounded_full()
                                .border_2()
                                .border_color(rgb(tint))
                                .bg(rgb(INK))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(label(text, tint, 13.)),
                        );
                    }
                    continue;
                }
                let m = if let Some(from) = self.column {
                    if board_game.march_target(from, i) {
                        Move::March(from, i)
                    } else if n.owner == Some(board_game.turn) && (n.squads > 0 || n.level > 0) {
                        Move::Train(i)
                    } else {
                        continue;
                    }
                } else if let Some(m) = board_game.action(i) {
                    m
                } else {
                    continue;
                };
                let p = cam.screen(n.pos);
                let is_home = i == board_game.active().home;
                let badge = n.squads.to_string();
                let threat = format!("⚔ {}", board_game.defense(i));
                let text = match m {
                    Move::Train(_) if n.squads > 0 => badge.as_str(),
                    Move::Train(_) => {
                        if n.factory {
                            "+"
                        } else {
                            "F"
                        }
                    }
                    Move::March(..) if n.owner.is_some_and(|owner| owner != board_game.turn) => {
                        &threat
                    }
                    Move::March(..) => "→",
                    Move::Camp(_) => "⌂",
                    Move::City(_) => "↑",
                    _ => "+",
                };
                let lit = self.selected == Some(i) || self.column == Some(i);
                let enemy =
                    matches!(m, Move::March(..)) && n.owner.is_some_and(|p| p != board_game.turn);
                let width = if enemy { 46. } else { 26. };
                let y = if n.level > 0 || n.squads > 0 {
                    p.y - if is_home {
                        0.23 * cam.scale() + 11.
                    } else {
                        0.43 * cam.scale() + 6.
                    }
                } else {
                    p.y
                };
                board = board.child(
                    div()
                        .id(("junction", i))
                        .absolute()
                        .left(px(p.x - width * 0.5))
                        .top(px(y - 13.))
                        .w(px(width))
                        .h(px(26.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(rgb(if lit { WHITE } else { GOLD }))
                        .bg(rgba(if lit { 0xffce78ff } else { 0x081a28ee }))
                        .child(label(
                            text,
                            if lit {
                                INK
                            } else if enemy {
                                0xff9982
                            } else {
                                GOLD
                            },
                            if enemy { 13. } else { 17. },
                        ))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(0x446579)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.act(Action::Choose(i));
                            cx.notify()
                        })),
                );
            }
        }
        if w > 635
            && !self.setup
            && let Some((seat, p)) = board_game.players.iter().enumerate().find(|(_, p)| {
                self.zoom > 1.5 && self.focus.distance(board_game.nodes[p.home].pos) < 0.28
            })
        {
            let id = p.seat.faction
                + if board_game.nodes[p.home].level == 2 {
                    3
                } else {
                    0
                };
            let title = if board_game.nodes[p.home].factory {
                "Factory"
            } else if self.models.meshes[id + 5].is_empty() {
                "Base"
            } else {
                assets::UNIT[id]
            };
            board = board.child(
                row()
                    .absolute()
                    .bottom(px(16.))
                    .right(px(16.))
                    .px(px(14.))
                    .h(px(34.))
                    .bg(rgba(0x081a28ee))
                    .rounded_md()
                    .child(label(
                        format!("P{}  {}", seat + 1, p.seat.name()),
                        COLORS[seat],
                        13.,
                    ))
                    .child(label(title, WHITE, 13.)),
            );
        }
        let tools = row()
            .absolute()
            .bottom(px(16.))
            .left(px(16.))
            .w(px(298.))
            .child(self.button(
                70,
                "↺",
                Action::Rotate(-std::f32::consts::FRAC_PI_6),
                false,
                true,
                cx,
            ))
            .child(self.button(
                71,
                "↻",
                Action::Rotate(std::f32::consts::FRAC_PI_6),
                false,
                true,
                cx,
            ))
            .child(self.button(72, "−", Action::Zoom(0.9), false, true, cx))
            .child(self.button(73, "+", Action::Zoom(1.1), false, true, cx))
            .child(self.button(74, "Fit", Action::Reset, false, true, cx))
            .when(!self.setup, |r| {
                r.child(self.button(77, "Home", Action::Home, false, true, cx))
            });
        board = board
            .child(tools)
            .child(
                row()
                    .absolute()
                    .top(px(16.))
                    .left(px(16.))
                    .w(px(146.))
                    .child(self.button(75, THEMES[self.theme], Action::Climate, false, true, cx)),
            )
            .child(
                row()
                    .absolute()
                    .top(px(16.))
                    .right(px(16.))
                    .w(px(136.))
                    .child(self.button(
                        76,
                        "New expedition",
                        Action::Open,
                        false,
                        !self.setup && self.request.is_none(),
                        cx,
                    )),
            );
        div().size_full().flex().bg(rgb(INK)).child(board).child(
            div()
                .flex_none()
                .h_full()
                .w(px(PANEL))
                .p(px(18.))
                .child(self.hud(cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orders_from_the_forces_tab_spend_resources_and_undo_as_one_move_each() {
        let mut t = Table::new();
        let a = t.game.active().home;
        let b = t.game.nodes[a].neighbors[0];
        t.act(Action::Forces(true));
        t.act(Action::Muster);
        assert!(t.game.nodes[a].factory);
        t.act(Action::Muster);
        assert_eq!(t.game.nodes[a].squads, 1);
        t.act(Action::Choose(b));
        assert_eq!(t.planned(), Some(Move::March(a, b)));
        t.act(Action::Build);
        assert_eq!(t.game.nodes[b].owner, Some(0));
        assert_eq!(t.game.active().stock, [3, 0, 2, 2]);
        assert_eq!(t.game.remaining, 0);
        t.act(Action::Undo);
        assert_eq!(t.game.nodes[b].owner, None);
        assert_eq!(t.game.nodes[a].squads, 1);
        assert_eq!(t.game.remaining, 1);
    }
    #[test]
    fn setup_and_hotseat_keep_duplicate_factions_independent() {
        let mut table = Table::new();
        table.act(Action::Open);
        table.act(Action::Count(6));
        for i in 0..6 {
            while table.seats[i].faction != 0 {
                table.act(Action::Faction(i));
            }
            if !table.seats[i].human {
                table.act(Action::Human(i));
            }
        }
        table.act(Action::Start);
        assert_eq!(table.game.players.len(), 6);
        let home = table.game.active().home;
        let target = table.game.nodes[home].neighbors[0];
        table.act(Action::Choose(target));
        table.act(Action::Build);
        assert_eq!(table.game.links.len(), 1);
        table.act(Action::Undo);
        assert!(table.game.links.is_empty());
        table.act(Action::End);
        assert!(table.privacy);
        table.act(Action::Ready);
        assert_eq!(table.game.turn, 1);
        for response in [Action::Decline, Action::Accept] {
            table.act(Action::Offer(0));
            table.act(Action::Collect(1));
            table.act(Action::Partner(2));
            assert_eq!(table.game.players[2].stock, [4, 3, 3, 3]);
            table.act(response);
        }
        assert_eq!(table.game.players[0].stock, [4, 3, 3, 3]);
        assert_eq!(table.game.players[1].stock, [3, 4, 3, 3]);
        assert_eq!(table.game.players[2].stock, [5, 2, 3, 3]);
    }
}
