//! The last half minute again, from any angle, and as a film to share.
//!
//! Every twenty seconds the match leaves a mark on the disk, and
//! the orders given since then are kept beside it. Watching again means going
//! back to a mark and letting the match run on those orders. The match itself
//! waits in a save of its own, and goes on where it was left.
use super::*;
use crate::command_system::{GameCommand, ReplayPendingState};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

const HZ: u32 = generals_sim::time::LOGIC_HZ;
const APART: u32 = 20 * HZ;
/// How far back a story should begin at least.
const BACK: u32 = 28 * HZ;
/// Three marks always reach back far enough.
const MARKS: u8 = 3;
/// Saves with this name belong to this file and stay out of every list.
pub(crate) const SLOT: &str = "last_moments_";

struct Mark { frame: u32, slot: String, writer: Option<JoinHandle<bool>> }

/// Being shown right now.
struct Show {
    from: u32,
    to: u32,
    slot: String,
    orders: Vec<(u32, GameCommand)>,
    paused: bool,
    /// The recording of the whole match, which does not see any of this.
    recording: ReplayPendingState,
}

#[derive(Default)]
pub(super) struct Rewind {
    epoch: u64,
    marks: VecDeque<Mark>,
    next: u8,
    orders: VecDeque<(u32, GameCommand)>,
    show: Option<Show>,
    pub(super) film: Option<super::clip_file::Film>,
    cutting: Option<JoinHandle<Result<PathBuf, String>>>,
}

/// What the bar under the picture needs to know.
pub(super) struct Shown { pub(super) at: f32, pub(super) length: f32, pub(super) paused: bool, pub(super) over: bool, pub(super) filming: bool }

impl Rewind {
    pub(super) fn showing(&self) -> bool { self.show.is_some() }
}

impl CnCGameEngine {
    pub(super) fn can_rewind(&self) -> bool {
        self.transition.current_state == GameState::InGame
            && self.transition.pending_state.is_none()
            && !self.outcome.match_over
            && !self.presentation_or_boot_in_replay_game()
            && !self.host_is_in_multiplayer_game()
            && self.modern_production_enabled()
            && matches!(self.presentation_or_live_game_mode(), GameMode::SinglePlayer | GameMode::Skirmish)
    }

    /// At the same boundary as every other automatic save.
    pub(super) fn tick_rewind(&mut self) {
        if self.rewind.cutting.as_ref().is_some_and(JoinHandle::is_finished) {
            let done = self.rewind.cutting.take().map(JoinHandle::join);
            self.host_push_info_message(&match done {
                Some(Ok(Ok(path))) => format!("Clip saved: {}", path.display()),
                Some(Ok(Err(why))) => format!("The clip could not be saved. {why}"),
                _ => "The clip could not be saved.".into(),
            });
        }
        if self.rewind.showing() || !self.can_rewind() || self.pause.game_paused || self.presentation_or_boot_time_frozen() { return; }
        let frame = self.presentation_or_boot_logic_frame();
        let epoch = self.render.host_direct_visual_world_epoch;
        let rewind = &mut self.rewind;
        if rewind.epoch != epoch || rewind.marks.back().is_some_and(|m| m.frame > frame) {
            // Another match. Nothing before it counts.
            rewind.epoch = epoch;
            rewind.marks.clear();
            rewind.orders.clear();
        }
        // The very start is a busy moment, and there is nothing to see yet.
        if frame < 5 * HZ || rewind.marks.back().is_some_and(|m| frame - m.frame < APART) { return; }
        let slot = format!("{SLOT}{}", rewind.next);
        rewind.next = (rewind.next + 1) % MARKS;
        if rewind.marks.len() >= usize::from(MARKS) { rewind.marks.pop_front(); }
        let oldest = rewind.marks.front().map_or(frame, |m| m.frame);
        rewind.orders.retain(|(at, _)| *at >= oldest);
        match self.leave_mark(&slot, frame) {
            Ok(mark) => self.rewind.marks.push_back(mark),
            Err(error) => {
                log::warn!("No mark to rewind to: {error}");
                // Try again after the usual time, not on every step.
                self.rewind.marks.push_back(Mark { frame, slot: String::new(), writer: None });
            }
        }
    }

    fn leave_mark(&mut self, slot: &str, frame: u32) -> Result<Mark, String> {
        let started = Instant::now();
        let info = self.build_save_info(slot, slot, slot, SaveFileType::AutoSave);
        let save = self.capture_host_save(slot, &info)?;
        log::info!("Rewind mark at {frame} captured in {:?}", started.elapsed());
        let writer = std::thread::Builder::new().name("rewind-mark".into()).stack_size(8 * 1024 * 1024)
            .spawn(move || save.write().map_err(|error| log::warn!("Rewind mark lost: {error}")).is_ok())
            .map_err(|error| error.to_string())?;
        Ok(Mark { frame, slot: slot.into(), writer: Some(writer) })
    }

    /// Right before a step of the match: keep its orders, or give it those it had.
    pub(super) fn rewind_orders(&mut self) {
        let frame = self.game_logic.get_current_frame() as u32;
        if let Some(show) = &self.rewind.show {
            self.game_logic.command_queue.clear();
            let first = show.orders.partition_point(|(at, _)| *at < frame);
            let due: Vec<_> = show.orders[first..].iter().take_while(|(at, _)| *at == frame).map(|(_, c)| c.clone()).collect();
            self.game_logic.command_queue.extend(due);
        } else if !self.rewind.marks.is_empty() {
            self.rewind.orders.extend(self.game_logic.command_queue.iter().map(|c| (frame, c.clone())));
        }
    }

    /// The match stands still at the end of the story and while it is paused.
    pub(super) fn rewind_holds(&self) -> bool {
        self.rewind.show.as_ref().is_some_and(|s| s.paused || self.presentation_or_boot_logic_frame() >= s.to)
    }

    pub(super) fn rewind_shown(&self) -> Option<Shown> {
        let s = self.rewind.show.as_ref()?;
        let frame = self.presentation_or_boot_logic_frame().clamp(s.from, s.to);
        Some(Shown {
            at: (frame - s.from) as f32 / HZ as f32, length: (s.to - s.from) as f32 / HZ as f32,
            paused: s.paused, over: frame >= s.to, filming: self.rewind.film.is_some(),
        })
    }

    /// Escape and Backspace go back to the match, space stops and goes on.
    /// The keys of the camera pass.
    pub(super) fn rewind_key(&mut self, key: &Key) -> bool {
        if !self.rewind.showing() {
            if !matches!(key, Key::Named(NamedKey::Backspace)) || !self.can_rewind() { return false; }
            if let Err(why) = self.start_rewind() { self.host_push_info_message(&why); }
            return true;
        }
        match key {
            Key::Named(NamedKey::Escape | NamedKey::Backspace) => self.rewind_back(),
            Key::Named(NamedKey::Space) => self.rewind_pause(),
            Key::Named(NamedKey::Enter) => self.rewind_film(),
            _ => {}
        }
        true
    }

    pub(super) fn rewind_pause(&mut self) {
        let over = self.rewind_shown().is_some_and(|s| s.over);
        if over { self.rewind_again(false); }
        else if let Some(show) = &mut self.rewind.show { show.paused = !show.paused; }
    }

    pub(super) fn start_rewind(&mut self) -> Result<(), String> {
        let now = self.presentation_or_boot_logic_frame();
        let epoch = self.render.host_direct_visual_world_epoch;
        let index = (self.rewind.epoch == epoch).then(|| {
            let marks = &self.rewind.marks;
            let good = |m: &Mark| !m.slot.is_empty() && m.frame + 3 * HZ < now;
            marks.iter().rposition(|m| good(m) && m.frame + BACK <= now).or_else(|| marks.iter().position(good))
        }).flatten().ok_or("Nothing to watch again yet.")?;
        self.acquire_host_world("watch again")?;
        let mark = &mut self.rewind.marks[index];
        if let Some(writer) = mark.writer.take() && !writer.join().unwrap_or(false) {
            mark.slot.clear();
            return Err("The last moments could not be read.".into());
        }
        let (from, slot) = (mark.frame, mark.slot.clone());
        let now_slot = format!("{SLOT}now");
        let info = self.build_save_info(&now_slot, &now_slot, &now_slot, SaveFileType::AutoSave);
        self.capture_host_save(&now_slot, &info)?.write().map_err(|e| e.to_string())?;
        let to = self.game_logic.get_current_frame() as u32;
        let recording = std::mem::take(&mut self.game_logic.timing.replay_pending);
        // The load wants a recorder it can ask about this match.
        if let Some(inputs) = recording.recorder_owned().owner_inputs() {
            self.game_logic.timing.replay_pending.reset_recorder_owned(inputs.clone());
        }
        let orders = self.rewind.orders.iter().filter(|(at, _)| *at >= from).cloned().collect();
        self.rewind.show = Some(Show { from, to, slot, orders, paused: false, recording });
        self.rewind_again(false);
        Ok(())
    }

    /// From the beginning, keeping the angle it is watched from.
    fn rewind_again(&mut self, film: bool) {
        let Some(slot) = self.rewind.show.as_ref().map(|s| s.slot.clone()) else { return };
        let view = self.camera_place();
        self.rewind.film = None;
        if let Err(error) = self.load_game_from_ui(&slot) {
            log::warn!("Could not go back to {slot}: {error}");
            self.rewind_back();
            return;
        }
        self.put_camera(view);
        self.last_moments_quiet();
        if let Some(show) = &mut self.rewind.show {
            show.paused = false;
            if film {
                let map = self.presentation_or_boot_map_name();
                let name = map.rsplit(['/', '\\']).next().unwrap_or_default().trim_end_matches(".map").to_owned();
                match super::clip_file::Film::new(&name) {
                    Ok(film) => self.rewind.film = Some(film),
                    Err(why) => self.host_push_info_message(&format!("The clip could not be saved. {why}")),
                }
            }
        }
    }

    pub(super) fn rewind_film(&mut self) {
        if self.rewind.cutting.is_some() { self.host_push_info_message("The last clip is still being saved."); return; }
        if self.rewind.film.is_none() && self.rewind.showing() { self.rewind_again(true); }
    }

    /// Right before a frame is drawn. The film gets what the player sees, as
    /// long as it takes, and once the story is over a thread finishes it.
    pub(super) fn roll_film(&mut self) {
        let over = self.rewind_shown().is_some_and(|s| s.over);
        if over && let Some(film) = self.rewind.film.take() {
            self.rewind.cutting = std::thread::Builder::new().name("clip".into()).spawn(move || film.cut()).ok();
        } else if let Some(film) = &mut self.rewind.film && let Some(sink) = film.next() {
            self.render.ww3d.lock().hand_picture(sink);
        }
    }

    /// Back to the match, exactly where it was left.
    pub(super) fn rewind_back(&mut self) {
        let Some(show) = self.rewind.show.take() else { return };
        self.rewind.film = None;
        if let Err(error) = self.load_game_from_ui(&format!("{SLOT}now")) {
            log::error!("Could not return to the match: {error}");
            self.host_push_info_message("Could not return to the match. It is kept in the automatic saves.");
            return;
        }
        self.game_logic.timing.replay_pending = show.recording;
        // The same match in a new skin: its marks still hold.
        self.rewind.epoch = self.render.host_direct_visual_world_epoch;
        self.rewind.marks.retain(|m| m.frame <= show.to);
        self.carry_squad_care_over();
    }

    fn last_moments_quiet(&mut self) {
        let player = self.current_player_id;
        self.game_logic.select_objects_no_sound(player, Vec::new());
        self.selection.selected_objects.clear();
    }

    fn camera_place(&self) -> (glam::Vec3, [f32; 3]) {
        let view = &self.game_logic.view.session_view;
        (view.target, [view.camera.camera_yaw_radians, view.camera.camera_pitch_radians, view.camera.camera_zoom])
    }

    fn put_camera(&mut self, (target, [yaw, pitch, zoom]): (glam::Vec3, [f32; 3])) {
        let camera = &mut self.game_logic.view.session_view.camera;
        (camera.camera_yaw_radians, camera.camera_pitch_radians, camera.camera_zoom) = (yaw, pitch, zoom);
        camera.invalidate_constraints();
        self.host_player_look_at(target);
        self.apply_camera_orbit_transform();
    }
}

/// Whether a save is one of these and nobody's business.
pub(crate) fn is_ours(save: &Path) -> bool {
    save.file_stem().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(SLOT))
}
