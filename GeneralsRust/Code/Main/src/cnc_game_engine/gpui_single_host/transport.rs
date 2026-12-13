//! Replay controls are siblings of the battlefield, so clicks cannot issue world orders.
use super::*;
use crate::ai::AIDifficulty;
use crate::cnc_game_engine::GameState;

#[derive(Clone, Copy)]
enum Action {
    Pause,
    Speed,
    Seek(u32),
    Fork,
    Cancel,
    TakeOver(AIDifficulty),
}

const TRACK_WIDTH: f32 = 390.;
fn seek_frame(x: f32, width: f32, count: u32) -> u32 {
    let fraction = ((x - width * 0.5) / TRACK_WIDTH + 0.5).clamp(0., 1.);
    (fraction * count.saturating_sub(1) as f32).round() as u32
}

fn clock(frame: u32) -> String {
    let secs = frame / 30;
    format!("{:02}:{:02}", secs / 60, secs % 60)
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
        if e.current_state != GameState::InGame || !host.hud_enabled || !host.modern_camera {
            return None;
        }
        let replay = e.presentation_or_boot_in_replay_game();
        if !replay && !host.freeze {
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
                        ("−15s", Action::Seek(frame.saturating_sub(450))),
                        (if host.freeze { "Play" } else { "Pause" }, Action::Pause),
                        ("+15s", Action::Seek(frame.saturating_add(450))),
                        (
                            if e.replay_fast_forward {
                                "Normal speed"
                            } else {
                                "Fast forward"
                            },
                            Action::Speed,
                        ),
                        ("Take control", Action::Fork),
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
                    bar =
                        bar.child(div().py_1().px_2().child(
                            "Play as the observed side from here. Choose opponent difficulty.",
                        ));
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
