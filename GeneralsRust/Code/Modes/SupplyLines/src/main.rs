#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
mod board;
mod game;
mod terrain;

use game::*;
use gpui_kit::{
    self as gpui, App, Bounds, Context, FontWeight, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, size,
};

const GOLD: u32 = 0xffce83;
const PALE: u32 = 0xe3edea;
const MUTED: u32 = 0xa3bac3;
const BLUE: u32 = 0x83ddff;
const RED: u32 = 0xffa28b;
const GOODS_INK: [u32; 3] = [0xb9d5ed, 0x82e2c4, 0xf4d58a];

fn main() {
    let (title, hills) =
        terrain::load(std::env::args_os().nth(1).map(Into::into)).unwrap_or_else(|e| {
            eprintln!("Could not read battlefield. {e}");
            std::process::exit(2)
        });
    gpui::application()
        .with_assets(gpui::assets::AllAssets)
        .run(move |app: &mut App| {
            gpui::init(app);
            let bounds = Bounds::centered(None, size(px(1080.), px(740.)), app);
            if let Err(error) = app.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(900.), px(670.))),
                    ..Default::default()
                },
                |_, cx| cx.new(|_| Table::new(title, hills)),
            ) {
                eprintln!("Could not open Supply Lines. {error}");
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
struct Table {
    title: String,
    game: Game,
    selected: usize,
    exchange: usize,
    undo: Vec<Game>,
    dispatched: Option<std::time::Instant>,
}
#[derive(Clone, Copy)]
enum Action {
    Select(usize),
    Play(Order),
    Exchange(usize),
    End,
    Undo,
    Restart,
}
fn label(s: impl Into<String>, color: u32, sz: f32) -> gpui::Div {
    div()
        .text_color(rgb(color))
        .text_size(px(sz))
        .line_height(px(sz + 5.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(s.into())
}
fn manifest(g: &Game, i: usize) -> String {
    match g.demand(i) {
        1 => "2 fuel".into(),
        other => format!("{} + fuel", GOODS[other]),
    }
}
fn row() -> gpui::Div {
    div().flex().items_center().justify_between().gap(px(6.))
}
impl Table {
    fn new(title: String, hills: [bool; N]) -> Self {
        Self {
            title,
            game: Game::new(hills),
            selected: 5,
            exchange: 0,
            undo: vec![],
            dispatched: None,
        }
    }
    fn act(&mut self, a: Action) {
        self.dispatched = None;
        match a {
            Action::Select(i) => self.selected = i,
            Action::Play(order) => {
                let before = self.game.clone();
                if self.game.play(order).is_ok() {
                    if matches!(order, Order::Deliver(_)) {
                        self.dispatched = Some(std::time::Instant::now());
                    }
                    self.undo.push(before);
                }
            }
            Action::Exchange(i) => self.exchange = i,
            Action::End => {
                self.undo.clear();
                self.game.finish_round();
            }
            Action::Undo => {
                if let Some(g) = self.undo.pop() {
                    self.game = g
                }
            }
            Action::Restart => {
                self.undo.clear();
                self.game = Game::new(self.game.hills);
                self.selected = 5;
                self.exchange = 0;
            }
        }
    }
    fn button(
        &self,
        id: usize,
        text: impl Into<String>,
        action: Action,
        primary: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let enabled = match action {
            Action::Play(o) => self.game.check(o).is_ok(),
            Action::Undo => !self.undo.is_empty(),
            _ => true,
        };
        div()
            .id(("action", id))
            .flex_1()
            .min_w_0()
            .h(px(34.))
            .rounded_sm()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(if primary { GOLD } else { 0x233c49 }))
            .child(label(text, if primary { 0x15202a } else { PALE }, 13.))
            .when(!enabled, |d| d.opacity(0.48))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(move |d| d.bg(rgb(if primary { 0xffdfab } else { 0x355566 })))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.act(action);
                        cx.notify()
                    }))
            })
    }
}
impl Render for Table {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let g = &self.game;
        let last = g.finished();
        let round = g.round.min(ROUNDS);
        let storm = Game::storm(round);
        let next = Game::storm(round + 1);
        let sel = self.selected;
        let (route, lift) = if PORTS.contains(&sel) {
            g.dispatch(sel).unwrap_or_default()
        } else {
            (g.route_to(sel).unwrap_or_default(), false)
        };
        let narrow = f32::from(window.viewport_size().width) < 990.;
        let mut map = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(5.));
        for y in 0..WIDTH {
            let mut band = div().flex().gap(px(5.)).flex_1().min_h_0();
            for x in 0..WIDTH {
                let i = y * WIDTH + x;
                let port = PORTS.contains(&i);
                let hq = HQ.contains(&i);
                let owner = g.owner[i];
                let shut = i == storm;
                let kind = if port {
                    4
                } else if hq {
                    3
                } else {
                    good(i)
                };
                let ink = if shut {
                    GOLD
                } else if let Some(p) = owner {
                    [BLUE, RED][p]
                } else if port {
                    GOLD
                } else {
                    GOODS_INK[kind]
                };
                let bg = if shut {
                    0x583d28
                } else if let Some(p) = owner {
                    [0x153d56, 0x542f2d][p]
                } else if port {
                    0x443a28
                } else if g.hills[i] {
                    0x343835
                } else {
                    [0x233744, 0x193936, 0x353733][good(i)]
                };
                let title = if shut {
                    "Storm".into()
                } else if port {
                    format!("+{} pts", g.price(i))
                } else if let Some(p) = owner {
                    format!(
                        "{} {}",
                        SIDES[p].get_name(),
                        if hq { "HQ" } else { "depot" }
                    )
                } else {
                    GOODS[kind].into()
                };
                let note = if shut {
                    "Closed".into()
                } else if port {
                    manifest(g, i)
                } else if i == next && round < ROUNDS {
                    "Storm next".into()
                } else if owner.is_some() {
                    format!("+1 {}", GOODS[good(i)])
                } else if g.hills[i] {
                    "Ridge · 2 steel".into()
                } else {
                    "1 steel".into()
                };
                let border = if i == sel {
                    GOLD
                } else if route.contains(&i) {
                    BLUE
                } else if self.dispatched.is_some() && g.route.contains(&i) {
                    RED
                } else {
                    0x3c5054
                };
                band = band.child(
                    div()
                        .id(("sector", i))
                        .relative()
                        .overflow_hidden()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .bg(rgb(bg))
                        .border_1()
                        .border_color(rgb(border))
                        .when(i == sel, |d| d.border_2())
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|d| d.border_color(rgb(PALE)))
                        .child(board::survey(i, kind, g.hills[i], ink))
                        .child(
                            div()
                                .relative()
                                .size_full()
                                .p(px(if narrow { 7. } else { 10. }))
                                .flex()
                                .flex_col()
                                .justify_between()
                                .child(label(name(i), ink, 11.))
                                .child(
                                    div()
                                        .child(label(title, PALE, if narrow { 13. } else { 15. }))
                                        .child(label(
                                            note,
                                            if i == next { GOLD } else { MUTED },
                                            11.,
                                        )),
                                ),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.act(Action::Select(i));
                            cx.notify()
                        })),
                );
            }
            map = map.child(band);
        }
        let travel = self
            .dispatched
            .map(|t| t.elapsed().as_secs_f32() / 1.2)
            .filter(|&t| t < 1.);
        if travel.is_some() {
            window.request_animation_frame();
        }
        if !last {
            map = map.child(board::convoy(
                if travel.is_some() {
                    g.route.clone()
                } else {
                    route.clone()
                },
                travel,
            ));
        }
        let command = if PORTS.contains(&sel) {
            Order::Deliver(sel)
        } else {
            Order::Depot(sel)
        };
        let verb = match command {
            Order::Deliver(_) if lift => format!("Chinook lift  ·  +{} pts", g.price(sel)),
            Order::Deliver(_) => format!("Dispatch  ·  +{} pts", g.price(sel)),
            _ => format!("Build depot  ·  {} steel", g.cost(sel)),
        };
        let subtitle = if PORTS.contains(&sel) {
            format!(
                "{}{}  ·  {} toll",
                manifest(g, sel),
                if lift { " + 2 power" } else { "" },
                g.toll(&route)
            )
        } else if sel == storm {
            "No crossing or income this round".into()
        } else if g.owner[sel].is_some() {
            format!("Produces 1 {} each round", GOODS[good(sel)])
        } else {
            format!("Produces 1 {} per round", GOODS[good(sel)])
        };
        let mut panel = div()
            .w(px(288.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(16.))
            .rounded_md()
            .bg(rgb(0x10232f))
            .child(
                row()
                    .child(label("USA   /   Supplies", BLUE, 15.))
                    .child(label(
                        if g.actions == 1 {
                            "1 action".into()
                        } else {
                            format!("{} actions", g.actions)
                        },
                        GOLD,
                        13.,
                    )),
            );
        let mut stock = row();
        for (i, good) in GOODS.iter().enumerate() {
            stock = stock.child(div().child(label(*good, MUTED, 12.)).child(label(
                g.stock[0][i].to_string(),
                GOODS_INK[i],
                23.,
            )));
        }
        panel = panel.child(stock).child(div().h(px(1.)).bg(rgb(0x2a4350)));
        if last {
            let result = match g.score[0].cmp(&g.score[1]) {
                std::cmp::Ordering::Greater => "Victory",
                std::cmp::Ordering::Equal => "Draw",
                _ => "Defeat",
            };
            panel = panel
                .child(label(result, GOLD, 28.))
                .child(row().child(self.button(0, "Play again", Action::Restart, true, cx)));
        } else {
            let button_text = g.check(command).err().map_or(verb, str::to_owned);
            panel = panel
                .child(
                    div()
                        .child(label(format!("Sector {}", name(sel)), PALE, 16.))
                        .child(label(subtitle, MUTED, 12.)),
                )
                .child(row().child(self.button(0, button_text, Action::Play(command), true, cx)))
                .child(
                    row()
                        .child(self.button(1, "Salvage", Action::Play(Order::Salvage), false, cx))
                        .child(self.button(2, "Undo", Action::Undo, false, cx)),
                )
                .child(label("Salvage collects 1 steel and 1 fuel.", MUTED, 12.))
                .child(div().h(px(1.)).bg(rgb(0x2a4350)))
                .child(label("Offer China two for one", RED, 15.));
            let mut offer = row();
            let mut buy = row();
            for (i, good) in GOODS.iter().enumerate() {
                offer = offer.child(self.button(
                    10 + i,
                    format!("2 {good}"),
                    Action::Exchange(i),
                    self.exchange == i,
                    cx,
                ));
                if i != self.exchange {
                    buy = buy.child(self.button(
                        20 + i,
                        if g.stock[1][i] == 0 {
                            format!("No {good}")
                        } else {
                            format!("Get 1 {good}")
                        },
                        Action::Play(Order::Trade(self.exchange, i)),
                        false,
                        cx,
                    ));
                }
            }
            panel = panel.child(offer).child(buy);
        }
        let mut feed = div()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(3.));
        if g.log.is_empty() {
            feed=feed.child(div().text_size(px(13.)).line_height(px(19.)).text_color(rgb(MUTED))
                .child("Connect your HQ to a gold terminal through adjacent depots. Dispatch to score. Rival depots work too, but each pays them 1 power."));
        }
        for entry in &g.log {
            feed = feed.child(label(entry.clone(), MUTED, 12.));
        }
        panel = panel.child(feed).when(!last, |d| {
            d.child(row().child(self.button(3, "End turn   →", Action::End, g.actions == 0, cx)))
        });
        div()
            .size_full()
            .bg(rgb(0x08151e))
            .text_color(rgb(PALE))
            .p(px(22.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                row()
                    .child(div().child(label("SUPPLY LINES", GOLD, 23.)).child(label(
                        format!("{}   /   Round {} of {}", self.title, round, ROUNDS),
                        MUTED,
                        13.,
                    )))
                    .child(
                        row()
                            .gap(px(24.))
                            .child(label(format!("USA   {}", g.score[0]), BLUE, 19.))
                            .child(label(format!("China   {}", g.score[1]), RED, 19.)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(px(18.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(map)
                            .child(
                                row()
                                    .child(label(format!("Storm over {}", name(storm)), GOLD, 13.))
                                    .child(label(
                                        if round == ROUNDS {
                                            "Final round".into()
                                        } else {
                                            format!("Next round   →   {}", name(next))
                                        },
                                        MUTED,
                                        13.,
                                    )),
                            ),
                    )
                    .child(panel),
            )
    }
}

#[test]
fn opening_airlift_can_be_undone_until_the_rival_acts() {
    let (title, hills) = terrain::load(None).unwrap();
    let mut table = Table::new(title, hills);
    for i in [5, 0] {
        table.act(Action::Select(i));
        table.act(Action::Play(Order::Depot(i)));
    }
    let before = table.game.clone();
    table.act(Action::Select(2));
    table.act(Action::Play(Order::Deliver(2)));
    assert_eq!(table.game.score, [5, 0]);
    assert!(table.dispatched.is_some());
    table.act(Action::Undo);
    assert_eq!(table.game, before);
    assert!(table.dispatched.is_none());
    table.act(Action::Play(Order::Deliver(2)));
    table.act(Action::End);
    let round_two = table.game.clone();
    assert_eq!(round_two.round, 2);
    assert_eq!(round_two.actions, ACTIONS);
    table.act(Action::Undo);
    assert_eq!(table.game, round_two);
    table.act(Action::Restart);
    assert_eq!(table.game, Game::new(hills));
}
