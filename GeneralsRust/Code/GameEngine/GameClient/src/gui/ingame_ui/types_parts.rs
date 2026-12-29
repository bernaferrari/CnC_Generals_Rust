pub struct UiSelection {
    /// Selection box state
    selection_box: SelectionBox,
    /// Selection state
    selection_state: SelectionState,
    /// Wave 964: presentation selection residual (host empty dual-world path).
    presentation_selected: Vec<PresentationSelectedUnitResidual>,
    /// Wave 966: full presentation unit catalog residual (host select-similar).
    presentation_unit_catalog: Vec<PresentationUnitCatalogEntry>,
    /// Wave 968: local player team residual for host ownership queries.
    presentation_local_team_name: String,
    pub idle_workers: Vec<IdleWorkerData>,
    // ── Selection tracking (C++ InGameUI.h:707) ────────────────────────
    /// C++: m_frameSelectionChanged (InGameUI.h:707) — Frame when the selection last changed
    frame_selection_changed: u32,
    /// C++: m_displayedMaxWarning
    displayed_max_warning: bool,
}

struct PlacementTools {
    /// Current placement preview (if any)
    placement_preview: Option<PlacementPreview>,
    /// C++ m_placeIcon[] 3D placement ghosts.
    place_icons: Vec<PlaceIconGhost>,
    pending_place_icon_template: Option<String>,
    pending_place_icon_source: u32,
    radius_cursor: RadiusCursorState,
    radius_cursor_templates: Vec<crate::radius_decal::RadiusDecalTemplate>,
    cur_radius_decal: crate::radius_decal::RadiusDecal,
    guard_hint_stashed_position: Coord3D,
}

pub struct UiClock {
    /// Accumulated UI time (seconds)
    ui_time: f32,
    /// Last update time
    last_update: Instant,
    pub current_frame: u32,
    last_ui_logic_frame: u32,
}

pub struct FloatingTextDisplay {
    pub floating_texts: Vec<FloatingTextData>,
    // ── Floating text INI values (C++: m_floatingTextTimeOut, etc.) ──
    timeout_frames: u32,
    move_up_speed: f32,
    vanish_rate: f32,
}

struct SuperweaponDisplay {
    timers: Vec<SuperweaponTimerData>,
    // ── Superweapon countdown (C++: m_superweaponPosition, etc.) ──
    countdown_position: (f32, f32),
    flash_duration: f32,
    flash_color: u32,
    normal_font: String,
    normal_point_size: i32,
    normal_bold: bool,
    ready_font: String,
    ready_point_size: i32,
    ready_bold: bool,
    last_flash_frame: u32,
    used_flash_color: bool,
    // ── Superweapon script visibility (C++: m_superweaponHiddenByScript, InGameUI.h:680) ──
    /// C++: m_superweaponHiddenByScript — when true, superweapon timers are hidden globally
    hidden_by_script: bool,
}

struct UiPointer {
    /// C++: m_mouseMode (InGameUI.h:770)
    mouse_mode: MouseMode,
    /// C++: TheMouse->m_currentCursor, stored here for parity. C++: m_mouseModeCursor (InGameUI.h:771)
    current_cursor: MouseCursor,
    /// C++: m_mouseModeCursor (InGameUI.h:771) — cursor to restore after GUI command completes
    mouse_mode_cursor: MouseCursor,
    /// C++: m_isScrolling (InGameUI.h:768)
    is_scrolling: bool,
    /// C++: m_isSelecting (InGameUI.h:769)
    is_selecting: bool,
    /// C++: m_scrollAmt (InGameUI.h:773)
    scroll_amount_x: f32,
    scroll_amount_y: f32,
    /// C++: m_mousedOverDrawableID (InGameUI.h:772)
    moused_over_drawable_id: u32,
    /// C++: m_moveHint[MAX_MOVE_HINTS] + m_nextMoveHint (InGameUI.h:694-695)
    hints: Vec<HintData>,
    next_hint_index: usize,
    // ── Scroll anchors (C++: m_drawRMBScrollAnchor, m_moveRMBScrollAnchor) ──
    draw_rmb_scroll_anchor: bool,
    move_rmb_scroll_anchor: bool,
    /// C++: TheLookAtTranslator->hasMouseMovedRecently().
    look_at_mouse_moved_recently: bool,
}

struct NamedTimerDisplay {
    named_timers: Vec<NamedTimerData>,
    last_flash_frame: i32,
    used_flash_color: bool,
    show_named_timers: bool,
    position: (f32, f32),
    flash_duration: f32,
    flash_color: u32,
    normal_font: String,
    normal_point_size: i32,
    normal_bold: bool,
    normal_color: u32,
    ready_font: String,
    ready_point_size: i32,
    ready_bold: bool,
    ready_color: u32,
}

#[derive(Default)]
struct UiWindows {
    gui_command: Option<String>,
    quit_menu_visible: bool,
    window_layouts: HashMap<String, bool>,
    tooltips_disabled_until: u32,
}

struct UiMessages {
    // ── Message display (C++: m_messageColor1/2, m_messagePosition, etc.) ──
    color1: u32,
    color2: u32,
    position: (i32, i32),
    font_name: String,
    point_size: i32,
    bold: bool,
    delay_ms: i32,
    messages_enabled: bool,
    messages: Vec<MessageText>,
    // ── Popup messages (C++: m_popupMessageColor) ──
    popup_message_color: u32,
}

struct MilitaryCaptionStyle {
    // ── Military subtitle (C++: m_militaryCaption*, m_militarySubtitle) ──
    color: (u8, u8, u8, u8),
    position: (i32, i32),
    title_font: String,
    title_point_size: i32,
    title_bold: bool,
    font: String,
    point_size: i32,
    bold: bool,
    randomize_typing: bool,
    speed: i32,
    current_military_subtitle: Option<MilitarySubtitle>,
}

struct DrawableCaptionStyle {
    // ── Drawable caption (C++: m_drawableCaption*) ──
    font: String,
    point_size: i32,
    bold: bool,
    color: u32,
}

struct OrderModes {
    // ── Combat modes (C++ InGameUI.h:812-816) ──────────────────────────
    /// C++: m_waypointMode (InGameUI.h:812) — are we in waypoint plotting mode?
    waypoint_mode: bool,
    /// C++: m_forceAttackMode (InGameUI.h:813) — are we in force attack mode? (CTRL key)
    force_attack_mode: bool,
    /// C++: m_forceMoveToMode (InGameUI.h:814) — are we in force move mode?
    force_move_to_mode: bool,
    /// C++: m_attackMoveToMode (InGameUI.h:815) — are we in attack move mode?
    attack_move_to_mode: bool,
    /// C++: m_preferSelection (InGameUI.h:816) — shift key has been depressed
    prefer_selection_mode: bool,
    /// C++: m_duringDoubleClickAttackMoveGuardHintTimer (InGameUI.h)
    /// When > 0, command hints are suppressed. Decremented each logic frame.
    double_click_attack_move_guard_timer: u32,
}

struct UiCameraControls {
    // ── Camera control state (C++ InGameUI.h:818-822) ──────────────────
    /// C++: m_cameraRotatingLeft (InGameUI.h:818) — KP4
    rotating_left: bool,
    /// C++: m_cameraRotatingRight (InGameUI.h:819) — KP6
    rotating_right: bool,
    /// C++: m_cameraZoomingIn (InGameUI.h:820) — KP8
    zooming_in: bool,
    /// C++: m_cameraZoomingOut (InGameUI.h:822) — KP2
    zooming_out: bool,
    /// C++: m_cameraTrackingDrawable (InGameUI.h:821)
    tracking_drawable: bool,
}
