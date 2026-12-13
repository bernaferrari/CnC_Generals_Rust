//! Native LAN menu adapter. The engine owns the setup and starts the same
//! live session as the original menu. Network I/O never runs on the GPUI thread.
use super::CnCGameEngine;
use crate::gpui_menu::{
    MenuScreen,
    lan::{LanAction, LanPhase, LanScreen},
};

#[derive(Default)]
pub(super) struct LanLobby {
    pub(super) screen: Option<LanScreen>,
    #[cfg(feature = "network")]
    session: Option<backend::Session>,
    #[cfg(feature = "network")]
    pub(super) maps: Vec<backend::Map>,
    #[cfg(feature = "network")]
    pub(super) direct_code: Option<u32>,
}

#[cfg(feature = "network")]
impl LanLobby {
    fn setup_status() -> String {
        match game_network::utils::NetworkUtils::get_local_ip() {
            Some(std::net::IpAddr::V4(ip)) if !ip.is_loopback() => {
                format!("Your LAN address is {ip}")
            }
            _ => "No local IPv4 address found.".into(),
        }
    }

    fn return_to_setup(&mut self, status: String) {
        self.session = None;
        self.direct_code = None;
        if let Some(screen) = &mut self.screen {
            screen.phase = LanPhase::Setup;
            screen.status = status;
            screen.players.clear();
            screen.messages.clear();
            screen.ready = false;
            screen.can_start = false;
            screen.map = None;
        }
    }
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn open_lan(&mut self) -> Result<(), String> {
        let mut lobby = LanLobby::default();
        #[cfg(feature = "network")]
        {
            let cache = self.ensure_receiving_map_cache();
            let maps = {
                let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                cache.update_cache();
                cache.iter_maps()
            };
            lobby.maps = maps
                .into_iter()
                .filter_map(|(path, meta)| {
                    // Only advertise packaged maps. Never open a path supplied by a peer.
                    if !meta.is_multiplayer
                        || !(2..=8).contains(&meta.num_players)
                        || !path.starts_with("maps/")
                        || path.contains("shellmap")
                    {
                        return None;
                    }
                    let name = meta.display_name.as_str().trim().to_owned();
                    Some(backend::Map {
                        name: if name.is_empty() {
                            super::gallery_map_label(&self.game_client, &path)
                        } else {
                            name
                        },
                        path,
                        capacity: meta.num_players as usize,
                        crc: meta.crc,
                    })
                })
                .collect();
            lobby.maps.sort_by(|a, b| {
                (a.capacity, &a.name, &a.path).cmp(&(b.capacity, &b.name, &b.path))
            });
            let mut name = game_client::gui::LanPreferences::new().get_user_name();
            name.retain(|c| !c.is_control());
            name = name.trim().chars().take(12).collect();
            while name.len() > 16 {
                name.pop();
            }
            let mut screen = LanScreen {
                name: if name.is_empty() {
                    "Player".into()
                } else {
                    name
                },
                status: LanLobby::setup_status(),
                ..Default::default()
            };
            if lobby.maps.is_empty() {
                screen.phase = LanPhase::Unavailable;
                screen.status = "No multiplayer maps were found in the game installation.".into();
            } else {
                screen.maps = lobby
                    .maps
                    .iter()
                    .map(|m| crate::gpui_menu::lan::LanMap {
                        name: m.name.clone(),
                        players: m.capacity,
                        image: None,
                    })
                    .collect();
            }
            lobby.screen = Some(screen);
        }
        #[cfg(not(feature = "network"))]
        {
            lobby.screen = Some(LanScreen {
                phase: LanPhase::Unavailable,
                status: "LAN play requires a build with the network feature enabled.".into(),
                ..Default::default()
            });
        }
        self.gpui_menu.as_mut().ok_or("GPUI menu is closed")?.lan = lobby;
        Ok(())
    }

    pub(in crate::cnc_game_engine) fn lan_screen(&self) -> Option<MenuScreen> {
        self.gpui_menu
            .as_ref()?
            .lan
            .screen
            .clone()
            .map(LanScreen::into_screen)
    }

    pub(in crate::cnc_game_engine) fn handle_lan(
        &mut self,
        action: &LanAction,
    ) -> Result<(), String> {
        let lobby = &mut self.gpui_menu.as_mut().ok_or("GPUI menu is closed")?.lan;
        if matches!(action, LanAction::Back) {
            #[cfg(feature = "network")]
            if lobby.screen.as_ref().is_some_and(|s| {
                matches!(
                    s.phase,
                    LanPhase::Direct | LanPhase::Hosting | LanPhase::Joined | LanPhase::Connecting
                )
            }) {
                lobby.return_to_setup(LanLobby::setup_status());
                return Ok(());
            }
            *lobby = LanLobby::default();
            return Ok(());
        }
        let Some(screen) = lobby.screen.as_mut().filter(|s| s.permits(action)) else {
            return Ok(());
        };
        #[cfg(feature = "network")]
        if matches!(action, LanAction::Direct { .. }) || screen.phase == LanPhase::Direct {
            return self.handle_direct(action);
        }
        #[cfg(feature = "network")]
        match action {
            LanAction::Host { name } | LanAction::Join { name, .. } => {
                screen.name = name.trim().to_owned();
                let host = if let LanAction::Join { address, .. } = action {
                    screen.address = address.clone();
                    Some(address.parse().map_err(|_| "Invalid host address")?)
                } else {
                    None
                };
                match backend::Session::connect(screen.name.clone(), host, lobby.maps.clone()) {
                    Ok(session) => {
                        let mut prefs = game_client::gui::LanPreferences::new();
                        if prefs.get_user_name() != screen.name {
                            prefs.set_user_name(screen.name.clone());
                            prefs.write();
                        }
                        lobby.session = Some(session);
                        screen.phase = LanPhase::Connecting;
                        screen.status = if host.is_some() {
                            "Connecting to host…"
                        } else {
                            "Opening lobby…"
                        }
                        .into();
                    }
                    Err(error) => screen.status = error,
                }
            }
            _ => {
                if let Some(session) = &lobby.session {
                    session.send(action.clone())?;
                    screen.can_start = false;
                }
            }
        }
        #[cfg(not(feature = "network"))]
        let _ = screen;
        Ok(())
    }

    pub(in crate::cnc_game_engine) fn tick_lan(&mut self) -> Result<(), String> {
        #[cfg(feature = "network")]
        {
            let Some(menu) = self.gpui_menu.as_mut() else {
                return Ok(());
            };
            let lobby = &mut menu.lan;
            let (Some(session), Some(screen)) = (&lobby.session, &mut lobby.screen) else {
                return Ok(());
            };
            let Some(update) = session.poll() else {
                return Ok(());
            };
            let result = match update {
                Ok(backend::Update::Lobby(view, messages)) => {
                    screen.messages = messages;
                    view.apply(screen);
                    self.refresh_lan_preview();
                    return Ok(());
                }
                Ok(backend::Update::Launch(setup)) => self.launch_lan(*setup),
                Err(error) => Err(error),
            };
            if let Some(menu) = self.gpui_menu.as_mut() {
                if let Err(error) = result {
                    menu.lan.return_to_setup(error);
                } else {
                    menu.lan = LanLobby::default();
                }
            }
        }
        Ok(())
    }

    #[cfg(feature = "network")]
    pub(super) fn refresh_lan_preview(&mut self) {
        let Some(menu) = self.gpui_menu.as_mut() else {
            return;
        };
        menu.ensure_art_cache();
        let Some(screen) = menu.lan.screen.as_mut() else {
            return;
        };
        let (Some(i), Some(cache)) = (screen.map, menu.menu_artwork.as_mut()) else {
            return;
        };
        let (Some(map), Some(card)) = (menu.lan.maps.get(i), screen.maps.get_mut(i)) else {
            return;
        };
        let dest = cache
            .directory
            .path()
            .join(format!("{}.png", cache.images.len()));
        card.image = cache
            .images
            .entry((map.path.clone(), false))
            .or_insert_with(|| {
                super::export_map_thumbnail(
                    &map.path,
                    &self.game_logic.world_services,
                    &self.application_assets,
                    dest,
                )
            })
            .clone();
    }

    #[cfg(feature = "network")]
    pub(super) fn launch_lan(
        &mut self,
        setup: game_client::gui::lan_setup::LanSetup,
    ) -> Result<(), String> {
        // A failed match bind in the original host only emits a warning.
        // Catch a busy local port while the menu can still explain it.
        let port = crate::live_multiplayer::DEFAULT_LAN_GAME_PORT;
        drop(
            std::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, port))
                .map_err(|error| format!("Cannot open UDP port {port} for this match. {error}"))?,
        );
        let map = setup.selected_map().to_owned();
        let config = crate::skirmish_config::config_from_client_lan_setup_with_definitions(
            &setup,
            Some(&map),
            self.game_logic.player_template_definitions.as_ref(),
            self.game_logic
                .multiplayer_definitions
                .as_deref()
                .ok_or("Multiplayer settings unavailable")?,
        )
        .ok_or("Unable to prepare LAN players")?;
        let faction = crate::skirmish_config::local_faction_from_config(&config);
        let request = crate::cnc_game_engine::HostStartRequest::without_player_template(
            crate::game_logic::GameMode::Lan,
            faction,
            map,
            Some(config),
        );
        let shared = self.game_client.lan_setup();
        let previous = std::mem::replace(
            &mut *shared.lock().unwrap_or_else(|e| e.into_inner()),
            setup,
        );
        if let Err(error) = self.host_start_game_from_ui(request) {
            *shared.lock().unwrap_or_else(|e| e.into_inner()) = previous;
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(feature = "network")]
pub(super) mod backend {
    use super::*;
    use crate::gpui_menu::lan::LanPlayer;
    use game_client::gui::{
        lan_setup::LanSetup,
        skirmish_setup::{PLAYERTEMPLATE_RANDOM, SlotState},
    };
    use game_network::{
        lan_api::{GameOptions, LanApi, LanConfig, LanEvent, LanGameInfo, LanGameState, LanResult},
        utils::NetworkUtils,
    };
    use std::{
        net::{IpAddr, Ipv4Addr},
        sync::mpsc,
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };
    use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

    #[derive(Clone)]
    pub(in crate::cnc_game_engine::gpui_menu_host) struct Map {
        pub(in crate::cnc_game_engine::gpui_menu_host) path: String,
        pub(in crate::cnc_game_engine::gpui_menu_host) name: String,
        pub(in crate::cnc_game_engine::gpui_menu_host) capacity: usize,
        pub(in crate::cnc_game_engine::gpui_menu_host) crc: u32,
    }

    pub(in crate::cnc_game_engine::gpui_menu_host) fn key(path: &str) -> String {
        path.replace('\\', "/").to_ascii_lowercase()
    }

    // The API emits remote ready/map changes separately from its game snapshots.
    // Cache those events by player until the map or roster changes.
    #[derive(Default)]
    struct Confirmations {
        accepted: std::collections::HashMap<IpAddr, bool>,
        available: std::collections::HashMap<IpAddr, bool>,
        map: Option<String>,
    }

    impl Confirmations {
        fn observe(&mut self, event: &LanEvent) {
            match event {
                LanEvent::AcceptStatus(ip, ready) => {
                    self.accepted.insert(*ip, *ready);
                }
                LanEvent::MapStatus(ip, available) => {
                    self.available.insert(*ip, *available);
                }
                LanEvent::GameOptionsUpdated(options)
                    if self.map.as_ref() != Some(&options.map_name) =>
                {
                    self.map = Some(options.map_name.clone());
                    self.accepted.clear();
                    self.available.clear();
                }
                _ => {}
            }
        }

        fn select_map(&mut self, game: &LanGameInfo, path: &str) {
            // The lobby revokes guest acceptance on a new map, but the API
            // snapshot can retain the previous slot flags until the next event.
            self.map = Some(path.to_owned());
            for p in game.get_players() {
                if p.ip != game.host_ip {
                    self.accepted.insert(p.ip, false);
                    self.available.insert(p.ip, false);
                }
            }
        }

        fn apply(&mut self, game: &mut LanGameInfo) {
            self.accepted
                .retain(|ip, _| game.get_slot_by_ip(*ip).is_some());
            self.available
                .retain(|ip, _| game.get_slot_by_ip(*ip).is_some());
            for slot in &mut game.slots {
                if let Some(player) = &slot.player {
                    if let Some(&ready) = self.accepted.get(&player.ip) {
                        slot.has_accepted = ready;
                    }
                    if let Some(&available) = self.available.get(&player.ip) {
                        slot.has_map = available;
                    }
                }
            }
        }
    }

    #[derive(Clone, PartialEq)]
    pub(super) struct View {
        host: bool,
        players: Vec<LanPlayer>,
        map: Option<usize>,
        can_launch: bool,
        status: String,
    }
    impl View {
        fn project(game: &LanGameInfo, local: IpAddr, maps: &[Map]) -> Self {
            let host = game.host_ip == local;
            let path = key(&game.options.map_name);
            let map = maps.iter().position(|m| {
                m.path.eq_ignore_ascii_case(&path)
                    && game.map_crc.is_none_or(|crc| crc == 0 || crc == m.crc)
            });
            let players: Vec<_> = game
                .slots
                .iter()
                .filter_map(|s| {
                    let p = s.player.as_ref()?;
                    Some(LanPlayer {
                        name: p.name.clone(),
                        ready: s.has_accepted && s.has_map,
                        local: p.ip == local,
                    })
                })
                .collect();
            let mut ips = std::collections::HashSet::new();
            let valid = game.slots.iter().all(|slot| {
                if slot.is_ai {
                    return false;
                }
                let Some(player) = &slot.player else {
                    return true;
                };
                let IpAddr::V4(ip) = player.ip else {
                    return false;
                };
                !ip.is_unspecified()
                    && !ip.is_multicast()
                    && !ip.is_broadcast()
                    && ips.insert(player.ip)
            });
            let status = if !valid
                || !ips.contains(&local)
                || !ips.contains(&game.host_ip)
                || players.len() != usize::from(game.player_count)
            {
                "Waiting for the complete player list."
            } else if map.is_none() {
                "The selected map is missing or does not match the host."
            } else if players.len() < 2 {
                "Waiting for another player."
            } else if map.is_some_and(|i| maps[i].capacity < players.len()) {
                "Choose a larger map."
            } else if !game.all_players_have_map() {
                "Waiting for everyone to confirm the map."
            } else if !game.all_players_accepted() {
                "Waiting for players to ready up."
            } else {
                ""
            };
            let can_launch = status.is_empty();
            let status = if can_launch {
                "All players ready."
            } else {
                status
            };
            Self {
                host,
                players,
                map,
                can_launch,
                status: format!("{}   ·   {status}", game.host_ip),
            }
        }
        pub(super) fn apply(self, screen: &mut LanScreen) {
            screen.phase = if self.host {
                LanPhase::Hosting
            } else {
                LanPhase::Joined
            };
            screen.ready = self.players.iter().any(|p| p.local && p.ready);
            screen.players = self.players;
            screen.map = self.map;
            screen.can_start = self.host && self.can_launch;
            screen.status = self.status;
        }
    }

    fn setup(game: &LanGameInfo, local: Ipv4Addr, map: &Map) -> Result<LanSetup, String> {
        let mut setup = LanSetup::default();
        setup.set_selected_map(map.path.clone());
        let info = setup.game_info_mut();
        info.enter_game();
        info.set_local_ip(u32::from(local));
        info.set_map(map.path.clone());
        info.set_map_crc(map.crc);
        info.set_seed(game.options.seed as i32);
        for (i, slot) in game.slots.iter().enumerate() {
            let ui = info.get_slot_mut(i).ok_or("Too many LAN slots")?;
            if let Some(p) = &slot.player {
                let IpAddr::V4(ip) = p.ip else {
                    return Err("LAN play requires IPv4".into());
                };
                ui.set_state(SlotState::Player, p.name.clone(), u32::from(ip));
                ui.set_map_availability(slot.has_map);
                // Readiness is checked on the live game before constructing
                // this post-lobby launch snapshot.
                ui.set_color(slot.color.map_or(i as i32, |c| c as i32));
                ui.set_team_number(-1);
                ui.set_player_template(PLAYERTEMPLATE_RANDOM);
            } else {
                ui.set_state(SlotState::Closed, String::new(), 0);
            }
        }
        if info.get_local_slot_num() < 0 {
            return Err("Local player missing from LAN roster".into());
        }
        info.start_game(0);
        Ok(setup)
    }

    const CHAT_HISTORY: usize = 32;
    fn push_chat(history: &mut Vec<(String, String)>, name: &str, text: &str) {
        let text = text.trim();
        if text.is_empty() || text.len() > 100 || text.chars().any(char::is_control) {
            return;
        }
        if history.len() >= CHAT_HISTORY {
            history.remove(0);
        }
        history.push((name.to_owned(), text.to_owned()));
    }

    pub(super) enum Update {
        Lobby(View, Vec<(String, String)>),
        Launch(Box<LanSetup>),
    }
    pub(super) struct Session {
        commands: UnboundedSender<LanAction>,
        results: mpsc::Receiver<Result<Update, String>>,
    }
    impl Session {
        pub(super) fn connect(
            name: String,
            host: Option<Ipv4Addr>,
            maps: Vec<Map>,
        ) -> Result<Self, String> {
            let (commands, rx) = unbounded_channel();
            let (tx, results) = mpsc::channel();
            std::thread::Builder::new()
                .name("gpui-lan".into())
                .spawn(move || {
                    let result = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|e| e.to_string())
                        .and_then(|rt| rt.block_on(run(name, host, maps, rx, &tx)));
                    if let Err(error) = result {
                        let _ = tx.send(Err(error));
                    }
                })
                .map_err(|e| e.to_string())?;
            Ok(Self { commands, results })
        }

        pub(super) fn send(&self, action: LanAction) -> Result<(), String> {
            self.commands
                .send(action)
                .map_err(|_| "LAN connection closed".into())
        }
        pub(super) fn poll(&self) -> Option<Result<Update, String>> {
            match self.results.try_recv() {
                Ok(update) => Some(update),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err("LAN connection closed".into())),
            }
        }
    }

    async fn run(
        name: String,
        host: Option<Ipv4Addr>,
        maps: Vec<Map>,
        mut commands: UnboundedReceiver<LanAction>,
        tx: &mpsc::Sender<Result<Update, String>>,
    ) -> Result<(), String> {
        let Some(IpAddr::V4(local)) = NetworkUtils::get_local_ip() else {
            return Err("No local IPv4 address found.".into());
        };
        if host.is_some_and(|addr| {
            addr.is_loopback() || NetworkUtils::get_all_local_ips().contains(&IpAddr::V4(addr))
        }) {
            return Err("Enter the other computer’s IPv4 address.".into());
        }
        let ip = IpAddr::V4(local);
        let mut api = LanApi::new(LanConfig {
            player_name: name.clone(),
            ..Default::default()
        })
        .await
        .map_err(|e| e.to_string())?;
        api.set_local_ip(ip).await.map_err(|e| e.to_string())?;
        tokio::time::timeout(Duration::from_secs(10), api.init())
            .await
            .map_err(|_| "Timed out opening the LAN lobby.")?
            .map_err(|e| e.to_string())?;
        let result = async {
            let seed = (SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u32)
                .max(1);
            let options = |map: &Map| GameOptions {
                map_name: map.path.clone(),
                seed,
                ..Default::default()
            };
            if let Some(host) = host {
                api.request_game_join_direct_connect(host.into())
                    .await
                    .map_err(|e| e.to_string())?;
            } else {
                api.request_game_create(name, true)
                    .await
                    .map_err(|e| e.to_string())?;
                api.request_game_options(options(&maps[0]), false, None)
                    .await
                    .map_err(|e| e.to_string())?;
                api.request_accept(true).await.map_err(|e| e.to_string())?;
            }
            let mut timer = tokio::time::interval(Duration::from_millis(50));
            timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let started = Instant::now();
            let mut last = None;
            let mut announced = None;
            let mut confirmations = Confirmations::default();
            let mut messages = Vec::new();
            loop {
                let action = tokio::select! {
                    cmd = commands.recv() => match cmd {
                        Some(cmd) => Some(cmd),
                        None => return Ok(None),
                    },
                    _ = timer.tick() => None,
                };
                let mut event = api.update().await.map_err(|e| e.to_string())?;
                let mut starting = false;
                let mut incoming = Vec::new();
                for index in 0..64 {
                    if index > 0 {
                        event = api.poll_event().await;
                    }
                    if let Some(ref value) = event {
                        confirmations.observe(value);
                    }
                    match event.take() {
                        None => break,
                        Some(LanEvent::HostLeave) => return Err("The host left the lobby.".into()),
                        Some(LanEvent::NetworkError(error)) => return Err(error),
                        // The create timer can still expire after GameCreated.
                        // The snapshot deadline below is authoritative for creation.
                        Some(LanEvent::GameCreate(LanResult::Timeout)) => {}
                        Some(LanEvent::GameJoin(LanResult::Timeout, _)) => {
                            return Err(
                                "No reply from the LAN lobby. Check the host address.".into()
                            );
                        }
                        Some(LanEvent::GameJoin(result, _) | LanEvent::GameCreate(result))
                            if result != LanResult::Ok =>
                        {
                            return Err(result.to_string());
                        }
                        Some(LanEvent::GameStart) => starting = true,
                        Some(LanEvent::Chat(_, sender, text, _)) => incoming.push((sender, text)),
                        _ => {}
                    }
                }
                let Some(mut game) = api.get_my_game().await else {
                    if started.elapsed() > Duration::from_secs(12) {
                        return Err("No reply from the LAN lobby. Check the host address.".into());
                    }
                    continue;
                };
                if game.host_ip != IpAddr::V4(host.unwrap_or(local)) {
                    return Err("Unexpected lobby host.".into());
                }
                confirmations.apply(&mut game);
                if game.get_slot_by_ip(ip).is_none() && started.elapsed() > Duration::from_secs(12)
                {
                    return Err(
                        "The lobby did not confirm your player slot. Try joining again.".into(),
                    );
                }
                let chat_changed = !incoming.is_empty();
                for (sender, text) in incoming {
                    if let Some(player) = game.get_player_by_ip(sender) {
                        push_chat(&mut messages, &player.name, &text);
                    }
                }
                let mut view = View::project(&game, ip, &maps);
                if announced.as_ref() != Some(&game.options.map_name)
                    && game.get_slot_by_ip(ip).is_some()
                {
                    if host.is_some() && announced.is_some() {
                        api.request_accept(false).await.map_err(|e| e.to_string())?;
                    }
                    api.request_map_status(view.map.is_some())
                        .await
                        .map_err(|e| e.to_string())?;
                    announced = Some(game.options.map_name.clone());
                }
                let start =
                    matches!(action, Some(LanAction::Start)) && view.host && view.can_launch;
                if start || (!view.host && (starting || game.state == LanGameState::InProgress)) {
                    if !view.can_launch {
                        return Err(view.status);
                    }
                    let map = &maps[view.map.ok_or("Missing LAN map")?];
                    let setup = setup(&game, local, map)?;
                    if start {
                        api.request_game_start().await.map_err(|e| e.to_string())?;
                    }
                    return Ok(Some(setup));
                }
                match action {
                    Some(LanAction::Chat(ref text)) if game.get_slot_by_ip(ip).is_some() => {
                        if api
                            .request_chat(
                                text.trim().to_owned(),
                                game_network::lan_api::ChatType::Normal,
                            )
                            .await
                            .is_err()
                        {
                            push_chat(&mut messages, "LAN", "Could not send the message.");
                        }
                    }
                    Some(LanAction::SelectMap(i))
                        if view.host
                            && maps
                                .get(i)
                                .is_some_and(|m| m.capacity >= view.players.len())
                            && view.map != Some(i) =>
                    {
                        let selected = options(&maps[i]);
                        api.request_game_options(selected.clone(), false, None)
                            .await
                            .map_err(|e| e.to_string())?;
                        confirmations.select_map(&game, &selected.map_name);
                        game.options = selected;
                        confirmations.apply(&mut game);
                        view = View::project(&game, ip, &maps);
                    }
                    Some(LanAction::ToggleReady)
                        if view.map.is_some() && game.get_slot_by_ip(ip).is_some() =>
                    {
                        let ready = view.players.iter().any(|p| p.local && p.ready);
                        api.request_accept(!ready)
                            .await
                            .map_err(|e| e.to_string())?;
                        confirmations.observe(&LanEvent::AcceptStatus(ip, !ready));
                        confirmations.apply(&mut game);
                        view = View::project(&game, ip, &maps);
                    }
                    _ => {}
                }
                if chat_changed || action.is_some() || last.as_ref() != Some(&view) {
                    last = Some(view.clone());
                    if tx.send(Ok(Update::Lobby(view, messages.clone()))).is_err() {
                        return Ok(None);
                    }
                }
            }
        }
        .await;

        let outcome = match result {
            Ok(Some(setup)) => {
                let _ = tx.send(Ok(Update::Launch(Box::new(setup))));
                Ok(())
            }
            other => {
                let _ =
                    tokio::time::timeout(Duration::from_secs(2), api.request_game_leave()).await;
                other.map(|_| ())
            }
        };
        let _ = tokio::time::timeout(Duration::from_secs(2), api.shutdown()).await;
        outcome
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use game_network::lan_api::LanPlayer as Player;
        const HOST: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 10);
        const GUEST: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 11);
        #[test]
        fn returning_to_setup_preserves_form_and_clears_match_state() {
            let mut lobby = LanLobby {
                direct_code: Some(12),
                screen: Some(LanScreen {
                    phase: LanPhase::Direct,
                    name: "Guest".into(),
                    address: HOST.to_string(),
                    ready: true,
                    can_start: true,
                    map: Some(0),
                    messages: vec![("Host".into(), "Hi".into())],
                    ..Default::default()
                }),
                ..Default::default()
            };
            lobby.return_to_setup("Disconnected".into());
            assert_eq!(lobby.direct_code, None);
            let screen = lobby.screen.unwrap();
            assert_eq!(screen.phase, LanPhase::Setup);
            assert_eq!(screen.name, "Guest");
            assert_eq!(screen.address, HOST.to_string());
            assert!(!screen.ready && !screen.can_start);
            assert!(screen.map.is_none() && screen.messages.is_empty());
        }

        #[test]
        fn chat_is_single_line_byte_limited_and_retains_recent_messages() {
            let mut messages = vec![];
            for text in ["   ", "fake\nname", &"é".repeat(51)] {
                push_chat(&mut messages, "Host", text);
            }
            assert!(messages.is_empty());
            for i in 0..=CHAT_HISTORY {
                push_chat(&mut messages, "Host", &i.to_string());
            }
            assert_eq!(messages.len(), CHAT_HISTORY);
            assert_eq!(messages[0].1, "1");
            assert_eq!(messages.last().unwrap().1, CHAT_HISTORY.to_string());
        }
        fn fixture() -> (LanGameInfo, [Map; 1]) {
            let mut game = LanGameInfo::new("Room".into(), HOST.into(), 8086);
            game.options.map_name = r"MAPS\Dust\Dust.map".into();
            game.options.seed = 8735;
            game.map_crc = Some(7654);
            game.add_player(Player::new_host("Host".into(), HOST.into(), 8086))
                .unwrap();
            game.add_player(Player::new("Guest".into(), GUEST.into(), 8086))
                .unwrap();
            for ip in [HOST, GUEST] {
                game.set_player_has_map(ip.into(), true);
                game.set_player_accepted(ip.into(), true);
            }
            (
                game,
                [Map {
                    path: "Maps/Dust/Dust.map".into(),
                    name: "Dust".into(),
                    capacity: 2,
                    crc: 7654,
                }],
            )
        }

        #[test]
        fn snapshot_uses_local_path_and_preserves_guest_slot_and_seed() {
            let (game, maps) = fixture();
            let mut screen = LanScreen::default();
            let guest = View::project(&game, GUEST.into(), &maps);
            assert!(guest.can_launch);
            guest.apply(&mut screen);
            assert_eq!(screen.phase, LanPhase::Joined);
            assert!(!screen.can_start);
            assert_eq!(screen.map, Some(0));
            assert!(screen.ready && screen.players[1].local);
            let setup = setup(&game, GUEST, &maps[0]).unwrap();
            assert_eq!(setup.selected_map(), "Maps/Dust/Dust.map");
            let info = setup.game_info();
            assert_eq!(info.get_local_slot_num(), 1);
            assert_eq!(info.get_num_players(), 2);
            assert_eq!(info.snapshot().seed, 8735);
            assert_eq!(info.snapshot().map_crc, 7654);
            assert_eq!(info.get_slot(0).unwrap().get_name(), "Host");
            assert_eq!(info.get_slot(1).unwrap().get_team_number(), -1);
        }

        #[test]
        fn changing_map_requires_new_guest_notifications_despite_stale_snapshot() {
            let (mut game, mut maps) = fixture();
            maps[0].path = "Maps/Bay/Bay.map".into();
            let mut confirmations = Confirmations::default();
            confirmations.select_map(&game, &maps[0].path);
            game.options.map_name = maps[0].path.clone();
            confirmations.observe(&LanEvent::GameOptionsUpdated(game.options.clone()));
            confirmations.apply(&mut game);
            assert!(!View::project(&game, HOST.into(), &maps).can_launch);
            confirmations.observe(&LanEvent::MapStatus(GUEST.into(), true));
            confirmations.apply(&mut game);
            assert!(!View::project(&game, HOST.into(), &maps).can_launch);
            confirmations.observe(&LanEvent::AcceptStatus(GUEST.into(), true));
            confirmations.apply(&mut game);
            assert!(View::project(&game, HOST.into(), &maps).can_launch);
        }

        #[test]
        fn host_requires_complete_roster_ready_and_matching_local_map() {
            let (mut game, maps) = fixture();
            let mut screen = LanScreen::default();
            View::project(&game, HOST.into(), &maps).apply(&mut screen);
            assert!(screen.can_start);
            let mut confirmations = Confirmations::default();
            confirmations.observe(&LanEvent::AcceptStatus(GUEST.into(), false));
            confirmations.apply(&mut game);
            assert!(!View::project(&game, HOST.into(), &maps).can_launch);
            confirmations.observe(&LanEvent::AcceptStatus(GUEST.into(), true));
            confirmations.observe(&LanEvent::MapStatus(GUEST.into(), false));
            confirmations.apply(&mut game);
            assert!(!View::project(&game, HOST.into(), &maps).can_launch);
            game.set_player_has_map(GUEST.into(), true);
            game.player_count = 3;
            assert!(!View::project(&game, HOST.into(), &maps).can_launch);
            game.player_count = 2;
            game.map_crc = Some(1234);
            assert!(!View::project(&game, HOST.into(), &maps).can_launch);
            game.map_crc = None;
            game.options.map_name = "../other.map".into();
            assert!(View::project(&game, HOST.into(), &maps).map.is_none());
        }
    }
}
