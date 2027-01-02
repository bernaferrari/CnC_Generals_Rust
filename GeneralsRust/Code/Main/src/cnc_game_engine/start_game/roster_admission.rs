//! Player, skirmish, challenge, replay, and LAN roster admission plus GENREP
//! recording setup for match start.

#[cfg(all(feature = "network", feature = "game_client"))]
use std::time::Duration;

use log::{info, warn};

use super::super::{CnCGameEngine, GameMode, StartupNewGameDispatch, Team};
use super::map_bootstrap::{SpawnedChunkyMapPreload, spawn_owned_chunky_map_preload};
use crate::game_logic::script_loader::{
    load_chunky_map, parse_player_start_waypoints_from_chunky, parse_runtime_sides_from_chunky,
};
use crate::game_logic::{GameLogic, PlayerTemplateIdentity};
#[cfg(all(feature = "network", feature = "game_client"))]
use crate::lock_or_recover;
use crate::skirmish_config::{
    GameRulesSnapshot, SkirmishMatchConfig, SkirmishPlayerTemplateSelection, SkirmishSlotConfig,
};
use game_engine::common::system::skirmish_game_info::SKIRMISH_MAX_SLOTS as MAX_SLOTS;
use game_engine::common::well_known_keys::{key_player_faction, key_player_name};

/// Minimum slot count for a synthesized Skirmish: the local human plus at
/// least one registered AI opponent. A C++ GameInfo session never launches a
/// zero-opponent skirmish, so neither may the synthesized fallback.
pub(super) const HOST_SYNTHESIZED_SKIRMISH_MIN_SLOTS: usize = 2;

/// Slot palette for starts with no C++ GameInfo MultiplayerSettings colors.
/// Slots 0/1 mirror the golden host pair (blue human, red first AI).
const HOST_SYNTHESIZED_SKIRMISH_COLORS: [(u8, u8, u8); 8] = [
    (0, 0, 200),
    (200, 0, 0),
    (0, 200, 0),
    (200, 200, 0),
    (0, 200, 200),
    (200, 0, 200),
    (200, 120, 0),
    (120, 120, 120),
];

/// Outcome of mode-specific roster admission before map load.
pub(super) enum RosterAdmission {
    Admitted(Option<SkirmishMatchConfig>),
    Aborted,
}

/// Map SidesList `playerFaction`/`playerName` identifiers to Main base-side
/// labels. Exact base sides only: civilians, observers, neutral sides, and
/// unknown authored sides are not skirmish competitors.
pub(super) fn host_base_faction_from_map_side(side_value: &str) -> Option<&'static str> {
    let value = side_value.trim().to_ascii_lowercase();
    let side = value
        .strip_prefix("faction")
        .or_else(|| value.strip_prefix("plyr"))
        .unwrap_or(value.as_str());
    match side {
        "america" | "usa" | "us" => Some("USA"),
        "china" => Some("China"),
        "gla" => Some("GLA"),
        _ => None,
    }
}

/// Resolve a requested local faction label into the pair every synthesized
/// slot needs: a display label plus the authoritative PlayerTemplate
/// selection. `Random` keeps C++ `PLAYERTEMPLATE_RANDOM` semantics and is
/// resolved once by the seeded authority path; an unrecognized label is
/// retained verbatim so `apply_skirmish_config` fails closed on it.
fn host_synthesized_player_template(faction: &str) -> (String, SkirmishPlayerTemplateSelection) {
    if faction.trim().eq_ignore_ascii_case("random") {
        return (
            "Random".to_string(),
            SkirmishPlayerTemplateSelection::Random,
        );
    }
    match host_base_faction_from_map_side(faction) {
        Some(base) => (
            base.to_string(),
            SkirmishPlayerTemplateSelection::base_faction(base),
        ),
        None => {
            let label = faction.trim().to_string();
            let selection = SkirmishPlayerTemplateSelection::base_faction(&label);
            (label, selection)
        }
    }
}

/// C++ GameLogic.cpp:1482-1497 — count occupied non-observer teams from a
/// network lobby's GameInfo to gate `MultiplayerScripts.scb` installation.
#[cfg(feature = "game_client")]
fn replay_info_num_teams(info: &game_engine::common::recorder::ReplayGameInfo) -> i32 {
    let mut num_teams = 0;
    let mut last_team = -1;
    for slot in &info.slots {
        if !slot.is_occupied || slot.is_observer || slot.player_template == -2 {
            continue;
        }
        if slot.team == -1 || slot.team != last_team {
            num_teams += 1;
            last_team = slot.team;
        }
    }
    num_teams
}

/// Return the resolved human start from this world's initial GameInfo, not
/// the synthetic ReplayObserver installed as the current local player.
pub(super) fn admitted_human_camera_start(world: &GameLogic) -> Option<i32> {
    let admission = world.definitions.player_setup.initial_skirmish_admission.as_ref()?;
    let local_slot = admission.local_slot? as usize;
    admission
        .config
        .slots
        .iter()
        .find(|slot| slot.slot_index == local_slot && slot.is_active && slot.is_human)
        .map(|slot| slot.start_position)
}

#[cfg(feature = "game_client")]
pub(super) fn admit_challenge_player_fields(
    world: &mut GameLogic,
    player_id: u32,
    start: i32,
    color_index: i32,
) -> Result<(), String> {
    let lookup = |settings: &game_engine::common::ini::ini_multiplayer::MultiplayerSettings| {
        let color = settings
            .color_definitions
            .get(usize::try_from(color_index).ok()?)?;
        let unpack = |rgb: u32| {
            (
                ((rgb >> 16) & 255) as u8,
                ((rgb >> 8) & 255) as u8,
                (rgb & 255) as u8,
            )
        };
        Some((unpack(color.get_color()), unpack(color.night_color)))
    };
    let (day, night) = match world.definitions.player_setup.multiplayer_definitions.as_deref() {
        Some(settings) => lookup(settings),
        None => game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(lookup),
    }
    .ok_or("Challenge selected color is absent from the receiving palette")?;
    let player = world
        .get_player_mut(player_id)
        .ok_or("Challenge local player is missing")?;
    player.start_position = start;
    player.color_rgb = day;
    player.color_night_rgb = night;
    Ok(())
}

#[cfg(feature = "game_client")]
pub(super) fn resolve_challenge_slot_randomness(
    slots: &mut [SkirmishSlotConfig],
    colors: &mut [i32],
    count: i32,
    map: &str,
    random: &game_engine::common::random_value::SessionRandom,
) -> Result<(), String> {
    if count <= 0 || slots.len() > count as usize || slots.len() != colors.len() {
        return Err("Challenge has no available multiplayer colors".into());
    }
    for i in (0..colors.len()).rev() {
        if colors[i] >= 0
            && colors[i] < count
            && colors
                .iter()
                .enumerate()
                .any(|(j, &color)| i != j && color == colors[i])
        {
            colors[i] = -1;
        }
    }
    for i in 0..colors.len() {
        if colors[i] < 0 || colors[i] >= count {
            loop {
                let color = random.next_int(0, count - 1);
                if !colors.contains(&color) {
                    colors[i] = color;
                    break;
                }
            }
        }
    }
    crate::skirmish_config::populate_random_start_position(slots, map, random);
    Ok(())
}

/// Build Skirmish slots for a start that carried no C++ GameInfo config.
///
/// Slot 0 is the local human on its requested faction; every remaining
/// authored map start becomes a Medium AI on the map's next playable side
/// (cycling through the base sides when the map lists fewer). Alliance teams
/// stay one per slot (free-for-all) like the C++ skirmish lobby defaults.
pub(super) fn host_synthesize_skirmish_slots(
    start_positions: &[i32],
    map_side_factions: &[&'static str],
    human_faction: &str,
) -> Vec<SkirmishSlotConfig> {
    let mut starts: Vec<i32> = start_positions.to_vec();
    if starts.len() < HOST_SYNTHESIZED_SKIRMISH_MIN_SLOTS {
        // Unknown map shape: keep the golden two-slot default rather than a
        // zero-opponent match.
        starts = (0..HOST_SYNTHESIZED_SKIRMISH_MIN_SLOTS as i32).collect();
    }
    starts.truncate(MAX_SLOTS);

    let (human_label, human_template) = host_synthesized_player_template(human_faction);
    let fallback_factions = ["USA", "GLA", "China"];
    let mut map_factions = map_side_factions.iter().copied();
    let mut fallback_index = 0usize;

    starts
        .iter()
        .enumerate()
        .map(|(slot_index, &start_position)| {
            let is_human = slot_index == 0;
            let (faction, player_template, ai_difficulty, player_name) = if is_human {
                (
                    human_label.clone(),
                    human_template.clone(),
                    None,
                    "Player".to_string(),
                )
            } else {
                let faction = map_factions.next().unwrap_or_else(|| {
                    let fallback = fallback_factions[fallback_index % fallback_factions.len()];
                    fallback_index += 1;
                    fallback
                });
                (
                    faction.to_string(),
                    SkirmishPlayerTemplateSelection::base_faction(faction),
                    Some("Medium".to_string()),
                    format!("{faction} AI"),
                )
            };
            SkirmishSlotConfig {
                slot_index,
                is_human,
                is_active: true,
                player_template,
                faction,
                color_rgb: HOST_SYNTHESIZED_SKIRMISH_COLORS
                    [slot_index % HOST_SYNTHESIZED_SKIRMISH_COLORS.len()],
                team: slot_index as i32,
                start_position,
                player_name,
                ai_difficulty,
            }
        })
        .collect()
}

/// Read the map's player-start and SidesList shape for slot synthesis.
///
/// Both sources come from a single chunky parse; a missing or unparseable map
/// yields the empty shape and the synthesizer keeps its two-slot default.
fn host_map_skirmish_shape(map_name: &str) -> (Vec<i32>, Vec<&'static str>) {
    let Ok(Some(chunky)) = load_chunky_map(map_name) else {
        return (Vec::new(), Vec::new());
    };
    let starts = parse_player_start_waypoints_from_chunky(&chunky).unwrap_or_default();
    let start_positions: Vec<i32> = starts.iter().map(|(idx, _, _)| *idx as i32).collect();
    let side_factions: Vec<&'static str> = parse_runtime_sides_from_chunky(&chunky)
        .map(|sides| {
            sides
                .side_dicts
                .iter()
                .filter_map(|dict| {
                    let faction = dict.get_ascii_string(key_player_faction());
                    let name = dict.get_ascii_string(key_player_name());
                    host_base_faction_from_map_side(&faction)
                        .or_else(|| host_base_faction_from_map_side(&name))
                })
                .collect()
        })
        .unwrap_or_default();
    (start_positions, side_factions)
}

/// Synthesize the C++ GameInfo-equivalent skirmish config for a start that
/// arrived without one (runtime-host `start_game`, WND NewGame drains).
fn host_synthesize_skirmish_config(map_name: &str, human_faction: &str) -> SkirmishMatchConfig {
    let (start_positions, map_side_factions) = host_map_skirmish_shape(map_name);
    SkirmishMatchConfig {
        source_game_info: None,
        recorded_palette: None,
        map: map_name.to_string(),
        // There is no live GameInfo seed here; 0 is the deterministic seed
        // the golden host config uses for the same situation.
        random_seed: 0,
        old_factions_only: false,
        rules: GameRulesSnapshot::default_rules(),
        slots: host_synthesize_skirmish_slots(&start_positions, &map_side_factions, human_faction),
    }
}

pub(in crate::cnc_game_engine) fn restore_restart_local_slot(world: &mut GameLogic, local: u32) -> Result<(), String> {
    if !world.select_local_player(Some(local)) {
        return Err("Restart lost the selected skirmish player".into());
    }
    let initial = world
        .definitions.player_setup.initial_skirmish_admission
        .as_deref_mut()
        .ok_or("Restart lost the initial skirmish setup")?;
    initial.local_slot = Some(local);
    initial.local_slot_from_client = true;
    Ok(())
}

impl CnCGameEngine {
    /// Convert a UI faction string into a Team.
    pub(super) fn team_from_faction(faction: &str) -> Team {
        match faction.to_ascii_lowercase().as_str() {
            "usa" | "us" | "america" => Team::USA,
            "gla" => Team::GLA,
            "china" => Team::China,
            _ => Team::USA,
        }
    }

    /// Freeze endpoint identities before the lobby can be reset by Loading.
    #[cfg(all(feature = "network", feature = "game_client"))]
    pub(super) fn lan_launch_config(
        &self,
        skirmish: Option<&SkirmishMatchConfig>,
    ) -> Result<crate::live_multiplayer::LiveMultiplayerConfig, String> {
        use crate::live_multiplayer::{DEFAULT_LAN_GAME_PORT, LiveMultiplayerSession};
        let shared = self.control.game_client.lan_setup();
        let setup = lock_or_recover(&shared);
        let info = setup.game_info();
        let (snapshot, local) = skirmish
            .and_then(|s| s.source_game_info.as_ref())
            .ok_or("Missing LAN match roster.")?;
        if *local != info.get_local_slot_num() || *snapshot != info.snapshot() {
            return Err("The LAN roster changed before launch.".into());
        }
        LiveMultiplayerSession::lan_config(&setup, DEFAULT_LAN_GAME_PORT)?
            .ok_or_else(|| "A LAN match needs at least two players.".into())
    }

    #[cfg(all(feature = "network", feature = "game_client"))]
    pub(in crate::cnc_game_engine) fn leave_lan_game(
        &mut self,
        reason: String,
    ) -> Result<(), String> {
        warn!("Leaving the LAN game: {reason}");
        self.return_to_main_menu_after_match()?;
        #[cfg(gpui_menu_native)]
        if self.application.gpui_menu.is_some() {
            self.report_lan_error(reason);
        }
        Ok(())
    }

    #[cfg(all(feature = "network", feature = "game_client"))]
    pub(super) fn start_lan_loading_wait(
        &mut self,
        config: crate::live_multiplayer::LiveMultiplayerConfig,
    ) -> Result<(), String> {
        if self.current_player_id != u32::from(config.local_player_id) {
            return Err("The loaded player does not match the LAN roster.".into());
        }
        let mut session = crate::live_multiplayer::LiveMultiplayerSession::start(config)?;
        if let Err(error) = session.begin_loading_wait(Duration::from_secs(60)) {
            session.quit_and_shutdown(None);
            return Err(error);
        }
        info!(
            "Waiting for LAN players on {} (slot {})",
            session.local_addr(),
            session.local_player_id()
        );
        self.live_multiplayer = Some(session);
        Ok(())
    }

    /// Capture playback's retained header before subsystem reset can reset the
    /// application Recorder. Returns `Ok(None)` if a Replay start was rejected
    /// and returned to Menu.
    pub(super) fn capture_replay_start_inputs(
        &mut self,
        mode: GameMode,
    ) -> Result<Option<Option<(u32, u32)>>, String> {
        if mode != GameMode::Replay {
            return Ok(Some(None));
        }
        let recorder = self.game_logic.timing.replay_pending.recorder_owned();
        if !recorder.is_playback() {
            warn!("Rejecting Replay start without receiving admitted Recorder");
            self.return_to_main_menu_after_match()?;
            return Ok(None);
        }
        let info = recorder.get_game_info();
        Ok(Some(Some((info.seed, info.starting_cash))))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn admit_match_roster(
        &mut self,
        mode: GameMode,
        faction: &str,
        faction_team: Team,
        map_name: &str,
        skirmish: Option<SkirmishMatchConfig>,
        restart_local_slot: Option<u32>,
        player_template: Option<PlayerTemplateIdentity>,
        is_campaign_session: bool,
        is_challenge_session: bool,
        difficulty_code: Option<i32>,
        map_preload: &mut Option<SpawnedChunkyMapPreload>,
    ) -> Result<RosterAdmission, String> {
        if mode == GameMode::Replay {
            let Some(config) = skirmish else {
                // All-closed original single-player headers are driven by
                // authored map sides, not by the generic USA/AI starter roster.
                self.game_logic.start_new_game_with_recorder_payload(
                    GameMode::Replay,
                    difficulty_code.unwrap_or(1),
                    0,
                    30,
                )?;
                self.game_logic.clear_all_players();
                return Ok(RosterAdmission::Admitted(None));
            };
            if let Err(error) = self.with_native_camera_effects(|world, effects| {
                crate::skirmish_config::apply_skirmish_config_for_mode_with_effects(
                    world,
                    &config,
                    GameMode::Replay,
                    effects,
                )
            }) {
                warn!("Rejecting recorded GameInfo admission before map load: {error}");
                self.return_to_main_menu_after_match()?;
                return Ok(RosterAdmission::Aborted);
            }
            if let Some(local) = self.game_logic.local_player_id() {
                self.current_player_id = local;
            }
            return Ok(RosterAdmission::Admitted(Some(config)));
        }

        if mode == GameMode::Skirmish {
            if let Some(config) = skirmish {
                if let Err(error) = self.host_apply_skirmish_config_authority(&config) {
                    // Never substitute a Team-only legacy start when an exact
                    // PlayerTemplate identity is stale or locked.
                    warn!("Rejecting configured Skirmish start before map load: {error}");
                    self.return_to_main_menu_after_match()?;
                    return Ok(RosterAdmission::Aborted);
                }
                if let Some(local) = restart_local_slot {
                    restore_restart_local_slot(&mut self.game_logic, local)?;
                    self.current_player_id = local;
                }
                return Ok(RosterAdmission::Admitted(Some(config)));
            }

            // Synthesize GameInfo slots from the map's player/start data so
            // starts without an explicit config still route the skirmish
            // authority (cash, templates, registered AI).
            let synthesized = host_synthesize_skirmish_config(map_name, faction);
            if map_preload.is_none() {
                *map_preload = spawn_owned_chunky_map_preload(&self.application.application_assets, map_name);
            }
            info!(
                "host_start_game_from_ui: synthesized skirmish config for '{}' ({} active slots, human faction {})",
                map_name,
                synthesized.slots.iter().filter(|s| s.is_active).count(),
                faction
            );
            if let Err(error) = self.host_apply_skirmish_config_authority(&synthesized) {
                warn!("Rejecting synthesized Skirmish start before map load: {error}");
                self.return_to_main_menu_after_match()?;
                return Ok(RosterAdmission::Aborted);
            }
            return Ok(RosterAdmission::Admitted(Some(synthesized)));
        }

        if matches!(mode, GameMode::Lan | GameMode::Multiplayer)
            && let Some(config) = skirmish
        {
            if let Err(error) = self.with_native_camera_effects(|world, effects| {
                crate::skirmish_config::apply_skirmish_config_for_mode_with_effects(
                    world, &config, mode, effects,
                )
            }) {
                #[cfg(all(feature = "network", feature = "game_client"))]
                {
                    self.leave_lan_game(error)?;
                    return Ok(RosterAdmission::Aborted);
                }
                #[cfg(not(all(feature = "network", feature = "game_client")))]
                {
                    warn!("Rejecting LAN GameInfo admission before map load: {error}");
                    self.return_to_main_menu_after_match()?;
                    return Ok(RosterAdmission::Aborted);
                }
            }
            if let Some(local) = self.game_logic.local_player_id() {
                self.current_player_id = local;
            }
            return Ok(RosterAdmission::Admitted(Some(config)));
        }

        match player_template {
            Some(player_template) => {
                // Campaign/Challenge rebuilds SidesList from its selected
                // PlayerTemplate and owns local player zero before binding.
                self.current_player_id = 0;
                info!(
                    "host_start_game_from_ui: exact PlayerTemplate start '{}'",
                    player_template.template_name
                );
                if !self.host_start_new_game_with_player_template(
                    mode,
                    faction_team,
                    player_template,
                    is_challenge_session,
                )? {
                    self.return_to_main_menu_after_match()?;
                    return Ok(RosterAdmission::Aborted);
                }
            }
            None => {
                info!("host_start_game_from_ui: host_start_new_game_with_faction(non-skirmish)");
                self.host_start_new_game_with_faction_in_session(
                    mode,
                    faction_team,
                    false,
                    is_campaign_session,
                    is_challenge_session,
                )?;
            }
        }
        Ok(RosterAdmission::Admitted(skirmish))
    }

    #[cfg(feature = "game_client")]
    pub(super) fn admit_challenge_game_info(
        &mut self,
        map_name: &str,
        game_info_starting_cash: Option<u32>,
    ) -> Result<(), String> {
        // TheChallengeGameInfo takes part in GameLogic's random color and
        // start selection before map sides and starting units are loaded.
        let manager = self.control.game_client.campaign_manager_mut();
        // The shell can release TheChallengeGameInfo before the queued
        // NewGame is drained. Rebuild the one human slot from the exact
        // template and cash carried by this launch, never a prior match.
        if manager.challenge_local_slot_index().is_none() {
            let index = self
                .game_logic
                .player_template_identity(self.current_player_id)
                .and_then(|identity| identity.template_index)
                .ok_or("Challenge launch lost its selected template index")?;
            let template = self
                .game_logic
                .resolved_player_template(self.current_player_id)
                .ok_or("Challenge launch lost its selected template")?;
            manager.init_challenge_game_info();
            manager.set_xfer_challenge_generals_player_template_num(index);
            manager.set_challenge_slot0_and_map(
                map_name.to_owned(),
                template.get_display_name().to_string(),
                index,
            );
            if let (Some(info), Some(cash)) =
                (manager.challenge_game_info_mut(), game_info_starting_cash)
            {
                info.starting_cash = cash;
            }
        }
        let local_slot = manager
            .challenge_local_slot_index()
            .ok_or("Challenge GameInfo has no local slot")?;
        let info = manager
            .challenge_game_info_mut()
            .ok_or("Challenge start has no receiving GameInfo")?;
        let count = self
            .game_logic
            .definitions.player_setup.multiplayer_definitions
            .as_ref()
            .map(|settings| settings.get_num_colors())
            .unwrap_or_else(|| {
                game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(|settings| {
                    settings.get_num_colors()
                })
            });
        if count <= 0 {
            return Err("Challenge start has no multiplayer colors".into());
        }
        let mut slots = Vec::new();
        let mut colors = Vec::new();
        for (index, slot) in info.slots.iter().enumerate() {
            if !slot.is_occupied() {
                continue;
            }
            if slot.player_template < 0 {
                return Err("Challenge GameInfo has unresolved player template".into());
            }
            slots.push(SkirmishSlotConfig {
                slot_index: index,
                is_human: slot.is_human(),
                is_active: true,
                player_template: SkirmishPlayerTemplateSelection::Exact {
                    template_name: String::new(),
                    template_index: slot.player_template,
                },
                faction: String::new(),
                color_rgb: (0, 0, 0),
                team: slot.team_number,
                start_position: slot.start_pos,
                player_name: String::new(),
                ai_difficulty: None,
            });
            colors.push(slot.color);
        }
        resolve_challenge_slot_randomness(
            &mut slots,
            &mut colors,
            count,
            map_name,
            &self.game_logic.timing.logic_random,
        )?;
        for (slot, &color) in slots.iter().zip(&colors) {
            let target = &mut info.slots[slot.slot_index];
            target.color = color;
            target.start_pos = slot.start_position;
        }
        let local_index = slots
            .iter()
            .position(|slot| slot.slot_index == local_slot && slot.is_human)
            .ok_or("Challenge local GameInfo slot is not human")?;
        admit_challenge_player_fields(
            &mut self.game_logic,
            self.current_player_id,
            slots[local_index].start_position,
            colors[local_index],
        )
    }

    pub(super) fn record_new_game_for_admission(
        &mut self,
        mode: GameMode,
        map_name: &str,
        skirmish: Option<&SkirmishMatchConfig>,
        difficulty_code: Option<i32>,
        recorder_dispatch: Option<StartupNewGameDispatch>,
    ) {
        if matches!(mode, GameMode::Replay | GameMode::Shell) {
            return;
        }
        let seed = self.game_logic.timing.logic_base_seed;
        self.game_logic
            .timing.replay_pending
            .reset_recorder_for_match_owned(map_name.to_owned(), seed);
        let difficulty = recorder_dispatch
            .map(|dispatch| dispatch.difficulty_code)
            .or(difficulty_code)
            .unwrap_or(1);
        let rank = recorder_dispatch
            .map(|dispatch| dispatch.rank_points)
            .unwrap_or(0);
        let max_fps = recorder_dispatch
            .and_then(|dispatch| dispatch.max_fps)
            .unwrap_or(30);
        let recordable = if let Some(admission) =
            self.game_logic.definitions.player_setup.initial_skirmish_admission.as_ref()
        {
            let lobby = skirmish.filter(|_| mode == GameMode::Skirmish);
            match crate::skirmish_config::replay_admission::recording_info_for_start(
                admission, lobby,
            ) {
                Ok((info, local)) => {
                    self.game_logic
                        .timing.replay_pending
                        .recording_lobby_owned(info, local);
                    true
                }
                Err(error) => {
                    warn!(
                        "Cannot represent native admission in GENREP: {error}; recording disabled for this start"
                    );
                    false
                }
            }
        } else if matches!(
            mode,
            GameMode::Lan | GameMode::Multiplayer | GameMode::Internet
        ) {
            // C++ Recorder.cpp:583-605 records the real LAN / GameSpy lobby,
            // and GameLogic.cpp:1479-1500 installs MultiplayerScripts.scb when
            // numTeams > 1.
            #[cfg(feature = "game_client")]
            if let Some((mut info, local)) = self
                .control.game_client
                .network_recording_lobby(mode == GameMode::Internet)
            {
                if info.map.trim().is_empty() || info.map == "NOMAP" {
                    info.map = map_name.to_owned();
                }
                if info.seed == 0 {
                    info.seed = seed;
                }
                self.game_logic
                    .set_install_multiplayer_scripts(replay_info_num_teams(&info) > 1);
                self.game_logic
                    .timing.replay_pending
                    .recording_lobby_owned(info, local);
            }
            true
        } else {
            true
        };
        if recordable {
            let rules = self.game_logic.rules.motion_rules;
            self.game_logic
                .timing.replay_pending
                .record_new_game_owned(mode, rules, seed, difficulty, rank, max_fps);
        }
    }
}
