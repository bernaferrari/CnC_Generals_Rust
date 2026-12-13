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
    Fork,
    Cancel,
    TakeOver(AIDifficulty),
}

const TRACK_WIDTH: f32 = 390.;
const SKIP_FRAMES: u32 = 15 * generals_sim::time::LOGIC_HZ;
fn seek_frame(x: f32, width: f32, count: u32) -> u32 {
    let fraction = ((x - width * 0.5) / TRACK_WIDTH + 0.5).clamp(0., 1.);
    (fraction * count.saturating_sub(1) as f32).round() as u32
}

fn clock(frame: u32) -> String {
    let secs = frame / generals_sim::time::LOGIC_HZ;
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn stop_native_replay(&mut self) -> Result<(), String> {
        if !self
            .game_logic
            .replay_pending
            .recorder_owned()
            .is_playback()
        {
            return Ok(());
        }
        self.require_native_world_boundary("Stop replay")
            .map_err(|err| err.to_string())?;
        self.game_logic.replay_pending.stop_playback_owned();
        self.dispatch_receiving_recorder_lifecycle().map(|_| ())
    }
}

impl GeneralsGpuiHostView {
    fn transport_action(&mut self, a: Action, cx: &mut Context<Self>) {
        let Some(e) = self.engine.as_mut() else {
            return;
        };
        if e.current_state != GameState::InGame
            || !e.presentation_or_boot_in_replay_game()
            || e.replay_seek_target.is_some()
        {
            return;
        }
        let Some(host) = e.gpui_menu.as_mut() else {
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
                host.fork_prompt = true;
                Ok(())
            }
            Action::Cancel => {
                host.fork_prompt = false;
                Ok(())
            }
            Action::Seek(target) => e.seek_replay(target).map(|()| {
                if let Some(h) = e.gpui_menu.as_mut() {
                    h.freeze = true;
                }
            }),
            Action::TakeOver(level) => e.fork_replay(level).map(|()| {
                if let Some(h) = e.gpui_menu.as_mut() {
                    h.fork_prompt = false;
                    h.freeze = false;
                }
            }),
        };
        if let Some(host) = e.gpui_menu.as_mut() {
            host.transport_error = result.err();
        }
        self.last_frame_start = None;
        cx.notify();
    }

    pub(super) fn transport(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let e = self.engine.as_ref()?;
        let host = e.gpui_menu.as_ref()?;
        if e.current_state != GameState::InGame || !host.hud_enabled {
            return None;
        }
        let replay = e.presentation_or_boot_in_replay_game();
        if !replay && (!host.modern_camera || !host.freeze) {
            return None;
        }
        let mut bar = div()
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
            row = row.child(div().px_2().child(time));
            if let Some(target) = e.replay_seek_target {
                row = row.child(format!("Seeking to {}…", clock(target)));
            } else {
                let buttons = if host.fork_prompt {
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
                            if e.replay_fast_forward {
                                "Normal speed"
                            } else {
                                "Fast forward"
                            },
                            Action::Speed,
                        ),
                        ("Take control", Action::Fork),
                        ("Stop", Action::Stop),
                    ]
                };
                for (i, (label, action)) in buttons.into_iter().enumerate() {
                    let accent = matches!(action, Action::Fork | Action::TakeOver(_));
                    row =
                        row.child(
                            div()
                                .id(("replay-action", i))
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .cursor_pointer()
                                .bg(rgba(if accent { 0xc4974bff } else { 0x1c3854ff }))
                                .text_color(rgba(if accent { 0x091625ff } else { 0xe5f3ffff }))
                                .hover(move |s| {
                                    s.bg(rgba(if accent { 0xffda90ff } else { 0x315f87ff }))
                                })
                                .child(label)
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.transport_action(action, cx)
                                })),
                        );
                }
                if host.fork_prompt {
                    let prompt = host
                        .observer_roster
                        .as_ref()
                        .and_then(|roster| {
                            let target = e.control_bar.observer_target_owned(roster)?;
                            roster.selectable().find(|player| player.index == target)
                        })
                        .map(|player| {
                            format!(
                                "Play as {} · Choose opponent difficulty",
                                observer_name(e, player)
                            )
                        })
                        .unwrap_or_else(|| "Choose opponent difficulty".into());
                    bar = bar.child(
                        div()
                            .py_1()
                            .px_2()
                            .max_w(px(TRACK_WIDTH))
                            .truncate()
                            .child(prompt),
                    );
                }
            }
            if count > 0 && !host.fork_prompt {
                bar = bar.child(
                    div()
                        .w(px(TRACK_WIDTH))
                        .py_1()
                        .cursor_pointer()
                        .child(
                            div()
                                .w_full()
                                .h(px(4.))
                                .rounded_sm()
                                .bg(rgba(0x263c4fff))
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_sm()
                                        .w(gpui::relative((frame as f32 / count as f32).min(1.)))
                                        .bg(rgba(0x75d1ffff)),
                                ),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |view, ev: &gpui::MouseDownEvent, window, cx| {
                                let target = seek_frame(
                                    ev.position.x.into(),
                                    window.viewport_size().width.into(),
                                    count,
                                );
                                view.transport_action(Action::Seek(target), cx);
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
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(bar.child(row))
                .into_any_element(),
        )
    }
}
#[test]
fn replay_clock_uses_simulation_time() {
    assert_eq!(seek_frame(0., 960., 901), 0);
    assert_eq!(seek_frame(480., 960., 901), 450);
    assert_eq!(seek_frame(950., 960., 901), 900);
    assert_eq!(clock(1799), "00:59");
    assert_eq!(clock(1800), "01:00");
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
            || engine.replay_seek_target.is_some()
            || engine.host_direct_visual_world_epoch != epoch
        {
            return;
        }
        let Some(roster) = engine
            .gpui_menu
            .as_ref()
            .and_then(|host| host.observer_roster.as_ref())
        else {
            return;
        };
        if !select_observer_target(&mut engine.control_bar, roster, target) {
            return;
        }
        if let Some(host) = engine.gpui_menu.as_mut() {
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
        if !engine.presentation_or_boot_in_replay_game() || engine.replay_seek_target.is_some() {
            return None;
        }
        let epoch = engine.host_direct_visual_world_epoch;
        let roster = engine.gpui_menu.as_ref()?.observer_roster.as_ref()?;
        let width = f32::from(window.viewport_size().width);
        let height = ControlBar::native_grid_height(width);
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
        let target = engine.control_bar.observer_target_owned(roster);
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
