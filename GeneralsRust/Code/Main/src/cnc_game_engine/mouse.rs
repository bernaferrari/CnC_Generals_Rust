#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::input::MouseInputOrigin;
use super::selection_hud::{
    OS_DOUBLE_CLICK_SLOP_PX, is_os_style_double_click, os_double_click_time_ms,
};
use super::*;

#[cfg(feature = "game_client")]
mod cinematic_input;
#[cfg(feature = "game_client")]
pub(super) use cinematic_input::CinematicInputLoan;

/// C++ `LookAtXlat.cpp:241-254` short middle-click home-orientation thresholds.
const LOOKAT_MMB_CLICK_DURATION_FRAMES: u32 = 5;
const LOOKAT_MMB_CLICK_PIXEL_OFFSET: f32 = 5.0;
/// C++ `LookAtXlat.cpp:298` `const Real FACTOR = 0.01f`.
const LOOKAT_MMB_YAW_FACTOR: f32 = 0.01;
/// C++ `View.cpp` / `W3DView` default pitch when GameData CameraPitch is ~0.
#[cfg(test)]
pub(super) const LOOKAT_DEFAULT_PITCH_DEG: f32 = 37.5;
/// C++ `LookAtXlat.cpp:45` `edgeScrollSize`.
pub(super) const EDGE_SCROLL_SIZE: f32 = 3.0;
/// C++ `View.cpp:78-79` / `W3DView::setZoom` clamp.
pub(super) const W3D_MIN_ZOOM: f32 = 0.2;
pub(super) const W3D_MAX_ZOOM: f32 = 1.3;
/// C++ `PATHFIND_CELL_SIZE_F`.
pub(super) const PATHFIND_CELL_SIZE_F: f32 = 10.0;
/// C++ `W3DView::scrollBy` `SCROLL_RESOLUTION`.
const SCROLL_RESOLUTION: f32 = 250.0;

/// C++ CameraShakerSystem axis caps (radians).
#[cfg(test)]
pub(super) const SHAKE_AXIS_PITCH: f32 = 7.5 * std::f32::consts::PI / 180.0;
#[cfg(test)]
pub(super) const SHAKE_AXIS_YAW: f32 = 15.0 * std::f32::consts::PI / 180.0;
#[cfg(test)]
pub(super) const SHAKE_AXIS_ROLL: f32 = 5.0 * std::f32::consts::PI / 180.0;
/// C++ `camerashakesystem.cpp` MIN/MAX omega (radians/s). 12.5-15Hz.
#[cfg(test)]
pub(super) const SHAKE_MIN_OMEGA: f32 = 12.5 * std::f32::consts::TAU;
#[cfg(test)]
pub(super) const SHAKE_MAX_OMEGA: f32 = 15.0 * std::f32::consts::TAU;

/// C++ `Mouse.cpp` `m_dragTolerance` default / leftover `selection_xlat.rs` `DRAG_TOLERANCE`.
const MODERN_ZOOM_LIMIT: f32 = 2.5;
const DRAG_TOLERANCE_PX: f32 = 5.0;

/// C++ `PlaceEventTranslator.cpp:307` Euclidean screen px (not 1wu world).
const PLACEMENT_DRAG_THRESHOLD_DIST: f32 = 5.0;

/// C++ `View.h` `ViewLocation`: pos + angle + pitch + zoom.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct CameraViewLocation {
    pos: Vec3,
    yaw: f32,
    pitch: f32,
    zoom: f32,
}

/// C++ `LookAtXlat.h` `ScrollType`: one active pan source at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
enum LookAtScrollType {
    #[default]
    None,
    Rmb,
    Key,
    ScreenEdge,
}

impl LookAtScrollType {
    fn is_scrolling(self) -> bool {
        !matches!(self, Self::None)
    }

    fn blocks_key_start(self) -> bool {
        matches!(self, Self::Rmb | Self::ScreenEdge)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum ScriptedCameraPlayerCancel {
    #[default]
    None,
    /// C++ setAngle/setPitch/setZoom/setHeightAboveGround.
    Set,
    /// C++ lookAt.
    LookAt,
}

impl ScriptedCameraPlayerCancel {
    fn raise(self, next: Self) -> Self {
        match (self, next) {
            (Self::Set, _) | (_, Self::Set) => Self::Set,
            (Self::LookAt, _) | (_, Self::LookAt) => Self::LookAt,
            _ => Self::None,
        }
    }
}

/// Input translator and view requests owned by one driving engine. Building a
/// second engine never publishes or resets this state.
#[derive(Default)]
pub(super) struct LookAtHostModes {
    // Navigation history is local to the current match, never part of saves.
    previous_view: Option<(CameraViewLocation, f32)>,
    view_history: ViewHistory,
    // An in-progress gesture, never a replay or save command.
    pub(super) formation_drag: Option<super::modern_orders::FormationDrag>,
    // A grab follows the elevation at the press, even across cliffs.
    grab_plane: f32,
    prev_cursor: Option<&'static str>,
    mouse_locked: bool,
    mmb_original_anchor: Option<(f32, f32)>,
    mmb_press_frame: u32,
    views: [Option<CameraViewLocation>; 8],
    /// C++ `m_scrollType` — exclusive RMB / key / screen-edge.
    scroll_type: LookAtScrollType,
    /// C++ `LookAtTranslator::m_lastMouseMoveFrame`.
    last_mouse_move_frame: u32,
    last_mouse_pixel: (f32, f32),
    /// Player setAngle/setZoom/lookAt this frame; residual must not re-apply.
    scripted_camera_player_cancel: ScriptedCameraPlayerCancel,
    /// C++ `MSG_RAW_MOUSE_WHEEL` fallthrough `stopScrolling` — KEY/EDGE stay
    /// down until the next RAW_KEY / RAW_MOUSE_POSITION.
    wheel_stopped_scroll: bool,
    /// Live OS cursor hidden because it sits under cinematic letterbox bars.
    letterbox_os_cursor_hidden: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct LookAtContinuation {
    prev_cursor: Option<String>,
    mouse_locked: bool,
    mmb_original_anchor: Option<(f32, f32)>,
    mmb_press_frame: u32,
    views: [Option<CameraViewLocation>; 8],
    scroll_type: LookAtScrollType,
    last_mouse_move_frame: u32,
    last_mouse_pixel: (f32, f32),
    camera_follow_lock_broken: bool,
    scripted_camera_player_cancel: ScriptedCameraPlayerCancel,
    wheel_stopped_scroll: bool,
    letterbox_os_cursor_hidden: bool,
}

impl LookAtHostModes {
    pub(super) fn capture_continuation(&self) -> LookAtContinuation {
        LookAtContinuation {
            prev_cursor: self.prev_cursor.map(str::to_owned),
            mouse_locked: self.mouse_locked,
            mmb_original_anchor: self.mmb_original_anchor,
            mmb_press_frame: self.mmb_press_frame,
            views: self.views,
            scroll_type: self.scroll_type,
            last_mouse_move_frame: self.last_mouse_move_frame,
            last_mouse_pixel: self.last_mouse_pixel,
            // Historical slot only; canonical lock identity is SessionView-owned.
            camera_follow_lock_broken: false,
            scripted_camera_player_cancel: self.scripted_camera_player_cancel,
            wheel_stopped_scroll: self.wheel_stopped_scroll,
            letterbox_os_cursor_hidden: self.letterbox_os_cursor_hidden,
        }
    }
    pub(super) fn admit_continuation(&mut self, state: LookAtContinuation) {
        self.prev_cursor = state
            .prev_cursor
            .as_deref()
            .and_then(super::camera_continuation::cursor_name);
        self.mouse_locked = state.mouse_locked;
        self.mmb_original_anchor = state.mmb_original_anchor;
        self.mmb_press_frame = state.mmb_press_frame;
        self.previous_view = None;
        self.view_history = Default::default();
        self.formation_drag = None;
        self.views = state.views;
        self.scroll_type = state.scroll_type;
        self.last_mouse_move_frame = state.last_mouse_move_frame;
        self.last_mouse_pixel = state.last_mouse_pixel;
        self.scripted_camera_player_cancel = state.scripted_camera_player_cancel;
        self.wheel_stopped_scroll = state.wheel_stopped_scroll;
        self.letterbox_os_cursor_hidden = state.letterbox_os_cursor_hidden;
    }
}
impl LookAtContinuation {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self
            .prev_cursor
            .as_deref()
            .is_some_and(|name| super::camera_continuation::cursor_name(name).is_none())
            || !self.last_mouse_pixel.0.is_finite()
            || !self.last_mouse_pixel.1.is_finite()
            || self
                .mmb_original_anchor
                .is_some_and(|(x, y)| !x.is_finite() || !y.is_finite())
            || self.views.iter().flatten().any(|view| {
                !view.pos.is_finite()
                    || !view.yaw.is_finite()
                    || !view.pitch.is_finite()
                    || !view.zoom.is_finite()
                    || view.zoom <= 0.0
            })
        {
            return Err("invalid LookAt continuation".into());
        }
        Ok(())
    }
}

#[cfg(test)]
pub fn height_after_zoom_steps(
    current_hag: f32,
    steps: f32,
    min_h: f32,
    max_h: f32,
    zoom_limited: bool,
) -> f32 {
    let next = current_hag + steps * 10.0;
    if zoom_limited {
        next.clamp(min_h, max_h)
    } else {
        next
    }
}

/// C++ `W3DView::setDefaultView`: `m_maxHeightAboveGround = GlobalData.max * scale`,
/// floored to `m_minHeightAboveGround`. Wheel / settle use that View max.
#[cfg(test)]
pub fn live_view_height_clamp(min_h: f32, max_h: f32, script_max_height_scale: f32) -> (f32, f32) {
    let scale = if script_max_height_scale.is_finite() {
        script_max_height_scale.max(0.0)
    } else {
        1.0
    };
    (min_h, (max_h * scale).max(min_h))
}

impl LookAtHostModes {
    pub(super) fn note_scripted_camera_player_cancel(&mut self, next: ScriptedCameraPlayerCancel) {
        self.scripted_camera_player_cancel = self.scripted_camera_player_cancel.raise(next);
    }

    pub(super) fn take_scripted_camera_player_cancel(&mut self) -> ScriptedCameraPlayerCancel {
        std::mem::take(&mut self.scripted_camera_player_cancel)
    }

    pub(super) fn look_at_host_mouse_locked(&self) -> bool {
        self.mouse_locked
    }

    pub(super) fn look_at_host_is_scrolling(&self) -> bool {
        self.scroll_type.is_scrolling()
    }

    // Classic RMB integrates the anchor offset each tick. A modern terrain
    // drag has already applied the delta when the pointer event was delivered.
    pub(super) fn scroll_needs_tick(&self, direct_pan: bool) -> bool {
        match self.scroll_type {
            LookAtScrollType::None => false,
            LookAtScrollType::Rmb => !direct_pan,
            LookAtScrollType::Key | LookAtScrollType::ScreenEdge => true,
        }
    }

    fn lookat_note_mouse_moved(&mut self, frame: u32, pixel: (f32, f32)) {
        if self.last_mouse_pixel != pixel {
            self.last_mouse_move_frame = frame;
            self.last_mouse_pixel = pixel;
            // C++ RAW_MOUSE_POSITION can restart SCREENEDGE after a wheel abort.
            self.wheel_stopped_scroll = false;
        }
    }

    /// C++ LookAtXlat.cpp:199,214,226,239,335 — stamp even without pixel movement.
    fn lookat_stamp_mouse_activity(&mut self, frame: u32) {
        self.last_mouse_move_frame = frame;
    }

    /// C++ RAW_KEY can restart KEY scroll after a wheel stopScrolling.
    pub(super) fn lookat_note_raw_key_activity(&mut self) {
        self.wheel_stopped_scroll = false;
    }

    fn lookat_has_mouse_moved_recently(&mut self, frame: u32) -> bool {
        // C++ LookAtXlat.cpp:119-120 persists this reset for a restarted match.
        if self.last_mouse_move_frame > frame {
            self.last_mouse_move_frame = 0;
        }
        self.last_mouse_move_frame
            .wrapping_add(game_engine::common::game_common::LOGICFRAMES_PER_SECOND)
            >= frame
    }

    /// Preserve resetModes' narrow lifetime: bookmarks, height goal, activity
    /// and pending player cancellation survive; only translator modes stop.
    fn reset_modes(&mut self) {
        self.formation_drag = None;
        self.mmb_original_anchor = None;
        self.mmb_press_frame = 0;
        self.scroll_type = LookAtScrollType::None;
    }
}

/// Shared source resetModes state admission for world reset and cinematic input.
fn reset_look_at_translator_fields(
    modes: &mut LookAtHostModes,
    rotating: &mut bool,
    rotate_anchor: &mut Option<(f32, f32)>,
    scrolling: &mut bool,
    scroll_anchor: &mut Option<(f32, f32)>,
) {
    modes.reset_modes();
    modes.mouse_locked = false;
    *rotating = false;
    *rotate_anchor = None;
    *scrolling = false;
    *scroll_anchor = None;
}

fn clamp_w3d_zoom(zoom: f32) -> f32 {
    zoom.clamp(W3D_MIN_ZOOM, W3D_MAX_ZOOM)
}

/// C++ `W3DView::scrollBy` (W3DView.cpp:1779-1823): unproject the view's
/// bottom-right device corner and the same corner offset by the scroll —
/// `end = start + delta * 250`, vertical pre-multiplied by view aspect —
/// through the live camera and move the view position by the ground-plane
/// world delta.
fn lookat_scroll_world_delta(
    screen_scroll: Vec2,
    view_matrix: Mat4,
    projection_matrix: Mat4,
    viewport: (f32, f32),
) -> Vec3 {
    if screen_scroll.length_squared() <= f32::EPSILON {
        return Vec3::ZERO;
    }
    let (width, height) = viewport;
    if width <= 1.0 || height <= 1.0 {
        return Vec3::ZERO;
    }
    let camera_world = view_matrix.inverse();
    // The projection x/y scale rows are 1/tan(half-FOV); inverting them
    // recovers the view-plane extents the live matrix actually renders with.
    let tan_half_horizontal = 1.0 / projection_matrix.x_axis.x;
    let tan_half_vertical = 1.0 / projection_matrix.y_axis.y;
    if !camera_world.is_finite()
        || !tan_half_horizontal.is_finite()
        || !tan_half_vertical.is_finite()
    {
        return Vec3::ZERO;
    }
    // C++ `CameraClass::Device_To_World_Space` (camera.cpp:626-631) maps a
    // device point onto the view plane at view depth 1 (camera.cpp:588-611).
    // The mapping is linear over device pixels: no clamping, the scroll end
    // intentionally extrapolates past the screen.
    let view_plane_point = |pixel: Vec2| {
        let ndc_x = pixel.x / width * 2.0 - 1.0;
        let ndc_y = 1.0 - pixel.y / height * 2.0;
        camera_world
            * glam::Vec4::new(
                ndc_x * tan_half_horizontal,
                ndc_y * tan_half_vertical,
                -1.0,
                1.0,
            )
    };
    // C++ `View::getWidth()/getHeight()` returns Int, so the aspect division is
    // integer-truncated before being widened to Real (1 at 1920x1080), not the
    // fractional display ratio.
    let aspect = (width as i32 / height as i32) as f32;
    let world = view_plane_point(Vec2::new(
        width + screen_scroll.x * SCROLL_RESOLUTION,
        height + screen_scroll.y * SCROLL_RESOLUTION * aspect,
    )) - view_plane_point(Vec2::new(width, height));
    // C++ applies only the world X/Y components to the view position.
    Vec3::new(world.x, 0.0, world.z)
}

/// Full-display adapter for the shared C++ integer constraint-pick operation.
#[cfg(test)]
pub(super) fn w3d_camera_constraint_offset(
    view: Mat4,
    projection: Mat4,
    viewport: (f32, f32),
    ground_y: f32,
) -> f32 {
    // Full-rectangle compatibility adapter. Native constraints supply the
    // actual SessionCamera rectangle, including its integer origin.
    let (width, height) = viewport;
    if !width.is_finite()
        || !height.is_finite()
        || width < 1.
        || height < 1.
        || width >= i32::MAX as f32
        || height >= i32::MAX as f32
    {
        return 0.;
    }
    crate::presentation_frame::camera::viewport::TacticalViewport::for_display(
        width as u32,
        height as u32,
    )
    .map_or(0., |viewport| {
        viewport.constraint_inset(view, projection, ground_y)
    })
}

fn normalize_signed_angle(mut angle: f32) -> f32 {
    while angle > std::f32::consts::PI {
        angle -= std::f32::consts::TAU;
    }
    while angle < -std::f32::consts::PI {
        angle += std::f32::consts::TAU;
    }
    angle
}

/// C++ `LookAtXlat.cpp:174-175`: arrow keys cannot start while box-selecting
/// or while a non-key scroll (RMB / screen-edge) is already active.
fn lookat_keyboard_scroll_blocked(is_selecting: bool, non_key_scrolling: bool) -> bool {
    is_selecting || non_key_scrolling
}

/// C++ `LookAtXlat.cpp` exclusive `m_scrollType` start/stop.
/// Key messages are processed before mouse-move, so idle+keys+edge starts Key.
fn lookat_resolve_scroll_type(
    wheel_stopped_scroll: bool,
    current: LookAtScrollType,
    input_enabled: bool,
    is_selecting: bool,
    is_rmb_scrolling: bool,
    key_dirs: bool,
    at_screen_edge: bool,
) -> LookAtScrollType {
    if !input_enabled {
        return LookAtScrollType::None;
    }
    // RMB is started on button-down (`start_rmb_lookat_scroll`), not here.
    if is_rmb_scrolling {
        return LookAtScrollType::Rmb;
    }
    if wheel_stopped_scroll {
        return LookAtScrollType::None;
    }
    let current = if current == LookAtScrollType::Rmb {
        LookAtScrollType::None
    } else {
        current
    };
    if !lookat_keyboard_scroll_blocked(is_selecting, current.blocks_key_start()) {
        if key_dirs && current == LookAtScrollType::None {
            return LookAtScrollType::Key;
        }
        if current == LookAtScrollType::Key {
            return if key_dirs {
                LookAtScrollType::Key
            } else {
                LookAtScrollType::None
            };
        }
    } else if current == LookAtScrollType::Key {
        // Frame tick still applies KEY while selecting; stop when arrows lift.
        return if key_dirs {
            LookAtScrollType::Key
        } else {
            LookAtScrollType::None
        };
    }
    // C++ :286-291: edge starts only when `!m_isScrolling`.
    if current == LookAtScrollType::None && at_screen_edge {
        LookAtScrollType::ScreenEdge
    } else if current == LookAtScrollType::ScreenEdge {
        if at_screen_edge {
            LookAtScrollType::ScreenEdge
        } else {
            LookAtScrollType::None
        }
    } else {
        current
    }
}

/// C++ LookAtXlat245–250 abs-tests X only, but PIXEL_OFFSET is unsigned:
/// signed dy converts to unsigned, so every negative pixel displacement moves.
/// Delivered cursor differences were formed from integer pixels before this helper.
/// Duration is a wrapping unsigned difference of receiving GameClient frames.
fn lookat_mmb_is_short_click(dx: f32, dy: f32, frames: u32) -> bool {
    dx.abs() <= LOOKAT_MMB_CLICK_PIXEL_OFFSET
        && (0.0..=LOOKAT_MMB_CLICK_PIXEL_OFFSET).contains(&dy)
        && frames < LOOKAT_MMB_CLICK_DURATION_FRAMES
}

/// C++ `InGameUI.cpp:1836` applies `m_keyboardCameraRotateSpeed` once per
/// logic frame. Host `update_camera` is dt-scaled, so convert the same way
/// key-scroll converts `SCROLL_AMT`.
fn lookat_keyboard_rotate_delta(speed: f32, dt: f32, logic_fps: f32) -> f32 {
    let logic_fps = logic_fps.max(1.0);
    let scroll_dt = dt.max(0.0).min(2.0 / logic_fps);
    speed * scroll_dt * logic_fps
}

#[cfg(test)]
pub(crate) fn lookat_view_slot(key: NamedKey) -> Option<usize> {
    match key {
        NamedKey::F1 => Some(0),
        NamedKey::F2 => Some(1),
        NamedKey::F3 => Some(2),
        NamedKey::F4 => Some(3),
        NamedKey::F5 => Some(4),
        NamedKey::F6 => Some(5),
        NamedKey::F7 => Some(6),
        NamedKey::F8 => Some(7),
        _ => None,
    }
}

fn should_emit_host_replay_camera(
    state: GameState,
    mode: crate::game_logic::GameMode,
    save_camera: bool,
    recorder_playback: bool,
) -> bool {
    if !matches!(state, GameState::InGame) {
        return false;
    }
    if !save_camera {
        return false;
    }
    if recorder_playback {
        return false;
    }
    // C++ LookAtXlat.cpp:459 — single-player or skirmish only.
    matches!(
        mode,
        crate::game_logic::GameMode::SinglePlayer | crate::game_logic::GameMode::Skirmish
    )
}

impl CnCGameEngine {
    fn receiving_replay_camera_for_player(&self, player_index: i32) -> bool {
        // Recorder lifecycle remains a distinct capability, not
        // equivalent to the receiving GameMode enum at start/stop boundaries.
        self.game_logic
            .timing.replay_pending
            .recorder_owned()
            .is_playback()
            && self.control.ui_manager.replay_camera_preferences().1
            && self.receiving_observer_look_at_player() == Some(player_index)
    }
}

/// `template` is the receiving GameClient's `GUI:BookmarkXSet` text.
fn lookat_bookmark_message(template: &str, slot_one_based: usize) -> String {
    if template.contains("%d") {
        return template.replacen("%d", &slot_one_based.to_string(), 1);
    }
    if template.contains("%s") {
        return template.replacen("%s", &slot_one_based.to_string(), 1);
    }
    if !template.is_empty() && !template.starts_with("MISSING:") {
        return format!("{template} {slot_one_based}");
    }
    format!("GUI:BookmarkXSet {slot_one_based}")
}

/// C++ `Mouse.ini` `DragTolerance`. Leftover / documented default is 5px
/// (`selection_xlat.rs` `DRAG_TOLERANCE`). Zero INI residual uses that default.
fn host_mouse_drag_tolerance_px() -> f32 {
    game_engine::common::ini::get_mouse_settings()
        .map(|s| s.drag_tolerance)
        .filter(|&v| v > 0)
        .unwrap_or(5) as f32
}

/// C++ `SelectionXlat.cpp:399-400`: area select only when `|dx|` or `|dy|`
/// exceeds `TheMouse->m_dragTolerance`.
fn host_screen_drag_is_click(dx: f32, dy: f32) -> bool {
    let tol = host_mouse_drag_tolerance_px();
    dx.abs() <= tol && dy.abs() <= tol
}

/// C++ `Mouse.ini` `DragToleranceMS`. Leftover default is 250ms.
fn host_mouse_drag_tolerance_ms() -> u128 {
    game_engine::common::ini::get_mouse_settings()
        .map(|s| s.drag_tolerance_ms)
        .filter(|&v| v > 0)
        .unwrap_or(250) as u128
}

/// C++ `Mouse.ini` `DragTolerance3D`. Leftover default is 5 world units.
fn host_mouse_drag_tolerance_3d() -> f32 {
    game_engine::common::ini::get_mouse_settings()
        .map(|s| s.drag_tolerance_3d)
        .filter(|&v| v > 0)
        .unwrap_or(5) as f32
}

/// C++ `SelectionXlat.cpp:982-1000` RMB click vs look-at/scroll.
fn host_rmb_release_is_click(dx: f32, dy: f32, elapsed_ms: u128, camera_delta_len: f32) -> bool {
    host_screen_drag_is_click(dx, dy)
        && elapsed_ms <= host_mouse_drag_tolerance_ms()
        && camera_delta_len <= host_mouse_drag_tolerance_3d()
}

/// Physical input metadata held only across the synchronous context-command
/// execution boundary. `issued_at` is part of the command's own immutable
/// fingerprint, so an unrelated queued/AI Gather event cannot be mistaken for
/// this physical input edge.
pub(super) struct PhysicalGatherAttempt {
    command_id: u32,
    issued_at: SystemTime,
    player_id: u32,
    target_id: ObjectId,
}

impl PhysicalGatherAttempt {
    fn from_context_click_command(
        command: &crate::command_system::GameCommand,
        origin: MouseInputOrigin,
        physical_context_gesture: bool,
    ) -> Option<Self> {
        if !matches!(origin, MouseInputOrigin::Physical) || !physical_context_gesture {
            return None;
        }
        let crate::command_system::CommandType::Gather { target_id } = &command.command_type else {
            return None;
        };
        Some(Self {
            command_id: command.command_id,
            issued_at: command.timestamp,
            player_id: command.player_id,
            target_id: *target_id,
        })
    }

    fn matches(&self, event: &crate::game_logic::AcceptedGatherCommand) -> bool {
        self.command_id == event.command_id
            && self.issued_at == event.issued_at
            && self.player_id == event.player_id
            && self.target_id == event.target_id
    }
}

/// C++ `SelectionInfo::contextCommandForNewSelection` only lets the
/// prefer-selection modifier bypass a classic LMB context route for a locally
/// selectable target. Terrain and non-local targets still reach CommandXlat.
#[inline]
fn classic_left_context_action_allowed(
    has_selection: bool,
    shift_down: bool,
    target_is_locally_selectable: bool,
) -> bool {
    has_selection && (!shift_down || !target_is_locally_selectable)
}

fn is_point_click_drag(dx: f32, dy: f32) -> bool {
    // C++ SelectionXlat.cpp:399-400 / Mouse::isClick — per-axis, not Euclidean.
    host_screen_drag_is_click(dx, dy)
}

fn placement_screen_drag_exceeds_threshold(dx: f32, dy: f32) -> bool {
    (dx * dx + dy * dy).sqrt() >= PLACEMENT_DRAG_THRESHOLD_DIST
}

/// C++ `MetaEvent.cpp:601-608`: the release region is built from two integer
/// client pixels. A click below tolerance collapses to its upper-left corner.
#[cfg(test)]
fn left_release_region(down: (f32, f32), up: (f32, f32)) -> (Vec2, Vec2) {
    left_release_with_threshold(down, up, host_mouse_drag_tolerance_px())
}

fn left_release_with_threshold(down: (f32,f32), up: (f32,f32), tolerance: f32) -> (Vec2,Vec2) {
    let down = Vec2::new(down.0, down.1).trunc();
    let up = Vec2::new(up.0, up.1).trunc();
    let lo = down.min(up);
    let mut hi = down.max(up);
    let delta = hi - lo;
    if delta.x < tolerance && delta.y < tolerance {
        hi = lo;
    }
    (lo, hi)
}

/// C++ `SelectionXlat.cpp:399-418` latches area selection on a raw cursor
/// update and keeps it active until release, even when the cursor returns.
#[cfg(test)]
fn track_area_selection_motion(
    release: LeftMouseReleaseBehavior,
    anchor: (f32, f32),
    cursor: (f32, f32),
) -> LeftMouseReleaseBehavior {
    track_area_with_threshold(release, anchor, cursor, host_mouse_drag_tolerance_px())
}

fn track_area_with_threshold(release: LeftMouseReleaseBehavior, anchor: (f32,f32), cursor: (f32,f32), tolerance:f32) -> LeftMouseReleaseBehavior {
    let dx = cursor.0.trunc() - anchor.0.trunc();
    let dy = cursor.1.trunc() - anchor.1.trunc();
    if dx.abs().max(dy.abs()) <= tolerance {
        return release;
    }
    match release {
        LeftMouseReleaseBehavior::Selection => LeftMouseReleaseBehavior::SelectionDragHint,
        LeftMouseReleaseBehavior::ContextCommand => {
            LeftMouseReleaseBehavior::ContextCommandDragHint
        }
        _ => release,
    }
}

/// C++ `SelectionXlat.cpp:930-937`: alternate-mouse blank LMB-up deselects.
/// Classic empty LMB never clears (`SelectionXlat.cpp:575-597` empty region `break`).
fn alternate_mouse_blank_click_deselects(
    use_alternate_mouse: bool,
    shift_down: bool,
    ctrl_down: bool,
    alt_down: bool,
) -> bool {
    use_alternate_mouse && !shift_down && !ctrl_down && !alt_down
}

/// C++ `SelectionXlat.cpp:617-626`: force a new group when the current
/// selection already has any enemy / civilian / ally / mine-building.
fn box_selection_must_replace(
    current_has_enemy: bool,
    current_has_civilian: bool,
    current_has_ally: bool,
    current_has_local_structure: bool,
) -> bool {
    current_has_enemy || current_has_civilian || current_has_ally || current_has_local_structure
}

/// C++ `SelectionInfo.cpp:203-205`: infantry + exactly one garrisonable
/// is a context enter for both point and drag. Alternate mouse never
/// context-selects (`:174-176`); enemy/civ/ally current groups also refuse.
fn infantry_garrison_context_takes_region(
    alternate_mouse: bool,
    current_has_enemy_civilian_or_ally: bool,
    current_has_local_infantry: bool,
    garrisonable_in_region: usize,
) -> bool {
    !alternate_mouse
        && !current_has_enemy_civilian_or_ally
        && current_has_local_infantry
        && garrisonable_in_region == 1
}

fn union_object_ids(
    mut base: Vec<ObjectId>,
    extra: impl IntoIterator<Item = ObjectId>,
) -> Vec<ObjectId> {
    for id in extra {
        if !base.contains(&id) {
            base.push(id);
        }
    }
    base
}

/// C++ `SelectionInfo.cpp:85-111` current-list counts used by box replace/garrison.
fn current_selection_box_counts(
    frame: &crate::presentation_frame::PresentationFrame,
    selected: &[ObjectId],
) -> (bool, bool, bool, bool, bool) {
    use crate::game_logic::{KindOf, Team};
    let mut has_enemy = false;
    let mut has_civilian = false;
    let mut has_ally = false;
    let mut has_local_structure = false;
    let mut has_local_infantry = false;
    for id in selected {
        let Some(object) = frame.objects.by_id(*id) else {
            continue;
        };
        if frame.is_owned_by_local(object) {
            if object.is_structure
                || crate::presentation_frame::PresentationFrame::object_has_kind(
                    object,
                    KindOf::Structure,
                )
            {
                has_local_structure = true;
            }
            if crate::presentation_frame::PresentationFrame::object_has_kind(
                object,
                KindOf::Infantry,
            ) {
                has_local_infantry = true;
            }
        } else if frame.is_enemy_of_local(object) {
            has_enemy = true;
        } else if object.team == Team::Neutral {
            has_civilian = true;
        } else if frame.is_allied_with_local(object) {
            has_ally = true;
        }
    }
    (
        has_enemy,
        has_civilian,
        has_ally,
        has_local_structure,
        has_local_infantry,
    )
}

// C++ `W3DView::deviceToWorld` equivalent for the active Main camera.  Input
// must be projected through the same view/projection pair used by WGPU rather
// than treating the window as a linear minimap.
const PICK_RAY_EPSILON: f32 = 1.0e-5;
const PICK_TERRAIN_STEPS: usize = 96;
const PICK_TERRAIN_BISECTION_STEPS: usize = 12;

pub(super) fn unproject_mouse_ray(
    view_matrix: Mat4,
    projection_matrix: Mat4,
    mouse_position: (f32, f32),
    viewport_width: f32,
    viewport_height: f32,
) -> Option<(Vec3, Vec3)> {
    unproject_ray_with_inverse(
        (projection_matrix * view_matrix).inverse(),
        mouse_position,
        viewport_width,
        viewport_height,
    )
}

fn unproject_ray_with_inverse(
    inverse: Mat4,
    mouse_position: (f32, f32),
    viewport_width: f32,
    viewport_height: f32,
) -> Option<(Vec3, Vec3)> {
    let width = viewport_width.max(1.0);
    let height = viewport_height.max(1.0);
    // C++ W3DView::getPickRay passes the raw pixel through
    // PixelScreenToW3DLogicalScreen, including pixels beyond the view edge.
    // Clamping here made captured drags and see-through UI pick along the
    // tactical border rather than along the cursor's actual ray.
    let ndc_x = mouse_position.0 / width * 2.0 - 1.0;
    let ndc_y = 1.0 - mouse_position.1 / height * 2.0;
    if !inverse.is_finite() {
        return None;
    }

    // Main's WGPU projection uses depth [0, 1], matching the selection-overlay
    // unprojection path.  Retain the signed perspective divide; using abs(w)
    // can mirror a point behind the camera into the playable world.
    let near_homogeneous = inverse * glam::Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
    let far_homogeneous = inverse * glam::Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
    if near_homogeneous.w.abs() <= PICK_RAY_EPSILON || far_homogeneous.w.abs() <= PICK_RAY_EPSILON {
        return None;
    }
    let near = near_homogeneous.truncate() / near_homogeneous.w;
    let far = far_homogeneous.truncate() / far_homogeneous.w;
    (near.is_finite() && far.is_finite() && (far - near).length_squared() > PICK_RAY_EPSILON)
        .then_some((near, far))
}

/// Parameter interval in which a finite ray segment lies over the playable XZ
/// rectangle.  This prevents a terrain edge from being sampled for arbitrary
/// off-map screen rays.
fn ray_interval_in_world_xz(
    near: Vec3,
    far: Vec3,
    world_min: Vec3,
    world_max: Vec3,
) -> Option<(f32, f32)> {
    let direction = far - near;
    let mut enter = 0.0_f32;
    let mut exit = 1.0_f32;
    for (origin, delta, min, max) in [
        (near.x, direction.x, world_min.x, world_max.x),
        (near.z, direction.z, world_min.z, world_max.z),
    ] {
        if delta.abs() <= PICK_RAY_EPSILON {
            if origin < min || origin > max {
                return None;
            }
            continue;
        }
        let a = (min - origin) / delta;
        let b = (max - origin) / delta;
        enter = enter.max(a.min(b));
        exit = exit.min(a.max(b));
        if enter > exit {
            return None;
        }
    }
    (exit >= 0.0 && enter <= 1.0).then_some((enter.clamp(0.0, 1.0), exit.clamp(0.0, 1.0)))
}

fn frozen_terrain_height(
    world_env: Option<&crate::presentation_frame::PresentationWorldEnv>,
    point: Vec3,
) -> f32 {
    world_env
        .and_then(|env| {
            env.sample_gameplay_terrain_height(point.x, point.z)
                .or_else(|| env.sample_height(point.x, point.z))
        })
        .unwrap_or(0.0)
}

/// Intersect the active camera ray with the frozen gameplay terrain.  The
/// height surface is sampled only from the presentation frame, preserving the
/// one-frame input/render boundary and avoiding a second mutable GameLogic read.
fn raycast_frozen_terrain(
    near: Vec3,
    far: Vec3,
    world_min: Vec3,
    world_max: Vec3,
    world_env: Option<&crate::presentation_frame::PresentationWorldEnv>,
) -> Option<Vec3> {
    let (start_t, end_t) = ray_interval_in_world_xz(near, far, world_min, world_max)?;
    let mut previous_t = start_t;
    let direction = far - near;
    let surface_delta = |t: f32| {
        let point = near + direction * t;
        point.y - frozen_terrain_height(world_env, point)
    };
    let mut previous_delta = surface_delta(previous_t);
    if !previous_delta.is_finite() {
        return None;
    }

    // A normal RTS camera starts above terrain.  March the bounded ray to find
    // the first downward surface crossing, then refine it.  This works for the
    // full frozen heightmap and degrades safely to its coarse snapshot/plane.
    for step in 1..=PICK_TERRAIN_STEPS {
        let t = start_t + (end_t - start_t) * step as f32 / PICK_TERRAIN_STEPS as f32;
        let delta = surface_delta(t);
        if !delta.is_finite() {
            return None;
        }
        if previous_delta >= 0.0 && delta <= 0.0 {
            let mut low = previous_t;
            let mut high = t;
            for _ in 0..PICK_TERRAIN_BISECTION_STEPS {
                let middle = (low + high) * 0.5;
                if surface_delta(middle) >= 0.0 {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            let point = near + direction * ((low + high) * 0.5);
            let ground = frozen_terrain_height(world_env, point);
            return ground
                .is_finite()
                .then_some(Vec3::new(point.x, ground, point.z));
        }
        previous_t = t;
        previous_delta = delta;
    }
    None
}

/// Camera-ray fallback when no frozen terrain snapshot exists yet (boot/load),
/// or an unusually shallow ray leaves the map before it reaches the terrain.
/// It is still camera-relative, never the old whole-map screen interpolation.
fn raycast_ground_plane_clamped(
    near: Vec3,
    far: Vec3,
    world_min: Vec3,
    world_max: Vec3,
    world_env: Option<&crate::presentation_frame::PresentationWorldEnv>,
) -> Option<Vec3> {
    let direction = far - near;
    if direction.y.abs() <= PICK_RAY_EPSILON {
        return None;
    }
    let t = -near.y / direction.y;
    if !t.is_finite() || t < 0.0 {
        return None;
    }
    let point = near + direction * t;
    let x = point.x.clamp(world_min.x, world_max.x);
    let z = point.z.clamp(world_min.z, world_max.z);
    let ground = frozen_terrain_height(world_env, Vec3::new(x, 0.0, z));
    ground.is_finite().then_some(Vec3::new(x, ground, z))
}

/// Strict `<` center-2D distance (SpawnBehavior.cpp:282-301): the first
/// candidate in roster order wins a tie.
fn presentation_nearest_2d<'a>(
    candidates: impl Iterator<Item = &'a crate::presentation_frame::RenderableObject>,
    pos: Vec3,
) -> Option<&'a crate::presentation_frame::RenderableObject> {
    candidates.reduce(|best, candidate| {
        let bd = (best.position.x - pos.x).powi(2) + (best.position.z - pos.z).powi(2);
        let cd =
            (candidate.position.x - pos.x).powi(2) + (candidate.position.z - pos.z).powi(2);
        if cd < bd {
            candidate
        } else {
            best
        }
    })
}

/// Closest admitted SpawnBehavior child — the interface's own roster in
/// order, never a producer-attributed object.
fn presentation_closest_spawn<'a>(
    frame: &'a crate::presentation_frame::PresentationFrame,
    children: &[ObjectId],
    pos: Vec3,
) -> Option<&'a crate::presentation_frame::RenderableObject> {
    presentation_nearest_2d(
        children.iter().filter_map(|id| {
            frame
                .objects
                .iter()
                .find(|o| o.id == *id && !o.destroyed)
        }),
        pos,
    )
}

fn presentation_closest_rider<'a>(
    frame: &'a crate::presentation_frame::PresentationFrame,
    attacker: &crate::presentation_frame::RenderableObject,
    pos: Vec3,
) -> Option<&'a crate::presentation_frame::RenderableObject> {
    presentation_nearest_2d(
        frame.objects.iter().filter(|o| {
            !o.destroyed
                && (o.occupants.contained_by == Some(attacker.id)
                    || attacker.occupants.garrisoned_units.iter().any(|id| *id == o.id))
        }),
        pos,
    )
}

fn presentation_weapon_reaches(
    attacker: &crate::presentation_frame::RenderableObject,
    pos: Vec3,
) -> bool {
    if !attacker.weapon.present {
        return false;
    }
    if attacker.weapon.range <= 0.0 {
        return true;
    }
    let dx = attacker.position.x - pos.x;
    let dz = attacker.position.z - pos.z;
    (dx * dx + dz * dz).sqrt() <= attacker.weapon.range
}

/// C++ `canObjectForceAttack` (CommandXlat.cpp:152-244) on the presentation freeze.
fn presentation_object_can_force_attack(
    frame: &crate::presentation_frame::PresentationFrame,
    attacker: &crate::presentation_frame::RenderableObject,
    victim: Option<ObjectId>,
    pos: Vec3,
) -> bool {
    use crate::game_logic::KindOf;
    use crate::presentation_frame::PresentationFrame;

    let spawns_are_weapons =
        PresentationFrame::object_has_kind(attacker, KindOf::SpawnsAreTheWeapons);
    if let Some(victim_id) = victim {
        let Some(target) = frame.objects.iter().find(|o| o.id == victim_id) else {
            return false;
        };
        if target.destroyed || target.construction.sold {
            return false;
        }
        let target_pos = target.position;
        let mut possible = attacker.weapon.present;
        if spawns_are_weapons {
            if !possible {
                // CommandXlat asks SpawnBehavior for the closest slave; only
                // admitted roster members count.
                if let Some(slave) = attacker
                    .occupants.spawn_children
                    .as_deref()
                    .and_then(|children| presentation_closest_spawn(frame, children, target_pos))
                {
                    possible = slave.weapon.present;
                }
            } else if let Some(rider) = presentation_closest_rider(frame, attacker, target_pos)
                && rider.weapon.present
            {
                return true;
            }
        }
        return possible;
    }

    let mut test = attacker;
    if PresentationFrame::object_has_kind(attacker, KindOf::Immobile) || spawns_are_weapons {
        // An admitted roster answers for the interface even when empty; only a
        // missing SpawnBehavior falls back to a contained rider.
        if let Some(children) = attacker.occupants.spawn_children.as_deref() {
            if let Some(slave) = presentation_closest_spawn(frame, children, pos) {
                test = slave;
            }
        } else if !presentation_weapon_reaches(attacker, pos)
            && let Some(rider) = presentation_closest_rider(frame, attacker, pos)
        {
            test = rider;
        }
    }
    presentation_weapon_reaches(test, pos)
}

mod camera;
#[cfg(feature = "game_client")]
mod hover_tooltip;
mod selection_input;
mod ui_dispatch;
mod world_pick;

#[cfg(test)]
mod camera_pick_tests;

// Source aggregate for source-honesty tests after this module's structural split.

#[cfg(test)]
#[path = "mouse/look_at_modes_tests.rs"]
mod look_at_modes_tests;

impl CnCGameEngine {
    /// Reapply derived OS state directly to this receiving window. Do not replay
    /// a scroll transition or publish another world's UI/View singleton.
    pub(super) fn reconcile_camera_cursor_after_restore(&mut self) {
        // Modal/shell policy belongs to the receiving UI. Invalidate only the
        // presentation cache so its next world-cursor observation can reapply.
        if self.shell.shell_menu_active || self.pause.quit_menu_host_active || self.pause.popup_host_pause_owned {
            self.pointer.last_context_cursor = None;
            self.camera.look_at_modes.letterbox_os_cursor_hidden = false;
            return;
        }
        self.application.window
            .set_cursor_visible(!self.camera.look_at_modes.letterbox_os_cursor_hidden);
        let icon = if self.camera.look_at_modes.mouse_locked {
            winit::window::CursorIcon::AllScroll
        } else {
            self.pointer.last_context_cursor
                .and_then(super::camera_continuation::cursor_presentation)
                .map(|(_, icon)| icon)
                .unwrap_or(winit::window::CursorIcon::Default)
        };
        self.application.window.set_cursor(icon);
    }
}

#[cfg(test)]
#[path = "mouse/look_at_continuation_tests.rs"]
mod look_at_continuation_tests;

#[cfg(test)]
#[path = "mouse/camera_input_admission_tests.rs"]
mod camera_input_admission_tests;

#[path = "mouse/camera_input_delivery.rs"]
mod camera_input_delivery;
pub(super) use camera_input_delivery::CameraInputLoan;

type SavedView = (CameraViewLocation, f32);

#[derive(Default)]
struct ViewHistory {
    back: Vec<SavedView>,
    forward: Vec<SavedView>,
}

impl ViewHistory {
    fn push(stack: &mut Vec<SavedView>, view: SavedView) {
        if stack.last() == Some(&view) {
            return;
        }
        if stack.len() >= 32 {
            stack.remove(0);
        }
        stack.push(view);
    }

    fn record(&mut self, view: SavedView) {
        Self::push(&mut self.back, view);
        self.forward.clear();
    }

    fn visit(&mut self, current: SavedView, forward: bool) -> Option<SavedView> {
        let (from, to) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        while let Some(next) = from.pop() {
            if next != current {
                Self::push(to, current);
                return Some(next);
            }
        }
        None
    }
}

#[test]
fn modern_view_history_tracks_branches_and_bounds() {
    let view = |n: f32| {
        (
            CameraViewLocation {
                pos: glam::Vec3::X * n,
                yaw: 0.,
                pitch: 0.,
                zoom: 1.,
            },
            n,
        )
    };
    let mut history = ViewHistory::default();
    for n in 0..40 {
        history.record(view(n as f32));
    }
    assert_eq!(history.back.len(), 32);
    assert_eq!(history.visit(view(40.), false), Some(view(39.)));
    assert_eq!(history.visit(view(39.), false), Some(view(38.)));
    assert_eq!(history.visit(view(38.), true), Some(view(39.)));
    history.record(view(39.));
    assert_eq!(history.visit(view(42.), true), None);
}
