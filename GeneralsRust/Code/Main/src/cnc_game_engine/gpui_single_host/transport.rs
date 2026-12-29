//! Replay controls are siblings of the battlefield, so clicks cannot issue world orders.
use super::*;
use crate::ai::AIDifficulty;
use crate::cnc_game_engine::GameState;
use game_client::gui::control_bar::{
    ControlBar,
    control_bar_observer::{NativeObserverPlayer, NativeObserverRoster},
};

#[derive(Clone, Copy)]
enum Action {
    Pause,
    Speed,
    Stop,
    Seek(u32),
    Bookmark(u32),
    Stay,
    Fork,
    CycleSide(bool),
    Cancel,
    TakeOver(AIDifficulty),
}

const TRACK_WIDTH: f32 = 480.;
const SKIP_FRAMES: u32 = 15 * generals_sim::time::LOGIC_HZ;
const MARKER_LIMIT: u32 = 36;

fn track_width(viewport: f32) -> f32 {
    (viewport - 44.).clamp(1., TRACK_WIDTH)
}

fn seek_frame(x: f32, width: f32, count: u32) -> u32 {
    let fraction = ((x - width * 0.5) / track_width(width) + 0.5).clamp(0., 1.);
    ((fraction * count.saturating_sub(1) as f32).round() as u32).min(count.saturating_sub(1))
}

fn clock(frame: u32) -> String {
    let secs = frame / generals_sim::time::LOGIC_HZ;
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

/// Percent of work for this request, not position in the recording.
/// A backward seek replays from the beginning. Never show 100% early.
fn seek_percent(origin: u32, frame: u32, target: u32) -> u32 {
    if frame >= target {
        return 100;
    }
    let total = target.saturating_sub(origin).max(1);
    ((u64::from(frame.saturating_sub(origin)) * 100) / u64::from(total)) as u32
}

// Replay files contain orders. Do not claim an upgrade completed, an attack
// succeeded, or a player was defeated merely because an order was recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum OrderKind {
    Training,
    Construction,
    Attack,
    Upgrade,
    Promotion,
    Power,
    Surrender,
}

impl OrderKind {
    fn recorded(ty: &game_engine::common::message_stream::GameMessageType) -> Option<Self> {
        use game_engine::common::message_stream::GameMessageType::*;
        Some(match ty {
            QueueUnitCreate(..) => Self::Training,
            DozerConstruct(..) | DozerConstructLine(..) => Self::Construction,
            DoAttackObject(..)
            | DoAttackSquad(..)
            | DoAttackMoveTo(..)
            | DoForceAttackGround(..)
            | DoForceAttackObject(..) => Self::Attack,
            QueueUpgrade(..) => Self::Upgrade,
            PurchaseScience(..) => Self::Promotion,
            DoSpecialPower(..) | DoSpecialPowerAtObject(..) | DoSpecialPowerAtLocation(..) => {
                Self::Power
            }
            SelfDestruct(..) => Self::Surrender,
            _ => return None,
        })
    }

    fn appearance(self) -> (&'static str, u32) {
        match self {
            Self::Training => ("Training order", 0x89cdb8ff),
            Self::Construction => ("Build order", 0x89cdb8ff),
            Self::Attack => ("Attack order", 0xff9c84ff),
            Self::Upgrade => ("Upgrade order", 0xc0b1ffff),
            Self::Promotion => ("Promotion", 0xffd188ff),
            Self::Power => ("Special power order", 0xffd188ff),
            Self::Surrender => ("Surrender order", 0xff9c84ff),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Marker {
    frame: u32,
    player: i32,
    kind: OrderKind,
}

#[derive(Default)]
pub(in crate::cnc_game_engine) struct ReplayTimeline {
    epoch: Option<u64>,
    reader: Option<Box<game_engine::common::recorder::Recorder>>,
    cursor: u32,
    markers: Vec<Marker>,
    hover: Option<u32>,
    bookmarks: Vec<u32>,
    rewinding: bool,
    seek_origin: u32,
    index_pending: bool,
    dragging: bool,
    // Resetting the world for a rewind clears the selected observer target.
    // Keep its sparse player ID, never the old roster or a pointer into it.
    rewind_player: Option<i32>,
    practice_slots: Vec<u32>,
}

impl ReplayTimeline {
    fn toggle_bookmark(&mut self, frame: u32) {
        match self.bookmarks.binary_search(&frame) {
            Ok(index) => {
                self.bookmarks.remove(index);
            }
            Err(index) => self.bookmarks.insert(index, frame),
        }
    }

    fn stops(&self) -> impl Iterator<Item = u32> + '_ {
        self.markers
            .iter()
            .map(|m| m.frame)
            .chain(self.bookmarks.iter().copied())
    }

    fn record(&mut self, marker: Marker, duration: u32) {
        if marker.frame >= duration || marker.player < 0 {
            return;
        }
        // One representative order per interval, with at least 5 s between
        // bucket starts. Prefer a power or promotion over production spam.
        let span = duration
            .div_ceil(MARKER_LIMIT)
            .max(5 * generals_sim::time::LOGIC_HZ);
        if let Some(last) = self.markers.last_mut()
            && last.frame / span == marker.frame / span
        {
            if marker.kind > last.kind {
                *last = marker;
            }
        } else {
            self.markers.push(marker);
        }
    }

    // Indexing reopens the file on a second reader. Let the simulation
    // have the full seek budget and resume the order scan after landing.
    fn update_index(
        &mut self,
        duration: u32,
        seeking: bool,
        open: impl FnOnce() -> Option<Box<game_engine::common::recorder::Recorder>>,
    ) {
        if seeking {
            return;
        }
        if std::mem::take(&mut self.index_pending) {
            self.reader = open();
        }
        self.scan(duration);
    }

    fn scan(&mut self, duration: u32) {
        let Some(mut reader) = self.reader.take() else {
            return;
        };
        // Advance an independent reader only. No simulation, command dispatch,
        // callbacks, file writes or lifecycle messages on the visible reader.
        let start = Instant::now();
        for _ in 0..1024 {
            if self.cursor >= duration || !reader.is_analysis_in_progress() {
                return;
            }
            let frame = self.cursor;
            self.cursor += 1;
            reader.update_owned(frame, &[]);
            for order in reader.drain_pending_commands() {
                if let Some(kind) = OrderKind::recorded(order.get_type()) {
                    self.record(
                        Marker {
                            frame,
                            player: order.get_player_index(),
                            kind,
                        },
                        duration,
                    );
                }
            }
            if start.elapsed() >= Duration::from_micros(500) {
                break;
            }
        }
        self.reader = Some(reader);
    }

    fn hit(&self, x: f32, width: f32, count: u32) -> (u32, Option<Marker>) {
        let frame = seek_frame(x, width, count);
        let tolerance = 4.0 * count.saturating_sub(1) as f32 / track_width(width);
        let marker = self
            .markers
            .iter()
            .min_by_key(|m| m.frame.abs_diff(frame))
            .filter(|m| m.frame.abs_diff(frame) as f32 <= tolerance)
            .copied();
        // Both endpoints stay reachable even when a marker is just beside them.
        if frame == 0 || frame == count.saturating_sub(1) {
            return (frame, marker.filter(|m| m.frame == frame));
        }
        if let Some(pin) = self
            .bookmarks
            .iter()
            .copied()
            .min_by_key(|f| f.abs_diff(frame))
            && pin.abs_diff(frame) as f32 <= tolerance
            && marker.is_none_or(|m| pin.abs_diff(frame) <= m.frame.abs_diff(frame))
        {
            return (pin, None);
        }
        (marker.map_or(frame, |m| m.frame), marker)
    }
}

impl CnCGameEngine {
    pub(super) fn update_replay_timeline(&mut self) {
        let Some(host) = self.application.gpui_menu.as_mut() else {
            return;
        };
        let replay = &self.game_logic.timing.replay_pending;
        let timeline = &mut host.replay_timeline;
        if !replay.recorder_owned().is_playback() {
            if self.replay.seek_target.is_none() && timeline.epoch.is_some() {
                *timeline = ReplayTimeline::default();
            }
            return;
        }
        if !host.hud_enabled || self.transition.current_state != GameState::InGame {
            return;
        }
        let duration = replay.recorder_owned().current_replay_frame_count();
        if timeline.epoch != Some(self.render.host_direct_visual_world_epoch) {
            // Reconstructing a replay changes its world epoch. Only carry
            // personal bookmarks over a successful rewind, never a new match.
            let bookmarks = if timeline.rewinding {
                std::mem::take(&mut timeline.bookmarks)
            } else {
                Vec::new()
            };
            *timeline = ReplayTimeline {
                bookmarks,
                epoch: Some(self.render.host_direct_visual_world_epoch),
                rewind_player: timeline.rewind_player,
                index_pending: duration > 1,
                ..Default::default()
            };
        }
        timeline.update_index(duration, self.replay.seek_target.is_some(), || {
            replay.replay_index_reader().ok().map(Box::new)
        });
        if self.replay.seek_target.is_none()
            && let Some(roster) = host.observer_roster.as_ref()
            && let Some(target) = timeline.rewind_player.take()
        {
            select_observer_target(&mut self.control.control_bar, roster, Some(target));
        }
    }
}
impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn stop_native_replay(&mut self) -> Result<(), String> {
        if !self
            .game_logic
            .timing.replay_pending
            .recorder_owned()
            .is_playback()
        {
            return Ok(());
        }
        self.require_native_world_boundary("Stop replay")
            .map_err(|err| err.to_string())?;
        self.game_logic.timing.replay_pending.stop_playback_owned();
        self.dispatch_receiving_recorder_lifecycle().map(|_| ())
    }
}

impl GeneralsGpuiHostView {
    fn transport_action(&mut self, a: Action, cx: &mut Context<Self>) {
        let Some(e) = self.engine.as_mut() else {
            return;
        };
        if e.transition.current_state != GameState::InGame
            || !e.presentation_or_boot_in_replay_game()
            || (e.replay.seek_target.is_some()
                && !matches!(a, Action::Stay | Action::Stop | Action::Seek(_)))
        {
            return;
        }
        let origin = e.presentation_or_boot_logic_frame();
        let Some(host) = e.application.gpui_menu.as_mut() else {
            return;
        };
        let result = match a {
            Action::Pause => {
                host.freeze = !host.freeze;
                Ok(())
            }
            Action::Stop => {
                // Use the recorder's EOF path so score collection precedes reset.
                host.freeze = false;
                host.fork_prompt = false;
                e.stop_native_replay()
            }
            Action::Speed => {
                e.toggle_replay_fast_forward_hotkey();
                Ok(())
            }
            Action::Fork => {
                let observed = host
                    .observer_roster
                    .as_ref()
                    .and_then(|roster| e.control.control_bar.observer_target_owned(roster))
                    .and_then(|id| u32::try_from(id).ok());
                crate::cnc_game_engine::replay_fork::playable_replay_slots(&e.game_logic).map(
                    |mut slots| {
                        if let Some(index) = slots.iter().position(|id| Some(*id) == observed) {
                            slots.rotate_left(index);
                        }
                        host.replay_timeline.practice_slots = slots;
                        host.fork_prompt = true;
                    },
                )
            }
            Action::CycleSide(next) => {
                let slots = &mut host.replay_timeline.practice_slots;
                if !slots.is_empty() {
                    if next {
                        slots.rotate_left(1)
                    } else {
                        slots.rotate_right(1)
                    }
                }
                Ok(())
            }
            Action::Cancel => {
                host.fork_prompt = false;
                Ok(())
            }
            Action::Stay => {
                e.replay.seek_target = None;
                host.freeze = true;
                Ok(())
            }
            Action::Bookmark(frame) => {
                host.replay_timeline.toggle_bookmark(frame);
                Ok(())
            }
            Action::Seek(target) => {
                let bookmarks = host.replay_timeline.bookmarks.clone();
                let observer = host.replay_timeline.rewind_player.or_else(|| {
                    host.observer_roster
                        .as_ref()
                        .and_then(|roster| e.control.control_bar.observer_target_owned(roster))
                });
                e.seek_replay(target).map(|()| {
                    if let Some(h) = e.application.gpui_menu.as_mut() {
                        h.freeze = true;
                        h.replay_timeline.hover = None;
                        h.replay_timeline.bookmarks = bookmarks;
                        h.replay_timeline.rewinding = e.transition.pending_match_start.is_some();
                        h.replay_timeline.seek_origin =
                            if h.replay_timeline.rewinding { 0 } else { origin };
                        h.replay_timeline.rewind_player = observer;
                    }
                })
            }
            Action::TakeOver(level) => {
                let target = host.replay_timeline.practice_slots.first().copied();
                e.fork_replay(target, level).map(|()| {
                    if let Some(h) = e.application.gpui_menu.as_mut() {
                        h.fork_prompt = false;
                        h.freeze = false;
                    }
                })
            }
        };
        if let Some(host) = e.application.gpui_menu.as_mut() {
            host.transport_error = result.err();
        }
        self.last_frame_start = None;
        cx.notify();
    }

    pub(super) fn transport(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let e = self.engine.as_ref()?;
        let host = e.application.gpui_menu.as_ref()?;
        if e.transition.current_state != GameState::InGame || !host.hud_enabled {
            return None;
        }
        let replay = e.presentation_or_boot_in_replay_game();
        if !replay && (!host.modern_camera || !host.freeze) {
            return None;
        }
        let side = e
            .native_bar_visible()
            .then(|| e.side_layout(window))
            .flatten();
        let left = side.filter(|s| s.left).map_or(0., |s| s.width);
        let right = side.filter(|s| !s.left).map_or(0., |s| s.width);
        let width = (f32::from(window.viewport_size().width) - left - right).max(1.);
        let mut bar = div()
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .p_1()
            .rounded_md()
            .bg(rgba(0x061423f2))
            .border_1()
            .border_color(rgba(0x5181a7cc))
            .text_xs()
            .text_color(rgba(0xe5f3ffff));
        let mut row = div().flex().items_center().gap_1();
        if !replay {
            row = row.px_3().py_1().child(format!(
                "Planning paused   ·   {} to resume",
                host.planning_key()
            ));
        } else {
            let frame = e.presentation_or_boot_logic_frame();
            let count = e.replay_frame_count();
            let time = if count > 0 {
                format!("{} / {}", clock(frame), clock(count))
            } else {
                clock(frame)
            };
            let timeline = &host.replay_timeline;
            let track = track_width(width);
            let mut status = div()
                .w(px(track))
                .flex()
                .items_center()
                .gap_2()
                .px_1()
                .child(div().flex_shrink_0().child(time));
            if let Some(target) = e.replay.seek_target {
                let percent = seek_percent(timeline.seek_origin, frame, target);
                let label = if track < 215. {
                    format!("{percent}%")
                } else if track < 365. {
                    format!("→ {}   {percent}%", clock(target))
                } else {
                    format!("Seeking to {}   ·   {percent}%", clock(target))
                };
                status = status.child(
                    div()
                        .flex_1()
                        .text_color(rgba(0xffd188ff))
                        .child(label),
                );
            } else if !host.fork_prompt && count > 1 {
                let highlight = timeline
                    .hover
                    .and_then(|f| timeline.markers.iter().find(|m| m.frame == f))
                    .or_else(|| {
                        timeline
                            .hover
                            .is_none()
                            .then(|| {
                                timeline.markers.iter().rev().find(|m| {
                                    m.frame <= frame
                                        && frame - m.frame < 4 * generals_sim::time::LOGIC_HZ
                                })
                            })
                            .flatten()
                    });
                let (label, tint) = if let Some(pin) = timeline
                    .hover
                    .filter(|f| timeline.bookmarks.binary_search(f).is_ok())
                {
                    (format!("{}  ·  Bookmark", clock(pin)), 0xffd188ff)
                } else if let Some(mark) = highlight {
                    let (name, color) = mark.kind.appearance();
                    let player = host
                        .observer_roster
                        .as_ref()
                        .and_then(|roster| roster.players.iter().find(|p| p.index == mark.player))
                        .map(|p| observer_name(e, p))
                        .unwrap_or_else(|| format!("Player {}", mark.player.saturating_add(1)));
                    (
                        format!("{}  ·  {name}  ·  {player}", clock(mark.frame)),
                        color,
                    )
                } else if let Some(hover) = timeline.hover {
                    (clock(hover), 0xffd188ff)
                } else if timeline.reader.is_some() {
                    ("Finding highlights…".to_owned(), 0x96aec4ff)
                } else {
                    (String::new(), 0x96aec4ff)
                };
                status = status.child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_color(rgba(tint))
                        .child(label),
                );
                let marked = timeline.bookmarks.binary_search(&frame).is_ok();
                status = status.child(
                    div()
                        .id("bookmark-replay")
                        .cursor_pointer()
                        .flex_shrink_0()
                        .rounded_sm()
                        .px_1()
                        .text_color(rgba(if marked { 0xffd188ff } else { 0xa5dcffff }))
                        .hover(|d| d.bg(rgba(0x315f87ff)))
                        .child(if marked { "Unmark" } else { "Bookmark" })
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.transport_action(Action::Bookmark(frame), cx)
                        })),
                );
                if !timeline.markers.is_empty() || !timeline.bookmarks.is_empty() {
                    let previous = timeline.stops().filter(|&f| f < frame).max();
                    let next = timeline.stops().filter(|&f| f > frame).min();
                    for (id, title, marker) in [
                        ("prev-replay-order", "‹ Prev", previous),
                        ("next-replay-order", "Next ›", next),
                    ] {
                        let button = div()
                            .id(id)
                            .flex_shrink_0()
                            .px_1()
                            .rounded_sm()
                            .child(title);
                        status = status.child(if let Some(target) = marker {
                            button
                                .cursor_pointer()
                                .text_color(rgba(0xa5dcffff))
                                .hover(|v| v.bg(rgba(0x315f87ff)))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.transport_action(Action::Seek(target), cx)
                                }))
                        } else {
                            button.text_color(rgba(0x627789ff))
                        });
                    }
                }
            }
            bar = bar.child(status);
            let buttons = if e.replay.seek_target.is_some() {
                vec![("Stay here", Action::Stay), ("Stop", Action::Stop)]
            } else if host.fork_prompt {
                vec![
                    ("Easy", Action::TakeOver(AIDifficulty::Easy)),
                    ("Medium", Action::TakeOver(AIDifficulty::Medium)),
                    ("Hard", Action::TakeOver(AIDifficulty::Hard)),
                    ("Cancel", Action::Cancel),
                ]
            } else {
                vec![
                    ("−15s", Action::Seek(frame.saturating_sub(SKIP_FRAMES))),
                    (if host.freeze { "Play" } else { "Pause" }, Action::Pause),
                    ("+15s", Action::Seek(frame.saturating_add(SKIP_FRAMES))),
                    (
                        if e.replay.fast_forward { "1×" } else { "4×" },
                        Action::Speed,
                    ),
                    ("Take control", Action::Fork),
                    ("Stop", Action::Stop),
                ]
            };
            for (i, (label, action)) in buttons.into_iter().enumerate() {
                let accent = matches!(action, Action::Fork | Action::Stay | Action::TakeOver(_));
                row = row.child(
                    div()
                        .id(("replay-action", i))
                        .px(px(if width < 430. { 4. } else { 8. }))
                        .py_1()
                        .rounded_sm()
                        .cursor_pointer()
                        .bg(rgba(if accent { 0xc4974bff } else { 0x1c3854ff }))
                        .text_color(rgba(if accent { 0x091625ff } else { 0xe5f3ffff }))
                        .hover(move |s| s.bg(rgba(if accent { 0xffda90ff } else { 0x315f87ff })))
                        .child(label)
                        .on_click(
                            cx.listener(move |view, _, _, cx| view.transport_action(action, cx)),
                        ),
                );
            }
            if host.fork_prompt
                && let Some(&slot) = timeline.practice_slots.first()
            {
                let name = host
                    .observer_roster
                    .as_ref()
                    .and_then(|roster| {
                        roster
                            .players
                            .iter()
                            .find(|p| u32::try_from(p.index) == Ok(slot))
                    })
                    .map(|player| observer_name(e, player))
                    .unwrap_or_else(|| format!("Player {}", slot.saturating_add(1)));
                let cycle = |next: bool, cx: &mut Context<Self>| {
                    div()
                        .id(if next {
                            "next-fork-side"
                        } else {
                            "previous-fork-side"
                        })
                        .flex_shrink_0()
                        .px_3()
                        .py_1()
                        .rounded_sm()
                        .bg(rgba(0x1c3854ff))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgba(0x315f87ff)))
                        .child(if next { "›" } else { "‹" })
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.transport_action(Action::CycleSide(next), cx)
                        }))
                };
                bar = bar
                    .child(
                        div()
                            .flex()
                            .w(px(track))
                            .items_center()
                            .gap_2()
                            .child(cycle(false, cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_center()
                                    .child(format!("Play as {name}")),
                            )
                            .child(cycle(true, cx)),
                    )
                    .child(
                        div()
                            .text_color(rgba(0xb2c8ddff))
                            .child("Opponent difficulty"),
                    );
            }
            if count > 1 && !host.fork_prompt {
                let position = |at: u32| (at.min(count - 1) as f32 / (count - 1) as f32) * track;
                let mut strip = div()
                    .id("replay-track")
                    .relative()
                    .w(px(track))
                    .h(px(16.))
                    .cursor_pointer()
                    .child(
                        div()
                            .absolute()
                            .top(px(6.))
                            .left_0()
                            .right_0()
                            .h(px(4.))
                            .rounded_sm()
                            .bg(rgba(0x334f66ff))
                            .child(
                                div()
                                    .h_full()
                                    .rounded_sm()
                                    .w(px(position(frame)))
                                    .bg(rgba(0x75d1ffff)),
                            ),
                    );
                for marker in &timeline.markers {
                    let selected = timeline.hover == Some(marker.frame);
                    let height = if selected { 14. } else { 8. };
                    strip = strip.child(
                        div()
                            .absolute()
                            .rounded_sm()
                            .left(px(position(marker.frame) - 1.5))
                            .top(px((16. - height) * 0.5))
                            .w(px(3.))
                            .h(px(height))
                            .bg(rgba(marker.kind.appearance().1)),
                    );
                }
                for &pin in &timeline.bookmarks {
                    strip = strip.child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(position(pin) - 2.))
                            .rounded_sm()
                            .w(px(4.))
                            .h(px(16.))
                            .bg(rgba(0xffcc6bff)),
                    );
                }
                if let Some(at) = e.replay.seek_target.or(timeline.hover) {
                    strip = strip.child(
                        div()
                            .absolute()
                            .left(px(position(at) - 1.))
                            .top(px(1.))
                            .w(px(2.))
                            .h(px(14.))
                            .bg(rgba(0xffd188ff)),
                    );
                }
                bar = bar.child(
                    strip
                        .child(
                            div()
                                .absolute()
                                .top(px(3.))
                                .left(px(position(frame) - 3.))
                                .w(px(6.))
                                .h(px(10.))
                                .rounded_sm()
                                .bg(rgba(0xe5f3ffff)),
                        )
                        .on_hover(cx.listener(|view, over: &bool, _, cx| {
                            if !*over
                                && let Some(host) =
                                    view.engine.as_mut().and_then(|e| e.application.gpui_menu.as_mut())
                                && host.replay_timeline.hover.take().is_some()
                            {
                                cx.notify();
                            }
                        }))
                        .on_mouse_move(cx.listener(
                            move |view, ev: &gpui::MouseMoveEvent, _, cx| {
                                let Some(host) =
                                    view.engine.as_mut().and_then(|e| e.application.gpui_menu.as_mut())
                                else {
                                    return;
                                };
                                let timeline = &mut host.replay_timeline;
                                let (target, _) =
                                    timeline.hit(f32::from(ev.position.x) - left, width, count);
                                if timeline.hover.replace(target) != Some(target) {
                                    cx.notify();
                                }
                            },
                        ))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |view, _: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                if let Some(host) =
                                    view.engine.as_mut().and_then(|e| e.application.gpui_menu.as_mut())
                                {
                                    host.replay_timeline.dragging = true;
                                }
                            }),
                        )
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(move |view, ev: &gpui::MouseUpEvent, _, cx| {
                                let Some(host) =
                                    view.engine.as_mut().and_then(|e| e.application.gpui_menu.as_mut())
                                else {
                                    return;
                                };
                                if !std::mem::take(&mut host.replay_timeline.dragging) {
                                    return;
                                }
                                cx.stop_propagation();
                                let (target, _) = host.replay_timeline.hit(
                                    f32::from(ev.position.x) - left,
                                    width,
                                    count,
                                );
                                view.transport_action(Action::Seek(target), cx);
                            }),
                        )
                        .on_mouse_up_out(
                            MouseButton::Left,
                            cx.listener(|view, _: &gpui::MouseUpEvent, _, _| {
                                if let Some(host) =
                                    view.engine.as_mut().and_then(|e| e.application.gpui_menu.as_mut())
                                {
                                    host.replay_timeline.dragging = false;
                                }
                            }),
                        ),
                );
            }
            if let Some(error) = &host.transport_error {
                bar = bar.child(
                    div()
                        .max_w(px(420.))
                        .text_color(rgba(0xffcc8aff))
                        .child(error.clone()),
                );
            }
        }
        Some(
            div()
                .absolute()
                .top(px(10.))
                .left(px(left))
                .right(px(right))
                .flex()
                .justify_center()
                .child(bar.child(row))
                .into_any_element(),
        )
    }
}
#[test]
fn replay_seek_reports_relative_progress_and_yields_index_work() {
    assert_eq!(seek_percent(900, 900, 1200), 0);
    assert_eq!(seek_percent(900, 1050, 1200), 50);
    assert_eq!(seek_percent(0, 30, 120), 25);
    assert_eq!(seek_percent(0, 0, 0), 100);
    assert_eq!(seek_percent(0, u32::MAX - 1, u32::MAX), 99);
    let mut timeline = ReplayTimeline {
        index_pending: true,
        ..Default::default()
    };
    timeline.update_index(1200, true, || panic!("index opened mid-seek"));
    assert!(timeline.index_pending);
    timeline.update_index(1200, false, || None);
    assert!(!timeline.index_pending);
    timeline.update_index(1200, false, || panic!("retried failed index every frame"));
}

#[test]
fn replay_clock_uses_simulation_time() {
    assert_eq!(seek_frame(0., 960., 901), 0);
    assert_eq!(seek_frame(480., 960., 901), 450);
    assert_eq!(seek_frame(950., 960., 901), 900);
    assert_eq!(clock(1799), "00:59");
    assert_eq!(clock(1800), "01:00");
    assert_eq!(clock(30 * 3661), "1:01:01");
    assert_eq!(seek_frame(22., 360., 901), 0);
    assert_eq!(seek_frame(338., 360., 901), 900);
}

#[test]
fn replay_timeline_groups_orders_and_ignores_camera_and_crc_noise() {
    use game_engine::common::message_stream::GameMessageType::*;
    let mut timeline = ReplayTimeline::default();
    for (frame, kind) in [
        (0, LogicCRC(32)),
        (1, QueueUnitCreate(1, 1)),
        (5, QueueUpgrade(4)),
        (20, DoSpecialPower(1, 2, 3)),
        (21, QueueUnitCreate(3, 1)),
        (80, DoStop),
        (150, PurchaseScience(4)),
        (300, SelfDestruct(2)),
    ] {
        if let Some(kind) = OrderKind::recorded(&kind) {
            timeline.record(
                Marker {
                    frame,
                    player: 3,
                    kind,
                },
                300,
            );
        }
    }
    assert_eq!(
        timeline.markers,
        [
            Marker {
                frame: 20,
                player: 3,
                kind: OrderKind::Power
            },
            Marker {
                frame: 150,
                player: 3,
                kind: OrderKind::Promotion
            },
        ]
    );
    assert_eq!(timeline.hit(483., 960., 301).0, 150);
    assert_eq!(timeline.hit(240., 960., 301).0, 0);
    assert_eq!(timeline.hit(720., 960., 301).0, 300);
    let mut long = ReplayTimeline::default();
    for frame in 0..108_000 {
        long.record(
            Marker {
                frame,
                player: 0,
                kind: OrderKind::Training,
            },
            108_000,
        );
    }
    assert_eq!(long.markers.len(), MARKER_LIMIT as usize);
    assert_eq!(long.markers[0].frame, 0);
}

fn observer_name(engine: &CnCGameEngine, player: &NativeObserverPlayer) -> String {
    let mut text = if player.display_name.starts_with("GUI:") {
        engine.native_hud_text(&player.display_name)
    } else {
        player.display_name.clone()
    };
    if text.is_empty() {
        text = format!("Player {}", player.slot_index + 1);
    }
    if let Some(key) = player.team_key.as_deref().filter(|key| *key != "Team:0") {
        let team = engine.native_hud_text(key);
        if !team.is_empty() {
            text.push_str(" · ");
            text.push_str(&team);
        }
    }
    text
}

fn select_observer_target(
    bar: &mut ControlBar,
    roster: &NativeObserverRoster,
    target: Option<i32>,
) -> bool {
    if target.is_some_and(|id| !roster.selectable().any(|player| player.index == id)) {
        return false;
    }
    bar.admit_observer_button_owned(target, roster);
    true
}

// ControlBarObserver.cpp selects a player ID, never a list index. A recording
// can have empty slots between players and a separate observer at the end.
impl GeneralsGpuiHostView {
    fn observe_replay_player(&mut self, epoch: u64, target: Option<i32>, cx: &mut Context<Self>) {
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        if !engine.native_bar_visible()
            || !engine.presentation_or_boot_in_replay_game()
            || engine.replay.seek_target.is_some()
            || engine.render.host_direct_visual_world_epoch != epoch
        {
            return;
        }
        let Some(roster) = engine
            .application.gpui_menu
            .as_ref()
            .and_then(|host| host.observer_roster.as_ref())
        else {
            return;
        };
        if !select_observer_target(&mut engine.control.control_bar, roster, target) {
            return;
        }
        if let Some(host) = engine.application.gpui_menu.as_mut() {
            host.transport_error = None;
        }
        cx.notify();
    }

    pub(super) fn native_observer(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        use gpui::FontWeight;
        let engine = self.engine.as_ref()?;
        if !engine.presentation_or_boot_in_replay_game() || engine.replay.seek_target.is_some() {
            return None;
        }
        let epoch = engine.render.host_direct_visual_world_epoch;
        let roster = engine.application.gpui_menu.as_ref()?.observer_roster.as_ref()?;
        let width = f32::from(window.viewport_size().width);
        let height = engine.control.control_bar.native_panel_height(width);
        let font = (width / 78.).clamp(10., 15.);
        let mut area = div()
            .absolute()
            .bottom_0()
            .left(px(width * 0.24))
            .w(px(width * 0.52))
            .h(px(height))
            .occlude()
            .flex()
            .flex_col()
            .gap_1()
            .p_1()
            .overflow_hidden()
            .text_size(px(font))
            .text_color(rgba(0xe5f3ffff));
        let target = engine.control.control_bar.observer_target_owned(roster);
        let stripe = |color: u32| {
            div()
                .w(px(4.))
                .h(px(font * 1.5))
                .flex_shrink_0()
                .rounded_sm()
                .bg(rgba(color.rotate_left(8)))
        };
        if let Some(player) = roster
            .selectable()
            .find(|player| Some(player.index) == target)
        {
            let row = div()
                .flex()
                .items_center()
                .gap_2()
                .px_1()
                .child(
                    div()
                        .id("observer-list")
                        .flex()
                        .items_center()
                        .px_2()
                        .h(px(font * 2.))
                        .bg(rgba(0x1c3854ff))
                        .rounded_sm()
                        .cursor_pointer()
                        .hover(|d| d.bg(rgba(0x315f87ff)))
                        .child("‹  Players")
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.observe_replay_player(epoch, None, cx)
                        })),
                )
                .child(stripe(player.color_rgba))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(observer_name(engine, player)),
                );
            area = area.child(row);
            let values = [
                ("Funds", format!("${}", player.money)),
                (
                    "Power",
                    format!("{} / {}", player.power_consumed, player.power_produced),
                ),
                ("Units", player.num_units.to_string()),
                ("Buildings", player.num_buildings.to_string()),
                ("Destroyed", player.units_killed.to_string()),
                ("Lost", player.units_lost.to_string()),
            ];
            for group in values.chunks(3) {
                area = area.child(div().flex().flex_1().min_h(px(0.)).gap_1().children(
                    group.iter().map(|(label, value)| {
                        div()
                            .flex()
                            .flex_1()
                            .min_w(px(0.))
                            .items_center()
                            .justify_between()
                            .px_2()
                            .rounded_sm()
                            .bg(rgba(0x11263aff))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_color(rgba(0xb2c8ddff))
                                    .child(*label),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(
                                        if *label == "Power"
                                            && player.power_consumed > player.power_produced
                                        {
                                            0xff936aff
                                        } else {
                                            0xffd188ff
                                        },
                                    ))
                                    .child(value.to_owned()),
                            )
                    }),
                ));
            }
        } else {
            let players = roster.selectable().collect::<Vec<_>>();
            if players.is_empty() {
                return None;
            }
            area = area.child(
                div()
                    .px_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xffd188ff))
                    .child("Observe a player"),
            );
            let columns = players.len().div_ceil(2);
            for group in players.chunks(columns) {
                let mut row = div().flex().flex_1().min_h(px(0.)).gap_1();
                for player in group {
                    let id = player.index;
                    row = row.child(
                        div()
                            .id(("observer-player", id as usize))
                            .flex()
                            .flex_1()
                            .min_w(px(0.))
                            .items_center()
                            .px_2()
                            .gap_2()
                            .rounded_sm()
                            .cursor_pointer()
                            .bg(rgba(0x142e46ff))
                            .hover(|d| d.bg(rgba(0x244662ff)))
                            .child(stripe(player.color_rgba))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .child(observer_name(engine, player)),
                            )
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.observe_replay_player(epoch, Some(id), cx)
                            })),
                    );
                }
                for _ in group.len()..columns {
                    row = row.child(div().flex_1());
                }
                area = area.child(row);
            }
        }
        Some(area.into_any_element())
    }
}

#[test]
fn replay_picker_preserves_sparse_ids_and_refuses_observers() {
    let mut bar = ControlBar::new();
    bar.set_observer_mode(true);
    let mut roster = NativeObserverRoster {
        frame: 30,
        multiplayer: true,
        players: vec![
            NativeObserverPlayer {
                index: 1,
                human: true,
                ..Default::default()
            },
            NativeObserverPlayer {
                index: 6,
                ..Default::default()
            },
            NativeObserverPlayer {
                index: 9,
                observer: true,
                ..Default::default()
            },
        ],
    };
    assert!(select_observer_target(&mut bar, &roster, Some(6)));
    assert_eq!(bar.observer_target_owned(&roster), Some(6));
    assert!(!select_observer_target(&mut bar, &roster, Some(9)));
    assert!(!select_observer_target(&mut bar, &roster, Some(0)));
    assert_eq!(bar.observer_target_owned(&roster), Some(6));
    assert!(select_observer_target(&mut bar, &roster, None));
    assert_eq!(bar.observer_target_owned(&roster), None);
    roster.multiplayer = false;
    assert!(!select_observer_target(&mut bar, &roster, Some(6)));
    assert!(select_observer_target(&mut bar, &roster, Some(1)));
}

#[test]
fn replay_bookmarks_sort_toggle_and_snap_without_hiding_nearer_orders() {
    let mut timeline = ReplayTimeline::default();
    timeline.toggle_bookmark(700);
    timeline.toggle_bookmark(300);
    timeline.record(
        Marker {
            frame: 305,
            player: 1,
            kind: OrderKind::Attack,
        },
        961,
    );
    assert_eq!(timeline.bookmarks, [300, 700]);
    assert_eq!(timeline.stops().filter(|&f| f < 400).max(), Some(305));
    assert_eq!(timeline.hit(390., 960., 961), (300, None));
    assert_eq!(timeline.hit(393., 960., 961).0, 305);
    timeline.toggle_bookmark(300);
    assert_eq!(timeline.bookmarks, [700]);
    assert_eq!(timeline.hit(390., 960., 961).0, 305);
    assert!(ReplayTimeline::default().bookmarks.is_empty());
}
