//! Row sizing, text wrapping, column widths, viewport scroll, and hit-testing for [`ListBox`].

use super::*;

impl ListBox {
    pub fn with_item_height(mut self, height: u32) -> Self {
        self.item_height = height.max(1);
        self.wrap_font_height = self.item_height;
        self
    }

    /// C++ `computeTotalHeight`: ONE_LINE uses font height, else DisplayString wrap.
    pub fn set_wrap_metrics(&mut self, one_line: bool, font_height: u32, average_width: u32) {
        self.one_line = one_line;
        self.wrap_font_height = font_height.max(1);
        self.wrap_char_width = average_width.max(1);
        if one_line {
            self.item_height = self.wrap_font_height;
        }
        self.recompute_row_heights();
    }

    pub fn row_height(&self, index: usize) -> u32 {
        self.items
            .get(index)
            .map(|item| item.row_height.max(1))
            .unwrap_or(self.item_height.max(1))
    }

    pub(crate) fn set_measured_row_height(&mut self, index: usize, height: u32) {
        if let Some(item) = self.items.get_mut(index) {
            item.row_height = height.max(1);
        }
    }

    /// C++ listHeight includes a one-pixel separator between cells.
    pub(super) fn row_stride(&self, index: usize) -> u32 {
        self.row_height(index).saturating_add(1)
    }

    fn wrapped_text_height(&self, text: &str, wrap_width: u32) -> u32 {
        let line_height = self.wrap_font_height.max(1);
        if self.one_line || wrap_width == 0 {
            return line_height;
        }
        let char_w = self.wrap_char_width.max(1);
        let max_chars = (wrap_width / char_w).max(1) as usize;
        let mut lines = 1u32;
        let mut current = 0usize;
        for word in text.split_whitespace() {
            let word_len = word.chars().count().max(1);
            if current == 0 {
                current = word_len;
                continue;
            }
            if current + 1 + word_len > max_chars {
                lines += 1;
                current = word_len;
            } else {
                current += 1 + word_len;
            }
        }
        if text.contains('\n') {
            lines = lines.max(text.lines().count() as u32);
        }
        (lines * line_height).max(line_height)
    }

    pub(super) fn recompute_row_heights(&mut self) {
        let widths = self.column_widths_for_width(self.content_width());
        let first_width = widths.first().copied().unwrap_or(self.content_width());
        for item in &mut self.items {
            let mut height = if self.one_line {
                self.wrap_font_height
            } else {
                ListBox::wrapped_text_height_static(
                    &item.text,
                    first_width,
                    self.one_line,
                    self.wrap_font_height,
                    self.wrap_char_width,
                )
            };
            for (column, data) in item.column_data.iter().enumerate() {
                let width = widths.get(column).copied().unwrap_or(first_width);
                match data {
                    ListBoxItemData::Text(text) => {
                        height = height.max(ListBox::wrapped_text_height_static(
                            text,
                            width,
                            self.one_line,
                            self.wrap_font_height,
                            self.wrap_char_width,
                        ));
                    }
                    ListBoxItemData::Image { height: img_h, .. } if *img_h > 0 => {
                        height = height.max(*img_h + 1);
                    }
                    _ => {}
                }
            }
            item.row_height = height.max(1);
        }
    }

    fn wrapped_text_height_static(
        text: &str,
        wrap_width: u32,
        one_line: bool,
        font_height: u32,
        char_width: u32,
    ) -> u32 {
        let line_height = font_height.max(1);
        if one_line || wrap_width == 0 {
            return line_height;
        }
        let char_w = char_width.max(1);
        let max_chars = (wrap_width / char_w).max(1) as usize;
        let mut lines = 1u32;
        let mut current = 0usize;
        for word in text.split_whitespace() {
            let word_len = word.chars().count().max(1);
            if current == 0 {
                current = word_len;
                continue;
            }
            if current + 1 + word_len > max_chars {
                lines += 1;
                current = word_len;
            } else {
                current += 1 + word_len;
            }
        }
        if text.contains('\n') {
            lines = lines.max(text.lines().count() as u32);
        }
        (lines * line_height).max(line_height)
    }

    pub fn set_columns(&mut self, columns: u32) {
        self.columns = columns.max(1);
    }

    pub fn columns(&self) -> u32 {
        self.columns
    }

    pub fn column_width(&self, column: i32) -> u32 {
        if column < 0 || column >= self.columns as i32 {
            return 0;
        }
        self.column_widths()
            .get(column as usize)
            .copied()
            .unwrap_or(0)
    }

    pub fn set_column_width_percentages(&mut self, widths: Vec<u32>) {
        self.column_width_percentages = widths;
    }

    pub fn set_content_width(&mut self, width: u32) {
        self.content_width = width.max(1);
    }

    pub fn content_width(&self) -> u32 {
        self.content_width.max(1)
    }

    pub fn set_content_top_inset(&mut self, inset: u32) {
        self.content_top_inset = inset.min(self.bounds.height);
        self.set_scroll_offset(self.scroll_offset);
    }

    pub fn content_top_inset(&self) -> u32 {
        self.content_top_inset
    }

    pub fn column_widths_for_width(&self, total_width: u32) -> Vec<u32> {
        let total_width = total_width.max(1);
        if self.columns <= 1 {
            return vec![total_width];
        }

        let columns = self.columns as usize;
        if self.column_width_percentages.len() >= columns {
            return self.column_width_percentages[..columns]
                .iter()
                .map(|pct| total_width.saturating_mul(*pct) / 100)
                .collect();
        }

        let per = total_width / self.columns.max(1);
        vec![per; columns]
    }

    pub fn column_widths(&self) -> Vec<u32> {
        self.column_widths_for_width(self.content_width())
    }

    pub fn get_top_visible_entry(&self) -> i32 {
        self.scroll_offset as i32
    }

    pub fn set_top_visible_entry(&mut self, index: i32) {
        let visible = self.visible_rows();
        let max_offset = self.items.len().saturating_sub(visible);
        let clamped = index.clamp(0, max_offset as i32);
        self.scroll_offset = clamped as usize;
    }

    pub fn entry_from_xy(&self, x: i32, y: i32) -> (i32, i32) {
        if !self.bounds.contains_point(x, y) {
            return (-1, -1);
        }
        let Some(rel_y) = self.content_relative_y(y) else {
            return (-1, -1);
        };
        let Some(index) = self.index_at_local_y(rel_y) else {
            return (-1, -1);
        };
        if index >= self.items.len() {
            return (-1, -1);
        }
        let col = if self.columns > 1 && self.content_width() > 0 {
            let rel_x = (x - self.bounds.x).max(0) as u32;
            let mut total = 0u32;
            let mut found = -1;
            for (idx, width) in self
                .column_widths_for_width(self.content_width())
                .iter()
                .enumerate()
            {
                total = total.saturating_add(*width);
                if rel_x < total {
                    found = idx as i32;
                    break;
                }
            }
            found
        } else {
            0
        };
        (index as i32, col)
    }

    pub fn get_bottom_visible_entry(&self) -> i32 {
        if self.items.is_empty() {
            return 0;
        }
        // C++ getListboxBottomEntry includes the row intersecting the bottom
        // edge. listHeight accumulates cell height plus a one-pixel row border.
        let mut used = 0u32;
        let mut bottom = self.scroll_offset.min(self.items.len() - 1);
        for index in self.scroll_offset..self.items.len() {
            used = used.saturating_add(self.row_stride(index));
            bottom = index;
            if used >= self.content_height() {
                break;
            }
        }
        bottom as i32
    }

    pub fn set_bottom_visible_entry(&mut self, index: i32) {
        if self.items.is_empty() {
            self.scroll_offset = 0;
            return;
        }
        let visible = self.visible_rows();
        let max_offset = self.items.len().saturating_sub(visible);
        let target = index.max(0) as usize;
        self.scroll_offset = target
            .saturating_add(1)
            .saturating_sub(visible)
            .min(max_offset);
    }

    pub fn is_full(&self) -> bool {
        if self.items.is_empty() {
            return false;
        }
        // C++ GadgetListBoxIsFull tests the bottom row's cumulative
        // listHeight against displayPos + displayHeight - 5, allowing its
        // five-pixel edge tolerance even when the last row is partly shown.
        let used = (self.scroll_offset..=self.get_bottom_visible_entry() as usize)
            .map(|index| self.row_stride(index))
            .fold(0u32, u32::saturating_add);
        used >= self.content_height().saturating_sub(5)
    }

    pub fn scroll_by(&mut self, delta: i32) {
        let visible = self.visible_rows();
        if visible == 0 {
            return;
        }
        let max_offset = self.items.len().saturating_sub(visible);
        let next = (self.scroll_offset as i32 + delta).clamp(0, max_offset as i32);
        self.scroll_offset = next as usize;
    }

    pub fn set_scroll_offset(&mut self, offset: usize) {
        let visible = self.visible_rows();
        let max_offset = self.items.len().saturating_sub(visible);
        self.scroll_offset = offset.min(max_offset);
    }

    pub(super) fn visible_rows(&self) -> usize {
        let mut used = 0u32;
        let mut count = 0usize;
        let limit = self.content_height();
        for index in self.scroll_offset..self.items.len() {
            let height = self.row_height(index);
            if count > 0 && used + height > limit {
                break;
            }
            used = used.saturating_add(height);
            count += 1;
        }
        count.max(1)
    }

    fn index_at_local_y(&self, local_y: i32) -> Option<usize> {
        if local_y < 0 {
            return None;
        }
        let mut used = 0i32;
        for index in self.scroll_offset..self.items.len() {
            let height = self.row_stride(index) as i32;
            if local_y < used + height {
                return Some(index);
            }
            used += height;
        }
        None
    }

    pub(super) fn item_at_position(&self, x: i32, y: i32) -> Option<usize> {
        if !self.bounds.contains_point(x, y) {
            return None;
        }
        let local_y = self.content_relative_y(y)?;
        self.index_at_local_y(local_y)
    }

    fn content_height(&self) -> u32 {
        self.bounds.height.saturating_sub(self.content_top_inset)
    }

    fn content_relative_y(&self, y: i32) -> Option<i32> {
        let local_y = y - self.bounds.y - self.content_top_inset as i32;
        (local_y >= 0).then_some(local_y)
    }

    pub(super) fn ensure_visible(&mut self, index: usize) {
        let visible = self.visible_rows();
        if index < self.scroll_offset {
            self.scroll_offset = index;
        } else if index >= self.scroll_offset + visible {
            self.scroll_offset = index + 1 - visible;
        }
    }
}
