//! Match-start orchestration for `CnCGameEngine`.
//!
//! Reads top-to-bottom as the admission pipeline for starting a new match:
//! 1. [`CnCGameEngine::park_host_start_request`] validates the request, drops
//!    any competing startup worker, enters `GameState::Loading`, and parks the
//!    blocking map load for the next Loading tick.
//! 2. [`CnCGameEngine::complete_parked_match_start`] freezes LAN endpoints,
//!    captures replay headers, resets subsystems, spawns the chunky map preload
//!    worker, admits rosters/challenge slots/recording, and hands off a
//!    [`PreparedMap`].
//! 3. [`CnCGameEngine::load_prepared_map`] joins the preload, loads the map,
//!    seeds presentation, transitions into the loaded mode, syncs terrain,
//!    minimap, and lighting, and positions the startup tactical camera.

mod camera;
mod engine_reset;
mod map_bootstrap;
mod roster_admission;
mod world_overlays;
pub(crate) use world_overlays::PLAN_DRAWABLES;

use std::time::Duration;

use crate::platform::MonotonicInstant as Instant;

use log::{error, info, warn};

use super::{
    CnCGameEngine, DEFAULT_SKIRMISH_MAP, GameMode, GameState, HostStartRequest, PendingMatchStart,
};
#[cfg(test)]
use super::{Mat4, Vec3, mouse::w3d_camera_constraint_offset};

#[cfg(test)]
pub(in crate::cnc_game_engine) use camera::{
    constrain_camera_target_to_map, native_camera_constraint_inset,
};
pub(in crate::cnc_game_engine) use camera::script_camera_shaker_rotations;
pub(in crate::cnc_game_engine) use roster_admission::restore_restart_local_slot;

use map_bootstrap::{SpawnedChunkyMapPreload, join_map_preload, spawn_owned_chunky_map_preload};
use roster_admission::RosterAdmission;

/// Admission inputs after the original roster, recorder and RNG work. The
/// single-window host can paint the resolved skirmish before joining the map
/// worker. No lobby data is read or randomized again on resume.
pub(super) struct PreparedMap {
    mode: GameMode,
    #[cfg(all(feature = "network", feature = "game_client"))]
    lan: Option<crate::live_multiplayer::LiveMultiplayerConfig>,
    pub(super) map_name: String,
    map_preload: Option<SpawnedChunkyMapPreload>,
    initial_rank: i32,
    is_challenge_session: bool,
    interactive_start_from_menu: bool,
    completion_started: Instant,
    reset_elapsed: Duration,
    roster_setup_elapsed: Duration,
}

impl CnCGameEngine {
    /// GameLogic.cpp:1143: each admitted new game disables TiVO. Detached
    /// startup/restore candidates cannot write the receiving Engine; their
    /// reset is admitted at commit, before any saved Native continuation.
    pub(super) fn reset_replay_pacing_for_new_game(&mut self) {
        self.replay.seek_target = None;
        self.replay.fast_forward = false;
    }

    /// Restart the simulation with UI-selected parameters and refresh view/minimap.
    /// Via `host_start_game_from_ui`.
    pub(super) fn start_game_from_ui(&mut self, request: HostStartRequest) -> Result<(), String> {
        self.host_start_game_from_ui(request)
    }

    pub(super) fn host_start_game_from_ui(
        &mut self,
        request: HostStartRequest,
    ) -> Result<(), String> {
        #[cfg(all(feature = "network", feature = "game_client"))]
        if matches!(request.mode, GameMode::Lan | GameMode::Multiplayer) {
            // Report a busy interface while the current lobby can still retry.
            let lan = self.lan_launch_config(request.skirmish.as_ref())?;
            drop(
                std::net::UdpSocket::bind(lan.bind_addr)
                    .map_err(|e| format!("Cannot open {} for this match. {e}", lan.bind_addr))?,
            );
        }
        let _ = self.park_host_start_request(request, false)?;
        Ok(())
    }

    pub(super) fn host_start_game_from_command_phase(
        &mut self,
        request: HostStartRequest,
    ) -> Result<bool, String> {
        self.park_host_start_request(request, true)
    }

    fn park_host_start_request(
        &mut self,
        request: HostStartRequest,
        source_command: bool,
    ) -> Result<bool, String> {
        self.require_native_world_boundary("park new match")
            .map_err(|error| error.to_string())?;
        let HostStartRequest {
            mode,
            faction,
            map,
            skirmish,
            restart_local_slot,
            player_template,
            game_info_starting_cash,
            is_campaign_session,
            is_challenge_session,
            difficulty_code,
            recorder_dispatch,
        } = request;

        // C++ MSG_NEW_GAME GAME_SHELL is Shell::showShellMap, not a match start.
        // Loading/headless/runtime-host drains that treat it as UI start load
        // Defcon6 and abandon the ShellMapMD worker.
        if matches!(mode, GameMode::Shell) && !source_command {
            info!("host_start_game_from_ui: ignore GAME_SHELL (shell map, not a match)");
            return Ok(false);
        }

        // A typed shell descriptor is only meaningful for C++ single-player
        // Campaign/Challenge GameInfo. Do not let an accidental direct
        // skirmish/runtime call attach it to a different start path.
        if player_template.is_some() && !matches!(mode, GameMode::SinglePlayer) {
            warn!(
                "Rejecting PlayerTemplate identity on non-single-player start mode {:?}",
                mode
            );
            return Ok(false);
        }

        let faction_team = Self::team_from_faction(&faction);
        if let Some(player_template) = player_template.as_ref()
            && player_template.base_team() != Some(faction_team)
        {
            warn!(
                "Rejecting PlayerTemplate '{}' whose exact base side no longer matches requested team {:?}",
                player_template.template_name, faction_team
            );
            return Ok(false);
        }

        if !map.trim().is_empty() {
            // C++ pending-file consumption updates writable mapName before
            // the load attempt. Keep that continuation on the receiving Main
            // for every accepted start request, including direct save/restart
            // paths that do not use the generic NewGame builder.
            self.transition.application_map_fallback = Some(map.clone());
        }

        // Capture provenance before moving Menu -> Loading. Only a Loading
        // NewGame drain may reuse latched menu evidence; restarts and host
        // start_game calls must not.
        let interactive_start_from_menu = self.transition.current_state == GameState::Menu
            || (self.transition.current_state == GameState::Loading
                && self.host.interactive_playability.menu_wnd_click
                && self.host.interactive_playability.skirmish_path);

        // A still-running boot worker must not overwrite this match start (or
        // keep finalize_startup_map_load pointed at Menu) after we leave Loading.
        self.abandon_startup_load_worker();
        if let Some(max_fps) = recorder_dispatch.and_then(|dispatch| dispatch.max_fps) {
            // Abandoning a competing boot worker restores its pending mutation,
            // then this accepted NewGame re-applies its own.
            self.clock.fps_limiter.apply_new_game(max_fps);
        }
        info!("host_start_game_from_ui: abandoned boot worker");

        // Mark MainMenu as starting a match so shutdown skips reverse-animate
        // (windowed host start was SIGSEGV'ing mid MainMenuShutdown / hide_shell).
        #[cfg(feature = "game_client")]
        if mode != GameMode::Shell {
            let _ = self.with_receiving_menu_effects(|effects| {
                game_client::gui::mark_host_match_start(effects)
            });
        }
        if source_command && mode == GameMode::SinglePlayer {
            self.destroy_source_new_game_background();
        }

        // Show loading screen before starting map load (matches C++ loading screen flow).
        #[cfg(feature = "game_client")]
        if !matches!(
            mode,
            GameMode::Skirmish | GameMode::Lan | GameMode::Multiplayer
        ) {
            self.prepare_cpp_load_screen_for_mode(mode, false);
        }
        if mode == GameMode::Shell {
            // Source shell preparation retains MainMenu and does not hideShell.
            // Only the application loading pump is selected for the parked map.
            self.transition.current_state = GameState::Loading;
        } else if matches!(
            mode,
            GameMode::Skirmish | GameMode::Lan | GameMode::Multiplayer
        ) {
            // GameLogic.cpp fills factions, colours and start positions before
            // initializing MultiPlayerLoadScreen.
            self.enter_loading_without_screen("Loading assets...")?;
        } else {
            self.transition_to_state(GameState::Loading)?;
        }
        info!("host_start_game_from_ui: state=Loading");

        // Prelude playback is advanced by subsequent Loading ticks so winit can
        // deliver focus/close events between decoder steps.
        #[cfg(feature = "game_client")]
        if let Some(kind) = self.startup.active_load_screen {
            self.with_receiving_load_screen_audio(|runtime| {
                game_client::gui::load_screen::begin_nonblocking_load_screen_prelude(kind, runtime);
            });
        }

        // Park the blocking map load for the next Loading tick so runtime-host
        // observers see `state=Loading` before `host_load_map_or_default` runs.
        self.transition.pending_match_start = Some(PendingMatchStart {
            replay_seek_target: None,
            request: HostStartRequest {
                mode,
                faction,
                map,
                skirmish,
                restart_local_slot,
                player_template,
                game_info_starting_cash,
                is_campaign_session,
                is_challenge_session,
                difficulty_code,
                recorder_dispatch,
            },
            interactive_start_from_menu,
            source_command,
            prelude_retry_at: Instant::now(),
        });
        info!("host_start_game_from_ui: parked match start for next Loading tick");
        Ok(true)
    }

    /// Finish a parked UI start: `host_load_map_or_default` then InGame.
    ///
    /// Called from the Loading tick after status has been published.
    pub(super) fn complete_parked_match_start(
        &mut self,
        pending: PendingMatchStart,
    ) -> Result<(), String> {
        let completion_started = Instant::now();
        self.require_native_world_boundary("complete parked match")
            .map_err(|error| error.to_string())?;
        let HostStartRequest {
            mode,
            faction,
            map,
            skirmish,
            restart_local_slot,
            player_template,
            game_info_starting_cash,
            is_campaign_session,
            is_challenge_session,
            difficulty_code,
            recorder_dispatch,
        } = pending.request;

        // Client reset may clear lobby state. Freeze peer addresses now and
        // admit them against exactly the GameInfo selected at Start.
        #[cfg(all(feature = "network", feature = "game_client"))]
        let lan = if matches!(mode, GameMode::Lan | GameMode::Multiplayer) {
            match self.lan_launch_config(skirmish.as_ref()) {
                Ok(config) => Some(config),
                Err(error) => return self.leave_lan_game(error),
            }
        } else {
            None
        };

        let interactive_start_from_menu = pending.interactive_start_from_menu;
        let faction_team = Self::team_from_faction(&faction);

        // Capture playback's retained header before subsystem reset can reset
        // the application Recorder.
        let Some(replay_inputs) = self.capture_replay_start_inputs(mode)? else {
            return Ok(());
        };

        // MSG_NEW_GAME calls prepareNewGame/startNewGame without resetting the
        // engine; a preceding MSG_CLEAR_GAME_DATA already performed its reset.
        let reset_started = Instant::now();
        let reset = if pending.source_command {
            Ok(())
        } else if replay_inputs.is_some() {
            self.host_reset_for_admitted_replay_start()
        } else if mode == GameMode::Shell {
            self.host_reset_for_clear_game_data()
        } else {
            self.host_game_engine_reset()
        };
        reset.map_err(|error| error.to_string())?;
        self.reset_replay_pacing_for_new_game();
        self.replay.seek_target = pending.replay_seek_target;
        self.host_clear_match();
        let reset_elapsed = reset_started.elapsed();
        let roster_setup_started = Instant::now();
        info!("host_start_game_from_ui: match residuals cleared");

        if replay_inputs.is_none()
            && let Some(seed) = std::env::var("GENERALS_CROWD_SEED")
                .ok()
                .and_then(|value| value.parse::<u32>().ok())
        {
            self.host_game_logic_mut().set_logic_random_seed(seed);
        } else if replay_inputs.is_none() && matches!(mode, GameMode::SinglePlayer | GameMode::Shell) {
            // Campaign/Challenge and Shell starts select seed 0 in C++ menus.
            self.host_game_logic_mut().set_logic_random_seed(0);
        }

        // Empty UI map -> DEFAULT_SKIRMISH_MAP (Defcon6) before shell-residual
        // rejection; never start skirmish on boot ShellMapMD when a real map exists.
        let map = if map.trim().is_empty() && mode != GameMode::Shell {
            DEFAULT_SKIRMISH_MAP.to_string()
        } else {
            map
        };
        let map_name = if mode == GameMode::Shell {
            map
        } else {
            self.resolve_skirmish_start_map_name(mode, map)
        };

        // Overlap pure map read/decompression with roster setup via an immutable
        // archive snapshot. A synthesized skirmish roster probes the same map
        // first, so it spawns the preload worker right after that shape probe.
        let preload_after_skirmish_shape = mode == GameMode::Skirmish && skirmish.is_none();
        let mut map_preload = if preload_after_skirmish_shape {
            None
        } else {
            spawn_owned_chunky_map_preload(&self.application.application_assets, &map_name)
        };

        info!(
            "UI requested start: mode={:?}, faction={}, map={}, skirmish_slots={}",
            mode,
            faction_team.get_name(),
            map_name,
            skirmish
                .as_ref()
                .map(|c| c.slots.iter().filter(|s| s.is_active).count())
                .unwrap_or(0)
        );

        let skirmish = match self.admit_match_roster(
            mode,
            &faction,
            faction_team,
            &map_name,
            skirmish,
            restart_local_slot,
            player_template,
            is_campaign_session,
            is_challenge_session,
            difficulty_code,
            &mut map_preload,
        )? {
            RosterAdmission::Admitted(skirmish) => skirmish,
            RosterAdmission::Aborted => return Ok(()),
        };

        if let Some(code) = difficulty_code {
            self.host_game_logic_mut()
                .prepare_native_command_difficulty(code);
        }
        self.game_logic
            .admit_campaign_session(is_campaign_session, is_challenge_session);

        #[cfg(feature = "game_client")]
        {
            if is_challenge_session {
                self.admit_challenge_game_info(&map_name, game_info_starting_cash)?;
            }
            let campaign_manager = self.control.game_client.campaign_manager_mut();
            if !is_campaign_session {
                campaign_manager.set_campaign("");
                campaign_manager.clear_challenge_game_info();
            }
            campaign_manager.set_victorious(false);
        }

        self.destroy_source_new_game_background();
        self.record_new_game_for_admission(
            mode,
            &map_name,
            skirmish.as_ref(),
            difficulty_code,
            recorder_dispatch,
        );

        let admitted_lobby = mode == GameMode::Skirmish
            || (matches!(mode, GameMode::Lan | GameMode::Multiplayer) && skirmish.is_some());
        if !admitted_lobby {
            let default_starting_cash = self.transition.default_starting_cash;
            self.host_game_logic_mut().admit_new_game_starting_cash(
                replay_inputs
                    .map(|(_, cash)| cash)
                    .or(game_info_starting_cash),
                default_starting_cash,
            );
        }
        #[cfg(feature = "game_client")]
        if admitted_lobby {
            self.show_new_skirmish_load_screen(&map_name)?;
        }
        info!("host_start_game_from_ui: new game started, loading requested map={map_name}");

        let prepared = PreparedMap {
            #[cfg(all(feature = "network", feature = "game_client"))]
            lan,
            mode,
            map_name,
            map_preload,
            initial_rank: recorder_dispatch.map_or(0, |dispatch| dispatch.rank_points),
            is_challenge_session,
            interactive_start_from_menu,
            completion_started,
            reset_elapsed,
            roster_setup_elapsed: roster_setup_started.elapsed(),
        };
        #[cfg(gpui_menu_native)]
        if admitted_lobby
            && self.startup.loading_overlay_active
            && let Some(host) = self.application.gpui_menu.as_mut().filter(|host| host.in_process_mode)
        {
            host.prepared_map = Some(prepared);
            return Ok(());
        }
        self.load_prepared_map(prepared)
    }

    pub(super) fn load_prepared_map(&mut self, prepared: PreparedMap) -> Result<(), String> {
        let PreparedMap {
            #[cfg(all(feature = "network", feature = "game_client"))]
            lan,
            mode,
            map_name,
            map_preload,
            initial_rank,
            is_challenge_session,
            interactive_start_from_menu,
            completion_started,
            reset_elapsed,
            roster_setup_elapsed,
        } = prepared;
        let offline_mode = matches!(mode, GameMode::SinglePlayer | GameMode::Skirmish);
        // The last world is gone and nothing of the new one stands yet.
        self.reload_edited_mod();

        // Only continue when either the requested map or the explicit default
        // reached GameLogic's successful load tail.
        let map_load_started = Instant::now();
        let preloaded_chunky = join_map_preload(&self.application.application_assets, map_preload);
        let Some(loaded_map_name) = self.host_load_map_or_default(&map_name, preloaded_chunky)
        else {
            #[cfg(all(feature = "network", feature = "game_client"))]
            if lan.is_some() {
                return self.leave_lan_game("Could not load the selected LAN map.".into());
            }
            error!(
                "Cannot start {:?}: neither requested map '{}' nor fallback '{}' loaded",
                mode, map_name, DEFAULT_SKIRMISH_MAP
            );
            self.return_to_main_menu_after_match()?;
            return Ok(());
        };
        #[cfg(all(feature = "network", feature = "game_client"))]
        if lan.is_some() && loaded_map_name != map_name {
            return self.leave_lan_game("Could not load the selected LAN map.".into());
        }
        let map_load_elapsed = map_load_started.elapsed();

        // PlayerList::newGame reserves zero for neutral and reassigns the
        // human after the authored sides. Retire the temporary bootstrap ID.
        if matches!(
            mode,
            GameMode::SinglePlayer | GameMode::Lan | GameMode::Multiplayer
        ) && let Some(local) = self.game_logic.local_player_id()
        {
            self.current_player_id = local;
            #[cfg(feature = "game_client")]
            self.control.game_client.set_local_player_id(local as i32);
        }

        // C++ GameLogic.cpp:2009-2010 initializes replay controls after map
        // admission/preload and before resetting the tactical startup camera.
        #[cfg(feature = "game_client")]
        self.initialize_receiving_replay_controls();
        self.game_logic
            .set_rank_points_to_add_at_game_start(initial_rank);
        if mode == GameMode::SinglePlayer {
            self.game_logic
                .admit_native_initial_rank_points(initial_rank);
        }
        info!(
            "host_start_game_from_ui: map load done (requested='{}', loaded='{}')",
            map_name, loaded_map_name
        );

        // Selected mode and residuals become authoritative only after load succeeds.
        self.match_view.game_mode = Some(mode);
        self.render.render_pipeline.set_presentation_frame(None);
        self.last_presentation_frame = None;
        self.simulation.last_tick_meta = None;
        self.simulation.sim_feedback.clear();
        self.match_view.map_name = Some(loaded_map_name.clone());
        self.match_view.local_player_id = Some(self.current_player_id);
        self.host_refresh_match_sim_from_logic();

        // Reset transient state.
        self.host_set_paused(false);
        self.outcome.match_over = false;
        self.outcome.victory_summary = None;
        self.selection.selected_objects.clear();

        // Leave Loading BEFORE heightmap/minimap GPU hydration so windowed
        // sit-through cannot stall in Loading.
        info!("host_start_game_from_ui: seeding presentation");
        let presentation_seed_started = Instant::now();
        if let Err(error) = self.seed_presentation_after_match_start() {
            #[cfg(all(feature = "network", feature = "game_client"))]
            if lan.is_some() {
                return self.leave_lan_game(format!("Cannot display the LAN match: {error}"));
            }
            error!("Match start cannot complete native presentation: {error}");
            return Ok(());
        }
        let presentation_seed_elapsed = presentation_seed_started.elapsed();
        info!(
            "host_start_game_from_ui: transition to loaded mode {:?}",
            mode
        );

        // Stay in Loading while LAN peers finish loading.
        #[cfg(all(feature = "network", feature = "game_client"))]
        if let Some(config) = lan
            && let Err(error) = self.start_lan_loading_wait(config)
        {
            return self.leave_lan_game(error);
        }
        if !matches!(mode, GameMode::Lan | GameMode::Multiplayer) || self.live_multiplayer.is_none()
        {
            self.transition_to_state(if mode == GameMode::Shell {
                GameState::Menu
            } else {
                GameState::InGame
            })?;
        }

        info!(
            "host_start_game_from_ui: pre-note menu_click={} was_menu={} offline={}",
            self.host.interactive_playability.menu_wnd_click, interactive_start_from_menu, offline_mode
        );
        self.host.interactive_playability
            .note_offline_match_started(interactive_start_from_menu, offline_mode);
        info!(
            "host_start_game_from_ui: InGame menu_match={} menu_click={}",
            self.host.interactive_playability.match_started_from_menu_wnd,
            self.host.interactive_playability.menu_wnd_click
        );

        let post_ingame_started = Instant::now();
        let (terrain_sync_elapsed, minimap_elapsed) =
            match self.sync_loaded_map_presentation(&loaded_map_name) {
                Ok(timings) => timings,
                Err(error) => {
                    error!("Match start presentation environment unavailable: {error}");
                    return Ok(());
                }
            };
        self.initialize_startup_camera_for_loaded_map(is_challenge_session);

        if log::log_enabled!(log::Level::Info) {
            let misses = self
                .application.application_assets
                .lock()
                .ok()
                .map(|assets| assets.startup_asset_miss_summary());
            if let Some(misses) = misses {
                info!(
                    "Startup asset requests unresolved before first scene draw of '{loaded_map_name}': {misses}"
                );
            }
        }
        info!(
            "Match start completion timing: total={:.3}s reset={:.3}s roster_setup={:.3}s map_load={:.3}s presentation_seed={:.3}s post_ingame={:.3}s terrain_sync={:.3}s minimap={:.3}s",
            completion_started.elapsed().as_secs_f32(),
            reset_elapsed.as_secs_f32(),
            roster_setup_elapsed.as_secs_f32(),
            map_load_elapsed.as_secs_f32(),
            presentation_seed_elapsed.as_secs_f32(),
            post_ingame_started.elapsed().as_secs_f32(),
            terrain_sync_elapsed.as_secs_f32(),
            minimap_elapsed.as_secs_f32(),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "camera_constraint_tests.rs"]
mod camera_constraint_tests;
