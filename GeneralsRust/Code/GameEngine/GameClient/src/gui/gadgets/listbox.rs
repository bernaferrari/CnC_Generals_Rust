//! ListBox UI Gadget
//!
//! Scrollable list control with single or multi-selection support.


use super::{
    Gadget, GadgetId, GadgetMessage, GadgetState, GadgetTheme, GadgetValue, InputEvent, KeyCode,
    KeyModifiers, MouseButton, Rect, os_double_click_time_ms,
};
use crate::ClientInstant as Instant;
use crate::gui::Color;

mod input;
mod items;
mod layout;
mod render;
#[cfg(test)]
mod tests;

/// List box item
#[derive(Debug, Clone)]
pub struct ListBoxItem {
    pub id: i32,
    pub text: String,
    pub enabled: bool,
    pub text_color: Option<Color>,
    pub data: Option<ListBoxItemData>,
    pub column_data: Vec<ListBoxItemData>,
    pub column_colors: Vec<Option<Color>>,
    pub column_user_data: Vec<Option<ListBoxItemData>>,
    /// C++ `listData[i].height` from DisplayString wrap.
    pub row_height: u32,
}

impl ListBoxItem {
    pub fn new(id: i32, text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            id,
            text: if text.is_empty() {
                " ".to_string()
            } else {
                text
            },
            enabled: true,
            text_color: None,
            data: None,
            column_data: Vec::new(),
            column_colors: Vec::new(),
            column_user_data: Vec::new(),
            row_height: 18,
        }
    }

    pub fn with_color(mut self, color: Color) -> Self {
        self.text_color = Some(color);
        self
    }
}

/// Optional data stored per list box item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListBoxItemData {
    Integer(i32),
    Text(String),
    Image {
        name: String,
        width: u32,
        height: u32,
        text: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListBoxRightClick {
    pub index: i32,
    pub mouse_x: i32,
    pub mouse_y: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListBoxTextAndColor {
    pub text: String,
    pub color: Color,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListBoxSelection {
    Single(i32),
    Multiple(Vec<i32>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListBoxAddEntry {
    pub row: i32,
    pub column: i32,
    pub overwrite: bool,
    pub data: ListBoxItemData,
    pub color: Option<Color>,
}

/// Draw command emitted by [`ListBox`] for the UI renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListBoxRenderCommand {
    Background {
        rect: Rect,
        color: super::Color,
        border_color: super::Color,
        border_width: u32,
    },
    Selection {
        rect: Rect,
        row: usize,
        color: super::Color,
    },
    TextCell {
        rect: Rect,
        row: usize,
        column: usize,
        text: String,
        color: Color,
        selected: bool,
        hovered: bool,
        enabled: bool,
    },
    ImageCell {
        rect: Rect,
        row: usize,
        column: usize,
        image_name: String,
        image_width: u32,
        image_height: u32,
        color: Color,
        selected: bool,
        hovered: bool,
        enabled: bool,
    },
    FocusOutline {
        rect: Rect,
        color: super::Color,
    },
}

/// Selection mode for list boxes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    Single,
    Multiple,
}

/// List box selection callback
pub type ListBoxCallback = Box<dyn Fn(i32) + Send + Sync>;

/// List box gadget
pub struct ListBox {
    id: GadgetId,
    bounds: Rect,
    content_width: u32,
    state: GadgetState,
    enabled: bool,
    visible: bool,
    focused: bool,
    items: Vec<ListBoxItem>,
    selection_mode: SelectionMode,
    selected_indices: Vec<usize>,
    last_selected: Option<usize>,
    hovered_index: Option<usize>,
    scroll_offset: usize,
    item_height: u32,
    double_click_ms: u64,
    last_click: Option<(Instant, usize)>,
    last_double_click_index: Option<usize>,
    callback: Option<ListBoxCallback>,
    tooltip: Option<String>,
    max_length: usize,
    auto_purge: bool,
    auto_scroll: bool,
    audio_feedback: bool,
    /// GUI sound requested by the last input, played by the window layer.
    pending_gui_sound: Option<&'static str>,
    scroll_if_at_end: bool,
    force_select: bool,
    up_button: bool,
    down_button: bool,
    columns: u32,
    column_width_percentages: Vec<u32>,
    last_right_click: Option<ListBoxRightClick>,
    content_top_inset: u32,
    selection_out_cache: Vec<i32>,
    one_line: bool,
    wrap_font_height: u32,
    wrap_char_width: u32,
}

impl ListBox {
    pub fn new(id: GadgetId, x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            id,
            bounds: Rect::new(x, y, width, height),
            content_width: width,
            state: GadgetState::Normal,
            enabled: true,
            visible: true,
            focused: false,
            items: Vec::new(),
            selection_mode: SelectionMode::Single,
            selected_indices: Vec::new(),
            last_selected: None,
            hovered_index: None,
            scroll_offset: 0,
            item_height: 18,
            double_click_ms: os_double_click_time_ms(),
            last_click: None,
            last_double_click_index: None,
            callback: None,
            tooltip: None,
            max_length: 0,
            auto_purge: false,
            auto_scroll: false,
            audio_feedback: false,
            pending_gui_sound: None,
            scroll_if_at_end: false,
            force_select: false,
            columns: 1,
            column_width_percentages: Vec::new(),
            last_right_click: None,
            content_top_inset: 0,
            selection_out_cache: Vec::new(),
            one_line: false,
            wrap_font_height: 18,
            wrap_char_width: 8,
            up_button: false,
            down_button: false,
        }
    }

    pub fn with_selection_mode(mut self, mode: SelectionMode) -> Self {
        self.selection_mode = mode;
        self
    }

    pub fn set_selection_mode(&mut self, mode: SelectionMode) {
        self.selection_mode = mode;
        self.selected_indices.clear();
        self.last_selected = None;
    }

    pub fn set_max_length(&mut self, max_length: usize) {
        self.max_length = max_length;
    }

    pub fn set_auto_purge(&mut self, auto_purge: bool) {
        self.auto_purge = auto_purge;
    }

    pub fn set_auto_scroll(&mut self, auto_scroll: bool) {
        self.auto_scroll = auto_scroll;
    }

    pub fn set_audio_feedback(&mut self, audio_feedback: bool) {
        self.audio_feedback = audio_feedback;
    }

    pub fn set_scroll_if_at_end(&mut self, scroll_if_at_end: bool) {
        self.scroll_if_at_end = scroll_if_at_end;
    }

    pub fn set_force_select(&mut self, force_select: bool) {
        self.force_select = force_select;
    }

    /// C++ listboxes only wheel-simulate `upButton`/`downButton` in multi-select.
    pub fn set_scroll_buttons(&mut self, up_button: bool, down_button: bool) {
        self.up_button = up_button;
        self.down_button = down_button;
    }

    pub fn items(&self) -> &[ListBoxItem] {
        &self.items
    }

    pub fn selected_indices(&self) -> &[usize] {
        &self.selected_indices
    }

    pub fn selection_mode(&self) -> SelectionMode {
        self.selection_mode
    }

    pub fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    pub fn item_height(&self) -> u32 {
        self.item_height
    }

    pub fn with_callback<F>(mut self, callback: F) -> Self
    where
        F: Fn(i32) + Send + Sync + 'static,
    {
        self.callback = Some(Box::new(callback));
        self
    }

    pub fn set_callback<F>(&mut self, callback: F)
    where
        F: Fn(i32) + Send + Sync + 'static,
    {
        self.callback = Some(Box::new(callback));
    }

    pub fn set_tooltip(&mut self, tooltip: impl Into<String>) {
        self.tooltip = Some(tooltip.into());
    }

    pub fn last_right_click(&self) -> Option<ListBoxRightClick> {
        self.last_right_click
    }

    pub fn last_double_click_index(&self) -> Option<usize> {
        self.last_double_click_index
    }
}
