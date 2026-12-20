//! Split from `gui/game_window.rs` for module-size parity.
//! Observable window behavior is unchanged.

use super::prelude::*;

impl GameWindow {
    /// Create a new GameWindow
    pub fn new() -> Self {
        Self {
            id: WINDOW_ID_INVALID,
            status: WindowStatus::NONE,
            size: Point2D { x: 0, y: 0 },
            region: WindowRegion::default(),
            cursor_pos: Cell::new(Point2D { x: 0, y: 0 }),
            inst_data: WindowInstanceData::default(),
            user_data: None,
            edit_data: None,
            parent: None,
            children: Vec::new(),
            next_sibling: None,
            prev_sibling: None,
            owner_is_self: false,
            next_in_layout: None,
            prev_in_layout: None,
            layout: None,
            callbacks: WindowCallbacks {
                draw: Some(Box::new(legacy_default_draw_callback)),
                tooltip: None,
                input: Some(Rc::new(default_input_callback)),
                input_with_message_sink: None,
                system: Some(Rc::new(default_system_callback)),
                system_with_message_sink: None,
                control_bar_system: false,
                control_bar_observer_system: false,
                options_menu_system: false,
                main_menu_system: false,
                quit_menu_system: false,
                replay_menu_system: false,
                passes_messages_to_parent: false,
                passes_buttons_to_parent: false,
                owned_radar_draw: false,
                owned_control_bar_tooltip: false,
            },
            widget: None,
            combobox_links: None,
            listbox_links: None,
            slider_thumb: None,
        }
    }

    /// Get window ID
    pub fn get_id(&self) -> WindowId {
        self.id
    }

    /// Get window style flags
    pub fn get_style(&self) -> u32 {
        self.inst_data.style
    }

    pub(crate) fn needs_periodic_widget_state_sync(&self) -> bool {
        matches!(
            self.widget,
            Some(WindowWidget::PushButton(_))
                | Some(WindowWidget::CheckBox(_))
                | Some(WindowWidget::RadioButton(_))
        ) || self.inst_data.style & (GWS_PUSH_BUTTON | GWS_CHECK_BOX | GWS_RADIO_BUTTON) != 0
    }

    pub(crate) fn sync_state_from_widget(&mut self) {
        let (pressed, hilited, selected, has_widget) = if let Some(widget) = self.widget.as_ref() {
            let widget_state = widget.state();
            let selected = match widget {
                WindowWidget::CheckBox(checkbox) => Some(checkbox.is_checked()),
                WindowWidget::RadioButton(radio) => Some(radio.is_selected()),
                _ => None,
            };
            (
                matches!(widget_state, GadgetState::Pressed),
                matches!(widget_state, GadgetState::Hovered | GadgetState::Pressed),
                selected,
                true,
            )
        } else {
            let pressed = self.inst_data.state.contains(WindowState::PUSHED);
            let hilited = self.inst_data.state.contains(WindowState::HILITED) || pressed;
            (pressed, hilited, None, false)
        };

        if has_widget {
            let mut state = self.inst_data.state;
            state.remove(WindowState::HILITED | WindowState::PUSHED);
            if hilited {
                state.insert(WindowState::HILITED);
            }
            if pressed {
                state.insert(WindowState::PUSHED);
            }
            if let Some(selected) = selected {
                state.set(WindowState::SELECTED, selected);
            }
            self.inst_data.state = state;
        }
    }

    /// Get tooltip delay in milliseconds
    pub fn get_tooltip_delay(&self) -> i32 {
        self.inst_data.tooltip_delay
    }

    /// Set window ID
    pub fn set_id(&mut self, id: WindowId) {
        self.id = id;
        self.inst_data.id = id;
    }

    /// Get window size
    pub fn get_size(&self) -> (i32, i32) {
        (self.size.x, self.size.y)
    }

    /// Set window size
    pub fn set_size(
        &mut self,
        width: i32,
        height: i32,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> WindowResult<()> {
        self.size.x = width;
        self.size.y = height;
        self.region.high.x = self.region.low.x + width;
        self.region.high.y = self.region.low.y + height;
        let _ = self.send_system_message(
            WindowMessage::User(GGM_RESIZED),
            width as WindowMsgData,
            height as WindowMsgData,
            effects,
        );
        let mut resize_tab_panes = false;
        let mut sync_listbox_inset = false;
        match self.widget.as_mut() {
            Some(WindowWidget::ListBox(listbox)) => {
                listbox.set_size(width.max(0) as u32, height.max(0) as u32);
                sync_listbox_inset = true;
            }
            Some(WindowWidget::TabControl(tab_control)) => {
                tab_control.set_size(width.max(0) as u32, height.max(0) as u32);
                resize_tab_panes = true;
            }
            _ => {}
        }
        if resize_tab_panes {
            self.resize_tab_panes_to_content(effects);
        }
        if sync_listbox_inset {
            self.sync_listbox_content_top_inset();
        }
        if self.slider_thumb.is_some() {
            self.update_slider_thumb();
        }
        if let Some(links) = self.combobox_links {
            let button_width = 21;
            let edit_box = self.find_child_by_id_with_lent(links.edit_box, &effects.lent_windows);
            let base_height = edit_box.as_ref().map_or(height, |edit_box| {
                effects.with_window_mut(edit_box, |window| window.get_size().1)
            });
            if let Some(drop_down) = self.find_child_by_id_with_lent(links.drop_down, &effects.lent_windows) {
                effects.with_window_mut_and_effects(&drop_down, |window, effects| {
                    let _ = window.set_position((width - button_width).max(0), 0);
                    let _ = window.set_size(button_width, base_height, effects);
                });
            }
            if let Some(edit_box) = edit_box {
                effects.with_window_mut_and_effects(&edit_box, |window, effects| {
                    let _ = window.set_position(0, 0);
                    let _ = window.set_size((width - button_width).max(0), base_height, effects);
                });
            }
            if let Some(list_box) = self.find_child_by_id_with_lent(links.list_box, &effects.lent_windows) {
                effects.with_window_mut_and_effects(&list_box, |window, effects| {
                    let list_height = if height > base_height {
                        height - base_height
                    } else {
                        window.get_size().1
                    };
                    let _ = window.set_position(0, base_height);
                    let _ = window.set_size(width, list_height, effects);
                });
            }
        }
        if let Some(links) = self.listbox_links {
            let button_width = 21;
            let button_height = 22;
            let has_title = !self.inst_data.text.is_empty();
            let font_height = if has_title {
                self.inst_data
                    .font
                    .as_ref()
                    .map(|font| {
                        let font_library = crate::gui::font::get_font_library();
                        let font_ref = match font_library.lock() {
                            Ok(guard) => guard,
                            Err(poisoned) => poisoned.into_inner(),
                        }
                        .get_font(&font.to_font_desc());
                        font_ref
                            .map(|resolved| resolved.height)
                            .unwrap_or_else(|_| crate::gui::font::font_pixel_size(font.size))
                    })
                    .unwrap_or(12)
            } else {
                0
            };
            let top = if has_title { font_height + 1 } else { 0 };
            let bottom = if has_title {
                height - (font_height + 1)
            } else {
                height
            };

            if let Some(up_button) = self.find_child_by_id(links.up_button) {
                let _ = up_button
                    .borrow_mut()
                    .set_position(width - button_width - 2, top + 2);
                let _ = up_button
                    .borrow_mut()
                    .set_size(button_width, button_height, effects);
            }
            if let Some(down_button) = self.find_child_by_id(links.down_button) {
                let _ = down_button
                    .borrow_mut()
                    .set_position(width - button_width - 2, top + bottom - button_height - 2);
                let _ = down_button
                    .borrow_mut()
                    .set_size(button_width, button_height, effects);
            }
            if let Some(slider) = self.find_child_by_id(links.slider) {
                let slider_height = (bottom - (2 * button_height) - 6).max(0);
                let _ = slider
                    .borrow_mut()
                    .set_position(width - button_width - 2, top + button_height + 3);
                let _ = slider
                    .borrow_mut()
                    .set_size(button_width, slider_height, effects);
            }
            if let Some(thumb_id) = links.thumb {
                if let Some(thumb) = self.find_child_by_id(thumb_id) {
                    let _ = thumb.borrow_mut().set_size(button_width, 16, effects);
                }
            }
            self.update_listbox_scrollbar(effects);
        }
        Ok(())
    }

    /// Get window position
    pub fn get_position(&self) -> (i32, i32) {
        (self.region.low.x, self.region.low.y)
    }

    /// Set window position
    pub fn set_position(&mut self, x: i32, y: i32) -> WindowResult<()> {
        self.region.low.x = x;
        self.region.low.y = y;
        self.region.high.x = x + self.size.x;
        self.region.high.y = y + self.size.y;
        self.normalize_region();
        Ok(())
    }

    /// Get screen position (including parent offsets)
    pub fn get_screen_position(&self) -> (i32, i32) {
        let mut x = self.region.low.x;
        let mut y = self.region.low.y;

        let mut current_parent = self.parent.as_ref().and_then(|w| w.upgrade());
        while let Some(parent_rc) = current_parent.take() {
            if let Ok(parent) = parent_rc.try_borrow() {
                x += parent.region.low.x;
                y += parent.region.low.y;
                current_parent = parent.parent.as_ref().and_then(|w| w.upgrade());
            } else {
                // Parent is already borrowed on this thread. Fail-closed: stop
                // walking rather than aliasing the RefCell.
                break;
            }
        }

        (x, y)
    }

    /// Get window region
    pub fn get_region(&self) -> WindowRegion {
        self.region
    }

    /// Set cursor position within window
    pub fn set_cursor_position(&mut self, x: i32, y: i32) -> WindowResult<()> {
        self.set_cursor_position_from_draw(x, y);
        Ok(())
    }

    pub(crate) fn set_cursor_position_from_draw(&self, x: i32, y: i32) {
        self.cursor_pos.set(Point2D { x, y });
    }

    /// Get cursor position within window
    pub fn get_cursor_position(&self) -> (i32, i32) {
        let cursor = self.cursor_pos.get();
        (cursor.x, cursor.y)
    }

    /// Check if point is within window (including children)
    pub fn point_in_window(&self, x: i32, y: i32) -> bool {
        let (win_x, win_y) = self.get_screen_position();
        let (width, height) = self.get_size();

        x >= win_x && x <= win_x + width && y >= win_y && y <= win_y + height
    }

    /// Return the deepest enabled, visible child at a point, or the given window.
    pub fn point_in_child(
        window: &Rc<RefCell<GameWindow>>,
        x: i32,
        y: i32,
        ignore_enabled: bool,
    ) -> Rc<RefCell<GameWindow>> {
        Self::point_in_child_ex(window, x, y, ignore_enabled, None)
    }

    /// C++ `GameWindow::winPointInChild(..., playDisabledSound)`; the
    /// disabled click plays in the engine of `play_disabled_sound`'s client.
    pub fn point_in_child_ex(
        window: &Rc<RefCell<GameWindow>>,
        x: i32,
        y: i32,
        ignore_enabled: bool,
        mut play_disabled_sound: Option<&mut crate::gui::game_window::WindowEventEffects<'_>>,
    ) -> Rc<RefCell<GameWindow>> {
        let children = window.borrow().children().to_vec();
        for child in children {
            let child_borrow = child.borrow();
            let contains_point = child_borrow.point_in_window(x, y);
            let hidden = child_borrow.is_hidden();
            let enabled =
                ignore_enabled || child_borrow.get_status().contains(WindowStatus::ENABLED);
            drop(child_borrow);

            if contains_point && !hidden {
                if enabled {
                    return Self::point_in_child_ex(
                        &child,
                        x,
                        y,
                        ignore_enabled,
                        play_disabled_sound,
                    );
                } else if let Some(effects) = play_disabled_sound.as_deref_mut() {
                    effects.play_gui_sound("GUIClickDisabled");
                }
            }
        }

        window.clone()
    }

    /// Return the child at a point regardless of enabled state, optionally skipping hidden children.
    pub fn point_in_any_child(
        window: &Rc<RefCell<GameWindow>>,
        x: i32,
        y: i32,
        ignore_hidden: bool,
        ignore_enabled: bool,
    ) -> Rc<RefCell<GameWindow>> {
        let children = window.borrow().children().to_vec();
        for child in children {
            let child_borrow = child.borrow();
            let contains_point = child_borrow.point_in_window(x, y);
            let skip_hidden = ignore_hidden && child_borrow.is_hidden();
            drop(child_borrow);

            if contains_point && !skip_hidden {
                return Self::point_in_child(&child, x, y, ignore_enabled);
            }
        }

        window.clone()
    }

    /// Get window status flags
    pub fn get_status(&self) -> WindowStatus {
        self.status
    }

    /// Set window status flags
    pub fn set_status(&mut self, status: WindowStatus) -> WindowStatus {
        let old_status = self.status;
        self.status |= status;
        self.inst_data.status = self.status;
        old_status
    }

    /// Clear window status flags
    pub fn clear_status(&mut self, status: WindowStatus) -> WindowStatus {
        let old_status = self.status;
        self.status &= !status;
        self.inst_data.status = self.status;
        old_status
    }

    /// Enable or disable the window
    pub(crate) fn set_enabled_status(&mut self, enable: bool) {
        if enable {
            self.status |= WindowStatus::ENABLED;
        } else {
            self.status &= !WindowStatus::ENABLED;
        }
        self.inst_data.status = self.status;
        if let Some(widget) = &mut self.widget {
            widget.set_enabled(enable);
        }
    }
    pub fn enable(&mut self, enable: bool) -> WindowResult<()> {
        self.set_enabled_status(enable);

        // C++ GameWindow::winEnable visits children synchronously in sibling
        // order. Callers must release any child borrow before enabling a parent.
        for child in &self.children {
            child.borrow_mut().enable(enable)?;
        }

        Ok(())
    }

    /// Check if window is enabled (C++ parity: checks all parents too)
    pub fn is_enabled(&self) -> bool {
        if !self.status.contains(WindowStatus::ENABLED) {
            return false;
        }
        // C++ parity: isEnabled() walks up parent chain
        let mut current = self.parent.as_ref().and_then(|w| w.upgrade());
        while let Some(parent_rc) = current {
            if let Ok(parent) = parent_rc.try_borrow() {
                if !parent.status.contains(WindowStatus::ENABLED) {
                    return false;
                }
                current = parent.parent.as_ref().and_then(|w| w.upgrade());
            } else {
                // Parent is already borrowed on this thread. Fail-closed: treat
                // as not enabled rather than aliasing the RefCell.
                return false;
            }
        }
        true
    }

    pub fn hide(
        &mut self,
        hide: bool,
        manager: &mut crate::gui::window_manager::WindowManager,
    ) -> WindowResult<()> {
        self.set_hidden_status(hide);
        if hide {
            manager.window_hiding_from_direct_hide(std::ptr::from_ref(self), self.children.clone());
        }
        Ok(())
    }

    pub(crate) fn hide_without_manager_side_effects(&mut self, hide: bool) -> WindowResult<()> {
        self.set_hidden_status(hide);
        Ok(())
    }

    pub(crate) fn set_hidden_status(&mut self, hide: bool) {
        if hide {
            // C++ parity: parent visibility suppresses child rendering/input through
            // ancestry checks in is_hidden(), rather than permanently mutating every
            // child hidden bit when the parent is toggled.
            self.status |= WindowStatus::HIDDEN;
            self.inst_data.status = self.status;
            if let Some(widget) = &mut self.widget {
                widget.set_visible(false);
            }
        } else {
            self.status &= !WindowStatus::HIDDEN;
            self.inst_data.status = self.status;
            if let Some(widget) = &mut self.widget {
                widget.set_visible(true);
            }
        }
    }

    /// Check if this window's own hidden bit is set.
    pub fn is_hidden(&self) -> bool {
        self.status.contains(WindowStatus::HIDDEN)
    }

    /// Activate the window (bring to front and show)
    pub fn activate(&mut self) -> WindowResult<()> {
        self.status |= WindowStatus::ACTIVE;
        self.inst_data.status = self.status;
        self.set_hidden_status(false);
        Ok(())
    }

    /// Set window text
    pub fn set_text(&mut self, text: &str) -> WindowResult<()> {
        self.inst_data.text = text.to_string();
        if let Some(widget) = self.widget.as_mut() {
            match widget {
                WindowWidget::PushButton(button) => button.set_text(text),
                WindowWidget::RadioButton(radio) => radio.set_label(text),
                WindowWidget::CheckBox(checkbox) => checkbox.set_label(text),
                WindowWidget::StaticText(label) => label.set_text(text),
                WindowWidget::TextEntry(entry) => entry.set_text(text),
                WindowWidget::ProgressBar(bar) => bar.set_text(text),
                _ => {}
            }
        }
        if let Some(display) = self.ensure_display_text() {
            display.borrow_mut().set_text(text.to_string());
        }
        self.sync_listbox_content_top_inset();
        Ok(())
    }

    /// Get window text
    pub fn get_text(&self) -> &str {
        &self.inst_data.text
    }

    /// Get the number of characters in the window text.
    pub fn get_text_length(&self) -> usize {
        self.inst_data.text.chars().count()
    }

    pub fn get_text_label(&self) -> &str {
        &self.inst_data.text_label
    }

    /// Set tooltip text
    pub fn set_tooltip(&mut self, tooltip: &str) {
        self.inst_data.tooltip = tooltip.chars().take(TOOLTIP_MAX_LEN).collect();
        if let Some(widget) = self.widget.as_mut() {
            if let WindowWidget::ListBox(listbox) = widget {
                listbox.set_tooltip(self.inst_data.tooltip.clone());
            }
        }
        if let Some(display) = self.ensure_display_tooltip() {
            display
                .borrow_mut()
                .set_text(self.inst_data.tooltip.clone());
        }
    }

    /// Get tooltip text
    pub fn get_tooltip(&self) -> &str {
        &self.inst_data.tooltip
    }

    /// Set window font
    pub fn set_font(&mut self, font: GameFont) {
        let font_for_children = font.clone();
        self.inst_data.font = Some(font);
        if let Some(font_desc) = self.inst_data.font.as_ref().map(GameFont::to_font_desc) {
            let font_ref = {
                let font_library = get_font_library();
                let mut guard = match font_library.lock() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                guard.get_font(&font_desc).ok()
            };
            if let Some(font_ref) = font_ref {
                if let Some(display) = self.inst_data.display_text.as_ref() {
                    display.borrow_mut().set_font(font_ref.clone());
                }
                if let Some(display) = self.inst_data.display_tooltip.as_ref() {
                    display.borrow_mut().set_font(font_ref);
                }
            }
        }
        if let Some(links) = self.combobox_links {
            if let Some(list_box) = self.find_child_by_id(links.list_box) {
                list_box.borrow_mut().set_font(font_for_children.clone());
            }
            if let Some(edit_box) = self.find_child_by_id(links.edit_box) {
                edit_box.borrow_mut().set_font(font_for_children);
            }
        }
        self.sync_listbox_content_top_inset();
    }

    /// Get window font
    pub fn get_font(&self) -> Option<&GameFont> {
        self.inst_data.font.as_ref()
    }

    /// Set highlight state
    pub fn set_hilite_state(&mut self, state: bool) {
        if state {
            self.inst_data.state |= WindowState::HILITED;
        } else {
            self.inst_data.state &= !WindowState::HILITED;
        }
    }

    /// Set draw offset for images
    pub fn set_draw_offset(&mut self, x: i32, y: i32) {
        self.inst_data.image_offset.x = x;
        self.inst_data.image_offset.y = y;
    }

    /// Get draw offset
    pub fn get_draw_offset(&self) -> (i32, i32) {
        (self.inst_data.image_offset.x, self.inst_data.image_offset.y)
    }

    /// Set enabled image for draw data at index
    pub fn set_enabled_image(&mut self, index: usize, image: Image) -> WindowResult<()> {
        if index >= MAX_DRAW_DATA {
            return Err(WindowError::InvalidParameter);
        }
        self.inst_data.enabled_draw_data[index].image = Some(image);
        Ok(())
    }

    /// Clear the image in an enabled draw-data slot.
    pub fn clear_enabled_image(&mut self, index: usize) -> WindowResult<()> {
        if index >= MAX_DRAW_DATA {
            return Err(WindowError::InvalidParameter);
        }
        self.inst_data.enabled_draw_data[index].image = None;
        Ok(())
    }

    /// Get enabled draw data for the specified index.
    pub fn get_enabled_draw_data(&self, index: usize) -> Option<WindowDrawData> {
        if index >= MAX_DRAW_DATA {
            return None;
        }
        Some(self.inst_data.enabled_draw_data[index].clone())
    }

    /// Get disabled draw data for the specified index.
    pub fn get_disabled_draw_data(&self, index: usize) -> Option<WindowDrawData> {
        if index >= MAX_DRAW_DATA {
            return None;
        }
        Some(self.inst_data.disabled_draw_data[index].clone())
    }

    /// Get hilite draw data for the specified index.
    pub fn get_hilite_draw_data(&self, index: usize) -> Option<WindowDrawData> {
        if index >= MAX_DRAW_DATA {
            return None;
        }
        Some(self.inst_data.hilite_draw_data[index].clone())
    }

    /// Get the enabled text color.
    pub fn get_enabled_text_color(&self) -> Color {
        self.inst_data.enabled_text.color
    }

    /// Get the enabled text border color.
    pub fn get_enabled_text_border_color(&self) -> Color {
        self.inst_data.enabled_text.border_color
    }

    /// Get the disabled text color.
    pub fn get_disabled_text_color(&self) -> Color {
        self.inst_data.disabled_text.color
    }

    /// Get the disabled text border color.
    pub fn get_disabled_text_border_color(&self) -> Color {
        self.inst_data.disabled_text.border_color
    }

    /// Get the IME composite text color.
    pub fn get_ime_composite_text_color(&self) -> Color {
        self.inst_data.ime_composite_text.color
    }

    /// Get the IME composite text border color.
    pub fn get_ime_composite_text_border_color(&self) -> Color {
        self.inst_data.ime_composite_text.border_color
    }

    /// Get the hilite text color.
    pub fn get_hilite_text_color(&self) -> Color {
        self.inst_data.hilite_text.color
    }

    /// Get the hilite text border color.
    pub fn get_hilite_text_border_color(&self) -> Color {
        self.inst_data.hilite_text.border_color
    }

    /// Show the window by clearing the hidden flag.
    pub fn show(&mut self) -> WindowResult<()> {
        self.set_hidden_status(false);
        Ok(())
    }

    /// Bring the window to the front of the z-order.
    pub fn bring_to_front(&mut self) -> WindowResult<()> {
        self.status |= WindowStatus::ACTIVE;
        Ok(())
    }

    /// Find a child control by name.
    pub fn find_child<T>(&self, _name: &str) -> Option<T> {
        None
    }

    /// Find a child window by its decorated name.
    pub fn find_child_window(&self, name: &str) -> Option<Rc<RefCell<GameWindow>>> {
        if self.inst_data.decorated_name.eq_ignore_ascii_case(name) {
            if let Some(parent) = self.get_parent() {
                for child_rc in parent.borrow().children() {
                    let matches = child_rc
                        .borrow()
                        .inst_data
                        .decorated_name
                        .eq_ignore_ascii_case(name);
                    if matches {
                        return Some(child_rc.clone());
                    }
                }
            }
        }
        for child_rc in &self.children {
            let matches = child_rc
                .borrow()
                .inst_data
                .decorated_name
                .eq_ignore_ascii_case(name);
            if matches {
                return Some(child_rc.clone());
            }
            if let Some(found) = child_rc.borrow().find_child_window(name) {
                return Some(found);
            }
        }
        None
    }

    /// Find a child window by window id.
    pub fn find_child_by_id(&self, id: WindowId) -> Option<Rc<RefCell<GameWindow>>> {
        self.find_child_by_id_with_lent(id, &[])
    }

    pub(crate) fn find_child_by_id_with_lent(
        &self,
        id: WindowId,
        lent: &[&mut GameWindow],
    ) -> Option<Rc<RefCell<GameWindow>>> {
        crate::gui::window_manager::lookup_window_chain(
            &self.children, 0, &|child| child.id == id, None, lent,
        )
    }

    /// Set enabled color for draw data at index
    pub fn set_enabled_color(&mut self, index: usize, color: Color) -> WindowResult<()> {
        if index >= MAX_DRAW_DATA {
            return Err(WindowError::InvalidParameter);
        }
        self.inst_data.enabled_draw_data[index].color = color;
        Ok(())
    }

    pub fn set_enabled_border_color(&mut self, index: usize, color: Color) -> WindowResult<()> {
        if index >= MAX_DRAW_DATA {
            return Err(WindowError::InvalidParameter);
        }
        self.inst_data.enabled_draw_data[index].border_color = color;
        Ok(())
    }

    pub fn set_enabled_draw_colors(
        &mut self,
        index: usize,
        color: Color,
        border_color: Color,
    ) -> WindowResult<()> {
        self.set_enabled_color(index, color)?;
        self.set_enabled_border_color(index, border_color)
    }

    pub fn set_disabled_color(&mut self, index: usize, color: Color) -> WindowResult<()> {
        if index >= MAX_DRAW_DATA {
            return Err(WindowError::InvalidParameter);
        }
        self.inst_data.disabled_draw_data[index].color = color;
        Ok(())
    }

    pub fn set_disabled_border_color(&mut self, index: usize, color: Color) -> WindowResult<()> {
        if index >= MAX_DRAW_DATA {
            return Err(WindowError::InvalidParameter);
        }
        self.inst_data.disabled_draw_data[index].border_color = color;
        Ok(())
    }

    pub fn set_disabled_draw_colors(
        &mut self,
        index: usize,
        color: Color,
        border_color: Color,
    ) -> WindowResult<()> {
        self.set_disabled_color(index, color)?;
        self.set_disabled_border_color(index, border_color)
    }

    pub fn set_hilite_color(&mut self, index: usize, color: Color) -> WindowResult<()> {
        if index >= MAX_DRAW_DATA {
            return Err(WindowError::InvalidParameter);
        }
        self.inst_data.hilite_draw_data[index].color = color;
        Ok(())
    }

    pub fn set_hilite_border_color(&mut self, index: usize, color: Color) -> WindowResult<()> {
        if index >= MAX_DRAW_DATA {
            return Err(WindowError::InvalidParameter);
        }
        self.inst_data.hilite_draw_data[index].border_color = color;
        Ok(())
    }

    pub fn set_hilite_draw_colors(
        &mut self,
        index: usize,
        color: Color,
        border_color: Color,
    ) -> WindowResult<()> {
        self.set_hilite_color(index, color)?;
        self.set_hilite_border_color(index, border_color)
    }

    /// Set text colors for enabled state
    pub fn set_enabled_text_colors(&mut self, color: Color, border_color: Color) {
        self.inst_data.enabled_text.color = color;
        self.inst_data.enabled_text.border_color = border_color;
        if let Some(links) = self.combobox_links {
            if let Some(list_box) = self.find_child_by_id(links.list_box) {
                list_box
                    .borrow_mut()
                    .set_enabled_text_colors(color, border_color);
            }
            if let Some(edit_box) = self.find_child_by_id(links.edit_box) {
                edit_box
                    .borrow_mut()
                    .set_enabled_text_colors(color, border_color);
            }
        }
    }

    /// Set text colors for disabled state
    pub fn set_disabled_text_colors(&mut self, color: Color, border_color: Color) {
        self.inst_data.disabled_text.color = color;
        self.inst_data.disabled_text.border_color = border_color;
        if let Some(links) = self.combobox_links {
            if let Some(list_box) = self.find_child_by_id(links.list_box) {
                list_box
                    .borrow_mut()
                    .set_disabled_text_colors(color, border_color);
            }
            if let Some(edit_box) = self.find_child_by_id(links.edit_box) {
                edit_box
                    .borrow_mut()
                    .set_disabled_text_colors(color, border_color);
            }
        }
    }

    /// Set text colors for hilite state
    pub fn set_hilite_text_colors(&mut self, color: Color, border_color: Color) {
        self.inst_data.hilite_text.color = color;
        self.inst_data.hilite_text.border_color = border_color;
        if let Some(links) = self.combobox_links {
            if let Some(list_box) = self.find_child_by_id(links.list_box) {
                list_box
                    .borrow_mut()
                    .set_hilite_text_colors(color, border_color);
            }
            if let Some(edit_box) = self.find_child_by_id(links.edit_box) {
                edit_box
                    .borrow_mut()
                    .set_hilite_text_colors(color, border_color);
            }
        }
    }

    /// Set text colors for IME composite state
    pub fn set_ime_composite_text_colors(&mut self, color: Color, border_color: Color) {
        self.inst_data.ime_composite_text.color = color;
        self.inst_data.ime_composite_text.border_color = border_color;
        if let Some(links) = self.combobox_links {
            if let Some(list_box) = self.find_child_by_id(links.list_box) {
                list_box
                    .borrow_mut()
                    .set_ime_composite_text_colors(color, border_color);
            }
            if let Some(edit_box) = self.find_child_by_id(links.edit_box) {
                edit_box
                    .borrow_mut()
                    .set_ime_composite_text_colors(color, border_color);
            }
        }
    }

    /// Get parent window
    pub fn get_parent(&self) -> Option<Rc<RefCell<GameWindow>>> {
        self.parent.as_ref()?.upgrade()
    }

    /// Set parent window.
    pub fn set_parent(&mut self, parent: Option<&Rc<RefCell<GameWindow>>>) {
        self.parent = parent.map(Rc::downgrade);
    }

    /// Get the window that receives gadget notifications from this window.
    pub fn get_owner(&self) -> Option<Rc<RefCell<GameWindow>>> {
        self.inst_data.owner.as_ref()?.upgrade()
    }

    /// Set the window that receives gadget notifications from this window.
    pub fn set_owner(&mut self, owner: Option<&Rc<RefCell<GameWindow>>>) {
        self.inst_data.owner = owner.map(Rc::downgrade);
        self.owner_is_self = false;
    }

    /// Set the window owner to this window, matching C++ winSetOwner(NULL).
    pub(crate) fn set_owner_self(&mut self, self_window: &Rc<RefCell<GameWindow>>) {
        self.inst_data.owner = Some(Rc::downgrade(self_window));
        self.owner_is_self = true;
    }

    /// Return whether this window's owner is itself.
    pub fn owner_is_self(&self) -> bool {
        self.owner_is_self
    }

    /// Set the layout this window belongs to.
    pub fn set_layout(&mut self, layout: Option<&Rc<RefCell<crate::gui::WindowLayout>>>) {
        self.layout = layout.map(Rc::downgrade);
    }

    /// Get the layout this window belongs to.
    pub fn get_layout(&self) -> Option<Rc<RefCell<crate::gui::WindowLayout>>> {
        self.layout.as_ref()?.upgrade()
    }

    /// Set the next window in this window's owning layout list.
    pub(crate) fn set_next_in_layout(&mut self, next: Option<&Rc<RefCell<GameWindow>>>) {
        self.next_in_layout = next.map(Rc::downgrade);
    }

    /// Set the previous window in this window's owning layout list.
    pub(crate) fn set_prev_in_layout(&mut self, prev: Option<&Rc<RefCell<GameWindow>>>) {
        self.prev_in_layout = prev.map(Rc::downgrade);
    }

    /// Get the next window in this window's owning layout list.
    pub(crate) fn get_next_in_layout(&self) -> Option<Rc<RefCell<GameWindow>>> {
        self.next_in_layout.as_ref()?.upgrade()
    }

    /// Get the previous window in this window's owning layout list.
    pub(crate) fn get_prev_in_layout(&self) -> Option<Rc<RefCell<GameWindow>>> {
        self.prev_in_layout.as_ref()?.upgrade()
    }

    /// Set the next window in this window's sibling list.
    pub(crate) fn set_next_sibling(&mut self, next: Option<&Rc<RefCell<GameWindow>>>) {
        self.next_sibling = next.map(Rc::downgrade);
    }

    /// Set the previous window in this window's sibling list.
    pub(crate) fn set_prev_sibling(&mut self, prev: Option<&Rc<RefCell<GameWindow>>>) {
        self.prev_sibling = prev.map(Rc::downgrade);
    }

    /// Get the next window in this window's sibling list.
    pub(crate) fn get_next_sibling(&self) -> Option<Rc<RefCell<GameWindow>>> {
        self.next_sibling.as_ref()?.upgrade()
    }

    /// Get the previous window in this window's sibling list.
    pub(crate) fn get_prev_sibling(&self) -> Option<Rc<RefCell<GameWindow>>> {
        self.prev_sibling.as_ref()?.upgrade()
    }

    /// Return the first leaf in this window's root branch.
    pub fn find_first_leaf(window: &Rc<RefCell<GameWindow>>) -> Rc<RefCell<GameWindow>> {
        let mut leaf = Self::root_of(window);
        loop {
            let child = leaf.borrow().children().first().cloned();
            if let Some(child) = child {
                leaf = child;
            } else {
                return leaf;
            }
        }
    }

    /// Return the last leaf in this window's root branch.
    pub fn find_last_leaf(window: &Rc<RefCell<GameWindow>>) -> Rc<RefCell<GameWindow>> {
        let mut leaf = Self::root_of(window);
        loop {
            let child = leaf.borrow().children().first().cloned();
            let Some(child) = child else {
                return leaf;
            };
            leaf = Self::last_sibling(child);
        }
    }

    /// Return the previous leaf in C++ tab traversal order.
    pub fn find_prev_leaf(window: &Rc<RefCell<GameWindow>>) -> Option<Rc<RefCell<GameWindow>>> {
        let mut leaf = window.clone();
        if let Some(prev) = leaf.borrow().get_prev_sibling() {
            return Some(Self::last_leaf_from(prev));
        }

        loop {
            let parent = leaf.borrow().get_parent();
            let Some(parent) = parent else {
                return Some(Self::find_last_leaf(&leaf));
            };
            leaf = parent;
            if leaf.borrow().get_parent().is_some() {
                if let Some(prev) = leaf.borrow().get_prev_sibling() {
                    return Some(Self::last_leaf_from(prev));
                }
            }
        }
    }

    /// Return the next leaf in C++ tab traversal order.
    pub fn find_next_leaf(window: &Rc<RefCell<GameWindow>>) -> Option<Rc<RefCell<GameWindow>>> {
        let mut leaf = window.clone();
        if let Some(next) = leaf.borrow().get_next_sibling() {
            return Self::first_leaf_from(next);
        }

        loop {
            let parent = leaf.borrow().get_parent();
            let Some(parent) = parent else {
                return Some(Self::find_first_leaf(&leaf));
            };
            leaf = parent;
            if leaf.borrow().get_parent().is_some() {
                if let Some(next) = leaf.borrow().get_next_sibling() {
                    return Self::first_leaf_from(next);
                }
            }
        }
    }

    pub(crate) fn root_of(window: &Rc<RefCell<GameWindow>>) -> Rc<RefCell<GameWindow>> {
        let mut root = window.clone();
        loop {
            let parent = root.borrow().get_parent();
            if let Some(parent) = parent {
                root = parent;
            } else {
                return root;
            }
        }
    }

    pub(crate) fn last_sibling(mut window: Rc<RefCell<GameWindow>>) -> Rc<RefCell<GameWindow>> {
        loop {
            let next = window.borrow().get_next_sibling();
            if let Some(next) = next {
                window = next;
            } else {
                return window;
            }
        }
    }

    pub(crate) fn first_leaf_from(
        mut leaf: Rc<RefCell<GameWindow>>,
    ) -> Option<Rc<RefCell<GameWindow>>> {
        loop {
            let leaf_borrow = leaf.borrow();
            if leaf_borrow.get_status().contains(WindowStatus::TAB_STOP) {
                drop(leaf_borrow);
                return Some(leaf);
            }
            let Some(child) = leaf_borrow.children().first().cloned() else {
                drop(leaf_borrow);
                return Some(leaf);
            };
            drop(leaf_borrow);
            leaf = child;
        }
    }

    pub(crate) fn last_leaf_from(mut leaf: Rc<RefCell<GameWindow>>) -> Rc<RefCell<GameWindow>> {
        loop {
            let child = {
                let leaf_borrow = leaf.borrow();
                if leaf_borrow.get_status().contains(WindowStatus::TAB_STOP) {
                    None
                } else {
                    leaf_borrow.children().first().cloned()
                }
            };
            let Some(child) = child else {
                return leaf;
            };
            leaf = Self::last_sibling(child);
        }
    }

    /// Add child window
    pub fn add_child(&mut self, child: Rc<RefCell<GameWindow>>) {
        self.children.insert(0, child);
        Self::sync_sibling_links(&self.children);
    }

    /// Remove child window
    pub fn remove_child(&mut self, child: &Rc<RefCell<GameWindow>>) {
        self.children.retain(|c| !Rc::ptr_eq(c, child));
        {
            let mut child = child.borrow_mut();
            child.parent = None;
            child.set_prev_sibling(None);
            child.set_next_sibling(None);
        }
        Self::sync_sibling_links(&self.children);
    }

    /// Get immutable slice of child windows
    pub fn children(&self) -> &[Rc<RefCell<GameWindow>>] {
        &self.children
    }

    /// Get mutable view of the child list
    pub fn children_mut(&mut self) -> &mut Vec<Rc<RefCell<GameWindow>>> {
        &mut self.children
    }

    /// Synchronize C++-style m_next/m_prev links for this window's child list.
    pub(crate) fn sync_child_sibling_links(&mut self) {
        Self::sync_sibling_links(&self.children);
    }

    pub(crate) fn sync_sibling_links(windows: &[Rc<RefCell<GameWindow>>]) {
        for (index, window) in windows.iter().enumerate() {
            let prev = index.checked_sub(1).and_then(|i| windows.get(i));
            let next = windows.get(index + 1);
            let mut window = window.borrow_mut();
            window.set_prev_sibling(prev);
            window.set_next_sibling(next);
        }
    }

    /// Check if a window is a child of this window
    pub fn is_child(&self, window: &GameWindow) -> bool {
        let mut parent = window.get_parent();
        while let Some(parent_rc) = parent {
            let parent_borrow = parent_rc.borrow();
            if std::ptr::eq(self, &*parent_borrow) {
                return true;
            }
            parent = parent_borrow.get_parent();
        }
        false
    }

    /// Check if a window is this window or any descendant.
    pub fn contains_descendant(&self, window: &GameWindow) -> bool {
        if std::ptr::eq(self, window) {
            return true;
        }
        for child_rc in &self.children {
            let child = child_rc.borrow();
            if child.contains_descendant(window) {
                return true;
            }
        }
        false
    }

    /// Get first child window
    pub fn get_first_child(&self) -> Option<Rc<RefCell<GameWindow>>> {
        self.children.first().cloned()
    }

    /// Get the decorated name from the instance data.
    pub fn get_name(&self) -> &str {
        &self.inst_data.decorated_name
    }

    /// Set the decorated name for lookup and debugging.
    pub fn set_name(&mut self, name: &str) {
        self.inst_data.decorated_name = name.to_string();
    }

    /// Replace the current status with an explicit value.
    pub fn set_status_exact(&mut self, status: WindowStatus) {
        self.status = status;
        self.inst_data.status = status;
        if let Some(widget) = &mut self.widget {
            widget.set_enabled(status.contains(WindowStatus::ENABLED));
            widget.set_visible(!status.contains(WindowStatus::HIDDEN));
        }
    }

    /// Mutable access to instance data for script loading.
    pub fn instance_data_mut(&mut self) -> &mut WindowInstanceData {
        &mut self.inst_data
    }

    /// Immutable access to instance data for script loading.
    pub fn instance_data(&self) -> &WindowInstanceData {
        &self.inst_data
    }

    /// C++ GadgetCheckLikeButtonSetVisualCheck (GadgetPushButton.cpp:474-502):
    /// set or clear the pushed/selected visual state of a check-like button.
    /// This is ONLY visual — no button-selected messages are sent. The control
    /// bar re-applies it every frame from command availability, so the bit must
    /// live on the window instance data where the W3D push-button draw keys
    /// `Cameo_push` off `WIN_STATE_SELECTED`.
    pub fn set_check_like_visual_check(&mut self, checked: bool) {
        self.inst_data.state.set(WindowState::SELECTED, checked);
    }

    pub fn set_video_buffer(&mut self, buffer: Option<VideoBufferHandle>) {
        self.inst_data.video_buffer = buffer;
    }

    pub fn video_buffer(&self) -> Option<VideoBufferHandle> {
        self.inst_data.video_buffer.clone()
    }

    pub(crate) fn ensure_display_text(&mut self) -> Option<DisplayStringHandle> {
        if self.inst_data.display_text.is_none() {
            let handle = {
                let mut manager = get_display_string_manager();
                manager.new_display_string()
            };
            if let Some(font_desc) = self.inst_data.font.as_ref().map(GameFont::to_font_desc) {
                let font_ref = {
                    let font_library = get_font_library();
                    let mut guard = match font_library.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    guard.get_font(&font_desc).ok()
                };
                if let Some(font_ref) = font_ref {
                    handle.borrow_mut().set_font(font_ref);
                }
            }
            self.inst_data.display_text = Some(handle);
        }
        self.inst_data.display_text.clone()
    }

    pub(crate) fn ensure_display_tooltip(&mut self) -> Option<DisplayStringHandle> {
        if self.inst_data.display_tooltip.is_none() {
            let handle = {
                let mut manager = get_display_string_manager();
                manager.new_display_string()
            };
            if let Some(font_desc) = self.inst_data.font.as_ref().map(GameFont::to_font_desc) {
                let font_ref = {
                    let font_library = get_font_library();
                    let mut guard = match font_library.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    guard.get_font(&font_desc).ok()
                };
                if let Some(font_ref) = font_ref {
                    handle.borrow_mut().set_font(font_ref);
                }
            }
            self.inst_data.display_tooltip = Some(handle);
        }
        self.inst_data.display_tooltip.clone()
    }

    /// Attach a gadget widget to this window.
    pub fn set_widget(&mut self, widget: WindowWidget) {
        self.widget = Some(widget);
        self.sync_listbox_content_top_inset();
    }

    pub fn widget(&self) -> Option<&WindowWidget> {
        self.widget.as_ref()
    }

    pub fn widget_mut(&mut self) -> Option<&mut WindowWidget> {
        self.widget.as_mut()
    }

    pub(crate) fn set_combobox_links(&mut self, links: ComboBoxLinks) {
        self.combobox_links = Some(links);
    }

    pub(crate) fn combobox_links(&self) -> Option<ComboBoxLinks> {
        self.combobox_links
    }

    pub(crate) fn set_listbox_links(&mut self, links: ListBoxLinks) {
        self.listbox_links = Some(links);
    }

    pub(crate) fn listbox_links(&self) -> Option<ListBoxLinks> {
        self.listbox_links
    }

    pub(crate) fn set_slider_thumb(&mut self, thumb: WindowId) {
        self.slider_thumb = Some(thumb);
    }

    pub(crate) fn slider_thumb(&self) -> Option<WindowId> {
        self.slider_thumb
    }

    pub fn static_text_mut(&mut self) -> Option<&mut StaticText> {
        match self.widget.as_mut() {
            Some(WindowWidget::StaticText(widget)) => Some(widget),
            _ => None,
        }
    }

    pub fn text_entry_mut(&mut self) -> Option<&mut TextEntry> {
        match self.widget.as_mut() {
            Some(WindowWidget::TextEntry(widget)) => Some(widget),
            _ => None,
        }
    }

    pub fn list_box_mut(&mut self) -> Option<&mut ListBox> {
        match self.widget.as_mut() {
            Some(WindowWidget::ListBox(widget)) => Some(widget),
            _ => None,
        }
    }

    pub fn list_box_selection_result(&self) -> Option<ListBoxSelectionResult> {
        let Some(WindowWidget::ListBox(listbox)) = self.widget.as_ref() else {
            return None;
        };
        let mut result = ListBoxSelectionResult::default();
        match listbox.get_selection() {
            ListBoxSelection::Single(index) => {
                result.single = index;
                result.multiple.clear();
            }
            ListBoxSelection::Multiple(indices) => {
                result.single = -1;
                result.multiple = indices;
            }
        }
        Some(result)
    }

    pub(crate) fn sync_listbox_content_top_inset(&mut self) {
        let Some(WindowWidget::ListBox(listbox)) = self.widget.as_mut() else {
            return;
        };
        let one_line = self.status.contains(WindowStatus::ONE_LINE);
        let (font_height, average_width) = self.inst_data.font.as_ref().map_or_else(
            || (listbox.item_height(), 8),
            |font| {
                // C++ computeTotalHeight uses the glyph cell height and
                // DisplayString wrapping. The WND value is in points.
                let height = {
                    let font_library = crate::gui::font::get_font_library();
                    let mut guard = match font_library.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    guard.get_font(&font.to_font_desc())
                }
                .map(|resolved| resolved.height)
                    .unwrap_or_else(|_| crate::gui::font::font_pixel_size(font.size));
                let average_width = ((font.size as f32 * 0.6).round() as i32).max(1) as u32;
                (height.max(1) as u32, average_width)
            },
        );
        let inset = if self.inst_data.text.is_empty() {
            0
        } else if self.inst_data.font.is_some() {
            font_height.saturating_add(1)
        } else {
            13
        };
        listbox.set_content_top_inset(inset);
        listbox.set_wrap_metrics(one_line, font_height, average_width);
    }

    pub fn combo_box_mut(&mut self) -> Option<&mut ComboBox> {
        match self.widget.as_mut() {
            Some(WindowWidget::ComboBox(widget)) => Some(widget),
            _ => None,
        }
    }

    pub fn set_combo_box_selected(
        &mut self,
        index: usize,
        dont_hide: bool,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let Some(WindowWidget::ComboBox(combo)) = self.widget.as_mut() else {
            return;
        };
        if dont_hide {
            combo.set_dont_hide_next(true);
        }
        let _ = combo.select_index(index);
        if let Some(links) = self.combobox_links {
            if let Some(edit_box) = self.find_child_by_id(links.edit_box) {
                self.sync_combobox_edit_box(&edit_box);
            }
            if let Some(list_box) = self.find_child_by_id(links.list_box) {
                self.sync_combobox_listbox(&list_box, effects);
            }
        }
    }

    pub(crate) fn hide_combobox_list(
        &mut self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let Some(links) = self.combobox_links else {
            return;
        };
        let Some(list_box) = self.find_child_by_id_with_lent(links.list_box, &effects.lent_windows) else {
            return;
        };
        if effects.with_window_mut(&list_box, |window| window.is_hidden()) {
            return;
        }
        effects.with_manager(|manager, effects| {
            let mut lent: Vec<&mut GameWindow> = effects.lent_windows.iter_mut().map(|window| &mut **window).collect();
            let _ = manager.hide_window_with_lent(&list_box, true, Some(self), &mut lent);
        });
        if let Some(WindowWidget::ComboBox(combo)) = self.widget.as_mut() {
            combo.close();
        }
        if let Some(edit_box) = self.find_child_by_id_with_lent(links.edit_box, &effects.lent_windows) {
            let base_height = effects.with_window_mut(&edit_box, |window| window.get_size().1);
            let (width, _) = self.get_size();
            let _ = self.set_size(width, base_height, effects);
        }
    }

    pub(crate) fn claim_combobox_lone_window(
        &mut self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        effects.with_manager(|manager, effects| {
            let window = manager
                .win_get_window_from_id_with_loans(None, self.id, Some(self), &effects.lent_windows)
                .expect("combo box must belong to the receiving manager");
            manager.set_lone_window_with_selected(Some(&window), effects, Some(self));
        });
    }

    pub(crate) fn toggle_combobox_dropdown(
        &mut self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let Some(links) = self.combobox_links else {
            return;
        };
        let Some(list_box) = self.find_child_by_id_with_lent(links.list_box, &effects.lent_windows) else {
            return;
        };
        if let Some(WindowWidget::ComboBox(combo)) = self.widget.as_mut() {
            combo.set_dont_hide_next(false);
        }
        self.claim_combobox_lone_window(effects);
        let is_hidden = effects.with_window_mut(&list_box, |window| window.is_hidden());
        if is_hidden {
            self.sync_combobox_listbox(&list_box, effects);
            self.resize_combobox_listbox(&list_box, effects);
            let list_height = list_box.borrow().get_size().1;
            if let Some(edit_box) = self.find_child_by_id_with_lent(links.edit_box, &effects.lent_windows) {
                let base_height = effects.with_window_mut(&edit_box, |window| window.get_size().1);
                let (width, _) = self.get_size();
                let _ = self.set_size(width, base_height + list_height, effects);
            }
            effects.with_manager(|manager, effects| {
                let mut lent: Vec<&mut GameWindow> = effects.lent_windows.iter_mut().map(|window| &mut **window).collect();
                let _ = manager.hide_window_with_lent(&list_box, false, Some(self), &mut lent);
            });
            if let Some(WindowWidget::ComboBox(combo)) = self.widget.as_mut() {
                combo.open();
            }
        } else {
            self.hide_combobox_list(effects);
        }
    }

    pub(crate) fn set_combobox_editable(&mut self, editable: bool) {
        if let Some(WindowWidget::ComboBox(combo)) = self.widget.as_mut() {
            combo.set_editable(editable);
        }
        let Some(links) = self.combobox_links else {
            return;
        };
        let Some(edit_box) = self.find_child_by_id(links.edit_box) else {
            return;
        };
        if editable {
            let _ = edit_box.borrow_mut().clear_status(WindowStatus::NO_INPUT);
        } else {
            let _ = edit_box.borrow_mut().set_status(WindowStatus::NO_INPUT);
        }
    }

    pub(crate) fn set_combobox_validation_flags(
        &mut self,
        ascii_only: Option<bool>,
        letters_and_numbers: Option<bool>,
    ) {
        let mut ascii = false;
        let mut alnum = false;
        if let Some(WindowWidget::ComboBox(combo)) = self.widget.as_mut() {
            if let Some(value) = ascii_only {
                combo.set_ascii_only(value);
            }
            if let Some(value) = letters_and_numbers {
                combo.set_letters_and_numbers(value);
            }
            ascii = combo.ascii_only();
            alnum = combo.letters_and_numbers();
        }
        let mode = if alnum {
            ValidationMode::AlphanumericOnly
        } else if ascii {
            ValidationMode::AsciiOnly
        } else {
            ValidationMode::None
        };
        if let Some(links) = self.combobox_links {
            if let Some(edit_box) = self.find_child_by_id(links.edit_box) {
                if let Some(WindowWidget::TextEntry(entry)) = edit_box.borrow_mut().widget_mut() {
                    entry.set_validation(mode);
                }
            }
        }
    }

    pub(crate) fn handle_combobox_list_selection(
        &mut self,
        links: ComboBoxLinks,
        list_box: &Rc<RefCell<GameWindow>>,
        selected: i32,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> WindowMsgHandled {
        let dont_hide = if let Some(WindowWidget::ComboBox(combo)) = self.widget.as_mut() {
            if selected < 0 {
                combo.clear_selection();
            } else {
                let _ = combo.select_index(selected as usize);
            }
            combo.take_dont_hide_next()
        } else {
            false
        };

        if selected >= 0 {
            if let Some(edit_box) = self.find_child_by_id_with_lent(links.edit_box, &effects.lent_windows) {
                let selected_text_and_color =
                    effects.with_window_mut(list_box, |window| match window.widget() {
                        Some(WindowWidget::ListBox(listbox)) => {
                            Some(listbox.get_text_and_color(selected, 0))
                        }
                        _ => None,
                    });
                if let Some(text_and_color) = selected_text_and_color {
                    if let Some(WindowWidget::TextEntry(entry)) = edit_box.borrow_mut().widget_mut()
                    {
                        entry.set_text_color(Some(gadget_color_from_shell_color(
                            text_and_color.color,
                        )));
                        entry.set_text(text_and_color.text);
                    }
                } else {
                    self.sync_combobox_edit_box(&edit_box);
                }
            }
        }

        if !dont_hide {
            self.hide_combobox_list(effects);
        }

        if selected >= 0 && !self.owner_is_self {
            if let Some(owner) = self.get_owner() {
                let id = self.id;
                effects.with_lent_window(self, |effects| {
                    let _ = effects.send_system_message_to_rc(
                        &owner, WindowMessage::User(GCM_SELECTED), id as WindowMsgData, 0,
                    );
                });
            }
        }

        WindowMsgHandled::Handled
    }

    pub fn check_box_mut(&mut self) -> Option<&mut CheckBox> {
        match self.widget.as_mut() {
            Some(WindowWidget::CheckBox(widget)) => Some(widget),
            _ => None,
        }
    }

    pub fn gadget_check_box_set_checked(
        &mut self,
        checked: bool,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> WindowMsgHandled {
        let Some(WindowWidget::CheckBox(checkbox)) = self.widget.as_mut() else {
            return WindowMsgHandled::Ignored;
        };

        checkbox.set_checked(checked);
        self.sync_state_from_widget();
        self.notify_owner_gadget_selected(effects);
        WindowMsgHandled::Handled
    }

    pub fn gadget_check_box_toggle(
        &mut self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> WindowMsgHandled {
        let Some(WindowWidget::CheckBox(checkbox)) = self.widget.as_mut() else {
            return WindowMsgHandled::Ignored;
        };

        checkbox.toggle();
        self.sync_state_from_widget();
        self.notify_owner_gadget_selected(effects);
        WindowMsgHandled::Handled
    }

    pub(crate) fn notify_owner_gadget_selected(
        &mut self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        if self.owner_is_self {
            let _ = self.send_system_message(
                WindowMessage::GadgetSelected,
                self.id as WindowMsgData,
                0,
                effects,
            );
        } else if let Some(owner) = self.get_owner() {
            let id = self.id;
            effects.with_lent_window(self, |effects| {
                let _ = effects.send_system_message_to_rc(
                    &owner,
                    WindowMessage::GadgetSelected,
                    id as WindowMsgData,
                    0,
                );
            });
        }
    }

    pub fn progress_bar_mut(&mut self) -> Option<&mut ProgressBar> {
        match self.widget.as_mut() {
            Some(WindowWidget::ProgressBar(widget)) => Some(widget),
            _ => None,
        }
    }

    pub fn horizontal_slider_mut(&mut self) -> Option<&mut HorizontalSlider> {
        match self.widget.as_mut() {
            Some(WindowWidget::HorizontalSlider(widget)) => Some(widget),
            _ => None,
        }
    }

    pub fn vertical_slider_mut(&mut self) -> Option<&mut VerticalSlider> {
        match self.widget.as_mut() {
            Some(WindowWidget::VerticalSlider(widget)) => Some(widget),
            _ => None,
        }
    }

    pub(crate) fn set_slider_thumb_hilite_state(&mut self, state: bool) {
        let Some(thumb_id) = self.slider_thumb else {
            return;
        };
        if let Some(thumb) = self.find_child_by_id(thumb_id) {
            if matches!(thumb.borrow().widget(), Some(WindowWidget::PushButton(_))) {
                thumb.borrow_mut().set_hilite_state(state);
            }
        }
    }

    /// Set user data
    pub fn set_user_data<T: 'static>(&mut self, data: T) {
        self.user_data = Some(Box::new(data));
    }

    /// Get user data
    pub fn get_user_data<T: 'static>(&self) -> Option<&T> {
        self.user_data.as_ref()?.downcast_ref::<T>()
    }

    pub fn get_user_data_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.user_data.as_mut()?.downcast_mut::<T>()
    }

    /// Set GUI-editor-only metadata for this window.
    pub fn set_edit_data(&mut self, edit_data: Option<GameWindowEditData>) {
        self.edit_data = edit_data;
    }

    /// Get GUI-editor-only metadata for this window.
    pub fn get_edit_data(&self) -> Option<&GameWindowEditData> {
        self.edit_data.as_ref()
    }

    /// Get mutable GUI-editor-only metadata for this window.
    pub fn get_edit_data_mut(&mut self) -> Option<&mut GameWindowEditData> {
        self.edit_data.as_mut()
    }

    /// Set draw callback
    pub fn set_draw_callback<F>(&mut self, callback: F)
    where
        F: Fn(
                &GameWindow,
                &WindowInstanceData,
                &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
            ) + 'static,
    {
        self.callbacks.owned_radar_draw = false;
        self.callbacks.draw = Some(Box::new(callback));
    }

    pub fn set_radar_draw_callback(&mut self) {
        self.set_draw_callback(crate::gui::w3d_gadget_draw::w3d_left_hud_draw);
        self.callbacks.owned_radar_draw = true;
    }

    /// Alternate renderers must leave replaced LeftHUD callbacks with WND.
    pub fn has_radar_draw_callback(&self) -> bool {
        self.callbacks.owned_radar_draw
    }

    pub(crate) fn draw_with_radar(
        &self,
        mut context: Option<&mut crate::gui::w3d_gadget_draw::RadarDrawContext<'_>>,
        draw_context: &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
    ) {
        if self.callbacks.owned_radar_draw && !self.is_hidden() {
            if let Some(context) = context {
                crate::gui::w3d_gadget_draw::w3d_left_hud_draw_with_radar(
                    self,
                    &self.inst_data,
                    context,
                    draw_context,
                );
                return;
            }
        }
        self.draw(draw_context);
    }

    /// Get draw callback.
    pub fn get_draw_callback(
        &self,
    ) -> Option<
        &dyn Fn(
            &GameWindow,
            &WindowInstanceData,
            &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
        ),
    > {
        self.callbacks.draw.as_deref()
    }

    /// Reset draw callback to the legacy default handler.
    pub fn reset_draw_callback(&mut self) {
        self.callbacks.owned_radar_draw = false;
        self.callbacks.draw = Some(Box::new(legacy_default_draw_callback));
    }

    /// Set input callback
    pub fn set_input_callback<F>(&mut self, callback: F)
    where
        F: Fn(&mut GameWindow, WindowMessage, WindowMsgData, WindowMsgData) -> WindowMsgHandled
            + 'static,
    {
        self.set_input_callback_definition(Rc::new(callback));
    }

    /// Install an immutable callback definition without another wrapper.
    pub(crate) fn set_input_callback_definition(&mut self, callback: InputCallback) {
        self.callbacks.input = Some(callback);
        self.callbacks.input_with_message_sink = None;
    }

    pub fn set_input_callback_with_message_sink<F>(&mut self, callback: F)
    where
        F: for<'a> Fn(
                &mut GameWindow,
                WindowMessage,
                WindowMsgData,
                WindowMsgData,
                &mut crate::gui::game_window::WindowEventEffects<'a>,
            ) -> WindowMsgHandled
            + 'static,
    {
        self.set_input_callback_with_message_sink_definition(Rc::new(callback));
    }

    /// Install an immutable callback definition without another wrapper.
    pub(crate) fn set_input_callback_with_message_sink_definition(
        &mut self,
        callback: crate::gui::game_window::InputCallbackWithMessageSink,
    ) {
        self.callbacks.input_with_message_sink = Some(callback);
        self.callbacks.input = None;
    }

    /// Get input callback.
    pub fn get_input_callback(&self) -> Option<InputCallback> {
        self.callbacks.input.clone()
    }

    /// Reset input callback to the default handler.
    pub fn reset_input_callback(&mut self) {
        self.callbacks.input = Some(Rc::new(default_input_callback));
        self.callbacks.input_with_message_sink = None;
    }

    /// Set system callback
    pub fn set_system_callback<F>(&mut self, callback: F)
    where
        F: Fn(&mut GameWindow, WindowMessage, WindowMsgData, WindowMsgData) -> WindowMsgHandled
            + 'static,
    {
        self.set_system_callback_definition(Rc::new(callback));
    }

    /// Install an immutable callback definition without another wrapper.
    pub(crate) fn set_system_callback_definition(&mut self, callback: SystemCallback) {
        self.callbacks.system = Some(callback);
        self.callbacks.system_with_message_sink = None;
        self.callbacks.control_bar_system = false;
        self.callbacks.control_bar_observer_system = false;
        self.callbacks.options_menu_system = false;
        self.callbacks.main_menu_system = false;
        self.callbacks.quit_menu_system = false;
        self.callbacks.replay_menu_system = false;
        self.callbacks.passes_messages_to_parent = false;
        self.callbacks.passes_buttons_to_parent = false;
    }

    /// Set the synchronous callback used when the driving message pass supplies
    /// its receiving stream emission buffer.
    pub fn set_system_callback_with_message_sink<F>(&mut self, callback: F)
    where
        F: for<'a> Fn(
                &mut GameWindow,
                WindowMessage,
                WindowMsgData,
                WindowMsgData,
                &mut crate::gui::game_window::WindowEventEffects<'a>,
            ) -> WindowMsgHandled
            + 'static,
    {
        self.set_system_callback_with_message_sink_definition(Rc::new(callback));
    }

    /// Install an immutable callback definition without another wrapper.
    pub(crate) fn set_system_callback_with_message_sink_definition(
        &mut self,
        callback: crate::gui::game_window::SystemCallbackWithMessageSink,
    ) {
        self.callbacks.system_with_message_sink = Some(callback);
        self.callbacks.system = None;
        self.callbacks.control_bar_system = false;
        self.callbacks.control_bar_observer_system = false;
        self.callbacks.options_menu_system = false;
        self.callbacks.main_menu_system = false;
        self.callbacks.quit_menu_system = false;
        self.callbacks.replay_menu_system = false;
        self.callbacks.passes_messages_to_parent = false;
        self.callbacks.passes_buttons_to_parent = false;
    }

    /// Get system callback.
    pub fn get_system_callback(&self) -> Option<SystemCallback> {
        self.callbacks.system.clone()
    }

    /// Reset system callback to the default handler.
    pub fn reset_system_callback(&mut self) {
        self.callbacks.system = Some(Rc::new(default_system_callback));
        self.callbacks.system_with_message_sink = None;
        self.callbacks.control_bar_system = false;
        self.callbacks.control_bar_observer_system = false;
        self.callbacks.options_menu_system = false;
        self.callbacks.main_menu_system = false;
        self.callbacks.quit_menu_system = false;
        self.callbacks.replay_menu_system = false;
        self.callbacks.passes_messages_to_parent = false;
        self.callbacks.passes_buttons_to_parent = false;
    }

    /// Set tooltip callback
    pub fn set_tooltip_callback<F>(&mut self, callback: F)
    where
        F: Fn(&GameWindow, &WindowInstanceData, u32, &mut crate::input::Mouse) + 'static,
    {
        self.callbacks.owned_control_bar_tooltip = false;
        self.callbacks.tooltip = Some(Box::new(callback));
    }

    /// Typed role for the receiving ControlBar's command tooltip.
    pub fn set_control_bar_tooltip_callback<F>(&mut self, callback: F)
    where
        F: Fn(&GameWindow, &WindowInstanceData, u32, &mut crate::input::Mouse) + 'static,
    {
        self.set_tooltip_callback(callback);
        self.callbacks.owned_control_bar_tooltip = true;
    }
    /// The actual ControlBar recipient formats this tooltip during native
    /// hover dispatch. No stored callback may select another client's state.
    pub(crate) fn mark_control_bar_tooltip(&mut self) {
        self.callbacks.owned_control_bar_tooltip = true;
        self.callbacks.tooltip = None;
    }
    pub(crate) fn has_owned_control_bar_tooltip(&self) -> bool {
        self.callbacks.owned_control_bar_tooltip
    }

    /// Get tooltip callback.
    pub fn get_tooltip_callback(
        &self,
    ) -> Option<&dyn Fn(&GameWindow, &WindowInstanceData, u32, &mut crate::input::Mouse)> {
        self.callbacks.tooltip.as_deref()
    }

    /// Clear tooltip callback.
    pub fn clear_tooltip_callback(&mut self) {
        self.callbacks.owned_control_bar_tooltip = false;
        self.callbacks.tooltip = None;
    }

    /// Set input, draw, and tooltip callbacks in one operation, like C++ winSetCallbacks.
    pub fn set_callbacks(
        &mut self,
        input: Option<InputCallback>,
        draw: Option<DrawCallback>,
        tooltip: Option<TooltipCallback>,
    ) {
        self.callbacks.input = input.or_else(|| Some(Rc::new(default_input_callback)));
        self.callbacks.input_with_message_sink = None;
        self.callbacks.owned_radar_draw = false;
        self.callbacks.draw = draw.or_else(|| Some(Box::new(legacy_default_draw_callback)));
        self.callbacks.owned_control_bar_tooltip = false;
        self.callbacks.tooltip = tooltip;
    }

    /// Draw the window
    pub fn draw(&self, draw_context: &mut crate::gui::window_draw_context::WindowDrawContext<'_>) {
        if !self.is_hidden() {
            if let Some(draw_callback) = &self.callbacks.draw {
                draw_callback(self, &self.inst_data, draw_context);
            }
        }
    }

    /// Send input message to window.
    ///
    /// C++ `GameWindowManager::winSendInputMsg` (GameWindowManager.cpp) rejects
    /// only `WIN_STATUS_DESTROYED` (except `GWM_DESTROY`). Hidden, disabled, and
    /// `NO_INPUT` are hit-test filters, not send-time drops — grab/captor/focus
    /// can still deliver input to those windows.
    pub fn send_input_message(
        &mut self,
        msg: WindowMessage,
        data1: WindowMsgData,
        data2: WindowMsgData,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> WindowMsgHandled {
        self.send_input_message_with_message_sink(msg, data1, data2, false, effects, None)
    }

    /// The selected native ControlBar notification is delivered after the
    /// sender RefMut ends, before window-manager routing can continue.
    pub(crate) fn send_input_with_control_bar_notification(
        &mut self,
        msg: WindowMessage,
        data1: WindowMsgData,
        data2: WindowMsgData,
        owned_options: bool,
        owned_replay: bool,
        owned_restart: bool,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
        mut pending_control_bar_clicks: Option<&mut Vec<crate::helpers::LiveControlBarClick>>,
    ) -> (WindowMsgHandled, Option<ControlBarNotification>) {
        if msg != WindowMessage::Destroy && self.status.contains(WindowStatus::DESTROYED) {
            return (WindowMsgHandled::Ignored, None);
        }
        if let Some(callback) = self.callbacks.input_with_message_sink.clone() {
            let result = callback(self, msg, data1, data2, effects)
                .deliver_focus_response(msg, data2, effects);
            if !result.is_ignored() {
                return (result, None);
            }
        } else if let Some(callback) = self.callbacks.input.clone() {
            let result =
                callback(self, msg, data1, data2).deliver_focus_response(msg, data2, effects);
            if !result.is_ignored() {
                return (result, None);
            }
        }
        let mut notification = None;
        let result = self.handle_widget_input_phase(
            msg,
            data1,
            data2,
            true,
            owned_options,
            owned_replay,
            owned_restart,
            &mut notification,
            effects,
            pending_control_bar_clicks,
        );
        (result, notification)
    }
    pub(crate) fn mark_button_forwarding_callback(&mut self) {
        self.callbacks.passes_buttons_to_parent = true;
    }

    pub(crate) fn mark_parent_forwarding_callback(&mut self) {
        self.callbacks.passes_messages_to_parent = true;
    }

    pub(crate) fn mark_replay_menu_system_callback(&mut self) {
        self.callbacks.replay_menu_system = true;
    }
    pub(crate) fn mark_quit_menu_system_callback(&mut self) {
        self.callbacks.quit_menu_system = true;
    }
    pub(crate) fn mark_main_menu_system_callback(&mut self) {
        self.callbacks.main_menu_system = true;
    }
    pub(crate) fn mark_options_menu_system_callback(&mut self) {
        self.callbacks.options_menu_system = true;
    }
    pub(crate) fn mark_control_bar_observer_system_callback(&mut self) {
        self.callbacks.control_bar_observer_system = true;
    }
    pub(crate) fn mark_control_bar_system_callback(&mut self) {
        self.callbacks.control_bar_system = true;
    }

    /// Send input after legacy window-manager routing has already selected the target.
    pub fn send_routed_input_message(
        &mut self,
        msg: WindowMessage,
        data1: WindowMsgData,
        data2: WindowMsgData,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> WindowMsgHandled {
        self.send_input_message_with_message_sink(msg, data1, data2, false, effects, None)
    }

    /// Send system message to window
    pub fn send_system_message(
        &mut self,
        msg: WindowMessage,
        data1: WindowMsgData,
        data2: WindowMsgData,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> WindowMsgHandled {
        self.send_system_message_with_message_sink(msg, data1, data2, effects, None)
    }

    pub(crate) fn send_system_message_with_message_sink(
        &mut self,
        msg: WindowMessage,
        data1: WindowMsgData,
        data2: WindowMsgData,
        emitted_messages: &mut crate::gui::game_window::WindowEventEffects<'_>,
        pending_control_bar_clicks: Option<&mut Vec<crate::helpers::LiveControlBarClick>>,
    ) -> WindowMsgHandled {
        if msg != WindowMessage::Destroy && self.status.contains(WindowStatus::DESTROYED) {
            return WindowMsgHandled::Ignored;
        }
        if let Some(callback) = self.callbacks.system_with_message_sink.clone() {
            let result = callback(self, msg, data1, data2, emitted_messages)
                .deliver_focus_response(msg, data2, emitted_messages);
            if result.is_ignored() {
                self.handle_widget_system(msg, data1, data2, emitted_messages)
            } else {
                result
            }
        } else {
            if let Some(callback) = self.callbacks.system.clone() {
                let result = callback(self, msg, data1, data2).deliver_focus_response(
                    msg,
                    data2,
                    emitted_messages,
                );
                if !result.is_ignored() {
                    return result;
                }
            }
            self.handle_widget_system(msg, data1, data2, emitted_messages)
        }
    }
}

#[cfg(test)]
mod send_input_gate_tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn send_input_message_rejects_only_destroyed_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let mut window = GameWindow::new();
        let seen = Rc::new(RefCell::new(0u32));
        {
            let seen = Rc::clone(&seen);
            window.set_input_callback(move |_, _, _, _| {
                *seen.borrow_mut() += 1;
                WindowMsgHandled::Handled
            });
        }

        window.hide_without_manager_side_effects(true).unwrap();
        window.enable(false).unwrap();
        let _ = window.set_status(WindowStatus::NO_INPUT);
        assert_eq!(
            window.test_send_input_message(WindowMessage::LeftDown, 0, 0),
            WindowMsgHandled::Handled
        );
        assert_eq!(*seen.borrow(), 1);

        window.set_status_exact(WindowStatus::DESTROYED);
        assert_eq!(
            window.test_send_input_message(WindowMessage::LeftDown, 0, 0),
            WindowMsgHandled::Ignored
        );
        assert_eq!(*seen.borrow(), 1);
        assert_eq!(
            window.test_send_input_message(WindowMessage::Destroy, 0, 0),
            WindowMsgHandled::Handled
        );
        assert_eq!(*seen.borrow(), 2);
    }
}

#[cfg(test)]
mod mutable_callback_borrow_tests {
    use super::*;

    #[test]
    fn system_callback_can_replace_itself_and_reenter_the_same_window() {
        crate::test_support::ensure_ambient_host();
        let mut window = GameWindow::new();
        window.set_user_data(Vec::<u32>::new());
        window.set_system_callback(|window, message, _, _| {
            assert_eq!(message, WindowMessage::Create);
            window.get_user_data_mut::<Vec<u32>>().unwrap().push(1);
            window.set_system_callback(|window, message, _, _| {
                assert_eq!(message, WindowMessage::Destroy);
                window.get_user_data_mut::<Vec<u32>>().unwrap().push(2);
                WindowMsgHandled::Handled
            });
            assert_eq!(
                window.test_send_system_message(WindowMessage::Destroy, 0, 0),
                WindowMsgHandled::Handled
            );
            window.get_user_data_mut::<Vec<u32>>().unwrap().push(3);
            WindowMsgHandled::Handled
        });
        assert_eq!(
            window.test_send_system_message(WindowMessage::Create, 0, 0),
            WindowMsgHandled::Handled
        );
        assert_eq!(window.get_user_data::<Vec<u32>>().unwrap(), &[1, 2, 3]);
    }
}


impl GameWindow {
    /// Test helper: stack-owned WindowEventEffects for system messages.
    pub fn test_send_system_message(
        &mut self,
        msg: WindowMessage,
        data1: WindowMsgData,
        data2: WindowMsgData,
    ) -> WindowMsgHandled {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.send_system_message(msg, data1, data2, effects)
        })
    }

    pub fn test_send_input_message(
        &mut self,
        msg: WindowMessage,
        data1: WindowMsgData,
        data2: WindowMsgData,
    ) -> WindowMsgHandled {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.send_input_message(msg, data1, data2, effects)
        })
    }

    pub fn test_send_routed_input_message(
        &mut self,
        msg: WindowMessage,
        data1: WindowMsgData,
        data2: WindowMsgData,
    ) -> WindowMsgHandled {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.send_routed_input_message(msg, data1, data2, effects)
        })
    }

    pub fn test_set_size(&mut self, width: i32, height: i32) -> WindowResult<()> {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.set_size(width, height, effects)
        })
    }

    pub fn test_show_tab_pane(&mut self, index: usize) {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.show_tab_pane(index, effects);
        });
    }

    pub fn test_update_listbox_scrollbar(&mut self) {
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            self.update_listbox_scrollbar(effects);
        });
    }
}
