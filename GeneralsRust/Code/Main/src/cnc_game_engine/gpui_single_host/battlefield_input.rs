//! Ordinary input belongs to the window that received it. Keep GPUI routing
//! on the event thread and run the existing game translators, in order, at
//! the next handoff of this match's world.
use super::*;
use std::collections::VecDeque;

type Position = gpui::Point<gpui::Pixels>;

pub(super) enum Input {
    Down(Position, NativeButton, gpui::Modifiers),
    Up(Position, NativeButton),
    OverHud(Position, NativeButton),
    Cancel,
    Exit,
    Motion(gpui::MouseMoveEvent, bool),
    Wheel(gpui::ScrollEvent),
    Pinch(gpui::PinchEvent),
    Key(gpui::Keystroke, bool, bool, Option<KeyCode>),
    Modifiers(gpui::Modifiers),
}

impl Input {
    pub(super) fn key(key: &gpui::Keystroke, down: bool, repeat: bool) -> Self {
        // GPUI presents both rows as the same digit. Capture the physical
        // source here, before delivery can move past the AppKit event.
        #[cfg(target_os = "macos")]
        let keypad = current_keypad_digit(&key.key, down);
        #[cfg(not(target_os = "macos"))]
        let keypad = None;
        Self::Key(key.clone(), down, repeat, keypad)
    }

    fn timing(&self, inspecting: bool, delayed: bool) -> (Option<Instant>, bool) {
        // Only deferred button edges supply a timestamp to the translator.
        // Turning the inspector on must not change click/hold classification.
        let timed_click =
            delayed && matches!(self, Self::Down(..) | Self::Up(..) | Self::OverHud(..));
        ((inspecting || timed_click).then(Instant::now), timed_click)
    }
}

#[cfg(target_os = "macos")]
fn current_keypad_digit(key: &str, down: bool) -> Option<KeyCode> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSEventType};

    if !matches!(key.as_bytes(), [b'0'..=b'9']) {
        return None;
    }
    let event = NSApplication::sharedApplication(MainThreadMarker::new()?).currentEvent()?;
    let expected = if down {
        NSEventType::KeyDown
    } else {
        NSEventType::KeyUp
    };
    // AppKit only exposes a physical key code on keyboard events.
    if event.r#type() != expected {
        return None;
    }
    keypad_digit(key, event.keyCode())
}

#[cfg(any(target_os = "macos", test))]
fn keypad_digit(key: &str, code: u16) -> Option<KeyCode> {
    // kVK_ANSI_Keypad0..9. Keycode 90 is F20.
    Some(match (key, code) {
        ("0", 82) => KeyCode::Numpad0,
        ("1", 83) => KeyCode::Numpad1,
        ("2", 84) => KeyCode::Numpad2,
        ("3", 85) => KeyCode::Numpad3,
        ("4", 86) => KeyCode::Numpad4,
        ("5", 87) => KeyCode::Numpad5,
        ("6", 88) => KeyCode::Numpad6,
        ("7", 89) => KeyCode::Numpad7,
        ("8", 91) => KeyCode::Numpad8,
        ("9", 92) => KeyCode::Numpad9,
        _ => return None,
    })
}

#[derive(Clone, Copy)]
pub(super) struct PanPreview {
    pub(super) elapsed: Duration,
    pub(super) eye: glam::Vec3,
    pub(super) target: glam::Vec3,
    pub(super) output: ww3d_renderer_3d::rendering::wgpu_main_renderer::WindowFrameOutput,
}

struct Delivery {
    preview: Option<PanPreview>,
    at: Option<Instant>,
    timed_click: bool,
    view: Option<glam::Mat4>,
    input: Input,
    pan: bool,
}

impl Delivery {
    fn supersedes(&self, previous: &Self) -> bool {
        let (Input::Motion(next, hover), Input::Motion(last, was_hovered)) =
            (&self.input, &previous.input)
        else {
            return false;
        };
        // Never lose the first excursion past drag tolerance, a return from
        // outside the window, or the cursor position preceding a key or edge.
        hover == was_hovered
            && next.pressed_button == last.pressed_button
            && next.modifiers == last.modifiers
            && (next.pressed_button.is_none() || (self.pan && previous.pan))
    }
}

#[derive(Default)]
pub(super) struct BattlefieldInput {
    epoch: Option<u64>,
    pending: VecDeque<Delivery>,
}

impl BattlefieldInput {
    fn observe(&mut self, epoch: u64) -> bool {
        if self.epoch.replace(epoch).is_some_and(|old| old != epoch) {
            self.pending.clear();
            return true;
        }
        false
    }

    // A repeated modifier snapshot has no keyboard edges. An intervening
    // key or press may change the applied state before this snapshot runs.
    fn redundant_modifiers(&self, input: &Input, applied: gpui::Modifiers) -> bool {
        matches!(input, Input::Modifiers(next) if *next == applied)
            && self.pending.iter().all(|delivery| delivery.pan)
    }

    fn push(&mut self, delivery: Delivery) -> bool {
        let merged = self
            .pending
            .back()
            .is_some_and(|last| delivery.supersedes(last));
        if merged {
            self.pending.pop_back();
        }
        self.pending.push_back(delivery);
        merged
    }

    // Only the front event may affect this draw. A later release cannot
    // erase the pending motion, and a preceding command must run first.
    fn queued_grab(&self, epoch: u64) -> Option<Position> {
        if self.epoch != Some(epoch) {
            return None;
        }
        let delivery = self.pending.front()?;
        let Input::Motion(event, _) = &delivery.input else { return None };
        (delivery.pan && event.pressed_button == Some(MouseButton::Right))
            .then_some(event.position)
    }

    pub(super) fn record_preview(&mut self, engine: &CnCGameEngine, eye: glam::Vec3) {
        if let Some(delivery) = self.pending.front_mut()
            && delivery.preview.is_none()
            && let Some(at) = delivery.at
            && log::log_enabled!(target: "pan_latency", log::Level::Trace)
            && let Some(display) = engine.game_logic.displayed()
            && let Some(output) = engine.render.render_pipeline.last_window_frame_output()
            && engine.clock.render_limit.last_draw_eye(glam::Vec3::NAN).abs_diff_eq(eye, 0.001)
        {
            delivery.preview = Some(PanPreview {
                elapsed: at.elapsed(),
                eye,
                target: display.view.target,
                output,
            });
        }
    }

    fn next_ready(&mut self, simulating: bool) -> Option<Delivery> {
        if simulating {
            return None;
        }
        self.pending.pop_front()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    // A release outside the viewport can arrive before the corresponding
    // down has reached the game, even in the same GPUI dispatch cycle.
    fn captured(&self, button: NativeButton, applied: bool) -> bool {
        self.pending
            .iter()
            .rev()
            .find_map(|event| match &event.input {
                Input::Down(_, b, _) if *b == button => Some(true),
                Input::Up(_, b) | Input::OverHud(_, b) if *b == button => Some(false),
                Input::Cancel => Some(false),
                Input::Motion(m, _) if m.pressed_button.is_none() => Some(false),
                _ => None,
            })
            .unwrap_or(applied)
    }
}

impl GeneralsGpuiHostView {
    pub(super) fn queued_terrain_grab(&self) -> Option<super::super::match_owner::TerrainGrab> {
        let engine = self.engine.as_ref()?;
        let point = self.input.queued_grab(engine.render.host_direct_visual_world_epoch)?;
        if !engine.game_logic.is_simulating()
            || self.menu_visible || self.hand.anchor.is_some() || self.radar.pan_button.is_some()
            || self.held_buttons.as_slice() != [NativeButton::Right]
            || engine.transition.current_state != crate::cnc_game_engine::GameState::InGame
            || engine.simulation.pending_viewport_size.is_some()
            || engine.camera.tracking_selection
            || !engine.lookat_input_enabled() || engine.published_render_meta().is_none()
        {
            return None;
        }
        let frame = engine.last_presentation_frame.as_deref()?;
        if frame.captions.cinematic_letterbox || frame.camera_follow_object_id.is_some() {
            return None;
        }
        // Mirror forward_cursor and apply_cursor_position across DPI changes.
        let scale = self.gpui_host.as_ref().map_or(1., |h| h.scale_factor().max(0.5) as f32);
        let window = engine.application.window.scale_factor().max(0.0001) as f32;
        let to = (f32::from(point.x) * scale / window, f32::from(point.y) * scale / window);
        engine.terrain_grab_at(to)
    }

    pub(super) fn owns_pointer(&mut self, button: NativeButton) -> bool {
        self.observe_input_epoch();
        self.input.captured(
            button,
            self.held_buttons.contains(&button) || self.hand.owns(button),
        )
    }

    pub(super) fn finish_outside(
        &mut self,
        position: Position,
        button: NativeButton,
        window: &Window,
    ) {
        let event = if host_input::inside_game_window(position, window.viewport_size()) {
            Input::OverHud(position, button)
        } else {
            Input::Cancel
        };
        self.accept_input(event);
    }

    fn observe_input_epoch(&mut self) {
        if let Some(engine) = self.engine.as_ref()
            && self.input.observe(engine.render.host_direct_visual_world_epoch)
        {
            // Reset only host state. Never send old releases into a new world,
            // even when the new map has reused an object or control ID.
            self.inspector.reset_match();
            self.held_buttons.clear();
            self.translated.clear();
            self.last_modifiers = Default::default();
            self.hand = Default::default();
            self.radar.pan_button = None;
            self.hovered_order = None;
        }
    }

    pub(super) fn accept_input(&mut self, input: Input) {
        self.observe_input_epoch();
        let Some(engine) = self.engine.as_ref() else {
            return;
        };
        if self.input.redundant_modifiers(&input, self.last_modifiers) {
            return;
        }
        let busy = engine.game_logic.is_simulating();
        let delayed = busy || !self.input.is_empty();
        let trace_drag = matches!(&input, Input::Motion(m, _) if m.pressed_button == Some(gpui::MouseButton::Right))
            && log::log_enabled!(target: "pan_latency", log::Level::Trace);
        let (at, timed_click) = input.timing(self.inspector.enabled || trace_drag, delayed);
        // Only an already-established camera drag is safe to sample once per
        // draw. A queued key, command, or new press can change that meaning.
        let pan = matches!(&input, Input::Motion(m, _) if m.pressed_button.is_some())
            && self.input.pending.back().is_none_or(|last| last.pan)
            && (self.hand.anchor.is_some()
                || (self.held_buttons.as_slice() == [NativeButton::Right]
                    && engine.can_batch_pan()));
        // Aim at the view actually presented to the player. Navigation itself
        // must keep using the live camera, including any preceding pan deltas.
        let pick = delayed
            && !pan
            && matches!(
                &input,
                Input::Down(..) | Input::Up(..) | Input::OverHud(..) | Input::Motion(..)
            );
        let delivery = Delivery {
            preview: None,
            at,
            timed_click,
            view: pick.then(|| engine.displayed_view_matrix()),
            input,
            pan,
        };
        if busy && self.input.is_empty() {
            engine.request_input_turn();
        }
        if self.input.push(delivery) && self.inspector.enabled {
            self.inspector.merged_motion();
        }
        if !busy && !pan {
            self.drain_input();
        }
    }

    pub(super) fn drain_input(&mut self) {
        loop {
            self.observe_input_epoch();
            let Some(engine) = self.engine.as_mut() else {
                return;
            };
            let Some(delivery) = self.input.next_ready(engine.game_logic.is_simulating()) else {
                return;
            };
            if self.inspector.enabled
                && let Some(at) = delivery.at
            {
                self.inspector.delivered(at.elapsed());
            }
            engine.pointer.host_input_at = delivery.at.filter(|_| delivery.timed_click);
            engine.pointer.host_input_view = delivery.view.filter(|_| self.hand.anchor.is_none());
            match delivery.input {
                Input::Down(p, button, mods) => {
                    self.forward_modifiers(mods);
                    self.forward_mouse_button(p, button, true);
                }
                Input::Up(p, button) => self.forward_mouse_button(p, button, false),
                Input::OverHud(p, button) => self.release_over_hud(p, button),
                Input::Cancel => self.cancel_mouse_capture(),
                Input::Exit => engine.pointer.mouse_cursor_seen = false,
                Input::Motion(event, hovered) => {
                    let trace = delivery.at.filter(|_| {
                        event.pressed_button == Some(gpui::MouseButton::Right)
                            && log::log_enabled!(target: "pan_latency", log::Level::Trace)
                    }).map(|at| (at, Instant::now(), engine.game_logic.view.session_view.camera.camera_position));
                    self.battlefield_motion(&event, hovered);
                    if let Some((at, delivered, before)) = trace
                        && let Some(engine) = self.engine.as_ref()
                    {
                        self.inspector.pan_delivered(engine, at, delivered, before, event.position.x.into(), delivery.preview);
                    }
                }
                Input::Wheel(event) => self.forward_scroll(&event),
                Input::Pinch(event) => self.forward_pinch(&event),
                Input::Key(key, down, repeat, keypad) => {
                    // A shortcut can arrive without a separate modifier edge
                    // (for example on focus transfer). The number-row handler
                    // reads the engine's held keys, so sync before dispatch.
                    if down {
                        self.forward_modifiers(key.modifiers);
                    }
                    self.forward_key(&key, down, repeat, keypad)
                }
                Input::Modifiers(mods) => self.forward_modifiers(mods),
            }
            if let Some(engine) = self.engine.as_mut() {
                engine.pointer.host_input_view = None;
                engine.pointer.host_input_at = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn keypad_lookup_skips_appkit_on_background_threads() {
        let result = std::thread::spawn(|| current_keypad_digit("8", true));
        assert_eq!(result.join().unwrap(), None);
    }

    #[test]
    fn mac_keypad_camera_does_not_take_control_group_digits() {
        for (key, keypad, row, physical) in [
            ("2", 84, 19, KeyCode::Numpad2),
            ("4", 86, 21, KeyCode::Numpad4),
            ("5", 87, 23, KeyCode::Numpad5),
            ("6", 88, 22, KeyCode::Numpad6),
            ("8", 91, 28, KeyCode::Numpad8),
        ] {
            assert_eq!(keypad_digit(key, keypad), Some(physical));
            assert_eq!(keypad_digit(key, row), None);
        }
        assert_eq!(keypad_digit("8", 90), None);
        assert_eq!(keypad_digit("4", 91), None);
    }

    fn pos(x: f32) -> Position {
        gpui::point(px(x), px(21.))
    }

    fn sample(input: Input) -> Delivery {
        Delivery {
            preview: None,
            input,
            at: Some(Instant::now()),
            timed_click: false,
            view: None,
            pan: false,
        }
    }

    fn motion(x: f32, pressed: bool, pan: bool) -> Delivery {
        let event = gpui::MouseMoveEvent {
            position: pos(x),
            pressed_button: pressed.then_some(MouseButton::Right),
            ..Default::default()
        };
        Delivery {
            pan,
            ..sample(Input::Motion(event, true))
        }
    }

    #[test]
    fn identical_modifiers_preserve_drag_coalescing_without_erasing_edges() {
        let mut input = BattlefieldInput::default();
        let plain = gpui::Modifiers::default();
        let shifted = gpui::Modifiers { shift: true, ..plain };
        let repeat = Input::Modifiers(plain);
        assert!(input.redundant_modifiers(&repeat, plain));
        input.push(motion(8., true, true));
        assert!(input.redundant_modifiers(&repeat, plain));
        assert!(!input.redundant_modifiers(&Input::Modifiers(shifted), plain));
        input.push(sample(Input::Modifiers(shifted)));
        assert!(!input.redundant_modifiers(&repeat, plain));
        assert!(!input.redundant_modifiers(&repeat, shifted));
    }

    #[test]
    fn preview_tracks_only_the_front_grab_and_leaves_delivery_intact() {
        let mut input = BattlefieldInput::default();
        input.observe(7);
        input.push(motion(5., true, false));
        input.push(motion(11., true, true));
        assert!(input.queued_grab(7).is_none());
        input.next_ready(false).unwrap();
        assert!(input.queued_grab(8).is_none());
        assert!(input.push(motion(14., true, true)));
        input.push(sample(Input::Up(pos(15.), NativeButton::Right)));
        assert_eq!(input.queued_grab(7), Some(pos(14.)));
        assert!(input.next_ready(true).is_none());
        assert_eq!(input.queued_grab(7), Some(pos(14.)));
        assert!(matches!(input.next_ready(false).unwrap().input, Input::Motion(m, _) if m.position == pos(14.)));
        assert!(input.queued_grab(7).is_none());
        input.observe(8);
        assert!(input.is_empty());
    }

    #[test]
    fn disabled_inspector_only_timestamps_deferred_clicks() {
        let hover = motion(4., false, false);
        assert_eq!(hover.input.timing(false, true), (None, false));
        assert!(matches!(hover.input.timing(true, false), (Some(_), false)));
        let down = Input::Down(pos(2.), NativeButton::Left, Default::default());
        assert_eq!(down.timing(false, false), (None, false));
        assert!(matches!(down.timing(true, false), (Some(_), false)));
        assert!(matches!(down.timing(false, true), (Some(_), true)));
        let mut input = BattlefieldInput::default();
        assert!(!input.push(hover));
        assert!(input.push(motion(5., false, false)));
        assert!(!input.push(sample(down)));
    }

    #[test]
    fn busy_world_preserves_click_time_pick_and_drag_excursion_through_release() {
        let mut input = BattlefieldInput::default();
        let right = NativeButton::Right;
        let view = glam::Mat4::from_translation(glam::Vec3::X * 10.);
        let at = Instant::now();
        input.push(Delivery {
            at: Some(at),
            timed_click: true,
            view: Some(view),
            ..sample(Input::Down(pos(10.), right, Default::default()))
        });
        input.push(motion(50., true, false));
        input.push(motion(10., true, false));
        assert!(input.captured(right, false));
        input.push(Delivery {
            at: Some(at + Duration::from_secs(1)),
            timed_click: true,
            ..sample(Input::Up(pos(10.), right))
        });
        assert!(!input.captured(right, false));
        assert!(input.next_ready(true).is_none());
        let down = input.next_ready(false).unwrap();
        assert_eq!(down.view, Some(view));
        assert!(matches!(down.input, Input::Down(_, NativeButton::Right, _)));
        for x in [50., 10.] {
            assert!(matches!(input.next_ready(false).unwrap().input,
                Input::Motion(m, true) if m.position == pos(x)));
        }
        let up = input.next_ready(false).unwrap();
        assert!(matches!(up.input, Input::Up(_, NativeButton::Right)));
        assert_eq!(
            up.at.unwrap().duration_since(down.at.unwrap()),
            Duration::from_secs(1)
        );
        assert!(input.is_empty());
    }

    #[test]
    fn coalescing_does_not_cross_modifiers_keys_repeats_or_pause() {
        let mut input = BattlefieldInput::default();
        let key = gpui::Keystroke {
            key: "p".to_string(),
            ..Default::default()
        };
        input.push(motion(2., true, true));
        input.push(motion(3., true, true));
        input.push(sample(Input::Modifiers(gpui::Modifiers {
            shift: true,
            ..Default::default()
        })));
        input.push(motion(4., true, true));
        input.push(sample(Input::Key(key.clone(), true, false, None)));
        input.push(sample(Input::Key(key.clone(), true, true, None)));
        input.push(sample(Input::Key(key, false, false, None)));
        input.push(motion(5., false, false));
        input.push(motion(6., false, false));
        let mut next = || input.next_ready(false).unwrap().input;
        assert!(matches!(next(), Input::Motion(m, true) if m.position == pos(3.)));
        assert!(matches!(next(), Input::Modifiers(m) if m.shift));
        assert!(matches!(next(), Input::Motion(m, true) if m.position == pos(4.)));
        assert!(matches!(next(), Input::Key(k, true, false, None) if k.key == "p"));
        assert!(matches!(next(), Input::Key(_, true, true, None)));
        assert!(matches!(next(), Input::Key(_, false, false, None)));
        assert!(matches!(next(), Input::Motion(m, true) if m.position == pos(6.)));
        assert!(input.is_empty());
    }

    #[test]
    fn hud_release_and_missing_release_end_only_the_owned_capture() {
        let mut input = BattlefieldInput::default();
        let left = NativeButton::Left;
        let right = NativeButton::Right;
        input.push(sample(Input::Down(pos(8.), left, Default::default())));
        assert!(input.captured(left, false));
        assert!(!input.captured(right, false));
        input.push(sample(Input::OverHud(pos(100.), left)));
        assert!(!input.captured(left, true));
        assert!(input.captured(right, true));
        input.push(motion(9., false, false));
        assert!(!input.captured(right, true));
        input.push(sample(Input::Down(pos(4.), right, Default::default())));
        input.push(sample(Input::Cancel));
        assert!(!input.captured(right, true));
    }

    #[test]
    fn a_world_change_between_events_discards_only_that_windows_remaining_input() {
        let mut first = BattlefieldInput::default();
        let mut second = BattlefieldInput::default();
        for input in [&mut first, &mut second] {
            input.observe(3);
            input.push(sample(Input::Down(
                pos(1.),
                NativeButton::Left,
                Default::default(),
            )));
            input.push(sample(Input::Up(pos(1.), NativeButton::Left)));
        }
        assert!(first.next_ready(false).is_some());
        assert!(first.observe(4));
        assert!(first.next_ready(false).is_none());
        assert!(!second.observe(3));
        assert!(matches!(
            second.next_ready(false).unwrap().input,
            Input::Down(..)
        ));
        assert!(matches!(
            second.next_ready(false).unwrap().input,
            Input::Up(..)
        ));
    }
}
