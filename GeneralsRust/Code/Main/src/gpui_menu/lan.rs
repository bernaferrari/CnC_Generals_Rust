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
    matches!(name, NAME | ADDRESS)
}

pub(super) fn is_field(name: &str) -> bool {
    name == CHAT || affects_buttons(name)
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 16
        && name.chars().count() <= 12
        && !name.chars().any(char::is_control)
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
                (NAME, "Player name", &self.name, "Your name", 16),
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
                placeholder: "Message the lobby · Enter to send".into(),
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
        if !held && submit(view, LanAction::Chat(field_value(view, CHAT, cx)), cx) {
            field.update(cx, |input, cx| {
                let end = input.value().encode_utf16().count();
                input.replace_text_in_range(Some(0..end), "", window, cx);
            });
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
            LanAction::Direct {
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
    let hint = if !name.is_empty() && !valid_name(&name) {
        "Use 1–12 characters, up to 16 bytes."
    } else {
        "To join, enter the host’s IP in the address field. Players and maps may not always sync."
    };
    div().flex().flex_shrink_0().gap_3()
        .when(narrow, |d| d.flex_col())
        .child(section(narrow)
            .child(caption("DIRECT 1v1").text_color(rgb(0xe6bc76)))
            .child(div().when(!narrow, |d| d.flex_1()).text_color(rgb(0xc0d3e3))
                .child("Connect two computers on the same network. Each player enters the other’s address."))
            .child(div().flex().flex_col().gap_1()
                .child(caption("OTHER PLAYER’S IP ADDRESS"))
                .children(view.text_fields.get(ADDRESS).cloned())
                .when(invalid, |d| d.child(div().text_xs().text_color(rgb(0xf1ce91))
                    .child("Use an IPv4 address without a port."))))
            .child(button(screen, LanAction::Direct { address: address.clone() }, "Set up 1v1", "icons/play.svg", true, cx)))
        .child(section(narrow)
            .child(caption("LAN LOBBY   ·   EXPERIMENTAL"))
            .child(div().when(!narrow, |d| d.flex_1()).text_color(rgb(0xc0d3e3)).child(hint))
            .child(div().flex().flex_col().gap_1().child(caption("PLAYER NAME"))
                .children(view.text_fields.get(NAME).cloned()))
            .child(div().flex().gap_2().flex_wrap()
                .child(button(screen, LanAction::Host { name: name.clone() }, "Host lobby", "icons/flag.svg", false, cx))
                .child(button(screen, LanAction::Join {name, address}, "Join lobby", "icons/arrow-right.svg", false, cx))))
        .into_any_element()
}

fn map_target(screen: &LanScreen, key: &str) -> Option<usize> {
    let mut available =
        (0..screen.maps.len()).filter(|&i| screen.permits(&LanAction::SelectMap(i)));
    match key {
        "home" => available.next(),
        "end" => available.next_back(),
        "up" => available.rfind(|&i| screen.map.is_none_or(|m| i < m)),
        "down" => available.find(|&i| screen.map.is_none_or(|m| i > m)),
        _ => None,
    }
}

fn lobby(
    screen: &LanScreen,
    narrow: bool,
    window: &mut Window,
    cx: &mut Context<MenuView>,
) -> AnyElement {
    let current = screen.map.and_then(|i| screen.maps.get(i));
    let mut maps = section(narrow).child(caption("BATTLEFIELD"));
    if let Some(map) = current {
        maps = maps.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .children(map.image.as_deref().map(|path| {
                    img(path)
                        .w(px(72.))
                        .h(px(60.))
                        .rounded_sm()
                        .object_fit(ObjectFit::Cover)
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .gap_1()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(skirmish::map_label(&map.name).0.to_owned()),
                        )
                        .child(caption(format!("{} players", map.players))),
                ),
        );
    } else {
        maps = maps.child(if screen.picks_map() {
            "Choose an installed map"
        } else {
            "Waiting for the host to choose a map"
        });
    }
    if screen.picks_map() {
        let scroll = window
            .use_keyed_state("lan-map-scroll", cx, |_, _| ScrollHandle::default())
            .read(cx)
            .clone();
        let mut choices = div()
            .flex()
            .flex_col()
            .gap_1()
            .h(px(154.))
            .relative()
            .vertical_scrollbar(&scroll)
            .id("lan-maps")
            .track_scroll(&scroll)
            .overflow_y_scroll()
            .tab_index(0)
            .aria_label("Choose a map with the up and down arrows".to_string())
            .border_1()
            .border_color(rgba(0))
            .focus(|d| d.border_color(rgb(0xe6bc76)))
            .on_key_down(
                cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
                    if let Some(MenuControl::Lan(page)) = view.frame.screen.controls.first()
                        && let Some(index) = map_target(page, &event.keystroke.key)
                    {
                        scroll.scroll_to_item(index);
                        submit(view, LanAction::SelectMap(index), cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }),
            );
        for (index, map) in screen.maps.iter().enumerate() {
            let action = LanAction::SelectMap(index);
            let selected = screen.map == Some(index);
            let enabled = screen.permits(&action);
            choices = choices.child(
                div()
                    .id(action.element_id())
                    .role(gpui::accesskit::Role::Button)
                    .aria_label(format!(
                        "{} · {} players",
                        skirmish::map_label(&map.name).0,
                        map.players
                    ))
                    .flex()
                    .items_center()
                    .min_h(px(32.))
                    .px_2()
                    .gap_2()
                    .rounded_sm()
                    .border_1()
                    .bg(rgb(if selected { 0x283a4b } else { 0x102237 }))
                    .border_color(rgba(if selected { 0xe6bc7699 } else { 0x00000000 }))
                    .when(!enabled, |d| d.opacity(0.4))
                    .when(enabled, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(rgb(0x253c52)))
                            .focus(|d| d.border_color(rgb(0xe6bc76)))
                            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                                submit(view, LanAction::SelectMap(index), cx);
                            }))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .child(skirmish::map_label(&map.name).0.to_owned()),
                    )
                    .child(caption(format!("{}P", map.players))),
            );
        }
        maps = maps.child(choices);
    }
    let roster = section(narrow)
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
                .min_h(px(24.))
                .when(screen.phase != LanPhase::Direct, |d| {
                    d.child(div().size(px(7.)).rounded_full().bg(rgb(color)))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .child(player.name.clone()),
                )
                .children(player.local.then(|| caption("YOU")))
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
            body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .max_h(px(76.))
                    .relative()
                    .vertical_scrollbar(&scroll)
                    .id("lan-chat-history")
                    .track_scroll(&scroll)
                    .overflow_y_scroll()
                    .children(screen.messages.iter().map(|(name, message)| {
                        div()
                            .flex()
                            .flex_shrink_0()
                            .gap_2()
                            .items_start()
                            .child(caption(name.clone()).flex_shrink_0())
                            .child(div().flex_1().min_w(px(0.)).child(message.clone()))
                    })),
            )
        })
        .children(view.text_fields.get(CHAT).cloned())
        .into_any_element()
}

pub(super) fn render(
    view: &MenuView,
    screen: &LanScreen,
    window: &mut Window,
    cx: &mut Context<MenuView>,
) -> AnyElement {
    let size = window.viewport_size();
    let width = (f32::from(size.width) - 32.).clamp(280., 820.);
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
        LanPhase::Direct => content.child(lobby(screen, narrow, window, cx)),
        LanPhase::Hosting | LanPhase::Joined => content
            .child(lobby(screen, narrow, window, cx))
            .child(chat(view, screen, window, cx)),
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
        for name in ["  ", "abcdefghijklm", "小小小小小小", "bad\nname"] {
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
        assert_eq!(map_target(&screen, "up"), None);
        assert_eq!(map_target(&screen, "down"), Some(3));
        screen.map = Some(3);
        assert_eq!(map_target(&screen, "down"), None);
        assert_eq!(map_target(&screen, "up"), Some(1));
        assert_eq!(map_target(&screen, "home"), Some(1));
        assert_eq!(map_target(&screen, "end"), Some(3));
        screen.phase = LanPhase::Joined;
        assert_eq!(map_target(&screen, "home"), None);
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
