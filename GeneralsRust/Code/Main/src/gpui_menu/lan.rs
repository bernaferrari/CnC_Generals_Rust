//! Native LAN setup and lobby. The game owns the connection and roster.
//! Only committed form values cross the menu boundary.
use super::*;
use gpui::{AnyElement, ClickEvent, Div, EntityInputHandler, ScrollHandle, component::Icon};
use std::net::Ipv4Addr;

pub(crate) const LAYOUT: &str = "gpui:lan";
const NAME: &str = "GPUI:Lan:Name";
const CHAT: &str = "GPUI:Lan:Chat";
// Matches the LAN lobby’s default UTF-8 payload limit even in offline builds.
const CHAT_LIMIT: usize = 100;
pub(super) const ADDRESS: &str = "GPUI:Lan:Address";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum LanPhase {
    #[default]
    Setup,
    Connecting,
    Hosting,
    Direct,
    Joined,
    Unavailable,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct LanPlayer {
    pub name: String,
    pub ready: bool,
    pub local: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct LanMap {
    pub name: String,
    pub players: usize,
    pub image: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct LanScreen {
    pub phase: LanPhase,
    pub name: String,
    pub address: String,
    pub status: String,
    pub players: Vec<LanPlayer>,
    pub messages: Vec<(String, String)>,
    pub maps: Vec<LanMap>,
    pub map: Option<usize>,
    pub can_start: bool,
    pub ready: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum LanAction {
    Host { name: String },
    Join { name: String, address: String },
    Direct { address: String },
    Chat(String),
    ToggleReady,
    SelectMap(usize),
    Start,
    Back,
}

impl LanAction {
    pub(super) fn element_id(&self) -> SharedString {
        match self {
            Self::Host { .. } => "lan-host".into(),
            Self::Join { .. } => "lan-join".into(),
            Self::Direct { .. } => "lan-direct".into(),
            Self::Chat(_) => "lan-chat".into(),
            Self::ToggleReady => "lan-ready".into(),
            Self::SelectMap(i) => format!("lan-map-{i}").into(),
            Self::Start => "lan-start".into(),
            Self::Back => "lan-back".into(),
        }
    }
}

pub(super) fn phase(screen: &MenuScreen) -> Option<LanPhase> {
    match screen.controls.first() {
        Some(MenuControl::Lan(lan)) => Some(lan.phase),
        _ => None,
    }
}

pub(super) fn affects_buttons(name: &str) -> bool {
    matches!(name, NAME | ADDRESS | CHAT)
}

pub(super) fn is_field(name: &str) -> bool {
    affects_buttons(name)
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 12 && !name.chars().any(char::is_control)
}

fn valid_address(address: &str) -> bool {
    address.parse::<Ipv4Addr>().is_ok_and(|ip| {
        !ip.is_loopback() && !ip.is_unspecified() && !ip.is_broadcast() && !ip.is_multicast()
    })
}

impl LanScreen {
    pub(crate) fn into_screen(self) -> MenuScreen {
        let mut controls = Vec::new();
        if self.phase == LanPhase::Setup {
            for (name, label, value, placeholder, max_bytes) in [
                (NAME, "Player name", &self.name, "Your name", 12),
                (
                    ADDRESS,
                    "Other player’s IP address",
                    &self.address,
                    "192.168.1.10",
                    64,
                ),
            ] {
                controls.push(MenuControl::Text(MenuText {
                    name: name.into(),
                    label: label.into(),
                    value: value.clone(),
                    placeholder: placeholder.into(),
                    enabled: true,
                    max_bytes,
                    validation: ValidationMode::None,
                }));
            }
        }
        if matches!(self.phase, LanPhase::Joined | LanPhase::Hosting) {
            controls.push(MenuControl::Text(MenuText {
                name: CHAT.into(),
                label: "Lobby chat".into(),
                value: String::new(),
                placeholder: "Message the lobby".into(),
                enabled: true,
                max_bytes: CHAT_LIMIT,
                validation: ValidationMode::None,
            }));
        }
        controls.insert(0, MenuControl::Lan(Box::new(self)));
        MenuScreen {
            layout: LAYOUT.into(),
            controls,
            shell_backdrop: None,
            shell_logo: None,
            campaign_emblems: Default::default(),
            frame_art: None,
            button_art: None,
            options: None,
            elapsed_seconds: None,
            save_mode: None,
            continue_save: None,
            current_save: None,
            save_error: None,
            capacity_warning: None,
        }
    }

    fn picks_map(&self) -> bool {
        matches!(self.phase, LanPhase::Hosting | LanPhase::Direct)
    }

    pub(crate) fn permits(&self, action: &LanAction) -> bool {
        match action {
            LanAction::Back => true,
            LanAction::Direct { address } => {
                self.phase == LanPhase::Setup && valid_address(address)
            }
            LanAction::Host { name } => self.phase == LanPhase::Setup && valid_name(name),
            LanAction::Join { name, address } => {
                self.phase == LanPhase::Setup && valid_name(name) && valid_address(address)
            }
            LanAction::Chat(text) => {
                matches!(self.phase, LanPhase::Hosting | LanPhase::Joined)
                    && !text.trim().is_empty()
                    && text.len() <= CHAT_LIMIT
                    && !text.chars().any(char::is_control)
            }
            LanAction::ToggleReady => {
                matches!(self.phase, LanPhase::Hosting | LanPhase::Joined)
                    && self.players.iter().any(|player| player.local)
                    && self.map.and_then(|index| self.maps.get(index)).is_some()
            }
            LanAction::SelectMap(i) => {
                self.picks_map()
                    && self
                        .maps
                        .get(*i)
                        .is_some_and(|map| map.players >= self.players.len().max(2))
            }
            LanAction::Start => {
                self.can_start
                    && self
                        .map
                        .is_some_and(|index| self.permits(&LanAction::SelectMap(index)))
            }
        }
    }
}

fn submit(view: &MenuView, action: LanAction, cx: &App) -> bool {
    if let Some(MenuControl::Lan(screen)) = view.frame.screen.controls.first()
        && screen.permits(&action)
    {
        activate(cx, view.frame.revision, MenuAction::Lan(action), Vec::new());
        return true;
    }
    false
}

fn field_value(view: &MenuView, field: &str, cx: &App) -> String {
    view.text_fields
        .get(field)
        .map(|input| input.read(cx).value().trim().to_owned())
        .unwrap_or_default()
}

fn chat_action(view: &MenuView, cx: &App) -> Option<LanAction> {
    let edit = view.text_fields.get(CHAT)?.read(cx).edit()?;
    let text = edit.value.trim();
    (!text.is_empty()).then(|| LanAction::Chat(text.into()))
}

fn send_chat(view: &MenuView, window: &mut Window, cx: &mut Context<MenuView>) {
    if let Some(action) = chat_action(view, cx)
        && submit(view, action, cx)
        && let Some(field) = view.text_fields.get(CHAT)
    {
        field.update(cx, |input, cx| {
            let end = input.value().encode_utf16().count();
            input.replace_text_in_range(Some(0..end), "", window, cx);
            input.focus_and_select(window, cx);
        });
    }
}

pub(super) fn submit_field(
    view: &MenuView,
    held: bool,
    window: &mut Window,
    cx: &mut Context<MenuView>,
) -> bool {
    if let Some(field) = view.text_fields.get(CHAT) {
        if !field.read(cx).can_submit(window) {
            return false;
        }
        if !held {
            send_chat(view, window, cx);
        }
        return true;
    }
    let Some(address) = view.text_fields.get(ADDRESS) else {
        return false;
    };
    if view
        .text_fields
        .get(NAME)
        .is_some_and(|field| field.read(cx).can_submit(window))
    {
        if !held {
            window.focus_next(cx);
        }
        return true;
    }
    if !address.read(cx).can_submit(window) {
        return false;
    }
    if !held {
        submit(
            view,
            LanAction::Join {
                name: field_value(view, NAME, cx),
                address: field_value(view, ADDRESS, cx),
            },
            cx,
        );
    }
    true
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0x9cb4cb))
        .child(text.into())
}

fn button(
    screen: &LanScreen,
    action: LanAction,
    label: &'static str,
    icon: &'static str,
    primary: bool,
    cx: &mut Context<MenuView>,
) -> AnyElement {
    let enabled = screen.permits(&action);
    div()
        .id(action.element_id())
        .role(gpui::accesskit::Role::Button)
        .aria_label(label.to_string())
        .flex()
        .items_center()
        .justify_center()
        .h(px(38.))
        .px_3()
        .gap_2()
        .border_1()
        .rounded_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .bg(rgb(if primary { 0xe6bc76 } else { 0x1b2e43 }))
        .border_color(rgb(if primary { 0xffdfa0 } else { 0x3d5871 }))
        .text_color(rgb(if primary { 0x101b27 } else { 0xe3edf6 }))
        .when(!enabled, |d| d.opacity(0.45))
        .when(enabled, |d| {
            d.tab_index(0)
                .cursor_pointer()
                .hover(move |d| d.bg(rgb(if primary { 0xffdc9a } else { 0x29455f })))
                .focus(|d| d.border_color(rgb(0xffffff)))
                .active(|d| d.opacity(0.8))
                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    submit(view, action.clone(), cx);
                }))
        })
        .child(Icon::default().path(icon).size(px(16.)))
        .child(label)
        .into_any_element()
}

fn section(narrow: bool) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .when(!narrow, |d| d.flex_1())
        .flex_shrink_0()
        .min_w(px(0.))
        .p_4()
        .rounded_md()
        .bg(rgb(0x102237))
        .border_1()
        .border_color(rgb(0x293e55))
}

fn setup(
    view: &MenuView,
    screen: &LanScreen,
    narrow: bool,
    cx: &mut Context<MenuView>,
) -> AnyElement {
    let name = field_value(view, NAME, cx);
    let address = field_value(view, ADDRESS, cx);
    let invalid = !address.is_empty() && !valid_address(&address);
    let invalid_name = !valid_name(&name);
    div().flex().flex_col().flex_shrink_0().gap_3()
        .child(div().flex().gap_3().when(narrow, |d| d.flex_col())
            .child(section(narrow)
                .child(caption("HOST A GAME").text_color(rgb(0xe6bc76)))
                .child(div().when(!narrow, |d| d.flex_1()).text_color(rgb(0xc0d3e3))
                    .child("Choose a battlefield and share your LAN address with the other players."))
                .child(div().flex().flex_col().gap_1()
                    .child(caption("YOUR NAME"))
                    .children(view.text_fields.get(NAME).cloned())
                    .when(invalid_name, |d| d.child(div().text_xs().text_color(rgb(0xf1ce91))
                        .child("Enter a player name up to 12 bytes long."))))
                .child(button(screen,LanAction::Host{name:name.clone()},"Host lobby","icons/flag.svg",true,cx)))
            .child(section(narrow)
                .child(caption("JOIN A GAME").text_color(rgb(0xe6bc76)))
                .child(div().when(!narrow, |d| d.flex_1()).text_color(rgb(0xc0d3e3))
                    .child("Use the host’s LAN address to join the lobby with your player name."))
                .child(div().flex().flex_col().gap_1()
                    .child(caption("HOST IP ADDRESS"))
                    .children(view.text_fields.get(ADDRESS).cloned())
                    .when(invalid, |d| d.child(div().text_xs().text_color(rgb(0xf1ce91))
                        .child("Use an IPv4 address without a port."))))
                .child(button(screen, LanAction::Join {name,address:address.clone()}, "Join lobby", "icons/arrow-right.svg", true, cx))))
        .child(div().flex().gap_3().items_center().when(narrow, |d|d.flex_col().items_start())
            .child(div().flex_1().text_xs().text_color(rgb(0xacc2d7)).child("For a manual match without a lobby, enter the other player’s address above."))
            .child(button(screen,LanAction::Direct {address},"Direct 1v1","icons/play.svg",false,cx)))
        .into_any_element()
}

fn map_target(screen: &LanScreen, columns: usize, key: &str) -> Option<usize> {
    let mut available =
        (0..screen.maps.len()).filter(|&i| screen.permits(&LanAction::SelectMap(i)));
    match key {
        "home" => available.next(),
        "end" => available.next_back(),
        "left" => available.rfind(|&i| screen.map.is_none_or(|m| i < m)),
        "right" => available.find(|&i| screen.map.is_none_or(|m| i > m)),
        "up" => available.rfind(|&i| {
            screen
                .map
                .is_none_or(|m| i < m && i % columns == m % columns)
        }),
        "down" => available.find(|&i| {
            screen
                .map
                .is_none_or(|m| i > m && i % columns == m % columns)
        }),
        _ => None,
    }
}

// Each tile has a 20 px title, 16 px padding and two 1 px borders.
// Count complete rows including the 8 px gutters and gallery focus outline.
fn gallery_size(viewport: f32) -> (f32, f32) {
    let space = (viewport - 424.).clamp(182., 470.);
    let rows = if space >= 342. { 3. } else { 2. };
    let preview = ((space + 6.) / rows - 46.).floor().min(110.);
    (rows * (preview + 46.) - 6., preview)
}

fn lobby(
    screen: &LanScreen,
    narrow: bool,
    window: &mut Window,
    cx: &mut Context<MenuView>,
) -> AnyElement {
    let current = screen.map.and_then(|i| screen.maps.get(i));
    let mut maps = section(narrow).child(caption("BATTLEFIELD"));
    if screen.picks_map() {
        let columns = match f32::from(window.viewport_size().width) {
            w if w >= 904. => 3,
            w if w < 404. => 1,
            _ => 2,
        };
        let (height, preview) = gallery_size(f32::from(window.viewport_size().height));
        let scroll = window
            .use_keyed_state("lan-map-scroll", cx, |_, _| ScrollHandle::default())
            .read(cx)
            .clone();
        let keyboard_scroll = scroll.clone();
        let mut choices = div()
            .flex()
            .flex_col()
            .gap_2()
            .h(px(height))
            .id("lan-maps")
            .track_scroll(&scroll)
            .overflow_y_scroll()
            .tab_index(0)
            .role(gpui::accesskit::Role::ListBox)
            .aria_label("Choose a battlefield with the arrow keys".to_string())
            .border_1()
            .border_color(rgba(0))
            .focus_visible(|d| d.border_color(rgb(0xe6bc76)))
            .on_key_down(
                cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
                    if let Some(MenuControl::Lan(page)) = view.frame.screen.controls.first()
                        && let Some(index) = map_target(page, columns, &event.keystroke.key)
                    {
                        keyboard_scroll.scroll_to_item(index / columns);
                        submit(view, LanAction::SelectMap(index), cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }),
            );
        for (row_index, pair) in screen.maps.chunks(columns).enumerate() {
            let mut row = div().flex().flex_shrink_0().gap_2();
            for (column, map) in pair.iter().enumerate() {
                let index = row_index * columns + column;
                let action = LanAction::SelectMap(index);
                let selected = screen.map == Some(index);
                let name = skirmish::map_label(&map.name).0;
                let label = format!("{name} ({})", map.players);
                let tile =
                    skirmish::map_tile_with_height(&label, map.image.as_deref(), selected, preview)
                        .flex_1()
                        .id(action.element_id())
                        .role(gpui::accesskit::Role::ListBoxOption)
                        .aria_label(format!("{name} · {} players", map.players))
                        .aria_selected(selected);
                row = row.child(if screen.permits(&action) {
                    tile.cursor_pointer()
                        .hover(|d| d.border_color(rgb(0xffdd9a)).bg(rgb(0x1d3449)))
                        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                            submit(view, LanAction::SelectMap(index), cx);
                        }))
                } else {
                    tile.opacity(0.4)
                });
            }
            for _ in pair.len()..columns {
                row = row.child(div().flex_1());
            }
            choices = choices.child(row);
        }
        maps = maps.child(div().relative().child(choices).vertical_scrollbar(&scroll));
    } else if let Some(map) = current {
        let label = format!("{} ({})", skirmish::map_label(&map.name).0, map.players);
        maps = maps.child(skirmish::map_tile(&label, map.image.as_deref(), false));
    } else {
        maps = maps.child("Waiting for the host to choose a map");
    }
    let roster = section(true).when(!narrow, |d| d.w(px(244.)))
        .when(screen.phase == LanPhase::Direct, |d| {
            d.child(caption("MATCH SETUP"))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(rgb(0xf1ce91)).child(screen.status.clone()))
                .child(div().text_color(rgb(0xc0d3e3)).child("Choose the same map on both computers and compare match codes. If they match, both players press Start game."))
                .child(div().w_full().h(px(1.)).bg(rgb(0x293e55)))
        })
        .child(caption(format!("PLAYERS   ·   {}", screen.players.len())))
        .children(screen.players.iter().map(|player| {
            let color = if player.ready { 0x78d7ae } else { 0xe6bc76 };
            div()
                .flex()
                .items_center()
                .gap_2()
                .min_h(px(32.))
                .border_l_2()
                .border_color(if player.local { rgba(0xf4cd83ff) } else { rgba(0) })
                .pl_2()
                .when(player.local, |d| d.text_color(rgb(0xffdc99)).font_weight(FontWeight::SEMIBOLD))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .child(player.name.clone()),
                )
                .when(screen.phase != LanPhase::Direct, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(rgb(color))
                            .child(if player.ready { "Ready" } else { "Waiting" }),
                    )
                })
        }));
    div()
        .flex()
        .flex_shrink_0()
        .gap_3()
        .when(narrow, |d| d.flex_col())
        .child(roster)
        .child(maps)
        .into_any_element()
}

fn chat(
    view: &MenuView,
    screen: &LanScreen,
    window: &mut Window,
    cx: &mut Context<MenuView>,
) -> AnyElement {
    let can_send = chat_action(view, cx).is_some_and(|action| screen.permits(&action));
    let lines = if f32::from(window.viewport_size().height) < 640. {
        2.
    } else {
        3.
    };
    let state = window.use_keyed_state("lan-chat-scroll", cx, |_, _| {
        (ScrollHandle::default(), 0, None)
    });
    let scroll = state.update(cx, |(scroll, count, latest), _| {
        if *count != screen.messages.len() || latest.as_ref() != screen.messages.last() {
            *count = screen.messages.len();
            *latest = screen.messages.last().cloned();
            scroll.scroll_to_bottom();
        }
        scroll.clone()
    });
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap_2()
        .when(!screen.messages.is_empty(), |body| {
            // A scrollbar inside the scrolling content moves with the messages.
            // Keep the thumb in a stationary layer over the viewport.
            body.child(
                div()
                    .relative()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .line_height(px(22.))
                            .max_h(px(lines * 22.))
                            .pr_3()
                            .id("lan-chat-history")
                            .track_scroll(&scroll)
                            .overflow_y_scroll()
                            .children(screen.messages.iter().map(|(name, message)| {
                                div()
                                    .flex()
                                    .flex_shrink_0()
                                    .gap_2()
                                    .items_start()
                                    .child(
                                        caption(name.clone()).line_height(px(22.)).flex_shrink_0(),
                                    )
                                    .child(div().flex_1().min_w(px(0.)).child(message.clone()))
                            })),
                    )
                    .vertical_scrollbar(&scroll),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .children(view.text_fields.get(CHAT).cloned()),
                )
                .child(
                    div()
                        .id("lan-send")
                        .role(gpui::accesskit::Role::Button)
                        .aria_label("Send message".to_string())
                        .size(px(40.))
                        .flex_shrink_0()
                        .rounded_sm()
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(rgb(if can_send { 0xffdfa0 } else { 0x344c63 }))
                        .bg(rgb(if can_send { 0xe6bc76 } else { 0x13243b }))
                        .text_color(rgb(if can_send { 0x101b27 } else { 0x819bb4 }))
                        .when(can_send, |d| {
                            d.tab_index(0)
                                .cursor_pointer()
                                .hover(|d| d.bg(rgb(0xffdc9a)))
                                .focus_visible(|d| d.border_color(rgb(0xffffff)))
                                .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                                    send_chat(view, window, cx)
                                }))
                        })
                        .child(Icon::default().path("icons/send.svg").size(px(18.))),
                ),
        )
        .into_any_element()
}

pub(super) fn render(
    view: &MenuView,
    screen: &LanScreen,
    window: &mut Window,
    cx: &mut Context<MenuView>,
) -> AnyElement {
    let size = window.viewport_size();
    let width =
        (f32::from(size.width) - 32.).clamp(280., if screen.picks_map() { 924. } else { 820. });
    let narrow = width < 610.;
    let playing = matches!(screen.phase, LanPhase::Hosting | LanPhase::Joined);
    let title = match screen.phase {
        LanPhase::Setup | LanPhase::Unavailable => "Local network",
        LanPhase::Connecting => "Connecting…",
        LanPhase::Direct => "Direct 1v1",
        LanPhase::Hosting => "Host lobby",
        LanPhase::Joined => "Game lobby",
    };
    let mut content = div()
        .flex()
        .flex_col()
        .gap_4()
        .p_4()
        .overflow_y_scrollbar()
        .id("lan-content")
        .min_h(px(0.));
    if !screen.status.is_empty() && screen.phase != LanPhase::Direct {
        content = content.child(
            div()
                .text_sm()
                .text_color(rgb(0xf1ce91))
                .child(screen.status.clone()),
        );
    }
    content = match screen.phase {
        LanPhase::Setup => content.child(setup(view, screen, narrow, cx)),
        LanPhase::Direct | LanPhase::Hosting | LanPhase::Joined => {
            content.child(lobby(screen, narrow, window, cx))
        }
        LanPhase::Unavailable | LanPhase::Connecting => content,
    };
    let back = match screen.phase {
        LanPhase::Connecting => "Cancel",
        LanPhase::Hosting | LanPhase::Joined => "Leave",
        _ => "Back",
    };
    let mut footer = div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .flex_wrap()
        .gap_2()
        .p_4()
        .border_t_1()
        .border_color(rgb(0x2d425a))
        .child(button(
            screen,
            LanAction::Back,
            back,
            "icons/arrow-left.svg",
            false,
            cx,
        ))
        .child(div().flex_1());
    if playing {
        footer = footer.child(button(
            screen,
            LanAction::ToggleReady,
            if screen.ready { "Not ready" } else { "Ready" },
            "icons/check.svg",
            screen.phase == LanPhase::Joined,
            cx,
        ));
    }
    if screen.picks_map() {
        footer = footer.child(button(
            screen,
            LanAction::Start,
            "Start game",
            "icons/play.svg",
            true,
            cx,
        ));
    }
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x030c17ad))
        .child(
            div()
                .flex()
                .flex_col()
                .w(px(width))
                .max_h(px((f32::from(size.height) - 32.).max(180.)))
                .bg(rgb(0x0b1929))
                .rounded_lg()
                .border_1()
                .border_color(rgb(0x42627e))
                .overflow_hidden()
                .text_sm()
                .text_color(rgb(0xe5eff7))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .p_4()
                        .flex_shrink_0()
                        .flex_wrap()
                        .border_b_1()
                        .border_color(rgb(0x2d425a))
                        .child(
                            Icon::default()
                                .path("icons/globe.svg")
                                .size(px(22.))
                                .text_color(rgb(0xe6bc76)),
                        )
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(div().flex_1())
                        .children(
                            ((playing || screen.phase == LanPhase::Direct)
                                && !screen.address.is_empty())
                            .then(|| {
                                caption(if screen.phase == LanPhase::Direct {
                                    format!("Peer   {}", screen.address)
                                } else {
                                    screen.address.clone()
                                })
                            }),
                        ),
                )
                .child(content)
                .when(playing, |panel| {
                    // Keep the composer accessible while the roster and maps scroll.
                    panel.child(
                        div()
                            .flex_shrink_0()
                            .px_4()
                            .pb_4()
                            .child(chat(view, screen, window, cx)),
                    )
                })
                .child(footer),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lobby_join_requires_a_valid_player_and_unicast_ipv4() {
        let screen = LanScreen::default();
        let join = |name: &str, address: &str| LanAction::Join {
            name: name.into(),
            address: address.into(),
        };
        assert!(screen.permits(&join("Comandante", "192.168.1.20")));
        assert!(screen.permits(&join("指揮官", "192.168.1.2")));
        for name in ["  ", "abcdefghijklm", "小小小小小", "bad\nname"] {
            assert!(!screen.permits(&join(name, "192.168.1.20")));
            assert!(!screen.permits(&LanAction::Host { name: name.into() }));
        }
        for address in [
            "",
            "localhost",
            "127.0.0.1",
            "127.0.0.1:8086",
            "0.0.0.0",
            "224.0.0.5",
            "255.255.255.255",
        ] {
            assert!(!screen.permits(&join("Alex", address)));
        }
    }

    #[test]
    fn lobby_map_selection_and_start_follow_host_authority() {
        let mut screen = LanScreen {
            phase: LanPhase::Hosting,
            players: vec![LanPlayer::default(); 3],
            maps: [2, 4]
                .map(|players| LanMap {
                    players,
                    ..Default::default()
                })
                .into(),
            map: Some(1),
            ..Default::default()
        };
        assert!(!screen.permits(&LanAction::SelectMap(0)));
        assert!(screen.permits(&LanAction::SelectMap(1)));
        assert!(!screen.permits(&LanAction::SelectMap(2)));
        assert!(!screen.permits(&LanAction::Start));
        screen.can_start = true;
        assert!(screen.permits(&LanAction::Start));
        screen.phase = LanPhase::Joined;
        assert!(!screen.permits(&LanAction::Start));
        assert!(!screen.permits(&LanAction::SelectMap(1)));
        assert!(!screen.permits(&LanAction::ToggleReady));
        screen.players[0].local = true;
        assert!(screen.permits(&LanAction::ToggleReady));
        screen.map = None;
        assert!(!screen.permits(&LanAction::ToggleReady));
        screen.phase = LanPhase::Connecting;
        assert!(!screen.permits(&LanAction::ToggleReady));
        assert!(screen.permits(&LanAction::Back));
    }

    #[test]
    fn direct_play_requires_only_a_valid_peer_and_omits_lobby_actions() {
        let mut screen = LanScreen::default();
        assert!(!screen.permits(&LanAction::Direct {
            address: String::new()
        }));
        assert!(screen.permits(&LanAction::Direct {
            address: "192.168.1.34".into()
        }));
        screen.phase = LanPhase::Direct;
        screen.maps.push(LanMap {
            players: 2,
            ..Default::default()
        });
        assert!(screen.permits(&LanAction::SelectMap(0)));
        screen.can_start = true;
        assert!(!screen.permits(&LanAction::Start));
        screen.map = Some(0);
        assert!(screen.permits(&LanAction::Start));
        assert!(!screen.permits(&LanAction::ToggleReady));
        assert!(!screen.permits(&LanAction::Chat("Hello".into())));
    }

    #[test]
    fn lobby_chat_respects_phase_and_utf8_payload_size() {
        let mut screen = LanScreen::default();
        let message = LanAction::Chat("é".repeat(50));
        assert!(!screen.permits(&message));
        for phase in [LanPhase::Joined, LanPhase::Hosting] {
            screen.phase = phase;
            assert!(screen.permits(&message));
            for bad in ["  ".to_owned(), "é".repeat(51), "a\nb".to_owned()] {
                assert!(!screen.permits(&LanAction::Chat(bad)));
            }
        }
    }

    #[test]
    fn gallery_fits_whole_rows_at_every_window_height() {
        for height in 400..=2160 {
            let (total, preview) = gallery_size(height as f32);
            let rows = (total + 6.) / (preview + 46.);
            assert!(rows == 2. || rows == 3.);
            assert!((48. ..=110.).contains(&preview));
        }
    }

    #[test]
    fn map_navigation_skips_ineligible_maps_and_stops_at_edges() {
        let mut screen = LanScreen {
            phase: LanPhase::Hosting,
            players: vec![LanPlayer::default(); 3],
            maps: [2, 4, 2, 4]
                .map(|players| LanMap {
                    players,
                    ..Default::default()
                })
                .into(),
            map: Some(1),
            ..Default::default()
        };
        assert_eq!(map_target(&screen, 3, "right"), Some(3));
        assert_eq!(map_target(&screen, 3, "down"), None);
        assert_eq!(map_target(&screen, 2, "up"), None);
        assert_eq!(map_target(&screen, 2, "down"), Some(3));
        screen.map = Some(3);
        assert_eq!(map_target(&screen, 2, "down"), None);
        assert_eq!(map_target(&screen, 2, "up"), Some(1));
        assert_eq!(map_target(&screen, 2, "home"), Some(1));
        assert_eq!(map_target(&screen, 2, "end"), Some(3));
        screen.phase = LanPhase::Joined;
        assert_eq!(map_target(&screen, 2, "home"), None);
    }

    #[test]
    fn setup_inputs_are_local_and_every_lan_page_can_go_back() {
        for page in [
            LanPhase::Setup,
            LanPhase::Direct,
            LanPhase::Hosting,
            LanPhase::Joined,
            LanPhase::Connecting,
            LanPhase::Unavailable,
        ] {
            let screen = LanScreen {
                phase: page,
                ..Default::default()
            }
            .into_screen();
            assert_eq!(phase(&screen), Some(page));
            assert_eq!(
                screen.escape_action(),
                Some(MenuAction::Lan(LanAction::Back))
            );
            let inputs = screen
                .controls
                .iter()
                .filter(
                    |control| matches!(control, MenuControl::Text(text) if is_field(&text.name)),
                )
                .count();
            assert_eq!(
                inputs,
                match page {
                    LanPhase::Setup => 2,
                    LanPhase::Joined | LanPhase::Hosting => 1,
                    _ => 0,
                }
            );
            let bytes = serde_json::to_vec(&screen).unwrap();
            assert_eq!(
                serde_json::from_slice::<MenuScreen>(&bytes).unwrap(),
                screen
            );
        }
    }
}
