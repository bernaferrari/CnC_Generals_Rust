#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

#[cfg(feature = "game_client")]
use crate::lock_or_recover;

/// Apply an explicitly requested host faction to the actual receiving lobby
/// before Start snapshots GameInfo. Without this the UI's Random selection
/// silently overrides `faction=USA`.
#[cfg(feature = "game_client")]
fn set_host_skirmish_faction(
    setup: &mut game_client::gui::skirmish_setup::SkirmishSetup,
    definitions: &game_engine::common::rts::player_template::PlayerTemplateStore,
    faction: &str,
) -> Result<(), String> {
    let faction = faction.trim();
    let name = if faction.eq_ignore_ascii_case("usa") || faction.eq_ignore_ascii_case("america") {
        "FactionAmerica"
    } else if faction.eq_ignore_ascii_case("china") {
        "FactionChina"
    } else if faction.eq_ignore_ascii_case("gla") {
        "FactionGLA"
    } else {
        return Err(format!("unsupported host skirmish faction: {faction}"));
    };
    let index = definitions.find_template_index(name)
        .and_then(|index| i32::try_from(index).ok())
        .ok_or_else(|| format!("receiving player template is missing: {name}"))?;
    let info = setup.lobby_mut();
    let local_ip = info.get_local_ip();
    fn unique(mut slots: impl Iterator<Item = usize>) -> Option<usize> {
        let first = slots.next()?;
        slots.next().is_none().then_some(first)
    }
    let slot = unique((0..game_engine::System::CHALLENGE_MAX_SLOTS)
        .filter(|&slot| info.get_slot(slot).is_some_and(|entry| entry.is_player_by_ip(local_ip))))
        .or_else(|| unique((0..game_engine::System::CHALLENGE_MAX_SLOTS)
            .filter(|&slot| info.get_slot(slot).is_some_and(|entry| entry.is_human()))))
        .ok_or("host skirmish local human slot is ambiguous")?;
    info.get_slot_mut(slot).ok_or("host skirmish local slot disappeared")?
        .set_player_template(index);
    Ok(())
}

// A windowless host may start before any human lobby slot exists. The
// slot's template, not the outer launch label, selects the promotion tree.
fn host_fallback_skirmish(map: &str, requested: Option<&str>) -> crate::skirmish_config::SkirmishMatchConfig {
    let mut config = crate::skirmish_config::golden_skirmish_config(map);
    if let Some(faction) = requested.map(str::trim).filter(|name| {
        ["USA", "America", "China", "GLA"].iter().any(|base| name.eq_ignore_ascii_case(base))
    }) {
        let local = &mut config.slots[0];
        local.player_template = crate::skirmish_config::SkirmishPlayerTemplateSelection::base_faction(faction);
        local.faction = faction.to_owned();
    }
    config
}

impl CnCGameEngine {
    pub(super) fn runtime_host_cmd_open_skirmish_menu(
        &mut self,
        _args: &HashMap<String, String>,
    ) -> Result<(), String> {
        self.set_runtime_host_ui_screen_override(Some("Skirmish"));
        self.host.saw_skirmish_menu = true;
        self.host.last_gameplay_cmd = "open_skirmish_menu_ok".into();
        Ok(())
    }

    /// Fill the client's lobby and start it the way the skirmish page does.
    #[cfg(feature = "game_client")]
    pub(super) fn runtime_host_cmd_click_skirmish_start(
        &mut self,
        args: &HashMap<String, String>,
    ) -> Result<(), String> {
        use game_client::gui::{native_skirmish, skirmish_setup::SlotState};

        // Repeated control files must not pull a running match back to the menu.
        if matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "click_skirmish_start_already_ingame".into();
            return Ok(());
        }
        let opponent = match args.get("ai").map(|ai| ai.to_ascii_lowercase()).as_deref() {
            None | Some("medium" | "med") => SlotState::MedAI,
            Some("easy") => SlotState::EasyAI,
            Some("hard" | "brutal") => SlotState::BrutalAI,
            Some(other) => return Err(format!("unknown skirmish opponent: {other}")),
        };
        let cash = args.get("cash").map_or(Ok(10_000), |cash| {
            cash.parse::<u32>().map_err(|_| format!("invalid starting cash: {cash}"))
        })?;
        let handle = self.control.game_client.skirmish_setup();
        if let Some(map) = args.get("map").filter(|map| !map.trim().is_empty()) {
            native_skirmish::select_map(&handle, map);
        }
        {
            let mut setup = lock_or_recover(&handle);
            let lobby = setup.lobby_mut();
            if let Some(slot) = lobby.get_slot_mut(0)
                && !slot.is_human()
            {
                slot.set_state(SlotState::Player, "Player".into(), 0);
            }
            if let Some(slot) = lobby.get_slot_mut(1) {
                slot.set_state(opponent, "Computer".into(), 0);
                slot.set_player_template(-1);
                slot.set_color(-1);
                slot.set_team_number(-1);
            }
            lobby.set_starting_cash(cash);
            lobby.set_superweapon_restriction(0);
            if let Some(faction) = args.get("faction") {
                let definitions = self.game_logic.definitions.player_setup
                    .player_template_definitions.as_ref()
                    .ok_or("receiving world has no player template definitions")?;
                set_host_skirmish_faction(&mut setup, definitions, faction)?;
            }
        }
        let cache = self.ensure_receiving_map_cache();
        let started = self
            .with_receiving_menu_effects(|effects| native_skirmish::start(&cache, effects))?;
        match started {
            Ok(()) => {
                self.pump_native_client_commands()?;
                self.host.last_gameplay_cmd = "click_skirmish_start_ok".into();
            }
            Err(error) => {
                warn!("Skirmish start refused: {error:?}");
                self.host.last_gameplay_cmd = format!("click_skirmish_start_fail:{error}");
            }
        }
        Ok(())
    }

    pub(super) fn runtime_host_cmd_start_game(
        &mut self,
        args: &HashMap<String, String>,
    ) -> Result<(), String> {
        let mode = Self::parse_runtime_host_mode(args.get("mode").map(String::as_str));
        let map = args
            .get("map")
            .cloned()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_SKIRMISH_MAP.to_string());
        #[cfg(feature = "game_client")]
        if mode == GameMode::Skirmish
            && let Some(faction) = args.get("faction")
        {
            let definitions = self
                .game_logic
                .definitions
                .player_setup
                .player_template_definitions
                .as_ref()
                .ok_or("receiving world has no player template definitions")?;
            let setup_handle = self.control.game_client.skirmish_setup();
            let mut setup = lock_or_recover(&setup_handle);
            if (0..game_engine::System::CHALLENGE_MAX_SLOTS).any(|slot| {
                setup
                    .lobby()
                    .get_slot(slot)
                    .is_some_and(|entry| entry.is_human())
            }) {
                set_host_skirmish_faction(&mut setup, definitions, faction)?;
            }
        }
        // Prefer live client skirmish setup (WND path); else golden 2-slot host config.
        let skirmish = if matches!(mode, GameMode::Skirmish) {
            #[cfg(feature = "game_client")]
            {
                crate::skirmish_config::config_from_client_skirmish_setup_with_definitions(
                    &lock_or_recover(&self.control.game_client.skirmish_setup()),
                    Some(map.as_str()),
                    self.game_logic.definitions.player_setup.player_template_definitions.as_ref(),
                    self.game_logic.definitions.player_setup.multiplayer_definitions.as_deref()
                        .ok_or("receiving world has no multiplayer settings")?,
                )
                .or_else(|| Some(host_fallback_skirmish(&map, args.get("faction").map(String::as_str))))
            }
            #[cfg(not(feature = "game_client"))]
            {
                Some(host_fallback_skirmish(&map, args.get("faction").map(String::as_str)))
            }
        } else {
            None
        };
        let faction = args
            .get("faction")
            .cloned()
            .or_else(|| {
                skirmish
                    .as_ref()
                    .map(crate::skirmish_config::local_faction_from_config)
            })
            .unwrap_or_else(|| "USA".to_string());
        self.set_runtime_host_ui_screen_override(None);
        self.start_game_from_ui(HostStartRequest::without_player_template(
            mode, faction, map, skirmish,
        ))?;
        // start_game_from_ui transitions Loading -> InGame internally
        Ok(())
    }
    // WND parity: enqueue MSG_NEW_GAME on the common stream so Menu drain
    // (take_pending_new_game_start_request) is exercised on the live engine.

    pub(super) fn runtime_host_cmd_queue_new_game(
        &mut self,
        args: &HashMap<String, String>,
    ) -> Result<(), String> {
        use game_engine::common::message_stream::{get_message_stream, GameMessageType};
        let mode_code = args
            .get("mode")
            .and_then(|m| match m.trim().to_ascii_lowercase().as_str() {
                "skirmish" | "2" => Some(2),
                "single" | "sp" | "0" => Some(0),
                "lan" | "1" => Some(1),
                "replay" | "3" => Some(3),
                _ => m.trim().parse::<i32>().ok(),
            })
            .unwrap_or(2);
        let map = args
            .get("map")
            .cloned()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_SKIRMISH_MAP.to_string());
        #[cfg(feature = "game_client")]
        {
            // Seed client setup map so config_from_client can resolve.
            let setup_handle = self.control.game_client.skirmish_setup();

            let mut setup = lock_or_recover(&setup_handle);
            setup.set_selected_map(map.clone());
            setup.lobby_mut().set_map(map.clone());
            if setup
                .lobby()
                .get_slot(0)
                .map(|s| !s.is_occupied())
                .unwrap_or(true)
            {
                use game_client::gui::skirmish_setup::SlotState;
                if let Some(slot) = setup.lobby_mut().get_slot_mut(0) {
                    slot.set_state(SlotState::Player, "Player".into(), 1);
                    slot.set_player_template(-1);
                    slot.set_team_number(0);
                    slot.set_start_pos(0);
                }
                if let Some(slot) = setup.lobby_mut().get_slot_mut(1) {
                    slot.set_state(SlotState::MedAI, "AI".into(), 0);
                    slot.set_player_template(-1);
                    slot.set_team_number(1);
                    slot.set_start_pos(1);
                }
            }
            // The queued path freezes GameInfo before the launch label is
            // applied. Resolve the explicit local side after seeding empty
            // slots, just as the direct start path does for a populated lobby.
            if mode_code == 2
                && let Some(faction) = args.get("faction")
                && !faction.trim().eq_ignore_ascii_case("random")
                && !faction.trim().is_empty()
            {
                let definitions = self.game_logic.definitions.player_setup.player_template_definitions.as_ref()
                    .ok_or("receiving world has no player template definitions")?;
                set_host_skirmish_faction(&mut setup, definitions, faction)?;
            }
        }
        let configured_rate = self.clock.fps_limiter.configured_rate();
        let msg = self.host_message_stream_mut().append_message(GameMessageType::NewGame);
        msg.append_integer_argument(mode_code);
        msg.append_integer_argument(1); // DIFFICULTY_NORMAL
        msg.append_integer_argument(0); // rank points
        // Carry the launch rate into MSG_NEW_GAME. A hard-coded 30 here
        // replaced the benchmark's -fps or -nofpslimit at match admission.
        msg.append_integer_argument(configured_rate);

        // Keep the map on this queued request when an earlier Shell command
        // defers its drain.
        msg.set_owned_new_game_map(map.clone());
        info!("Runtime host queued NewGame mode_code={mode_code} map={map}");
        // Peek + host start, then deliver all surviving client messages to
        // the newly installed Main owner before dropping NewGame leftovers.
        if let Some(request) = self.take_pending_new_game_start_request() {
            info!(
                "Runtime host NewGame drain: mode={:?} faction={} map={}",
                request.mode, request.faction, request.map
            );
            self.set_runtime_host_ui_screen_override(None);
            self.start_game_from_ui(request)?;
            #[cfg(feature = "game_client")]
            {
                self.pump_native_client_commands()?;
            }
            let _ = Self::take_new_game_dispatch_from_common_stream(
                self.host_message_stream_mut(),
            );
        } else {
            warn!("Runtime host queued NewGame but drain produced no start request");
            if self.transition.current_state != GameState::Menu {
                self.request_state_change(GameState::Menu);
            }
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "game_client"))]
mod faction_tests {
    use super::*;

    #[test]
    fn fallback_roster_uses_requested_promotion_template() {
        use crate::skirmish_config::SkirmishPlayerTemplateSelection::Exact;
        let config = host_fallback_skirmish("test", Some("China"));
        assert_eq!(config.slots[0].faction, "China");
        assert!(matches!(&config.slots[0].player_template, Exact { template_name, .. } if template_name == "FactionChina"));
        assert_eq!(config.slots[1].faction, "GLA");
    }

    #[test]
    fn explicit_faction_updates_receiving_gameinfo_not_peer() {
        let definitions = crate::skirmish_config::lobby_definition_tests::slot_definitions();
        let expected = definitions.find_template_index("FactionAmerica").unwrap() as i32;
        let mut owner = game_client::gui::skirmish_setup::SkirmishSetup::default();
        let mut peer = game_client::gui::skirmish_setup::SkirmishSetup::default();
        for setup in [&mut owner, &mut peer] {
            let info = setup.lobby_mut();
            let ip = info.get_local_ip();
            let slot = info.get_slot_mut(0).unwrap();
            slot.set_state(game_client::gui::skirmish_setup::SlotState::Player, "Player".into(), ip);
            slot.set_player_template(-1);
        }
        set_host_skirmish_faction(&mut owner, &definitions, "USA").unwrap();
        assert_eq!(owner.lobby().get_slot(0).unwrap().get_player_template(), expected);
        assert_eq!(peer.lobby().get_slot(0).unwrap().get_player_template(), -1);
        assert!(set_host_skirmish_faction(&mut owner, &definitions, "invalid").is_err());
        assert_eq!(owner.lobby().get_slot(0).unwrap().get_player_template(), expected);
    }
}
