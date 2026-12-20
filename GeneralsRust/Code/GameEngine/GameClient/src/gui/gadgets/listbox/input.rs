//! Selection state, pointer/keyboard/wheel handlers, and [`Gadget`] impl for [`ListBox`].

use super::*;
use std::time::Duration;

impl ListBox {
    pub fn selected_item(&self) -> Option<&ListBoxItem> {
        self.selected_indices
            .first()
            .and_then(|&index| self.items.get(index))
    }

    pub fn set_selected_indices(&mut self, indices: &[usize]) {
        self.selected_indices = indices
            .iter()
            .copied()
            .filter(|&index| index < self.items.len() && self.items[index].enabled)
            .collect();
        self.last_selected = self.selected_indices.last().copied();
    }

    pub fn get_selection(&self) -> ListBoxSelection {
        match self.selection_mode {
            SelectionMode::Single => ListBoxSelection::Single(
                self.selected_indices
                    .first()
                    .map(|index| *index as i32)
                    .unwrap_or(-1),
            ),
            SelectionMode::Multiple => ListBoxSelection::Multiple(
                self.selected_indices
                    .iter()
                    .map(|index| *index as i32)
                    .collect(),
            ),
        }
    }

    pub fn cpp_selection_out_value(&mut self) -> usize {
        match self.get_selection() {
            ListBoxSelection::Single(index) => index as isize as usize,
            ListBoxSelection::Multiple(indices) => {
                self.selection_out_cache = indices;
                self.selection_out_cache.push(-1);
                self.selection_out_cache.as_ptr() as usize
            }
        }
    }

    pub fn toggle_multi_selection(&mut self, index: i32) -> bool {
        if self.selection_mode != SelectionMode::Multiple {
            return false;
        }
        if index < 0 {
            self.selected_indices.clear();
            self.last_selected = None;
            return true;
        }

        let index = index as usize;
        if index >= self.items.len() {
            return false;
        }

        if let Some(pos) = self.selected_indices.iter().position(|&i| i == index) {
            self.selected_indices.remove(pos);
            self.last_selected = self.selected_indices.last().copied();
        } else {
            self.selected_indices.push(index);
            self.last_selected = Some(index);
        }
        true
    }

    pub fn select_index(&mut self, index: usize, modifiers: KeyModifiers) -> bool {
        if index >= self.items.len() || !self.items[index].enabled {
            return false;
        }

        match self.selection_mode {
            SelectionMode::Single => {
                self.selected_indices.clear();
                self.selected_indices.push(index);
            }
            SelectionMode::Multiple => {
                if modifiers.ctrl {
                    if let Some(pos) = self.selected_indices.iter().position(|&i| i == index) {
                        self.selected_indices.remove(pos);
                    } else {
                        self.selected_indices.push(index);
                    }
                } else if modifiers.shift {
                    let start = self.last_selected.unwrap_or(index);
                    let (min_i, max_i) = if start <= index {
                        (start, index)
                    } else {
                        (index, start)
                    };
                    self.selected_indices.clear();
                    for i in min_i..=max_i {
                        if self.items[i].enabled {
                            self.selected_indices.push(i);
                        }
                    }
                } else {
                    self.selected_indices.clear();
                    self.selected_indices.push(index);
                }
            }
        }

        self.last_selected = Some(index);
        self.ensure_visible(index);
        self.notify_selection();
        true
    }

    pub fn select_item_id(&mut self, id: i32, modifiers: KeyModifiers) -> bool {
        if let Some(index) = self.items.iter().position(|item| item.id == id) {
            self.select_index(index, modifiers)
        } else {
            false
        }
    }

    fn notify_selection(&self) {
        if let Some(item) = self.selected_item() {
            if let Some(callback) = &self.callback {
                callback(item.id);
            }
        }
    }

    fn is_double_click(&mut self, index: usize) -> bool {
        let now = Instant::now();
        let double_click_window = Duration::from_millis(self.double_click_ms);
        let result = if let Some((prev_time, prev_index)) = self.last_click {
            now.duration_since(prev_time) <= double_click_window && prev_index == index
        } else {
            false
        };
        self.last_click = Some((now, index));
        result
    }

    fn handle_click(&mut self, x: i32, y: i32, modifiers: KeyModifiers) -> Vec<GadgetMessage> {
        let Some(index) = self.item_at_position(x, y) else {
            return Vec::new();
        };
        if !self.items[index].enabled {
            return Vec::new();
        }

        if self.audio_feedback {
            self.pending_gui_sound = Some("GUIComboBoxClick");
        }

        let deselected = self.selection_mode == SelectionMode::Single
            && !self.force_select
            && !modifiers.ctrl
            && !modifiers.shift
            && self.selected_indices.first() == Some(&index);
        if self.selection_mode == SelectionMode::Multiple {
            let _ = self.toggle_multi_selection(index as i32);
            self.ensure_visible(index);
        } else if deselected {
            self.selected_indices.clear();
            self.last_selected = None;
        } else {
            self.select_index(index, modifiers);
        }

        let mut messages = vec![GadgetMessage::Clicked { gadget_id: self.id }];
        if self.is_double_click(index) {
            self.last_double_click_index = Some(index);
            messages.push(GadgetMessage::Custom {
                gadget_id: self.id,
                data: "double_click".to_string(),
            });
        }
        messages.push(GadgetMessage::ValueChanged {
            gadget_id: self.id,
            value: GadgetValue::Integer(if deselected { -1 } else { index as i32 }),
        });

        messages
    }

    fn handle_keyboard_activate(&mut self) -> Vec<GadgetMessage> {
        if self.audio_feedback {
            self.pending_gui_sound = Some("GUIComboBoxClick");
        }

        self.last_double_click_index = self.selected_indices.first().copied();
        vec![GadgetMessage::Custom {
            gadget_id: self.id,
            data: "double_click".to_string(),
        }]
    }

    /// C++ single-list wheel always scrolls; multi-list only if up/down buttons exist.
    fn handle_wheel(&mut self, wheel_down: bool) -> Vec<GadgetMessage> {
        if self.items.is_empty() {
            return Vec::new();
        }
        if self.selection_mode == SelectionMode::Multiple {
            let has_button = if wheel_down {
                self.down_button
            } else {
                self.up_button
            };
            if !has_button {
                return Vec::new();
            }
        }
        let before = self.scroll_offset;
        self.scroll_by(if wheel_down { 1 } else { -1 });
        if self.scroll_offset == before {
            Vec::new()
        } else {
            vec![GadgetMessage::Custom {
                gadget_id: self.id,
                data: "input_handled".to_string(),
            }]
        }
    }

    fn select_next_matching_initial(&mut self, ch: char) -> bool {
        if self.selection_mode != SelectionMode::Single || self.items.is_empty() {
            return false;
        }

        let start = self
            .selected_indices
            .first()
            .map(|&index| index + 1)
            .unwrap_or(0);
        let needle = ch.to_lowercase().collect::<String>();

        for offset in 0..self.items.len() {
            let index = (start + offset) % self.items.len();
            let Some(first) = self.items[index].text.chars().next() else {
                continue;
            };
            if first.to_lowercase().collect::<String>() == needle {
                return self.select_index(index, KeyModifiers::none());
            }
        }

        false
    }
}

impl Gadget for ListBox {
    fn take_gui_sound(&mut self) -> Option<&'static str> {
        self.pending_gui_sound.take()
    }

    fn id(&self) -> GadgetId {
        self.id
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_position(&mut self, x: i32, y: i32) {
        self.bounds.x = x;
        self.bounds.y = y;
    }

    fn set_size(&mut self, width: u32, height: u32) {
        self.bounds.width = width;
        self.bounds.height = height;
        self.content_width = width.max(1);
        self.content_top_inset = self.content_top_inset.min(height);
        self.set_scroll_offset(self.scroll_offset);
    }

    fn state(&self) -> GadgetState {
        self.state
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.state = GadgetState::Disabled;
        } else if self.state == GadgetState::Disabled {
            self.state = GadgetState::Normal;
        }
    }

    fn is_visible(&self) -> bool {
        self.visible
    }

    fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    fn can_focus(&self) -> bool {
        self.enabled && self.visible
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn set_focus(&mut self, focused: bool) {
        self.focused = focused;
        if focused {
            self.state = GadgetState::Hovered;
        } else if self.state == GadgetState::Focused || self.state == GadgetState::Hovered {
            self.state = GadgetState::Normal;
        }
    }

    fn handle_input(&mut self, event: &InputEvent) -> Vec<GadgetMessage> {
        if !self.enabled || !self.visible {
            return Vec::new();
        }

        match event {
            InputEvent::MouseMove { x, y } => {
                self.hovered_index = self.item_at_position(*x, *y);
                Vec::new()
            }
            InputEvent::MouseDown { x, y, button } => {
                if *button == MouseButton::Left && self.bounds.contains_point(*x, *y) {
                    // C++ GadgetListBox LEFT_UP/RIGHT_UP call winSetFocus.
                    self.set_focus(true);
                    self.state = GadgetState::Pressed;
                    if self.audio_feedback {
                        self.pending_gui_sound = Some("GUIComboBoxClick");
                    }
                    return vec![GadgetMessage::FocusChanged {
                        gadget_id: self.id,
                        has_focus: true,
                    }];
                }
                if *button == MouseButton::Right {
                    if self.audio_feedback {
                        self.pending_gui_sound = Some("GUIComboBoxClick");
                    }
                    // C++ GWM_RIGHT_DOWN consumes the input but calls
                    // winSetFocus only on GWM_RIGHT_UP.
                    return vec![GadgetMessage::Custom {
                        gadget_id: self.id,
                        data: "input_handled".to_string(),
                    }];
                }
                Vec::new()
            }
            InputEvent::MouseUp { x, y, button } => {
                self.state = GadgetState::Normal;
                if *button == MouseButton::Left {
                    self.set_focus(true);
                    // C++ subtracts the title height before walking row
                    // heights. A click above the first row therefore still
                    // resolves to row zero in the input path.
                    let content_y = (*y).max(self.bounds.y + self.content_top_inset as i32);
                    let mut messages = self.handle_click(*x, content_y, KeyModifiers::none());
                    messages.insert(
                        0,
                        GadgetMessage::FocusChanged {
                            gadget_id: self.id,
                            has_focus: true,
                        },
                    );
                    messages
                } else if *button == MouseButton::Right {
                    self.set_focus(true);
                    let index = self
                        .item_at_position(*x, *y)
                        .map(|idx| idx as i32)
                        .unwrap_or(-1);
                    self.last_right_click = Some(ListBoxRightClick {
                        index,
                        mouse_x: *x,
                        mouse_y: *y,
                    });
                    vec![
                        GadgetMessage::FocusChanged {
                            gadget_id: self.id,
                            has_focus: true,
                        },
                        GadgetMessage::RightClicked { gadget_id: self.id },
                    ]
                } else {
                    Vec::new()
                }
            }
            InputEvent::MouseWheel { x, y, delta } => {
                if self.bounds.contains_point(*x, *y) {
                    self.handle_wheel(*delta < 0)
                } else {
                    Vec::new()
                }
            }
            InputEvent::KeyDown { key, modifiers } => {
                if !self.focused {
                    return Vec::new();
                }
                match key {
                    KeyCode::Tab => {
                        return vec![GadgetMessage::Custom {
                            gadget_id: self.id,
                            data: "tab_next".to_string(),
                        }];
                    }
                    KeyCode::Right if self.selection_mode == SelectionMode::Single => {
                        return vec![GadgetMessage::Custom {
                            gadget_id: self.id,
                            data: "tab_next".to_string(),
                        }];
                    }
                    KeyCode::Left if self.selection_mode == SelectionMode::Single => {
                        return vec![GadgetMessage::Custom {
                            gadget_id: self.id,
                            data: "tab_prev".to_string(),
                        }];
                    }
                    KeyCode::Up => {
                        if self.selection_mode == SelectionMode::Multiple {
                            return Vec::new();
                        }
                        if self.items.is_empty() {
                            return Vec::new();
                        }
                        let next = self
                            .selected_indices
                            .first()
                            .copied()
                            .unwrap_or(0)
                            .saturating_sub(1);
                        self.select_index(next, *modifiers);
                        return vec![GadgetMessage::ValueChanged {
                            gadget_id: self.id,
                            value: GadgetValue::Integer(next as i32),
                        }];
                    }
                    KeyCode::Down => {
                        if self.selection_mode == SelectionMode::Multiple {
                            return Vec::new();
                        }
                        if self.items.is_empty() {
                            return Vec::new();
                        }
                        let next = self
                            .selected_indices
                            .first()
                            .map(|&i| (i + 1).min(self.items.len().saturating_sub(1)))
                            .unwrap_or(0);
                        self.select_index(next, *modifiers);
                        return vec![GadgetMessage::ValueChanged {
                            gadget_id: self.id,
                            value: GadgetValue::Integer(next as i32),
                        }];
                    }
                    // C++ GadgetListBoxInput ignores Home/End/PgUp/PgDn (default MSG_IGNORED).
                    KeyCode::Home | KeyCode::End | KeyCode::PageUp | KeyCode::PageDown => {
                        return Vec::new();
                    }
                    KeyCode::Char(ch) => {
                        self.select_next_matching_initial(*ch);
                    }
                    _ => {}
                }
                Vec::new()
            }
            InputEvent::KeyUp { key, .. } => {
                if !self.focused {
                    return Vec::new();
                }
                match key {
                    KeyCode::Enter | KeyCode::Space => self.handle_keyboard_activate(),
                    _ => Vec::new(),
                }
            }
            InputEvent::FocusGained => {
                self.set_focus(true);
                vec![GadgetMessage::FocusChanged {
                    gadget_id: self.id,
                    has_focus: true,
                }]
            }
            InputEvent::FocusLost => {
                self.set_focus(false);
                vec![GadgetMessage::FocusChanged {
                    gadget_id: self.id,
                    has_focus: false,
                }]
            }
            InputEvent::MouseEnter { .. } => {
                if self.enabled {
                    self.state = GadgetState::Hovered;
                }
                vec![GadgetMessage::MouseEnter { gadget_id: self.id }]
            }
            InputEvent::MouseLeave { .. } => {
                self.hovered_index = None;
                if self.enabled {
                    self.state = if self.focused {
                        GadgetState::Hovered
                    } else {
                        GadgetState::Normal
                    };
                }
                vec![GadgetMessage::MouseLeave { gadget_id: self.id }]
            }
            InputEvent::MouseDrag { button, .. } => {
                if *button == MouseButton::Left {
                    vec![GadgetMessage::LeftDrag { gadget_id: self.id }]
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        }
    }

    fn update(&mut self, _delta_time: f32) {
        // Defensive scroll-offset clamping (C++ gadgets are event-driven and have
        // no per-frame update, but the Rust Gadget trait requires one).
        let visible = self.visible_rows();
        if visible == 0 {
            return;
        }
        let max_offset = self.items.len().saturating_sub(visible);
        if self.scroll_offset > max_offset {
            self.scroll_offset = max_offset;
        }
        // Purge stale selected indices after items were removed externally.
        self.selected_indices.retain(|&idx| idx < self.items.len());
        if self.selected_indices.is_empty() {
            self.last_selected = None;
        }
        if let Some(last) = self.last_selected {
            if last >= self.items.len() {
                self.last_selected = self.selected_indices.last().copied();
            }
        }
    }

    fn render(&self, theme: &GadgetTheme) {
        if !self.visible {
            return;
        }
        let _commands = self.render_commands(theme);
    }

    fn tooltip(&self) -> Option<&str> {
        self.tooltip.as_deref()
    }
}
