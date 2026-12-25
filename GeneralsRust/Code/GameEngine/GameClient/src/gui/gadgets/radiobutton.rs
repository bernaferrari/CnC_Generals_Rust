//! RadioButton UI Gadget
//!
//! Mutually exclusive radio button controls in groups.

use super::*;
use parking_lot::Mutex;
use std::sync::Arc;

/// Radio button group ID
pub type RadioGroupId = u32;

/// Callback function for radio button selection
pub type RadioButtonCallback = Box<dyn Fn(GadgetId) + Send + Sync>;

/// Draw command emitted by [`RadioButton`] for the UI renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RadioButtonRenderCommand {
    Border {
        rect: Rect,
        color: Color,
    },
    FillRect {
        rect: Rect,
        color: Color,
    },
    Line {
        start: (i32, i32),
        end: (i32, i32),
        color: Color,
    },
    Text {
        rect: Rect,
        text: String,
        color: Color,
    },
}

/// Membership and selection belong to one shared group state. Public group
/// handles retain their existing Clone + Send + Sync service boundary.
#[derive(Clone, Default)]
struct RadioGroupState {
    selected: Option<GadgetId>,
    buttons: Vec<GadgetId>,
}

/// Radio button group for mutual exclusivity.
#[derive(Clone)]
pub struct RadioButtonGroup {
    id: RadioGroupId,
    state: Arc<Mutex<RadioGroupState>>,
}

/// Detached beforeimage for reclaiming a failed layout's radio widgets. This
/// plain value neither shares ownership nor represents another live group.
pub(crate) struct RadioButtonGroupBefore {
    id: RadioGroupId,
    state: RadioGroupState,
}

impl RadioButtonGroup {
    /// Create a new radio button group.
    pub fn new(id: RadioGroupId) -> Self {
        Self {
            id,
            state: Arc::new(Mutex::new(RadioGroupState::default())),
        }
    }

    pub(crate) fn capture_layout_beforeimage(&self) -> RadioButtonGroupBefore {
        RadioButtonGroupBefore {
            id: self.id,
            state: self.state.lock().clone(),
        }
    }

    /// Restore only after failed candidate RadioButtons have been dropped.
    /// Their Drop removes by ID, including a reused original member ID.
    pub(crate) fn restore_layout_beforeimage(&self, before: RadioButtonGroupBefore) {
        assert_eq!(self.id, before.id, "radio beforeimage belongs to its group");
        *self.state.lock() = before.state;
    }

    /// Add a button once, preserving first-registration order.
    fn add_button(&self, button_id: GadgetId) {
        let mut state = self.state.lock();
        if !state.buttons.contains(&button_id) {
            state.buttons.push(button_id);
        }
    }

    /// Remove membership and its selection in the same group operation.
    fn remove_button(&self, button_id: GadgetId) {
        let mut state = self.state.lock();
        state.buttons.retain(|&id| id != button_id);
        if state.selected == Some(button_id) {
            state.selected = None;
        }
    }

    /// Set selected button. Retain the existing API's ID acceptance semantics.
    fn set_selected(&self, button_id: GadgetId) {
        self.state.lock().selected = Some(button_id);
    }

    /// Get selected button.
    pub fn get_selected(&self) -> Option<GadgetId> {
        self.state.lock().selected
    }

    /// Check if a button is selected.
    pub fn is_selected(&self, button_id: GadgetId) -> bool {
        self.state.lock().selected == Some(button_id)
    }

    /// Clear selection without changing membership.
    pub fn clear_selection(&self) {
        self.state.lock().selected = None;
    }
}

/// RadioButton gadget
pub struct RadioButton {
    id: GadgetId,
    bounds: Rect,
    state: GadgetState,
    enabled: bool,
    visible: bool,
    focused: bool,
    selected: bool,
    mouse_inside: bool,
    label: String,
    group: RadioButtonGroup,
    callback: Option<RadioButtonCallback>,
    tooltip: Option<String>,
    animation_time: f32,
    selected_color: Color,
    unselected_color: Color,
    dot_color: Color,
}

impl RadioButton {
    /// Create a new radio button
    pub fn new(id: GadgetId, x: i32, y: i32, size: u32, group: RadioButtonGroup) -> Self {
        group.add_button(id);

        Self {
            id,
            bounds: Rect::new(x, y, size, size),
            state: GadgetState::Normal,
            enabled: true,
            visible: true,
            focused: false,
            selected: false,
            mouse_inside: false,
            label: String::new(),
            group,
            callback: None,
            tooltip: None,
            animation_time: 0.0,
            selected_color: Color::rgb(50, 150, 250),
            unselected_color: Color::rgb(200, 200, 200),
            dot_color: Color::WHITE,
        }
    }

    /// Set callback
    pub fn with_callback<F>(mut self, callback: F) -> Self
    where
        F: Fn(GadgetId) + Send + Sync + 'static,
    {
        self.callback = Some(Box::new(callback));
        self
    }

    /// Check if selected
    pub fn is_selected(&self) -> bool {
        self.selected
    }

    /// Select this radio button
    pub fn select(&mut self) {
        if !self.selected {
            self.selected = true;
            self.group.set_selected(self.id);
            self.animation_time = 0.0;

            if let Some(callback) = &self.callback {
                callback(self.id);
            }
        }
    }

    /// Deselect this radio button
    fn deselect(&mut self) {
        self.selected = false;
    }

    /// Get label
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Set label
    pub fn set_label(&mut self, label: impl Into<String>) {
        self.label = label.into();
    }

    /// Get group
    pub fn group(&self) -> &RadioButtonGroup {
        &self.group
    }

    /// Get group id
    pub fn group_id(&self) -> RadioGroupId {
        self.group.id
    }

    /// Deselect this radio button without changing the owning group's current selection.
    pub(crate) fn deselect_for_group_update(&mut self) {
        self.deselect();
    }

    /// Handle mouse click
    fn handle_click(&mut self) -> Vec<GadgetMessage> {
        if self.enabled && !self.selected {
            self.select();
            vec![GadgetMessage::Clicked { gadget_id: self.id }]
        } else {
            Vec::new()
        }
    }

    fn current_background_color(&self, theme: &GadgetTheme) -> Color {
        if !self.enabled {
            return theme.disabled_color;
        }

        match self.state {
            GadgetState::Normal => theme.normal_color,
            GadgetState::Hovered => theme.hovered_color,
            GadgetState::Pressed => theme.pressed_color,
            GadgetState::Focused => theme.focused_color,
            GadgetState::Disabled => theme.disabled_color,
        }
    }

    fn current_box_color(&self, theme: &GadgetTheme) -> Color {
        if !self.enabled {
            theme.disabled_color
        } else if self.selected {
            self.selected_color
        } else {
            self.unselected_color
        }
    }

    /// Build renderer-facing commands for the current radio button state.
    pub fn render_commands(&self, theme: &GadgetTheme) -> Vec<RadioButtonRenderCommand> {
        if !self.visible {
            return Vec::new();
        }

        let bg_color = self.current_background_color(theme);
        let box_color = self.current_box_color(theme);
        let x = self.bounds.x;
        let y = self.bounds.y;
        let width = self.bounds.width as i32;
        let height = self.bounds.height as i32;

        let mut commands = vec![
            RadioButtonRenderCommand::Border {
                rect: self.bounds,
                color: theme.border_color,
            },
            RadioButtonRenderCommand::FillRect {
                rect: Rect::new(
                    x + 1,
                    y + 1,
                    self.bounds.width.saturating_sub(2),
                    self.bounds.height.saturating_sub(2),
                ),
                color: bg_color,
            },
            RadioButtonRenderCommand::Line {
                start: (x + height, y),
                end: (x + height, y + height),
                color: theme.border_color,
            },
            RadioButtonRenderCommand::FillRect {
                rect: Rect::new(
                    x + 1,
                    y + 1,
                    height.saturating_sub(2) as u32,
                    height.saturating_sub(2) as u32,
                ),
                color: box_color,
            },
            RadioButtonRenderCommand::Line {
                start: (x + width - height, y),
                end: (x + width - height, y + height),
                color: theme.border_color,
            },
            RadioButtonRenderCommand::FillRect {
                rect: Rect::new(
                    x + width - height,
                    y + 1,
                    height.saturating_sub(1) as u32,
                    height.saturating_sub(2) as u32,
                ),
                color: box_color,
            },
        ];

        if !self.label.is_empty() {
            let text_color = if self.enabled {
                theme.text_color
            } else {
                theme.disabled_text_color
            };
            commands.push(RadioButtonRenderCommand::Text {
                rect: self.bounds,
                text: self.label.clone(),
                color: text_color,
            });
        }

        commands
    }
}

impl Gadget for RadioButton {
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
        true
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn set_focus(&mut self, focused: bool) {
        self.focused = focused;
        if !focused && !self.mouse_inside && self.state == GadgetState::Hovered {
            self.state = GadgetState::Normal;
        }
    }

    fn handle_input(&mut self, event: &InputEvent) -> Vec<GadgetMessage> {
        if !self.enabled || !self.visible {
            return Vec::new();
        }

        // Sync selected state with group
        let group_selected = self.group.get_selected();
        if group_selected != Some(self.id) && self.selected {
            self.deselect();
        } else if group_selected == Some(self.id) && !self.selected {
            self.selected = true;
        }

        match event {
            InputEvent::MouseEnter { .. } => {
                self.mouse_inside = true;
                if self.enabled {
                    self.state = GadgetState::Hovered;
                }
                return vec![GadgetMessage::MouseEnter { gadget_id: self.id }];
            }

            InputEvent::MouseLeave { .. } => {
                self.mouse_inside = false;
                if self.enabled {
                    self.state = GadgetState::Normal;
                }
                return vec![GadgetMessage::MouseLeave { gadget_id: self.id }];
            }

            InputEvent::MouseDrag { button, .. } => {
                if *button == MouseButton::Left {
                    return vec![GadgetMessage::LeftDrag { gadget_id: self.id }];
                }
            }

            InputEvent::MouseDown { button, .. } => {
                if *button == MouseButton::Left {
                    // C++ handles left down without changing selection.
                    return vec![GadgetMessage::Custom {
                        gadget_id: self.id,
                        data: "input_handled".to_string(),
                    }];
                }
            }

            InputEvent::MouseUp { button, .. } => {
                if *button == MouseButton::Left {
                    if !self.mouse_inside {
                        return Vec::new();
                    }
                    if self.selected {
                        return vec![GadgetMessage::Custom {
                            gadget_id: self.id,
                            data: "input_handled".to_string(),
                        }];
                    }
                    return self.handle_click();
                }
            }

            InputEvent::KeyDown { key, .. } => {
                if self.focused {
                    match key {
                        KeyCode::Space | KeyCode::Enter => {
                            return self.handle_click();
                        }
                        KeyCode::Tab | KeyCode::Right | KeyCode::Down => {
                            return vec![GadgetMessage::Custom {
                                gadget_id: self.id,
                                data: "tab_next".to_string(),
                            }];
                        }
                        KeyCode::Left | KeyCode::Up => {
                            return vec![GadgetMessage::Custom {
                                gadget_id: self.id,
                                data: "tab_prev".to_string(),
                            }];
                        }
                        _ => {}
                    }
                }
            }

            InputEvent::FocusGained => {
                self.set_focus(true);
                return vec![GadgetMessage::FocusChanged {
                    gadget_id: self.id,
                    has_focus: true,
                }];
            }

            InputEvent::FocusLost => {
                self.set_focus(false);
                return vec![GadgetMessage::FocusChanged {
                    gadget_id: self.id,
                    has_focus: false,
                }];
            }

            _ => {}
        }

        Vec::new()
    }

    fn update(&mut self, delta_time: f32) {
        self.animation_time += delta_time;

        // Sync with group
        let group_selected = self.group.get_selected();
        if group_selected != Some(self.id) && self.selected {
            self.deselect();
        } else if group_selected == Some(self.id) && !self.selected {
            self.selected = true;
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

impl Drop for RadioButton {
    fn drop(&mut self) {
        self.group.remove_button(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_radio_button_selection() {
        crate::test_support::ensure_ambient_host();
        let group = RadioButtonGroup::new(1);
        let mut radio1 = RadioButton::new(1, 10, 20, 20, group.clone());
        let mut radio2 = RadioButton::new(2, 10, 50, 20, group.clone());

        radio1.select();
        assert!(radio1.is_selected());
        assert_eq!(group.get_selected(), Some(1));

        radio2.select();
        radio1.update(0.0); // Sync with group
        assert!(!radio1.is_selected());
        assert!(radio2.is_selected());
        assert_eq!(group.get_selected(), Some(2));
    }

    #[test]
    fn radio_button_render_commands_skip_hidden() {
        crate::test_support::ensure_ambient_host();
        let theme = GadgetTheme::default();
        let group = RadioButtonGroup::new(1);
        let mut radio = RadioButton::new(1, 10, 20, 120, group);

        radio.set_visible(false);

        assert!(radio.render_commands(&theme).is_empty());
    }

    #[test]
    fn keyboard_arrows_and_tab_request_focus_navigation_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let group = RadioButtonGroup::new(1);
        let mut radio = RadioButton::new(1, 10, 20, 20, group);
        radio.set_focus(true);

        let next = radio.handle_input(&InputEvent::KeyDown {
            key: KeyCode::Down,
            modifiers: KeyModifiers::none(),
        });
        assert!(matches!(
            next.as_slice(),
            [GadgetMessage::Custom { gadget_id: 1, data } ] if data == "tab_next"
        ));

        let prev = radio.handle_input(&InputEvent::KeyDown {
            key: KeyCode::Up,
            modifiers: KeyModifiers::none(),
        });
        assert!(matches!(
            prev.as_slice(),
            [GadgetMessage::Custom { gadget_id: 1, data } ] if data == "tab_prev"
        ));
    }

    #[test]
    fn mouse_down_and_selected_mouse_up_are_handled_without_selection_message_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let group = RadioButtonGroup::new(1);
        let mut radio = RadioButton::new(1, 10, 20, 20, group);

        let down = radio.handle_input(&InputEvent::MouseDown {
            x: 12,
            y: 22,
            button: MouseButton::Left,
        });
        assert!(!radio.is_selected());
        assert!(matches!(
            down.as_slice(),
            [GadgetMessage::Custom { gadget_id: 1, data } ] if data == "input_handled"
        ));

        radio.select();
        radio.handle_input(&InputEvent::MouseEnter { x: 12, y: 22 });
        let up = radio.handle_input(&InputEvent::MouseUp {
            x: 12,
            y: 22,
            button: MouseButton::Left,
        });
        assert!(radio.is_selected());
        assert!(matches!(
            up.as_slice(),
            [GadgetMessage::Custom { gadget_id: 1, data } ] if data == "input_handled"
        ));
    }
}
