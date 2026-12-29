//! Native LAN menu adapter. The engine owns the setup and starts the same
//! live session as the original menu. Network I/O never runs on the GPUI thread.
use super::CnCGameEngine;
use crate::gpui_menu::{
    MenuScreen,
    lan::{LanAction, LanPhase, LanScreen},
};

#[cfg(feature = "network")]
use crate::lock_or_recover;

#[derive(Default)]
pub(super) struct LanLobby {
    pub(super) screen: Option<LanScreen>,
    #[cfg(feature = "network")]
    session: Option<backend::Session>,
    #[cfg(feature = "network")]
    pub(super) maps: Vec<backend::Map>,
    #[cfg(feature = "network")]
    next_preview: usize,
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
                let mut cache = lock_or_recover(&cache);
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
                            super::gallery_map_label(&self.control.game_client, &path)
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
            while name.len() > 12 {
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
        self.application.gpui_menu.as_mut().ok_or("GPUI menu is closed")?.lan = lobby;
        Ok(())
    }

    pub(in crate::cnc_game_engine) fn lan_screen(&self) -> Option<MenuScreen> {
        self.application.gpui_menu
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
        let lobby = &mut self.application.gpui_menu.as_mut().ok_or("GPUI menu is closed")?.lan;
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
                    if let Err(error) = session.send(action.clone()) {
                        lobby.return_to_setup(error);
                    } else if matches!(action, LanAction::Start) {
                        screen.can_start = false;
                    }
                }
            }
        }
        #[cfg(not(feature = "network"))]
        let _ = screen;
        Ok(())
    }

    #[cfg(feature = "network")]
    pub(in crate::cnc_game_engine) fn report_lan_error(&mut self, error: String) {
        if let Some(menu) = self.application.gpui_menu.as_mut() {
            // Returning from a match can reload the shell. Present the
            // reason once the new shell has finished resetting navigation.
            menu.pending_lan_error = Some(error);
        }
    }

    pub(in crate::cnc_game_engine) fn tick_lan(&mut self) -> Result<(), String> {
        #[cfg(feature = "network")]
        {
            if self.shell.shell_menu_active
                && let Some(error) = self
                    .application.gpui_menu
                    .as_mut()
                    .and_then(|menu| menu.pending_lan_error.take())
            {
                self.open_lan()?;
                if let Some(screen) = self.application.gpui_menu.as_mut().and_then(|m| m.lan.screen.as_mut()) {
                    screen.status = error;
                }
            }
            if self.application.gpui_menu.as_ref().is_some_and(|menu| {
                menu.lan.next_preview < menu.lan.maps.len()
                    && menu
                        .lan
                        .screen
                        .as_ref()
                        .is_some_and(|s| matches!(s.phase, LanPhase::Hosting | LanPhase::Direct))
            }) {
                self.refresh_lan_preview();
            }
            let Some(menu) = self.application.gpui_menu.as_mut() else {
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
                Ok(backend::Update::Launch(snapshot)) => snapshot
                    .into_setup()
                    .and_then(|setup| self.launch_lan(setup)),
                Err(error) => Err(error),
            };
            if let Some(menu) = self.application.gpui_menu.as_mut() {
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
        let Some(menu) = self.application.gpui_menu.as_mut() else {
            return;
        };
        menu.ensure_art_cache();
        let Some(screen) = menu.lan.screen.as_mut() else {
            return;
        };
        let (Some(i), Some(cache)) = (screen.map, menu.menu_artwork.as_mut()) else {
            return;
        };
        // Load the active battlefield first, then populate the gallery in
        // small batches. Cache absent custom previews just like skirmish.
        let start = menu.lan.next_preview;
        let end = if matches!(screen.phase, LanPhase::Hosting | LanPhase::Direct) {
            (start + 4).min(menu.lan.maps.len())
        } else {
            start
        };
        for index in std::iter::once(i).chain(start..end) {
            let (Some(map), Some(card)) = (menu.lan.maps.get(index), screen.maps.get_mut(index))
            else {
                continue;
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
                        &self.game_logic.services.world_services,
                        &self.application.application_assets,
                        dest,
                    )
                })
                .clone();
        }
        menu.lan.next_preview = end;
    }

    #[cfg(feature = "network")]
    pub(super) fn launch_lan(
        &mut self,
        setup: game_client::gui::lan_setup::LanSetup,
    ) -> Result<(), String> {
        let map = setup.selected_map().to_owned();
        let config = crate::skirmish_config::config_from_client_lan_setup_with_definitions(
            &setup,
            Some(&map),
            self.game_logic.definitions.player_setup.player_template_definitions.as_ref(),
            self.game_logic
                .definitions.player_setup.multiplayer_definitions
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
        if let Some(menu) = self.application.gpui_menu.as_mut() {
            menu.deployment = menu.lan.screen.as_ref().and_then(|screen| {
                let map = screen.maps.get(screen.map?)?.clone();
                let names = (0..8)
                    .filter_map(|i| {
                        let slot = setup.game_info().get_slot(i)?;
                        (slot.get_state() == game_client::gui::skirmish_setup::SlotState::Player)
                            .then(|| (i as u8, slot.get_name().to_string()))
                    })
                    .collect();
                Some((map, names))
            });
        }
        let shared = self.control.game_client.lan_setup();
        let previous = std::mem::replace(&mut *lock_or_recover(&shared), setup);
        if let Err(error) = self.host_start_game_from_ui(request) {
            *lock_or_recover(&shared) = previous;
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

    #[derive(Clone, PartialEq)]
    pub(super) struct View {
        host: bool,
        players: Vec<LanPlayer>,
        map: Option<usize>,
        can_launch: bool,
        status: String,
        problem: String,
    }
    impl View {
        fn project(game: &LanGameInfo, local: IpAddr, maps: &[Map]) -> Self {
            let host = game.host_ip == local;
            let path = key(&game.options.map_name);
            let map = maps.iter().position(|m| {
                key(&m.path) == path && game.map_crc.is_none_or(|crc| crc == 0 || crc == m.crc)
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
            } else {
                ""
            };
            // Capacity and map errors need a banner. Routine confirmations
            // belong in the roster and must not change the header on each click.
            let can_launch =
                status.is_empty() && game.all_players_have_map() && game.all_players_accepted();
            let problem = if status.is_empty() {
                "Waiting for players to ready up."
            } else {
                status
            };
            Self {
                host,
                players,
                map,
                can_launch,
                status: if status.is_empty() {
                    format!("Host   {}", game.host_ip)
                } else {
                    format!("{}   ·   {status}", game.host_ip)
                },
                problem: problem.into(),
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

    // Only owned lobby data crosses the worker boundary. Constructing LanSetup
    // touches the active game's CommonServices and belongs on the engine thread.
    pub(super) struct LaunchSnapshot {
        game: LanGameInfo,
        local: Ipv4Addr,
        map: Map,
    }

    impl LaunchSnapshot {
        pub(super) fn into_setup(self) -> Result<LanSetup, String> {
            setup(&self.game, self.local, &self.map)
        }
    }

    pub(super) enum Update {
        Lobby(View, Vec<(String, String)>),
        Launch(Box<LaunchSnapshot>),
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
            let Some(IpAddr::V4(local)) = NetworkUtils::get_local_ip() else {
                return Err("No local IPv4 address found.".into());
            };
            if host.is_some_and(|addr| {
                addr.is_loopback() || NetworkUtils::get_all_local_ips().contains(&IpAddr::V4(addr))
            }) {
                return Err("Enter the other computer’s IPv4 address.".into());
            }
            if local.is_loopback() {
                return Err("Connect to a local network to host or join a game.".into());
            }
            Self::open(
                LanConfig {
                    player_name: name,
                    ..Default::default()
                },
                local,
                host,
                maps,
            )
        }

        fn open(
            config: LanConfig,
            local: Ipv4Addr,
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
                        .and_then(|rt| rt.block_on(run(config, local, host, maps, rx, &tx)));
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
        config: LanConfig,
        local: Ipv4Addr,
        host: Option<Ipv4Addr>,
        maps: Vec<Map>,
        mut commands: UnboundedReceiver<LanAction>,
        tx: &mpsc::Sender<Result<Update, String>>,
    ) -> Result<(), String> {
        let name = config.player_name.clone();
        let ip = IpAddr::V4(local);
        let mut api = LanApi::new(config).await.map_err(|e| e.to_string())?;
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
                custom_rules: [("map_crc".to_owned(), map.crc.to_string())].into(),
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
                let Some(game) = api.get_my_game().await else {
                    if started.elapsed() > Duration::from_secs(12) {
                        return Err("No reply from the LAN lobby. Check the host address.".into());
                    }
                    continue;
                };
                if game.host_ip != IpAddr::V4(host.unwrap_or(local)) {
                    return Err("Unexpected lobby host.".into());
                }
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
                let view = View::project(&game, ip, &maps);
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
                        return Err(view.problem);
                    }
                    let map = &maps[view.map.ok_or("Missing LAN map")?];
                    let setup = LaunchSnapshot {
                        game,
                        local,
                        map: map.clone(),
                    };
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
                        api.request_game_options(selected, false, None)
                            .await
                            .map_err(|e| e.to_string())?;
                        continue;
                    }
                    Some(LanAction::ToggleReady)
                        if view.map.is_some() && game.get_slot_by_ip(ip).is_some() =>
                    {
                        let ready = view.players.iter().any(|p| p.local && p.ready);
                        api.request_accept(!ready)
                            .await
                            .map_err(|e| e.to_string())?;
                        continue;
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
        fn next_update(session: &Session, deadline: Instant) -> Update {
            session
                .results
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("lobby did not respond before deadline")
                .expect("LAN worker failed")
        }

        fn wait_view(session: &Session, predicate: impl Fn(&View, &[(String, String)]) -> bool) {
            let deadline = Instant::now() + Duration::from_secs(6);
            loop {
                let Update::Lobby(view, chat) = next_update(session, deadline) else {
                    panic!("match started before both players confirmed")
                };
                if predicate(&view, &chat) {
                    return;
                }
            }
        }

        fn launch(session: &Session) -> Box<LanSetup> {
            let deadline = Instant::now() + Duration::from_secs(6);
            loop {
                if let Update::Launch(setup) = next_update(session, deadline) {
                    return Box::new(setup.into_setup().unwrap());
                }
            }
        }

        // Uses two local interfaces because retail identifies each player by
        // IPv4 address. Discovery is confined to this machine.
        #[test]
        #[ignore = "requires a second local IPv4 address and UDP sockets"]
        fn two_gpui_lobbies_exchange_chat_change_maps_and_launch() {
            let host_ip = Ipv4Addr::LOCALHOST;
            let Some(IpAddr::V4(guest_ip)) = NetworkUtils::get_local_ip() else {
                panic!("no IPv4")
            };
            assert_ne!(host_ip, guest_ip);
            let port = std::net::UdpSocket::bind((host_ip, 0))
                .unwrap()
                .local_addr()
                .unwrap()
                .port();
            let config = |name: &str| LanConfig {
                player_name: name.into(),
                base_port: port,
                broadcast_addr: host_ip,
                enable_mdns: false,
                ..Default::default()
            };
            let maps = vec![
                Map {
                    path: "Maps/Alpine Assault/Alpine Assault.map".into(),
                    name: "Alpine".into(),
                    capacity: 2,
                    crc: 101,
                },
                Map {
                    path: "Maps/Barren Badlands/Barren Badlands.map".into(),
                    name: "Barren".into(),
                    capacity: 2,
                    crc: 102,
                },
            ];
            let host = Session::open(config("Host"), host_ip, None, maps.clone()).unwrap();
            wait_view(&host, |v, _| {
                v.host && v.map == Some(0) && v.players.len() == 1 && v.players[0].ready
            });
            let guest =
                Session::open(config("Guest"), guest_ip, Some(host_ip), maps.clone()).unwrap();
            wait_view(&guest, |v, _| {
                !v.host && v.map == Some(0) && v.players.len() == 2 && v.players[1].local
            });
            guest.send(LanAction::Chat("Hello".into())).unwrap();
            wait_view(&host, |_, c| {
                c.iter().any(|(n, m)| n == "Guest" && m == "Hello")
            });
            guest.send(LanAction::ToggleReady).unwrap();
            wait_view(&host, |v, _| v.can_launch);
            host.send(LanAction::SelectMap(1)).unwrap();
            wait_view(&host, |v, _| v.map == Some(1) && !v.can_launch);
            wait_view(&guest, |v, _| v.map == Some(1) && !v.players[1].ready);
            guest.send(LanAction::ToggleReady).unwrap();
            wait_view(&host, |v, _| v.map == Some(1) && v.can_launch);
            host.send(LanAction::Start).unwrap();
            use game_engine::common::common_services::{CommonServices, with_common_services};
            let services_a = std::sync::Arc::new(CommonServices::new());
            let services_b = std::sync::Arc::new(CommonServices::new());
            let a = with_common_services(&services_a, || launch(&host));
            let b = with_common_services(&services_b, || launch(&guest));
            assert_eq!(a.game_info().get_local_slot_num(), 0);
            assert_eq!(b.game_info().get_local_slot_num(), 1);
            assert_eq!(a.selected_map(), maps[1].path);
            assert_eq!(a.selected_map(), b.selected_map());
            assert_eq!(a.game_info().snapshot().seed, b.game_info().snapshot().seed);
            for i in 0..2 {
                let p = a.game_info().get_slot(i).unwrap();
                let q = b.game_info().get_slot(i).unwrap();
                assert_eq!(p.get_ip(), q.get_ip());
                assert_eq!(p.get_name(), q.get_name());
            }
            // Continue with each UI's actual launch snapshot. Each client
            // has separate game services, as it would in another process.
            use crate::live_multiplayer::LiveMultiplayerSession;
            let port = std::net::UdpSocket::bind((host_ip, 0))
                .unwrap()
                .local_addr()
                .unwrap()
                .port();
            let mut left = with_common_services(&services_a, || {
                LiveMultiplayerSession::start_from_lan_setup(&a, port)
            })
            .unwrap()
            .unwrap();
            let mut right = with_common_services(&services_b, || {
                LiveMultiplayerSession::start_from_lan_setup(&b, port)
            })
            .unwrap()
            .unwrap();
            assert_eq!((left.local_player_id(), right.local_player_id()), (0, 1));
            let timeout = Duration::from_secs(6);
            with_common_services(&services_a, || left.begin_loading_wait(timeout)).unwrap();
            with_common_services(&services_b, || right.begin_loading_wait(timeout)).unwrap();
            let deadline = Instant::now() + timeout;
            loop {
                let first = with_common_services(&services_a, || left.poll_loading()).unwrap();
                let second = with_common_services(&services_b, || right.poll_loading()).unwrap();
                if first && second {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "load acknowledgements did not reach both peers"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            with_common_services(&services_a, || left.quit_and_shutdown(None));
            with_common_services(&services_b, || right.quit_and_shutdown(None));
        }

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
        fn host_requires_complete_roster_ready_and_matching_local_map() {
            let (mut game, maps) = fixture();
            let mut screen = LanScreen::default();
            View::project(&game, HOST.into(), &maps).apply(&mut screen);
            assert!(screen.can_start);
            game.set_player_accepted(GUEST.into(), false);
            let pending = View::project(&game, HOST.into(), &maps);
            assert_eq!(pending.status, screen.status);
            assert!(!pending.can_launch);
            game.set_player_accepted(GUEST.into(), true);
            game.set_player_has_map(GUEST.into(), false);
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
