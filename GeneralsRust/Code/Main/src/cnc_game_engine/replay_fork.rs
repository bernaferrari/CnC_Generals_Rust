//! Single-player practice from the completed, visible frame of a replay.
//! No map reload, recording rewrite, synthetic orders or extra simulation tick.
use super::*;
use crate::ai::AIDifficulty;

impl CnCGameEngine {
    pub(super) fn fork_replay(
        &mut self,
        target: Option<u32>,
        difficulty: AIDifficulty,
    ) -> Result<(), String> {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused)
            || self.outcome.match_over
            || self.replay.seek_target.is_some()
            || !self
                .game_logic
                .timing.replay_pending
                .recorder_owned()
                .is_playback()
            || self
                .game_logic
                .timing.replay_pending
                .recorder_owned()
                .owner_inputs()
                .is_none()
        {
            return Err("Start a replay and choose a point before the match ends.".into());
        }
        let local = take_control(&mut self.game_logic, target, difficulty)?;
        // Recorder::stop_playback emits ClearGameData. Reset just this reader
        // and its queued playback data, leaving the simulation intact.
        self.reset_receiving_recorder_at_engine_boundary();
        self.reset_replay_pacing_for_new_game();
        self.initialize_receiving_replay_controls();
        self.current_player_id = local;
        self.control.game_client.set_local_player_id(local as i32);
        self.match_view.game_mode = Some(GameMode::Skirmish);
        self.match_view.in_multiplayer = Some(false);
        self.transition.last_new_game_identity = None;
        self.saves.autosave_clock = Default::default();
        self.selection.selected_objects.clear();
        self.control.control_bar.clear_observer_target_owned();
        self.control.control_bar.discard_pending_command_clicks();
        self.control.control_bar.set_observer_mode(false);
        self.render.render_pipeline.set_presentation_frame(None);
        self.last_presentation_frame = None;
        self.simulation.last_tick_meta = None;
        self.simulation.sim_feedback.clear();
        self.control.last_ui_state = None;
        self.host_refresh_match_sim_from_logic();
        let side = crate::gameplay_layout::control_bar_local_player_side(&self.game_logic);
        self.set_owned_control_bar_scheme(&side);
        self.show_owned_control_bar(true);
        // Do not call the new-match seed path: it zeros cumulative statistics.
        if let Err(error) = self.host_ensure_presentation_frame_for_render() {
            log::warn!("Replay takeover will refresh on the next gameplay frame: {error}");
        }
        self.host_refresh_match_sim_from_logic();
        self.host_push_info_message(&format!("You control {side} · {difficulty:?} AI"));
        Ok(())
    }
}

/// The retail observer panel only lists the recorded human in a skirmish.
/// Practice may switch to any surviving side, including the recorded AI.
pub(super) fn playable_replay_slots(world: &GameLogic) -> Result<Vec<u32>, String> {
    if world.game_mode() != GameMode::Replay || world.script_interpreter().is_none() {
        return Err("Wait for the replay to finish loading.".into());
    }
    let admission = world
        .definitions.player_setup.initial_skirmish_admission
        .as_ref()
        .ok_or("Takeover is available for skirmish replays with player slots.")?;
    let mut playable = Vec::new();
    for slot in admission.config.slots.iter().filter(|s| s.is_active) {
        let id = slot.slot_index as u32;
        let player = world
            .get_player(id)
            .ok_or("The replay roster is incomplete.")?;
        if !player.is_observer && player.is_alive && player.team != Team::Neutral {
            playable.push(id);
        }
    }
    if let Some(first) = playable.first().copied() {
        let team = world
            .get_player(first)
            .ok_or("The replay roster is incomplete.")?
            .alliance_team;
        let mut opposing = false;
        for &id in playable.iter().skip(1) {
            let player = world
                .get_player(id)
                .ok_or("The replay roster is incomplete.")?;
            if team < 0 || player.alliance_team != team {
                opposing = true;
                break;
            }
        }
        if opposing {
            if let Some(local) = admission.local_slot
                && let Some(position) = playable.iter().position(|id| *id == local)
            {
                playable.rotate_left(position);
            }
            return Ok(playable);
        }
    }
    Err("No opposing player is still in the match.".into())
}

pub(super) fn take_control(
    world: &mut GameLogic,
    requested: Option<u32>,
    difficulty: AIDifficulty,
) -> Result<u32, String> {
    let playable = playable_replay_slots(world)?;
    let mut admission = world
        .definitions.player_setup.initial_skirmish_admission
        .clone()
        .ok_or("Takeover is available for skirmish replays with player slots.")?;
    let local = requested
        .or_else(|| playable.first().copied())
        .filter(|id| playable.contains(id))
        .ok_or("Choose a player still in the match.")?;
    let (code, level) = match difficulty {
        AIDifficulty::Easy => (0, "Easy"),
        AIDifficulty::Medium => (1, "Medium"),
        AIDifficulty::Hard => (2, "Hard"),
    };
    // The offline branch is a native lobby. Do not attach original GameInfo
    // bytes that still describe the old controllers to future saves.
    admission.local_slot = Some(local);
    admission.local_slot_from_client = true;
    admission.source = None;
    for slot in admission.config.slots.iter_mut().filter(|s| s.is_active) {
        let id = slot.slot_index as u32;
        if !playable.contains(&id) {
            continue;
        }
        slot.is_human = id == local;
        slot.ai_difficulty = (id != local).then(|| level.to_owned());
    }
    admission.validate()?;

    // All rejection paths precede the first change to the receiving world.
    if let Some(observer) = world.local_player_id() {
        world.select_objects_no_sound(observer, Vec::new());
    }
    world.prepare_native_command_mode(GameMode::Skirmish);
    world.prepare_native_command_difficulty(code);
    world.definitions.player_setup.replay_fork_origin = world.definitions.player_setup.initial_skirmish_admission.replace(admission);
    crate::skirmish_config::saved_admission::sync_fork_controllers(world);
    for id in playable {
        let human = id == local;
        if human {
            world.behavior.ai_manager.ai_players.remove(&id);
        } else if world.ai_manager_contains_player(id) {
            world.set_ai_difficulty(id, difficulty);
            world.set_ai_active(id, true);
        } else {
            let Some(faction) = world.get_player(id).map(|player| player.team) else {
                continue;
            };
            world.add_ai_opponent(id, faction, difficulty);
            if let Some(mut ai) = world.behavior.ai_manager.ai_players.remove(&id) {
                ai.adopt_replay_base(world);
                world.behavior.ai_manager.ai_players.insert(id, ai);
            }
        }
    }
    world.select_local_player(Some(local));
    world.select_objects_no_sound(local, Vec::new());
    world.set_radar_forced(false);
    world.view.radar.force_on(false);
    if let Ok(mut shroud) = world.services.world_services.shroud().lock() {
        shroud.refresh_radar_shroud_for_player_into(local, world.timing.frame, &mut world.view.radar);
    }
    Ok(local)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skirmish_config::{
        apply_skirmish_config_for_mode, golden_skirmish_config, lobby_definition_tests,
    };

    fn replay_world() -> GameLogic {
        let mut world = lobby_definition_tests::slot_world();
        let config =
            lobby_definition_tests::slot_config(&world, &golden_skirmish_config("Practice"));
        apply_skirmish_config_for_mode(&mut world, &config, GameMode::Replay).unwrap();
        world
    }

    #[test]
    fn replay_fork_changes_only_controllers_and_retains_played_position() {
        let mut world = replay_world();
        world.timing.frame = 555;
        world.get_player_mut(0).unwrap().resources.supplies = 123;
        world.get_player_mut(1).unwrap().resources.supplies = 655;
        let rng = world.timing.logic_random.seed_words();
        let local = take_control(&mut world, Some(1), AIDifficulty::Hard).unwrap();
        assert_eq!(local, 1);
        assert_eq!(world.local_player_id(), Some(1));
        assert_eq!(world.game_mode(), GameMode::Skirmish);
        assert_eq!(world.timing.frame, 555);
        assert_eq!(world.timing.logic_random.seed_words(), rng);
        assert_eq!(world.get_player(0).unwrap().resources.supplies, 123);
        assert_eq!(world.get_player(1).unwrap().resources.supplies, 655);
        assert!(world.get_player(1).unwrap().is_human);
        assert!(!world.ai_manager_contains_player(1));
        assert!(!world.get_player(0).unwrap().is_human);
        assert!(world.is_host_ai_active(0));
        assert_eq!(world.host_ai_difficulty(0), Some(AIDifficulty::Hard));
        let admission = world.definitions.player_setup.initial_skirmish_admission.as_ref().unwrap();
        admission.validate().unwrap();
        assert_eq!(admission.local_slot, Some(1));
        assert_eq!(
            admission.config.slots[0].ai_difficulty.as_deref(),
            Some("Hard")
        );
        assert!(take_control(&mut world, None, AIDifficulty::Medium).is_err());
    }

    #[test]
    fn replay_fork_picker_includes_ai_and_never_converts_a_finished_match() {
        let mut world = replay_world();
        assert_eq!(playable_replay_slots(&world).unwrap(), [0, 1]);
        let original = world.definitions.player_setup.initial_skirmish_admission.clone();
        world.get_player_mut(1).unwrap().is_alive = false;
        assert!(playable_replay_slots(&world).is_err());
        assert!(take_control(&mut world, Some(0), AIDifficulty::Easy).is_err());
        assert_eq!(world.game_mode(), GameMode::Replay);
        assert_eq!(world.definitions.player_setup.initial_skirmish_admission, original);
    }

    #[test]
    fn replay_fork_rejects_invalid_target_without_losing_replay() {
        let mut world = replay_world();
        let observer = world.local_player_id();
        let initial = world.definitions.player_setup.initial_skirmish_admission.clone();
        assert!(take_control(&mut world, Some(99), AIDifficulty::Hard).is_err());
        assert_eq!(world.local_player_id(), observer);
        assert_eq!(world.definitions.player_setup.initial_skirmish_admission, initial);
        assert_eq!(world.game_mode(), GameMode::Replay);
        assert_eq!(world.host_ai_difficulty(1), Some(AIDifficulty::Medium));
        assert_eq!(take_control(&mut world, None, AIDifficulty::Easy), Ok(0));
        assert_eq!(world.host_ai_difficulty(1), Some(AIDifficulty::Easy));
    }
}

impl CnCGameEngine {
    pub(super) fn replay_frame_count(&self) -> u32 {
        self.game_logic
            .timing.replay_pending
            .recorder_owned()
            .current_replay_frame_count()
    }

    pub(super) fn seek_replay(&mut self, target: u32) -> Result<(), String> {
        if self.game_logic.game_mode() != GameMode::Replay
            || !self
                .game_logic
                .timing.replay_pending
                .recorder_owned()
                .is_playback()
            || self.transition.current_state != GameState::InGame
        {
            return Err("Wait for the replay to finish loading.".into());
        }
        let duration = self.replay_frame_count();
        let target = if duration == 0 {
            target
        } else {
            target.min(duration - 1)
        };
        let frame = self.game_logic.timing.frame;
        if target < frame {
            self.require_native_world_boundary("Rewind replay")
                .map_err(|e| e.to_string())?;
            // Re-open on a private reader before retiring anything. The
            // original remains playable after missing files or bad headers.
            let reader = self.game_logic.timing.replay_pending.reopen_for_seek()?;
            if !self.clear_receiving_game_data(false)? {
                return Err("The current replay could not be restarted.".into());
            }
            self.game_logic.timing.replay_pending = reader;
            if let Some(seed) = self.game_logic.admit_replay_random_seed() {
                self.control.game_client.seed_presentation_random(seed);
                self.control.game_client
                    .particle_systems_mut()
                    .seed_presentation_random(seed);
            }
            self.dispatch_receiving_recorder_lifecycle()?;
            let pending = self
                .transition.pending_match_start
                .as_mut()
                .filter(|pending| pending.request.mode == GameMode::Replay)
                .ok_or("The replay could not be loaded.")?;
            // Keep an explicit target even for frame zero. The GPUI session
            // changes epoch on reload and must stay paused at the first frame.
            pending.replay_seek_target = Some(target);
            self.replay.seek_target = pending.replay_seek_target;
        } else {
            self.replay.seek_target = (target != frame).then_some(target);
        }
        self.replay.fast_forward = false;
        Ok(())
    }
}
