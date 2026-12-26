//! Pointer capture, hand panning, camera navigation, and key/cursor forwarding.
use super::*;

/// A plain Space press belongs to the game until the user starts a hand
/// gesture. Keep the drag captured through mouse-up even if Space is released
/// first, so neither edge of that click can issue a gameplay command.
#[derive(Default)]
pub(super) struct HandTool {
    pinned: bool,
    cancelled: bool,
    held: bool,
    plane: f32,
    used: bool,
    pub(super) anchor: Option<(NativeButton, gpui::Point<gpui::Pixels>)>,
}

impl HandTool {
    pub(super) fn active(&self) -> bool {
        self.pinned || self.held
    }

    fn cancel(&mut self) -> bool {
        if !self.active() && self.anchor.is_none() {
            return false;
        }
        self.pinned = false;
        self.used = true;
        // Keep swallowing the captured release. Dropping the owner here
        // could send half a click to the selection or command handler.
        if self.anchor.is_some() {
            self.cancelled = true;
        }
        true
    }

    fn press(&mut self) {
        self.held = true;
        self.used = self.anchor.is_some();
    }

    fn release_is_tap(&mut self) -> bool {
        std::mem::take(&mut self.held) && !self.used
    }

    fn wants_pan(&self, button: NativeButton, alt: bool) -> bool {
        match button {
            NativeButton::Left => self.active(),
            NativeButton::Middle => !alt,
            _ => false,
        }
    }

    fn begin_drag(&mut self, button: NativeButton, position: gpui::Point<gpui::Pixels>) {
        self.used = true;
        self.cancelled = false;
        self.anchor = Some((button, position));
    }

    pub(super) fn owns(&self, button: NativeButton) -> bool {
        self.anchor.is_some_and(|(owner, _)| owner == button)
    }

    fn drag_to(&mut self, position: gpui::Point<gpui::Pixels>) -> Option<(f32, f32)> {
        if self.cancelled {
            return None;
        }
        let (_, anchor) = self.anchor.as_mut()?;
        let previous = std::mem::replace(anchor, position);
        Some((f32::from(position.x - previous.x), f32::from(position.y - previous.y)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BattlefieldMotion {
    Hover,
    Drag,
    Recover,
    Ignore,
}

// GPUI routes events by the hitbox under the cursor. A drag, however, belongs
// to the surface that received the press. Never adopt a drag from the radar.
fn battlefield_motion(hovered: bool, captured: bool, pressed: bool) -> BattlefieldMotion {
    match (hovered, captured, pressed) {
        (_, true, true) => BattlefieldMotion::Drag,
        (_, true, false) => BattlefieldMotion::Recover,
        (true, false, false) => BattlefieldMotion::Hover,
        _ => BattlefieldMotion::Ignore,
    }
}

pub(super) fn inside_game_window(position: gpui::Point<gpui::Pixels>, size: gpui::Size<gpui::Pixels>) -> bool {
    position.x >= px(0.) && position.y >= px(0.)
        && position.x < size.width && position.y < size.height
}

/// A pointer event from the opt-in test channel, such as `click|400|300` or
/// `right_alt_drag|400|300`. Buttons and held keys come before the gesture.
pub(super) struct ProbePointer {
    pub position: gpui::Point<gpui::Pixels>,
    pub button: gpui::MouseButton,
    pub modifiers: gpui::Modifiers,
    pub gesture: ProbeGesture,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ProbeGesture { Move, Down, Drag, Up, Click, DoubleClick }

pub(super) fn probe_pointer(args: &str, size: gpui::Size<gpui::Pixels>) -> Option<ProbePointer> {
    let mut fields = args.split('|');
    let (mut button, mut modifiers, mut gesture) = (gpui::MouseButton::Left, gpui::Modifiers::default(), None);
    for word in fields.next()?.split('_') {
        match word {
            "right" => button = gpui::MouseButton::Right,
            "middle" => button = gpui::MouseButton::Middle,
            "shift" => modifiers.shift = true,
            "alt" => modifiers.alt = true,
            "ctrl" => modifiers.control = true,
            "move" => gesture = Some(ProbeGesture::Move),
            "down" => gesture = Some(ProbeGesture::Down),
            "drag" => gesture = Some(ProbeGesture::Drag),
            "up" => gesture = Some(ProbeGesture::Up),
            "click" => gesture = Some(ProbeGesture::Click),
            "doubleclick" => gesture = Some(ProbeGesture::DoubleClick),
            _ => return None,
        }
    }
    let position = gpui::point(px(fields.next()?.parse().ok()?), px(fields.next()?.parse().ok()?));
    (fields.next().is_none() && inside_game_window(position, size))
        .then_some(ProbePointer { position, button, modifiers, gesture: gesture? })
}

/// `q`, `ctrl-1` or `alt-shift-2` from the same channel.
pub(super) fn probe_key(text: &str) -> gpui::Keystroke {
    let mut words = text.split('-').rev();
    let key = words.next().unwrap_or_default().to_owned();
    let mut modifiers = gpui::Modifiers::default();
    for word in words {
        match word {
            "ctrl" => modifiers.control = true,
            "alt" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            "cmd" => modifiers.platform = true,
            _ => {}
        }
    }
    let key_char = (key.chars().count() == 1 && !modifiers.control && !modifiers.platform).then(|| key.clone());
    gpui::Keystroke { modifiers, key, key_char }
}

impl ProbePointer {
    pub(super) fn dispatch(self, window: &mut gpui::Window, cx: &mut gpui::App) {
        use gpui::PlatformInput;
        use ProbeGesture::*;
        let Self { position, button, modifiers, gesture } = self;
        window.dispatch_event(PlatformInput::ModifiersChanged(gpui::ModifiersChangedEvent {
            modifiers, capslock: Default::default(),
        }), cx);
        let pressed_button = matches!(gesture, Drag | Up).then_some(button);
        window.dispatch_event(PlatformInput::MouseMove(gpui::MouseMoveEvent {
            position, pressed_button, modifiers,
        }), cx);
        let presses = match gesture { Move | Drag => 0, Down | Up | Click => 1, DoubleClick => 2 };
        for click_count in 1..=presses {
            if gesture != Up {
                window.dispatch_event(PlatformInput::MouseDown(gpui::MouseDownEvent {
                    position, button, click_count, first_mouse: false, modifiers,
                }), cx);
            }
            if gesture != Down {
                window.dispatch_event(PlatformInput::MouseUp(gpui::MouseUpEvent {
                    position, button, click_count, modifiers,
                }), cx);
            }
        }
    }
}

fn side_scroll_edge((x, y): (f32, f32), (width, height): (u32, u32), left: bool) -> bool {
    let edge = super::super::mouse::EDGE_SCROLL_SIZE;
    (0.0..height as f32).contains(&y)
        && (0.0..width as f32).contains(&x)
        && if left { x < edge } else { x >= width as f32 - edge }
}

#[derive(Debug, PartialEq)]
pub(super) enum Navigation {
    Pan(f32, f32),
    Zoom(f32),
    Reset,
    FrameForces,
    FrameSelection,
    PreviousView,
    History(bool),
    FollowUnit,
}

fn modern_scroll(delta: ScrollDelta, mods: gpui::Modifiers) -> Option<Navigation> {
    // AppKit precise deltas and engine.mouse_position are both in points.
    // Multiplying only the deltas by the Retina scale doubles pan speed.
    let (x, y) = match delta {
        ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
        ScrollDelta::Lines(p) if mods.shift && !mods.platform && !mods.control => {
            (p.x * 32., p.y * 32.)
        }
        ScrollDelta::Lines(_) => return None, // retain native wheel zoom
    };
    Some(if mods.platform || mods.control {
        Navigation::Zoom(-y / 40.)
    } else if mods.shift {
        // AppKit already swaps the axes for some Shift-wheel devices.
        Navigation::Pan(if x.abs() >= y.abs() { x } else { y }, 0.)
    } else {
        Navigation::Pan(x, y)
    })
}

fn modern_shortcut(key: &str, mods: gpui::Modifiers) -> Option<Navigation> {
    if mods.alt && !mods.platform && !mods.control && !mods.shift {
        return match key {
            "left" => Some(Navigation::History(false)),
            "right" => Some(Navigation::History(true)),
            _ => None,
        };
    }
    if mods.alt || !(mods.platform || mods.control) {
        return None;
    }
    match key {
        "+" | "=" => Some(Navigation::Zoom(-1.)),
        "-" | "_" => Some(Navigation::Zoom(1.)),
        // Control + digits still assign groups. Shift + digits add to selection.
        "1" if mods.platform && !mods.control && !mods.shift => Some(Navigation::FrameForces),
        "2" if mods.platform && !mods.control && !mods.shift => Some(Navigation::FrameSelection),
        "3" if mods.platform && !mods.control && !mods.shift => Some(Navigation::PreviousView),
        "4" if mods.platform && !mods.control && !mods.shift => Some(Navigation::FollowUnit),
        "0" if mods.platform && !mods.control && !mods.shift => Some(Navigation::Reset),
        _ => None,
    }
}

impl GeneralsGpuiHostView {
    pub(super) fn forward_cursor(&mut self, position: gpui::Point<gpui::Pixels>) {
        if self.menu_visible {
            return;
        }
        let scale = self
            .gpui_host
            .as_ref()
            .map_or(1.0, |h| h.scale_factor().max(0.5) as f32);
        if let Some(engine) = self.engine.as_mut() {
            let _ = engine.apply_cursor_position(
                f32::from(position.x) * scale,
                f32::from(position.y) * scale,
            );
        }
    }

    pub(super) fn can_navigate(&self, check_pointer: bool) -> bool {
        let Some(engine) = self.engine.as_ref() else { return false };
        !self.menu_visible
            && self.held_buttons.is_empty()
            && self.radar.pan_button.is_none()
            && engine.modern_camera_enabled()
            && engine.lookat_input_enabled()
            && engine.communicator_accepts_key()
            && !engine.game_client.diplomacy().is_active()
            && !engine.game_client.quit_menu_visible()
            && !engine.control_bar.get_science_state().is_visible
            && !engine.is_rmb_scrolling
            && !engine.is_mmb_rotating
            && !engine.is_dragging
            && engine.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
                manager.get_capture().is_none() && manager.get_grab_window().is_none()
            })
            && (!check_pointer || !engine.host_pixel_blocked_by_opaque_window(engine.mouse_position))
    }

    pub(super) fn navigate(&mut self, navigation: Navigation) {
        let Some(engine) = self.engine.as_mut() else { return };
        match navigation {
            Navigation::Pan(x, y) if x.is_finite() && y.is_finite() && (x != 0. || y != 0.) => {
                engine.modern_pan_pixels(x, y, self.hand.anchor.map(|_| self.hand.plane));
            }
            Navigation::Zoom(steps) if steps.is_finite() && steps != 0. => {
                engine.modern_zoom_at_cursor(steps);
            }
            Navigation::Reset => engine.modern_reset_zoom(),
            Navigation::FrameForces => engine.modern_frame_units(false),
            Navigation::FrameSelection => engine.modern_frame_units(true),
            Navigation::PreviousView => engine.modern_swap_view(),
            Navigation::History(forward) => engine.modern_visit_view(forward),
            Navigation::FollowUnit => engine.modern_follow_unit(),
            _ => return,
        }
        self.hand.used = true;
    }

    pub(super) fn forward_motion(&mut self, position: gpui::Point<gpui::Pixels>) {
        if self.hand.anchor.is_none() {
            self.forward_cursor(position);
            return;
        }
        if let Some((x, y)) = self.hand.drag_to(position) {
            // A captured drag can cross the HUD, but a newly opened modal
            // must terminate it without moving again when the modal closes.
            if self.can_navigate(false) {
                // The hand owns this motion. Pick once against the moved view,
                // without sending a second gameplay move against the old view.
                if let Some(engine) = self.engine.as_mut() {
                    engine.mouse_position = (position.x.into(), position.y.into());
                    engine.mouse_cursor_seen = true;
                }
                self.navigate(Navigation::Pan(x, y));
            } else {
                self.hand.cancel();
            }
        }
    }

    /// While a test drives the pointer, the hand on the real mouse does not.
    pub(super) fn scripted_pointer_owns(&self, position: gpui::Point<gpui::Pixels>) -> bool {
        self.scripted.is_some_and(|(when, at)| at != position && when.elapsed().as_secs() < 30)
    }

    pub(super) fn battlefield_motion(&mut self, event: &gpui::MouseMoveEvent, hovered: bool) {
        // The pointer may return from outside the window directly over the
        // battlefield, bypassing the radar's own release and move handlers.
        if event.pressed_button.is_none() {
            self.radar.pan_button = None;
        }
        let captured = self.hand.anchor.is_some() || !self.held_buttons.is_empty();
        match battlefield_motion(hovered, captured, event.pressed_button.is_some()) {
            BattlefieldMotion::Hover | BattlefieldMotion::Drag => self.forward_motion(event.position),
            BattlefieldMotion::Recover => {
                // A release outside the application can be missing on reentry.
                self.cancel_mouse_capture();
                if hovered {
                    self.forward_cursor(event.position);
                }
            }
            BattlefieldMotion::Ignore => {}
        }
        if !hovered {
            // A full-height sidebar would otherwise make one direction
            // unreachable. Only pass the physical edge to the camera. Never
            // forward a hover, button or placement action into the battlefield.
            let position = (f32::from(event.position.x), f32::from(event.position.y));
            let scrolling = !captured
                && event.pressed_button.is_none()
                && self.engine.as_ref().is_some_and(|engine| {
                    !engine.is_windowed && engine.native_bar_visible() && engine.side_hud()
                        && side_scroll_edge(position, engine.displayed_camera().viewport.display_size(), engine.left_hud())
                        && engine.modern_setting("ModernEdges", 0) > 0
                })
                && self.can_navigate(false);
            if let Some(engine) = self.engine.as_mut() {
                engine.mouse_cursor_seen = scrolling;
                if scrolling {
                    engine.mouse_position = position;
                }
            }
        }
    }

    pub(super) fn release_over_hud(&mut self, position: gpui::Point<gpui::Pixels>, button: NativeButton) {
        if self.engine.as_ref().is_some_and(|engine| {
            engine.game_client.diplomacy().is_active() || engine.game_client.quit_menu_visible()
                || engine.control_bar.get_science_state().is_visible || !engine.lookat_input_enabled()
        }) {
            self.cancel_mouse_capture();
            return;
        }
        // WindowXlat.cpp keeps an anchored building's release even over UI.
        // A marquee or secondary order, in contrast, must never fire there.
        let anchored = button == NativeButton::Left && self.engine.as_ref().is_some_and(|engine| {
            engine.pending_structure_placement.as_ref().is_some_and(|p| p.anchor.is_some())
        });
        if self.hand.owns(button) || anchored {
            self.forward_mouse_button(position, button, false);
        } else {
            self.forward_motion(position);
            self.cancel_captured_button(button);
        }
        if let Some(engine) = self.engine.as_mut() {
            engine.mouse_cursor_seen = false;
        }
    }

    fn cancel_captured_button(&mut self, button: NativeButton) {
        let Some(index) = self.held_buttons.iter().position(|held| *held == button) else {
            return;
        };
        self.held_buttons.remove(index);
        let Some(engine) = self.engine.as_mut() else { return };
        engine.inject_game_client_mouse_button(button, false);
        match button {
            NativeButton::Left => {
                // A grabbed legacy widget still needs an outside release.
                if engine.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
                    manager.get_grab_window().is_some() && manager.get_capture().is_none()
                }) {
                    let _ = engine.dispatch_os_mouse_to_window_manager(
                        button, false, -1, -1, MouseInputOrigin::Injected,
                    );
                }
                engine.lmb_context_started_physically = false;
                if engine.is_dragging || engine.selection_start_screen.is_some()
                    || engine.pending_structure_placement.as_ref().is_some_and(|p| p.anchor.is_some())
                {
                    engine.cancel_area_select_from_control_bar();
                }
            }
            NativeButton::Right => {
                engine.rmb_scroll_started_physically = false;
                engine.rmb_deselect_down_screen = None;
                engine.rmb_deselect_down_at = None;
                engine.rmb_deselect_down_camera = None;
                if engine.is_rmb_scrolling {
                    engine.stop_rmb_lookat_scroll();
                }
            }
            NativeButton::Middle => {
                // end_mmb_lookat_rotate also interprets a tap as a camera
                // reset. A cancelled gesture must never trigger that action.
                engine.cancel_mmb_lookat_rotate();
            }
            _ => {}
        }
    }

    // Losing capture must stop scrolling and selection without issuing
    // an order at the last in-bounds cursor position (LookAt/SelectionXlat).
    pub(super) fn cancel_mouse_capture(&mut self) {
        self.hovered_order = None;
        self.hand = HandTool::default();
        self.radar.pan_button = None;
        // Reset the translator before draining individual latches. Otherwise
        // cancelling Middle/Right first can leave the camera keyboard lock set.
        if let Some(engine) = self.engine.as_mut()
            && (engine.is_rmb_scrolling || engine.is_mmb_rotating)
        {
            engine.apply_look_at_reset_modes();
        }
        while let Some(&button) = self.held_buttons.last() {
            self.cancel_captured_button(button);
        }
        if let Some(engine) = self.engine.as_mut() {
            engine.mouse_cursor_seen = false;
            if engine.is_dragging || engine.selection_start_screen.is_some() {
                engine.cancel_area_select_from_control_bar();
            }
        }
    }

    pub(super) fn forward_mouse_button(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        button: winit::event::MouseButton,
        pressed: bool,
    ) {
        if self.menu_visible {
            return;
        }
        if self.hand.anchor.is_some() {
            if !pressed && self.hand.owns(button) {
                self.forward_motion(position);
                self.hand.anchor = None;
            }
            return;
        }
        let modern = self.engine.as_ref().is_some_and(|engine| engine.modern_camera_enabled());
        if pressed && modern && (button == NativeButton::Middle || self.hand.active()) {
            self.hand.used = true;
            let logical = (f32::from(position.x), f32::from(position.y));
            let world = self.can_navigate(false) && self.engine.as_ref().is_some_and(|engine| {
                !engine.host_pixel_blocked_by_opaque_window(logical)
            });
            if world && self.hand.wants_pan(button, self.last_modifiers.alt) {
                self.forward_cursor(position);
                self.hand.plane = self
                    .engine
                    .as_ref()
                    .map_or(0., |engine| engine.mouse_world_position.y);
                self.hand.begin_drag(button, position);
                return;
            }
            // The HUD ignores middle clicks, so forwarding one over a panel
            // would fall through to LookAt and unexpectedly reset the camera.
            // Alt+Middle on the battlefield retains the original rotation.
            if !world && button == NativeButton::Middle {
                return;
            }
        }
        if pressed {
            if !self.held_buttons.contains(&button) {
                self.held_buttons.push(button);
            }
        } else if let Some(index) = self.held_buttons.iter().position(|held| *held == button) {
            self.held_buttons.remove(index);
        } else {
            return;
        }
        self.forward_cursor(position);
        if let Some(engine) = self.engine.as_mut() {
            let _ = engine.handle_mouse_button_input(button, pressed, MouseInputOrigin::Physical);
            // A widget under the release can consume MiddleUp after the
            // battlefield accepted MiddleDown. Don't leave rotation latched.
            if modern && !pressed && button == NativeButton::Middle && engine.is_mmb_rotating {
                engine.end_mmb_lookat_rotate();
            }
        }
    }

    pub(super) fn forward_pinch(&mut self, event: &gpui::PinchEvent) {
        if self.hand.anchor.is_none() && self.can_navigate(false) {
            self.forward_cursor(event.position);
            if self.can_navigate(true) {
                let factor = self.engine.as_ref().and_then(|e| e.gpui_menu.as_ref())
                    .map_or(1., |host| host.play_value("ModernTouch") as f32 / 100.);
                self.navigate(Navigation::Zoom(-event.delta * 10. * factor));
            }
        }
    }

    pub(super) fn forward_scroll(&mut self, event: &gpui::ScrollEvent) {
        if self.menu_visible || self.hand.anchor.is_some() || self.radar.pan_button.is_some()
            || self.engine.as_ref().is_some_and(|engine| {
                engine.modern_camera_enabled() && (engine.is_mmb_rotating || !self.held_buttons.is_empty())
            })
        {
            return;
        }
        self.forward_cursor(event.position);
        let delta = match event.delta {
            ScrollDelta::Lines(pt) => MouseScrollDelta::LineDelta(pt.x, pt.y),
            ScrollDelta::Pixels(pt) => MouseScrollDelta::PixelDelta(PhysicalPosition::new(
                f64::from(f32::from(pt.x)),
                f64::from(f32::from(pt.y)),
            )),
        };
        let modern = self.engine.as_ref().is_some_and(|engine| engine.modern_camera_enabled());
        if modern && !self.can_navigate(true) {
            // Give a captured list its wheel event without zooming the terrain
            // underneath it. This applies equally to detents and trackpads.
            if let Some(engine) = self.engine.as_mut() {
                let (x, y) = engine.mouse_position;
                let _ = engine.dispatch_os_mouse_wheel(&delta, x as i32, y as i32);
            }
            return;
        }
        if modern && let Some(gesture) = modern_scroll(event.delta, event.modifiers) {
            let Some(engine) = self.engine.as_mut() else { return };
            let (x, y) = engine.mouse_position;
            if matches!(engine.dispatch_os_mouse_wheel(&delta, x as i32, y as i32), Ok(false))
                && self.can_navigate(true)
            {
                let factor = self
                    .engine
                    .as_ref()
                    .and_then(|e| e.gpui_menu.as_ref())
                    .map_or(1., |host| host.play_value("ModernTouch") as f32 / 100.);
                self.navigate(match gesture {
                    Navigation::Pan(x, y) => Navigation::Pan(x * factor, y * factor),
                    Navigation::Zoom(z) => Navigation::Zoom(z * factor),
                    other => other,
                });
            }
            return;
        }
        if let Some(engine) = self.engine.as_mut() {
            let _ = engine.handle_mouse_wheel_input(&delta);
        }
    }

    pub(super) fn forward_key(
        &mut self, keystroke: &gpui::Keystroke, pressed: bool, repeat: bool, keypad: Option<KeyCode>,
    ) {
        if self.menu_visible {
            return;
        }
        let mods = keystroke.modifiers;
        if pressed && let Some(engine) = self.engine.as_mut()
            && engine.with_build_plans(|plans, engine| plans.name_key(engine,keystroke)) {
            self.translated.insert(keystroke.key.clone(),None);
            return;
        }
        if pressed && keystroke.key == "escape" && self.hand.cancel() {
            return;
        }
        if keystroke.key == "space" {
            // Shift+Space latches the temporary hand. Leave authored and
            // user-remapped hotkeys alone, including plain Space on tap.
            if pressed && mods.shift && !mods.platform && !mods.control && !mods.alt
                && !self.hand.held && self.hand.anchor.is_none() && self.can_navigate(false)
                && let Some(engine) = self.engine.as_ref()
                && engine.lookup_command_map_remap(
                    &Key::Named(NamedKey::Space), Some(&PhysicalKey::Code(KeyCode::Space)),
                    false, true,
                ).is_none()
            {
                if !repeat {
                    self.hand.pinned = !self.hand.pinned;
                    self.translated.insert(keystroke.key.clone(), None);
                }
                return;
            }
            if self.hand.held {
                if !pressed && self.hand.release_is_tap() && self.can_navigate(false)
                    && let Some(engine) = self.engine.as_mut()
                {
                    let physical = PhysicalKey::Code(KeyCode::Space);
                    let logical = Key::Named(NamedKey::Space);
                    let _ = engine.handle_keyboard_input(&logical, &physical, true, false);
                    let _ = engine.handle_keyboard_input(&logical, &physical, false, false);
                }
                return;
            }
            if pressed && !repeat && !mods.platform && !mods.control && !mods.shift && !mods.alt
                && self.can_navigate(false)
            {
                self.hand.press();
                return;
            }
        }
        if pressed && let Some(gesture) = modern_shortcut(&keystroke.key, mods)
            && self.hand.anchor.is_none() && self.can_navigate(false)
            && let Some((physical, logical)) = map_gpui_keystroke(keystroke)
            && let Some(engine) = self.engine.as_ref()
            && (mods.platform || engine.lookup_command_map_remap(
                &logical, Some(&physical), false, true,
            ).is_none())
        {
            if !repeat || matches!(gesture, Navigation::Zoom(_)) {
                self.navigate(gesture);
            }
            return;
        }
        // Leave Command shortcuts to AppKit. A key already held by the
        // battlefield still needs its release if Command was pressed later.
        if pressed && keystroke.modifiers.platform {
            return;
        }
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        // Keep the same match state when switching HUD presentation.
        if pressed
            && mods.control
            && mods.shift
            && !mods.alt
            && keystroke.key.eq_ignore_ascii_case("h")
            && engine.current_state == super::super::GameState::InGame
            && let Some(host) = engine.gpui_menu.as_mut()
        {
            if !repeat {
                host.hud_enabled = !host.hud_enabled;
                host.freeze = false;
                host.fork_prompt = false;
                let native = host.hud_enabled && engine.game_client.host_presents_startup();
                engine.switch_native_hud(native);
            }
            return;
        }
        let mapped = if let Some(code) = keypad {
            // Preserve the character for chat. CommandMap and camera holds
            // distinguish physical keypad digits from number-row groups.
            Some((PhysicalKey::Code(code), Key::Character(keystroke.key.as_str().into())))
        } else if !pressed {
            self.translated
                .remove(&keystroke.key)
                .unwrap_or_else(|| map_gpui_keystroke(keystroke))
        } else if let Some(held) = self.translated.get(&keystroke.key) {
            held.clone()
        } else if !repeat
            && engine.modern_camera_enabled()
            && engine.communicator_accepts_key()
            && engine.lookat_input_enabled()
            && !engine.chat_panel.is_open()
            && !engine.game_client.diplomacy().is_active()
            && !engine.control_bar.get_science_state().is_visible
            && engine.current_state == super::super::GameState::InGame
        {
            let layout = engine.modern_setting("ModernKeys", 0);
            let key = keystroke.key.as_str();
            let mut translated = keystroke.clone();
            let plain = !mods.control && !mods.alt && !mods.shift;
            let replacement = match layout {
                0 => engine.gpui_menu.as_ref().and_then(|h| h.mapped_letter(key)),
                2 if plain => wasd_swap(key),
                _ => None,
            };
            if let Some(replacement) = replacement {
                translated.key = replacement.into();
            }
            if self.held_buttons.is_empty() && self.hand.anchor.is_none()
                && (engine.with_build_plans(|plans, engine| plans.key(engine, keystroke))
                    || (mods.control && mods.shift && !mods.alt && self.factory_tools.shortcut(engine, key)))
            {
                self.translated.insert(keystroke.key.clone(), None);
                return;
            }
            if mods.control && !mods.alt && !mods.shift && key == "h" && self.held_buttons.is_empty() {
                self.economy.open = false;
                engine.toggle_alert_history();
                self.translated.insert(keystroke.key.clone(), None);
                return;
            }
            if translated.key == "p"
                && !mods.alt
                && !mods.shift
                && !mods.control
                && engine.modern_setting("ModernPlanning", 0) == 1
                && !engine.presentation_or_boot_in_replay_game()
                && engine.live_multiplayer.is_none()
                && !engine.game_logic.host().cinematic_letterbox()
                && let Some(host) = engine.gpui_menu.as_mut().filter(|h| h.hud_enabled)
            {
                host.freeze = !host.freeze;
                self.translated.insert(keystroke.key.clone(), None);
                return;
            }
            if translated.key == "g" && plain && self.held_buttons.is_empty()
                && engine.native_bar_visible()
                && engine.cycle_placement_grid()
            {
                self.translated.insert(keystroke.key.clone(), None);
                return;
            }
            if translated.key == "r"
                && !mods.control
                && !mods.alt
                && self.held_buttons.is_empty()
                && let Some(pending) = engine.pending_structure_placement.as_ref()
            {
                let quarter = std::f32::consts::FRAC_PI_2;
                let angle = pending.facing + if mods.shift { quarter } else { -quarter };
                engine.apply_structure_placement_angle(angle.rem_euclid(std::f32::consts::TAU));
                engine.sync_pending_structure_placement_cursor();
                self.translated.insert(keystroke.key.clone(), None);
                return;
            }
            let pick = translated.key == "q"
                && !mods.control
                && !mods.shift
                && (mods.alt || layout != 1)
                && self.held_buttons.is_empty()
                && self.hand.anchor.is_none()
                && !engine.host_pixel_blocked_by_opaque_window(engine.mouse_position)
                && engine.pick_construction();
            let grid = !pick
                && layout == 1
                && !mods.control
                && !mods.alt
                && self.held_buttons.is_empty()
                && !engine.selected_objects.is_empty()
                && grid_slot(key).is_some_and(|slot| engine.activate_grid_command(slot));
            let mapped = if pick || grid {
                None
            } else {
                map_gpui_keystroke(&translated)
            };
            if pick || grid || replacement.is_some_and(|k| k != key) {
                self.translated
                    .insert(keystroke.key.clone(), mapped.clone());
            }
            mapped
        } else {
            map_gpui_keystroke(keystroke)
        };
        if let Some((physical, logical)) = mapped {
            // Enter/Escape can dismiss a menu before the physical key
            // comes up. Only gameplay presses own repeats and releases.
            // A number-row key can share its logical digit with a held
            // keypad key. Always let the physical keypad release clear it.
            if (repeat || (!pressed && keypad.is_none())) && !engine.keys_pressed.contains(&logical) {
                return;
            }
            // GeneralsExpPoints.cpp consumes Escape. This overlay deliberately
            // declines keyboard focus, so give it first refusal before OPTIONS.
            if pressed && logical == Key::Named(NamedKey::Escape)
                && engine.current_state == super::super::GameState::InGame
                && !engine.chat_panel.is_open()
                && engine.control_bar.get_science_state().is_visible
            {
                let owner = engine.game_client.window_manager_owner_ref();
                owner.with_manager(|manager| engine.control_bar.hide_purchase_science(manager));
                return;
            }
            let _ = engine.handle_keyboard_input(&logical, &physical, pressed, repeat);
        }
    }

    pub(super) fn forward_modifiers(&mut self, next: gpui::Modifiers) {
        let prev = self.last_modifiers;
        self.last_modifiers = next;
        if self.menu_visible {
            return;
        }
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        if prev.control != next.control {
            let _ = engine.handle_keyboard_input(
                &Key::Named(NamedKey::Control),
                &PhysicalKey::Code(KeyCode::ControlLeft),
                next.control,
                false,
            );
        }
        if prev.shift != next.shift {
            let _ = engine.handle_keyboard_input(
                &Key::Named(NamedKey::Shift),
                &PhysicalKey::Code(KeyCode::ShiftLeft),
                next.shift,
                false,
            );
        }
        if prev.alt != next.alt {
            let _ = engine.handle_keyboard_input(
                &Key::Named(NamedKey::Alt),
                &PhysicalKey::Code(KeyCode::AltLeft),
                next.alt,
                false,
            );
        }
    }
}

pub(super) fn map_winit_cursor(icon: Option<winit::window::CursorIcon>) -> gpui::CursorStyle {
    use winit::window::CursorIcon;
    match icon {
        Some(CursorIcon::Crosshair) => gpui::CursorStyle::Crosshair,
        // A task on the thing under the pointer: the label beside it says which.
        Some(CursorIcon::Pointer | CursorIcon::Progress | CursorIcon::Copy) => gpui::CursorStyle::PointingHand,
        Some(CursorIcon::NotAllowed | CursorIcon::NoDrop) => gpui::CursorStyle::OperationNotAllowed,
        Some(CursorIcon::AllScroll | CursorIcon::Move) => gpui::CursorStyle::OpenHand,
        Some(CursorIcon::Grabbing) => gpui::CursorStyle::ClosedHand,
        Some(CursorIcon::Text) => gpui::CursorStyle::IBeam,
        _ => gpui::CursorStyle::Arrow,
    }
}

fn grid_slot(key: &str) -> Option<usize> {
    let [k] = key.as_bytes() else { return None };
    // ControlBar.wnd numbers top then bottom within each column.
    super::super::gpui_menu_host::GRID_KEYS
        .iter()
        .position(|v| v == k)
        .map(|i| i + 1)
}

fn wasd_swap(key: &str) -> Option<&'static str> {
    [("w", "up"), ("s", "down"), ("a", "left"), ("d", "right")]
        .into_iter()
        .find_map(|(k, dir)| {
            if key == k {
                Some(dir)
            } else if key == dir {
                Some(k)
            } else {
                None
            }
        })
}

#[test]
fn modern_grid_and_camera_follow_the_authored_columns() {
    for (column, (top, bottom)) in "qwertyu".chars().zip("asdfghj".chars()).enumerate() {
        assert_eq!(grid_slot(&top.to_string()), Some(2 * column + 1));
        assert_eq!(grid_slot(&bottom.to_string()), Some(2 * column + 2));
    }
    assert_eq!(grid_slot("left"), None);
    for key in ["w", "a", "s", "d"] {
        assert_eq!(wasd_swap(wasd_swap(key).unwrap()), Some(key));
    }
}

fn map_gpui_keystroke(keystroke: &gpui::Keystroke) -> Option<(PhysicalKey, Key)> {
    // AppKit reports shifted punctuation as the key itself. CommandMap
    // addresses physical number-row keys for Shift+digit (ADD_TEAM).
    let k = keystroke.key.as_str();
    let mapped = match k {
        "escape" => (KeyCode::Escape, Key::Named(NamedKey::Escape)),
        "enter" => (KeyCode::Enter, Key::Named(NamedKey::Enter)),
        "space" => (KeyCode::Space, Key::Named(NamedKey::Space)),
        "backspace" => (KeyCode::Backspace, Key::Named(NamedKey::Backspace)),
        "tab" => (KeyCode::Tab, Key::Named(NamedKey::Tab)),
        "delete" => (KeyCode::Delete, Key::Named(NamedKey::Delete)),
        "insert" => (KeyCode::Insert, Key::Named(NamedKey::Insert)),
        "up" => (KeyCode::ArrowUp, Key::Named(NamedKey::ArrowUp)),
        "down" => (KeyCode::ArrowDown, Key::Named(NamedKey::ArrowDown)),
        "left" => (KeyCode::ArrowLeft, Key::Named(NamedKey::ArrowLeft)),
        "right" => (KeyCode::ArrowRight, Key::Named(NamedKey::ArrowRight)),
        "home" => (KeyCode::Home, Key::Named(NamedKey::Home)),
        "end" => (KeyCode::End, Key::Named(NamedKey::End)),
        "pageup" => (KeyCode::PageUp, Key::Named(NamedKey::PageUp)),
        "pagedown" => (KeyCode::PageDown, Key::Named(NamedKey::PageDown)),
        "f1" => (KeyCode::F1, Key::Named(NamedKey::F1)),
        "f2" => (KeyCode::F2, Key::Named(NamedKey::F2)),
        "f3" => (KeyCode::F3, Key::Named(NamedKey::F3)),
        "f4" => (KeyCode::F4, Key::Named(NamedKey::F4)),
        "f5" => (KeyCode::F5, Key::Named(NamedKey::F5)),
        "f6" => (KeyCode::F6, Key::Named(NamedKey::F6)),
        "f7" => (KeyCode::F7, Key::Named(NamedKey::F7)),
        "f8" => (KeyCode::F8, Key::Named(NamedKey::F8)),
        "f9" => (KeyCode::F9, Key::Named(NamedKey::F9)),
        "f10" => (KeyCode::F10, Key::Named(NamedKey::F10)),
        "f11" => (KeyCode::F11, Key::Named(NamedKey::F11)),
        "f12" => (KeyCode::F12, Key::Named(NamedKey::F12)),
        "a" => (KeyCode::KeyA, Key::Character("a".into())),
        "b" => (KeyCode::KeyB, Key::Character("b".into())),
        "c" => (KeyCode::KeyC, Key::Character("c".into())),
        "d" => (KeyCode::KeyD, Key::Character("d".into())),
        "e" => (KeyCode::KeyE, Key::Character("e".into())),
        "f" => (KeyCode::KeyF, Key::Character("f".into())),
        "g" => (KeyCode::KeyG, Key::Character("g".into())),
        "h" => (KeyCode::KeyH, Key::Character("h".into())),
        "i" => (KeyCode::KeyI, Key::Character("i".into())),
        "j" => (KeyCode::KeyJ, Key::Character("j".into())),
        "k" => (KeyCode::KeyK, Key::Character("k".into())),
        "l" => (KeyCode::KeyL, Key::Character("l".into())),
        "m" => (KeyCode::KeyM, Key::Character("m".into())),
        "n" => (KeyCode::KeyN, Key::Character("n".into())),
        "o" => (KeyCode::KeyO, Key::Character("o".into())),
        "p" => (KeyCode::KeyP, Key::Character("p".into())),
        "q" => (KeyCode::KeyQ, Key::Character("q".into())),
        "r" => (KeyCode::KeyR, Key::Character("r".into())),
        "s" => (KeyCode::KeyS, Key::Character("s".into())),
        "t" => (KeyCode::KeyT, Key::Character("t".into())),
        "u" => (KeyCode::KeyU, Key::Character("u".into())),
        "v" => (KeyCode::KeyV, Key::Character("v".into())),
        "w" => (KeyCode::KeyW, Key::Character("w".into())),
        "x" => (KeyCode::KeyX, Key::Character("x".into())),
        "y" => (KeyCode::KeyY, Key::Character("y".into())),
        "z" => (KeyCode::KeyZ, Key::Character("z".into())),
        "0" | ")" => (KeyCode::Digit0, Key::Character("0".into())),
        "1" | "!" => (KeyCode::Digit1, Key::Character("1".into())),
        "2" | "@" => (KeyCode::Digit2, Key::Character("2".into())),
        "3" | "#" => (KeyCode::Digit3, Key::Character("3".into())),
        "4" | "$" => (KeyCode::Digit4, Key::Character("4".into())),
        "5" | "%" => (KeyCode::Digit5, Key::Character("5".into())),
        "6" | "^" => (KeyCode::Digit6, Key::Character("6".into())),
        "7" | "&" => (KeyCode::Digit7, Key::Character("7".into())),
        "8" | "*" => (KeyCode::Digit8, Key::Character("8".into())),
        "9" | "(" => (KeyCode::Digit9, Key::Character("9".into())),
        "-" | "_" => (KeyCode::Minus, Key::Character("-".into())),
        "=" | "+" => (KeyCode::Equal, Key::Character("=".into())),
        "[" | "{" => (KeyCode::BracketLeft, Key::Character("[".into())),
        "]" | "}" => (KeyCode::BracketRight, Key::Character("]".into())),
        ";" | ":" => (KeyCode::Semicolon, Key::Character(";".into())),
        "\\" | "|" => (KeyCode::Backslash, Key::Character("\\".into())),
        "'" | "\"" => (KeyCode::Quote, Key::Character("'".into())),
        "," | "<" => (KeyCode::Comma, Key::Character(",".into())),
        "." | ">" => (KeyCode::Period, Key::Character(".".into())),
        "/" | "?" => (KeyCode::Slash, Key::Character("/".into())),
        "`" | "~" => (KeyCode::Backquote, Key::Character("`".into())),
        _ => return None,
    };
    Some((PhysicalKey::Code(mapped.0), mapped.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_pointer_stays_inside_the_receiving_window() {
        let size = gpui::size(px(960.), px(600.));
        let held = probe_pointer("right_alt_drag|870|442", size).unwrap();
        assert_eq!((held.button, held.modifiers.alt, held.gesture), (gpui::MouseButton::Right, true, ProbeGesture::Drag));
        assert_eq!(probe_pointer("shift_click|220|310", size).unwrap().gesture, ProbeGesture::Click);
        for bad in ["click|960|2", "click|0|600", "click|-1|0", "move|NaN|1",
                    "move|1|inf", "move|2|3|4", "other|1|1", "shift|1|1"] {
            assert!(probe_pointer(bad, size).is_none());
        }
    }

    #[test]
    fn side_scroll_edge_uses_only_the_outer_three_logical_points() {
        let size = (1200, 800);
        for (x, left) in [(0., true), (2.99, true), (1197., false), (1199.9, false)] {
            assert!(side_scroll_edge((x, 440.), size, left));
            assert!(!side_scroll_edge((x, 440.), size, !left));
            assert!(!side_scroll_edge((x, 800.), size, left));
        }
        for x in [-1., 3., 215., 984., 1196.9, 1200.] {
            assert!(!side_scroll_edge((x, 440.), size, true));
            assert!(!side_scroll_edge((x, 440.), size, false));
        }
    }

    #[test]
    fn pointer_capture_belongs_to_the_press_surface_until_release() {
        use BattlefieldMotion::*;
        assert_eq!(battlefield_motion(true, false, false), Hover);
        assert_eq!(battlefield_motion(false, false, false), Ignore);
        for hovered in [false, true] {
            assert_eq!(battlefield_motion(hovered, true, true), Drag);
            assert_eq!(battlefield_motion(hovered, false, true), Ignore);
            assert_eq!(battlefield_motion(hovered, true, false), Recover);
        }
    }

    #[test]
    fn release_on_the_hud_is_distinct_from_leaving_the_game_window() {
        let size = gpui::size(px(960.), px(600.));
        let inside = |x, y| inside_game_window(gpui::point(px(x), px(y)), size);
        assert!(inside(0., 0.));
        assert!(inside(959.5, 599.5));
        assert!(!inside(960., 599.5));
        assert!(!inside(10., 600.));
        assert!(!inside(-0.1, 200.));
        assert!(!inside(800., -1.));
    }

    #[test]
    fn modern_scroll_preserves_logical_distance_and_wheel_zoom() {
        let mods = gpui::Modifiers::default();
        let trackpad = ScrollDelta::Pixels(gpui::point(px(1.5), px(-3.25)));
        let wheel = ScrollDelta::Lines(gpui::point(0., -1.));
        assert_eq!(modern_scroll(trackpad, mods), Some(Navigation::Pan(1.5, -3.25)));
        assert_eq!(modern_scroll(wheel, mods), None);
        let shift = gpui::Modifiers { shift: true, ..mods };
        assert_eq!(modern_scroll(wheel, shift), Some(Navigation::Pan(-32., 0.)));
        let horizontal = ScrollDelta::Pixels(gpui::point(px(5.), px(0.)));
        assert_eq!(modern_scroll(horizontal, shift), Some(Navigation::Pan(5., 0.)));
        for modifier in [
            gpui::Modifiers { platform: true, ..mods },
            gpui::Modifiers { control: true, ..mods },
        ] {
            let delta = ScrollDelta::Pixels(gpui::point(px(0.), px(20.)));
            assert_eq!(modern_scroll(delta, modifier), Some(Navigation::Zoom(-0.5)));
        }
    }

    #[test]
    fn modern_shortcuts_keep_control_group_zero_and_unmodified_keys() {
        let mods = gpui::Modifiers::default();
        let command = gpui::Modifiers { platform: true, ..mods };
        let control = gpui::Modifiers { control: true, ..mods };
        for key in ["-", "=", "0"] {
            assert_eq!(modern_shortcut(key, mods), None);
        }
        for digit in ["0", "1", "2", "3", "4"] {
            assert_eq!(modern_shortcut(digit, control), None);
        }
        assert_eq!(modern_shortcut("1", command), Some(Navigation::FrameForces));
        assert_eq!(modern_shortcut("2", command), Some(Navigation::FrameSelection));
        assert_eq!(modern_shortcut("3", command), Some(Navigation::PreviousView));
        assert_eq!(modern_shortcut("4", command), Some(Navigation::FollowUnit));
        assert_eq!(modern_shortcut("0", command), Some(Navigation::Reset));
        assert_eq!(modern_shortcut("+", command), Some(Navigation::Zoom(-1.)));
        assert_eq!(modern_shortcut("-", control), Some(Navigation::Zoom(1.)));
    }

    #[test]
    fn modern_middle_pan_preserves_alt_rotation_and_captures_only_its_button() {
        let mut hand = HandTool::default();
        let point = |x, y| gpui::point(px(x), px(y));
        assert!(hand.wants_pan(NativeButton::Middle, false));
        assert!(!hand.wants_pan(NativeButton::Middle, true));
        assert!(!hand.wants_pan(NativeButton::Left, false));
        assert!(!hand.wants_pan(NativeButton::Right, false));
        hand.begin_drag(NativeButton::Middle, point(10., 20.));
        hand.press();
        assert!(hand.owns(NativeButton::Middle));
        assert!(!hand.owns(NativeButton::Left));
        assert!(!hand.release_is_tap());
        assert_eq!(hand.drag_to(point(14., 18.5)), Some((4., -1.5)));
        hand.anchor = None;
        assert!(!hand.owns(NativeButton::Middle));
        assert_eq!(hand.drag_to(point(13., 25.)), None);
    }

    #[test]
    fn pinned_hand_keeps_drag_ownership_until_release_even_when_cancelled() {
        let mut hand = HandTool { pinned: true, ..Default::default() };
        assert!(hand.wants_pan(NativeButton::Left, false));
        assert!(!hand.wants_pan(NativeButton::Right, false));
        hand.begin_drag(NativeButton::Left, gpui::point(gpui::px(0.), gpui::px(0.)));
        assert!(hand.cancel());
        assert!(hand.owns(NativeButton::Left));
        assert!(!hand.wants_pan(NativeButton::Left, false));
        assert_eq!(hand.drag_to(gpui::point(gpui::px(8.), gpui::px(2.))), None);
    }

    #[test]
    fn modern_hand_tool_pairs_clicks_and_never_fires_space_after_drag() {
        let mut hand = HandTool::default();
        let point = |x, y| gpui::point(px(x), px(y));
        assert_eq!(hand.drag_to(point(0., 0.)), None);
        hand.press();
        assert!(hand.release_is_tap());
        assert!(!hand.release_is_tap());
        hand.press();
        hand.begin_drag(NativeButton::Left, point(40., 80.));
        assert_eq!(hand.drag_to(point(41.5, 79.)), Some((1.5, -1.)));
        assert!(!hand.release_is_tap());
        assert_eq!(hand.drag_to(point(42., 79.)), Some((0.5, 0.)));
        hand.anchor = None;
        hand.press();
        hand.begin_drag(NativeButton::Left, point(0., 0.));
        hand.anchor = None;
        assert!(!hand.release_is_tap());
        hand.press();
        assert!(hand.release_is_tap());
    }

    #[test]
    fn shifted_control_groups_keep_the_same_slot_when_shift_is_released_first() {
        for (slot, symbol) in ")!@#$%^&*(".chars().enumerate() {
            let key = |key: String| {
                map_gpui_keystroke(&gpui::Keystroke {
                    key,
                    ..Default::default()
                })
                .unwrap()
            };
            let down = key(symbol.to_string());
            let up = key(slot.to_string());
            assert_eq!(down, up);
            assert_eq!(
                CnCGameEngine::control_group_from_physical_number_row(&down.0),
                Some(slot as u8)
            );
        }
    }
}
