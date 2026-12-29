// Component defaults used when constructing the owning type.

impl Default for UiSelection {
    fn default() -> Self {
        Self {
            selection_box: SelectionBox::new(),
            selection_state: SelectionState::new(MAX_SELECTION_COUNT),
            presentation_selected: Vec::new(),
            presentation_unit_catalog: Vec::new(),
            presentation_local_team_name: String::new(),
            idle_workers: Vec::new(),
            // Selection tracking
            frame_selection_changed: 0,
            displayed_max_warning: false,
        }
    }
}

impl Default for UiPointer {
    fn default() -> Self {
        Self {
            mouse_mode: MouseMode::Default,
            current_cursor: MouseCursor::Arrow,
            mouse_mode_cursor: MouseCursor::Arrow,
            is_scrolling: false,
            is_selecting: false,
            scroll_amount_x: 0.0,
            scroll_amount_y: 0.0,
            moused_over_drawable_id: 0,
            hints: Vec::new(),
            next_hint_index: 0,
            // Scroll anchors (C++ constructor: InGameUI.cpp:1022-1023)
            draw_rmb_scroll_anchor: false,
            move_rmb_scroll_anchor: false,
            look_at_mouse_moved_recently: true,
        }
    }
}

impl Default for NamedTimerDisplay {
    fn default() -> Self {
        Self {
            named_timers: Vec::new(),
            last_flash_frame: 0,
            used_flash_color: true,
            show_named_timers: true,
            position: (0.05, 0.7),
            flash_duration: 1.0,
            flash_color: 0xFF00_FFFF,
            normal_font: "Arial".to_string(),
            normal_point_size: 10,
            normal_bold: false,
            normal_color: 0xFFFF_FF00,
            ready_font: "Arial".to_string(),
            ready_point_size: 10,
            ready_bold: false,
            ready_color: 0xFFFF_00FF,
        }
    }
}

impl Default for UiMessages {
    fn default() -> Self {
        Self {
            // Message display defaults (C++ constructor: InGameUI.cpp:899-906)
            color1: 0xFFFFFFFF,
            // GameMakeColor(255,255,255,255)
            color2: 0xFFB4B4B4,
            // GameMakeColor(180,180,180,255)
            position: (10, 10),
            font_name: "Arial".to_string(),
            point_size: 10,
            bold: false,
            delay_ms: 5000,
            messages_enabled: true,
            // C++: m_messagesOn = TRUE
            messages: Vec::new(),
            // Popup message defaults (C++ constructor: InGameUI.cpp:925)
            popup_message_color: 0xFFFFFFFF,
        }
    }
}

impl Default for MilitaryCaptionStyle {
    fn default() -> Self {
        Self {
            // Military caption defaults (C++ constructor: InGameUI.cpp:908-924)
            color: (200, 200, 30, 255),
            position: (10, 380),
            title_font: "Courier".to_string(),
            title_point_size: 12,
            title_bold: true,
            font: "Courier".to_string(),
            point_size: 12,
            bold: false,
            randomize_typing: false,
            speed: 1,
            current_military_subtitle: None,
        }
    }
}

impl Default for FloatingTextDisplay {
    fn default() -> Self {
        Self {
            floating_texts: Vec::new(),
            // Floating text INI defaults (C++ constructor: InGameUI.cpp:1013-1015)
            timeout_frames: DEFAULT_FLOATING_TEXT_TIMEOUT,
            move_up_speed: 1.0,
            vanish_rate: 0.1,
        }
    }
}

impl Default for SuperweaponDisplay {
    fn default() -> Self {
        Self {
            timers: Vec::new(),
            // Superweapon countdown defaults (C++ constructor: InGameUI.cpp:980-992)
            countdown_position: (0.7, 0.7),
            flash_duration: 1.0,
            flash_color: 0xFFFFFFFF,
            normal_font: "Arial".to_string(),
            normal_point_size: 10,
            normal_bold: false,
            ready_font: "Arial".to_string(),
            ready_point_size: 10,
            ready_bold: false,
            last_flash_frame: 0,
            used_flash_color: true,
            // C++: m_superweaponHiddenByScript = FALSE (InGameUI.cpp:993)
            hidden_by_script: false,
        }
    }
}

impl Default for DrawableCaptionStyle {
    fn default() -> Self {
        Self {
            // Drawable caption defaults (C++ constructor: InGameUI.cpp:1017-1020)
            font: "Arial".to_string(),
            point_size: 10,
            bold: false,
            color: 0xFFFFFFFF,
        }
    }
}

impl Default for OrderModes {
    fn default() -> Self {
        Self {
            // Combat modes (C++ constructor: InGameUI.cpp)
            waypoint_mode: false,
            force_attack_mode: false,
            force_move_to_mode: false,
            attack_move_to_mode: false,
            prefer_selection_mode: false,
            double_click_attack_move_guard_timer: 0,
        }
    }
}

impl Default for UiCameraControls {
    fn default() -> Self {
        Self {
            // Camera control (C++ constructor: InGameUI.cpp)
            rotating_left: false,
            rotating_right: false,
            zooming_in: false,
            zooming_out: false,
            tracking_drawable: false,
        }
    }
}
