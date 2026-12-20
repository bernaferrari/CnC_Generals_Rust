//! Item, cell data/color, entry insertion, removal, and buffer-scrolling methods for [`ListBox`].

use super::*;

impl ListBox {
    pub fn clear(&mut self) {
        self.items.clear();
        self.selected_indices.clear();
        self.last_selected = None;
        self.scroll_offset = 0;
        self.last_right_click = None;
    }

    pub fn add_item(&mut self, text: &str) {
        let item = ListBoxItem::new(self.items.len() as i32, text);
        self.push_item(item);
    }

    pub fn add_item_with_color(&mut self, text: &str, color: Color) -> usize {
        let item = ListBoxItem::new(self.items.len() as i32, text).with_color(color);
        self.push_item(item)
    }

    pub fn add_item_with_data_and_color(
        &mut self,
        id: i32,
        text: &str,
        data: Option<ListBoxItemData>,
        color: Option<Color>,
    ) -> usize {
        let mut item = ListBoxItem::new(id, text);
        item.data = data;
        if let Some(color) = color {
            item.text_color = Some(color);
        }
        self.push_item(item)
    }

    fn push_item(&mut self, item: ListBoxItem) -> usize {
        if self.max_length > 0 && self.items.len() >= self.max_length {
            if self.auto_purge {
                self.items.remove(0);
                let has_shifted_row = !self.items.is_empty();
                self.selected_indices = self
                    .selected_indices
                    .iter()
                    .filter_map(|idx| idx.checked_sub(1).or_else(|| has_shifted_row.then_some(0)))
                    .collect();
                self.last_selected = self
                    .last_selected
                    .and_then(|idx| idx.checked_sub(1).or_else(|| has_shifted_row.then_some(0)));
            } else {
                return self.items.len();
            }
        }
        let visible = self.visible_rows().max(1);
        let was_at_end =
            self.items.len() <= visible || self.scroll_offset + visible >= self.items.len();
        self.items.push(item);
        self.recompute_row_heights();
        if self.force_select && self.selected_indices.is_empty() {
            self.selected_indices
                .push(self.items.len().saturating_sub(1));
            self.last_selected = self.selected_indices.first().copied();
        }
        if self.auto_scroll {
            self.scroll_offset = self.items.len().saturating_sub(visible);
        } else if self.scroll_if_at_end && was_at_end && self.items.len() >= visible {
            self.scroll_offset = self.items.len().saturating_sub(visible);
        }
        self.items.len().saturating_sub(1)
    }

    pub fn add_item_with_id(&mut self, id: i32, text: &str) {
        self.push_item(ListBoxItem::new(id, text));
    }

    pub fn add_item_with_data(&mut self, id: i32, text: &str, data: Option<ListBoxItemData>) {
        let mut item = ListBoxItem::new(id, text);
        item.data = data;
        self.push_item(item);
    }

    pub fn add_entry(&mut self, entry: ListBoxAddEntry) -> i32 {
        if entry.column < -1 || entry.column >= self.columns as i32 || entry.row < -1 {
            return -1;
        }

        let column = if entry.column == -1 {
            0
        } else {
            entry.column as usize
        };
        let mut row = if entry.row >= self.items.len() as i32 {
            -1
        } else {
            entry.row
        };

        let needs_new_row = row == -1 || !entry.overwrite;
        if needs_new_row && self.max_length > 0 && self.items.len() >= self.max_length {
            if !self.auto_purge {
                return -1;
            }
            if !self.scroll_buffer(1) {
                return -1;
            }
        }

        let inserted = if row == -1 {
            let item = ListBoxItem::new(self.items.len() as i32, "");
            self.push_item(item)
        } else {
            let row_index = row as usize;
            if !entry.overwrite {
                self.insert_blank_row(row_index);
            }
            row_index
        };
        row = inserted as i32;

        self.apply_entry_to_cell(inserted, column, entry.data, entry.color);

        if self.selection_mode == SelectionMode::Multiple {
            self.selected_indices.retain(|&index| index == 0);
            self.last_selected = self.selected_indices.last().copied();
        } else if self.selected_indices.first() == Some(&inserted) {
            self.selected_indices.clear();
            self.last_selected = None;
        }

        self.update_after_entry_added(inserted);
        row
    }

    fn insert_blank_row(&mut self, index: usize) {
        self.items.insert(index, ListBoxItem::new(index as i32, ""));
        for selected in &mut self.selected_indices {
            if *selected >= index {
                *selected += 1;
            }
        }
        if let Some(last) = self.last_selected.as_mut() {
            if *last >= index {
                *last += 1;
            }
        }
        if self.scroll_offset >= index {
            self.scroll_offset += 1;
        }
    }

    fn apply_entry_to_cell(
        &mut self,
        row: usize,
        column: usize,
        data: ListBoxItemData,
        color: Option<Color>,
    ) {
        let Some(item) = self.items.get_mut(row) else {
            return;
        };

        if item.column_data.len() <= column {
            item.column_data
                .resize_with(column + 1, || ListBoxItemData::Integer(0));
            item.column_colors.resize_with(column + 1, || None);
            item.column_user_data.resize_with(column + 1, || None);
        }

        match &data {
            ListBoxItemData::Text(text) if column == 0 => {
                item.text = if text.is_empty() {
                    " ".to_string()
                } else {
                    text.clone()
                };
                item.text_color = color;
            }
            ListBoxItemData::Image { .. } if column == 0 => {
                item.text.clear();
                item.text_color = None;
            }
            _ => {}
        }

        let is_image = matches!(data, ListBoxItemData::Image { .. });
        item.column_data[column] = data;
        item.column_colors[column] =
            color.or_else(|| is_image.then(|| Color::new(255, 255, 255, 255)));
    }

    fn update_after_entry_added(&mut self, row: usize) {
        if self.force_select && self.selected_indices.is_empty() {
            self.selected_indices.push(row);
            self.last_selected = Some(row);
        }
        if self.auto_scroll {
            self.ensure_visible(row);
        }
    }

    pub fn set_item_data(&mut self, index: usize, data: Option<ListBoxItemData>) -> bool {
        if let Some(item) = self.items.get_mut(index) {
            item.data = data;
            return true;
        }
        false
    }

    pub fn set_item_column_data(
        &mut self,
        index: usize,
        column: usize,
        data: ListBoxItemData,
    ) -> bool {
        if let Some(item) = self.items.get_mut(index) {
            if item.column_data.len() <= column {
                item.column_data
                    .resize_with(column + 1, || ListBoxItemData::Integer(0));
                item.column_colors.resize_with(column + 1, || None);
                item.column_user_data.resize_with(column + 1, || None);
            }
            if matches!(data, ListBoxItemData::Image { .. }) && item.column_colors[column].is_none()
            {
                item.column_colors[column] = Some(Color::new(255, 255, 255, 255));
            }
            item.column_data[column] = data;
            return true;
        }
        false
    }

    pub fn set_item_column_user_data(
        &mut self,
        index: usize,
        column: usize,
        data: Option<ListBoxItemData>,
    ) -> bool {
        if let Some(item) = self.items.get_mut(index) {
            if item.column_user_data.len() <= column {
                item.column_user_data.resize_with(column + 1, || None);
                if item.column_data.len() <= column {
                    item.column_data
                        .resize_with(column + 1, || ListBoxItemData::Integer(0));
                    item.column_colors.resize_with(column + 1, || None);
                }
            }
            item.column_user_data[column] = data;
            return true;
        }
        false
    }

    pub fn set_item_column_color(
        &mut self,
        index: usize,
        column: usize,
        color: Option<Color>,
    ) -> bool {
        if let Some(item) = self.items.get_mut(index) {
            if item.column_colors.len() <= column {
                item.column_colors.resize_with(column + 1, || None);
                if item.column_data.len() <= column {
                    item.column_data
                        .resize_with(column + 1, || ListBoxItemData::Integer(0));
                    item.column_user_data.resize_with(column + 1, || None);
                }
            }
            item.column_colors[column] = color;
            return true;
        }
        false
    }

    pub fn get_item_column_color(&self, index: usize, column: usize) -> Option<Color> {
        self.items
            .get(index)
            .and_then(|item| item.column_colors.get(column))
            .and_then(|color| *color)
    }

    pub fn set_item_color(&mut self, index: usize, color: Color) -> bool {
        if let Some(item) = self.items.get_mut(index) {
            item.text_color = Some(color);
            return true;
        }
        false
    }

    pub fn get_item_data(&self, index: usize) -> Option<&ListBoxItemData> {
        self.items.get(index).and_then(|item| item.data.as_ref())
    }

    pub fn get_item_column_data(&self, index: usize, column: usize) -> Option<&ListBoxItemData> {
        self.items
            .get(index)
            .and_then(|item| item.column_data.get(column))
    }

    pub fn get_item_column_user_data(
        &self,
        index: usize,
        column: usize,
    ) -> Option<&ListBoxItemData> {
        self.items
            .get(index)
            .and_then(|item| item.column_user_data.get(column))
            .and_then(|data| data.as_ref())
    }

    pub fn set_item_data_at(
        &mut self,
        row: i32,
        column: i32,
        data: Option<ListBoxItemData>,
    ) -> bool {
        if row < 0 || column < 0 {
            return false;
        }
        self.set_item_column_user_data(row as usize, column as usize, data)
    }

    pub fn get_item_data_at(&self, row: i32, column: i32) -> Option<&ListBoxItemData> {
        if row < 0 || column < 0 {
            return None;
        }
        self.get_item_column_user_data(row as usize, column as usize)
    }

    pub fn get_text_and_color(&self, row: i32, column: i32) -> ListBoxTextAndColor {
        let empty = || ListBoxTextAndColor {
            text: String::new(),
            color: Color::new(0, 0, 0, 0),
        };
        if row < 0 || column < 0 || column >= self.columns as i32 {
            return empty();
        }

        let Some(item) = self.items.get(row as usize) else {
            return empty();
        };
        let column = column as usize;
        let color = item
            .column_colors
            .get(column)
            .and_then(|color| *color)
            .or(if column == 0 { item.text_color } else { None })
            .unwrap_or_else(|| Color::new(0, 0, 0, 0));

        if let Some(data) = item.column_data.get(column) {
            if let ListBoxItemData::Text(text) = data {
                return ListBoxTextAndColor {
                    text: text.clone(),
                    color,
                };
            }
            if matches!(data, ListBoxItemData::Image { .. }) || column != 0 {
                return empty();
            }
        }

        if column == 0 {
            return ListBoxTextAndColor {
                text: item.text.clone(),
                color,
            };
        }

        empty()
    }

    pub fn remove_item(&mut self, index: usize) -> bool {
        if index >= self.items.len() {
            return false;
        }
        self.items.remove(index);
        self.selected_indices.retain(|&i| i != index);
        self.selected_indices = self
            .selected_indices
            .iter()
            .map(|&i| if i > index { i - 1 } else { i })
            .collect();
        if self.scroll_offset > 0 && self.scroll_offset >= self.items.len() {
            self.scroll_offset = self.items.len().saturating_sub(1);
        }
        if let Some(rc) = self.last_right_click {
            if rc.index == index as i32 {
                self.last_right_click = None;
            } else if rc.index > index as i32 {
                self.last_right_click = Some(ListBoxRightClick {
                    index: rc.index - 1,
                    mouse_x: rc.mouse_x,
                    mouse_y: rc.mouse_y,
                });
            }
        }
        true
    }

    pub fn scroll_buffer(&mut self, count: usize) -> bool {
        if count == 0 {
            return true;
        }
        if count > self.items.len() {
            return false;
        }

        self.items.drain(0..count);
        let has_shifted_row = !self.items.is_empty();
        self.selected_indices = self
            .selected_indices
            .iter()
            .filter_map(|idx| match self.selection_mode {
                SelectionMode::Single => idx
                    .checked_sub(count)
                    .or_else(|| has_shifted_row.then_some(0)),
                SelectionMode::Multiple => idx.checked_sub(count),
            })
            .collect();
        self.last_selected = self
            .last_selected
            .and_then(|idx| match self.selection_mode {
                SelectionMode::Single => idx
                    .checked_sub(count)
                    .or_else(|| has_shifted_row.then_some(0)),
                SelectionMode::Multiple => idx.checked_sub(count),
            });
        self.scroll_offset = self.scroll_offset.saturating_sub(count);
        let visible = self.visible_rows();
        self.scroll_offset = self
            .scroll_offset
            .min(self.items.len().saturating_sub(visible));
        self.last_right_click = self.last_right_click.and_then(|rc| {
            let shifted = rc.index.checked_sub(count as i32)?;
            Some(ListBoxRightClick {
                index: shifted,
                mouse_x: rc.mouse_x,
                mouse_y: rc.mouse_y,
            })
        });
        true
    }
}
