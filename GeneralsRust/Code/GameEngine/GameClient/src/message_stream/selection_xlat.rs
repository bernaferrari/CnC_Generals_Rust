//! Selection Translator - Port of C++ SelectionXlat system
//!
//! This module handles:
//! - Mouse click → object selection logic (single and box selection)
//! - Drag selection implementation
//! - Keyboard shortcuts for control groups (0-9)
//! - Selection filtering (CanSelectDrawable logic from C++)
//! - Double-click for selecting all of same type

use std::collections::{HashMap, HashSet};

use log::{debug, warn};

use crate::ClientInstant as Instant;
use crate::input::KeyModifiers;

use super::game_message::*;
use super::message_stream::{GameMessageDisposition, GameMessageTranslator};

mod collect;
mod control_groups;
mod pointer;
mod selectable;

pub use self::selectable::{
    KINDOF_AIRCRAFT, KINDOF_ALWAYS_SELECTABLE, KINDOF_FORCEATTACKABLE, KINDOF_INFANTRY,
    KINDOF_SELECTABLE, KINDOF_STRUCTURE, KINDOF_VEHICLE, OBJECT_STATUS_MASKED,
    OBJECT_STATUS_UNSELECTABLE, SelectableDrawable, SelectionState,
};

/// Drag tolerance in pixels before starting area selection
/// Matches C++ Mouse.cpp m_dragTolerance
pub const DRAG_TOLERANCE: i32 = 5;

/// Drag tolerance in 3D units
/// Matches C++ Mouse.cpp m_dragTolerance3D
pub const DRAG_TOLERANCE_3D: f32 = 5.0;

/// World-space selection radius for click picking
const PICK_RADIUS_WORLD: f32 = 12.0;

/// Drag tolerance in milliseconds
/// Matches C++ Mouse.cpp m_dragToleranceMS
pub const DRAG_TOLERANCE_MS: u64 = 250;

/// Double-click time window (milliseconds) for mouse double-click selection
/// Matches C++ Mouse.cpp m_dragToleranceMS-adjacent click window
pub const DOUBLE_CLICK_TIME_MS: u64 = 500;

/// C++ SelectionXlat.cpp: `now - m_lastGroupSelTime < 20` logic frames
const CONTROL_GROUP_DOUBLE_TAP_FRAMES: u32 = 20;

/// Click tracking for double-click detection
/// Matches C++ SelectionXlat.cpp click tracking
#[derive(Debug, Clone)]
struct ClickInfo {
    position: ICoord2D,
    timestamp: Instant,
    button: MouseButton,
}

/// Mouse button enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Selection count by template (for selection feedback)
/// Matches C++ SelectionXlat.cpp SelectCountMap
type SelectCountMap = HashMap<String, usize>;

/// Selection Translator - Port of C++ SelectionTranslator
/// Original: GeneralsMD/Code/GameEngine/Include/GameClient/SelectionXlat.h:17-58
pub struct SelectionTranslator {
    // Mouse state tracking
    // Matches C++ SelectionXlat.h:24-25
    left_mouse_button_is_down: bool,
    drag_selecting: bool,

    // Group selection tracking
    // Matches C++ SelectionXlat.h:26-27
    last_group_sel_time: u32,
    last_group_sel_group: i32,

    // Feedback anchor points
    // Matches C++ SelectionXlat.h:28-29
    select_feedback_anchor: ICoord2D,
    deselect_feedback_anchor: ICoord2D,

    // Click detection
    // Matches C++ SelectionXlat.h:31
    right_button_down_time_ms: u32,
    last_click_info: Option<ClickInfo>,

    // Camera position for right-click detection
    // Matches C++ SelectionXlat.h:35
    deselect_down_camera_position: Coord3D,

    // Selection warning state
    // Matches C++ SelectionXlat.h:30
    displayed_max_warning: bool,

    // Selection count map
    // Matches C++ SelectionXlat.h:33
    select_count_map: SelectCountMap,

    // Control groups (0-9)
    // Matches C++ player squad hotkey system
    control_groups: [Vec<ObjectID>; 10],

    // Current selection
    current_selection: HashSet<ObjectID>,

    // Drawable registry (would be provided by game client in real implementation)
    drawable_registry: HashMap<DrawableID, SelectableDrawable>,
}

impl SelectionTranslator {
    pub fn new() -> Self {
        Self {
            left_mouse_button_is_down: false,
            drag_selecting: false,
            last_group_sel_time: 0,
            last_group_sel_group: -1,
            select_feedback_anchor: ICoord2D::default(),
            deselect_feedback_anchor: ICoord2D::default(),
            right_button_down_time_ms: 0,
            last_click_info: None,
            deselect_down_camera_position: Coord3D::default(),
            displayed_max_warning: false,
            select_count_map: HashMap::new(),
            control_groups: Default::default(),
            current_selection: HashSet::new(),
            drawable_registry: HashMap::new(),
        }
    }

    /// Register a drawable for selection
    pub fn register_drawable(&mut self, drawable: SelectableDrawable) {
        self.drawable_registry.insert(drawable.id, drawable);
    }

    fn max_select_count(ui: &mut crate::message_stream::ReceivingUi<'_>) -> i32 {
        ui.get_max_select_count()
    }

    fn exact_selection_port(
        ui: &crate::message_stream::ReceivingUi<'_>,
    ) -> Option<gamelogic::helpers::ClientSelectionPort> {
        crate::gui::ingame_ui::InGameUI::selection_port(ui)
    }

    fn selection_limit_reached(&self, ui: &mut crate::message_stream::ReceivingUi<'_>) -> bool {
        let max = Self::max_select_count(ui);
        max > 0 && self.current_selection.len() >= max as usize
    }

    fn warn_selection_limit_once(&mut self, ui: &mut crate::message_stream::ReceivingUi<'_>) {
        if self.displayed_max_warning {
            return;
        }
        let max = Self::max_select_count(ui);
        warn!("Maximum selection count ({}) reached", max);
        self.displayed_max_warning = true;
    }

    /// Deselect all drawables
    /// Port of C++ deselectAll() from SelectionXlat.cpp:205-210
    fn deselect_all(&mut self) {
        debug!("Deselecting all units");
        self.current_selection.clear();
        self.select_count_map.clear();
        self.displayed_max_warning = false;
    }

    /// Select a single drawable without sound
    /// Port of C++ selectSingleDrawableWithoutSound() from SelectionXlat.cpp:217-235
    fn select_single_drawable_without_sound(
        &mut self,
        drawable_id: DrawableID,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> bool {
        // Deselect everything else
        self.deselect_all();

        // Select the drawable
        if let Some(drawable) = self
            .collect_drawables(ui)
            .into_iter()
            .find(|drawable| drawable.id == drawable_id)
        {
            if drawable.can_select(false, window_query, ui) {
                self.current_selection.insert(drawable.object_id);
                debug!("Selected single drawable: {}", drawable_id);
                return true;
            }
        }

        false
    }

    /// Public accessors for control bar integration
    /// Matches C++ SelectionXlat.h:48-51
    pub fn set_drag_selecting(&mut self, drag_select: bool) {
        self.drag_selecting = drag_select;
    }

    pub fn set_left_mouse_button(&mut self, state: bool) {
        self.left_mouse_button_is_down = state;
    }

    pub fn is_hand_of_god_selection_mode(&self) -> bool {
        // Debug mode for instantly killing units by clicking
        // Matches C++ SelectionXlat.h:54-55
        false
    }
}

impl Default for SelectionTranslator {
    fn default() -> Self {
        Self::new()
    }
}

impl SelectionTranslator {
    pub fn translate_with_window_query(
        &mut self,
        msg: &GameMessage,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> GameMessageDisposition {
        let is_mouse_click_message = matches!(
            msg.get_type(),
            GameMessageType::MouseLeftClick(..) | GameMessageType::MouseLeftDoubleClick(..)
        );

        let new_messages = match msg.get_type() {
            // Mouse position tracking
            GameMessageType::RawMousePosition(pos) => {
                self.handle_mouse_position(pos.clone(), ui);
                Vec::new()
            }

            // Left mouse button
            GameMessageType::RawMouseLeftButtonDown(pos, modifiers, _time) => {
                let modifiers = KeyModifiers::from_bits_truncate((*modifiers & 0xFF) as u8);
                let _ = modifiers;
                self.handle_left_button_down(pos.clone());
                Vec::new()
            }

            GameMessageType::RawMouseLeftButtonUp(pos, modifiers, _time) => {
                let modifiers = KeyModifiers::from_bits_truncate((*modifiers & 0xFF) as u8);
                self.handle_left_button_up(pos.clone(), modifiers, ui)
            }

            GameMessageType::MouseLeftClick(region, modifiers) => {
                let modifiers = KeyModifiers::from_bits_truncate((*modifiers & 0xFF) as u8);
                self.handle_mouse_left_click(region.clone(), modifiers, window_query, ui)
            }

            GameMessageType::MouseLeftDoubleClick(region, modifiers) => {
                let modifiers = KeyModifiers::from_bits_truncate((*modifiers & 0xFF) as u8);
                let pos = ICoord2D {
                    x: region.x,
                    y: region.y,
                };
                self.handle_double_click(pos, modifiers, window_query, ui)
            }

            // Right mouse button
            GameMessageType::RawMouseRightButtonDown(pos, _modifiers, time) => {
                self.handle_right_button_down(pos.clone(), *time, self.current_camera_position());
                return GameMessageDisposition::KeepMessage;
            }

            GameMessageType::RawMouseRightButtonUp(pos, _modifiers, time) => {
                let pending_before = ui.get_pending_command().is_some();
                let new_messages = self.handle_right_button_up(
                    pos.clone(),
                    *time,
                    self.current_camera_position(),
                    ui,
                );
                for new_msg in new_messages {
                    ui.emit(GameMessage::new(new_msg));
                }

                // Match C++ SelectionXlat behavior: consume raw right-up only when it cancels
                // GUI command mode; otherwise keep it so CommandXlat can evaluate click context.
                if pending_before && ui.get_pending_command().is_none() {
                    return GameMessageDisposition::DestroyMessage;
                }
                return GameMessageDisposition::KeepMessage;
            }

            // Control group creation (Ctrl+0-9)
            GameMessageType::MetaCreateTeam(group) => self.handle_create_control_group(*group, ui),

            // Control group selection (0-9)
            GameMessageType::MetaSelectTeam(group) => self.handle_select_control_group(*group, ui),

            // Control group add (Shift+0-9)
            GameMessageType::MetaAddTeam(group) => self.handle_add_control_group(*group, ui),

            GameMessageType::MetaViewTeam(group) => {
                self.handle_view_control_group(*group, ui);
                return GameMessageDisposition::DestroyMessage;
            }

            // Match C++ SelectionXlat MSG_META_OPTIONS behavior:
            // stop left-button selection feedback state, then let CommandXlat process options.
            GameMessageType::MetaOptions => {
                self.left_mouse_button_is_down = false;
                self.drag_selecting = false;
                ui.set_selecting(false);
                return GameMessageDisposition::KeepMessage;
            }

            // Pass through other messages
            _ => {
                return GameMessageDisposition::KeepMessage;
            }
        };

        // Dispatch translated messages into the message stream.
        // C++ SelectionXlat keeps raw mouse position/left-button messages and only consumes
        // specific meta/selection flow messages.
        let keep_raw_mouse_message = matches!(
            msg.get_type(),
            GameMessageType::RawMousePosition(_)
                | GameMessageType::RawMouseLeftButtonDown(..)
                | GameMessageType::RawMouseLeftButtonUp(..)
        );
        let should_keep_message = keep_raw_mouse_message
            || (is_mouse_click_message && new_messages.is_empty() && !ui.is_quit_menu_visible());

        for new_msg in new_messages {
            ui.emit(GameMessage::new(new_msg));
        }

        if should_keep_message {
            return GameMessageDisposition::KeepMessage;
        }

        // Raw input messages are destroyed after processing
        GameMessageDisposition::DestroyMessage
    }
}

#[cfg(test)]
mod tests;

impl GameMessageTranslator for SelectionTranslator {
    fn control_group_for_object(&self, object_id: u32) -> Option<Option<u8>> {
        Some(self.control_groups.iter().position(|members| members.contains(&object_id)).map(|index| index as u8))
    }

    fn requires_receiving_window_context(&self) -> bool {
        true
    }
    fn translate_game_message(&mut self, msg: &GameMessage) -> GameMessageDisposition {
        log::error!(
            "GUI translator requires translate_game_message_with_context; message left untranslated"
        );
        GameMessageDisposition::KeepMessage
    }
    fn translate_game_message_with_context(
        &mut self,
        msg: &GameMessage,
        client: game_engine::common::message_stream::TranslatorClientObservation,
        dispatch: &mut game_engine::common::message_stream::WindowInputDispatchFn<'_>,
        emitted: &mut Vec<GameMessage>,
        pick_view: Option<&game_engine::common::message_stream::TranslatorPickObjectView>,
        client_ui: &mut dyn std::any::Any,
        drawable_owner: Option<&mut dyn std::any::Any>,
    ) -> GameMessageDisposition {
        let ui = &mut crate::message_stream::ReceivingUi::new_with_owner(
            client_ui,
            drawable_owner,
            pick_view,
            client.logic_frame,
            client.frame,
        )
        .with_emitter(emitted);

        self.translate_with_window_query(
            msg,
            &mut |x, y, ui| match ui.dispatch(
                dispatch,
                game_engine::common::message_stream::WindowInputDispatch::OpaqueWindowAtScreen {
                    x,
                    y,
                },
            ) {
                Some(
                    game_engine::common::message_stream::WindowInputDispatchResult::OpaqueWindow(
                        blocked,
                    ),
                ) => blocked,
                _ => panic!("receiving input driver did not supply its opaque-window query"),
            },
            ui,
        )
    }
}
