//! Split from `gui/game_window.rs` for module-size parity.
//! Observable window behavior is unchanged.

use super::prelude::*;

impl GameWindow {
    pub(crate) fn sync_combobox_listbox(
        &mut self,
        list_box: &Rc<RefCell<GameWindow>>,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let Some(WindowWidget::ComboBox(combo)) = self.widget.as_ref() else {
            return;
        };
        let mut list_box_guard = list_box.borrow_mut();
        let Some(WindowWidget::ListBox(listbox)) = list_box_guard.widget_mut() else {
            return;
        };
        listbox.clear();
        for item in combo.items() {
            listbox.add_item(&item.text);
        }
        if let Some(selected) = combo.selected_index() {
            let _ = listbox.select_index(selected, KeyModifiers::none());
        }
        drop(list_box_guard);
        list_box.borrow_mut().update_listbox_scrollbar(effects);
    }

    pub(crate) fn initialize_combobox_value_text(&mut self) {
        if let Some(links) = self.combobox_links
            && let Some(edit) = self.find_child_by_id(links.edit_box)
        {
            self.sync_combobox_edit_box(&edit);
        }
    }

    pub(crate) fn sync_combobox_edit_box(&mut self, edit_box: &Rc<RefCell<GameWindow>>) {
        let Some(WindowWidget::ComboBox(combo)) = self.widget.as_ref() else {
            return;
        };
        let mut edit_box_guard = edit_box.borrow_mut();
        let Some(WindowWidget::TextEntry(entry)) = edit_box_guard.widget_mut() else {
            return;
        };
        entry.set_text(combo.text());
    }

    pub(crate) fn combo_box_dropdown_visible_count(
        entry_count: usize,
        max_display: usize,
    ) -> usize {
        if max_display > 0 {
            entry_count.min(max_display)
        } else {
            entry_count
        }
    }

    pub(crate) fn combo_box_dropdown_height(
        entry_count: usize,
        max_display: usize,
        font_height: i32,
    ) -> i32 {
        let visible = Self::combo_box_dropdown_visible_count(entry_count, max_display);
        (font_height.max(0) * visible as i32) + (visible as i32 * 2) + 4
    }

    pub(crate) fn resize_combobox_listbox(
        &mut self,
        list_box: &Rc<RefCell<GameWindow>>,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let Some(WindowWidget::ComboBox(combo)) = self.widget.as_ref() else {
            return;
        };
        let count = combo.items().len();
        let max_display = combo.max_display();
        let visible = Self::combo_box_dropdown_visible_count(count, max_display);
        let show_scrollbar = max_display > 0 && count > max_display;
        let font_height = {
            let list_box_ref = list_box.borrow();
            list_box_ref
                .inst_data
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
                .unwrap_or_else(|| {
                    list_box_ref
                        .widget()
                        .and_then(|widget| match widget {
                            WindowWidget::ListBox(listbox) => {
                                Some(listbox.item_height().saturating_sub(2) as i32)
                            }
                            _ => None,
                        })
                        .unwrap_or(16)
                })
        };
        let height = Self::combo_box_dropdown_height(count, max_display, font_height);
        let (width, _) = list_box.borrow().get_size();
        let _ = list_box.borrow_mut().set_size(width, height, effects);
        if let Some(links) = list_box.borrow().listbox_links() {
            if let Some(up) = list_box.borrow().find_child_by_id(links.up_button) {
                let _ = effects
                    .with_manager(|manager, _| up.borrow_mut().hide(!show_scrollbar, manager));
            }
            if let Some(down) = list_box.borrow().find_child_by_id(links.down_button) {
                let _ = effects
                    .with_manager(|manager, _| down.borrow_mut().hide(!show_scrollbar, manager));
            }
            if let Some(slider) = list_box.borrow().find_child_by_id(links.slider) {
                let _ = effects
                    .with_manager(|manager, _| slider.borrow_mut().hide(!show_scrollbar, manager));
            }
        }
        list_box.borrow_mut().update_listbox_scrollbar(effects);
    }

    pub(crate) fn update_listbox_scrollbar(
        &mut self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let Some(links) = self.listbox_links else {
            return;
        };
        let Some(WindowWidget::ListBox(listbox)) = self.widget.as_ref() else {
            return;
        };

        let bounds = listbox.bounds();
        let item_height = listbox.item_height().max(1) as usize;
        let visible = (bounds.height as usize / item_height).max(1);
        let max_offset = listbox.items().len().saturating_sub(visible);
        let scroll_offset = listbox.scroll_offset().min(max_offset);
        if scroll_offset != listbox.scroll_offset() {
            if let Some(WindowWidget::ListBox(listbox)) = self.widget.as_mut() {
                listbox.set_scroll_offset(scroll_offset);
            }
        }

        // An arrow or slider reports its change while still on the callback chain.
        let slider = self.find_child_by_id_with_lent(links.slider, &effects.lent_windows);
        let mut content_width = bounds.width;
        let mut slider_height = 0;
        if let Some(slider) = slider.as_ref() {
            effects.with_window_mut(slider, |window| {
                let range = max_offset as i32;
                let value = (max_offset - scroll_offset) as i32;
                match window.widget_mut() {
                    Some(WindowWidget::VerticalSlider(slider)) => {
                        slider.set_range(0, range);
                        slider.set_value(value);
                    }
                    Some(WindowWidget::HorizontalSlider(slider)) => {
                        slider.set_range(0, range);
                        slider.set_value(value);
                    }
                    _ => {}
                }
                let (width, height) = window.get_size();
                slider_height = height;
                if !window.is_hidden() {
                    content_width = content_width.saturating_sub(width.max(0) as u32 + 2);
                }
                // The listbox owns the slider and its only child, the thumb.
                window.set_enabled_status(max_offset > 0);
            });
        }
        for (id, enabled) in [
            (links.up_button, scroll_offset > 0),
            (links.down_button, scroll_offset < max_offset),
        ] {
            if let Some(button) = self.find_child_by_id_with_lent(id, &effects.lent_windows) {
                let _ = effects.with_window_mut(&button, |button| button.enable(enabled));
            }
        }
        if let Some(WindowWidget::ListBox(listbox)) = self.widget.as_mut() {
            listbox.set_content_width(content_width);
        }

        if let Some(thumb) = links.thumb.filter(|_| slider.is_some()).and_then(|id| {
            self.find_child_by_id_with_lent(id, &effects.lent_windows)
        }) {
            effects.with_window_mut(&thumb, |window| {
                window.set_enabled_status(max_offset > 0);
                let (_, thumb_height) = window.get_size();
                let available = (slider_height - thumb_height).max(0);
                let ratio = if max_offset > 0 {
                    scroll_offset as f32 / max_offset as f32
                } else {
                    0.0
                };
                let thumb_y = (ratio * available as f32).round() as i32;
                let _ = window.set_position(0, thumb_y);
            });
            let _ = effects.with_manager(|manager, effects| {
                effects.with_window_mut(&thumb, |window| window.hide(max_offset == 0, manager))
            });
        }
    }

    pub(crate) fn update_slider_thumb(&mut self) {
        let Some(thumb_id) = self.slider_thumb else {
            return;
        };
        let Some(thumb) = self.find_child_by_id(thumb_id) else {
            return;
        };
        let (thumb_w, thumb_h) = thumb.borrow().get_size();
        let (width, height) = self.get_size();

        match self.widget.as_ref() {
            Some(WindowWidget::HorizontalSlider(slider)) => {
                let (min_val, max_val) = slider.range();
                let range = (max_val - min_val).max(1);
                let track = (width - thumb_w).max(0);
                let ratio = (slider.value() - min_val) as f32 / range as f32;
                let x = (ratio * track as f32).round() as i32;
                let _ = thumb
                    .borrow_mut()
                    .set_position(x, HORIZONTAL_SLIDER_THUMB_POSITION);
            }
            Some(WindowWidget::VerticalSlider(slider)) => {
                let (min_val, max_val) = slider.range();
                let range = (max_val - min_val).max(1);
                let track = (height - thumb_h).max(0);
                let ratio = (max_val - slider.value()) as f32 / range as f32;
                let y = (ratio * track as f32).round() as i32;
                let _ = thumb.borrow_mut().set_position(0, y);
            }
            _ => {}
        }
    }

    pub(crate) fn slider_value(&self) -> Option<i32> {
        match self.widget.as_ref() {
            Some(WindowWidget::HorizontalSlider(slider)) => Some(slider.value()),
            Some(WindowWidget::VerticalSlider(slider)) => Some(slider.value()),
            _ => None,
        }
    }

    pub(crate) fn apply_slider_value(&mut self, value: i32) {
        match self.widget.as_mut() {
            Some(WindowWidget::HorizontalSlider(slider)) => slider.set_value(value),
            Some(WindowWidget::VerticalSlider(slider)) => slider.set_value(value),
            _ => {}
        }
        self.update_slider_thumb();
    }

    pub(crate) fn notify_slider_track(
        &mut self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let Some(value) = self.slider_value() else {
            return;
        };
        if self.owner_is_self {
            return;
        }
        if let Some(owner) = self.get_owner() {
            let id = self.id;
            effects.with_lent_window(self, |effects| {
                let _ = effects.send_system_message_to_rc(
                    &owner,
                    WindowMessage::User(GSM_SLIDER_TRACK),
                    id as WindowMsgData,
                    value as WindowMsgData,
                );
            });
        }
    }

    pub(crate) fn handle_slider_left_drag(
        &mut self,
        packed_mouse: WindowMsgData,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> WindowMsgHandled {
        let mouse_x = (packed_mouse & 0xFFFF) as i32;
        let mouse_y = ((packed_mouse >> 16) & 0xFFFF) as i32;
        let (win_x, win_y) = self.get_screen_position();
        let (width, height) = self.get_size();
        let is_horizontal = matches!(self.widget, Some(WindowWidget::HorizontalSlider(_)));
        let Some(thumb_id) = self.slider_thumb else {
            return WindowMsgHandled::Handled;
        };
        let Some(thumb) = self.find_child_by_id(thumb_id) else {
            return WindowMsgHandled::Handled;
        };
        let (thumb_w, thumb_h) = thumb.borrow().get_size();
        let (thumb_sx, thumb_sy) = thumb.borrow().get_screen_position();
        let (thumb_rel_x, _thumb_rel_y) = thumb.borrow().get_position();
        let child_center_x = thumb_sx + thumb_w / 2;
        let child_center_y = thumb_sy + thumb_h / 2;
        let (min_val, max_val) = match self.widget.as_ref() {
            Some(WindowWidget::HorizontalSlider(slider)) => slider.range(),
            Some(WindowWidget::VerticalSlider(slider)) => slider.range(),
            _ => return WindowMsgHandled::Handled,
        };
        let span = (max_val - min_val).max(1);

        if is_horizontal {
            if mouse_x > win_x + width - HORIZONTAL_SLIDER_THUMB_WIDTH / 2 {
                self.apply_slider_value(max_val);
                self.notify_slider_track(effects);
                return WindowMsgHandled::Handled;
            }
            if mouse_x < win_x + HORIZONTAL_SLIDER_THUMB_WIDTH / 2 {
                self.apply_slider_value(min_val);
                self.notify_slider_track(effects);
                return WindowMsgHandled::Handled;
            }
            if child_center_x < win_x + thumb_w / 2 {
                let _ = thumb
                    .borrow_mut()
                    .set_position(0, HORIZONTAL_SLIDER_THUMB_POSITION);
                self.apply_slider_value(min_val);
            } else if child_center_x >= win_x + width - thumb_w / 2 {
                let track = (width - HORIZONTAL_SLIDER_THUMB_WIDTH).max(0);
                let _ = thumb.borrow_mut().set_position(
                    track - HORIZONTAL_SLIDER_THUMB_WIDTH / 2,
                    HORIZONTAL_SLIDER_THUMB_POSITION,
                );
                self.apply_slider_value(max_val);
            } else {
                let num_ticks = (width - HORIZONTAL_SLIDER_THUMB_WIDTH) as f32 / span as f32;
                let delta = child_center_x - win_x - HORIZONTAL_SLIDER_THUMB_WIDTH / 2;
                let mut position = if num_ticks.abs() > f32::EPSILON {
                    (delta as f32 / num_ticks) as i32 + min_val
                } else {
                    min_val
                };
                position = position.clamp(min_val, max_val);
                match self.widget.as_mut() {
                    Some(WindowWidget::HorizontalSlider(slider)) => slider.set_value(position),
                    Some(WindowWidget::VerticalSlider(slider)) => slider.set_value(position),
                    _ => {}
                }
                let _ = thumb
                    .borrow_mut()
                    .set_position(thumb_rel_x, HORIZONTAL_SLIDER_THUMB_POSITION);
            }
        } else if mouse_y > win_y + height {
            self.apply_slider_value(min_val);
            self.notify_slider_track(effects);
            return WindowMsgHandled::Handled;
        } else if mouse_y < win_y {
            self.apply_slider_value(max_val);
            self.notify_slider_track(effects);
            return WindowMsgHandled::Handled;
        } else if child_center_y <= win_y + thumb_h / 2 {
            let _ = thumb.borrow_mut().set_position(0, 0);
            self.apply_slider_value(max_val);
        } else if child_center_y >= win_y + height - thumb_h / 2 {
            let _ = thumb
                .borrow_mut()
                .set_position(0, (height - thumb_h).max(0));
            self.apply_slider_value(min_val);
        } else {
            let num_ticks = (height - thumb_h) as f32 / span as f32;
            let delta = child_center_y - win_y - thumb_h / 2;
            let mut position = if num_ticks.abs() > f32::EPSILON {
                (delta as f32 / num_ticks) as i32
            } else {
                0
            };
            if position > max_val {
                position = max_val;
            }
            position = max_val - position;
            match self.widget.as_mut() {
                Some(WindowWidget::HorizontalSlider(slider)) => slider.set_value(position),
                Some(WindowWidget::VerticalSlider(slider)) => slider.set_value(position),
                _ => {}
            }
        }

        self.notify_slider_track(effects);
        WindowMsgHandled::Handled
    }

    pub(crate) fn show_tab_pane(
        &mut self,
        index: usize,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let panes: Vec<Rc<RefCell<GameWindow>>> = self
            .children
            .iter()
            .rev()
            .filter(|child| {
                let child = child.borrow();
                (child.inst_data.style & GWS_TAB_PANE) != 0
            })
            .cloned()
            .collect();

        if panes.is_empty() {
            return;
        }

        let mut active_index = if panes.get(index).is_some() { index } else { 0 };
        if let Some(WindowWidget::TabControl(tab_control)) = &mut self.widget {
            let tab_count = tab_control.tab_count();
            if tab_count > 0 {
                active_index = active_index.min(tab_count - 1);
            }
            active_index = active_index.min(panes.len() - 1);
            tab_control.set_active_tab_index_silent(active_index);
        }

        for pane in panes.iter() {
            let _ = effects.with_manager(|manager, _| pane.borrow_mut().hide(true, manager));
        }

        if let Some(pane) = panes.get(active_index) {
            let _ = effects.with_manager(|manager, _| pane.borrow_mut().hide(false, manager));
        }
    }

    pub(crate) fn resize_tab_panes_to_content(
        &mut self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let Some(WindowWidget::TabControl(tab_control)) = self.widget.as_ref() else {
            return;
        };

        let (win_width, win_height) = self.get_size();
        let mut width = win_width - (2 * tab_control.pane_border());
        let mut height = win_height - (2 * tab_control.pane_border());

        if tab_control.tab_edge() == crate::gui::gadgets::tabcontrol::TP_TOP_SIDE
            || tab_control.tab_edge() == crate::gui::gadgets::tabcontrol::TP_BOTTOM_SIDE
        {
            height -= tab_control.tab_height_px();
        }
        if tab_control.tab_edge() == crate::gui::gadgets::tabcontrol::TP_LEFT_SIDE
            || tab_control.tab_edge() == crate::gui::gadgets::tabcontrol::TP_RIGHT_SIDE
        {
            width -= tab_control.tab_width_px();
        }

        let mut x = tab_control.pane_border();
        let mut y = tab_control.pane_border();
        if tab_control.tab_edge() == crate::gui::gadgets::tabcontrol::TP_LEFT_SIDE {
            x += tab_control.tab_width_px();
        }
        if tab_control.tab_edge() == crate::gui::gadgets::tabcontrol::TP_TOP_SIDE {
            y += tab_control.tab_height_px();
        }

        let panes: Vec<Rc<RefCell<GameWindow>>> = self
            .children
            .iter()
            .rev()
            .filter(|child| {
                let child = child.borrow();
                (child.inst_data.style & GWS_TAB_PANE) != 0
            })
            .cloned()
            .collect();

        for pane in panes {
            let mut pane = pane.borrow_mut();
            let _ = pane.set_size(width.max(0), height.max(0), effects);
            let _ = pane.set_position(x, y);
        }
    }

    /// Normalize window region (ensure low < high)
    pub(crate) fn normalize_region(&mut self) {
        if self.region.low.x > self.region.high.x {
            std::mem::swap(&mut self.region.low.x, &mut self.region.high.x);
        }
        if self.region.low.y > self.region.high.y {
            std::mem::swap(&mut self.region.low.y, &mut self.region.high.y);
        }
    }
}
